//! The user's own skills in the Agent panel: the list and the dialog that writes them.

use crate::{text, EditorApp};
use eframe::egui;
use font_editor_agent::user_skills::{self, SkillError, SkillField, UserSkill};

pub(crate) struct SkillForm {
    /// The skill being edited; none for a new one.
    original: Option<String>,
    pub(crate) skill: UserSkill,
    pub(crate) errors: Vec<SkillError>,
    confirm_delete: bool,
    delete_failed: bool,
}

fn message(error: &SkillError) -> &'static str {
    use SkillError::*;
    text::get(match error {
        NameEmpty => "AGENT_SKILL_ERR_NAME_EMPTY",
        NameLength => "AGENT_SKILL_ERR_NAME_LENGTH",
        NameCharacters => "AGENT_SKILL_ERR_NAME_CHARACTERS",
        NameReserved => "AGENT_SKILL_ERR_NAME_RESERVED",
        NameBuiltIn => "AGENT_SKILL_ERR_NAME_BUILT_IN",
        NameTaken => "AGENT_SKILL_ERR_NAME_TAKEN",
        SummaryEmpty => "AGENT_SKILL_ERR_SUMMARY_EMPTY",
        SummaryTooLong => "AGENT_SKILL_ERR_SUMMARY_LONG",
        InstructionsEmpty => "AGENT_SKILL_ERR_INSTRUCTIONS_EMPTY",
        InstructionsTooLong => "AGENT_SKILL_ERR_INSTRUCTIONS_LONG",
        TooMany => "AGENT_SKILL_ERR_FULL",
        Io(_) => "AGENT_SKILL_ERR_SAVE",
    })
}

impl EditorApp {
    fn agent_skill_folder(&self) -> Option<std::path::PathBuf> {
        self.stage.root.as_deref().map(user_skills::folder)
    }

    /// Reads the skills once for this data folder; `force` reads them again.
    pub(crate) fn agent_skills_refresh(&mut self, force: bool) {
        let folder = self.agent_skill_folder();
        if !force && self.agent.skills_folder == folder {
            return;
        }
        let (skills, skipped) = folder.as_deref().map(user_skills::load).unwrap_or_default();
        // Reported when the folder is first read, not after every change.
        if skipped > 0 && self.agent.skills_folder != folder {
            let key = if skipped == 1 { "AGENT_SKILLS_SKIPPED_ONE" } else { "AGENT_SKILLS_SKIPPED" };
            self.agent.notice = text::get(key).replace("{n}", &skipped.to_string());
        }
        self.agent.skills = skills;
        self.agent.skills_folder = folder;
    }

    pub(crate) fn agent_skill_open(&mut self, name: Option<&str>) {
        let skill = name.and_then(|name| self.agent.skills.iter().find(|s| s.name == name)).cloned();
        self.agent.skill_form = Some(SkillForm {
            original: skill.as_ref().map(|s| s.name.clone()),
            skill: skill.unwrap_or_default(),
            errors: Vec::new(),
            confirm_delete: false,
            delete_failed: false,
        });
    }

    /// A failed save keeps the dialog and everything typed in it.
    pub(crate) fn agent_skill_save(&mut self) {
        let folder = self.agent_skill_folder();
        let Some(form) = self.agent.skill_form.as_mut() else {
            return;
        };
        form.delete_failed = false;
        let saved = match &folder {
            Some(folder) => user_skills::save(folder, &form.skill, form.original.as_deref()),
            None => Err(vec![SkillError::Io(String::new())]),
        };
        match saved {
            Ok(()) => {
                self.agent.skill_form = None;
                self.agent_skills_refresh(true);
            }
            Err(errors) => form.errors = errors,
        }
    }

    pub(crate) fn agent_skill_delete(&mut self) {
        let folder = self.agent_skill_folder();
        let Some(form) = self.agent.skill_form.as_mut() else {
            return;
        };
        let (Some(folder), Some(name)) = (folder, form.original.as_deref()) else {
            return;
        };
        match user_skills::delete(&folder, name) {
            Ok(()) => {
                self.agent.skill_form = None;
                self.agent_skills_refresh(true);
            }
            Err(_) => {
                form.confirm_delete = false;
                form.delete_failed = true;
            }
        }
    }

