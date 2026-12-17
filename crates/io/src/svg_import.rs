use crate::photo::{LetterKind, PhotoMetrics};
use font_editor_core::boolean::normalize_winding;
use font_editor_core::{Contour, Glyph, Node, Point};
use std::collections::BTreeMap;
use std::path::Path;

pub const MAX_SVG_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_SVG_POINTS: usize = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SvgIgnoreKind {
    Text,
    Image,
    Gradient,
    FillColor,
    Stroke,
    ClipMaskFilter,
    OpenPath,
}

impl SvgIgnoreKind {
    pub fn label(self, count: usize, en: bool) -> String {
        if !en {
            let noun = match self {
                Self::Text => "teks",
                Self::Image => "gambar raster",
                Self::Gradient => "gradien",
                Self::FillColor => "warna isi",
                Self::Stroke => "garis tepi",
                Self::ClipMaskFilter => "clipPath/mask/filter",
                Self::OpenPath => "jalur terbuka",
            };
            return format!("{count} {noun} diabaikan");
        }
        let (singular, plural) = match self {
            Self::Text => ("text", "texts"),
            Self::Image => ("raster image", "raster images"),
            Self::Gradient => ("gradient", "gradients"),
            Self::FillColor => ("fill color", "fill colors"),
            Self::Stroke => ("stroke", "strokes"),
            Self::ClipMaskFilter => ("clip path/mask/filter", "clip paths/masks/filters"),
            Self::OpenPath => ("open path", "open paths"),
        };
        let noun = if count == 1 { singular } else { plural };
        format!("{count} {noun} ignored")
    }
}

#[derive(Clone, Debug)]
pub struct SvgWarning {
    pub kind: SvgIgnoreKind,
    pub count: usize,
}

#[derive(Clone, Debug)]
pub struct ParsedSvg {
    /// Raw contours in SVG Y-up coordinates (already flipped from SVG Y-down, not yet scaled to glyph metrics).
    pub contours: Vec<Contour>,
    pub view_box_height: f64,
    pub point_count: usize,
    pub warnings: Vec<SvgWarning>,
    pub has_evenodd: bool,
}

pub fn parse_svg_file(path: &Path, en: bool) -> Result<ParsedSvg, String> {
    let meta = std::fs::metadata(path).map_err(|e| {
        if en {
            format!("Could not read SVG file: {e}")
        } else {
            format!("Gagal membaca berkas SVG: {e}")
        }
    })?;
    if meta.len() as usize > MAX_SVG_BYTES {
        return Err(if en {
            "SVG file is larger than 5 MB.".to_string()
        } else {
            "Berkas SVG melebihi batas 5 MB.".to_string()
        });
    }
    let bytes = std::fs::read(path).map_err(|e| {
        if en {
            format!("Could not read SVG file: {e}")
        } else {
            format!("Gagal membaca berkas SVG: {e}")
        }
    })?;
    parse_svg_bytes(&bytes, en)
}

