//! The model of the AI that is active in AI settings: found in the background,
//! and chosen in the agent panel or in AI settings.

use super::*;
use font_editor_agent::cli_models::{args_set_model, fetch_cli_models};
use font_editor_agent::keyring_store;
use font_editor_agent::providers::{
    AiEngineMode, CachedCliModels, CliModelList, ModelInfo, fetch_models, now_unix_secs,
};
use std::collections::HashMap;
use std::sync::mpsc;

/// How long a try counts, so a CLI that gives no list is not asked at every frame.
const RETRY_SECS: u64 = 24 * 60 * 60;

enum Found {
    Cli {
        id: String,
        version: String,
        models: Vec<ModelInfo>,
    },
    Api {
        id: String,
        models: Vec<ModelInfo>,
    },
}

/// Its own channel, so asking for models never blocks or replaces a running request.
#[derive(Default)]
pub(crate) struct ModelFetch {
    rx: Option<mpsc::Receiver<Found>>,
    tried: HashMap<String, u64>,
}

impl ModelFetch {
    pub(crate) fn busy(&self) -> bool {
        self.rx.is_some()
    }
}

/// What the model control of the active AI shows.
pub(crate) struct ModelMenu {
    /// The name of the AI in use.
    pub ai: String,
    /// Model ids and the names shown for them.
    pub models: Vec<(String, String)>,
    /// None follows the settings of a CLI.
    pub selected: Option<String>,
    /// A CLI can always follow its own settings.
    pub follow: bool,
    /// The arguments the user gave the CLI already name a model.
    pub locked: bool,
}

impl ModelMenu {
    fn selected_name(&self) -> Option<&str> {
        let id = self.selected.as_deref()?;
        Some(
            self.models
                .iter()
                .find(|(m, _)| m == id)
                .map_or(id, |(_, name)| name),
        )
    }

    /// The short text of the button: the model, or the AI when it has no chosen model.
    pub(crate) fn button_text(&self) -> String {
        match self.selected_name() {
            Some(name) if !self.locked => name.to_string(),
            _ => self.ai.clone(),
        }
    }

    pub(crate) fn hover_text(&self) -> String {
        if self.locked {
            return format!("{} · {}", self.ai, text::get("AGENT_MODEL_IN_ARGS"));
        }
        match self.selected_name() {
            Some(name) => format!("{} · {name}", self.ai),
            None if self.follow => format!("{} · {}", self.ai, text::get("AGENT_MODEL_FOLLOW")),
            None => self.ai.clone(),
        }
    }
}

impl EditorApp {
    /// None when AI settings has no AI that works inside the app.
    pub(crate) fn model_menu(&self) -> Option<ModelMenu> {
        let named = |models: &[ModelInfo]| -> Vec<(String, String)> {
            models
                .iter()
                .map(|m| (m.id.clone(), m.display_name.clone()))
                .collect()
        };
        match self.ai.config.mode {
            AiEngineMode::Cli => {
                let cli = self.ai.config.active_cli()?;
                let listed = cli.model_list != CliModelList::None;
                Some(ModelMenu {
                    ai: cli.name.clone(),
                    models: if listed {
                        named(self.ai.models_cache.cli_models_for(&cli.id))
                    } else {
                        Vec::new()
                    },
                    selected: cli.selected_model.clone().filter(|_| listed),
                    follow: listed,
                    locked: listed && args_set_model(&cli.prompt_args),
                })
            }
            AiEngineMode::Byok => {
                let provider = self.ai.config.active_provider()?;
                Some(ModelMenu {
                    ai: provider.name.clone(),
                    models: named(self.ai.models_cache.models_for(&provider.id)),
                    selected: Some(provider.selected_model.clone()).filter(|m| !m.is_empty()),
                    follow: false,
                    locked: false,
                })
            }
            AiEngineMode::Off | AiEngineMode::Mcp => None,
        }
    }

    pub(crate) fn choose_model(&mut self, model: Option<String>) {
        match self.ai.config.mode {
            AiEngineMode::Cli => {
                let id = self.ai.config.active_cli_id.clone();
                if let Some(cli) = self.ai.config.clis.iter_mut().find(|c| c.id == id) {
                    cli.selected_model = model;
                }
            }
            AiEngineMode::Byok => {
                if let (Some(model), Some(provider)) = (model, self.ai.config.active_provider_mut())
                {
                    provider.selected_model = model;
                }
            }
            AiEngineMode::Off | AiEngineMode::Mcp => return,
        }
        self.ai_save_config();
    }

