use crate::boolean::{normalize_winding, remove_overlap};
use crate::{Contour, Glyph, Node, Point};
use kurbo::{ParamCurve, ParamCurveExtrema};

#[derive(Clone, Debug, Default)]
pub struct CleanupReport {
    pub overlap_removed: usize,
    pub winding_fixed: usize,
    pub extrema_added: usize,
    pub points_removed: usize,
    pub rounded: usize,
    pub skipped_components: usize,
}

impl CleanupReport {
    pub fn total_changes(&self) -> usize {
        self.overlap_removed
            + self.winding_fixed
            + self.extrema_added
            + self.points_removed
            + self.rounded
    }
}

fn target_indices(glyph: &Glyph, selected: Option<&[usize]>) -> Vec<usize> {
    match selected {
        Some(list) if !list.is_empty() => list
            .iter()
            .copied()
            .filter(|&i| i < glyph.contours.len())
            .collect(),
        _ => (0..glyph.contours.len()).collect(),
    }
}

pub fn round_coords(glyph: &mut Glyph, selected: Option<&[usize]>) -> usize {
    let mut count = 0usize;
    for ci in target_indices(glyph, selected) {
        if let Some(c) = glyph.contours.get_mut(ci) {
            for n in &mut c.nodes {
                let rp = n.p.round();
                if rp != n.p {
                    n.p = rp;
                    count += 1;
                }
                if let Some(p) = n.incoming {
                    let r = p.round();
                    if r != p {
                        n.incoming = Some(r);
                        count += 1;
                    }
                }
                if let Some(p) = n.outgoing {
                    let r = p.round();
                    if r != p {
                        n.outgoing = Some(r);
                        count += 1;
                    }
                }
            }
        }
    }
    count
}

pub fn add_extrema(glyph: &mut Glyph, selected: Option<&[usize]>) -> usize {
    let mut added = 0usize;
    for ci in target_indices(glyph, selected) {
        let Some(c) = glyph.contours.get_mut(ci) else {
            continue;
        };
        let mut splits: Vec<(usize, Vec<f64>)> = Vec::new();
        for si in 0..c.segments() {
            let Some(bez) = c.curve(si) else { continue };
            let next = (si + 1) % c.nodes.len();
            if c.nodes[si].outgoing.is_none() && c.nodes[next].incoming.is_none() {
                continue;
            }
            let mut ts: Vec<f64> = bez
                .extrema()
                .into_iter()
                .filter(|&t| (0.005..0.995).contains(&t))
                .filter(|&t| {
                    let p = bez.eval(t);
                    p.distance(bez.p0).min(p.distance(bez.p3)) > 1.0
                })
                .collect();
            ts.sort_by(|a, b| b.total_cmp(a)); // split from high t to low t
            ts.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
            if !ts.is_empty() {
                splits.push((si, ts));
            }
        }
        // Apply splits from last segment to first so indices stay valid.
        for (si, ts) in splits.into_iter().rev() {
            let mut cur_t_list = ts;
            let mut rem = 1.0;
            // Re-split sequentially in ascending order on the right remainder.
            cur_t_list.sort_by(|a, b| a.total_cmp(b));
            let mut seg_idx = si;
            let mut consumed = 0.0;
            for t in cur_t_list {
                let local_t = (t - consumed) / rem;
                if local_t > 0.002 && local_t < 0.998 {
                    if let Some(new_i) = c.split(seg_idx, local_t) {
                        seg_idx = new_i;
                        consumed = t;
                        rem = 1.0 - t;
                        added += 1;
                    }
                }
            }
        }
    }
    added
}

