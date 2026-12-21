use super::*;
use crate::spacing::{SpacingDrag, SpacingTool};
use egui_phosphor::regular as ico;
use font_editor_core::{KerningLevel, KerningModel, KERN1_PREFIX, KERN2_PREFIX};

impl EditorApp {
    fn spacing_options_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.label(text::get("SPACE_TEXT"));
            let r = ui.add(egui::TextEdit::singleline(&mut self.spacing.text).desired_width(190.0));
            if r.changed() {
                self.spacing.typed_in_preview = true;
            }
            ui.menu_button(ico::CARET_DOWN, |ui| {
                for preset in [crate::spacing::SAMPLE_TEXT, "AVATAR Tokyo nonono", "HOHOHOH", "nonono", "AVATAR", "0123456789"] {
                    if ui.button(preset).clicked() {
                        self.spacing.text = preset.into();
                        self.spacing.typed_in_preview = true;
                        ui.close();
                    }
                }
            });
            ui.separator();
            ui.label(text::get("SPACE_SIZE"));
            ui.add(egui::Slider::new(&mut self.spacing.size, 24.0..=400.0).show_value(true));
            ui.separator();
            ui.checkbox(&mut self.spacing.show_numbers, text::get("SPACE_NUMBERS"));
            ui.checkbox(&mut self.spacing.kerning_enabled, text::get("SPACE_KERNING"));
            ui.separator();
            if self.ai.config.features.spacing_feedback {
                let blocker = self.ai_feature_blocker(font_editor_agent::providers::AiFeature::SpacingFeedback);
                let btn = ui.add_enabled(
                    blocker.is_none(),
                    egui::Button::new(format!("{} {}", ico::SPARKLE, text::get("AI_CRITIQUE_BTN"))),
                );
                let btn = match &blocker {
                    Some(reason) => btn.on_disabled_hover_text(reason),
                    None => btn,
                };
                if btn.clicked() {
                    self.request_spacing_critique();
                }
            }
        });
    }

    fn spacing_toolbar(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            for (tool, icon, key) in [
                (SpacingTool::Select, ico::CURSOR, "SELECT"),
                (SpacingTool::Kern, ico::ARROWS_HORIZONTAL, "SPACE_KERN_TOOL"),
                (SpacingTool::Hand, ico::HAND, "HAND"),
                (SpacingTool::Zoom, ico::MAGNIFYING_GLASS_PLUS, "ZOOM_TOOL"),
            ] {
                let title = commands::plain(key);
                let r = ui.add(egui::Button::new(egui::RichText::new(icon).size(18.0)).min_size(Vec2::splat(28.0)).selected(self.spacing.tool == tool));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
                if r.on_hover_text(title).clicked() {
                    self.spacing.tool = tool;
                }
            }
        });
    }

    fn spacing_edit_row(&mut self, ui: &mut egui::Ui) {
        let upm = self.document.upm() as f32;
        let px_size = self.spacing.size.clamp(24.0, 400.0);
        let scale = px_size / upm.max(1.0);
        let row_h = (px_size * 1.15 + if self.spacing.show_numbers { 42.0 } else { 12.0 }).clamp(110.0, 480.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width().max(200.0), row_h), Sense::click_and_drag());
        let p = ui.painter().with_clip_rect(rect);
        let bg = if self.dark { Color32::from_rgb(33, 35, 39) } else { Color32::from_rgb(252, 252, 253) };
        p.rect_filled(rect, 4.0, bg);
        p.rect_stroke(rect, 4.0, Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color), egui::StrokeKind::Inside);

        let baseline_y = rect.top() + px_size * 0.88 + 6.0;
        let mut x = rect.left() + 24.0 + self.spacing.pan_x;
        let accent = Color32::from_rgb(40, 103, 160);
        let ink = ui.visuals().text_color();
        let muted = ui.visuals().weak_text_color();
        let items = self.edit_row_glyphs();

        // Handle active drag release / update
        if let Some(pointer) = resp.interact_pointer_pos() {
            if resp.drag_started() {
                if self.spacing.tool == SpacingTool::Hand {
                    self.spacing.drag = Some(SpacingDrag::Pan { start_x: pointer.x, start_pan: self.spacing.pan_x });
                } else if self.spacing.tool == SpacingTool::Kern {
                    if let Some((l, r)) = self.selected_pair_names() {
                        let cur = self.spacing.kern_model.resolve(&l, &r).value;
                        self.spacing.drag = Some(SpacingDrag::Kern { left: l, right: r, before: self.spacing.kern_model.clone(), start_x: pointer.x, start_val: cur });
                    }
                } else if self.spacing.tool == SpacingTool::Select {
                    if let Some(name) = self.selected_spacing_glyph() {
                        if let Some(g) = self.get_named_glyph_model(&name) {
                            let (lb, rb) = g.bearings();
                            let drag_right = self.spacing.selected_index.is_some_and(|i| {
                                let gx = self.glyph_screen_x(&items, i, scale, rect.left() + 24.0 + self.spacing.pan_x);
                                (pointer.x - (gx + g.width as f32 * scale)).abs() < (pointer.x - gx).abs()
                            });
                            self.spacing.drag = Some(if drag_right {
                                SpacingDrag::Right { name, before: g, start_x: pointer.x, start_right: rb }
                            } else {
                                SpacingDrag::Left { name, before: g, start_x: pointer.x, start_left: lb }
                            });
                        }
                    }
                }
            } else if resp.dragged() {
                if let Some(drag) = self.spacing.drag.clone() {
                    let dx_units = ((pointer.x - match &drag {
                        SpacingDrag::Left { start_x, .. } | SpacingDrag::Right { start_x, .. } | SpacingDrag::Kern { start_x, .. } | SpacingDrag::Pan { start_x, .. } => *start_x,
                    }) / scale.max(0.01)).round();
                    match drag {
                        SpacingDrag::Pan { start_x, start_pan } => {
                            self.spacing.pan_x = start_pan + (pointer.x - start_x);
                        }
                        SpacingDrag::Left { name, before, start_left, .. } => {
                            let mut next = before.clone();
                            next.set_left(start_left + dx_units as f64);
                            self.set_named_glyph_model(&name, next);
                        }
                        SpacingDrag::Right { name, before, start_right, .. } => {
                            let mut next = before.clone();
                            next.set_right(start_right + dx_units as f64);
                            self.set_named_glyph_model(&name, next);
                        }
                        SpacingDrag::Kern { left, right, start_val, .. } => {
                            let upm_i = self.document.upm();
                            let next = (start_val + dx_units as i32).clamp(-upm_i, upm_i);
                            let _ = self.spacing.kern_model.set_effective(&left, &right, next, upm_i);
                        }
                    }
                }
            }
        }
        if resp.drag_stopped() {
            if let Some(drag) = self.spacing.drag.take() {
                match drag {
                    SpacingDrag::Left { name, before, .. } | SpacingDrag::Right { name, before, .. } => {
                        if let Some(after) = self.get_named_glyph_model(&name) {
                            self.record_spacing_glyph_edit(&name, before, after);
                        }
                    }
                    SpacingDrag::Kern { before, .. } => {
                        let after = self.spacing.kern_model.clone();
                        self.record_spacing_kern_edit(before, after);
                    }
                    SpacingDrag::Pan { .. } => {}
                }
            }
        }

        // Baseline rule
        p.line_segment([Pos2::new(rect.left(), baseline_y), Pos2::new(rect.right(), baseline_y)], Stroke::new(0.8, Color32::from_rgba_unmultiplied(180, 90, 90, 90)));

        let mut clicked_glyph = None;
        let mut clicked_pair = None;
        for (i, (ch, name_opt)) in items.iter().enumerate() {
            let is_sel = self.spacing.selected_index == Some(i);
            let adv_w = if let Some(name) = name_opt {
                self.get_named_glyph_model(name).map(|g| g.width as f32).unwrap_or(upm * 0.5)
            } else {
                upm * 0.5
            };
            let cell = Rect::from_min_max(Pos2::new(x, rect.top() + 4.0), Pos2::new(x + adv_w * scale, baseline_y + 2.0));
            if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    if self.spacing.tool == SpacingTool::Kern && (pos.x - cell.right()).abs() < 18.0 && i + 1 < items.len() {
                        clicked_pair = Some(i);
                    } else if cell.contains(pos) {
                        clicked_glyph = Some(i);
                        if i + 1 < items.len() {
                            clicked_pair = Some(i);
                        }
                    }
                }
            }
            if is_sel {
                p.rect_filled(cell, 2.0, Color32::from_rgba_unmultiplied(40, 103, 160, 22));
                p.rect_stroke(cell, 2.0, Stroke::new(1.2, accent), egui::StrokeKind::Inside);
            } else {
                p.rect_stroke(cell, 0.0, Stroke::new(0.6, Color32::from_rgba_unmultiplied(140, 145, 155, 55)), egui::StrokeKind::Inside);
            }

            if let Some(name) = name_opt {
                if let Some(g) = self.get_named_glyph_model(name) {
                    let resolved = self.resolved_model(name).unwrap_or_else(|| g.clone());
                    if resolved.node_count() > 0 {
                        let segs = self.cached_segments(name, &resolved);
                        let gcol = if is_sel { accent } else { ink };
                        for (a, b) in segs {
                            p.line_segment(
                                [Pos2::new(x + a.x as f32 * scale, baseline_y - a.y as f32 * scale), Pos2::new(x + b.x as f32 * scale, baseline_y - b.y as f32 * scale)],
                                Stroke::new(if is_sel { 2.2 } else { 1.8 }, gcol),
                            );
                        }
                    } else if *ch != ' ' {
                        let bx = Rect::from_min_max(Pos2::new(x + 4.0, baseline_y - px_size * 0.72), Pos2::new(x + adv_w * scale - 4.0, baseline_y));
                        p.rect_stroke(bx, 2.0, Stroke::new(1.0, muted), egui::StrokeKind::Inside);
                    }
                    if self.spacing.show_numbers {
                        let txt = if g.bounds().is_some() {
                            let (lb, rb) = g.bearings();
                            format!("{:.0} · {:.0} · {:.0}", lb, g.width, rb)
                        } else {
                            format!("— · {:.0} · —", g.width)
                        };
                        p.text(Pos2::new(cell.center().x, baseline_y + 14.0), egui::Align2::CENTER_CENTER, txt, egui::FontId::proportional(10.5), muted);
                    }
                }
            } else {
                let bx = Rect::from_min_max(Pos2::new(x + 4.0, baseline_y - px_size * 0.72), Pos2::new(x + adv_w * scale - 4.0, baseline_y));
                p.rect_stroke(bx, 2.0, Stroke::new(1.0, muted), egui::StrokeKind::Inside);
            }

            let mut kern_val = 0i32;
            if self.spacing.kerning_enabled {
                if let (Some(ln), Some(rn)) = (name_opt, items.get(i + 1).and_then(|(_, n)| n.as_ref())) {
                    kern_val = self.spacing.kern_model.resolve(ln, rn).value;
                }
            }
            if self.spacing.show_numbers && kern_val != 0 {
                let kcol = if kern_val < 0 { Color32::from_rgb(200, 68, 68) } else { Color32::from_rgb(48, 150, 88) };
                p.text(Pos2::new(cell.right() + kern_val as f32 * scale * 0.5, baseline_y + 28.0), egui::Align2::CENTER_CENTER, format!("{kern_val}"), egui::FontId::proportional(10.5), kcol);
            }
            x += (adv_w + kern_val as f32) * scale;
        }
        if let Some(i) = clicked_glyph {
            self.spacing.selected_index = Some(i);
        }
        if let Some(i) = clicked_pair {
            self.spacing.selected_pair = Some(i);
        }
    }

    fn glyph_screen_x(&self, items: &[(char, Option<String>)], idx: usize, scale: f32, start_x: f32) -> f32 {
        let upm = self.document.upm() as f32;
        let mut x = start_x;
        for i in 0..idx.min(items.len()) {
            let adv = items[i].1.as_ref().and_then(|n| self.get_named_glyph_model(n)).map(|g| g.width as f32).unwrap_or(upm * 0.5);
            let k = if self.spacing.kerning_enabled {
                match (&items[i].1, items.get(i + 1).and_then(|(_, n)| n.as_ref())) {
                    (Some(l), Some(r)) => self.spacing.kern_model.resolve(l, r).value as f32,
                    _ => 0.0,
                }
            } else {
                0.0
            };
            x += (adv + k) * scale;
        }
        x
    }

    fn spacing_dock(&mut self, ui: &mut egui::Ui) {
        let pro = self.stage.settings.pro;
        // Card 1: Spacing & Pair
        self.card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.strong(text::SPACING());
            if let Some(name) = self.selected_spacing_glyph() {
                ui.small(&name);
                if let Some(before) = self.get_named_glyph_model(&name) {
                    let mut next = before.clone();
                    let has_shape = before.bounds().is_some();
                    let (mut lb, mut rb) = before.bearings();
                    let mut w = before.width;
                    let mut changed = false;
                    ui.columns(3, |cols| {
                        cols[0].label(text::LEFT());
                        if has_shape {
                            changed |= cols[0].add(egui::DragValue::new(&mut lb).range(-10000.0..=10000.0)).changed();
                        } else {
                            cols[0].label("—");
                        }
                        cols[1].label(text::WIDTH());
                        changed |= cols[1].add(egui::DragValue::new(&mut w).range(1.0..=10000.0)).changed();
                        cols[2].label(text::RIGHT());
                        if has_shape {
                            changed |= cols[2].add(egui::DragValue::new(&mut rb).range(-10000.0..=10000.0)).changed();
                        } else {
                            cols[2].label("—");
                        }
                    });
                    if changed {
                        if has_shape {
                            if (lb - before.bearings().0).abs() > 0.001 {
                                next.set_left(lb);
                            } else if (rb - before.bearings().1).abs() > 0.001 {
                                next.set_right(rb);
                            } else {
                                next.width = w.round();
                            }
                        } else {
                            next.width = w.round();
                        }
                        self.set_named_glyph_model(&name, next.clone());
                        self.record_spacing_glyph_edit(&name, before, next);
                    }
                    if self.command_ui(ui, "center", has_shape, false, true).clicked() {
                        let b = self.get_named_glyph_model(&name).unwrap();
                        let mut n = b.clone();
                        n.center();
                        self.set_named_glyph_model(&name, n.clone());
                        self.record_spacing_glyph_edit(&name, b, n);
                    }
                }
            }
            ui.separator();
            ui.strong(text::get("SPACE_PAIR"));
            if let Some((l, r)) = self.selected_pair_names() {
                let res = self.spacing.kern_model.resolve(&l, &r);
                ui.small(format!("{l} | {r}"));
                let mut val = res.value;
                let upm = self.document.upm();
                if ui.add(egui::DragValue::new(&mut val).range(-upm..=upm)).changed() {
                    let before = self.spacing.kern_model.clone();
                    if self.spacing.kern_model.set_effective(&l, &r, val, upm).is_ok() {
                        let after = self.spacing.kern_model.clone();
                        self.record_spacing_kern_edit(before, after);
                    }
                }
                let src_lbl = match res.level {
                    KerningLevel::GroupGroup | KerningLevel::GlyphGroup | KerningLevel::GroupGlyph => {
                        let friendly = friendly_pair_label(&res.key.0, &res.key.1);
                        format!("{} ({friendly})", text::get("SPACE_FROM_GROUP"))
                    }
                    KerningLevel::GlyphGlyph if res.is_exception => text::get("SPACE_EXCEPTION").into(),
                    _ => format!("{l}|{r}"),
                };
                ui.small(src_lbl).on_hover_text(format!("{} | {}", res.key.0, res.key.1));
                if res.other_affected > 0 {
                    ui.small(text::get("SPACE_AFFECTED").replace("{n}", &res.other_affected.to_string()));
                }
                if pro && matches!(res.level, KerningLevel::GroupGroup | KerningLevel::GlyphGroup | KerningLevel::GroupGlyph) {
                    if ui.button(text::get("SPACE_MAKE_EXCEPTION")).clicked() {
                        let before = self.spacing.kern_model.clone();
                        let _ = self.spacing.kern_model.set_exception(&l, &r, res.value, upm);
                        let after = self.spacing.kern_model.clone();
                        self.record_spacing_kern_edit(before, after);
                    }
                }
            } else {
                ui.small(text::NO_POINT());
            }
        });
        ui.add_space(6.0);

        // Card 2: Pair list & Pro Groups / Audit
        self.card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.strong(text::get("SPACE_LIST"));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.spacing.pair_search).desired_width(140.0).hint_text(text::SEARCH()));
                ui.checkbox(&mut self.spacing.pair_sort_abs, "|v|");
            });
            let q = self.spacing.pair_search.to_lowercase();
            let mut entries: Vec<((String, String), i32)> = self.spacing.kern_model.pairs.iter()
                .filter(|((l, r), _)| q.is_empty() || l.to_lowercase().contains(&q) || r.to_lowercase().contains(&q))
                .map(|(k, &v)| (k.clone(), v))
                .collect();
            if self.spacing.pair_sort_abs {
                entries.sort_by(|a, b| b.1.abs().cmp(&a.1.abs()));
            }
            let mut to_remove = None;
            egui::ScrollArea::vertical().id_salt("kern-list").max_height(110.0).show(ui, |ui| {
                for (k, v) in entries {
                    ui.horizontal(|ui| {
                        let friendly = friendly_pair_label(&k.0, &k.1);
                        ui.small(format!("{friendly}  {v}")).on_hover_text(format!("{} | {}", k.0, k.1));
                        if preferences::close_icon_button(ui, text::REMOVE_GLYPH()).clicked() {
                            to_remove = Some(k);
                        }
                    });
                }
            });
            if let Some(k) = to_remove {
                let before = self.spacing.kern_model.clone();
                self.spacing.kern_model.remove_pair(&k);
                let after = self.spacing.kern_model.clone();
                self.record_spacing_kern_edit(before, after);
            }

            if pro {
                ui.separator();
                ui.strong(text::get("SPACE_GROUPS"));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.spacing.new_group_name).desired_width(120.0));
                    ui.add(egui::TextEdit::singleline(&mut self.spacing.group_glyph).desired_width(50.0).hint_text("A"));
                    if self.panel_icon_button(ui, "insert_component", text::get("ADD_GLYPH"), !self.spacing.group_glyph.is_empty(), "").clicked() {
                        let g = self.spacing.group_glyph.trim().to_string();
                        let gn = self.spacing.new_group_name.trim().to_string();
                        let gn_full = if KerningModel::is_kern_group(&gn) { gn } else { format!("{KERN1_PREFIX}{gn}") };
                        if let Err(_) = self.spacing.kern_model.add_to_group(&gn_full, &g, false) {
                            let prefix = if gn_full.starts_with(KERN1_PREFIX) { KERN1_PREFIX } else { KERN2_PREFIX };
                            let old = if prefix == KERN1_PREFIX { self.spacing.kern_model.group_for_left(&g) } else { self.spacing.kern_model.group_for_right(&g) }.map(String::from).unwrap_or_default();
                            self.spacing.pending_move = Some((g, old, gn_full));
                        } else {
                            self.push_kerning_to_doc();
                        }
                    }
                });
                if let Some((g, old, new_g)) = self.spacing.pending_move.clone() {
                    ui.small(format!("{g}: {old} → {new_g}?"));
                    ui.horizontal(|ui| {
                        if ui.button(text::APPLY()).clicked() {
                            let before = self.spacing.kern_model.clone();
                            let _ = self.spacing.kern_model.add_to_group(&new_g, &g, true);
                            let after = self.spacing.kern_model.clone();
                            self.record_spacing_kern_edit(before, after);
                            self.spacing.pending_move = None;
                        }
                        if ui.button(text::CANCEL()).clicked() {
                            self.spacing.pending_move = None;
                        }
                    });
                }
                let audit = self.spacing.kern_model.exception_audit();
                if !audit.is_empty() {
                    ui.small(text::get("SPACE_AUDIT"));
                    if ui.button(text::get("SPACE_CLEAR_SAME")).clicked() {
                        let before = self.spacing.kern_model.clone();
                        let n = self.spacing.kern_model.remove_redundant_exceptions();
                        if n > 0 {
                            let after = self.spacing.kern_model.clone();
                            self.record_spacing_kern_edit(before, after);
                        }
                    }
                    for entry in audit {
                        ui.horizontal(|ui| {
                            ui.small(format!("{}|{} {} ({})", entry.left, entry.right, entry.value, entry.group_value));
                            if ui.small_button(text::get("REMOVE_GLYPH")).clicked() {
                                let before = self.spacing.kern_model.clone();
                                self.spacing.kern_model.remove_pair(&(entry.left, entry.right));
                                let after = self.spacing.kern_model.clone();
                                self.record_spacing_kern_edit(before, after);
                            }
                        });
                    }
                }
            }
        });
        ui.add_space(6.0);

        // Card 3: Auto-space & Kern to distance
        self.card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.strong(text::get("SPACE_AUTO"));
            egui::ComboBox::from_id_salt("auto-scope").selected_text(match self.spacing.auto_scope {
                0 => text::SELECTED_GLYPH(),
                1 => text::LOWER(),
                2 => text::CAPITAL(),
                _ => text::ALL_GLYPHS(),
            }).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.spacing.auto_scope, 0, text::SELECTED_GLYPH());
                ui.selectable_value(&mut self.spacing.auto_scope, 1, text::LOWER());
                ui.selectable_value(&mut self.spacing.auto_scope, 2, text::CAPITAL());
                ui.selectable_value(&mut self.spacing.auto_scope, 3, text::ALL_GLYPHS());
            });
            ui.add(egui::Slider::new(&mut self.spacing.tightness, -50.0..=50.0).text(text::get("SPACE_TIGHTNESS")));
            if pro {
                ui.horizontal(|ui| {
                    ui.label("D");
                    ui.add(egui::DragValue::new(&mut self.spacing.depth_ratio).range(0.05..=0.5).speed(0.01));
                    ui.add(egui::TextEdit::singleline(&mut self.spacing.ref_lower).desired_width(30.0));
                    ui.add(egui::TextEdit::singleline(&mut self.spacing.ref_upper).desired_width(30.0));
                });
            }
            if ui.button(text::get("SPACE_AUTO_RUN")).clicked() {
                self.run_auto_space();
            }
            ui.separator();
            ui.strong(text::get("SPACE_KERN_AUTO"));
            ui.add(egui::DragValue::new(&mut self.spacing.kern_target).range(0.0..=500.0).prefix("Target "));
            if pro {
                ui.add(egui::DragValue::new(&mut self.spacing.kern_ignore_below).range(0..=50).prefix("Min Δ "));
            }
            if ui.button(text::get("SPACE_KERN_RUN")).clicked() {
                self.run_kern_to_distance();
            }
            if !self.spacing.last_summary.is_empty() {
                ui.small(&self.spacing.last_summary);
            }
        });
        self.card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            self.assist_dock_card(ui);
        });
    }

    pub fn spacing_workspace_ui(&mut self, ui: &mut egui::Ui) {
        let back = self.backdrop();
        egui::Panel::top("spacing-options").exact_size(34.0).frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 2)).fill(back)).show(ui, |ui| {
            self.spacing_options_bar(ui);
        });
        egui::Panel::left("spacing-tools").exact_size(44.0).frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(4, 8)).fill(back)).show(ui, |ui| {
            self.spacing_toolbar(ui);
        });
        egui::Panel::right("spacing-dock").resizable(true).default_size(285.0).size_range(240.0..=400.0).frame(egui::Frame::new().inner_margin(egui::Margin::same(8)).fill(back)).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| self.spacing_dock(ui));
        });
        egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin::same(8)).fill(back)).show(ui, |ui| {
            self.spacing_edit_row(ui);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.spacing.preview_same, true, text::get("SPACE_SAME"));
                ui.selectable_value(&mut self.spacing.preview_same, false, text::get("SPACE_CUSTOM"));
                if !self.spacing.preview_same {
                    ui.add(egui::TextEdit::singleline(&mut self.spacing.custom_text).desired_width(260.0));
                }
            });
            let avail = ui.available_rect_before_wrap();
            let card_h = avail.height().max(110.0);
            ui.allocate_ui(Vec2::new(avail.width(), card_h), |ui| {
                self.card(ui).show(ui, |ui| {
                    ui.set_min_size(Vec2::new(ui.available_width(), card_h - 20.0));
                    self.draw_preview_strip(ui);
                });
            });
        });
    }
}

fn friendly_pair_label(left: &str, right: &str) -> String {
    let en = text::english();
    let l_grp = left.strip_prefix(KERN1_PREFIX);
    let r_grp = right.strip_prefix(KERN2_PREFIX);
    match (l_grp, r_grp, en) {
        (Some(l), Some(r), false) => format!("Kelompok kiri {l}, kanan {r}"),
        (Some(l), Some(r), true) => format!("Left group {l}, right {r}"),
        (Some(l), None, false) => format!("Kelompok kiri {l}, {right}"),
        (Some(l), None, true) => format!("Left group {l}, {right}"),
        (None, Some(r), false) => format!("{left}, kelompok kanan {r}"),
        (None, Some(r), true) => format!("{left}, right group {r}"),
        (None, None, _) => format!("{left} | {right}"),
    }
}
