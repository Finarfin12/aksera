use crate::boolean::{bezpath_to_contours, boolean_op, normalize_winding, remove_overlap, BoolOp};
use crate::cleanup::{add_extrema, remove_redundant_points};
use crate::{Contour, Glyph, Node, Point};
use kurbo::{fit_to_bezpath, Affine, CurveFitSample, ParamCurveFit, Vec2};
use std::collections::HashMap;
use std::ops::Range;

fn perp_dist(p: Point, a: Point, b: Point) -> f64 {
    let ab = b - a;
    let len = ab.hypot();
    if len < 1e-9 {
        return p.distance(a);
    }
    ((p - a).cross(ab)).abs() / len
}

pub fn rdp_simplify(points: &[Point], tol: f64) -> Vec<Point> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let mut max_d = 0.0;
    let mut max_i = 0;
    let last = points.len() - 1;
    for i in 1..last {
        let d = perp_dist(points[i], points[0], points[last]);
        if d > max_d {
            max_d = d;
            max_i = i;
        }
    }
    if max_d > tol {
        let mut left = rdp_simplify(&points[..=max_i], tol);
        let right = rdp_simplify(&points[max_i..], tol);
        left.pop();
        left.extend(right);
        left
    } else {
        vec![points[0], points[last]]
    }
}

struct PolyCurve<'a> {
    pts: &'a [Point],
    cum: Vec<f64>,
    total: f64,
    closed: bool,
}

impl<'a> PolyCurve<'a> {
    fn new(pts: &'a [Point], closed: bool) -> Self {
        let mut cum = Vec::with_capacity(pts.len() + usize::from(closed));
        cum.push(0.0);
        let mut total = 0.0;
        for i in 0..pts.len().saturating_sub(1) {
            total += pts[i].distance(pts[i + 1]).max(1e-3);
            cum.push(total);
        }
        if closed && pts.len() >= 2 {
            total += pts.last().unwrap().distance(pts[0]).max(1e-3);
            cum.push(total);
        }
        Self {
            pts,
            cum,
            total: total.max(1e-3),
            closed,
        }
    }

    fn seg_at(&self, t: f64) -> (usize, f64) {
        let s = t.clamp(0.0, 1.0) * self.total;
        let segs = self.cum.len().saturating_sub(1);
        if segs == 0 {
            return (0, 0.0);
        }
        let mut idx = match self.cum.binary_search_by(|v| v.total_cmp(&s)) {
            Ok(i) => i.min(segs - 1),
            Err(i) => i.saturating_sub(1).min(segs - 1),
        };
        if idx >= segs {
            idx = segs - 1;
        }
        let s0 = self.cum[idx];
        let s1 = self.cum[idx + 1];
        let u = if (s1 - s0).abs() < 1e-9 {
            0.0
        } else {
            ((s - s0) / (s1 - s0)).clamp(0.0, 1.0)
        };
        (idx, u)
    }

    fn pt(&self, idx: usize) -> Point {
        self.pts[idx % self.pts.len()]
    }

    fn tangent_at_vertex(&self, vi: usize) -> Vec2 {
        let n = self.pts.len();
        let prev = if vi == 0 {
            if self.closed {
                self.pts[n - 1]
            } else {
                self.pts[0]
            }
        } else {
            self.pts[vi - 1]
        };
        let next = if vi + 1 >= n {
            if self.closed {
                self.pts[0]
            } else {
                self.pts[n - 1]
            }
        } else {
            self.pts[vi + 1]
        };
        let v = next - prev;
        let len = v.hypot();
        if len < 1e-9 {
            Vec2::new(1.0, 0.0)
        } else {
            v / len
        }
    }
}

