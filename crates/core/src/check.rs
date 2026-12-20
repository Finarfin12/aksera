use crate::boolean::{
    check_winding_ok, contour_signed_area, contour_to_bezpath, normalize_winding, remove_overlap,
    reverse_contour,
};
use crate::{Contour, Glyph, Point};
use kurbo::{CubicBez, Line, ParamCurve, ParamCurveExtrema, Shape};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RuleCode {
    C1,
    C2,
    C3,
    C4,
    C5,
    C6,
    C7,
    C8,
    C9,
}

impl RuleCode {
    pub fn as_str(self) -> &'static str {
        match self {
            RuleCode::C1 => "C1",
            RuleCode::C2 => "C2",
            RuleCode::C3 => "C3",
            RuleCode::C4 => "C4",
            RuleCode::C5 => "C5",
            RuleCode::C6 => "C6",
            RuleCode::C7 => "C7",
            RuleCode::C8 => "C8",
            RuleCode::C9 => "C9",
        }
    }

    pub fn from_code(s: &str) -> Option<Self> {
        match s {
            "C1" => Some(RuleCode::C1),
            "C2" => Some(RuleCode::C2),
            "C3" => Some(RuleCode::C3),
            "C4" => Some(RuleCode::C4),
            "C5" => Some(RuleCode::C5),
            "C6" => Some(RuleCode::C6),
            "C7" => Some(RuleCode::C7),
            "C8" => Some(RuleCode::C8),
            "C9" => Some(RuleCode::C9),
            _ => None,
        }
    }

    /// Short finding name, the single source for the Check panel, the AI prompt and `run_checks`.
    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (RuleCode::C1, false) => "Kontur terbuka",
            (RuleCode::C1, true) => "Open contour",
            (RuleCode::C2, false) => "Arah salah",
            (RuleCode::C2, true) => "Wrong direction",
            (RuleCode::C3, false) => "Titik ekstrem hilang",
            (RuleCode::C3, true) => "Missing extrema",
            (RuleCode::C4, false) => "Tumpang tindih",
            (RuleCode::C4, true) => "Overlapping contours",
            (RuleCode::C5, false) => "Kontur ganda",
            (RuleCode::C5, true) => "Duplicate contour",
            (RuleCode::C6, false) => "Kontur terlalu kecil",
            (RuleCode::C6, true) => "Tiny contour",
            (RuleCode::C7, false) => "Titik berlebih atau kembar",
            (RuleCode::C7, true) => "Redundant or duplicate points",
            (RuleCode::C8, false) => "Komponen bermasalah",
            (RuleCode::C8, true) => "Problematic component",
            (RuleCode::C9, false) => "Karakter ganda",
            (RuleCode::C9, true) => "Duplicate character",
        }
    }

    pub fn severity(self) -> Severity {
        match self {
            RuleCode::C1 | RuleCode::C2 | RuleCode::C5 | RuleCode::C6 | RuleCode::C9 => {
                Severity::Error
            }
            RuleCode::C3 | RuleCode::C4 | RuleCode::C7 | RuleCode::C8 => Severity::Warning,
        }
    }

    pub fn auto_fixable(self) -> bool {
        !matches!(self, RuleCode::C9)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub code: RuleCode,
    pub severity: Severity,
    pub glyph: String,
    pub contour: Option<usize>,
    pub node: Option<usize>,
    pub pos: Option<Point>,
    pub fixable: bool,
    pub ignored: bool,
    pub detail: String,
}

