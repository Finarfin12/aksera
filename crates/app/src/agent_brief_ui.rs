//! The font brief dialog. Nothing is kept until the user presses Save brief.

use super::*;
use font_editor_agent::chat_agent::StagingFont;
use font_editor_agent::font_brief::FontBrief;

/// What is typed in the dialog. Numbers stay text until saved.
#[derive(Default)]
pub(crate) struct BriefForm {
    project: String,
    pub(crate) style: String,
    pub(crate) usage: String,
    pub(crate) stem: String,
    pub(crate) contrast: String,
    pub(crate) x_height: String,
    pub(crate) terminals: String,
    pub(crate) spacing: String,
    pub(crate) notes: String,
    pub(crate) error: bool,
}

fn shown(value: Option<f64>) -> String {
    value.map(|v| v.to_string()).unwrap_or_default()
}

/// Empty is allowed; anything else has to be a number above zero.
fn number(typed: &str) -> Option<Option<f64>> {
    let typed = typed.trim().replace(',', ".");
    if typed.is_empty() {
        return Some(None);
    }
    typed.parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0).map(Some)
}

impl BriefForm {
    fn new(project: String, brief: &FontBrief) -> Self {
        Self {
            project,
            style: brief.style.clone(),
            usage: brief.usage.clone(),
            stem: shown(brief.stem),
            contrast: shown(brief.contrast),
            x_height: shown(brief.x_height),
            terminals: brief.terminals.clone(),
            spacing: brief.spacing.clone(),
            notes: brief.notes.clone(),
            error: false,
        }
    }

    fn brief(&self) -> Option<FontBrief> {
        Some(FontBrief {
            style: self.style.trim().to_string(),
            usage: self.usage.trim().to_string(),
            stem: number(&self.stem)?,
            contrast: number(&self.contrast)?,
            x_height: number(&self.x_height)?,
            terminals: self.terminals.trim().to_string(),
            spacing: self.spacing.trim().to_string(),
            notes: self.notes.trim().to_string(),
        })
    }
}

/// The filled columns with their labels, for a suggestion card.
pub(crate) fn brief_lines(b: &FontBrief) -> Vec<(&'static str, String)> {
    [
        ("BRIEF_STYLE", b.style.clone()),
        ("BRIEF_USE", b.usage.clone()),
        ("BRIEF_STEM", shown(b.stem)),
        ("BRIEF_CONTRAST", shown(b.contrast)),
        ("BRIEF_X_HEIGHT", shown(b.x_height)),
        ("BRIEF_TERMINALS", b.terminals.clone()),
        ("BRIEF_SPACING", b.spacing.clone()),
        ("BRIEF_NOTES", b.notes.clone()),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .collect()
}

impl EditorApp {
    /// The brief of the open project.
    pub(crate) fn agent_brief(&self) -> FontBrief {
        self.agent.chats.get(&self.path).map(|c| c.brief.clone()).unwrap_or_default()
    }

    /// Open the dialog, with a suggestion filled over the saved brief when there is one.
    pub(crate) fn agent_brief_open(&mut self, proposal: Option<FontBrief>) {
        self.agent_load();
        let mut brief = self.agent_brief();
        if let Some(proposal) = proposal {
            brief.adopt(proposal);
        }
        self.agent.brief_form = Some(BriefForm::new(self.path.clone(), &brief));
    }

    /// Put what can be measured into the dialog. The rest of it stays as typed.
    pub(crate) fn agent_brief_from_font(&mut self) {
        let measured = FontBrief::measure(&StagingFont::capture(self));
        let Some(form) = self.agent.brief_form.as_mut() else {
            return;
        };
        for (field, value) in [
            (&mut form.stem, shown(measured.stem)),
            (&mut form.contrast, shown(measured.contrast)),
            (&mut form.x_height, shown(measured.x_height)),
            (&mut form.spacing, measured.spacing),
        ] {
            if !value.is_empty() {
                *field = value;
            }
        }
    }

    /// Keep a brief for the open project.
    pub(crate) fn agent_brief_keep(&mut self, brief: FontBrief) {
        self.agent_load();
        let project = self.path.clone();
        if let Some(chats) = self.agent.chats.get_mut(&project) {
            chats.brief = brief;
        }
        self.agent_save(&project);
    }

    pub(crate) fn agent_brief_save(&mut self) {
        let Some(form) = self.agent.brief_form.as_mut() else {
            return;
        };
        let Some(brief) = form.brief() else {
            form.error = true;
            return;
        };
        // Another project opened behind the dialog: what was typed is not for it.
        let here = form.project == self.path;
        self.agent.brief_form = None;
        if here {
            self.agent_brief_keep(brief);
        }
    }

    pub(crate) fn agent_brief_dialog_ui(&mut self, ctx: &egui::Context) {
        let unsaved = self.agent_unsaved();
        let Some(form) = self.agent.brief_form.as_mut() else {
            return;
        };
        let (mut measure, mut save, mut close) = (false, false, false);
        // Only Cancel and Escape close it, so a click outside never drops what was typed.
        egui::Modal::new(egui::Id::unique("agent-brief")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.heading(text::get("AGENT_BRIEF"));
            if unsaved {
                ui.small(text::get("AGENT_UNSAVED_PROJECT"));
            }
            ui.separator();
            let height = (ui.ctx().content_rect().height() - 180.0).max(160.0);
            egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                let field = |ui: &mut egui::Ui, key: &'static str, value: &mut String, rows: usize| {
                    let title = ui.label(text::get(key));
                    let edit = if rows > 1 {
                        egui::TextEdit::multiline(value).desired_rows(rows)
                    } else {
                        egui::TextEdit::singleline(value)
                    };
                    ui.add(edit.desired_width(f32::INFINITY)).labelled_by(title.id);
                };
                field(ui, "BRIEF_STYLE", &mut form.style, 1);
                field(ui, "BRIEF_USE", &mut form.usage, 1);
                field(ui, "BRIEF_STEM", &mut form.stem, 1);
                field(ui, "BRIEF_CONTRAST", &mut form.contrast, 1);
                field(ui, "BRIEF_X_HEIGHT", &mut form.x_height, 1);
                field(ui, "BRIEF_TERMINALS", &mut form.terminals, 1);
                field(ui, "BRIEF_SPACING", &mut form.spacing, 1);
                field(ui, "BRIEF_NOTES", &mut form.notes, 3);
            });
            if form.error {
                ui.colored_label(ui.visuals().error_fg_color, text::get("BRIEF_NOT_A_NUMBER"));
            }
            ui.separator();
            ui.horizontal(|ui| {
                measure = ui.button(text::get("BRIEF_FROM_FONT")).clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    save = ui.button(text::get("BRIEF_SAVE")).clicked();
                    close = ui.button(text::CANCEL()).clicked();
                });
            });
            close |= ui.input(|i| i.key_pressed(egui::Key::Escape));
        });
        if measure {
            self.agent_brief_from_font();
        }
        if save {
            self.agent_brief_save();
        }
        if close {
            self.agent.brief_form = None;
        }
    }
}
