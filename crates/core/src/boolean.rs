use crate::{Contour, Node, Point};
use kurbo::{BezPath, ParamCurve, PathEl, QuadBez, Shape};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoolOp {
    Union,
    Difference,
    Intersection,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BooleanError {
    BackendDisabled,
    NonFiniteInput,
    OpenContour,
    EngineError(String),
}

impl std::fmt::Display for BooleanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BooleanError::BackendDisabled => write!(f, "no boolean backend feature enabled"),
            BooleanError::NonFiniteInput => write!(f, "input contains NaN or infinite coordinate"),
            BooleanError::OpenContour => write!(f, "boolean operation requires closed contours"),
            BooleanError::EngineError(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for BooleanError {}

pub fn contour_to_bezpath(contour: &Contour) -> BezPath {
    let mut path = BezPath::new();
    if contour.nodes.is_empty() {
        return path;
    }
    path.move_to(contour.nodes[0].p);
    let segs = contour.segments();
    for i in 0..segs {
        let next = (i + 1) % contour.nodes.len();
        let a = &contour.nodes[i];
        let b = &contour.nodes[next];
        if a.outgoing.is_none() && b.incoming.is_none() {
            path.line_to(b.p);
        } else {
            let p1 = a.outgoing.unwrap_or(a.p);
            let p2 = b.incoming.unwrap_or(b.p);
            path.curve_to(p1, p2, b.p);
        }
    }
    if contour.closed {
        path.close_path();
    }
    path
}

pub fn contours_to_bezpath(contours: &[Contour]) -> BezPath {
    let mut path = BezPath::new();
    for contour in contours {
        if contour.nodes.is_empty() {
            continue;
        }
        path.extend(contour_to_bezpath(contour).elements().iter().copied());
    }
    path
}

pub fn bezpath_to_contours(path: &BezPath) -> Vec<Contour> {
    let mut out = Vec::new();
    let mut nodes: Vec<Node> = Vec::new();
    let mut start_pt: Option<Point> = None;
    let mut closed = false;

    let flush = |out: &mut Vec<Contour>, nodes: &mut Vec<Node>, closed: &mut bool| {
        if nodes.len() >= 2 {
            // Merge trailing duplicate node if it coincides with the start node of a closed contour.
            if *closed && nodes.len() >= 3 {
                let first_p = nodes[0].p;
                let last_p = nodes[nodes.len() - 1].p;
                if first_p.distance(last_p) < 1e-6 {
                    let last = nodes.pop().unwrap();
                    if nodes[0].incoming.is_none() {
                        nodes[0].incoming = last.incoming;
                    }
                }
            }
            if nodes.len() >= 3 || !*closed {
                out.push(Contour {
                    nodes: std::mem::take(nodes),
                    closed: *closed,
                });
            } else {
                nodes.clear();
            }
        } else {
            nodes.clear();
        }
        *closed = false;
    };

    let mut cur = Point::ZERO;
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                flush(&mut out, &mut nodes, &mut closed);
                nodes.push(Node::corner(p));
                start_pt = Some(p);
                cur = p;
            }
            PathEl::LineTo(p) => {
                if nodes.is_empty() {
                    nodes.push(Node::corner(p));
                    start_pt = Some(p);
                    cur = p;
                    continue;
                }
                if cur.distance(p) > 1e-9 {
                    nodes.push(Node::corner(p));
                }
                cur = p;
            }
            PathEl::QuadTo(p1, p2) => {
                let q = QuadBez::new(cur, p1, p2);
                let c = q.raise();
                if let Some(last) = nodes.last_mut() {
                    last.outgoing = Some(c.p1);
                }
                let mut n = Node::corner(c.p3);
                n.incoming = Some(c.p2);
                nodes.push(n);
                cur = c.p3;
            }
            PathEl::CurveTo(p1, p2, p3) => {
                if let Some(last) = nodes.last_mut() {
                    last.outgoing = Some(p1);
                }
                let mut n = Node::corner(p3);
                n.incoming = Some(p2);
                nodes.push(n);
                cur = p3;
            }
            PathEl::ClosePath => {
                closed = true;
                if let Some(sp) = start_pt {
                    cur = sp;
                }
                flush(&mut out, &mut nodes, &mut closed);
                start_pt = None;
            }
        }
    }
    flush(&mut out, &mut nodes, &mut closed);
    out
}

