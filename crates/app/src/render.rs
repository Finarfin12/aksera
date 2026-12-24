use super::*;
use kurbo::ParamCurve;

pub fn thumbnail(painter: &egui::Painter, g: &Glyph, rect: Rect, color: Color32, fill: bool) {
    let Some(bounds) = g.bounds() else {
        return;
    };
    let scale = (rect.width() / bounds.width().max(1.0) as f32)
        .min(rect.height() / bounds.height().max(1.0) as f32);
    let center = bounds.center();
    let screen = |p: Point| {
        Pos2::new(
            rect.center().x + (p.x - center.x) as f32 * scale,
            rect.center().y - (p.y - center.y) as f32 * scale,
        )
    };
    glyph_shape(painter, g, screen, color, 1.5, fill);
}

/// Draws a glyph either filled (closed contours via even-odd scan conversion plus open
/// contours stroked so unfinished sketches remain visible) or as an outline.
pub fn glyph_shape(
    painter: &egui::Painter,
    g: &Glyph,
    screen: impl Fn(Point) -> Pos2,
    color: Color32,
    stroke_width: f32,
    fill: bool,
) {
    if fill {
        filled(painter, g, &screen, color);
        open_contours(painter, g, &screen, color, stroke_width);
    } else {
        outline(painter, g, screen, color, stroke_width);
    }
}

pub fn outline(
    painter: &egui::Painter,
    g: &Glyph,
    screen: impl Fn(Point) -> Pos2,
    color: Color32,
    width: f32,
) {
    for c in &g.contours {
        for i in 0..c.segments() {
            let b = c.curve(i).unwrap();
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [screen(b.p0), screen(b.p1), screen(b.p2), screen(b.p3)],
                false,
                Color32::TRANSPARENT,
                Stroke::new(width, color),
            ));
        }
    }
}

pub fn open_contours(
    painter: &egui::Painter,
    g: &Glyph,
    screen: impl Fn(Point) -> Pos2,
    color: Color32,
    width: f32,
) {
    for c in &g.contours {
        if c.closed {
            continue;
        }
        for i in 0..c.segments() {
            let b = c.curve(i).unwrap();
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [screen(b.p0), screen(b.p1), screen(b.p2), screen(b.p3)],
                false,
                Color32::TRANSPARENT,
                Stroke::new(width, color),
            ));
        }
    }
}

// Even-odd scan conversion supports holes and concave outlines. Curves are flattened
// only for display; the editable model and UFO keep their exact cubic controls.
pub fn filled(painter: &egui::Painter, g: &Glyph, screen: impl Fn(Point) -> Pos2, color: Color32) {
    let mut edges = vec![];
    let mut ys = vec![];
    for c in &g.contours {
        if !c.closed {
            continue;
        }
        for i in 0..c.segments() {
            let curve = c.curve(i).unwrap();
            let curved =
                c.nodes[i].outgoing.is_some() || c.nodes[(i + 1) % c.nodes.len()].incoming.is_some();
            let steps = if curved { 24 } else { 1 };
            let mut a = curve.p0;
            for k in 1..=steps {
                let b = curve.eval(k as f64 / steps as f64);
                ys.push(a.y);
                ys.push(b.y);
                if (a.y - b.y).abs() > 1e-8 {
                    edges.push((a, b));
                }
                a = b;
            }
        }
    }
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
    let mut mesh = egui::Mesh::default();
    for band in ys.windows(2) {
        let (y0, y1) = (band[0], band[1]);
        let ym = (y0 + y1) * 0.5;
        let x_at = |(a, b): (Point, Point), y: f64| a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y);
        let mut active: Vec<_> = edges
            .iter()
            .copied()
            .filter(|(a, b)| ym > a.y.min(b.y) && ym < a.y.max(b.y))
            .collect();
        active.sort_by(|&a, &b| x_at(a, ym).total_cmp(&x_at(b, ym)));
        for pair in active.chunks_exact(2) {
            let points = [
                Point::new(x_at(pair[0], y0), y0),
                Point::new(x_at(pair[1], y0), y0),
                Point::new(x_at(pair[1], y1), y1),
                Point::new(x_at(pair[0], y1), y1),
            ];
            let base = mesh.vertices.len() as u32;
            for p in points {
                mesh.colored_vertex(screen(p), color);
            }
            mesh.add_triangle(base, base + 1, base + 2);
            mesh.add_triangle(base, base + 2, base + 3);
        }
    }
    if !mesh.vertices.is_empty() {
        painter.add(mesh);
    }
}

