use crate::boolean::{boolean_op, normalize_winding, remove_overlap, BoolOp};
use crate::cleanup::{add_extrema, remove_redundant_points};
use crate::{Contour, Glyph, Node, Point};
use kurbo::{Affine, ParamCurve, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleScope {
    ThisGlyph,
    SelectedGlyphs,
    AllGlyphs,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StyleEffect {
    Bolden { delta: f64 },
    Slant { degrees: f64 },
    ScaleWidth { percent: f64 },
    RoundCorners { radius: f64 },
    Outline { thickness: f64 },
    Shadow { dx: f64, dy: f64 },
    InkTrap { depth: f64 },
    StrokeToShape { width: f64, round_cap: bool },
}

fn flatten_contour(c: &Contour, steps_per_curve: usize) -> Vec<Point> {
    let mut pts = Vec::new();
    let segs = c.segments();
    for i in 0..segs {
        let Some(b) = c.curve(i) else { continue };
        let next = (i + 1) % c.nodes.len();
        let curved = c.nodes[i].outgoing.is_some() || c.nodes[next].incoming.is_some();
        let steps = if curved { steps_per_curve } else { 1 };
        if i == 0 {
            pts.push(b.p0);
        }
        for k in 1..=steps {
            let p = b.eval(k as f64 / steps as f64);
            if pts.last().is_none_or(|prev| prev.distance(p) > 1e-4) {
                pts.push(p);
            }
        }
    }
    if c.closed && pts.len() >= 2 && pts.first().unwrap().distance(*pts.last().unwrap()) < 1e-4 {
        pts.pop();
    }
    pts
}

fn signed_area_pts(pts: &[Point]) -> f64 {
    if pts.len() < 3 {
        return 0.0;
    }
    let mut area = 0.0;
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        area += a.x * b.y - b.x * a.y;
    }
    area * 0.5
}

fn line_intersect_offset(p0: Point, d0: Vec2, p1: Point, d1: Vec2) -> Option<Point> {
    let denom = d0.cross(d1);
    if denom.abs() < 1e-7 {
        return None;
    }
    let t = (p1 - p0).cross(d1) / denom;
    Some(p0 + d0 * t)
}

/// Offsets a closed polygon outward (`amount > 0`) or inward (`amount < 0`),
/// assuming CCW outer contours and CW inner holes (standard UFO winding).
pub fn offset_closed_contour(c: &Contour, amount: f64) -> Option<Contour> {
    if !c.closed || amount.abs() < 1e-5 {
        return Some(c.clone());
    }
    let pts = flatten_contour(c, 16);
    if pts.len() < 3 {
        return None;
    }
    // For CCW (area > 0), outward normal of edge d = (dx, dy) is (dy, -dx).
    // For CW (area < 0), outward normal (into the hole when amount > 0) is also (dy, -dx)
    // because CW traverses holes clockwise so right-hand normal points inward into the hole!
    // Wait: for CCW outer, right-hand normal (dy, -dx) points OUTSIDE.
    // For CW hole, right-hand normal (dy, -dx) points INTO the hole (shrinking the hole, i.e. thickening the stroke).
    // Therefore right-hand normal (dy, -dx) * amount ALWAYS thickens for amount > 0 and thins for amount < 0!
    let n = pts.len();
    let mut out_pts = Vec::with_capacity(n);
    let mut edges: Vec<(Point, Vec2)> = Vec::with_capacity(n);
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        let d = b - a;
        let len = d.hypot();
        if len < 1e-6 {
            continue;
        }
        let dir = d / len;
        let normal = Vec2::new(dir.y, -dir.x);
        edges.push((a + normal * amount, dir));
    }
    if edges.len() < 3 {
        return None;
    }
    let m = edges.len();
    for i in 0..m {
        let (p0, d0) = edges[(i + m - 1) % m];
        let (p1, d1) = edges[i];
        let p = match line_intersect_offset(p0, d0, p1, d1) {
            Some(hit) if hit.distance(p1) <= amount.abs() * 4.0 + 10.0 => hit,
            _ => {
                // Bevel fallback on sharp spikes
                out_pts.push(p0 + d0 * 0.0);
                p1
            }
        };
        if out_pts.last().is_none_or(|prev: &Point| prev.distance(p) > 1e-3) {
            out_pts.push(p);
        }
    }
    if out_pts.len() < 3 {
        return None;
    }
    if signed_area_pts(&out_pts) * signed_area_pts(&pts) <= 0.0 {
        return None;
    }
    Some(Contour {
        nodes: out_pts.into_iter().map(Node::corner).collect(),
        closed: true,
    })
}