pub fn parse_svg_bytes(bytes: &[u8], en: bool) -> Result<ParsedSvg, String> {
    if bytes.len() > MAX_SVG_BYTES {
        return Err(if en {
            "SVG file is larger than 5 MB.".to_string()
        } else {
            "Berkas SVG melebihi batas 5 MB.".to_string()
        });
    }
    let text = std::str::from_utf8(bytes).map_err(|_| {
        if en {
            "File is not a valid UTF-8 SVG.".to_string()
        } else {
            "Berkas bukan SVG UTF-8 yang valid.".to_string()
        }
    })?;

    let mut counts: BTreeMap<SvgIgnoreKind, usize> = BTreeMap::new();
    let xml = usvg::roxmltree::Document::parse(text).map_err(|_| {
        if en {
            "File is not a valid SVG.".to_string()
        } else {
            "Berkas bukan SVG yang valid atau rusak.".to_string()
        }
    })?;
    if !xml.root_element().has_tag_name("svg") {
        return Err(if en {
            "File does not have an <svg> root element.".to_string()
        } else {
            "Berkas tidak memiliki elemen akar <svg>.".to_string()
        });
    }
    for node in xml.descendants() {
        if !node.is_element() {
            continue;
        }
        match node.tag_name().name() {
            "text" => *counts.entry(SvgIgnoreKind::Text).or_insert(0) += 1,
            "image" => *counts.entry(SvgIgnoreKind::Image).or_insert(0) += 1,
            "clipPath" | "mask" | "filter" => {
                *counts.entry(SvgIgnoreKind::ClipMaskFilter).or_insert(0) += 1
            }
            _ => {}
        }
    }

    let mut opt = usvg::Options::default();
    opt.resources_dir = None;
    opt.image_href_resolver = usvg::ImageHrefResolver {
        resolve_data: Box::new(|_, _, _| None),
        resolve_string: Box::new(|_, _| None),
    };

    let tree = usvg::Tree::from_data(bytes, &opt).map_err(|_| {
        if en {
            "Could not parse SVG shapes.".to_string()
        } else {
            "Gagal mengurai bentuk SVG.".to_string()
        }
    })?;

    let vb_h = tree.size().height().max(1.0) as f64;
    let mut contours = Vec::new();
    let mut point_count = 0usize;
    let mut has_evenodd = false;

    collect_group(
        tree.root(),
        &mut contours,
        &mut point_count,
        &mut has_evenodd,
        &mut counts,
    );

    if point_count > MAX_SVG_POINTS {
        return Err(if en {
            format!("SVG has {point_count} points, exceeding the 20,000 point limit.")
        } else {
            format!("SVG memiliki {point_count} titik, melebihi batas 20.000 titik.")
        });
    }

    if contours.is_empty() {
        return Err(if en {
            "No closed shapes found in SVG.".to_string()
        } else {
            "Tidak ada bentuk tertutup di dalam SVG.".to_string()
        });
    }

    // Normalize winding so evenodd becomes nonzero and outer contours are CCW (C2).
    normalize_winding(&mut contours);

    let warnings = counts
        .into_iter()
        .filter(|(_, c)| *c > 0)
        .map(|(kind, count)| SvgWarning { kind, count })
        .collect();

    Ok(ParsedSvg {
        contours,
        view_box_height: vb_h,
        point_count,
        warnings,
        has_evenodd,
    })
}

fn collect_group(
    group: &usvg::Group,
    contours: &mut Vec<Contour>,
    point_count: &mut usize,
    has_evenodd: &mut bool,
    counts: &mut BTreeMap<SvgIgnoreKind, usize>,
) {
    for child in group.children() {
        match child {
            usvg::Node::Group(g) => {
                collect_group(g, contours, point_count, has_evenodd, counts);
            }
            usvg::Node::Path(p) => {
                if let Some(fill) = p.fill() {
                    if fill.rule() == usvg::FillRule::EvenOdd {
                        *has_evenodd = true;
                    }
                    match fill.paint() {
                        usvg::Paint::LinearGradient(_) | usvg::Paint::RadialGradient(_) => {
                            *counts.entry(SvgIgnoreKind::Gradient).or_insert(0) += 1;
                        }
                        usvg::Paint::Color(_) => {
                            *counts.entry(SvgIgnoreKind::FillColor).or_insert(0) += 1;
                        }
                        usvg::Paint::Pattern(_) => {
                            *counts.entry(SvgIgnoreKind::Gradient).or_insert(0) += 1;
                        }
                    }
                }
                if p.stroke().is_some() {
                    *counts.entry(SvgIgnoreKind::Stroke).or_insert(0) += 1;
                }
                extract_path_contours(p.data(), contours, point_count, counts);
            }
            usvg::Node::Image(_) => {
                *counts.entry(SvgIgnoreKind::Image).or_insert(0) += 1;
            }
            usvg::Node::Text(_) => {
                *counts.entry(SvgIgnoreKind::Text).or_insert(0) += 1;
            }
        }
    }
}