    pub(crate) fn agent_skill_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(form) = self.agent.skill_form.as_mut() else {
            return;
        };
        let (mut save, mut delete, mut close) = (false, false, false);
        // Only Cancel and Escape close it, so a click outside never drops what was typed.
        egui::Modal::new(egui::Id::unique("agent-skill")).show(ctx, |ui| {
            ui.set_width(460.0);
            let editing = form.original.is_some();
            ui.heading(text::get(if editing { "AGENT_SKILL_EDIT" } else { "AGENT_SKILL_NEW" }));
            ui.separator();
            let errors = &form.errors;
            let under = |ui: &mut egui::Ui, field: Option<SkillField>| {
                for error in errors.iter().filter(|e| e.field() == field) {
                    ui.colored_label(ui.visuals().error_fg_color, message(error));
                }
            };
            let title = |ui: &mut egui::Ui, key: &str| ui.label(format!("{} *", text::get(key)));
            let name = title(ui, "AGENT_SKILL_NAME");
            ui.add(egui::TextEdit::singleline(&mut form.skill.name).desired_width(f32::INFINITY))
                .labelled_by(name.id);
            under(ui, Some(SkillField::Name));
            ui.add_space(6.0);
            let summary = title(ui, "AGENT_SKILL_SUMMARY");
            ui.add(egui::TextEdit::singleline(&mut form.skill.summary).desired_width(f32::INFINITY))
                .labelled_by(summary.id);
            under(ui, Some(SkillField::Summary));
            ui.add_space(6.0);
            let instructions = title(ui, "AGENT_SKILL_INSTRUCTIONS");
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut form.skill.instructions)
                        .desired_rows(9)
                        .desired_width(f32::INFINITY),
                )
                .labelled_by(instructions.id);
            });
            under(ui, Some(SkillField::Instructions));
            under(ui, None);
            if form.delete_failed {
                ui.colored_label(ui.visuals().error_fg_color, text::get("AGENT_SKILL_ERR_DELETE"));
            }
            ui.separator();
            if form.confirm_delete {
                ui.label(text::get("AGENT_SKILL_DELETE_CONFIRM").replace("{name}", form.original.as_deref().unwrap_or("")));
                ui.horizontal(|ui| {
                    delete = ui.button(text::get("AGENT_SKILL_DELETE")).clicked();
                    if ui.button(text::get("CANCEL")).clicked() {
                        form.confirm_delete = false;
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    save = ui.button(text::get("AGENT_SKILL_SAVE")).clicked();
                    close = ui.button(text::get("CANCEL")).clicked();
                    if editing {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(text::get("AGENT_SKILL_DELETE")).clicked() {
                                form.confirm_delete = true;
                            }
                        });
                    }
                });
            }
        });
        close |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if delete {
            self.agent_skill_delete();
        } else if save {
            self.agent_skill_save();
        } else if close {
            self.agent.skill_form = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(app: &mut EditorApp) {
        let ctx = egui::Context::default();
        app.agent.open = true;
        app.agent.input = "/".into();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::Panel::right("skill-test").exact_size(360.0).show(ui, |ui| app.agent_panel_ui(ui));
            let ctx = ui.ctx().clone();
            app.agent_skill_dialog_ui(&ctx);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn a_failed_save_keeps_the_dialog_and_the_text() {
        let root = std::env::temp_dir().join(format!("aksera-skill-ui-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut app = EditorApp::default();
        app.stage.root = Some(root.clone());
        app.agent_skills_refresh(false);
        app.agent_skill_open(None);
        app.agent_skill_save();
        assert_eq!(app.agent.skill_form.as_ref().unwrap().errors.len(), 3);
        draw(&mut app);

        app.agent.skill_form.as_mut().unwrap().skill =
            UserSkill { name: "angka".into(), summary: "Lebar digit".into(), instructions: "600.".into() };
        // A file where the folder should be, so nothing can be written.
        std::fs::write(user_skills::folder(&root), "x").unwrap();
        app.agent_skill_save();
        let form = app.agent.skill_form.as_ref().unwrap();
        assert!(matches!(form.errors[..], [SkillError::Io(_)]));
        assert_eq!(form.skill.instructions, "600.");
        draw(&mut app);

        std::fs::remove_file(user_skills::folder(&root)).unwrap();
        app.agent_skill_save();
        assert!(app.agent.skill_form.is_none());
        assert_eq!(app.agent.skills.len(), 1);
        app.agent_skill_open(Some("angka"));
        draw(&mut app);
        app.agent_skill_delete();
        assert!(app.agent.skills.is_empty() && app.agent.skill_form.is_none());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
