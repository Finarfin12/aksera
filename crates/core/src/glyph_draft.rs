//! Validation for contours drawn by the AI agent. A draft either comes back clean and ready to
//! store, or is refused with a message that says which contour or point to correct.

use crate::boolean::{contour_signed_area, normalize_winding};
use crate::check::{RuleCode, check_glyph, measure_stem_width};
use crate::cleanup::{add_extrema, round_coords};
use crate::{Contour, Glyph, Point};

/// Upper bound on points in one draft. The overlap check compares every pair of flattened
/// segments, so a larger draft would freeze the editor.
pub const MAX_DRAFT_POINTS: usize = 2_000;

#[derive(Clone, Debug, PartialEq)]
pub struct DraftError {
    pub contour: Option<usize>,
    pub node: Option<usize>,
    pub message: String,
}

impl DraftError {
    fn at(contour: Option<usize>, node: Option<usize>, message: impl Into<String>) -> Self {
        Self { contour, node, message: message.into() }
    }
}

impl std::fmt::Display for DraftError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(c) = self.contour {
            write!(f, "contour {c}")?;
            if let Some(n) = self.node {
                write!(f, ", node {n}")?;
            }
            write!(f, ": ")?;
        }
        f.write_str(&self.message)
    }
}

impl std::error::Error for DraftError {}

/// Checks a draft and returns it cleaned: whole-unit coordinates, points at extrema, outer
/// contours counter-clockwise and holes clockwise. The shape itself is never repaired by guessing.
pub fn prepare_draft(contours: Vec<Contour>, upm: f64) -> Result<Vec<Contour>, DraftError> {
    if contours.is_empty() {
        return Err(DraftError::at(None, None, "at least one contour is required"));
    }
    let points: usize = contours.iter().map(|c| c.nodes.len()).sum();
    if points > MAX_DRAFT_POINTS {
        return Err(DraftError::at(None, None, format!("{points} points exceed the limit of {MAX_DRAFT_POINTS}")));
    }
    let limit = 2.0 * if upm.is_finite() && upm > 0.0 { upm } else { 1000.0 };
    for (ci, c) in contours.iter().enumerate() {
        if !c.closed {
            return Err(DraftError::at(Some(ci), None, "must be closed"));
        }
        if c.nodes.len() < 3 {
            return Err(DraftError::at(Some(ci), None, "needs at least 3 nodes"));
        }
        for (ni, n) in c.nodes.iter().enumerate() {
            for p in [Some(n.p), n.incoming, n.outgoing].into_iter().flatten() {
                if !(p.x.is_finite() && p.y.is_finite()) {
                    return Err(DraftError::at(Some(ci), Some(ni), "coordinates must be finite"));
                }
                if p.x.abs() > limit || p.y.abs() > limit {
                    return Err(DraftError::at(Some(ci), Some(ni), format!("coordinates must be within -{limit}..={limit}")));
                }
            }
        }
    }

    let mut glyph = Glyph { contours, ..Default::default() };
    round_coords(&mut glyph, None);
    tidy_handles(&mut glyph);
    // Refuse crossings first: every later step assumes simple outlines.
    refuse_broken(&glyph)?;
    if add_extrema(&mut glyph, None) > 0 {
        round_coords(&mut glyph, None);
        tidy_handles(&mut glyph);
    }
    normalize_winding(&mut glyph.contours);
    refuse_broken(&glyph)?;
    Ok(glyph.contours)
}

/// Drops handles that sit on their own point and keeps `smooth` only where it is true.
fn tidy_handles(glyph: &mut Glyph) {
    for n in glyph.contours.iter_mut().flat_map(|c| &mut c.nodes) {
        let p = n.p;
        let real = |h: &Point| h.distance(p) > 1e-6;
        n.incoming = n.incoming.filter(real);
        n.outgoing = n.outgoing.filter(real);
        if let (true, Some(a), Some(b)) = (n.smooth, n.incoming, n.outgoing) {
            let (a, b) = (a - p, b - p);
            // Within about 3 degrees; rounding to whole units bends short handles slightly.
            n.smooth = a.dot(b) < 0.0 && a.cross(b).abs() <= 0.05 * a.hypot() * b.hypot();
        }
    }
}

fn refuse_broken(glyph: &Glyph) -> Result<(), DraftError> {
    for f in check_glyph("", glyph, &[]) {
        let message = match f.code {
            RuleCode::C4 => {
                let at = f.pos.map_or(String::new(), |p| format!(" near ({:.0}, {:.0})", p.x, p.y));
                format!("crosses itself or another contour{at}; draw joined parts as one outline")
            }
            RuleCode::C5 => "repeats another contour".to_string(),
            RuleCode::C6 => "is too small or has no area".to_string(),
            _ => continue,
        };
        return Err(DraftError::at(f.contour, None, message));
    }
    // A flat outline has no area to report as tiny; crossings above explain more, so they go first.
    if let Some(ci) = glyph.contours.iter().position(|c| contour_signed_area(c).abs() < 1.0) {
        return Err(DraftError::at(Some(ci), None, "is too small or has no area"));
    }
    Ok(())
}