fn offset_glyph(glyph: &Glyph, amount: f64) -> Glyph {
    let mut base = glyph.clone();
    if base.contours.iter().any(|c| c.closed) {
        normalize_winding(&mut base.contours);
    }
    let mut outers = Vec::new();
    let mut inners = Vec::new();
    let mut open = Vec::new();
    for c in &base.contours {
        if !c.closed {
            open.push(c.clone());
            continue;
        }
        let pts = flatten_contour(c, 8);
        let area = signed_area_pts(&pts);
        if let Some(oc) = offset_closed_contour(c, amount) {
            if area >= 0.0 {
                outers.push(oc);
            } else {
                inners.push(oc);
            }
        }
    }
    let mut result = Glyph {
        contours: Vec::new(),
        width: glyph.width,
        components: glyph.components.clone(),
        anchors: glyph.anchors.clone(),
    };
    if !outers.is_empty() {
        let outer_c = remove_overlap(&outers).unwrap_or(outers);
        if !inners.is_empty() {
            // Subtract inner holes (reversed to positive winding for Difference).
            let inner_raw: Vec<Contour> = inners
                .into_iter()
                .map(|mut c| {
                    c.nodes.reverse();
                    for n in &mut c.nodes {
                        std::mem::swap(&mut n.incoming, &mut n.outgoing);
                    }
                    c
                })
                .collect();
            let inner_c = remove_overlap(&inner_raw).unwrap_or(inner_raw);
            if let Ok(diff) = boolean_op(&outer_c, &inner_c, BoolOp::Difference) {
                result.contours.extend(diff);
            } else {
                result.contours.extend(outer_c);
            }
        } else {
            result.contours.extend(outer_c);
        }
    }
    result.contours.extend(open);
    result
}

fn auto_cleanup_style(glyph: &mut Glyph) {
    let closed: Vec<Contour> = glyph.contours.iter().filter(|c| c.closed).cloned().collect();
    if !closed.is_empty() {
        let mut cleaned = remove_overlap(&closed).unwrap_or(closed);
        normalize_winding(&mut cleaned);
        let open: Vec<Contour> = glyph.contours.iter().filter(|c| !c.closed).cloned().collect();
        glyph.contours = cleaned;
        glyph.contours.extend(open);
    }
    add_extrema(glyph, None);
    remove_redundant_points(glyph, None);
}

