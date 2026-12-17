use crate::{Contour, Glyph, Node, Point};
use kurbo::{ParamCurve, ParamCurveExtrema};

/// Locks segment endpoint `b` relative to `a` to multiples of 45 degrees (0, 45, 90, ...).
pub fn lock_angle_45(a: Point, b: Point) -> Point {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let dist = dx.hypot(dy);
    if dist < 1e-9 {
        return b;
    }
    let angle = dy.atan2(dx);
    let step = std::f64::consts::FRAC_PI_4;
    let snapped = (angle / step).round() * step;
    Point::new(a.x + dist * snapped.cos(), a.y + dist * snapped.sin())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeasureSpan {
    pub a: Point,
    pub b: Point,
    pub thickness: f64,
}

fn seg_intersect(a: Point, b: Point, c: Point, d: Point) -> Option<f64> {
    let r = b - a;
    let s = d - c;
    let denom = r.cross(s);
    if denom.abs() < 1e-9 {
        return None;
    }
    let ca = c - a;
    let t = ca.cross(s) / denom;
    let u = ca.cross(r) / denom;
    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
        Some(t)
    } else {
        None
    }
}

/// Returns sorted intersection parameters `t` in `[0, 1]` along `a -> b`.
pub fn measure_intersections(glyph: &Glyph, a: Point, b: Point) -> Vec<Point> {
    let len = a.distance(b);
    if len < 1e-6 {
        return vec![];
    }
    let mut ts = Vec::new();
    for c in &glyph.contours {
        for i in 0..c.segments() {
            let Some(curve) = c.curve(i) else { continue };
            let next = (i + 1) % c.nodes.len();
            let curved = c.nodes[i].outgoing.is_some() || c.nodes[next].incoming.is_some();
            let steps = if curved { 64 } else { 1 };
            let mut p0 = curve.p0;
            for k in 1..=steps {
                let p1 = curve.eval(k as f64 / steps as f64);
                if let Some(t) = seg_intersect(a, b, p0, p1) {
                    ts.push(t);
                }
                p0 = p1;
            }
        }
    }
    ts.sort_by(f64::total_cmp);
    let min_dt = (0.5 / len).max(1e-4);
    let mut dedup: Vec<f64> = Vec::new();
    for t in ts {
        if dedup.last().is_none_or(|&prev| (t - prev).abs() > min_dt) {
            dedup.push(t);
        }
    }
    dedup.into_iter().map(|t| a.lerp(b, t)).collect()
}

/// Pairs consecutive intersections along `a -> b` to report stem thicknesses.
pub fn measure_spans(glyph: &Glyph, a: Point, b: Point) -> Vec<MeasureSpan> {
    let hits = measure_intersections(glyph, a, b);
    hits.chunks_exact(2)
        .map(|pair| MeasureSpan {
            a: pair[0],
            b: pair[1],
            thickness: pair[0].distance(pair[1]),
        })
        .collect()
}

/// Mirrors a point horizontally across vertical axis `x = axis_x`.
pub fn mirror_point(p: Point, axis_x: f64) -> Point {
    Point::new(2.0 * axis_x - p.x, p.y)
}

/// Mirrors a contour horizontally across `x = axis_x` and reverses winding to keep orientation.
pub fn mirror_contour(c: &Contour, axis_x: f64) -> Contour {
    let mut nodes: Vec<Node> = c
        .nodes
        .iter()
        .rev()
        .map(|n| Node {
            p: mirror_point(n.p, axis_x),
            incoming: n.outgoing.map(|h| mirror_point(h, axis_x)),
            outgoing: n.incoming.map(|h| mirror_point(h, axis_x)),
            smooth: n.smooth,
        })
        .collect();
    if nodes.is_empty() {
        return Contour::default();
    }
    let _ = &mut nodes;
    Contour {
        nodes,
        closed: c.closed,
    }
}

