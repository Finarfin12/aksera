use super::*;
use egui_phosphor::regular as ico;
use font_editor_core::style::{apply_style_effect, StyleEffect};
use font_editor_io::GuideLine;

pub struct StyleState {
    pub scope: usize,
    pub effect_idx: usize,
    pub bolden: f64,
    pub slant: f64,
    pub scale_width: f64,
    pub round_radius: f64,
    pub outline_w: f64,
    pub shadow_dx: f64,
    pub shadow_dy: f64,
    pub ink_trap: f64,
    pub stroke_w: f64,
    pub stroke_round: bool,

    pub pencil_smoothness: f64,
    pub pencil_trail: Vec<Point>,
    pub brush_width: f64,
    pub brush_round: bool,
    pub brush_trail: Vec<Point>,
    pub last_measure_width: Option<f64>,
    pub knife_line: Option<(Point, Point)>,
    pub ruler_line: Option<(Point, Point)>,

    pub sketch_opacity: f32,
    pub sketch_unlocked: bool,
    pub trace_threshold: u8,
    pub sketch_tex_key: String,
    pub sketch_tex: Option<(egui::TextureHandle, [u32; 2])>,
    pub sketch_drag: Option<(Point, [f64; 6])>,
}

impl Default for StyleState {
    fn default() -> Self {
        Self {
            scope: 0,
            effect_idx: 0,
            bolden: 20.0,
            slant: 12.0,
            scale_width: 115.0,
            round_radius: 24.0,
            outline_w: 20.0,
            shadow_dx: 30.0,
            shadow_dy: -30.0,
            ink_trap: 15.0,
            stroke_w: 40.0,
            stroke_round: false,

            pencil_smoothness: 6.0,
            pencil_trail: Vec::new(),
            brush_width: 40.0,
            brush_round: true,
            brush_trail: Vec::new(),
            last_measure_width: None,
            knife_line: None,
            ruler_line: None,

            sketch_opacity: 0.35,
            sketch_unlocked: false,
            trace_threshold: 128,
            sketch_tex_key: String::new(),
            sketch_tex: None,
            sketch_drag: None,
        }
    }
}

impl EditorApp {
    pub fn active_style_effect(&self) -> StyleEffect {
        match self.style.effect_idx {
            0 => StyleEffect::Bolden { delta: self.style.bolden },
            1 => StyleEffect::Slant { degrees: self.style.slant },
            2 => StyleEffect::ScaleWidth { percent: self.style.scale_width },
            3 => StyleEffect::RoundCorners { radius: self.style.round_radius },
            4 => StyleEffect::Outline { thickness: self.style.outline_w },
            5 => StyleEffect::Shadow { dx: self.style.shadow_dx, dy: self.style.shadow_dy },
            6 => StyleEffect::InkTrap { depth: self.style.ink_trap },
            _ => StyleEffect::StrokeToShape {
                width: self.style.stroke_w,
                round_cap: self.style.stroke_round,
            },
        }
    }

    pub fn style_effect_is_neutral(&self) -> bool {
        match self.style.effect_idx {
            0 => self.style.bolden.abs() < 0.1,
            1 => self.style.slant.abs() < 0.1,
            2 => (self.style.scale_width - 100.0).abs() < 0.1,
            3 => self.style.round_radius < 0.5,
            5 => self.style.shadow_dx.abs() < 0.1 && self.style.shadow_dy.abs() < 0.1,
            6 => self.style.ink_trap < 0.5,
            _ => false,
        }
    }

    pub fn style_preview_glyph(&self) -> Option<Glyph> {
        if self.glyph.contours.is_empty() || self.style_effect_is_neutral() {
            return None;
        }
        let mut preview = self.glyph.clone();
        apply_style_effect(&mut preview, self.active_style_effect());
        Some(preview)
    }