impl ParamCurveFit for PolyCurve<'_> {
    fn sample_pt_tangent(&self, t: f64, _sign: f64) -> CurveFitSample {
        let (p, deriv) = self.sample_pt_deriv(t);
        CurveFitSample { p, tangent: deriv }
    }

    fn sample_pt_deriv(&self, t: f64) -> (Point, Vec2) {
        let (i, u) = self.seg_at(t);
        let p0 = self.pt(i);
        let p1 = self.pt(i + 1);
        let m0 = self.tangent_at_vertex(i);
        let m1 = self.tangent_at_vertex((i + 1) % self.pts.len());
        let p = p0.lerp(p1, u);
        let tang = m0.lerp(m1, u) * self.total;
        (p, tang)
    }

    fn break_cusp(&self, range: Range<f64>) -> Option<f64> {
        let segs = self.cum.len().saturating_sub(1);
        for i in 1..segs {
            let t = self.cum[i] / self.total;
            if t <= range.start + 1e-4 || t >= range.end - 1e-4 {
                continue;
            }
            let a = self.pt(i - 1);
            let b = self.pt(i);
            let c = self.pt(i + 1);
            let v1 = b - a;
            let v2 = c - b;
            let l1 = v1.hypot();
            let l2 = v2.hypot();
            if l1 > 1e-6 && l2 > 1e-6 {
                let cos_a = (v1.dot(v2) / (l1 * l2)).clamp(-1.0, 1.0);
                if cos_a < 0.0 {
                    return Some(t);
                }
            }
        }
        None
    }
}

/// Fits a freehand pencil stroke into smooth cubic Bezier nodes using `kurbo`.
pub fn fit_pencil_stroke(points: &[Point], smoothness: f64, close: bool) -> Option<Contour> {
    if points.len() < 2 {
        return None;
    }
    let tol = smoothness.clamp(0.5, 40.0);
    let mut input = points.to_vec();
    if close && input.len() >= 3 && input.first().unwrap().distance(*input.last().unwrap()) < tol * 2.0 {
        input.pop();
    }
    let simplified = if close && input.len() >= 6 {
        // Split closed ring at farthest point from start so RDP never degenerates to a zero-length chord.
        let p0 = input[0];
        let far_i = input
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.distance(p0).total_cmp(&b.distance(p0)))
            .map(|(i, _)| i)
            .unwrap_or(input.len() / 2)
            .clamp(1, input.len() - 2);
        let mut h1 = rdp_simplify(&input[..=far_i], tol * 0.2);
        let h2 = rdp_simplify(&input[far_i..], tol * 0.2);
        h1.pop();
        h1.extend(h2);
        h1
    } else {
        rdp_simplify(&input, tol * 0.2)
    };
    if simplified.len() < 2 || (close && simplified.len() < 3) {
        return None;
    }
    let poly = PolyCurve::new(&simplified, close);
    let accuracy = (tol * 1.2).max(1.0);
    let mut bez = fit_to_bezpath(&poly, accuracy);
    if close {
        bez.close_path();
    }
    let mut contours = bezpath_to_contours(&bez);
    if contours.is_empty() {
        // Fallback if curve fit collapsed a closed shape into 2 curve segments.
        bez = fit_to_bezpath(&poly, (accuracy * 0.35).max(0.8));
        if close {
            bez.close_path();
        }
        contours = bezpath_to_contours(&bez);
    }
    let mut c = contours.pop()?;
    c.closed = close;
    for n in &mut c.nodes {
        if n.incoming.is_some() && n.outgoing.is_some() {
            n.smooth = true;
        }
    }
    if c.nodes.len() < 2 || (close && c.nodes.len() < 3) {
        return None;
    }
    Some(c)
}