fn extract_path_contours(
    path: &usvg::tiny_skia_path::Path,
    out: &mut Vec<Contour>,
    point_count: &mut usize,
    counts: &mut BTreeMap<SvgIgnoreKind, usize>,
) {
    use usvg::tiny_skia_path::PathSegment;

    let mut cur_nodes: Vec<Node> = Vec::new();
    let mut cur_pos = Point::ZERO;

    let finish_subpath = |nodes: &mut Vec<Node>, closed: bool, out: &mut Vec<Contour>, counts: &mut BTreeMap<SvgIgnoreKind, usize>, point_count: &mut usize| {
        if nodes.is_empty() {
            return;
        }
        if !closed {
            *counts.entry(SvgIgnoreKind::OpenPath).or_insert(0) += 1;
            nodes.clear();
            return;
        }
        // Merge closing duplicate endpoint if last node equals first node.
        if nodes.len() >= 2 && nodes.last().unwrap().p.distance(nodes[0].p) < 1e-4 {
            let last = nodes.pop().unwrap();
            if let Some(in_h) = last.incoming {
                nodes[0].incoming = Some(in_h);
            }
        }
        if nodes.len() >= 2 {
            *point_count += nodes.len();
            out.push(Contour {
                closed: true,
                nodes: std::mem::take(nodes),
            });
        } else {
            nodes.clear();
        }
    };

    for seg in path.segments() {
        match seg {
            PathSegment::MoveTo(pt) => {
                if !cur_nodes.is_empty() {
                    finish_subpath(&mut cur_nodes, false, out, counts, point_count);
                }
                let p = Point::new(pt.x as f64, -(pt.y as f64));
                cur_nodes.push(Node::corner(p));
                cur_pos = p;
            }
            PathSegment::LineTo(pt) => {
                let p = Point::new(pt.x as f64, -(pt.y as f64));
                if cur_nodes.is_empty() {
                    cur_nodes.push(Node::corner(p));
                } else if p.distance(cur_pos) > 1e-5 {
                    cur_nodes.push(Node::corner(p));
                }
                cur_pos = p;
            }
            PathSegment::QuadTo(q, pt) => {
                let q_pt = Point::new(q.x as f64, -(q.y as f64));
                let p2 = Point::new(pt.x as f64, -(pt.y as f64));
                let c1 = cur_pos.lerp(q_pt, 2.0 / 3.0);
                let c2 = p2.lerp(q_pt, 2.0 / 3.0);
                if let Some(prev) = cur_nodes.last_mut() {
                    prev.outgoing = Some(c1);
                }
                let mut n = Node::corner(p2);
                n.incoming = Some(c2);
                cur_nodes.push(n);
                cur_pos = p2;
            }
            PathSegment::CubicTo(c1, c2, pt) => {
                let c1_pt = Point::new(c1.x as f64, -(c1.y as f64));
                let c2_pt = Point::new(c2.x as f64, -(c2.y as f64));
                let p = Point::new(pt.x as f64, -(pt.y as f64));
                if let Some(prev) = cur_nodes.last_mut() {
                    prev.outgoing = Some(c1_pt);
                }
                let mut n = Node::corner(p);
                n.incoming = Some(c2_pt);
                cur_nodes.push(n);
                cur_pos = p;
            }
            PathSegment::Close => {
                finish_subpath(&mut cur_nodes, true, out, counts, point_count);
            }
        }
    }
    if !cur_nodes.is_empty() {
        finish_subpath(&mut cur_nodes, false, out, counts, point_count);
    }
}

