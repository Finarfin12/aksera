//! F4: a style sentence becomes one supported local effect plus an intensity.
//!
//! The AI (or anyone else) can only pick a [`StyleKind`] and one amount. The shape is always
//! computed here, from the ORIGINAL glyph, so the intensity slider never accumulates:
//! 0 -> 50 -> 20 -> 50 gives exactly the same outline as 0 -> 50, and 0 gives the original back.
use crate::style::{apply_style_effect, StyleEffect};
use crate::{signed_area, Glyph};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleKind {
    Bolden,
    Slant,
    ScaleWidth,
    RoundCorners,
    Outline,
    Shadow,
    InkTrap,
    StrokeToShape,
}

impl StyleKind {
    pub const ALL: [StyleKind; 8] = [
        StyleKind::Bolden,
        StyleKind::Slant,
        StyleKind::ScaleWidth,
        StyleKind::RoundCorners,
        StyleKind::Outline,
        StyleKind::Shadow,
        StyleKind::InkTrap,
        StyleKind::StrokeToShape,
    ];

    pub fn key(self) -> &'static str {
        match self {
            StyleKind::Bolden => "bolden",
            StyleKind::Slant => "slant",
            StyleKind::ScaleWidth => "width",
            StyleKind::RoundCorners => "round",
            StyleKind::Outline => "outline",
            StyleKind::Shadow => "shadow",
            StyleKind::InkTrap => "inktrap",
            StyleKind::StrokeToShape => "stroke",
        }
    }

    pub fn from_key(s: &str) -> Option<StyleKind> {
        let s = s.trim().to_ascii_lowercase();
        StyleKind::ALL.into_iter().find(|k| k.key() == s)
    }

    /// Same split as the Style dock: these four need Pro.
    pub fn is_pro(self) -> bool {
        matches!(
            self,
            StyleKind::Outline | StyleKind::Shadow | StyleKind::InkTrap | StyleKind::StrokeToShape
        )
    }

    /// Allowed range of the full-strength amount (same limits as the Style dock sliders).
    pub fn range(self) -> (f64, f64) {
        match self {
            StyleKind::Bolden => (-100.0, 100.0),
            StyleKind::Slant => (-30.0, 30.0),
            StyleKind::ScaleWidth => (50.0, 200.0),
            StyleKind::RoundCorners => (0.0, 200.0),
            StyleKind::Outline => (4.0, 100.0),
            StyleKind::Shadow => (-200.0, 200.0),
            StyleKind::InkTrap => (2.0, 60.0),
            StyleKind::StrokeToShape => (4.0, 200.0),
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            StyleKind::Slant => "°",
            StyleKind::ScaleWidth => "%",
            _ => " u",
        }
    }
}

/// What the sentence was understood as. `amount` is the value at 100% intensity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StyleIntent {
    pub kind: StyleKind,
    pub amount: f64,
}

impl StyleIntent {
    /// Clamps the amount into the kind's range. Returns the intent and whether it was changed.
    pub fn clamped(kind: StyleKind, amount: f64) -> Option<(StyleIntent, bool)> {
        if !amount.is_finite() {
            return None;
        }
        let (lo, hi) = kind.range();
        let a = amount.clamp(lo, hi);
        Some((StyleIntent { kind, amount: a }, (a - amount).abs() > 1e-9))
    }