pub fn check_glyph(name: &str, glyph: &Glyph, ignored_codes: &[String]) -> Vec<Finding> {
    let ignored: BTreeSet<&str> = ignored_codes.iter().map(|s| s.as_str()).collect();
    let mut out = Vec::new();
    let push = |out: &mut Vec<Finding>,
                code: RuleCode,
                contour: Option<usize>,
                node: Option<usize>,
                pos: Option<Point>,
                fixable: bool,
                detail: String| {
        out.push(Finding {
            code,
            severity: code.severity(),
            glyph: name.to_string(),
            contour,
            node,
            pos,
            fixable,
            ignored: ignored.contains(code.as_str()),
            detail,
        });
    };

    // C1: Open contours
    for (ci, c) in glyph.contours.iter().enumerate() {
        if !c.closed && !c.nodes.is_empty() {
            push(
                &mut out,
                RuleCode::C1,
                Some(ci),
                Some(0),
                Some(c.nodes[0].p),
                true,
                "open contour".into(),
            );
        }
    }

    // C2: Wrong winding (only when closed contours exist)
    if glyph.contours.iter().any(|c| c.closed && c.nodes.len() >= 3) && !check_winding_ok(&glyph.contours) {
        let depths = crate::boolean::nesting_depths(&glyph.contours);
        for (ci, c) in glyph.contours.iter().enumerate() {
            if !c.closed || c.nodes.len() < 3 {
                continue;
            }
            let area = contour_signed_area(c);
            if area.abs() < 1e-6 {
                continue;
            }
            let should_pos = depths[ci] % 2 == 0;
            if (should_pos && area < 0.0) || (!should_pos && area > 0.0) {
                push(
                    &mut out,
                    RuleCode::C2,
                    Some(ci),
                    Some(0),
                    Some(c.nodes[0].p),
                    true,
                    if should_pos { "outer should be CCW" } else { "hole should be CW" }.into(),
                );
            }
        }
    }

    // C3: Missing extrema (> 1 unit from endpoints)
    for (ci, c) in glyph.contours.iter().enumerate() {
        for si in 0..c.segments() {
            let Some(bez) = c.curve(si) else { continue };
            let next_i = (si + 1) % c.nodes.len();
            let a = &c.nodes[si];
            let b = &c.nodes[next_i];
            if a.outgoing.is_none() && b.incoming.is_none() {
                continue;
            }
            for t in bez.extrema() {
                if !(0.005..0.995).contains(&t) {
                    continue;
                }
                let p = bez.eval(t);
                let dist_end = p.distance(bez.p0).min(p.distance(bez.p3));
                if dist_end > 1.0 {
                    push(
                        &mut out,
                        RuleCode::C3,
                        Some(ci),
                        Some(si),
                        Some(p),
                        true,
                        format!("extremum at ({:.0}, {:.0})", p.x, p.y),
                    );
                }
            }
        }
    }

    // C4: Overlapping contours or self-intersection
    if let Some((ci, p)) = find_overlap(glyph) {
        push(
            &mut out,
            RuleCode::C4,
            Some(ci),
            None,
            Some(p),
            true,
            "overlapping contours".into(),
        );
    }

    // C5: Duplicate contours
    for i in 0..glyph.contours.len() {
        for j in (i + 1)..glyph.contours.len() {
            if contours_equal(&glyph.contours[i], &glyph.contours[j]) {
                let p = glyph.contours[j].nodes.first().map(|n| n.p);
                push(
                    &mut out,
                    RuleCode::C5,
                    Some(j),
                    Some(0),
                    p,
                    true,
                    format!("duplicate of contour {}", i + 1),
                );
            }
        }
    }

    // C6: Too small contour (1 or 2 nodes with negligible area / straight lines)
    for (ci, c) in glyph.contours.iter().enumerate() {
        if !c.nodes.is_empty() && c.nodes.len() <= 2 {
            let has_curve = c
                .nodes
                .iter()
                .any(|n| n.incoming.is_some() || n.outgoing.is_some());
            if !has_curve || contour_signed_area(c).abs() < 1.0 {
                push(
                    &mut out,
                    RuleCode::C6,
                    Some(ci),
                    Some(0),
                    Some(c.nodes[0].p),
                    true,
                    format!("{} node(s)", c.nodes.len()),
                );
            }
        }
    }

    // C7: Redundant / duplicate points
    for (ci, c) in glyph.contours.iter().enumerate() {
        let n = c.nodes.len();
        if n < 2 {
            continue;
        }
        for i in 0..n {
            let next = (i + 1) % n;
            if !c.closed && i + 1 >= n {
                continue;
            }
            let a = &c.nodes[i];
            let b = &c.nodes[next];
            if a.p.distance(b.p) < 1e-3
                && a.outgoing.is_none_or(|h| h.distance(a.p) < 1e-3)
                && b.incoming.is_none_or(|h| h.distance(b.p) < 1e-3)
            {
                push(
                    &mut out,
                    RuleCode::C7,
                    Some(ci),
                    Some(next),
                    Some(b.p),
                    true,
                    "duplicate point".into(),
                );
                continue;
            }
            if c.closed && n >= 3 {
                let prev = (i + n - 1) % n;
                let pa = &c.nodes[prev];
                if pa.outgoing.is_none()
                    && a.incoming.is_none()
                    && a.outgoing.is_none()
                    && b.incoming.is_none()
                {
                    if is_collinear_on_segment(pa.p, a.p, b.p, 0.25) {
                        push(
                            &mut out,
                            RuleCode::C7,
                            Some(ci),
                            Some(i),
                            Some(a.p),
                            true,
                            "redundant collinear point".into(),
                        );
                    }
                }
            }
        }
    }

    // C8: Problematic components
    let mut seen_comp: Vec<(String, [i64; 6])> = Vec::new();
    for (idx, comp) in glyph.components.iter().enumerate() {
        if comp.base.trim().is_empty() {
            push(
                &mut out,
                RuleCode::C8,
                None,
                Some(idx),
                Some(Point::new(comp.transform[4], comp.transform[5])),
                false,
                "empty component base".into(),
            );
            continue;
        }
        let q = [
            (comp.transform[0] * 1000.0).round() as i64,
            (comp.transform[1] * 1000.0).round() as i64,
            (comp.transform[2] * 1000.0).round() as i64,
            (comp.transform[3] * 1000.0).round() as i64,
            (comp.transform[4] * 1000.0).round() as i64,
            (comp.transform[5] * 1000.0).round() as i64,
        ];
        let key = (comp.base.clone(), q);
        if seen_comp.contains(&key) {
            push(
                &mut out,
                RuleCode::C8,
                None,
                Some(idx),
                Some(Point::new(comp.transform[4], comp.transform[5])),
                true,
                format!("duplicate component '{}'", comp.base),
            );
        } else {
            seen_comp.push(key);
        }
        let sx = (comp.transform[0] * comp.transform[0] + comp.transform[1] * comp.transform[1]).sqrt();
        let sy = (comp.transform[2] * comp.transform[2] + comp.transform[3] * comp.transform[3]).sqrt();
        if (sx - 1.0).abs() > 1e-3 || (sy - 1.0).abs() > 1e-3 {
            push(
                &mut out,
                RuleCode::C8,
                None,
                Some(idx),
                Some(Point::new(comp.transform[4], comp.transform[5])),
                false,
                format!("scaled component '{}' ({:.2}, {:.2})", comp.base, sx, sy),
            );
        }
    }

    out.sort_by_key(|f| (f.severity, f.code, f.contour.unwrap_or(usize::MAX)));
    out
}