/// Expands a stroke polyline into a single closed contour of the given width.
pub fn stroke_to_shape(points: &[Point], width: f64, round_cap: bool) -> Option<Contour> {
    if points.len() < 2 || width <= 0.2 {
        return None;
    }
    let mut clean: Vec<Point> = Vec::with_capacity(points.len());
    for &p in points {
        if clean.last().is_none_or(|prev| prev.distance(p) > 0.5) {
            clean.push(p);
        }
    }
    if clean.len() < 2 {
        return None;
    }
    let half = width * 0.5;
    let n = clean.len();
    let mut left = Vec::with_capacity(n);
    let mut right = Vec::with_capacity(n);

    for i in 0..n {
        let dir = if i == 0 {
            clean[1] - clean[0]
        } else if i + 1 == n {
            clean[n - 1] - clean[n - 2]
        } else {
            let d1 = clean[i] - clean[i - 1];
            let d2 = clean[i + 1] - clean[i];
            let u1 = d1 / d1.hypot().max(1e-9);
            let u2 = d2 / d2.hypot().max(1e-9);
            let sum = u1 + u2;
            if sum.hypot() < 1e-4 {
                u1
            } else {
                sum
            }
        };
        let len = dir.hypot().max(1e-9);
        let u = dir / len;
        let perp = Vec2::new(-u.y, u.x);
        left.push(clean[i] + perp * half);
        right.push(clean[i] - perp * half);
    }

    let mut poly = Vec::new();
    poly.extend(left.iter().copied());
    if round_cap {
        let end_p = clean[n - 1];
        let d = clean[n - 1] - clean[n - 2];
        let perp = Vec2::new(-d.y, d.x) / d.hypot().max(1e-9);
        let start_ang = perp.y.atan2(perp.x);
        for k in 1..8 {
            let a = start_ang - std::f64::consts::PI * (k as f64 / 8.0);
            poly.push(end_p + Vec2::new(a.cos(), a.sin()) * half);
        }
    }
    poly.extend(right.into_iter().rev());
    if round_cap {
        let start_p = clean[0];
        let d = clean[1] - clean[0];
        let perp = Vec2::new(-d.y, d.x) / d.hypot().max(1e-9);
        let end_ang = (-perp).y.atan2((-perp).x);
        for k in 1..8 {
            let a = end_ang - std::f64::consts::PI * (k as f64 / 8.0);
            poly.push(start_p + Vec2::new(a.cos(), a.sin()) * half);
        }
    }

    let raw = Contour {
        nodes: poly.into_iter().map(Node::corner).collect(),
        closed: true,
    };
    let mut contours = remove_overlap(&[raw]).unwrap_or_default();
    normalize_winding(&mut contours);
    contours.into_iter().next()
}

/// Locks `b` relative to `a` to multiples of 15 degrees.
pub fn lock_angle_15(a: Point, b: Point) -> Point {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let dist = dx.hypot(dy);
    if dist < 1e-9 {
        return b;
    }
    let step = std::f64::consts::PI / 12.0; // 15 degrees
    let angle = (dy.atan2(dx) / step).round() * step;
    Point::new(a.x + dist * angle.cos(), a.y + dist * angle.sin())
}

/// Cuts closed contours in `glyph` along the infinite line passing through `a` and `b`.
pub fn knife_cut(glyph: &mut Glyph, a: Point, b: Point) -> bool {
    let d = b - a;
    let len = d.hypot();
    if len < 1.0 {
        return false;
    }
    let Some(bounds) = glyph.bounds() else {
        return false;
    };
    let u = d / len;
    let perp = Vec2::new(-u.y, u.x);
    let span = bounds.width().max(bounds.height()).max(2000.0) * 4.0 + 4000.0;
    let mid = a.lerp(b, 0.5);
    let p0 = mid - u * span;
    let p1 = mid + u * span;

    let left_half = [Contour {
        nodes: vec![
            Node::corner(p0),
            Node::corner(p1),
            Node::corner(p1 + perp * span),
            Node::corner(p0 + perp * span),
        ],
        closed: true,
    }];
    let right_half = [Contour {
        nodes: vec![
            Node::corner(p1),
            Node::corner(p0),
            Node::corner(p0 - perp * span),
            Node::corner(p1 - perp * span),
        ],
        closed: true,
    }];

    let closed_only: Vec<Contour> = glyph.contours.iter().filter(|c| c.closed).cloned().collect();
    if closed_only.is_empty() {
        return false;
    }
    let Ok(left_res) = boolean_op(&closed_only, &left_half, BoolOp::Intersection) else {
        return false;
    };
    let Ok(right_res) = boolean_op(&closed_only, &right_half, BoolOp::Intersection) else {
        return false;
    };
    if left_res.is_empty() || right_res.is_empty() {
        return false;
    }
    let open_only: Vec<Contour> = glyph.contours.iter().filter(|c| !c.closed).cloned().collect();
    glyph.contours = left_res;
    glyph.contours.extend(right_res);
    glyph.contours.extend(open_only);
    normalize_winding(&mut glyph.contours);
    true
}