pub fn remove_redundant_points(glyph: &mut Glyph, selected: Option<&[usize]>) -> usize {
    let mut removed = 0usize;
    for ci in target_indices(glyph, selected) {
        let Some(c) = glyph.contours.get_mut(ci) else {
            continue;
        };
        if c.nodes.len() < 2 {
            continue;
        }
        // Remove duplicate adjacent points.
        let mut i = 0;
        while i < c.nodes.len() && c.nodes.len() > 2 {
            let next = (i + 1) % c.nodes.len();
            if !c.closed && i + 1 >= c.nodes.len() {
                break;
            }
            let same = c.nodes[i].p.distance(c.nodes[next].p) < 1e-3
                && c.nodes[i]
                    .outgoing
                    .is_none_or(|h| h.distance(c.nodes[i].p) < 1e-3)
                && c.nodes[next]
                    .incoming
                    .is_none_or(|h| h.distance(c.nodes[next].p) < 1e-3);
            if same {
                let out = c.nodes[next].outgoing;
                c.nodes[i].outgoing = out;
                c.nodes.remove(next);
                removed += 1;
                continue;
            }
            i += 1;
        }
        // Remove collinear corner nodes on straight lines.
        let mut changed = true;
        while changed && c.nodes.len() >= 3 {
            changed = false;
            let n = c.nodes.len();
            for i in 0..n {
                if !c.closed && (i == 0 || i + 1 == n) {
                    continue;
                }
                let prev = (i + n - 1) % n;
                let next = (i + 1) % n;
                let a = &c.nodes[prev];
                let b = &c.nodes[i];
                let d = &c.nodes[next];
                if a.outgoing.is_none()
                    && b.incoming.is_none()
                    && b.outgoing.is_none()
                    && d.incoming.is_none()
                {
                    let ad = d.p - a.p;
                    let len = ad.hypot();
                    if len > 1e-6 {
                        let ab = b.p - a.p;
                        let perp = ad.cross(ab).abs() / len;
                        let t = ab.dot(ad) / (len * len);
                        if perp <= 0.25 && (-1e-4..=1.0001).contains(&t) {
                            c.nodes.remove(i);
                            removed += 1;
                            changed = true;
                            break;
                        }
                    }
                }
            }
        }
    }
    removed
}

pub fn simplify_glyph(glyph: &mut Glyph, selected: Option<&[usize]>, tolerance: f64) -> usize {
    let tol = tolerance.clamp(0.5, 10.0);
    let mut removed = 0usize;
    for ci in target_indices(glyph, selected) {
        let Some(c) = glyph.contours.get_mut(ci) else {
            continue;
        };
        let min_nodes = if c.closed { 3 } else { 2 };
        let mut changed = true;
        while changed && c.nodes.len() > min_nodes {
            changed = false;
            let n = c.nodes.len();
            for i in 0..n {
                if !c.closed && (i == 0 || i + 1 == n) {
                    continue;
                }
                let prev = (i + n - 1) % n;
                let next = (i + 1) % n;
                let a = &c.nodes[prev];
                let b = &c.nodes[i];
                let d = &c.nodes[next];
                // Line-segment simplification within tolerance.
                if a.outgoing.is_none()
                    && b.incoming.is_none()
                    && b.outgoing.is_none()
                    && d.incoming.is_none()
                {
                    let ad = d.p - a.p;
                    let len = ad.hypot();
                    let dist = if len < 1e-6 {
                        a.p.distance(b.p)
                    } else {
                        let t = ((b.p - a.p).dot(ad) / (len * len)).clamp(0.0, 1.0);
                        b.p.distance(a.p + ad * t)
                    };
                    if dist <= tol {
                        c.nodes.remove(i);
                        removed += 1;
                        changed = true;
                        break;
                    }
                } else if b.smooth {
                    // Check if merging the two adjacent cubics into one stays within tolerance.
                    if let (Some(c1), Some(c2)) = (c.curve(prev), c.curve(i)) {
                        let out_dir = c1.p1 - c1.p0;
                        let in_dir = c2.p2 - c2.p3;
                        let merged = kurbo::CubicBez::new(
                            c1.p0,
                            c1.p0 + out_dir * 1.5,
                            c2.p3 + in_dir * 1.5,
                            c2.p3,
                        );
                        let mut max_err = 0.0_f64;
                        for k in 1..10 {
                            let u = k as f64 / 10.0;
                            let target = if u < 0.5 {
                                c1.eval(u * 2.0)
                            } else {
                                c2.eval((u - 0.5) * 2.0)
                            };
                            let err = merged.eval(u).distance(target);
                            max_err = max_err.max(err);
                        }
                        if max_err <= tol {
                            c.nodes[prev].outgoing = Some(merged.p1);
                            c.nodes[next].incoming = Some(merged.p2);
                            c.nodes.remove(i);
                            removed += 1;
                            changed = true;
                            break;
                        }
                    }
                }
            }
        }
    }
    removed
}