/// Builds a single closed symmetric contour from an open half-contour across `x = axis_x`.
/// Points already on the axis (within `tol`) are not duplicated.
pub fn close_mirrored_contour(c: &Contour, axis_x: f64, tol: f64) -> Contour {
    if c.nodes.is_empty() {
        return Contour::default();
    }
    let mut nodes = c.nodes.clone();
    let mirrored: Vec<Node> = c
        .nodes
        .iter()
        .rev()
        .enumerate()
        .filter(|(idx, n)| {
            let on_axis = (n.p.x - axis_x).abs() <= tol;
            let is_end = *idx == 0;
            let is_start = *idx + 1 == c.nodes.len();
            !(on_axis && (is_end || is_start))
        })
        .map(|(_, n)| Node {
            p: mirror_point(n.p, axis_x),
            incoming: n.outgoing.map(|h| mirror_point(h, axis_x)),
            outgoing: n.incoming.map(|h| mirror_point(h, axis_x)),
            smooth: n.smooth,
        })
        .collect();

    // If first/last point stayed on axis, merge incoming/outgoing handle from its mirror.
    if let (Some(last), Some(rev_last)) = (nodes.last_mut(), c.nodes.last()) {
        if (rev_last.p.x - axis_x).abs() <= tol {
            last.outgoing = rev_last.incoming.map(|h| mirror_point(h, axis_x));
        }
    }
    if let (Some(first), Some(rev_first)) = (nodes.first_mut(), c.nodes.first()) {
        if (rev_first.p.x - axis_x).abs() <= tol {
            first.incoming = rev_first.outgoing.map(|h| mirror_point(h, axis_x));
        }
    }
    nodes.extend(mirrored);
    let closed = nodes.len() >= 3;
    Contour { nodes, closed }
}

/// Finds a partner node mirrored across `axis_x` within `tol`, excluding `(c_idx, n_idx)`.
pub fn find_mirror_node(
    glyph: &Glyph,
    c_idx: usize,
    n_idx: usize,
    axis_x: f64,
    tol: f64,
) -> Option<(usize, usize)> {
    let target = glyph.contours.get(c_idx)?.nodes.get(n_idx)?;
    if (target.p.x - axis_x).abs() <= tol {
        return None;
    }
    let want = mirror_point(target.p, axis_x);
    let mut best: Option<(usize, usize, f64)> = None;
    for (ci, c) in glyph.contours.iter().enumerate() {
        for (ni, n) in c.nodes.iter().enumerate() {
            if ci == c_idx && ni == n_idx {
                continue;
            }
            let d = n.p.distance(want);
            if d <= tol && best.is_none_or(|(_, _, old)| d < old) {
                best = Some((ci, ni, d));
            }
        }
    }
    best.map(|(c, n, _)| (c, n))
}

#[derive(Clone, Copy, Debug)]
pub struct OvershootBands {
    pub baseline: f64,
    pub x_height: f64,
    pub cap_height: f64,
    pub width: f64,
}

impl OvershootBands {
    /// Returns `(y_min, y_max)` for the three horizontal overshoot zones.
    pub fn zones(self) -> [(f64, f64); 3] {
        [
            (self.baseline - self.width, self.baseline),
            (self.x_height, self.x_height + self.width),
            (self.cap_height, self.cap_height + self.width),
        ]
    }
}

