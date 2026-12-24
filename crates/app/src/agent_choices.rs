//! Choice cards for multi-choice Agent turns (1, 2, or 3 independent results).
//! Each choice comes from the same starting font and only the chosen one is applied.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use font_editor_agent::chat_agent::{ReviewState, StagedChange};
use font_editor_core::kurbo::ParamCurve;
use font_editor_core::{Contour, Glyph, Point};

use crate::agent_panel::count_text;
use crate::text;

/// Maximum choices allowed for one prompt.
pub(crate) const CHOICE_MAX: u8 = 3;
/// Maximum glyph thumbnails rendered on one choice card.
const THUMB_MAX: usize = 4;

/// One completed choice waiting for user selection.
#[derive(Clone)]
pub(crate) struct Choice {
    pub index: u8,
    pub change: StagedChange,
    pub score: (u32, u32),
    pub changed: Vec<String>,
    pub shapes: Vec<(String, Glyph)>,
    pub review: ReviewState,
}

/// All choices produced for one chat reply.
pub(crate) struct ChoiceSet {
    pub project: String,
    pub chat: usize,
    pub message: usize,
    pub choices: Vec<Choice>,
    pub selected: usize,
}

impl ChoiceSet {
    pub(crate) fn single(project: String, chat: usize, message: usize, choice: Choice) -> Self {
        Self { project, chat, message, choices: vec![choice], selected: 0 }
    }

    pub(crate) fn active(&self) -> Option<&Choice> {
        self.choices.get(self.selected).or_else(|| self.choices.first())
    }
}

/// Actions returned from drawing choice cards.
pub(crate) enum ChoiceAction {
    Select(usize),
    Apply(usize),
    Discard,
    Show(String),
}

fn contour_to_points(contour: &Contour, steps: usize) -> Vec<Point> {
    let segs = contour.segments();
    if segs == 0 {
        return Vec::new();
    }
    let mut pts = Vec::new();
    for i in 0..segs {
        if let Some(curve) = contour.curve(i) {
            for s in 0..steps {
                let t = s as f64 / steps as f64;
                pts.push(curve.eval(t));
            }
        }
    }
    if let Some(last) = if contour.closed { contour.nodes.first() } else { contour.nodes.last() } {
        pts.push(last.p);
    }
    pts
}

/// Draw a compact vector thumbnail of a glyph inside `rect`.
pub(crate) fn paint_choice_thumb(painter: &egui::Painter, rect: Rect, glyph: &Glyph, upm: f64, ink: Color32, guide: Color32) {
    let pad = 3.0;
    let inner = rect.shrink(pad);
    let safe_upm = upm.max(100.0) as f32;
    let glyph_w = (glyph.width as f32).max(safe_upm * 0.4);
    let scale = (inner.width() / glyph_w).min(inner.height() / (safe_upm * 1.1));
    let baseline = inner.bottom() - inner.height() * 0.22;
    let left = inner.center().x - glyph_w * scale * 0.5;

    // Subtle baseline guide.
    painter.line_segment([Pos2::new(inner.left(), baseline), Pos2::new(inner.right(), baseline)], Stroke::new(0.75, guide));

    let to_screen = |p: Point| Pos2::new(left + p.x as f32 * scale, baseline - p.y as f32 * scale);
    let stroke = Stroke::new(1.4, ink);
    for contour in &glyph.contours {
        let pts = contour_to_points(contour, 8);
        if pts.len() < 2 {
            continue;
        }
        let screen: Vec<Pos2> = pts.into_iter().map(to_screen).collect();
        if contour.closed {
            painter.add(egui::Shape::closed_line(screen, stroke));
        } else {
            painter.add(egui::Shape::line(screen, stroke));
        }
    }
}

/// Draw the choice cards for a multi-choice pending set.
pub(crate) fn agent_choices_ui(
    ui: &mut egui::Ui,
    set: &ChoiceSet,
    upm: f64,
    card_frame: egui::Frame,
) -> Option<ChoiceAction> {
    let mut action = None;
    let dark = ui.visuals().dark_mode;
    let ink = if dark { Color32::from_rgb(230, 232, 238) } else { Color32::from_rgb(32, 34, 38) };
    let guide = if dark { Color32::from_rgb(70, 74, 84) } else { Color32::from_rgb(212, 216, 224) };
    let accent = ui.visuals().selection.bg_fill;

    ui.label(count_text("AGENT_CHOICES_READY", set.choices.len()));
    for (idx, choice) in set.choices.iter().enumerate() {
        let selected = idx == set.selected;
        let frame = if selected {
            card_frame.stroke(Stroke::new(1.5, accent))
        } else {
            card_frame
        };
        let resp = frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let title = text::get("AGENT_CHOICE_N").replace("{n}", &choice.index.to_string());
                if ui.selectable_label(selected, egui::RichText::new(title).strong()).clicked() {
                    action = Some(ChoiceAction::Select(idx));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak(format!("{} → {}", choice.score.0, choice.score.1));
                });
            });
            if !choice.shapes.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(4.0);
                    let cell = Vec2::new(40.0, 44.0);
                    for (name, glyph) in choice.shapes.iter().take(THUMB_MAX) {
                        let (rect, thumb_resp) = ui.allocate_exact_size(cell, egui::Sense::click());
                        ui.painter().rect_filled(
                            rect,
                            4.0,
                            if dark { Color32::from_rgb(28, 30, 34) } else { Color32::from_rgb(248, 249, 251) },
                        );
                        paint_choice_thumb(ui.painter(), rect, glyph, upm, ink, guide);
                        if thumb_resp.on_hover_text(name).clicked() {
                            action = Some(ChoiceAction::Show(name.clone()));
                        }
                    }
                });
            }
            if !choice.changed.is_empty() {
                ui.small(choice.changed.join(", "));
            }
            if selected {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(text::get("AGENT_APPLY")).clicked() {
                        action = Some(ChoiceAction::Apply(idx));
                    }
                    if ui.button(text::get("AGENT_DISCARD")).clicked() {
                        action = Some(ChoiceAction::Discard);
                    }
                });
            }
        });
        if resp.response.clicked() && action.is_none() {
            action = Some(ChoiceAction::Select(idx));
        }
        ui.add_space(4.0);
    }
    action
}