fn round_corners_contour(c: &Contour, radius: f64) -> Contour {
    if radius <= 0.1 || c.nodes.len() < 3 {
        return c.clone();
    }
    let n = c.nodes.len();
    let mut new_nodes = Vec::new();
    let k_bezier = 0.5522847498;
    for i in 0..n {
        let node = &c.nodes[i];
        let is_endpoint = !c.closed && (i == 0 || i + 1 == n);
        if is_endpoint || node.incoming.is_some() || node.outgoing.is_some() {
            new_nodes.push(node.clone());
            continue;
        }
        let prev = &c.nodes[(i + n - 1) % n];
        let next = &c.nodes[(i + 1) % n];
        if prev.outgoing.is_some() || next.incoming.is_some() {
            new_nodes.push(node.clone());
            continue;
        }
        let v_in = prev.p - node.p;
        let v_out = next.p - node.p;
        let l_in = v_in.hypot();
        let l_out = v_out.hypot();
        if l_in < 1e-3 || l_out < 1e-3 {
            new_nodes.push(node.clone());
            continue;
        }
        let u_in = v_in / l_in;
        let u_out = v_out / l_out;
        let cos_a = u_in.dot(u_out).clamp(-1.0, 1.0);
        let angle_deg = cos_a.acos().to_degrees();
        if angle_deg >= 160.0 || angle_deg <= 5.0 {
            new_nodes.push(node.clone());
            continue;
        }
        let d = radius.min(l_in * 0.45).min(l_out * 0.45);
        if d < 0.5 {
            new_nodes.push(node.clone());
            continue;
        }
        let p_a = node.p + u_in * d;
        let p_b = node.p + u_out * d;
        let mut na = Node::corner(p_a);
        na.outgoing = Some(p_a.lerp(node.p, k_bezier));
        na.smooth = true;
        let mut nb = Node::corner(p_b);
        nb.incoming = Some(p_b.lerp(node.p, k_bezier));
        nb.smooth = true;
        new_nodes.push(na);
        new_nodes.push(nb);
    }
    Contour {
        nodes: new_nodes,
        closed: c.closed,
    }
}

fn apply_ink_trap(glyph: &mut Glyph, depth: f64) {
    if depth <= 0.1 {
        return;
    }
    normalize_winding(&mut glyph.contours);
    for c in &mut glyph.contours {
        if !c.closed || c.nodes.len() < 3 {
            continue;
        }
        let pts: Vec<Point> = c.nodes.iter().map(|n| n.p).collect();
        let area = signed_area_pts(&pts);
        let sign = if area >= 0.0 { 1.0 } else { -1.0 };
        let n = c.nodes.len();
        let mut out = Vec::new();
        for i in 0..n {
            let cur = &c.nodes[i];
            if cur.incoming.is_some() || cur.outgoing.is_some() {
                out.push(cur.clone());
                continue;
            }
            let prev = &c.nodes[(i + n - 1) % n];
            let next = &c.nodes[(i + 1) % n];
            let v1 = cur.p - prev.p;
            let v2 = next.p - cur.p;
            let l1 = v1.hypot();
            let l2 = v2.hypot();
            if l1 < 2.0 || l2 < 2.0 {
                out.push(cur.clone());
                continue;
            }
            let u1 = v1 / l1;
            let u2 = v2 / l2;
            // Reflex (inner) corner for CCW has cross(u1, u2) < 0.
            let cross = u1.cross(u2) * sign;
            let dot = (-u1).dot(u2).clamp(-1.0, 1.0);
            let inner_deg = dot.acos().to_degrees();
            if cross < -0.1 && inner_deg < 110.0 {
                let d = depth.min(l1 * 0.4).min(l2 * 0.4);
                let bis = -u1 + u2;
                let bis_len = bis.hypot();
                if bis_len > 1e-4 {
                    let b_dir = -bis / bis_len; // into the body
                    let p_left = cur.p - u1 * (d * 0.55);
                    let p_tip = cur.p + b_dir * d;
                    let p_right = cur.p + u2 * (d * 0.55);
                    out.push(Node::corner(p_left));
                    out.push(Node::corner(p_tip));
                    out.push(Node::corner(p_right));
                    continue;
                }
            }
            out.push(cur.clone());
        }
        c.nodes = out;
    }
}