pub fn balance_handles(glyph: &mut Glyph, selected: Option<&[usize]>) -> usize {
    let mut balanced = 0usize;
    for ci in target_indices(glyph, selected) {
        let Some(c) = glyph.contours.get_mut(ci) else {
            continue;
        };
        let segs = c.segments();
        for si in 0..segs {
            let next = (si + 1) % c.nodes.len();
            let (Some(p1), Some(p2)) = (c.nodes[si].outgoing, c.nodes[next].incoming) else {
                continue;
            };
            let p0 = c.nodes[si].p;
            let p3 = c.nodes[next].p;
            let v1 = p1 - p0;
            let v2 = p2 - p3;
            let denom = v1.cross(v2);
            if denom.abs() < 1e-4 {
                continue;
            }
            // Intersection of tangent rays.
            let t = (p3 - p0).cross(v2) / denom;
            if t <= 0.05 || t >= 20.0 {
                continue;
            }
            let apex = p0 + v1 * t;
            let d1 = p0.distance(apex);
            let d2 = p3.distance(apex);
            if d1 < 1e-3 || d2 < 1e-3 {
                continue;
            }
            let r1 = (p1.distance(p0) / d1).clamp(0.1, 0.95);
            let r2 = (p2.distance(p3) / d2).clamp(0.1, 0.95);
            let avg = (r1 + r2) * 0.5;
            c.nodes[si].outgoing = Some(p0.lerp(apex, avg));
            c.nodes[next].incoming = Some(p3.lerp(apex, avg));
            balanced += 1;
        }
    }
    balanced
}

pub fn harmonize_glyph(glyph: &mut Glyph, selected: Option<&[usize]>) -> usize {
    let mut changed = 0usize;
    for ci in target_indices(glyph, selected) {
        let Some(c) = glyph.contours.get_mut(ci) else {
            continue;
        };
        let n = c.nodes.len();
        for i in 0..n {
            if !c.closed && (i == 0 || i + 1 == n) {
                continue;
            }
            let Some(h_in) = c.nodes[i].incoming else { continue };
            let Some(h_out) = c.nodes[i].outgoing else { continue };
            if !c.nodes[i].smooth {
                continue;
            }
            let p = c.nodes[i].p;
            let d_in = (p - h_in).hypot();
            let d_out = (h_out - p).hypot();
            if d_in < 1e-3 || d_out < 1e-3 {
                continue;
            }
            let dir_in = (p - h_in) * (1.0 / d_in);
            let dir_out = (h_out - p) * (1.0 / d_out);
            let dir = dir_in + dir_out;
            if dir.hypot() < 1e-3 {
                continue;
            }
            let unit = dir * (1.0 / dir.hypot());
            let avg = (d_in + d_out) * 0.5;
            c.nodes[i].incoming = Some(p - unit * avg);
            c.nodes[i].outgoing = Some(p + unit * avg);
            changed += 1;
        }
    }
    changed
}

pub fn set_segment_tension(glyph: &mut Glyph, contour: usize, seg: usize, tension_pct: f64) -> bool {
    let Some(c) = glyph.contours.get_mut(contour) else {
        return false;
    };
    if seg >= c.segments() {
        return false;
    }
    let next = (seg + 1) % c.nodes.len();
    let p0 = c.nodes[seg].p;
    let p3 = c.nodes[next].p;
    let chord = p0.distance(p3);
    if chord < 1e-3 {
        return false;
    }
    let t = (tension_pct / 100.0).clamp(0.0, 1.0);
    let target_len = chord * 0.5522847498 * t;
    if let Some(p1) = c.nodes[seg].outgoing {
        let d = p1 - p0;
        if d.hypot() > 1e-6 {
            c.nodes[seg].outgoing = Some(p0 + d * (target_len / d.hypot()));
        }
    }
    if let Some(p2) = c.nodes[next].incoming {
        let d = p2 - p3;
        if d.hypot() > 1e-6 {
            c.nodes[next].incoming = Some(p3 + d * (target_len / d.hypot()));
        }
    }
    true
}

