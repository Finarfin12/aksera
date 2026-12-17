use crate::{Glyph, Point};
use kurbo::{flatten, PathEl};
use std::collections::BTreeMap;

pub const KERN1_PREFIX: &str = "public.kern1.";
pub const KERN2_PREFIX: &str = "public.kern2.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KerningLevel {
    None,
    GlyphGlyph,
    GlyphGroup,
    GroupGlyph,
    GroupGroup,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KerningResolution {
    pub value: i32,
    pub level: KerningLevel,
    pub key: (String, String),
    pub is_exception: bool,
    pub other_affected: usize,
    pub group_value: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExceptionEntry {
    pub left: String,
    pub right: String,
    pub value: i32,
    pub group_key: (String, String),
    pub group_value: i32,
    pub same_as_group: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct KerningModel {
    pub groups: BTreeMap<String, Vec<String>>,
    pub pairs: BTreeMap<(String, String), i32>,
}

impl KerningModel {
    pub fn is_kern_group(name: &str) -> bool {
        name.starts_with(KERN1_PREFIX) || name.starts_with(KERN2_PREFIX)
    }

    pub fn group_for_left(&self, glyph: &str) -> Option<&str> {
        self.groups
            .iter()
            .find(|(k, members)| k.starts_with(KERN1_PREFIX) && members.iter().any(|m| m == glyph))
            .map(|(k, _)| k.as_str())
    }

    pub fn group_for_right(&self, glyph: &str) -> Option<&str> {
        self.groups
            .iter()
            .find(|(k, members)| k.starts_with(KERN2_PREFIX) && members.iter().any(|m| m == glyph))
            .map(|(k, _)| k.as_str())
    }

    /// Underlying group-level value ignoring an exact `(left, right)` override.
    pub fn underlying_group_rule(&self, left: &str, right: &str) -> Option<((String, String), i32)> {
        let g1 = self.group_for_left(left);
        let g2 = self.group_for_right(right);
        if let Some(g2) = g2 {
            let k = (left.to_string(), g2.to_string());
            if let Some(&v) = self.pairs.get(&k) {
                return Some((k, v));
            }
        }
        if let Some(g1) = g1 {
            let k = (g1.to_string(), right.to_string());
            if let Some(&v) = self.pairs.get(&k) {
                return Some((k, v));
            }
        }
        if let (Some(g1), Some(g2)) = (g1, g2) {
            let k = (g1.to_string(), g2.to_string());
            if let Some(&v) = self.pairs.get(&k) {
                return Some((k, v));
            }
        }
        None
    }

    fn expand_side(&self, key: &str) -> Vec<String> {
        if Self::is_kern_group(key) {
            self.groups.get(key).cloned().unwrap_or_default()
        } else {
            vec![key.to_string()]
        }
    }

    fn count_other_affected(&self, key: &(String, String), self_left: &str, self_right: &str) -> usize {
        if !Self::is_kern_group(&key.0) && !Self::is_kern_group(&key.1) {
            return 0;
        }
        let lefts = self.expand_side(&key.0);
        let rights = self.expand_side(&key.1);
        let mut count = 0usize;
        for l in &lefts {
            for r in &rights {
                if l == self_left && r == self_right {
                    continue;
                }
                let res_key = self.resolve_raw_key(l, r);
                if res_key.as_ref() == Some(key) {
                    count += 1;
                }
            }
        }
        count
    }

    fn resolve_raw_key(&self, left: &str, right: &str) -> Option<(String, String)> {
        let k0 = (left.to_string(), right.to_string());
        if self.pairs.contains_key(&k0) {
            return Some(k0);
        }
        let g1 = self.group_for_left(left);
        let g2 = self.group_for_right(right);
        if let Some(g2) = g2 {
            let k = (left.to_string(), g2.to_string());
            if self.pairs.contains_key(&k) {
                return Some(k);
            }
        }
        if let Some(g1) = g1 {
            let k = (g1.to_string(), right.to_string());
            if self.pairs.contains_key(&k) {
                return Some(k);
            }
        }
        if let (Some(g1), Some(g2)) = (g1, g2) {
            let k = (g1.to_string(), g2.to_string());
            if self.pairs.contains_key(&k) {
                return Some(k);
            }
        }
        None
    }

    /// UFO 3 lookup order: glyph|glyph > glyph|group > group|glyph > group|group.
    pub fn resolve(&self, left: &str, right: &str) -> KerningResolution {
        let g1 = self.group_for_left(left);
        let g2 = self.group_for_right(right);
        let exact = (left.to_string(), right.to_string());
        let underlying = self.underlying_group_rule(left, right);
        if let Some(&v) = self.pairs.get(&exact) {
            return KerningResolution {
                value: v,
                level: KerningLevel::GlyphGlyph,
                key: exact,
                is_exception: underlying.is_some(),
                other_affected: 0,
                group_value: underlying.map(|(_, gv)| gv),
            };
        }
        if let Some(g2) = g2 {
            let k = (left.to_string(), g2.to_string());
            if let Some(&v) = self.pairs.get(&k) {
                let other = self.count_other_affected(&k, left, right);
                let grp_val = g1.and_then(|g1| self.pairs.get(&(g1.to_string(), g2.to_string())).copied());
                return KerningResolution {
                    value: v,
                    level: KerningLevel::GlyphGroup,
                    key: k,
                    is_exception: grp_val.is_some(),
                    other_affected: other,
                    group_value: grp_val,
                };
            }
        }
        if let Some(g1) = g1 {
            let k = (g1.to_string(), right.to_string());
            if let Some(&v) = self.pairs.get(&k) {
                let other = self.count_other_affected(&k, left, right);
                let grp_val = g2.and_then(|g2| self.pairs.get(&(g1.to_string(), g2.to_string())).copied());
                return KerningResolution {
                    value: v,
                    level: KerningLevel::GroupGlyph,
                    key: k,
                    is_exception: grp_val.is_some(),
                    other_affected: other,
                    group_value: grp_val,
                };
            }
        }
        if let (Some(g1), Some(g2)) = (g1, g2) {
            let k = (g1.to_string(), g2.to_string());
            if let Some(&v) = self.pairs.get(&k) {
                let other = self.count_other_affected(&k, left, right);
                return KerningResolution {
                    value: v,
                    level: KerningLevel::GroupGroup,
                    key: k,
                    is_exception: false,
                    other_affected: other,
                    group_value: Some(v),
                };
            }
        }
        KerningResolution {
            value: 0,
            level: KerningLevel::None,
            key: exact,
            is_exception: false,
            other_affected: 0,
            group_value: None,
        }
    }

    pub fn validate_value(value: i32, upm: i32) -> Result<i32, String> {
        let limit = upm.max(1);
        if value < -limit || value > limit {
            return Err(format!("Kerning {value} out of range (-{limit}..+{limit})."));
        }
        Ok(value)
    }

    /// Writes `value` at the currently effective level for `(left, right)`.
    pub fn set_effective(&mut self, left: &str, right: &str, value: i32, upm: i32) -> Result<KerningResolution, String> {
        Self::validate_value(value, upm)?;
        let res = self.resolve(left, right);
        let key = if res.level == KerningLevel::None {
            (left.to_string(), right.to_string())
        } else {
            res.key.clone()
        };
        if value == 0 && !res.is_exception && res.level == KerningLevel::GlyphGlyph {
            self.pairs.remove(&key);
        } else if value == 0 && res.level == KerningLevel::None {
            self.pairs.remove(&key);
        } else {
            self.pairs.insert(key, value);
        }
        Ok(self.resolve(left, right))
    }

    /// Forces a glyph|glyph exception pair regardless of group rules.
    pub fn set_exception(&mut self, left: &str, right: &str, value: i32, upm: i32) -> Result<(), String> {
        Self::validate_value(value, upm)?;
        self.pairs.insert((left.to_string(), right.to_string()), value);
        Ok(())
    }

    /// Removes a specific kerning key (e.g. an exception or list entry).
    pub fn remove_pair(&mut self, key: &(String, String)) -> Option<i32> {
        self.pairs.remove(key)
    }

    /// Adds `glyph` to a `public.kern1.*` or `public.kern2.*` group.
    /// Enforces at most one left group and one right group per glyph.
    pub fn add_to_group(&mut self, group_name: &str, glyph: &str, move_if_present: bool) -> Result<Option<String>, String> {
        if !Self::is_kern_group(group_name) {
            return Err(format!("Group name must start with {KERN1_PREFIX} or {KERN2_PREFIX}."));
        }
        let prefix = if group_name.starts_with(KERN1_PREFIX) { KERN1_PREFIX } else { KERN2_PREFIX };
        let existing = self
            .groups
            .iter()
            .find(|(k, members)| k.starts_with(prefix) && k.as_str() != group_name && members.iter().any(|m| m == glyph))
            .map(|(k, _)| k.clone());
        if let Some(old) = existing.as_ref() {
            if !move_if_present {
                return Err(format!("{glyph} already belongs to {old}."));
            }
            if let Some(members) = self.groups.get_mut(old) {
                members.retain(|m| m != glyph);
            }
        }
        let entry = self.groups.entry(group_name.to_string()).or_default();
        if !entry.iter().any(|m| m == glyph) {
            entry.push(glyph.to_string());
        }
        Ok(existing)
    }

    pub fn remove_from_group(&mut self, group_name: &str, glyph: &str) {
        if let Some(members) = self.groups.get_mut(group_name) {
            members.retain(|m| m != glyph);
        }
    }

    pub fn exception_audit(&self) -> Vec<ExceptionEntry> {
        let mut out = Vec::new();
        for ((l, r), &value) in &self.pairs {
            if Self::is_kern_group(l) || Self::is_kern_group(r) {
                continue;
            }
            if let Some((group_key, group_value)) = self.underlying_group_rule(l, r) {
                out.push(ExceptionEntry {
                    left: l.clone(),
                    right: r.clone(),
                    value,
                    group_key,
                    group_value,
                    same_as_group: value == group_value,
                });
            }
        }
        out
    }

    pub fn remove_redundant_exceptions(&mut self) -> usize {
        let redundant: Vec<(String, String)> = self
            .exception_audit()
            .into_iter()
            .filter(|e| e.same_as_group)
            .map(|e| (e.left, e.right))
            .collect();
        let count = redundant.len();
        for k in redundant {
            self.pairs.remove(&k);
        }
        count
    }
}

/// Flattens all contours of a glyph into line segments `(a, b)` for fast preview and slicing.
pub fn flatten_glyph_segments(glyph: &Glyph, tolerance: f64) -> Vec<(Point, Point)> {
    let mut segs = Vec::new();
    for c in &glyph.contours {
        let mut path = kurbo::BezPath::new();
        if c.nodes.is_empty() {
            continue;
        }
        path.move_to(c.nodes[0].p);
        for i in 0..c.segments() {
            if let Some(b) = c.curve(i) {
                path.curve_to(b.p1, b.p2, b.p3);
            }
        }
        if c.closed {
            path.close_path();
        }
        let mut cur = Point::ZERO;
        let mut start = Point::ZERO;
        flatten(path.elements().iter().copied(), tolerance.max(0.1), |el| match el {
            PathEl::MoveTo(p) => {
                cur = p;
                start = p;
            }
            PathEl::LineTo(p) => {
                if (p - cur).hypot() > 1e-6 {
                    segs.push((cur, p));
                }
                cur = p;
            }
            PathEl::ClosePath => {
                if (start - cur).hypot() > 1e-6 {
                    segs.push((cur, start));
                }
                cur = start;
            }
            _ => {}
        });
    }
    segs
}

/// Horizontal ink span `(min_x, max_x)` at height `y`.
pub fn slice_x_span(segs: &[(Point, Point)], y: f64) -> Option<(f64, f64)> {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    for &(a, b) in segs {
        let (y0, y1) = (a.y, b.y);
        if (y0 <= y && y < y1) || (y1 <= y && y < y0) {
            let t = (y - y0) / (y1 - y0);
            let x = a.x + t * (b.x - a.x);
            if x < min_x {
                min_x = x;
            }
            if x > max_x {
                max_x = x;
            }
        }
    }
    if min_x.is_finite() {
        Some((min_x, max_x))
    } else {
        None
    }
}

/// Computes average left and right side depths from bbox edge to ink, capped at `max_depth`.
pub fn side_depths(glyph: &Glyph, baseline: f64, ref_height: f64, max_depth: f64) -> Option<(f64, f64)> {
    let bounds = glyph.bounds()?;
    let segs = flatten_glyph_segments(glyph, 0.5);
    let step = 10.0;
    let mut y = baseline;
    let mut left_sum = 0.0;
    let mut right_sum = 0.0;
    let mut n = 0usize;
    let cap = max_depth.max(0.0);
    while y <= ref_height + 1e-6 {
        if let Some((min_x, max_x)) = slice_x_span(&segs, y) {
            left_sum += (min_x - bounds.x0).clamp(0.0, cap);
            right_sum += (bounds.x1 - max_x).clamp(0.0, cap);
        } else {
            left_sum += cap;
            right_sum += cap;
        }
        n += 1;
        y += step;
    }
    if n == 0 {
        None
    } else {
        Some((left_sum / n as f64, right_sum / n as f64))
    }
}

/// Computes new `(left, right)` sidebearings using the Stage 3 8c auto-spacing formula.
pub fn auto_space_bearings(
    glyph: &Glyph,
    ref_glyph: &Glyph,
    baseline: f64,
    ref_height: f64,
    depth_ratio: f64,
    tightness: f64,
    allow_negative: bool,
) -> Option<(f64, f64)> {
    let max_depth = ref_height.max(1.0) * depth_ratio.clamp(0.01, 1.0);
    let (ref_dl, ref_dr) = side_depths(ref_glyph, baseline, ref_height, max_depth)?;
    let (ref_l, ref_r) = ref_glyph.bearings();
    let target_l = ref_l + ref_dl;
    let target_r = ref_r + ref_dr;
    let (dl, dr) = side_depths(glyph, baseline, ref_height, max_depth)?;
    let mut nl = (target_l - dl + tightness).round();
    let mut nr = (target_r - dr + tightness).round();
    if !allow_negative {
        nl = nl.max(0.0);
        nr = nr.max(0.0);
    }
    Some((nl, nr))
}

/// Minimum horizontal gap between `left_glyph` and `right_glyph` (placed at `left.width + kern`).
pub fn pair_min_gap(left_glyph: &Glyph, right_glyph: &Glyph, kern: f64) -> Option<f64> {
    let lb = left_glyph.bounds()?;
    let rb = right_glyph.bounds()?;
    let y_lo = lb.y0.max(rb.y0);
    let y_hi = lb.y1.min(rb.y1);
    if y_hi <= y_lo {
        return None;
    }
    let l_segs = flatten_glyph_segments(left_glyph, 0.5);
    let r_segs = flatten_glyph_segments(right_glyph, 0.5);
    let shift = left_glyph.width + kern;
    let mut y = y_lo;
    let mut min_gap = f64::INFINITY;
    while y <= y_hi + 1e-6 {
        if let (Some((_, l_max)), Some((r_min, _))) = (slice_x_span(&l_segs, y), slice_x_span(&r_segs, y)) {
            let gap = (r_min + shift) - l_max;
            if gap < min_gap {
                min_gap = gap;
            }
        }
        y += 5.0;
    }
    min_gap.is_finite().then_some(min_gap)
}

/// Computes new integer kerning value to achieve `target_gap` between `left_glyph` and `right_glyph`.
/// Returns `None` if the two glyphs have no overlapping vertical range.
pub fn kern_to_gap(
    left_glyph: &Glyph,
    right_glyph: &Glyph,
    current_kern: i32,
    target_gap: f64,
    ignore_below: i32,
    upm: i32,
) -> Option<i32> {
    let gap = pair_min_gap(left_glyph, right_glyph, current_kern as f64)?;
    let delta = (target_gap - gap).round() as i32;
    if delta.abs() < ignore_below.max(0) {
        return Some(current_kern);
    }
    let limit = upm.max(1);
    Some((current_kern + delta).clamp(-limit, limit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ellipse, rectangle, Anchor, Component};

    fn rect_glyph(x0: f64, y0: f64, x1: f64, y1: f64, width: f64) -> Glyph {
        Glyph {
            contours: vec![rectangle(Point::new(x0, y0), Point::new(x1, y1))],
            width,
            components: vec![],
            anchors: vec![],
        }
    }

    #[test]
    fn t40_t46_sidebearings_shift_contours_components_anchors_and_inv3() {
        let mut g = rect_glyph(50.0, 0.0, 450.0, 700.0, 500.0);
        g.components.push(Component {
            base: "dot".into(),
            transform: [1.0, 0.0, 0.0, 1.0, 200.0, 750.0],
        });
        g.anchors.push(Anchor {
            name: "top".into(),
            x: 250.0,
            y: 720.0,
        });
        g.set_left(80.0); // +30
        let (l, r) = g.bearings();
        assert_eq!(l, 80.0);
        assert_eq!(r, 50.0);
        assert_eq!(g.width, 530.0);
        assert_eq!(g.components[0].transform[4], 230.0);
        assert_eq!(g.anchors[0].x, 280.0);
        // INV-3: width == left + shape_width + right
        let b = g.bounds().unwrap();
        assert_eq!(g.width, l + b.width() + r);

        // Space glyph has no bounds; only width applies
        let mut space = Glyph::default();
        space.width = 250.0;
        space.set_left(40.0);
        assert_eq!(space.width, 250.0);
        space.set_right(300.0);
        assert_eq!(space.width, 300.0);
    }

    #[test]
    fn t42_group_precedence_affected_count_and_audit() {
        let mut km = KerningModel::default();
        for g in ["A", "Aacute", "Agrave"] {
            assert_eq!(km.add_to_group("public.kern1.A", g, false).unwrap(), None);
        }
        for g in ["V", "W"] {
            assert_eq!(km.add_to_group("public.kern2.V", g, false).unwrap(), None);
        }
        km.pairs.insert(("public.kern1.A".into(), "public.kern2.V".into()), -60);
        km.set_exception("Agrave", "V", -20, 1000).unwrap();

        assert_eq!(km.resolve("Agrave", "V").value, -20);
        assert!(km.resolve("Agrave", "V").is_exception);
        let aw = km.resolve("Aacute", "W");
        assert_eq!(aw.value, -60);
        assert_eq!(aw.level, KerningLevel::GroupGroup);
        // 6 total pairs - self (Aacute|W) - exception (Agrave|V) = 4 other affected pairs
        assert_eq!(aw.other_affected, 4);

        let updated = km.set_effective("Aacute", "W", -50, 1000).unwrap();
        assert_eq!(updated.value, -50);
        assert_eq!(km.resolve("A", "V").value, -50);
        assert_eq!(km.resolve("Agrave", "V").value, -20);

        // Audit finds Agrave|V
        let audit = km.exception_audit();
        assert_eq!(audit.len(), 1);
        assert_eq!(audit[0].left, "Agrave");
        assert_eq!(audit[0].right, "V");
        assert_eq!(audit[0].group_value, -50);
        assert!(!audit[0].same_as_group);

        // Removing exception falls back to group value -50
        km.remove_pair(&("Agrave".into(), "V".into()));
        assert_eq!(km.resolve("Agrave", "V").value, -50);

        // Redundant exception removal
        km.set_exception("A", "V", -50, 1000).unwrap();
        assert_eq!(km.remove_redundant_exceptions(), 1);
        assert!(!km.pairs.contains_key(&("A".into(), "V".into())));
    }

    #[test]
    fn t45_auto_space_keeps_reference_and_tightens_round() {
        let n = rect_glyph(60.0, 0.0, 460.0, 500.0, 520.0);
        let o = Glyph {
            contours: vec![ellipse(Point::new(60.0, 0.0), Point::new(460.0, 500.0))],
            width: 520.0,
            components: vec![],
            anchors: vec![],
        };
        let (nl, nr) = auto_space_bearings(&n, &n, 0.0, 500.0, 0.15, 0.0, false).unwrap();
        assert_eq!((nl, nr), (60.0, 60.0));
        let (ol, or) = auto_space_bearings(&o, &n, 0.0, 500.0, 0.15, 0.0, false).unwrap();
        assert!(ol < nl && or < nr, "o sidebearings ({ol},{or}) must be smaller than n ({nl},{nr})");
    }

    #[test]
    fn t44_kern_to_distance_hits_target_gap_and_skips_no_overlap() {
        let a = rect_glyph(20.0, 0.0, 420.0, 700.0, 460.0);
        let v = rect_glyph(30.0, 0.0, 430.0, 700.0, 460.0);
        let new_k = kern_to_gap(&a, &v, 0, 80.0, 0, 1000).unwrap();
        let resulting_gap = pair_min_gap(&a, &v, new_k as f64).unwrap();
        assert!((resulting_gap - 80.0).abs() <= 1.0, "got gap {resulting_gap}");

        // Non-overlapping vertical ranges return None
        let dot = rect_glyph(10.0, 600.0, 110.0, 700.0, 120.0);
        let comma = rect_glyph(10.0, -150.0, 110.0, 50.0, 120.0);
        assert!(kern_to_gap(&dot, &comma, 0, 80.0, 0, 1000).is_none());
    }
}