pub fn contour_signed_area(contour: &Contour) -> f64 {
    if !contour.closed || contour.nodes.len() < 3 {
        return 0.0;
    }
    contour_to_bezpath(contour).area()
}

pub fn total_area_abs(contours: &[Contour]) -> f64 {
    // Non-zero total signed area after normalizing winding (outer positive, hole negative).
    contours.iter().map(contour_signed_area).sum::<f64>().abs()
}

pub fn reverse_contour(contour: &mut Contour) {
    if contour.nodes.is_empty() {
        return;
    }
    contour.nodes.reverse();
    for node in &mut contour.nodes {
        std::mem::swap(&mut node.incoming, &mut node.outgoing);
    }
    if contour.closed && contour.nodes.len() > 1 {
        // Keep starting point stable after reversing.
        contour.nodes.rotate_right(1);
    }
}

pub fn point_in_contour(p: Point, contour: &Contour) -> bool {
    if !contour.closed || contour.nodes.len() < 3 {
        return false;
    }
    let path = contour_to_bezpath(contour);
    path.winding(p) != 0
}

fn contour_sample_point(contour: &Contour) -> Option<Point> {
    if contour.nodes.is_empty() {
        return None;
    }
    let mut pt = contour.nodes[0].p;
    if contour.segments() > 0 {
        if let Some(c) = contour.curve(0) {
            pt = c.eval(0.5);
        }
    }
    Some(pt)
}

/// Computes nesting depth for each contour (0 = outermost, 1 = hole, 2 = island inside hole, ...).
pub fn nesting_depths(contours: &[Contour]) -> Vec<usize> {
    let mut depths = vec![0usize; contours.len()];
    let bboxes: Vec<_> = contours
        .iter()
        .map(|c| contour_to_bezpath(c).bounding_box())
        .collect();
    let samples: Vec<_> = contours.iter().map(contour_sample_point).collect();
    let areas: Vec<_> = contours
        .iter()
        .map(|c| contour_signed_area(c).abs())
        .collect();

    for i in 0..contours.len() {
        if !contours[i].closed {
            continue;
        }
        let Some(sp) = samples[i] else { continue };
        let mut depth = 0;
        for j in 0..contours.len() {
            if i == j || !contours[j].closed {
                continue;
            }
            if areas[j] <= areas[i] {
                continue;
            }
            if !bboxes[j].contains(sp) {
                continue;
            }
            if point_in_contour(sp, &contours[j]) {
                depth += 1;
            }
        }
        depths[i] = depth;
    }
    depths
}

/// UFO 3 winding rule: outer contours (even nesting depth) CCW (positive area in Y-up),
/// holes (odd nesting depth) CW (negative area in Y-up).
pub fn normalize_winding(contours: &mut [Contour]) {
    let depths = nesting_depths(contours);
    for (i, c) in contours.iter_mut().enumerate() {
        if !c.closed || c.nodes.len() < 3 {
            continue;
        }
        let area = contour_signed_area(c);
        let should_be_positive = depths[i] % 2 == 0;
        if should_be_positive && area < 0.0 {
            reverse_contour(c);
        } else if !should_be_positive && area > 0.0 {
            reverse_contour(c);
        }
    }
}

pub fn check_winding_ok(contours: &[Contour]) -> bool {
    let depths = nesting_depths(contours);
    for (i, c) in contours.iter().enumerate() {
        if !c.closed || c.nodes.len() < 3 {
            continue;
        }
        let area = contour_signed_area(c);
        if area.abs() < 1e-6 {
            continue;
        }
        let should_be_positive = depths[i] % 2 == 0;
        if should_be_positive && area < 0.0 {
            return false;
        }
        if !should_be_positive && area > 0.0 {
            return false;
        }
    }
    true
}

fn validate_closed_finite(contours: &[Contour]) -> Result<(), BooleanError> {
    for c in contours {
        if !c.closed && !c.nodes.is_empty() {
            return Err(BooleanError::OpenContour);
        }
        for n in &c.nodes {
            if !n.p.x.is_finite() || !n.p.y.is_finite() {
                return Err(BooleanError::NonFiniteInput);
            }
            if let Some(p) = n.incoming {
                if !p.x.is_finite() || !p.y.is_finite() {
                    return Err(BooleanError::NonFiniteInput);
                }
            }
            if let Some(p) = n.outgoing {
                if !p.x.is_finite() || !p.y.is_finite() {
                    return Err(BooleanError::NonFiniteInput);
                }
            }
        }
    }
    Ok(())
}