/// Traces dark pixels (`luma <= threshold`) into smooth closed contours using Marching Squares + `kurbo`.
pub fn trace_bitmap(
    width: usize,
    height: usize,
    luma: &[u8],
    threshold: u8,
    transform: [f64; 6],
) -> Vec<Contour> {
    if width < 2 || height < 2 || luma.len() < width * height {
        return Vec::new();
    }
    let dark = |x: isize, y: isize| -> bool {
        if x < 0 || y < 0 || x >= width as isize || y >= height as isize {
            return false;
        }
        luma[y as usize * width + x as usize] <= threshold
    };

    // Quantized edge endpoints in 2x integer grid to avoid floating-point key mismatch.
    type QPt = (i32, i32);
    let mut adj: HashMap<QPt, Vec<QPt>> = HashMap::new();
    let mut add_seg = |a: QPt, b: QPt| {
        if a != b {
            adj.entry(a).or_default().push(b);
            adj.entry(b).or_default().push(a);
        }
    };

    for y in -1..(height as isize) {
        for x in -1..(width as isize) {
            let tl = dark(x, y);
            let tr = dark(x + 1, y);
            let br = dark(x + 1, y + 1);
            let bl = dark(x, y + 1);
            let mask = (u8::from(tl) << 3)
                | (u8::from(tr) << 2)
                | (u8::from(br) << 1)
                | u8::from(bl);
            let cx = (x as i32) * 2 + 1;
            let cy = (y as i32) * 2 + 1;
            let top = (cx + 1, cy);
            let right = (cx + 2, cy + 1);
            let bottom = (cx + 1, cy + 2);
            let left = (cx, cy + 1);
            match mask {
                0 | 15 => {}
                1 | 14 => add_seg(left, bottom),
                2 | 13 => add_seg(bottom, right),
                3 | 12 => add_seg(left, right),
                4 | 11 => add_seg(top, right),
                5 => {
                    add_seg(left, top);
                    add_seg(bottom, right);
                }
                6 | 9 => add_seg(top, bottom),
                7 | 8 => add_seg(left, top),
                10 => {
                    add_seg(left, bottom);
                    add_seg(top, right);
                }
                _ => {}
            }
        }
    }

    let mut used_edges: std::collections::HashSet<(QPt, QPt)> = std::collections::HashSet::new();
    let mut loops: Vec<Vec<QPt>> = Vec::new();
    let mut starts: Vec<QPt> = adj.keys().copied().collect();
    starts.sort_unstable();

    for start in starts {
        let Some(nbrs) = adj.get(&start) else { continue };
        for &first_next in nbrs {
            let edge_key = if start < first_next {
                (start, first_next)
            } else {
                (first_next, start)
            };
            if used_edges.contains(&edge_key) {
                continue;
            }
            let mut ring = vec![start];
            let mut prev = start;
            let mut cur = first_next;
            used_edges.insert(edge_key);
            while cur != start {
                ring.push(cur);
                let Some(nexts) = adj.get(&cur) else { break };
                let mut picked = None;
                for &cand in nexts {
                    if cand == prev && nexts.len() > 1 {
                        continue;
                    }
                    let ek = if cur < cand { (cur, cand) } else { (cand, cur) };
                    if !used_edges.contains(&ek) {
                        used_edges.insert(ek);
                        picked = Some(cand);
                        break;
                    }
                }
                let Some(nxt) = picked else { break };
                prev = cur;
                cur = nxt;
                if ring.len() > width * height * 4 {
                    break;
                }
            }
            if ring.len() >= 4 {
                loops.push(ring);
            }
        }
    }

    let aff = Affine::new(transform);
    let mut out_contours = Vec::new();
    for ring in loops {
        let pts: Vec<Point> = ring
            .into_iter()
            .map(|(qx, qy)| {
                let ix = qx as f64 * 0.5;
                // UFO image coordinates have Y pointing up, while pixel row 0 is at the top.
                let iy = (height as f64) - (qy as f64 * 0.5);
                aff * Point::new(ix, iy)
            })
            .collect();
        if let Some(c) = fit_pencil_stroke(&pts, 3.0, true) {
            out_contours.push(c);
        }
    }

    let mut g = Glyph {
        contours: out_contours,
        ..Default::default()
    };
    if !g.contours.is_empty() {
        normalize_winding(&mut g.contours);
        if let Ok(c) = remove_overlap(&g.contours) {
            g.contours = c;
        }
        normalize_winding(&mut g.contours);
        add_extrema(&mut g, None);
        remove_redundant_points(&mut g, None);
    }
    g.contours
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::{check_glyph, Severity};
    use crate::ellipse;

    #[test]
    fn t159_pencil_circle_and_open_curve() {
        let mut circle = Vec::new();
        for i in 0..=48 {
            let a = (i as f64 / 48.0) * std::f64::consts::TAU;
            circle.push(Point::new(300.0 + 180.0 * a.cos(), 250.0 + 180.0 * a.sin()));
        }
        let c_coarse = fit_pencil_stroke(&circle, 10.0, true).unwrap();
        assert!(c_coarse.closed);
        assert!(c_coarse.nodes.len() <= 12, "nodes={}", c_coarse.nodes.len());

        let open_pts: Vec<Point> = (0..30)
            .map(|i| {
                let x = 50.0 + i as f64 * 15.0;
                let y = 200.0 + (i as f64 * 0.25).sin() * 80.0;
                Point::new(x, y)
            })
            .collect();
        let c_fine = fit_pencil_stroke(&open_pts, 1.5, false).unwrap();
        let c_smooth = fit_pencil_stroke(&open_pts, 12.0, false).unwrap();
        assert!(!c_fine.closed);
        assert!(!c_smooth.closed);
        assert!(c_smooth.nodes.len() <= c_fine.nodes.len());
    }

    #[test]
    fn t160_stem_brush_width_and_caps() {
        let pts = vec![Point::new(100.0, 50.0), Point::new(100.0, 650.0)];
        let flat = stroke_to_shape(&pts, 80.0, false).unwrap();
        assert!(flat.closed);
        let g = Glyph {
            contours: vec![flat],
            ..Default::default()
        };
        let b = g.bounds().unwrap();
        assert!((b.width() - 80.0).abs() <= 1.0);

        let round = stroke_to_shape(&pts, 80.0, true).unwrap();
        assert!(round.closed);
        assert!(round.nodes.len() > 8);
    }

    #[test]
    fn t161_knife_cuts_o_into_two_closed_halves() {
        let mut o = Glyph {
            width: 600.0,
            ..Default::default()
        };
        o.contours.push(ellipse((50.0, 0.0).into(), (550.0, 500.0).into()));
        let mut inner = ellipse((160.0, 100.0).into(), (440.0, 400.0).into());
        inner.nodes.reverse();
        for n in &mut inner.nodes {
            std::mem::swap(&mut n.incoming, &mut n.outgoing);
        }
        o.contours.push(inner);

        assert!(knife_cut(&mut o, Point::new(0.0, 250.0), Point::new(600.0, 250.0)));
        assert_eq!(o.contours.len(), 2);
        assert!(o.contours.iter().all(|c| c.closed));
        assert!(check_glyph("o", &o, &[])
            .iter()
            .all(|f| f.severity != Severity::Error));
    }

    #[test]
    fn t162_trace_bitmap_produces_clean_closed_contours() {
        let w = 64usize;
        let h = 64usize;
        let mut luma = vec![255u8; w * h];
        for y in 16..48 {
            for x in 16..48 {
                luma[y * w + x] = 0;
            }
        }
        let contours = trace_bitmap(w, h, &luma, 128, [10.0, 0.0, 0.0, 10.0, 0.0, 0.0]);
        assert!(!contours.is_empty());
        assert!(contours.iter().all(|c| c.closed));
        let g = Glyph {
            contours,
            ..Default::default()
        };
        assert!(check_glyph("box", &g, &[])
            .iter()
            .all(|f| f.severity != Severity::Error));
    }
}