pub fn check_font_unicodes(
    entries: &[(String, Option<char>)],
    ignore_map: &BTreeMap<String, Vec<String>>,
) -> Vec<Finding> {
    let mut by_char: BTreeMap<char, Vec<String>> = BTreeMap::new();
    for (name, ch) in entries {
        if let Some(c) = *ch {
            by_char.entry(c).or_default().push(name.clone());
        }
    }
    let mut out = Vec::new();
    for (ch, names) in by_char {
        if names.len() > 1 {
            for name in &names {
                let ignored = ignore_map
                    .get(name)
                    .is_some_and(|v| v.iter().any(|s| s == "C9"));
                out.push(Finding {
                    code: RuleCode::C9,
                    severity: Severity::Error,
                    glyph: name.clone(),
                    contour: None,
                    node: None,
                    pos: None,
                    fixable: false,
                    ignored,
                    detail: format!("U+{:04X} shared by {}", ch as u32, names.join(", ")),
                });
            }
        }
    }
    out
}

fn contours_equal(a: &Contour, b: &Contour) -> bool {
    if a.closed != b.closed || a.nodes.len() != b.nodes.len() || a.nodes.is_empty() {
        return false;
    }
    a.nodes.iter().zip(&b.nodes).all(|(na, nb)| {
        na.p.distance(nb.p) < 1e-3
            && match (na.incoming, nb.incoming) {
                (Some(p), Some(q)) => p.distance(q) < 1e-3,
                (None, None) => true,
                _ => false,
            }
            && match (na.outgoing, nb.outgoing) {
                (Some(p), Some(q)) => p.distance(q) < 1e-3,
                (None, None) => true,
                _ => false,
            }
    })
}