    /// The effect at intensity `t` (0..=1). `None` means "nothing to do" (the original).
    pub fn effect_at(&self, t: f64) -> Option<StyleEffect> {
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if t < 0.0005 {
            return None;
        }
        let a = self.amount;
        Some(match self.kind {
            StyleKind::Bolden => StyleEffect::Bolden { delta: a * t },
            StyleKind::Slant => StyleEffect::Slant { degrees: a * t },
            StyleKind::ScaleWidth => StyleEffect::ScaleWidth {
                percent: 100.0 + (a - 100.0) * t,
            },
            StyleKind::RoundCorners => StyleEffect::RoundCorners { radius: a * t },
            // Shapes that need a minimum size only start once the scaled value reaches it.
            StyleKind::Outline => {
                let v = a * t;
                if v < 4.0 {
                    return None;
                }
                StyleEffect::Outline { thickness: v }
            }
            StyleKind::Shadow => StyleEffect::Shadow {
                dx: a * t,
                dy: -a * t,
            },
            StyleKind::InkTrap => {
                let v = a * t;
                if v < 2.0 {
                    return None;
                }
                StyleEffect::InkTrap { depth: v }
            }
            StyleKind::StrokeToShape => {
                let v = a * t;
                if v < 4.0 {
                    return None;
                }
                StyleEffect::StrokeToShape {
                    width: v,
                    round_cap: false,
                }
            }
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StyleRefusal {
    NoOutline,
    /// Open contour, a contour with fewer than 3 nodes, or a non-finite coordinate in the source.
    BrokenSource(String),
    /// The effect produced a broken contour.
    BrokenResult(String),
    /// The effect would close or remove a counter (hole) that the glyph has.
    HolesLost,
}

fn all_points_finite(g: &Glyph) -> bool {
    g.contours.iter().all(|c| {
        c.nodes.iter().all(|n| {
            n.p.x.is_finite()
                && n.p.y.is_finite()
                && n.incoming
                    .is_none_or(|p| p.x.is_finite() && p.y.is_finite())
                && n.outgoing
                    .is_none_or(|p| p.x.is_finite() && p.y.is_finite())
        })
    })
}

/// Counters: contours whose direction is opposite to the largest contour.
pub fn count_holes(g: &Glyph) -> usize {
    let areas: Vec<f64> = (0..g.contours.len()).map(|i| signed_area(g, i)).collect();
    let Some(&main) = areas.iter().max_by(|a, b| {
        a.abs()
            .partial_cmp(&b.abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    }) else {
        return 0;
    };
    areas
        .iter()
        .filter(|a| a.abs() > 1.0 && a.signum() != main.signum())
        .count()
}

fn broken_reason(g: &Glyph, allow_open: bool) -> Option<String> {
    if !all_points_finite(g) {
        return Some("non-finite coordinate".into());
    }
    for (i, c) in g.contours.iter().enumerate() {
        if !c.closed && !allow_open {
            return Some(format!("contour {} is open", i + 1));
        }
        if c.nodes.len() < if c.closed { 3 } else { 2 } {
            return Some(format!("contour {} has too few points", i + 1));
        }
    }
    None
}

/// The shape for one glyph at intensity `t`, always computed from `original`.
/// `t = 0` returns a clone of `original` without running any effect.
pub fn style_preview(
    original: &Glyph,
    intent: &StyleIntent,
    t: f64,
) -> Result<Glyph, StyleRefusal> {
    let Some(effect) = intent.effect_at(t) else {
        return Ok(original.clone());
    };
    if original.contours.is_empty() {
        return Err(StyleRefusal::NoOutline);
    }
    let allow_open = intent.kind == StyleKind::StrokeToShape;
    if let Some(r) = broken_reason(original, allow_open) {
        return Err(StyleRefusal::BrokenSource(r));
    }
    let mut out = original.clone();
    apply_style_effect(&mut out, effect);
    if let Some(r) = broken_reason(&out, false) {
        return Err(StyleRefusal::BrokenResult(r));
    }
    // Outline and stroke-to-shape change the contour structure on purpose.
    if !matches!(
        intent.kind,
        StyleKind::Outline | StyleKind::StrokeToShape | StyleKind::Shadow
    ) && count_holes(&out) < count_holes(original)
    {
        return Err(StyleRefusal::HolesLost);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ellipse, rectangle, Point};

    fn ring() -> Glyph {
        let mut g = Glyph {
            width: 600.0,
            ..Default::default()
        };
        g.contours
            .push(ellipse(Point::new(50.0, 0.0), Point::new(550.0, 700.0)));
        let mut hole = ellipse(Point::new(200.0, 200.0), Point::new(400.0, 500.0));
        hole.nodes.reverse();
        for n in &mut hole.nodes {
            std::mem::swap(&mut n.incoming, &mut n.outgoing);
        }
        g.contours.push(hole);
        g
    }

    fn bar() -> Glyph {
        let mut g = Glyph {
            width: 600.0,
            ..Default::default()
        };
        g.contours
            .push(rectangle((100.0, 0.0).into(), (200.0, 700.0).into()));
        g
    }

    #[test]
    fn t_f4b_zero_is_exact_original() {
        let g = ring();
        let it = StyleIntent {
            kind: StyleKind::Bolden,
            amount: 40.0,
        };
        assert_eq!(style_preview(&g, &it, 0.0).unwrap(), g);
    }

    #[test]
    fn t_f4b_slider_is_not_cumulative() {
        let g = bar();
        let it = StyleIntent {
            kind: StyleKind::Slant,
            amount: 20.0,
        };
        let direct = style_preview(&g, &it, 0.5).unwrap();
        for t in [0.0, 0.5, 0.2, 0.5] {
            let _ = style_preview(&g, &it, t).unwrap();
        }
        assert_eq!(style_preview(&g, &it, 0.5).unwrap(), direct);
        assert_ne!(direct, g);
    }

    #[test]
    fn t_f4a_amount_is_clamped_and_nan_refused() {
        let (i, changed) = StyleIntent::clamped(StyleKind::Slant, 99.0).unwrap();
        assert!(changed);
        assert_eq!(i.amount, 30.0);
        assert!(StyleIntent::clamped(StyleKind::Slant, f64::NAN).is_none());
        assert_eq!(
            StyleKind::from_key(" Round "),
            Some(StyleKind::RoundCorners)
        );
        assert_eq!(StyleKind::from_key("melt"), None);
    }

    #[test]
    fn t_f4c_broken_source_and_empty_glyph_are_refused() {
        let it = StyleIntent {
            kind: StyleKind::Bolden,
            amount: 20.0,
        };
        assert_eq!(
            style_preview(&Glyph::default(), &it, 1.0),
            Err(StyleRefusal::NoOutline)
        );
        let mut g = bar();
        g.contours[0].closed = false;
        assert!(matches!(
            style_preview(&g, &it, 1.0),
            Err(StyleRefusal::BrokenSource(_))
        ));
        let mut g = bar();
        g.contours[0].nodes[0].p.x = f64::NAN;
        assert!(matches!(
            style_preview(&g, &it, 1.0),
            Err(StyleRefusal::BrokenSource(_))
        ));
    }

    #[test]
    fn t_f4c_holes_stay_or_effect_is_refused() {
        let g = ring();
        assert_eq!(count_holes(&g), 1);
        let it = StyleIntent {
            kind: StyleKind::Bolden,
            amount: 100.0,
        };
        match style_preview(&g, &it, 1.0) {
            Ok(out) => assert_eq!(count_holes(&out), 1),
            Err(e) => assert_eq!(e, StyleRefusal::HolesLost),
        }
        let small = StyleIntent {
            kind: StyleKind::Bolden,
            amount: 10.0,
        };
        let out = style_preview(&g, &small, 1.0).unwrap();
        assert_eq!(count_holes(&out), 1);
    }

    #[test]
    fn pro_split_matches_style_dock() {
        let pro: Vec<_> = StyleKind::ALL.iter().filter(|k| k.is_pro()).collect();
        assert_eq!(pro.len(), 4);
    }
}
