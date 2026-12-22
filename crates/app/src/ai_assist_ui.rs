//! Dialog and dock card for the consistency check (F2) and one-click kerning (F3).
use super::*;
use crate::ai_drafts::{fmt_num, metric_key, skip_reason_key, AssistDraft, DraftKind};
use egui_phosphor::regular as ico;
use font_editor_agent::providers::AiFeature;
use font_editor_core::consistency::Severity;
use font_editor_core::{flatten_glyph_segments, Glyph};

fn metric_label(m: &str) -> &'static str {
    match m {
        "top" => text::get("ASSIST_METRIC_TOP"),
        "bottom" => text::get("ASSIST_METRIC_BOTTOM"),
        "width" => text::get("ASSIST_METRIC_WIDTH"),
        _ => text::get("ASSIST_METRIC_SLANT"),
    }
}

fn limitation_label(s: &str) -> &'static str {
    if s.starts_with("open contour") {
        text::get("ASSIST_LIMIT_OPEN")
    } else {
        text::get("ASSIST_LIMIT_NOFIX")
    }
}

/// Draws glyph outlines in a box. `layers` = (glyph, x offset in font units, color).
pub(crate) fn draw_outlines(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    upm: f64,
    layers: &[(&Glyph, f64, egui::Color32)],
    span: f64,
) {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(1.0, ui.visuals().weak_text_color()),
        egui::StrokeKind::Inside,
    );
    let scale =
        (rect.width() as f64 / span.max(1.0)).min(rect.height() as f64 / (upm * 1.2)) as f32;
    let base_y = rect.bottom() - rect.height() * 0.22;
    let x0 = rect.left() + 6.0;
    p.line_segment(
        [
            egui::pos2(rect.left(), base_y),
            egui::pos2(rect.right(), base_y),
        ],
        egui::Stroke::new(0.5, ui.visuals().weak_text_color()),
    );
    for (g, dx, color) in layers {
        for (a, b) in flatten_glyph_segments(g, 1.0) {
            let pa = egui::pos2(
                x0 + ((a.x + dx) as f32) * scale,
                base_y - (a.y as f32) * scale,
            );
            let pb = egui::pos2(
                x0 + ((b.x + dx) as f32) * scale,
                base_y - (b.y as f32) * scale,
            );
            p.line_segment([pa, pb], egui::Stroke::new(1.2, *color));
        }
    }
}

impl EditorApp {
    /// Dock card: two buttons. Local numbers need no AI; the AI is only asked inside the dialog.
    pub fn assist_dock_card(&mut self, ui: &mut egui::Ui) {
        ui.strong(text::get("ASSIST_CARD_TITLE"));
        ui.small(text::get("ASSIST_CARD_HELP"));
        ui.horizontal(|ui| {
            ui.label(text::get("ASSIST_REF_LABEL"));
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.assist.reference)
                    .desired_width(40.0)
                    .char_limit(8),
            );
            r.on_hover_text(text::get("ASSIST_REF_HINT"));
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(format!(
                    "{} {}",
                    ico::RULER,
                    text::get("ASSIST_CONSIST_BTN")
                ))
                .clicked()
            {
                self.assist_build_draft(DraftKind::Consistency);
            }
            if ui
                .button(format!("{} {}", ico::TEXT_AA, text::get("ASSIST_KERN_BTN")))
                .clicked()
            {
                self.assist_build_draft(DraftKind::Kerning);
            }
        });
    }

    pub fn ai_assist_ui(&mut self, ctx: &egui::Context) {
        if !self.assist.open || self.assist.draft.is_none() {
            return;
        }
        let en = text::english();
        let stale = self.assist_draft_is_stale();
        let mut close = false;
        let mut apply = false;
        let mut ask = false;
        let mut cancel_ai = false;
        let mut refresh = false;
        let upm = self.document.upm() as f64;
        let kind = self
            .assist
            .draft
            .as_ref()
            .map(|d| d.kind)
            .unwrap_or(DraftKind::Kerning);
        let title = text::get(if kind == DraftKind::Kerning {
            "ASSIST_TITLE_KERN"
        } else {
            "ASSIST_TITLE_CONSIST"
        });
        let blocker = self.ai_feature_blocker(match kind {
            DraftKind::Kerning => AiFeature::Kerning,
            DraftKind::Consistency => AiFeature::Consistency,
        });
        let busy_other =
            self.ai_request_running() && !self.assist.draft.as_ref().is_some_and(|d| d.ai_running);
        let notice = self.assist.notice.clone();
        let notice_err = self.assist.notice_is_error;
        // Glyph data for previews is read first so the draft can be borrowed mutably below.
        let previews: Vec<(Option<Glyph>, Option<Glyph>)> = {
            let d = self.assist.draft.as_ref().unwrap();
            match d.kind {
                DraftKind::Kerning => d
                    .proposals
                    .iter()
                    .map(|p| {
                        (
                            self.get_named_glyph_model(&p.left),
                            self.get_named_glyph_model(&p.right),
                        )
                    })
                    .collect(),
                DraftKind::Consistency => d
                    .findings
                    .iter()
                    .map(|f| (self.get_named_glyph_model(&f.glyph), None))
                    .collect(),
            }
        };
        let dark = ctx.global_style().visuals.dark_mode;
        let before_c = if dark {
            egui::Color32::from_rgb(150, 150, 150)
        } else {
            egui::Color32::from_rgb(110, 110, 110)
        };
        let after_c = if dark {
            egui::Color32::from_rgb(90, 190, 255)
        } else {
            egui::Color32::from_rgb(0, 100, 200)
        };
        let Some(d) = self.assist.draft.as_mut() else {
            return;
        };
        egui::Window::new(title)
            .title_bar(false)
            .collapsible(false)
            .resizable(true)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .default_width(520.0)
            .show(ctx, |ui| {
                if preferences::dialog_header(ui, title) {
                    close = true;
                }
                if stale {
                    ui.colored_label(ui.visuals().warn_fg_color, text::get("ASSIST_STALE_BANNER"));
                    if ui.button(text::get("ASSIST_REFRESH")).clicked() {
                        refresh = true;
                    }
                }
                ui.small(&d.context_summary);
                egui::ScrollArea::vertical()
                    .max_height(340.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        draft_rows(ui, d, &previews, upm, before_c, after_c, en);
                    });
                ui.separator();
                ai_section(ui, d, &blocker, busy_other, &mut ask, &mut cancel_ai);
                if !notice.is_empty() {
                    let c = if notice_err {
                        ui.visuals().error_fg_color
                    } else {
                        ui.visuals().text_color()
                    };
                    ui.colored_label(c, &notice);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let n = d
                        .selected
                        .iter()
                        .zip(&d.ignored_or_default())
                        .filter(|(s, ig)| **s && !**ig)
                        .count();
                    let label = format!("{} ({n})", text::get("ASSIST_APPLY"));
                    if ui
                        .add_enabled(!stale && n > 0, egui::Button::new(label))
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button(text::get("ASSIST_CANCEL")).clicked() {
                        close = true;
                    }
                });
            });
        if cancel_ai {
            self.assist_cancel_ai();
        }
        if ask {
            self.assist_request_ai(ctx);
        }
        if refresh {
            self.assist_cancel_ai();
            self.assist_build_draft(kind);
        }
        if apply {
            let _ = self.assist_apply();
        }
        if close {
            self.assist_close();
        }
    }
}