/// Typical upright stroke thickness: horizontal slices through the middle of the glyph, lower
/// quartile, so that diagonal spines and bars do not pass for stems.
pub fn typical_stem(glyph: &Glyph) -> Option<f64> {
    let b = glyph.bounds()?;
    let mut widths: Vec<f64> = (0..=12)
        .filter_map(|k| measure_stem_width(glyph, b.y0 + b.height() * (0.2 + 0.05 * k as f64) + 0.01))
        .collect();
    widths.sort_by(f64::total_cmp);
    widths.get(widths.len() / 4).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boolean::{check_winding_ok, reverse_contour};
    use crate::{Node, ellipse, rectangle};

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Contour {
        rectangle((x0, y0).into(), (x1, y1).into())
    }

    fn poly(points: &[(f64, f64)]) -> Contour {
        Contour { nodes: points.iter().map(|&p| Node::corner(p.into())).collect(), closed: true }
    }

    #[test]
    fn hole_and_outer_direction_are_corrected_whatever_the_input() {
        for flip in 0..4 {
            let mut outer = rect(50.0, 0.0, 550.0, 700.0);
            let mut hole = rect(150.0, 100.0, 450.0, 600.0);
            if flip & 1 == 1 { reverse_contour(&mut outer); }
            if flip & 2 == 2 { reverse_contour(&mut hole); }
            let out = prepare_draft(vec![outer, hole], 1000.0).unwrap();
            assert!(check_winding_ok(&out));
            assert!(contour_signed_area(&out[0]) > 0.0 && contour_signed_area(&out[1]) < 0.0);
        }
    }

    #[test]
    fn broken_drafts_are_refused_with_the_place() {
        let mut open = rect(0.0, 0.0, 100.0, 100.0);
        open.closed = false;
        let mut nan = rect(0.0, 0.0, 100.0, 100.0);
        nan.nodes[2].incoming = Some(Point::new(f64::NAN, 0.0));
        let cases: Vec<(Vec<Contour>, &str)> = vec![
            (vec![], "at least one"),
            (vec![open], "closed"),
            (vec![poly(&[(0.0, 0.0), (100.0, 0.0)])], "3 nodes"),
            (vec![nan], "finite"),
            (vec![rect(0.0, 0.0, 2001.0, 100.0)], "within"),
            (vec![poly(&[(0.0, 0.0), (400.0, 400.0), (400.0, 0.0), (0.0, 400.0)])], "crosses"),
            (vec![rect(0.0, 500.0, 500.0, 600.0), rect(200.0, 0.0, 300.0, 550.0)], "crosses"),
            (vec![rect(0.0, 0.0, 300.0, 300.0), rect(0.0, 0.0, 300.0, 300.0)], "repeats"),
            (vec![poly(&[(0.0, 0.0), (100.0, 0.0), (200.0, 0.0)])], "too small"),
            (vec![Contour { nodes: vec![Node::corner((0.0, 0.0).into()); MAX_DRAFT_POINTS + 1], closed: true }], "limit"),
        ];
        for (draft, expected) in cases {
            let err = prepare_draft(draft, 1000.0).unwrap_err().to_string();
            assert!(err.contains(expected), "{expected:?} not in {err:?}");
        }
    }

    #[test]
    fn missing_extrema_are_added_and_result_is_whole_units() {
        // A circle whose four points sit on the diagonals, so it has no point at any extreme.
        let (c, r) = (Point::new(300.0, 300.0), 250.0);
        let k = 0.552_284_75 * r;
        let nodes = (0..4)
            .map(|i| {
                let a = std::f64::consts::FRAC_PI_4 + i as f64 * std::f64::consts::FRAC_PI_2;
                let p = c + kurbo::Vec2::new(a.cos(), a.sin()) * r;
                let t = kurbo::Vec2::new(-a.sin(), a.cos()) * k;
                Node { p, incoming: Some(p - t), outgoing: Some(p + t), smooth: true }
            })
            .collect();
        let out = prepare_draft(vec![Contour { nodes, closed: true }], 1000.0).unwrap();
        let g = Glyph { contours: out, ..Default::default() };
        assert!(check_glyph("o", &g, &[]).iter().all(|f| f.code != RuleCode::C3));
        assert!(g.contours[0].nodes.iter().all(|n| n.p.x.fract() == 0.0 && n.p.y.fract() == 0.0));
        let b = g.bounds().unwrap();
        assert!((b.width() - 500.0).abs() <= 2.0 && (b.height() - 500.0).abs() <= 2.0);
    }

    #[test]
    fn false_smooth_flag_becomes_a_corner() {
        let mut c = rect(0.0, 0.0, 300.0, 300.0);
        c.nodes[0].smooth = true;
        c.nodes[0].incoming = Some((0.0, 100.0).into());
        c.nodes[0].outgoing = Some((100.0, 0.0).into());
        let out = prepare_draft(vec![c], 1000.0).unwrap();
        let n = out[0].nodes.iter().find(|n| n.p == Point::ZERO).unwrap();
        assert!(!n.smooth);
    }

    #[test]
    fn stem_of_a_ring_is_its_side_thickness() {
        let g = Glyph {
            contours: vec![
                ellipse((50.0, 0.0).into(), (550.0, 700.0).into()),
                ellipse((140.0, 60.0).into(), (460.0, 640.0).into()),
            ],
            ..Default::default()
        };
        let stem = typical_stem(&g).unwrap();
        assert!((stem - 90.0).abs() < 8.0, "{stem}");
        assert_eq!(typical_stem(&Glyph::default()), None);
    }
}