    /// Asks the active AI for its models when the kept list is old, or when `force` is set.
    /// The old list stays on screen until the answer comes.
    pub(crate) fn ensure_models(&mut self, force: bool) {
        // Without a data folder nothing could be kept.
        if self.ai.model_fetch.busy() || self.stage.root.is_none() {
            return;
        }
        let now = now_unix_secs();
        let fresh_try = |tried: &HashMap<String, u64>, key: &str| {
            !force
                && tried
                    .get(key)
                    .is_some_and(|at| now.saturating_sub(*at) < RETRY_SECS)
        };
        match self.ai.config.mode {
            AiEngineMode::Cli => {
                let Some(cli) = self.ai.config.active_cli() else {
                    return;
                };
                let Some(found) = self
                    .ai
                    .cli_detections
                    .iter()
                    .find(|d| d.id == cli.id && d.available)
                else {
                    return;
                };
                if cli.model_list == CliModelList::None {
                    return;
                }
                let version = found.version.clone().unwrap_or_default();
                let key = format!("cli:{}:{version}", cli.id);
                if fresh_try(&self.ai.model_fetch.tried, &key)
                    || (!force && !self.ai.models_cache.is_cli_stale(&cli.id, &version, now))
                {
                    return;
                }
                let cli = cli.clone();
                self.ai.model_fetch.tried.insert(key, now);
                let (tx, rx) = mpsc::channel();
                self.ai.model_fetch.rx = Some(rx);
                std::thread::spawn(move || {
                    let models = fetch_cli_models(&cli);
                    let _ = tx.send(Found::Cli {
                        id: cli.id,
                        version,
                        models,
                    });
                });
            }
            AiEngineMode::Byok => {
                let Some(provider) = self.ai.config.active_provider() else {
                    return;
                };
                let key = format!("api:{}", provider.id);
                if fresh_try(&self.ai.model_fetch.tried, &key)
                    || (!force && !self.ai.models_cache.is_stale(&provider.id, now))
                {
                    return;
                }
                let provider = provider.clone();
                self.ai.model_fetch.tried.insert(key, now);
                let (tx, rx) = mpsc::channel();
                self.ai.model_fetch.rx = Some(rx);
                std::thread::spawn(move || {
                    // A local server needs no key.
                    let secret = keyring_store::load_api_key(&provider.id)
                        .ok()
                        .flatten()
                        .unwrap_or_default();
                    let models = fetch_models(&provider, &secret).unwrap_or_default();
                    let _ = tx.send(Found::Api {
                        id: provider.id,
                        models,
                    });
                });
            }
            AiEngineMode::Off | AiEngineMode::Mcp => {}
        }
    }