pub fn apply_style_effect(glyph: &mut Glyph, effect: StyleEffect) {
    match effect {
        StyleEffect::Bolden { delta } => {
            if delta.abs() < 1e-4 {
                return;
            }
            let Some(old_b) = glyph.bounds() else {
                return;
            };
            let lsb = old_b.x0;
            let rsb = glyph.width - old_b.x1;
            let mut next = offset_glyph(glyph, delta);
            auto_cleanup_style(&mut next);
            if let Some(new_b) = next.bounds() {
                let dx = lsb - new_b.x0;
                next.translate(dx, 0.0);
                next.width = (new_b.width() + lsb + rsb).max(1.0);
            }
            *glyph = next;
        }
        StyleEffect::Slant { degrees } => {
            if degrees.abs() < 1e-4 {
                return;
            }
            let rad = degrees.clamp(-30.0, 30.0).to_radians();
            let k = rad.tan();
            // Pivot at baseline (y = 0).
            glyph.transform(Affine::new([1.0, 0.0, k, 1.0, 0.0, 0.0]));
            auto_cleanup_style(glyph);
        }
        StyleEffect::ScaleWidth { percent } => {
            let s = (percent / 100.0).clamp(0.5, 2.0);
            if (s - 1.0).abs() < 1e-4 {
                return;
            }
            let cx = glyph.width * 0.5;
            let aff = Affine::translate((cx, 0.0))
                * Affine::scale_non_uniform(s, 1.0)
                * Affine::translate((-cx, 0.0));
            glyph.transform(aff);
            glyph.width = (glyph.width * s).max(1.0);
            auto_cleanup_style(glyph);
        }
        StyleEffect::RoundCorners { radius } => {
            if radius <= 0.1 {
                return;
            }
            for c in &mut glyph.contours {
                *c = round_corners_contour(c, radius.clamp(0.0, 200.0));
            }
            auto_cleanup_style(glyph);
        }
        StyleEffect::Outline { thickness } => {
            let t = thickness.clamp(1.0, 200.0);
            let outer = offset_glyph(glyph, t * 0.5);
            let inner = offset_glyph(glyph, -t * 0.5);
            if let Ok(contours) = boolean_op(&outer.contours, &inner.contours, BoolOp::Difference) {
                let mut outlined = Glyph {
                    contours,
                    width: glyph.width,
                    components: glyph.components.clone(),
                    anchors: glyph.anchors.clone(),
                };
                auto_cleanup_style(&mut outlined);
                *glyph = outlined;
            }
        }
        StyleEffect::Shadow { dx, dy } => {
            if dx.abs() < 1e-4 && dy.abs() < 1e-4 {
                return;
            }
            let mut copy = glyph.clone();
            copy.translate(dx, dy);
            if let Ok(contours) = boolean_op(&glyph.contours, &copy.contours, BoolOp::Union) {
                let mut merged = Glyph {
                    contours,
                    width: glyph.width,
                    components: glyph.components.clone(),
                    anchors: glyph.anchors.clone(),
                };
                auto_cleanup_style(&mut merged);
                *glyph = merged;
            }
        }
        StyleEffect::InkTrap { depth } => {
            apply_ink_trap(glyph, depth.clamp(0.0, 100.0));
            auto_cleanup_style(glyph);
        }
        StyleEffect::StrokeToShape { width, round_cap } => {
            let w = width.clamp(1.0, 200.0);
            let mut closed_contours = Vec::new();
            let mut expanded = Vec::new();
            for c in &glyph.contours {
                if c.closed {
                    closed_contours.push(c.clone());
                } else {
                    let pts = flatten_contour(c, 16);
                    if let Some(shape) = crate::freehand::stroke_to_shape(&pts, w, round_cap) {
                        expanded.push(shape);
                    }
                }
            }
            if expanded.is_empty() {
                return;
            }
            let mut next = Glyph {
                contours: closed_contours,
                width: glyph.width,
                components: glyph.components.clone(),
                anchors: glyph.anchors.clone(),
            };
            next.contours.extend(expanded);
            auto_cleanup_style(&mut next);
            *glyph = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::{check_glyph, Severity};
    use crate::rectangle;

    fn sample_h() -> Glyph {
        let mut g = Glyph {
            width: 600.0,
            ..Default::default()
        };
        g.contours.push(rectangle((100.0, 0.0).into(), (200.0, 700.0).into()));
        g.contours.push(rectangle((400.0, 0.0).into(), (500.0, 700.0).into()));
        g.contours.push(rectangle((150.0, 300.0).into(), (450.0, 400.0).into()));
        if let Ok(c) = remove_overlap(&g.contours) {
            g.contours = c;
        }
        normalize_winding(&mut g.contours);
        g
    }

    #[test]
    fn t57_t157_style_easy_effects_keep_bearings_and_clean() {
        let h = sample_h();
        let orig_b = h.bounds().unwrap();
        let lsb = orig_b.x0;
        let rsb = h.width - orig_b.x1;

        let mut bold = h.clone();
        apply_style_effect(&mut bold, StyleEffect::Bolden { delta: 20.0 });
        let bb = bold.bounds().unwrap();
        assert!((bb.x0 - lsb).abs() < 1.5);
        assert!(((bold.width - bb.x1) - rsb).abs() < 1.5);
        assert!(bb.width() > orig_b.width() + 30.0);
        let errs: Vec<_> = check_glyph("H", &bold, &[])
            .into_iter()
            .filter(|f| f.severity == Severity::Error)
            .collect();
        assert!(errs.is_empty(), "errors: {errs:?}");

        let mut slant = h.clone();
        apply_style_effect(&mut slant, StyleEffect::Slant { degrees: 12.0 });
        let sb = slant.bounds().unwrap();
        assert!(sb.x1 > orig_b.x1 + 50.0);
        assert!(check_glyph("H", &slant, &[])
            .iter()
            .all(|f| f.severity != Severity::Error));

        let mut wide = h.clone();
        apply_style_effect(&mut wide, StyleEffect::ScaleWidth { percent: 120.0 });
        assert!((wide.width - 720.0).abs() < 1e-4);

        let mut rounded = h.clone();
        apply_style_effect(&mut rounded, StyleEffect::RoundCorners { radius: 30.0 });
        assert!(rounded.node_count() > h.node_count());
        assert!(check_glyph("H", &rounded, &[])
            .iter()
            .all(|f| f.severity != Severity::Error));
    }

    #[test]
    fn t158_style_pro_effects_valid_closed_and_clean() {
        let h = sample_h();

        let mut outlined = h.clone();
        apply_style_effect(&mut outlined, StyleEffect::Outline { thickness: 20.0 });
        assert!(outlined.contours.len() >= 2);
        assert!(outlined.contours.iter().all(|c| c.closed));
        assert!(check_glyph("H", &outlined, &[])
            .iter()
            .all(|f| f.severity != Severity::Error));

        let mut shadow = h.clone();
        apply_style_effect(&mut shadow, StyleEffect::Shadow { dx: 30.0, dy: -30.0 });
        assert!(shadow.contours.iter().all(|c| c.closed));
        assert!(check_glyph("H", &shadow, &[])
            .iter()
            .all(|f| f.severity != Severity::Error));

        let mut trap = h.clone();
        apply_style_effect(&mut trap, StyleEffect::InkTrap { depth: 15.0 });
        assert!(trap.contours.iter().all(|c| c.closed));
        assert!(check_glyph("H", &trap, &[])
            .iter()
            .all(|f| f.severity != Severity::Error));

        let mut open = Glyph {
            width: 600.0,
            ..Default::default()
        };
        open.contours.push(Contour {
            nodes: vec![
                Node::corner((100.0, 0.0).into()),
                Node::corner((100.0, 700.0).into()),
            ],
            closed: false,
        });
        apply_style_effect(
            &mut open,
            StyleEffect::StrokeToShape {
                width: 40.0,
                round_cap: false,
            },
        );
        assert_eq!(open.contours.len(), 1);
        assert!(open.contours[0].closed);
        let b = open.bounds().unwrap();
        assert!((b.width() - 40.0).abs() < 1.5);
    }
}