/// Detects curved vertical extrema near baseline, x-height, or cap-height that fall outside
/// their overshoot bands. Straight segments are ignored.
pub fn overshoot_warnings(glyph: &Glyph, bands: OvershootBands) -> Vec<Point> {
    if bands.width <= 0.0 {
        return vec![];
    }
    let near = (bands.width * 3.0).max(40.0);
    let mut warnings = Vec::new();
    for c in &glyph.contours {
        for i in 0..c.segments() {
            let next = (i + 1) % c.nodes.len();
            let curved = c.nodes[i].outgoing.is_some() || c.nodes[next].incoming.is_some();
            if !curved {
                continue;
            }
            let Some(curve) = c.curve(i) else { continue };
            let mut ts = curve.extrema();
            ts.push(0.0);
            ts.push(1.0);
            for t in ts {
                let p = curve.eval(t);
                // Check whether `p` is a local vertical extremum on this curved segment.
                let eps = 0.01;
                let y_prev = curve.eval((t - eps).max(0.0)).y;
                let y_next = curve.eval((t + eps).min(1.0)).y;
                let is_min = (t > 0.0 && t < 1.0 && p.y <= y_prev && p.y <= y_next)
                    || ((t == 0.0 || t == 1.0) && p.y < curve.eval(if t == 0.0 { eps } else { 1.0 - eps }).y);
                let is_max = (t > 0.0 && t < 1.0 && p.y >= y_prev && p.y >= y_next)
                    || ((t == 0.0 || t == 1.0) && p.y > curve.eval(if t == 0.0 { eps } else { 1.0 - eps }).y);
                if is_min && (p.y - bands.baseline).abs() <= near {
                    let inside = p.y >= bands.baseline - bands.width - 1e-6 && p.y <= bands.baseline + 1e-6;
                    if !inside && !warnings.iter().any(|w: &Point| w.distance(p) < 2.0) {
                        warnings.push(p);
                    }
                }
                if is_max {
                    for metric in [bands.x_height, bands.cap_height] {
                        if (p.y - metric).abs() <= near {
                            let inside = p.y >= metric - 1e-6 && p.y <= metric + bands.width + 1e-6;
                            if !inside && !warnings.iter().any(|w: &Point| w.distance(p) < 2.0) {
                                warnings.push(p);
                            }
                        }
                    }
                }
            }
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ellipse, rectangle};

    #[test]
    fn t132_measure_stem_thickness_and_angle_lock() {
        let g = Glyph {
            contours: vec![rectangle((260.0, 0.0).into(), (340.0, 700.0).into())],
            width: 600.0,
            components: vec![],
            anchors: vec![],
        };
        let spans = measure_spans(&g, (100.0, 350.0).into(), (500.0, 350.0).into());
        assert_eq!(spans.len(), 1);
        assert!((spans[0].thickness - 80.0).abs() < 0.01);

        let locked_h = lock_angle_45((0.0, 0.0).into(), (100.0, 5.0).into());
        assert!(locked_h.y.abs() < 1e-9);
        let locked_45 = lock_angle_45((0.0, 0.0).into(), (100.0, 95.0).into());
        assert!((locked_45.x - locked_45.y).abs() < 1e-9);
        let locked_v = lock_angle_45((0.0, 0.0).into(), (3.0, 100.0).into());
        assert!(locked_v.x.abs() < 1e-9);
    }

    #[test]
    fn t134_mirror_close_is_symmetric_and_dedups_axis() {
        let half = Contour {
            nodes: vec![
                Node::corner((300.0, 700.0).into()),
                Node::corner((100.0, 0.0).into()),
                Node::corner((180.0, 0.0).into()),
                Node::corner((300.0, 500.0).into()),
            ],
            closed: false,
        };
        let merged = close_mirrored_contour(&half, 300.0, 1.0);
        assert!(merged.closed);
        // 4 original + 2 off-axis mirrored (axis points at top & bottom not duplicated) = 6
        assert_eq!(merged.nodes.len(), 6);
        let g = Glyph {
            contours: vec![merged],
            width: 600.0,
            components: vec![],
            anchors: vec![],
        };
        assert_eq!(find_mirror_node(&g, 0, 1, 300.0, 1.0), Some((0, 5)));
        assert_eq!(find_mirror_node(&g, 0, 0, 300.0, 1.0), None);
    }

    #[test]
    fn t136_overshoot_detects_missing_or_excess_round_extrema() {
        let bands = OvershootBands {
            baseline: 0.0,
            x_height: 500.0,
            cap_height: 700.0,
            width: 15.0,
        };
        // Round "o" with proper overshoot (-10 bottom, +510 top): 0 warnings
        let good = Glyph {
            contours: vec![ellipse((100.0, -10.0).into(), (500.0, 510.0).into())],
            width: 600.0,
            components: vec![],
            anchors: vec![],
        };
        assert!(overshoot_warnings(&good, bands).is_empty());

        // Round "o" sitting strictly inside without overshoot (+5 bottom, +495 top): warnings
        let flat = Glyph {
            contours: vec![ellipse((100.0, 5.0).into(), (500.0, 495.0).into())],
            width: 600.0,
            components: vec![],
            anchors: vec![],
        };
        assert_eq!(overshoot_warnings(&flat, bands).len(), 2);

        // Round "o" with excessive overshoot (-25 bottom, +525 top): warnings
        let over = Glyph {
            contours: vec![ellipse((100.0, -25.0).into(), (500.0, 525.0).into())],
            width: 600.0,
            components: vec![],
            anchors: vec![],
        };
        assert_eq!(overshoot_warnings(&over, bands).len(), 2);
    }
}