    pub fn apply_style_to_scope(&mut self) {
        let effect = self.active_style_effect();
        let names: Vec<String> = match self.style.scope {
            0 => vec![self.active_name.clone()],
            1 => {
                if self.stage.tabs.is_empty() {
                    vec![self.active_name.clone()]
                } else {
                    self.stage.tabs.clone()
                }
            }
            _ => self.document.names(),
        };
        if names.is_empty() {
            return;
        }
        if names.len() == 1 && names[0] == self.active_name {
            self.edit(|g| apply_style_effect(g, effect));
        } else {
            let before = self.snapshot();
            for name in &names {
                if name == &self.active_name {
                    apply_style_effect(&mut self.glyph, effect);
                    self.check.mark_dirty(name);
                } else if let Some(mut g) = self.model(name) {
                    apply_style_effect(&mut g, effect);
                    if let Some(buf) = self.buffers.get_mut(name) {
                        buf.glyph = g;
                    } else {
                        let saved = self.document.model(name).unwrap_or_else(|_| g.clone());
                        self.buffers.insert(
                            name.clone(),
                            GlyphBuffer {
                                glyph: g,
                                saved,
                                history: History::default(),
                            },
                        );
                    }
                    self.check.mark_dirty(name);
                }
            }
            self.stage.metadata_dirty = true;
            self.record_project(before);
        }
        self.run_check_now();
        let en = text::english();
        self.notify(if en {
            format!("Style applied to {} glyph(s)", names.len())
        } else {
            format!("Gaya diterapkan ke {} glyph", names.len())
        });
    }