/// Remove zero-length segments (consecutive identical nodes with no handles).
pub fn strip_zero_segments(contours: &[Contour]) -> Vec<Contour> {
    contours
        .iter()
        .filter_map(|c| {
            if c.nodes.len() < 2 {
                return None;
            }
            let mut nodes: Vec<Node> = Vec::with_capacity(c.nodes.len());
            for n in &c.nodes {
                if let Some(prev) = nodes.last() {
                    let line_zero = prev.p.distance(n.p) < 1e-9
                        && prev.outgoing.is_none_or(|p| p.distance(prev.p) < 1e-9)
                        && n.incoming.is_none_or(|p| p.distance(n.p) < 1e-9);
                    if line_zero {
                        if let Some(last) = nodes.last_mut() {
                            last.outgoing = n.outgoing;
                        }
                        continue;
                    }
                }
                nodes.push(n.clone());
            }
            if c.closed && nodes.len() >= 2 {
                let first = nodes[0].clone();
                let last = nodes.last().unwrap().clone();
                let close_zero = last.p.distance(first.p) < 1e-9
                    && last.outgoing.is_none_or(|p| p.distance(last.p) < 1e-9)
                    && first.incoming.is_none_or(|p| p.distance(first.p) < 1e-9);
                if close_zero {
                    nodes[0].incoming = last.incoming;
                    nodes.pop();
                }
            }
            if c.closed && nodes.len() < 2 {
                return None;
            }
            // If a closed contour has only 2 nodes with curves, keep it (valid ellipse-like 2-node cubic).
            if nodes.len() == 2 && c.closed {
                let has_curve = nodes
                    .iter()
                    .any(|n| n.incoming.is_some() || n.outgoing.is_some());
                if !has_curve {
                    return None;
                }
            }
            Some(Contour {
                nodes,
                closed: c.closed,
            })
        })
        .collect()
}

/// Remove consecutive redundant nodes and ensure smooth flags are preserved where collinear.
fn cleanup_result_contours(mut contours: Vec<Contour>) -> Vec<Contour> {
    contours.retain(|c| c.closed && c.nodes.len() >= 2 && contour_signed_area(c).abs() > 1e-4);
    normalize_winding(&mut contours);
    contours
}

pub fn boolean_op(
    a: &[Contour],
    b: &[Contour],
    op: BoolOp,
) -> Result<Vec<Contour>, BooleanError> {
    linesweeper_backend::boolean_op(a, b, op)
}

pub fn remove_overlap(contours: &[Contour]) -> Result<Vec<Contour>, BooleanError> {
    linesweeper_backend::remove_overlap(contours)
}

pub mod linesweeper_backend {
    use super::*;

    pub fn boolean_op(
        a: &[Contour],
        b: &[Contour],
        op: BoolOp,
    ) -> Result<Vec<Contour>, BooleanError> {
        validate_closed_finite(a)?;
        validate_closed_finite(b)?;
        let clean_a = strip_zero_segments(a);
        let clean_b = strip_zero_segments(b);
        let pa = contours_to_bezpath(&clean_a);
        let pb = contours_to_bezpath(&clean_b);
        let ls_op = match op {
            BoolOp::Union => linesweeper::BinaryOp::Union,
            BoolOp::Difference => linesweeper::BinaryOp::Difference,
            BoolOp::Intersection => linesweeper::BinaryOp::Intersection,
        };
        let res = linesweeper::binary_op(&pa, &pb, linesweeper::FillRule::NonZero, ls_op)
            .map_err(|e| BooleanError::EngineError(e.to_string()))?;
        let mut out = Vec::new();
        for c in res.contours() {
            out.extend(bezpath_to_contours(&c.path));
        }
        Ok(cleanup_result_contours(out))
    }

    pub fn remove_overlap(contours: &[Contour]) -> Result<Vec<Contour>, BooleanError> {
        validate_closed_finite(contours)?;
        let clean = strip_zero_segments(contours);
        let pa = contours_to_bezpath(&clean);
        let empty = BezPath::new();
        let res = linesweeper::binary_op(
            &pa,
            &empty,
            linesweeper::FillRule::NonZero,
            linesweeper::BinaryOp::Union,
        )
        .map_err(|e| BooleanError::EngineError(e.to_string()))?;
        let mut out = Vec::new();
        for c in res.contours() {
            out.extend(bezpath_to_contours(&c.path));
        }
        Ok(cleanup_result_contours(out))
    }
}