impl AssistDraft {
    fn ignored_or_default(&self) -> Vec<bool> {
        if self.ignored.len() == self.selected.len() {
            self.ignored.clone()
        } else {
            vec![false; self.selected.len()]
        }
    }
}

fn ai_section(
    ui: &mut egui::Ui,
    d: &mut AssistDraft,
    blocker: &Option<String>,
    busy_other: bool,
    ask: &mut bool,
    cancel: &mut bool,
) {
    ui.strong(text::get("ASSIST_AI_TITLE"));
    if let Some(reason) = blocker {
        ui.small(text::get("ASSIST_AI_HINT_OFF"));
        ui.small(reason);
    } else if d.ai_running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(text::get("ASSIST_AI_RUNNING"));
            if ui.button(text::get("ASSIST_CANCEL_AI")).clicked() {
                *cancel = true;
            }
        });
    } else {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy_other, egui::Button::new(text::get("ASSIST_ASK_AI")))
                .clicked()
            {
                *ask = true;
            }
            if busy_other {
                ui.small(text::get("AI_BUSY"));
            }
        });
    }
    if !d.ai_error.is_empty() {
        ui.colored_label(ui.visuals().error_fg_color, &d.ai_error);
    }
    if !d.ai_summary.is_empty() {
        ui.label(&d.ai_summary);
    }
}