pub fn auto_cleanup(glyph: &mut Glyph, _selected: Option<&[usize]>) -> CleanupReport {
    let mut report = CleanupReport {
        skipped_components: glyph.components.len(),
        ..Default::default()
    };

    // 1. Remove overlap
    if glyph.contours.iter().all(|c| c.closed) && !glyph.contours.is_empty() {
        let before = glyph.contours.clone();
        if let Ok(res) = remove_overlap(&glyph.contours) {
            if !res.is_empty() && res != before {
                glyph.contours = res;
                report.overlap_removed = 1;
            }
        }
    }

    // 2. Fix winding
    let before_w = glyph.contours.clone();
    normalize_winding(&mut glyph.contours);
    report.winding_fixed = before_w
        .iter()
        .zip(&glyph.contours)
        .filter(|(a, b)| a != b)
        .count();

    // 3. Add extrema
    report.extrema_added = add_extrema(glyph, None);

    // 4. Remove redundant / duplicate points
    report.points_removed = remove_redundant_points(glyph, None);

    // 5. Round coordinates
    report.rounded = round_coords(glyph, None);

    report
}

/// Converts a freehand drag polyline into a closed stroke polygon of width `width` for Shape Eraser subtraction.
pub fn eraser_capsule(points: &[Point], width: f64) -> Option<Contour> {
    if points.is_empty() {
        return None;
    }
    let r = (width * 0.5).max(2.0);
    if points.len() == 1 || (points.len() == 2 && points[0].distance(points[1]) < 1e-3) {
        let p = points[0];
        return Some(crate::ellipse(
            Point::new(p.x - r, p.y - r),
            Point::new(p.x + r, p.y + r),
        ));
    }
    let mut dedup = Vec::with_capacity(points.len());
    for &p in points {
        if dedup.last().is_none_or(|q: &Point| q.distance(p) > 0.5) {
            dedup.push(p);
        }
    }
    if dedup.len() == 1 {
        let p = dedup[0];
        return Some(crate::ellipse(
            Point::new(p.x - r, p.y - r),
            Point::new(p.x + r, p.y + r),
        ));
    }
    let mut left = Vec::with_capacity(dedup.len());
    let mut right = Vec::with_capacity(dedup.len());
    for i in 0..dedup.len() {
        let tangent = if i == 0 {
            dedup[1] - dedup[0]
        } else if i + 1 == dedup.len() {
            dedup[i] - dedup[i - 1]
        } else {
            (dedup[i] - dedup[i - 1]) + (dedup[i + 1] - dedup[i])
        };
        let len = tangent.hypot().max(1e-6);
        let n = kurbo::Vec2::new(-tangent.y / len, tangent.x / len) * r;
        left.push(dedup[i] + n);
        right.push(dedup[i] - n);
    }
    let mut nodes: Vec<Node> = left.into_iter().map(Node::corner).collect();
    for p in right.into_iter().rev() {
        nodes.push(Node::corner(p));
    }
    let mut c = Contour {
        nodes,
        closed: true,
    };
    normalize_winding(std::slice::from_mut(&mut c));
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boolean::{boolean_op, check_winding_ok, BoolOp};
    use crate::{rectangle, Component};

    #[test]
    fn t154_cleanup_ops_and_components_skipped() {
        let mut g = Glyph {
            contours: vec![
                rectangle(Point::new(0.4, 0.3), Point::new(200.6, 200.2)),
                rectangle(Point::new(100.2, 100.1), Point::new(300.7, 300.9)),
            ],
            components: vec![Component {
                base: "a".into(),
                transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            }],
            ..Default::default()
        };
        let comp_before = g.components.clone();
        let rep = auto_cleanup(&mut g, None);
        assert_eq!(rep.skipped_components, 1);
        assert_eq!(g.components, comp_before);
        assert!(check_winding_ok(&g.contours));
        assert!(g
            .contours
            .iter()
            .flat_map(|c| &c.nodes)
            .all(|n| n.p == n.p.round()));
    }

    #[test]
    fn t155_eraser_cuts_h_stem_and_empty_noop() {
        let h_stem = vec![rectangle(Point::new(50.0, 0.0), Point::new(150.0, 700.0))];
        let cut = eraser_capsule(&[Point::new(0.0, 350.0), Point::new(220.0, 350.0)], 40.0).unwrap();
        let res = boolean_op(&h_stem, &[cut], BoolOp::Difference).unwrap();
        assert_eq!(res.len(), 2);
        assert!(res.iter().all(|c| c.closed));

        let miss = eraser_capsule(&[Point::new(400.0, 350.0), Point::new(500.0, 350.0)], 20.0).unwrap();
        let unchanged = boolean_op(&h_stem, &[miss], BoolOp::Difference).unwrap();
        assert_eq!(unchanged.len(), 1);
    }
}