fn is_collinear_on_segment(a: Point, b: Point, c: Point, tol: f64) -> bool {
    let ac = c - a;
    let len = ac.hypot();
    if len < 1e-6 {
        return true;
    }
    let ab = b - a;
    let cross = ac.cross(ab).abs() / len;
    let t = ab.dot(ac) / (len * len);
    cross <= tol && (-1e-4..=1.0001).contains(&t)
}

fn flatten_contour_segments(c: &Contour, steps: usize) -> Vec<(Point, Point)> {
    let mut segs = Vec::new();
    for si in 0..c.segments() {
        let Some(bez) = c.curve(si) else { continue };
        let next = (si + 1) % c.nodes.len();
        if c.nodes[si].outgoing.is_none() && c.nodes[next].incoming.is_none() {
            segs.push((bez.p0, bez.p3));
        } else {
            let mut prev = bez.eval(0.0);
            for k in 1..=steps {
                let p = bez.eval(k as f64 / steps as f64);
                segs.push((prev, p));
                prev = p;
            }
        }
    }
    segs
}

fn segments_properly_intersect(a: Point, b: Point, c: Point, d: Point) -> Option<Point> {
    let r = b - a;
    let s = d - c;
    let denom = r.cross(s);
    if denom.abs() < 1e-6 {
        return None;
    }
    let qp = c - a;
    let t = qp.cross(s) / denom;
    let u = qp.cross(r) / denom;
    if t > 0.01 && t < 0.99 && u > 0.01 && u < 0.99 {
        Some(a + r * t)
    } else {
        None
    }
}

fn find_overlap(glyph: &Glyph) -> Option<(usize, Point)> {
    let closed_idx: Vec<usize> = glyph
        .contours
        .iter()
        .enumerate()
        .filter(|(_, c)| c.closed && c.nodes.len() >= 3)
        .map(|(i, _)| i)
        .collect();
    let bboxes: Vec<_> = closed_idx
        .iter()
        .map(|&i| contour_to_bezpath(&glyph.contours[i]).bounding_box())
        .collect();
    let flat: Vec<_> = closed_idx
        .iter()
        .map(|&i| flatten_contour_segments(&glyph.contours[i], 8))
        .collect();

    // Check self-intersection inside each contour.
    for (k, segs) in flat.iter().enumerate() {
        let m = segs.len();
        for i in 0..m {
            for j in (i + 2)..m {
                if i == 0 && j + 1 == m {
                    continue;
                }
                if segs[i].0.distance(segs[j].0) < 1e-3 || segs[i].1.distance(segs[j].1) < 1e-3 {
                    continue;
                }
                if let Some(p) = segments_properly_intersect(segs[i].0, segs[i].1, segs[j].0, segs[j].1) {
                    return Some((closed_idx[k], p));
                }
            }
        }
    }

    // Check pairwise intersection between contours.
    for a in 0..closed_idx.len() {
        for b in (a + 1)..closed_idx.len() {
            if !bboxes[a].overlaps(bboxes[b]) {
                continue;
            }
            for &(p0, p1) in &flat[a] {
                for &(q0, q1) in &flat[b] {
                    if let Some(p) = segments_properly_intersect(p0, p1, q0, q1) {
                        return Some((closed_idx[b], p));
                    }
                }
            }
        }
    }
    None
}