    pub fn import_sketch_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Image", &["png", "jpg", "jpeg"])
            .pick_file()
        else {
            return;
        };
        let Ok(bytes) = std::fs::read(&path) else {
            self.fail(if text::english() { "Failed to read image file" } else { "Gagal membaca berkas gambar" }.to_string());
            return;
        };
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("sketch");
        let before = self.snapshot();
        let active = self.active_name.clone();
        match self.document.import_sketch_bytes(&active, stem, &bytes) {
            Ok(_) => {
                self.style.sketch_tex_key.clear();
                self.style.sketch_tex = None;
                self.stage.metadata_dirty = true;
                self.record_project(before);
                self.notify(if text::english() { "Sketch imported" } else { "Sketsa diimpor" });
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn trace_active_sketch(&mut self) {
        let active = self.active_name.clone();
        let threshold = self.style.trace_threshold;
        match self.document.trace_sketch(&active, threshold) {
            Ok(contours) => {
                if contours.is_empty() {
                    self.notify(if text::english() { "No shapes detected at this threshold" } else { "Tidak ada bentuk terdeteksi pada ambang ini" });
                    return;
                }
                let count = contours.len();
                self.edit(|g| g.contours.extend(contours));
                self.run_check_now();
                self.notify(if text::english() {
                    format!("Traced {count} contour(s)")
                } else {
                    format!("Menjiplak {count} kontur")
                });
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn style_dock_ui(&mut self, ui: &mut egui::Ui) {
        let en = text::english();
        let pro = self.stage.settings.pro;
        let scopes = if en {
            ["This glyph", "Selected glyphs", "All glyphs"]
        } else {
            ["Glyph ini", "Glyph terpilih", "Semua glyph"]
        };
        ui.horizontal(|ui| {
            ui.label(if en { "Scope" } else { "Cakupan" });
            egui::ComboBox::from_id_salt("style-scope")
                .selected_text(scopes[self.style.scope.min(2)])
                .show_ui(ui, |ui| {
                    for (i, label) in scopes.iter().enumerate() {
                        ui.selectable_value(&mut self.style.scope, i, *label);
                    }
                });
        });
        ui.add_space(4.0);

        let effects: &[(usize, &str, &str, bool)] = &[
            (0, "Tebalkan / Tipiskan", "Bolden / Thin", false),
            (1, "Miringkan", "Slant", false),
            (2, "Lebarkan / Sempitkan", "Scale width", false),
            (3, "Bulatkan sudut", "Round corners", false),
            (4, "Outline", "Outline", true),
            (5, "Bayangan", "Shadow", true),
            (6, "Ink trap", "Ink trap", true),
            (7, "Goresan jadi bentuk", "Stroke to shape", true),
        ];
        if !pro && self.style.effect_idx >= 4 {
            self.style.effect_idx = 0;
        }
        let current_label = effects
            .iter()
            .find(|e| e.0 == self.style.effect_idx)
            .map(|e| if en { e.2 } else { e.1 })
            .unwrap_or("Style");
        ui.horizontal(|ui| {
            ui.label(if en { "Effect" } else { "Efek" });
            egui::ComboBox::from_id_salt("style-effect")
                .selected_text(current_label)
                .show_ui(ui, |ui| {
                    for &(idx, id_lbl, en_lbl, is_pro) in effects {
                        if is_pro && !pro {
                            continue;
                        }
                        ui.selectable_value(
                            &mut self.style.effect_idx,
                            idx,
                            if en { en_lbl } else { id_lbl },
                        );
                    }
                });
        });

        ui.add_space(4.0);
        match self.style.effect_idx {
            0 => {
                ui.label(if en { "Thickness" } else { "Ketebalan" });
                ui.horizontal(|ui| {
                    ui.add(egui::Slider::new(&mut self.style.bolden, -100.0..=100.0).show_value(false));
                    ui.add(egui::DragValue::new(&mut self.style.bolden).range(-100.0..=100.0).suffix(" u"));
                });
            }
            1 => {
                ui.label(if en { "Angle" } else { "Sudut" });
                ui.horizontal(|ui| {
                    ui.add(egui::Slider::new(&mut self.style.slant, -30.0..=30.0).show_value(false));
                    ui.add(egui::DragValue::new(&mut self.style.slant).range(-30.0..=30.0).suffix("°"));
                });
            }
            2 => {
                ui.label(if en { "Width" } else { "Lebar" });
                ui.horizontal(|ui| {
                    ui.add(egui::Slider::new(&mut self.style.scale_width, 50.0..=200.0).show_value(false));
                    ui.add(egui::DragValue::new(&mut self.style.scale_width).range(50.0..=200.0).suffix("%"));
                });
            }
            3 => {
                ui.label(if en { "Radius" } else { "Jari-jari" });
                ui.horizontal(|ui| {
                    ui.add(egui::Slider::new(&mut self.style.round_radius, 0.0..=200.0).show_value(false));
                    ui.add(egui::DragValue::new(&mut self.style.round_radius).range(0.0..=200.0).suffix(" u"));
                });
            }
            4 => {
                ui.label(if en { "Thickness" } else { "Ketebalan" });
                ui.horizontal(|ui| {
                    ui.add(egui::Slider::new(&mut self.style.outline_w, 4.0..=100.0).show_value(false));
                    ui.add(egui::DragValue::new(&mut self.style.outline_w).range(4.0..=100.0).suffix(" u"));
                });
            }
            5 => {
                ui.label(if en { "Horizontal offset" } else { "Geser mendatar" });
                ui.horizontal(|ui| {
                    ui.add(egui::Slider::new(&mut self.style.shadow_dx, -200.0..=200.0).show_value(false));
                    ui.add(egui::DragValue::new(&mut self.style.shadow_dx).range(-200.0..=200.0).suffix(" u"));
                });
                ui.label(if en { "Vertical offset" } else { "Geser tegak" });
                ui.horizontal(|ui| {
                    ui.add(egui::Slider::new(&mut self.style.shadow_dy, -200.0..=200.0).show_value(false));
                    ui.add(egui::DragValue::new(&mut self.style.shadow_dy).range(-200.0..=200.0).suffix(" u"));
                });
            }
            6 => {
                ui.label(if en { "Depth" } else { "Kedalaman" });
                ui.horizontal(|ui| {
                    ui.add(egui::Slider::new(&mut self.style.ink_trap, 2.0..=60.0).show_value(false));
                    ui.add(egui::DragValue::new(&mut self.style.ink_trap).range(2.0..=60.0).suffix(" u"));
                });
            }
            _ => {
                ui.label(if en { "Width" } else { "Lebar" });
                ui.horizontal(|ui| {
                    ui.add(egui::Slider::new(&mut self.style.stroke_w, 4.0..=200.0).show_value(false));
                    ui.add(egui::DragValue::new(&mut self.style.stroke_w).range(4.0..=200.0).suffix(" u"));
                });
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.style.stroke_round, false, if en { "Flat cap" } else { "Ujung datar" });
                    ui.selectable_value(&mut self.style.stroke_round, true, if en { "Round cap" } else { "Ujung bulat" });
                });
            }
        }

        ui.add_space(6.0);
        // Live mini preview box inside Style dock before Apply.
        let preview_g = self.style_preview_glyph().unwrap_or_else(|| self.glyph.clone());
        let (p_rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 68.0), Sense::hover());
        let p_bg = if self.dark { Color32::from_rgb(30, 32, 36) } else { Color32::from_rgb(243, 244, 246) };
        let p_fg = if self.dark { Color32::from_rgb(225, 228, 234) } else { Color32::from_rgb(35, 38, 44) };
        ui.painter().rect_filled(p_rect, 4.0, p_bg);
        if preview_g.bounds().is_some() {
            render::thumbnail(ui.painter(), &preview_g, p_rect.shrink(6.0), p_fg, self.fill);
        }

        ui.add_space(6.0);
        let can_apply = !self.glyph.contours.is_empty() || self.style.scope > 0;
        let apply_btn = ui.add_enabled(
            can_apply,
            egui::Button::new(format!("{}  {}", ico::CHECK, text::APPLY())).min_size(Vec2::new(ui.available_width(), 28.0)),
        );
        if apply_btn.clicked() {
            self.apply_style_to_scope();
        }
        if ui
            .add_enabled(
                !self.glyph.contours.is_empty() || self.style.scope > 0,
                egui::Button::new(format!(
                    "{}  {}",
                    ico::TEXT_AA,
                    if en { "Describe style with a sentence" } else { "Jelaskan gaya dengan kalimat" }
                ))
                .min_size(Vec2::new(ui.available_width(), 26.0)),
            )
            .clicked()
        {
            self.p2_open_style(self.style.scope);
        }

        ui.separator();
        ui.strong(if en { "Background sketch" } else { "Sketsa latar" });
        if ui
            .button(format!("{}  {}", ico::IMAGE, text::get("IMPORT_SKETCH")))
            .clicked()
        {
            self.import_sketch_dialog();
        }
        if self.document.sketch_data(&self.active_name).is_some() {
            ui.horizontal(|ui| {
                ui.label(if en { "Clarity" } else { "Kejelasan" });
                let mut pct = self.style.sketch_opacity * 100.0;
                if ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).suffix("%")).changed() {
                    self.style.sketch_opacity = (pct / 100.0).clamp(0.0, 1.0);
                }
            });
            ui.checkbox(
                &mut self.style.sketch_unlocked,
                if en { "Unlock background layer" } else { "Buka kunci gambar latar" },
            );
            ui.horizontal(|ui| {
                ui.label(if en { "Threshold" } else { "Ambang" });
                let mut thr = self.style.trace_threshold as i32;
                if ui.add(egui::Slider::new(&mut thr, 1..=254)).changed() {
                    self.style.trace_threshold = thr.clamp(1, 254) as u8;
                }
            });
            if ui
                .button(format!("{}  {}", ico::MAGIC_WAND, if en { "Auto trace" } else { "Jiplak otomatis" }))
                .clicked()
            {
                self.trace_active_sketch();
            }
        }
    }

    pub fn draw_sketch_and_guidelines(&mut self, ui: &egui::Ui, painter: &egui::Painter, rect: Rect) {
        if let Some(sketch) = self.document.sketch_data(&self.active_name) {
            let key = format!("{}:{}", self.active_name, sketch.file_name);
            if self.style.sketch_tex_key != key {
                let cimg = egui::ColorImage::from_rgba_unmultiplied(
                    [sketch.width as usize, sketch.height as usize],
                    &sketch.rgba,
                );
                let tex = ui.ctx().load_texture(&key, cimg, egui::TextureOptions::LINEAR);
                self.style.sketch_tex = Some((tex, [sketch.width, sketch.height]));
                self.style.sketch_tex_key = key;
            }
            if let Some((tex, [w, h])) = &self.style.sketch_tex {
                let aff = kurbo::Affine::new(sketch.transform);
                let p_bl = self.screen(aff * Point::new(0.0, 0.0), rect);
                let p_tr = self.screen(aff * Point::new(*w as f64, *h as f64), rect);
                let img_rect = Rect::from_two_pos(p_bl, p_tr);
                let alpha = (self.style.sketch_opacity * 255.0).round() as u8;
                painter.image(
                    tex.id(),
                    img_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::from_white_alpha(alpha),
                );
                if self.style.sketch_unlocked {
                    painter.rect_stroke(
                        img_rect,
                        0.0,
                        Stroke::new(1.2, Color32::from_rgb(80, 160, 230)),
                        egui::StrokeKind::Outside,
                    );
                }
            }
        }

        if self.guides_visible {
            let font_col = if self.dark {
                Color32::from_rgba_unmultiplied(110, 175, 240, 130)
            } else {
                Color32::from_rgba_unmultiplied(50, 120, 200, 130)
            };
            let glyph_col = if self.dark {
                Color32::from_rgba_unmultiplied(100, 215, 175, 140)
            } else {
                Color32::from_rgba_unmultiplied(25, 155, 120, 140)
            };
            let draw_line = |gl: GuideLine, col: Color32| {
                let (a, b) = match gl {
                    GuideLine::Vertical(x) => (
                        self.screen(Point::new(x, -5000.0), rect),
                        self.screen(Point::new(x, 5000.0), rect),
                    ),
                    GuideLine::Horizontal(y) => (
                        self.screen(Point::new(-5000.0, y), rect),
                        self.screen(Point::new(5000.0, y), rect),
                    ),
                    GuideLine::Angle { x, y, degrees } => {
                        let rad = degrees.to_radians();
                        let dx = rad.cos() * 5000.0;
                        let dy = rad.sin() * 5000.0;
                        (
                            self.screen(Point::new(x - dx, y - dy), rect),
                            self.screen(Point::new(x + dx, y + dy), rect),
                        )
                    }
                };
                painter.line_segment([a, b], Stroke::new(1.0, col));
            };
            for gl in self.document.font_guidelines() {
                draw_line(gl, font_col);
            }
            for gl in self.document.glyph_guidelines(&self.active_name) {
                draw_line(gl, glyph_col);
            }
        }
    }

    pub fn draw_freehand_overlays(&self, painter: &egui::Painter, rect: Rect) {
        // Faint Style dock preview on canvas when Style tab is open.
        if self.stage.settings.layout.dock && self.check.panel_visible && self.check.dock_tab == 2 {
            if let Some(preview) = self.style_preview_glyph() {
                let preview_col = if self.dark {
                    Color32::from_rgba_unmultiplied(110, 190, 255, 115)
                } else {
                    Color32::from_rgba_unmultiplied(30, 110, 200, 115)
                };
                render::outline(painter, &preview, |p| self.screen(p, rect), preview_col, 1.5);
            }
        }

        if self.tool == Tool::Pencil && self.style.pencil_trail.len() >= 2 {
            let pts: Vec<Pos2> = self.style.pencil_trail.iter().map(|&p| self.screen(p, rect)).collect();
            painter.add(egui::Shape::line(pts, Stroke::new(1.8, Color32::from_rgb(60, 145, 220))));
            if let (Some(&first), Some(&last)) = (self.style.pencil_trail.first(), self.style.pencil_trail.last()) {
                let s0 = self.screen(first, rect);
                let s1 = self.screen(last, rect);
                if s0.distance(s1) <= 8.0 && self.style.pencil_trail.len() >= 6 {
                    painter.circle_stroke(s0, 6.0, Stroke::new(1.5, Color32::from_rgb(50, 185, 110)));
                }
            }
        }
        if self.tool == Tool::StemBrush && self.style.brush_trail.len() >= 2 {
            let pts: Vec<Pos2> = self.style.brush_trail.iter().map(|&p| self.screen(p, rect)).collect();
            let px_w = (self.style.brush_width as f32 * self.scale).max(2.0);
            painter.add(egui::Shape::line(
                pts,
                Stroke::new(px_w, Color32::from_rgba_unmultiplied(60, 145, 220, 95)),
            ));
        }
        if self.tool == Tool::Knife {
            if let Some((a, b)) = self.style.knife_line {
                painter.line_segment(
                    [self.screen(a, rect), self.screen(b, rect)],
                    Stroke::new(1.8, Color32::from_rgb(220, 75, 75)),
                );
            }
        }
        if self.tool == Tool::Ruler {
            if let Some((a, b)) = self.style.ruler_line {
                painter.line_segment(
                    [self.screen(a, rect), self.screen(b, rect)],
                    Stroke::new(1.5, Color32::from_rgb(45, 175, 140)),
                );
            }
        }
    }
}
