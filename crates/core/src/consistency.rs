//! Local style-consistency measurement (AC-F2). Pure geometry: no AI, no I/O.
//! The AI layer may only explain these numbers, never change them.
use crate::{flatten_glyph_segments, Glyph};
use kurbo::Affine;

/// Shape families. Only glyphs of the same family are ever compared, so I is never
/// measured against W, and capitals never against lowercase or x-height shapes.
const FAMILIES: &[(&str, bool, &[&str])] = &[
    (
        "caps-flat",
        false,
        &["E", "F", "H", "I", "K", "L", "T", "Z"],
    ),
    ("caps-round", true, &["C", "G", "O", "Q", "S", "U"]),
    ("lower-x-flat", false, &["i", "m", "n", "r", "u", "x", "z"]),
    ("lower-x-round", true, &["a", "c", "e", "o", "s"]),
    ("lower-ascender", false, &["b", "d", "h", "k", "l"]),
    ("digits-flat", false, &["1", "4", "7"]),
];
/// Pairs whose widths are meaningfully comparable.
const WIDTH_GROUPS: &[&[&str]] = &[&["O", "Q"], &["n", "u", "h"], &["b", "d", "p", "q"]];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Metric {
    Top,
    Bottom,
    RelativeWidth,
    Slant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// Past half the tolerance: worth a look, not proven.
    VisualSuspicion,
    /// Past the tolerance: a measured deviation.
    NumericViolation,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SafeFix {
    /// Move the whole glyph vertically by this many font units.
    ShiftY(f64),
    /// Skew about the baseline by this many degrees (positive leans right).
    Skew(f64),
}

impl SafeFix {
    pub fn apply(&self, glyph: &mut Glyph) {
        match *self {
            SafeFix::ShiftY(dy) => glyph.transform(Affine::translate((0.0, dy))),
            SafeFix::Skew(deg) => glyph.transform(Affine::new([
                1.0,
                0.0,
                deg.to_radians().tan(),
                1.0,
                0.0,
                0.0,
            ])),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GlyphMetrics {
    pub top: f64,
    pub bottom: f64,
    pub width: f64,
    pub slant_deg: f64,
    pub has_open_contour: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub glyph: String,
    pub family: &'static str,
    pub metric: Metric,
    pub severity: Severity,
    pub value: f64,
    pub reference_glyph: String,
    pub reference_value: f64,
    pub tolerance: f64,
    pub fix: Option<SafeFix>,
    pub limitations: Vec<&'static str>,
}

impl Finding {
    pub fn delta(&self) -> f64 {
        self.value - self.reference_value
    }
}

pub fn family_of(name: &str) -> Option<(&'static str, bool)> {
    FAMILIES
        .iter()
        .find(|(_, _, m)| m.contains(&name))
        .map(|(f, round, _)| (*f, *round))
}

/// Measures one glyph. `None` when it has no outline.
pub fn measure(glyph: &Glyph) -> Option<GlyphMetrics> {
    let b = glyph.bounds()?;
    let segs = flatten_glyph_segments(glyph, 0.5);
    let h = b.y1 - b.y0;
    let band = h * 0.25;
    let (mut lo, mut hi) = (f64::INFINITY, f64::INFINITY);
    let (mut lo_y, mut hi_y, mut lo_n, mut hi_n) = (0.0, 0.0, 0.0, 0.0);
    for &(p, _) in &segs {
        if p.y <= b.y0 + band {
            lo = lo.min(p.x);
        }
        if p.y >= b.y1 - band {
            hi = hi.min(p.x);
        }
    }
    for &(p, _) in &segs {
        if p.y <= b.y0 + band && (p.x - lo).abs() < h * 0.12 {
            lo_y += p.y;
            lo_n += 1.0;
        }
        if p.y >= b.y1 - band && (p.x - hi).abs() < h * 0.12 {
            hi_y += p.y;
            hi_n += 1.0;
        }
    }
    let slant_deg = if lo_n > 0.0 && hi_n > 0.0 && (hi_y / hi_n - lo_y / lo_n).abs() > 1.0 {
        ((hi - lo) / (hi_y / hi_n - lo_y / lo_n))
            .atan()
            .to_degrees()
    } else {
        0.0
    };
    Some(GlyphMetrics {
        top: b.y1,
        bottom: b.y0,
        width: b.x1 - b.x0,
        slant_deg,
        has_open_contour: glyph
            .contours
            .iter()
            .any(|c| !c.closed && !c.nodes.is_empty()),
    })
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = v.len();
    if n == 0 {
        0.0
    } else if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// Compares glyphs within their shape family against `reference` (a glyph name) or,
/// when `None`, against the family median. Deterministic and order independent.
pub fn check_consistency(
    glyphs: &[(String, Glyph)],
    upm: f64,
    reference: Option<&str>,
) -> Vec<Finding> {
    let measured: Vec<(&str, &Glyph, GlyphMetrics)> = glyphs
        .iter()
        .filter_map(|(n, g)| measure(g).map(|m| (n.as_str(), g, m)))
        .collect();
    let mut out = Vec::new();
    for &(family, round, _) in FAMILIES {
        let members: Vec<_> = measured
            .iter()
            .filter(|(n, _, _)| family_of(n).map(|f| f.0) == Some(family))
            .collect();
        if members.len() < 2 && reference.is_none() {
            continue;
        }
        let ref_entry = reference.and_then(|r| members.iter().find(|(n, _, _)| *n == r));
        if reference.is_some() && ref_entry.is_none() && members.len() < 2 {
            continue;
        }
        let tol_h = upm * if round { 0.035 } else { 0.015 };
        let tol_slant = 2.0;
        let (ref_name, ref_top, ref_bottom, ref_slant) = match ref_entry {
            Some((n, _, m)) => (n.to_string(), m.top, m.bottom, m.slant_deg),
            None => (
                "median".to_string(),
                median(members.iter().map(|(_, _, m)| m.top).collect()),
                median(members.iter().map(|(_, _, m)| m.bottom).collect()),
                median(members.iter().map(|(_, _, m)| m.slant_deg).collect()),
            ),
        };
        for (name, _g, m) in members.iter().map(|t| (t.0, t.1, &t.2)) {
            if Some(name) == reference {
                continue;
            }
            let mut lim = Vec::new();
            if m.has_open_contour {
                lim.push("open contour: the shape may be decorative, measurements are approximate");
            }
            let mut push = |metric, value: f64, rv: f64, tol: f64, fix: Option<SafeFix>| {
                let d = (value - rv).abs();
                if d > tol * 0.5 {
                    out.push(Finding {
                        glyph: name.to_string(),
                        family,
                        metric,
                        severity: if d > tol {
                            Severity::NumericViolation
                        } else {
                            Severity::VisualSuspicion
                        },
                        value,
                        reference_glyph: ref_name.clone(),
                        reference_value: rv,
                        tolerance: tol,
                        fix,
                        limitations: lim.clone(),
                    });
                }
            };
            let top_off = m.top - ref_top;
            let bot_off = m.bottom - ref_bottom;
            // Both edges shifted equally means the shape is right and only misplaced: safe to shift.
            let shifted = (top_off - bot_off).abs() <= tol_h * 0.5 && top_off.abs() > tol_h * 0.5;
            let shift = shifted.then(|| SafeFix::ShiftY(-(top_off + bot_off) / 2.0));
            push(Metric::Top, m.top, ref_top, tol_h, shift);
            push(Metric::Bottom, m.bottom, ref_bottom, tol_h, shift);
            let fix_slant =
                (!m.has_open_contour).then(|| SafeFix::Skew(-(m.slant_deg - ref_slant)));
            push(Metric::Slant, m.slant_deg, ref_slant, tol_slant, fix_slant);
        }
    }
    // Relative width only inside hand-picked comparable groups.
    for grp in WIDTH_GROUPS {
        let members: Vec<_> = measured
            .iter()
            .filter(|(n, _, _)| grp.contains(n))
            .collect();
        if members.len() < 2 {
            continue;
        }
        let med = median(members.iter().map(|(_, _, m)| m.width).collect());
        let tol = med * 0.08;
        for (n, _, m) in members.iter().map(|t| (t.0, t.1, &t.2)) {
            if (m.width - med).abs() > tol * 0.5 {
                out.push(Finding {
                    glyph: n.to_string(),
                    family: family_of(n).map(|f| f.0).unwrap_or("width-group"),
                    metric: Metric::RelativeWidth,
                    severity: if (m.width - med).abs() > tol {
                        Severity::NumericViolation
                    } else {
                        Severity::VisualSuspicion
                    },
                    value: m.width,
                    reference_glyph: "median".into(),
                    reference_value: med,
                    tolerance: tol,
                    fix: None,
                    limitations: vec!["width has no safe automatic fix; adjust the shape by hand"],
                });
            }
        }
    }
    out.sort_by(|a, b| (a.glyph.as_str(), a.metric as u8).cmp(&(b.glyph.as_str(), b.metric as u8)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{rectangle, Glyph, Point};

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Glyph {
        Glyph {
            contours: vec![rectangle(Point::new(x0, y0), Point::new(x1, y1))],
            width: 600.0,
            ..Default::default()
        }
    }

    fn consistent() -> Vec<(String, Glyph)> {
        // I narrow, W-like wide in the same family would be wrong, so use real families.
        vec![
            ("H".into(), rect(50.0, 0.0, 450.0, 700.0)),
            ("I".into(), rect(50.0, 0.0, 150.0, 700.0)),
            ("E".into(), rect(50.0, 0.0, 380.0, 700.0)),
            ("x".into(), rect(50.0, 0.0, 400.0, 500.0)),
            ("n".into(), rect(50.0, 0.0, 420.0, 500.0)),
            ("W".into(), rect(0.0, 0.0, 900.0, 700.0)),
        ]
    }

    #[test]
    fn t_f2a_consistent_font_has_no_findings_for_width_or_case() {
        assert!(check_consistency(&consistent(), 1000.0, None).is_empty());
    }

    #[test]
    fn t_f2a_cap_height_not_compared_with_x_height() {
        let f = check_consistency(&consistent(), 1000.0, None);
        assert!(f.iter().all(|f| f.family != "caps-flat" || f.glyph != "x"));
    }

    #[test]
    fn t_f2a_injected_height_error_is_reported_with_evidence() {
        let mut g = consistent();
        g[1].1 = rect(50.0, 0.0, 150.0, 760.0);
        let f = check_consistency(&g, 1000.0, Some("H"));
        let top = f
            .iter()
            .find(|f| f.glyph == "I" && f.metric == Metric::Top)
            .expect("finding");
        assert_eq!(top.severity, Severity::NumericViolation);
        assert_eq!(top.value, 760.0);
        assert_eq!(top.reference_value, 700.0);
        assert_eq!(top.reference_glyph, "H");
        assert!(
            top.fix.is_none(),
            "taller shape is not a pure shift, so no safe fix"
        );
    }

    #[test]
    fn t_f2c_pure_shift_has_safe_fix_that_only_moves_target() {
        let mut g = consistent();
        g[1].1 = rect(50.0, 40.0, 150.0, 740.0);
        let f = check_consistency(&g, 1000.0, Some("H"));
        let fix = f
            .iter()
            .find(|f| f.glyph == "I" && f.metric == Metric::Top)
            .unwrap()
            .fix
            .expect("safe fix");
        let mut fixed = g[1].1.clone();
        fix.apply(&mut fixed);
        let b = fixed.bounds().unwrap();
        assert!((b.y0 - 0.0).abs() < 1e-6 && (b.y1 - 700.0).abs() < 1e-6);
    }

    #[test]
    fn t_f2a_slant_detected() {
        let mut g = consistent();
        SafeFix::Skew(8.0).apply(&mut g[1].1);
        let f = check_consistency(&g, 1000.0, Some("H"));
        let s = f
            .iter()
            .find(|f| f.glyph == "I" && f.metric == Metric::Slant)
            .expect("slant finding");
        assert!((s.value - 8.0).abs() < 1.0, "measured {}", s.value);
        let mut fixed = g[1].1.clone();
        s.fix.unwrap().apply(&mut fixed);
        assert!(measure(&fixed).unwrap().slant_deg.abs() < 1.0);
    }

    #[test]
    fn t_f2b_deterministic_and_order_independent() {
        let mut g = consistent();
        g[1].1 = rect(50.0, 0.0, 150.0, 760.0);
        let a = check_consistency(&g, 1000.0, None);
        g.reverse();
        assert_eq!(a, check_consistency(&g, 1000.0, None));
    }

    #[test]
    fn t_f2b_open_contour_adds_limitation() {
        let mut g = consistent();
        g[1].1.contours[0].closed = false;
        g[1].1 = {
            let mut x = rect(50.0, 0.0, 150.0, 760.0);
            x.contours[0].closed = false;
            x
        };
        let f = check_consistency(&g, 1000.0, Some("H"));
        assert!(f
            .iter()
            .any(|f| f.glyph == "I" && !f.limitations.is_empty()));
    }
}