    pub(crate) fn poll_models(&mut self, ctx: &egui::Context) {
        let Some(rx) = self.ai.model_fetch.rx.take() else {
            return;
        };
        match rx.try_recv() {
            Ok(Found::Cli {
                id,
                version,
                models,
            }) => self.take_cli_models(&id, version, models),
            Ok(Found::Api { id, models }) => {
                // An empty answer keeps the list that is there.
                if !models.is_empty() {
                    self.ai.missing_model_notice.clear();
                    self.store_provider_models(id, models);
                    if !self.ai.missing_model_notice.is_empty() {
                        self.agent.notice = self.ai.missing_model_notice.clone();
                    }
                }
            }
            Err(mpsc::TryRecvError::Empty) => {
                self.ai.model_fetch.rx = Some(rx);
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {}
        }
        ctx.request_repaint();
    }

    pub(crate) fn take_cli_models(&mut self, id: &str, version: String, models: Vec<ModelInfo>) {
        if models.is_empty() {
            // A list from another version of the program may name models it no longer has.
            if self
                .ai
                .models_cache
                .clis
                .get(id)
                .is_none_or(|c| c.version == version)
            {
                return;
            }
            self.ai.models_cache.clis.remove(id);
        } else {
            let mut gone = false;
            if let Some(cli) = self.ai.config.clis.iter_mut().find(|c| c.id == id)
                && cli
                    .selected_model
                    .as_ref()
                    .is_some_and(|s| !models.iter().any(|m| &m.id == s))
            {
                cli.selected_model = None;
                gone = true;
            }
            if gone {
                let notice = text::get("AGENT_MODEL_GONE").to_string();
                self.ai.missing_model_notice = notice.clone();
                self.agent.notice = notice;
                self.ai_save_config();
            }
            let entry = CachedCliModels {
                fetched_at_unix: now_unix_secs(),
                version,
                models,
            };
            self.ai.models_cache.clis.insert(id.to_string(), entry);
        }
        if let Some(root) = self.stage.root.as_deref() {
            let _ = self.ai.models_cache.save(root);
        }
    }

    /// The model of a CLI in AI settings.
    pub(crate) fn cli_model_settings_ui(&mut self, ui: &mut egui::Ui) {
        self.ensure_models(false);
        let Some(menu) = self.model_menu().filter(|m| m.follow) else {
            return;
        };
        ui.separator();
        let mut reload = false;
        ui.horizontal(|ui| {
            ui.strong(text::get("AGENT_MODEL"));
            if ui
                .add_enabled(
                    !self.ai.model_fetch.busy(),
                    egui::Button::new(text::get("AGENT_MODEL_RELOAD")),
                )
                .clicked()
            {
                reload = true;
            }
            if self.ai.model_fetch.busy() {
                ui.spinner();
                ui.small(text::get("AGENT_MODEL_LOADING"));
            }
        });
        if !self.ai.missing_model_notice.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.ai.missing_model_notice);
        }
        if menu.locked {
            ui.small(text::get("AGENT_MODEL_IN_ARGS"));
        }
        let mut chosen = None;
        ui.add_enabled_ui(!menu.locked, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("settings-cli-models")
                .max_height(200.0)
                .show(ui, |ui| {
                    if ui
                        .selectable_label(menu.selected.is_none(), text::get("AGENT_MODEL_FOLLOW"))
                        .clicked()
                    {
                        chosen = Some(None);
                    }
                    for (id, name) in &menu.models {
                        if ui
                            .selectable_label(menu.selected.as_deref() == Some(id), name)
                            .clicked()
                        {
                            chosen = Some(Some(id.clone()));
                        }
                    }
                });
        });
        if let Some(model) = chosen {
            self.ai.missing_model_notice.clear();
            self.choose_model(model);
        }
        if reload {
            self.ensure_models(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use font_editor_agent::providers::{AiConfig, UserCli};

    fn model(id: &str) -> ModelInfo {
        serde_json::from_value(serde_json::json!({ "id": id, "display_name": id.to_uppercase() }))
            .unwrap()
    }

    #[test]
    fn tb51_the_choice_is_kept_per_ai_and_a_missing_model_is_dropped() {
        let mut app = EditorApp::default();
        app.ai.config.mode = AiEngineMode::Cli;
        app.ai.config.clis = ["a", "b"]
            .map(|id| {
                serde_json::from_value::<UserCli>(serde_json::json!({
                    "id": id, "name": id, "command": id, "version_args": [], "prompt_args": [],
                    "prompt_stdin": true, "model_list": "claude"
                }))
                .unwrap()
            })
            .to_vec();
        app.ai.config.active_cli_id = "a".into();
        app.take_cli_models("a", "1".into(), vec![model("one"), model("two")]);
        app.choose_model(Some("two".into()));
        let saved = serde_json::to_string(&app.ai.config).unwrap();
        app.ai.config = serde_json::from_str::<AiConfig>(&saved).unwrap();
        assert_eq!(app.model_menu().unwrap().button_text(), "TWO");
        app.ai.config.active_cli_id = "b".into();
        assert_eq!(app.model_menu().unwrap().selected, None);
        app.ai.config.active_cli_id = "a".into();
        app.take_cli_models("a", "2".into(), vec![model("one")]);
        let menu = app.model_menu().unwrap();
        assert_eq!(
            (menu.selected.as_deref(), menu.button_text().as_str()),
            (None, "a")
        );
        assert_eq!(app.agent.notice, text::get("AGENT_MODEL_GONE"));
    }
}
