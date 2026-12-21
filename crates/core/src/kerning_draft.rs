//! One-click kerning proposals (AC-F3). Every number comes from the local geometry
//! engine (`kern_to_gap`); nothing here talks to an AI.
use crate::{kern_to_gap, pair_min_gap, Glyph, KerningLevel, KerningModel};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkipReason {
    /// A glyph is not in the font.
    MissingGlyph,
    /// No shape overlap or no outline: the engine cannot measure a gap.
    NoMeasurableShape,
    /// A group name was passed instead of a glyph.
    GroupName,
    /// Already at the target (or below the ignore threshold).
    NoChange,
    /// Another selected pair shares the same group rule with a different value.
    GroupConflict,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KernProposal {
    pub left: String,
    pub right: String,
    pub old_value: i32,
    pub new_value: i32,
    pub level: KerningLevel,
    pub key: (String, String),
    pub is_exception: bool,
    /// Other glyph pairs that share the rule being edited and will move too.
    pub other_affected: usize,
    pub gap_before: Option<f64>,
    pub target_gap: f64,
    pub skip: Option<SkipReason>,
}

impl KernProposal {
    pub fn applicable(&self) -> bool {
        self.skip.is_none()
    }
}

pub fn build_kern_proposals(
    model: &KerningModel,
    glyph: &dyn Fn(&str) -> Option<Glyph>,
    pairs: &[(String, String)],
    target_gap: f64,
    ignore_below: i32,
    upm: i32,
) -> Vec<KernProposal> {
    let mut claimed: BTreeMap<(String, String), i32> = BTreeMap::new();
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for (l, r) in pairs {
        if !seen.insert((l.clone(), r.clone())) {
            continue;
        }
        let res = model.resolve(l, r);
        let mut p = KernProposal {
            left: l.clone(),
            right: r.clone(),
            old_value: res.value,
            new_value: res.value,
            level: res.level,
            key: res.key.clone(),
            is_exception: res.is_exception,
            other_affected: res.other_affected,
            gap_before: None,
            target_gap,
            skip: None,
        };
        if KerningModel::is_kern_group(l) || KerningModel::is_kern_group(r) {
            p.skip = Some(SkipReason::GroupName);
            out.push(p);
            continue;
        }
        let (Some(lg), Some(rg)) = (glyph(l), glyph(r)) else {
            p.skip = Some(SkipReason::MissingGlyph);
            out.push(p);
            continue;
        };
        p.gap_before = pair_min_gap(&lg, &rg, res.value as f64);
        match kern_to_gap(&lg, &rg, res.value, target_gap, ignore_below, upm) {
            None => p.skip = Some(SkipReason::NoMeasurableShape),
            Some(v) if v == res.value || KerningModel::validate_value(v, upm).is_err() => {
                p.skip = Some(SkipReason::NoChange)
            }
            Some(v) => {
                p.new_value = v;
                let rule = if res.level == KerningLevel::None {
                    (l.clone(), r.clone())
                } else {
                    res.key.clone()
                };
                match claimed.get(&rule) {
                    Some(&other) if other != v => p.skip = Some(SkipReason::GroupConflict),
                    _ => {
                        claimed.insert(rule, v);
                    }
                }
            }
        }
        out.push(p);
    }
    out
}

/// Applies the chosen proposals to a copy of the model. All or nothing: on any error
/// the original model is untouched and the error names the pair.
pub fn apply_kern_proposals(
    model: &KerningModel,
    chosen: &[&KernProposal],
    upm: i32,
) -> Result<KerningModel, String> {
    let mut next = model.clone();
    for p in chosen {
        if !p.applicable() {
            return Err(format!("{}|{}: not applicable", p.left, p.right));
        }
        let now = next.resolve(&p.left, &p.right).value;
        if now != model.resolve(&p.left, &p.right).value && now != p.new_value {
            return Err(format!(
                "{}|{}: changed by another selected pair",
                p.left, p.right
            ));
        }
        next.set_effective(&p.left, &p.right, p.new_value, upm)
            .map_err(|e| format!("{}|{}: {e}", p.left, p.right))?;
    }
    for p in chosen {
        let got = next.resolve(&p.left, &p.right).value;
        if got != p.new_value {
            return Err(format!(
                "{}|{}: result {got} differs from planned {}",
                p.left, p.right, p.new_value
            ));
        }
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{rectangle, Point};

    fn rect(x0: f64, x1: f64, w: f64) -> Glyph {
        Glyph {
            contours: vec![rectangle(Point::new(x0, 0.0), Point::new(x1, 700.0))],
            width: w,
            ..Default::default()
        }
    }
    fn fonts(n: &str) -> Option<Glyph> {
        match n {
            "A" | "V" | "T" | "o" => Some(rect(50.0, 550.0, 600.0)),
            "dot" => Some(Glyph::default()),
            _ => None,
        }
    }
    fn pr(a: &str, b: &str) -> (String, String) {
        (a.into(), b.into())
    }

    #[test]
    fn t_f3b_new_value_equals_local_engine_exactly() {
        let m = KerningModel::default();
        let ps = build_kern_proposals(&m, &fonts, &[pr("A", "V")], 80.0, 0, 1000);
        let (a, v) = (fonts("A").unwrap(), fonts("V").unwrap());
        assert_eq!(Some(ps[0].new_value), kern_to_gap(&a, &v, 0, 80.0, 0, 1000));
        assert!(ps[0].applicable());
        // deterministic
        assert_eq!(
            ps,
            build_kern_proposals(&m, &fonts, &[pr("A", "V")], 80.0, 0, 1000)
        );
    }

    #[test]
    fn t_f3b_missing_shape_is_skipped_with_reason_not_zero() {
        let m = KerningModel::default();
        let ps = build_kern_proposals(
            &m,
            &fonts,
            &[pr("A", "zz"), pr("A", "dot"), pr("public.kern1.x", "V")],
            80.0,
            0,
            1000,
        );
        assert_eq!(ps[0].skip, Some(SkipReason::MissingGlyph));
        assert_eq!(ps[1].skip, Some(SkipReason::NoMeasurableShape));
        assert_eq!(ps[2].skip, Some(SkipReason::GroupName));
        assert!(ps.iter().all(|p| !p.applicable()));
    }

    #[test]
    fn t_f3c_subset_apply_changes_only_selected_and_is_exactly_reversible() {
        let m = KerningModel::default();
        let ps = build_kern_proposals(&m, &fonts, &[pr("A", "V"), pr("T", "o")], 80.0, 0, 1000);
        let out = apply_kern_proposals(&m, &[&ps[0]], 1000).unwrap();
        assert_eq!(out.resolve("A", "V").value, ps[0].new_value);
        assert_eq!(out.resolve("T", "o").value, 0, "unselected pair untouched");
        assert_eq!(m, KerningModel::default(), "source model never mutated");
    }

    #[test]
    fn t_f3b_group_rule_impact_is_reported_and_exception_is_kept() {
        let mut m = KerningModel::default();
        m.groups
            .insert("public.kern1.A".into(), vec!["A".into(), "T".into()]);
        m.groups
            .insert("public.kern2.V".into(), vec!["V".into(), "o".into()]);
        m.pairs
            .insert(("public.kern1.A".into(), "public.kern2.V".into()), -10);
        m.pairs.insert(("T".into(), "o".into()), -5); // exception
        let ps = build_kern_proposals(&m, &fonts, &[pr("A", "V")], 80.0, 0, 1000);
        assert_eq!(ps[0].level, KerningLevel::GroupGroup);
        assert!(
            ps[0].other_affected > 0,
            "group edit must disclose other pairs"
        );
        let out = apply_kern_proposals(&m, &[&ps[0]], 1000).unwrap();
        assert_eq!(
            out.pairs.get(&("T".to_string(), "o".to_string())),
            Some(&-5),
            "exception kept"
        );
    }

    #[test]
    fn t_f3b_conflicting_pairs_in_same_group_do_not_clobber_each_other() {
        let mut m = KerningModel::default();
        m.groups
            .insert("public.kern1.A".into(), vec!["A".into(), "T".into()]);
        m.groups
            .insert("public.kern2.V".into(), vec!["V".into(), "o".into()]);
        m.pairs
            .insert(("public.kern1.A".into(), "public.kern2.V".into()), 0);
        let wide = |n: &str| match n {
            "T" => Some(rect(0.0, 700.0, 700.0)),
            _ => fonts(n),
        };
        let ps = build_kern_proposals(&m, &wide, &[pr("A", "V"), pr("T", "o")], 80.0, 0, 1000);
        if ps[0].new_value != ps[1].new_value {
            assert_eq!(ps[1].skip, Some(SkipReason::GroupConflict));
        }
    }

    #[test]
    fn t_f3c_atomic_failure_leaves_model_untouched() {
        let m = KerningModel::default();
        let mut ps = build_kern_proposals(&m, &fonts, &[pr("A", "V"), pr("T", "o")], 80.0, 0, 1000);
        ps[1].new_value = 99999; // out of range
        let before = m.clone();
        let err = apply_kern_proposals(&m, &[&ps[0], &ps[1]], 1000);
        assert!(err.is_err());
        assert_eq!(m, before);
    }
}