pub fn fix_finding(glyph: &mut Glyph, code: RuleCode, contour: Option<usize>) -> bool {
    let before = glyph.clone();
    match code {
        RuleCode::C1 => {
            if let Some(ci) = contour {
                if let Some(c) = glyph.contours.get_mut(ci) {
                    if !c.closed && c.nodes.len() >= 2 {
                        c.closed = true;
                    }
                }
            } else {
                for c in &mut glyph.contours {
                    if !c.closed && c.nodes.len() >= 2 {
                        c.closed = true;
                    }
                }
            }
        }
        RuleCode::C2 => {
            if let Some(ci) = contour {
                let depths = crate::boolean::nesting_depths(&glyph.contours);
                if let (Some(c), Some(&d)) = (glyph.contours.get_mut(ci), depths.get(ci)) {
                    let area = contour_signed_area(c);
                    let should_pos = d % 2 == 0;
                    if (should_pos && area < 0.0) || (!should_pos && area > 0.0) {
                        reverse_contour(c);
                    }
                }
            } else {
                normalize_winding(&mut glyph.contours);
            }
        }
        RuleCode::C3 => {
            crate::cleanup::add_extrema(glyph, contour.map(|c| vec![c]).as_deref());
        }
        RuleCode::C4 => {
            if glyph.contours.iter().all(|c| c.closed) {
                if let Ok(res) = remove_overlap(&glyph.contours) {
                    if !res.is_empty() {
                        glyph.contours = res;
                    }
                }
            }
        }
        RuleCode::C5 => {
            let mut keep = Vec::new();
            for c in glyph.contours.drain(..) {
                if !keep.iter().any(|existing: &Contour| contours_equal(existing, &c)) {
                    keep.push(c);
                }
            }
            glyph.contours = keep;
        }
        RuleCode::C6 => {
            if let Some(ci) = contour {
                if ci < glyph.contours.len() && glyph.contours[ci].nodes.len() <= 2 {
                    glyph.contours.remove(ci);
                }
            } else {
                glyph.contours.retain(|c| {
                    c.nodes.len() > 2
                        || (c.nodes.len() == 2
                            && c.nodes
                                .iter()
                                .any(|n| n.incoming.is_some() || n.outgoing.is_some())
                            && contour_signed_area(c).abs() >= 1.0)
                });
            }
        }
        RuleCode::C7 => {
            crate::cleanup::remove_redundant_points(glyph, contour.map(|c| vec![c]).as_deref());
        }
        RuleCode::C8 => {
            let mut seen: Vec<(String, [i64; 6])> = Vec::new();
            glyph.components.retain(|comp| {
                let q = [
                    (comp.transform[0] * 1000.0).round() as i64,
                    (comp.transform[1] * 1000.0).round() as i64,
                    (comp.transform[2] * 1000.0).round() as i64,
                    (comp.transform[3] * 1000.0).round() as i64,
                    (comp.transform[4] * 1000.0).round() as i64,
                    (comp.transform[5] * 1000.0).round() as i64,
                ];
                let key = (comp.base.clone(), q);
                if !comp.base.trim().is_empty() && seen.contains(&key) {
                    false
                } else {
                    seen.push(key);
                    true
                }
            });
        }
        RuleCode::C9 => return false,
    }
    *glyph != before
}