#[cfg(test)]
mod fill_sync_tests {
    use super::*;
    use font_editor_core::{Contour, Node};

    fn glyph_with_hole() -> Glyph {
        let mut g = Glyph::default();
        g.contours.push(font_editor_core::rectangle(
            (50.0, 0.0).into(),
            (450.0, 500.0).into(),
        ));
        let mut inner = font_editor_core::rectangle((150.0, 100.0).into(), (350.0, 400.0).into());
        inner.nodes.reverse();
        g.contours.push(inner);
        g
    }

    fn glyph_open_only() -> Glyph {
        let mut g = Glyph::default();
        g.contours.push(Contour {
            nodes: vec![
                Node {
                    p: Point::new(50.0, 50.0),
                    incoming: None,
                    outgoing: None,
                    smooth: false,
                },
                Node {
                    p: Point::new(250.0, 450.0),
                    incoming: None,
                    outgoing: None,
                    smooth: false,
                },
                Node {
                    p: Point::new(450.0, 50.0),
                    incoming: None,
                    outgoing: None,
                    smooth: false,
                },
            ],
            closed: false,
        });
        g
    }

    fn count_shapes(shapes: &[egui::epaint::ClippedShape]) -> (usize, usize, usize) {
        let mut meshes = 0;
        let mut triangles = 0;
        let mut beziers = 0;
        fn walk(
            s: &egui::epaint::Shape,
            meshes: &mut usize,
            triangles: &mut usize,
            beziers: &mut usize,
        ) {
            match s {
                egui::epaint::Shape::Mesh(m) if !m.indices.is_empty() => {
                    *meshes += 1;
                    *triangles += m.indices.len() / 3;
                }
                egui::epaint::Shape::CubicBezier(_) => *beziers += 1,
                egui::epaint::Shape::Vec(v) => {
                    for child in v {
                        walk(child, meshes, triangles, beziers);
                    }
                }
                _ => {}
            }
        }
        for cs in shapes {
            walk(&cs.shape, &mut meshes, &mut triangles, &mut beziers);
        }
        (meshes, triangles, beziers)
    }

    #[test]
    fn t1_thumbnail_fill_true_emits_filled_mesh() {
        let g = glyph_with_hole();
        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(120.0, 120.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw_input, |ui| {
            thumbnail(
                ui.painter(),
                &g,
                Rect::from_min_size(Pos2::ZERO, Vec2::new(80.0, 80.0)),
                Color32::BLACK,
                true,
            );
        });
        out.textures_delta.clear();
        let (meshes, triangles, beziers) = count_shapes(&out.shapes);
        assert!(meshes >= 1 && triangles > 0, "fill=true must emit a filled Mesh");
        assert_eq!(beziers, 0, "closed glyph with fill=true must not emit outline beziers");
    }

    #[test]
    fn t2_thumbnail_fill_false_emits_outline_without_mesh() {
        let g = glyph_with_hole();
        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(120.0, 120.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw_input, |ui| {
            thumbnail(
                ui.painter(),
                &g,
                Rect::from_min_size(Pos2::ZERO, Vec2::new(80.0, 80.0)),
                Color32::BLACK,
                false,
            );
        });
        out.textures_delta.clear();
        let (meshes, triangles, beziers) = count_shapes(&out.shapes);
        assert_eq!(meshes, 0, "fill=false must not emit a filled Mesh");
        assert_eq!(triangles, 0);
        assert!(beziers >= 8, "outer + inner rect outlines must emit CubicBezierShape");
    }

    #[test]
    fn t3_thumbnail_fill_true_keeps_open_contours_visible() {
        let g = glyph_open_only();
        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(120.0, 120.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw_input, |ui| {
            thumbnail(
                ui.painter(),
                &g,
                Rect::from_min_size(Pos2::ZERO, Vec2::new(80.0, 80.0)),
                Color32::BLACK,
                true,
            );
        });
        out.textures_delta.clear();
        let (meshes, _, beziers) = count_shapes(&out.shapes);
        assert_eq!(meshes, 0, "open-only glyph has no filled region");
        assert_eq!(beziers, 2, "open contour segments must still be drawn when fill=true");
    }
}