fn draft_rows(
    ui: &mut egui::Ui,
    d: &mut AssistDraft,
    previews: &[(Option<Glyph>, Option<Glyph>)],
    upm: f64,
    before_c: egui::Color32,
    after_c: egui::Color32,
    en: bool,
) {
    if d.ignored.len() != d.selected.len() {
        d.ignored = vec![false; d.selected.len()];
    }
    match d.kind {
        DraftKind::Consistency => {
            if d.findings.is_empty() {
                ui.label(text::get("ASSIST_NO_FINDINGS"));
            }
            for i in 0..d.findings.len() {
                let f = d.findings[i].clone();
                let key = (f.glyph.clone(), metric_key(f.metric).to_string());
                let sev = if f.severity == Severity::NumericViolation {
                    text::get("ASSIST_SEV_VIOLATION")
                } else {
                    text::get("ASSIST_SEV_SUSPECT")
                };
                ui.horizontal_wrapped(|ui| {
                    if f.fix.is_some() && !d.ignored[i] {
                        ui.checkbox(&mut d.selected[i], "");
                    }
                    ui.strong(&f.glyph);
                    ui.label(format!("{} · {sev}", metric_label(metric_key(f.metric))));
                });
                let line = text::get("ASSIST_FINDING_LINE")
                    .replace("{v}", &fmt_num(f.value))
                    .replace("{ref}", &f.reference_glyph)
                    .replace("{r}", &fmt_num(f.reference_value))
                    .replace("{t}", &fmt_num(f.tolerance));
                ui.small(line);
                for l in &f.limitations {
                    ui.small(limitation_label(l));
                }
                if let Some(n) = d.ai_notes.get(&key) {
                    ui.small(format!("{} {n}", ico::SPARKLE));
                }
                ui.horizontal(|ui| {
                    if let Some(fix) = f.fix {
                        if !d.ignored[i] && ui.button(text::get("ASSIST_FIX")).clicked() {
                            d.selected[i] = true;
                        }
                        let _ = fix;
                    } else {
                        ui.small(text::get("ASSIST_MANUAL"));
                    }
                    if ui
                        .button(if d.ignored[i] {
                            text::get("ASSIST_IGNORED")
                        } else {
                            text::get("ASSIST_IGNORE")
                        })
                        .clicked()
                    {
                        d.ignored[i] = !d.ignored[i];
                        if d.ignored[i] {
                            d.selected[i] = false;
                        }
                    }
                });
                if let (Some(g), true) =
                    (previews.get(i).and_then(|p| p.0.as_ref()), f.fix.is_some())
                {
                    let mut after = g.clone();
                    if let Some(fx) = f.fix {
                        fx.apply(&mut after);
                    }
                    ui.horizontal(|ui| {
                        ui.small(text::get("ASSIST_PREVIEW_BEFORE"));
                        draw_outlines(
                            ui,
                            egui::vec2(110.0, 90.0),
                            upm,
                            &[(g, 0.0, before_c)],
                            g.width.max(300.0),
                        );
                        ui.small(text::get("ASSIST_PREVIEW_AFTER"));
                        draw_outlines(
                            ui,
                            egui::vec2(110.0, 90.0),
                            upm,
                            &[(&after, 0.0, after_c)],
                            g.width.max(300.0),
                        );
                    });
                }
                ui.separator();
            }
        }
        DraftKind::Kerning => {
            if d.proposals.is_empty() {
                ui.label(text::get("ASSIST_NO_PAIRS"));
            }
            let mut order: Vec<usize> = (0..d.proposals.len()).collect();
            if !d.ai_order.is_empty() {
                order.sort_by_key(|&i| {
                    let k = (d.proposals[i].left.clone(), d.proposals[i].right.clone());
                    d.ai_order
                        .iter()
                        .position(|x| *x == k)
                        .unwrap_or(usize::MAX)
                });
            }
            for i in order {
                let p = d.proposals[i].clone();
                ui.horizontal_wrapped(|ui| {
                    if p.applicable() {
                        ui.checkbox(&mut d.selected[i], "");
                    }
                    ui.strong(format!("{} + {}", p.left, p.right));
                    if let Some(reason) = &p.skip {
                        ui.small(format!(
                            "{} {}",
                            ico::WARNING,
                            text::get(skip_reason_key(reason))
                        ));
                    } else {
                        ui.label(format!("{} → {}", p.old_value, p.new_value));
                    }
                });
                if p.applicable() {
                    let mut notes = Vec::new();
                    if p.other_affected > 0 {
                        notes.push(
                            text::get("ASSIST_IMPACT")
                                .replace("{n}", &p.other_affected.to_string()),
                        );
                    }
                    if p.is_exception {
                        notes.push(text::get("ASSIST_EXCEPTION").to_string());
                    }
                    if let Some(g) = p.gap_before {
                        notes.push(
                            text::get("ASSIST_GAP")
                                .replace("{g}", &fmt_num(g))
                                .replace("{t}", &fmt_num(p.target_gap)),
                        );
                    }
                    if !notes.is_empty() {
                        ui.small(notes.join(" · "));
                    }
                    if let Some(n) = d.ai_notes.get(&(p.left.clone(), p.right.clone())) {
                        ui.small(format!("{} {n}", ico::SPARKLE));
                    }
                    if let (Some(l), Some(r)) = (
                        previews.get(i).and_then(|x| x.0.as_ref()),
                        previews.get(i).and_then(|x| x.1.as_ref()),
                    ) {
                        let span = l.width + r.width + 120.0;
                        ui.horizontal(|ui| {
                            ui.small(text::get("ASSIST_PREVIEW_BEFORE"));
                            draw_outlines(
                                ui,
                                egui::vec2(150.0, 70.0),
                                upm,
                                &[
                                    (l, 0.0, before_c),
                                    (r, l.width + p.old_value as f64, before_c),
                                ],
                                span,
                            );
                            ui.small(text::get("ASSIST_PREVIEW_AFTER"));
                            draw_outlines(
                                ui,
                                egui::vec2(150.0, 70.0),
                                upm,
                                &[
                                    (l, 0.0, after_c),
                                    (r, l.width + p.new_value as f64, after_c),
                                ],
                                span,
                            );
                        });
                    }
                }
                ui.separator();
            }
        }
    }
    let _ = en;
}