pub fn fix_all_glyph(glyph: &mut Glyph, ignored_codes: &[String]) -> (usize, usize) {
    let findings = check_glyph("", glyph, ignored_codes);
    let mut fixed = 0usize;
    let mut manual = 0usize;
    let mut seen_fix = BTreeSet::new();
    for f in findings {
        if f.ignored {
            continue;
        }
        if !f.fixable {
            manual += 1;
            continue;
        }
        if seen_fix.insert(f.code) {
            if fix_finding(glyph, f.code, None) {
                fixed += 1;
            }
        }
    }
    // Second pass ordering ensures clean winding after closing/overlap removal.
    if seen_fix.contains(&RuleCode::C1) || seen_fix.contains(&RuleCode::C4) {
        let _ = fix_finding(glyph, RuleCode::C2, None);
    }
    (fixed, manual)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StemBand {
    Neutral,
    Thick,
    Thin,
}

#[derive(Clone, Debug)]
pub struct StemSample {
    pub p0: Point,
    pub p1: Point,
    pub width: f64,
    pub band: StemBand,
}

/// Measures the dominant upright stem thickness via a horizontal slice at `y_slice`.
pub fn measure_stem_width(glyph: &Glyph, y_slice: f64) -> Option<f64> {
    let mut xs = Vec::new();
    for c in &glyph.contours {
        if !c.closed {
            continue;
        }
        for si in 0..c.segments() {
            let Some(bez) = c.curve(si) else { continue };
            collect_horizontal_crossings(bez, y_slice, &mut xs);
        }
    }
    xs.sort_by(|a, b| a.total_cmp(b));
    let mut spans = Vec::new();
    let mut i = 0;
    while i + 1 < xs.len() {
        let w = xs[i + 1] - xs[i];
        if w > 1.0 {
            spans.push(w);
        }
        i += 2;
    }
    if spans.is_empty() {
        return None;
    }
    spans.sort_by(|a, b| a.total_cmp(b));
    Some(spans[spans.len() / 2])
}

/// Builds horizontal stem thickness samples across the glyph against `ref_width` (±10% neutral).
pub fn stem_thickness_map(glyph: &Glyph, ref_width: f64) -> Vec<StemSample> {
    let mut samples = Vec::new();
    if ref_width <= 1.0 {
        return samples;
    }
    let Some(bounds) = glyph.bounds() else {
        return samples;
    };
    let steps = 16;
    for k in 1..steps {
        let y = bounds.y0 + bounds.height() * (k as f64 / steps as f64);
        let mut xs = Vec::new();
        for c in &glyph.contours {
            if !c.closed {
                continue;
            }
            for si in 0..c.segments() {
                let Some(bez) = c.curve(si) else { continue };
                collect_horizontal_crossings(bez, y, &mut xs);
            }
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        let mut i = 0;
        while i + 1 < xs.len() {
            let x0 = xs[i];
            let x1 = xs[i + 1];
            let w = x1 - x0;
            if w > 1.0 && w < ref_width * 2.5 {
                let ratio = (w - ref_width) / ref_width;
                let band = if ratio > 0.10 {
                    StemBand::Thick
                } else if ratio < -0.10 {
                    StemBand::Thin
                } else {
                    StemBand::Neutral
                };
                samples.push(StemSample {
                    p0: Point::new(x0, y),
                    p1: Point::new(x1, y),
                    width: w,
                    band,
                });
            }
            i += 2;
        }
    }
    samples
}

fn collect_horizontal_crossings(bez: CubicBez, y: f64, out: &mut Vec<f64>) {
    let bb = ParamCurveExtrema::bounding_box(&bez);
    if y < bb.y0 || y > bb.y1 {
        return;
    }
    let line = Line::new(Point::new(bb.x0 - 10.0, y), Point::new(bb.x1 + 10.0, y));
    for hit in kurbo::PathSeg::Cubic(bez).intersect_line(line) {
        let p = bez.eval(hit.segment_t);
        if !out.iter().any(|&x| (x - p.x).abs() < 1e-2) {
            out.push(p.x);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ellipse, rectangle, Component, Node};

    #[test]
    fn t50_to_t53_c1_c2_c3_c4() {
        // C1: open contour
        let mut open = rectangle(Point::new(0.0, 0.0), Point::new(200.0, 200.0));
        open.closed = false;
        let g_open = Glyph { contours: vec![open], ..Default::default() };
        assert!(check_glyph("a", &g_open, &[]).iter().any(|f| f.code == RuleCode::C1));
        let mut g_fixed = g_open.clone();
        assert!(fix_finding(&mut g_fixed, RuleCode::C1, None));
        assert!(!check_glyph("a", &g_fixed, &[]).iter().any(|f| f.code == RuleCode::C1));

        // C2: wrong winding
        let mut cw = rectangle(Point::new(0.0, 0.0), Point::new(200.0, 200.0));
        reverse_contour(&mut cw);
        let g_cw = Glyph { contours: vec![cw], ..Default::default() };
        assert!(check_glyph("b", &g_cw, &[]).iter().any(|f| f.code == RuleCode::C2));
        let mut g_fixed = g_cw.clone();
        assert!(fix_finding(&mut g_fixed, RuleCode::C2, None));
        assert!(!check_glyph("b", &g_fixed, &[]).iter().any(|f| f.code == RuleCode::C2));

        // C3: missing extremum (arch curve without node at top)
        let mut n0 = Node::corner(Point::new(0.0, 0.0));
        n0.outgoing = Some(Point::new(0.0, 400.0));
        let mut n1 = Node::corner(Point::new(400.0, 0.0));
        n1.incoming = Some(Point::new(400.0, 400.0));
        let n2 = Node::corner(Point::new(200.0, -100.0));
        let g_ext = Glyph {
            contours: vec![Contour { nodes: vec![n0, n1, n2], closed: true }],
            ..Default::default()
        };
        assert!(check_glyph("c", &g_ext, &[]).iter().any(|f| f.code == RuleCode::C3));
        let mut g_fixed = g_ext.clone();
        assert!(fix_finding(&mut g_fixed, RuleCode::C3, None));
        assert!(!check_glyph("c", &g_fixed, &[]).iter().any(|f| f.code == RuleCode::C3));

        // C4: overlap
        let r1 = rectangle(Point::new(0.0, 0.0), Point::new(200.0, 200.0));
        let r2 = rectangle(Point::new(100.0, 100.0), Point::new(300.0, 300.0));
        let g_ov = Glyph { contours: vec![r1, r2], ..Default::default() };
        assert!(check_glyph("d", &g_ov, &[]).iter().any(|f| f.code == RuleCode::C4));
        let mut g_fixed = g_ov.clone();
        assert!(fix_finding(&mut g_fixed, RuleCode::C4, None));
        assert!(!check_glyph("d", &g_fixed, &[]).iter().any(|f| f.code == RuleCode::C4));

        // Clean ellipse passes C1-C4
        let g_clean = Glyph {
            contours: vec![ellipse(Point::new(0.0, 0.0), Point::new(400.0, 500.0))],
            ..Default::default()
        };
        assert!(check_glyph("o", &g_clean, &[]).is_empty());
    }

    #[test]
    fn t56_c5_to_c9_and_fix_all() {
        let r = rectangle(Point::new(0.0, 0.0), Point::new(200.0, 200.0));
        let tiny = Contour {
            nodes: vec![Node::corner(Point::new(10.0, 10.0))],
            closed: false,
        };
        let mut dup_pt = r.clone();
        dup_pt.nodes.insert(1, Node::corner(Point::new(200.0, 0.0)));
        let comp = Component { base: "a".into(), transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] };
        let scaled = Component { base: "b".into(), transform: [1.5, 0.0, 0.0, 1.0, 0.0, 0.0] };
        let mut g = Glyph {
            contours: vec![r.clone(), r, tiny, dup_pt],
            components: vec![comp.clone(), comp, scaled],
            ..Default::default()
        };
        let found = check_glyph("x", &g, &[]);
        for code in [RuleCode::C5, RuleCode::C6, RuleCode::C7, RuleCode::C8] {
            assert!(found.iter().any(|f| f.code == code), "expected {code:?}");
        }
        let (fixed, manual) = fix_all_glyph(&mut g, &[]);
        assert!(fixed >= 3);
        assert!(manual >= 1);

        // C9 duplicate unicode
        let c9 = check_font_unicodes(
            &[("a".into(), Some('a')), ("a.alt".into(), Some('a')), ("b".into(), Some('b'))],
            &BTreeMap::new(),
        );
        assert_eq!(c9.len(), 2);
        assert!(c9.iter().all(|f| f.code == RuleCode::C9));
    }

    #[test]
    fn t156_stem_thickness_measure_and_map() {
        let mut n = Glyph::default();
        n.contours.push(rectangle(Point::new(50.0, 0.0), Point::new(130.0, 500.0)));
        n.contours.push(rectangle(Point::new(300.0, 0.0), Point::new(380.0, 500.0)));
        let w = measure_stem_width(&n, 250.0).unwrap();
        assert!((w - 80.0).abs() < 1.0);

        // Thick stem (30% thicker = 104)
        let thick = Glyph {
            contours: vec![rectangle(Point::new(50.0, 0.0), Point::new(154.0, 500.0))],
            ..Default::default()
        };
        let samples = stem_thickness_map(&thick, w);
        assert!(!samples.is_empty());
        assert!(samples.iter().any(|s| s.band == StemBand::Thick));
    }
}