pub fn fit_svg_to_metrics(parsed: &ParsedSvg, kind: LetterKind, metrics: PhotoMetrics) -> Glyph {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for c in &parsed.contours {
        for n in &c.nodes {
            for p in [Some(n.p), n.incoming, n.outgoing].into_iter().flatten() {
                min_x = min_x.min(p.x);
                max_x = max_x.max(p.x);
                min_y = min_y.min(p.y);
                max_y = max_y.max(p.y);
            }
        }
    }
    if !min_x.is_finite() || !min_y.is_finite() {
        return Glyph::default();
    }

    let raw_h = (max_y - min_y).max(1.0);
    let raw_w = (max_x - min_x).max(1.0);

    let (target_bottom, target_top) = match kind {
        LetterKind::Upper | LetterKind::Digit => (0.0, metrics.cap_height.max(400.0)),
        LetterKind::Lower => (0.0, metrics.x_height.max(300.0)),
        LetterKind::Ascender => (0.0, metrics.ascender.max(metrics.cap_height).max(450.0)),
        LetterKind::Descender => (
            metrics.descender.min(-100.0),
            metrics.x_height.max(300.0),
        ),
        LetterKind::Punct => {
            let cap = metrics.cap_height.max(400.0);
            let h = cap * (raw_h / parsed.view_box_height.max(1.0));
            (0.0, h.max(20.0))
        }
    };

    let scale = (target_top - target_bottom) / raw_h;
    let sidebearing = 50.0;
    let map_pt = |p: Point| {
        Point::new(
            ((p.x - min_x) * scale + sidebearing).round(),
            ((p.y - min_y) * scale + target_bottom).round(),
        )
    };

    let mut contours: Vec<Contour> = parsed
        .contours
        .iter()
        .map(|c| Contour {
            closed: c.closed,
            nodes: c
                .nodes
                .iter()
                .map(|n| Node {
                    p: map_pt(n.p),
                    incoming: n.incoming.map(map_pt),
                    outgoing: n.outgoing.map(map_pt),
                    smooth: n.smooth,
                })
                .collect(),
        })
        .collect();

    normalize_winding(&mut contours);

    Glyph {
        contours,
        width: (raw_w * scale + sidebearing * 2.0).round().max(120.0),
        components: Vec::new(),
        anchors: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use font_editor_core::check::{check_glyph, RuleCode};

    fn default_metrics() -> PhotoMetrics {
        PhotoMetrics {
            ascender: 800.0,
            cap_height: 700.0,
            x_height: 500.0,
            descender: -200.0,
        }
    }

    #[test]
    fn t24_t25_t26_t27_svg_import_core() {
        // T-24: SVG letter "O" with outer + inner hole
        let svg_o = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
            <path d="M50,10 C75,10 90,25 90,50 C90,75 75,90 50,90 C25,90 10,75 10,50 C10,25 25,10 50,10 Z M50,28 C36,28 28,36 28,50 C28,64 36,72 50,72 C64,72 72,64 72,50 C72,36 64,28 50,28 Z"/>
        </svg>"#;
        let parsed = parse_svg_bytes(svg_o, false).unwrap();
        assert_eq!(parsed.contours.len(), 2);
        let glyph = fit_svg_to_metrics(&parsed, LetterKind::Upper, default_metrics());
        assert_eq!(glyph.contours.len(), 2);
        let c2: Vec<_> = check_glyph("O", &glyph, &[])
            .into_iter()
            .filter(|f| f.code == RuleCode::C2)
            .collect();
        assert!(c2.is_empty(), "O should have valid C2 winding: {c2:?}");

        // T-25: SVG with nested group + transform
        let svg_tx = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200">
            <g transform="translate(20,30)"><g transform="scale(2)"><rect x="10" y="10" width="30" height="40"/></g></g>
        </svg>"#;
        let parsed_tx = parse_svg_bytes(svg_tx, false).unwrap();
        let g_tx = fit_svg_to_metrics(&parsed_tx, LetterKind::Upper, default_metrics());
        assert_eq!(g_tx.contours.len(), 1);

        // T-26: SVG with text, fill color, stroke, open line
        let svg_warn = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
            <text x="10" y="20">Hi</text>
            <rect x="10" y="10" width="80" height="80" fill="#ff0000" stroke="#000000" stroke-width="2"/>
            <line x1="0" y1="0" x2="100" y2="100" stroke="#000000"/>
        </svg>"##;
        let parsed_w = parse_svg_bytes(svg_warn, false).unwrap();
        assert!(parsed_w.warnings.iter().any(|w| w.kind == SvgIgnoreKind::Text && w.count == 1));
        assert!(parsed_w.warnings.iter().any(|w| w.kind == SvgIgnoreKind::FillColor));
        assert!(parsed_w.warnings.iter().any(|w| w.kind == SvgIgnoreKind::Stroke));

        // T-27: Non-SVG or empty
        assert!(parse_svg_bytes(b"not svg at all", false).is_err());
        assert!(parse_svg_bytes(b"<svg xmlns='http://www.w3.org/2000/svg'></svg>", false).is_err());
    }

    #[test]
    fn t176_t177_evenodd_rounded_rect_arc_quad_and_limits() {
        // T-176: evenodd ring + rounded rect + arc + quad curve
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200">
            <path fill-rule="evenodd" d="M20,20 L180,20 L180,180 L20,180 Z M50,50 L150,50 L150,150 L50,150 Z"/>
            <rect x="10" y="10" width="40" height="40" rx="8" ry="8"/>
            <path d="M100,10 A40,40 0 1,1 99,10 Z"/>
            <path d="M10,100 Q50,20 90,100 L90,150 L10,150 Z"/>
        </svg>"#;
        let parsed = parse_svg_bytes(svg, false).unwrap();
        assert!(parsed.has_evenodd);
        let metrics = default_metrics();

        let g_upper = fit_svg_to_metrics(&parsed, LetterKind::Upper, metrics.clone());
        let (min_y, max_y) = bounds_y(&g_upper);
        assert!((min_y - 0.0).abs() <= 1.0 && (max_y - metrics.cap_height).abs() <= 1.0);
        let c2_u: Vec<_> = check_glyph("A", &g_upper, &[]).into_iter().filter(|f| f.code == RuleCode::C2).collect();
        assert!(c2_u.is_empty());

        let g_desc = fit_svg_to_metrics(&parsed, LetterKind::Descender, metrics.clone());
        let (d_min_y, d_max_y) = bounds_y(&g_desc);
        assert!((d_min_y - metrics.descender).abs() <= 1.0 && (d_max_y - metrics.x_height).abs() <= 1.0);

        // T-177: > 5 MB rejected, external image not loaded
        let big = vec![b' '; MAX_SVG_BYTES + 10];
        assert!(parse_svg_bytes(&big, false).is_err());

        let ext_img = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
            <image href="file:///C:/nonexistent/secret.png" width="50" height="50"/>
            <rect x="10" y="10" width="80" height="80"/>
        </svg>"#;
        let parsed_img = parse_svg_bytes(ext_img, false).unwrap();
        assert!(parsed_img.warnings.iter().any(|w| w.kind == SvgIgnoreKind::Image && w.count == 1));
    }

    #[test]
    fn svg_warning_labels_singular_and_plural() {
        assert_eq!(SvgIgnoreKind::Text.label(1, true), "1 text ignored");
        assert_eq!(SvgIgnoreKind::Text.label(2, true), "2 texts ignored");
        assert_eq!(SvgIgnoreKind::Image.label(1, true), "1 raster image ignored");
        assert_eq!(SvgIgnoreKind::Image.label(2, true), "2 raster images ignored");
        assert_eq!(SvgIgnoreKind::Gradient.label(1, true), "1 gradient ignored");
        assert_eq!(SvgIgnoreKind::Gradient.label(2, true), "2 gradients ignored");
        assert_eq!(SvgIgnoreKind::FillColor.label(1, true), "1 fill color ignored");
        assert_eq!(SvgIgnoreKind::FillColor.label(2, true), "2 fill colors ignored");
        assert_eq!(SvgIgnoreKind::Stroke.label(1, true), "1 stroke ignored");
        assert_eq!(SvgIgnoreKind::Stroke.label(2, true), "2 strokes ignored");
        assert_eq!(SvgIgnoreKind::ClipMaskFilter.label(1, true), "1 clip path/mask/filter ignored");
        assert_eq!(SvgIgnoreKind::ClipMaskFilter.label(2, true), "2 clip paths/masks/filters ignored");
        assert_eq!(SvgIgnoreKind::OpenPath.label(1, true), "1 open path ignored");
        assert_eq!(SvgIgnoreKind::OpenPath.label(2, true), "2 open paths ignored");

        for kind in [
            SvgIgnoreKind::Text,
            SvgIgnoreKind::Image,
            SvgIgnoreKind::Gradient,
            SvgIgnoreKind::FillColor,
            SvgIgnoreKind::Stroke,
            SvgIgnoreKind::ClipMaskFilter,
            SvgIgnoreKind::OpenPath,
        ] {
            assert!(!kind.label(1, true).contains("(s)"));
            assert!(!kind.label(2, true).contains("(s)"));
        }
        assert_eq!(SvgIgnoreKind::Text.label(1, false), "1 teks diabaikan");
        assert_eq!(SvgIgnoreKind::Text.label(2, false), "2 teks diabaikan");
    }

    fn bounds_y(g: &Glyph) -> (f64, f64) {
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for c in &g.contours {
            for n in &c.nodes {
                min_y = min_y.min(n.p.y);
                max_y = max_y.max(n.p.y);
            }
        }
        (min_y, max_y)
    }
}
