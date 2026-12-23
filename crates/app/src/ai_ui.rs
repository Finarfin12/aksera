use super::*;
use egui_phosphor::regular as ico;
use font_editor_agent::keyring_store;
use font_editor_agent::mcp_install::{McpClient, McpInstallError};
use font_editor_agent::providers::{
    AiConfig, AiEngineMode, AiFeature, AiPlan, ApiFormat, CachedProviderModels, CliDetection, ModelInfo,
    ModelsCache, PresetsFile, UserCli, UserProvider, build_plan_system_prompt, detect_clis,
    fetch_models, now_unix_secs, parse_ai_plan, run_cli_prompt, send_byok_prompt,
};
use font_editor_agent::{ExecutionPolicy, FontHost, PermissionLevel, execute_tool, find_tool};
use serde_json::Value;
use std::sync::mpsc;

#[derive(Clone, Debug)]
pub struct AiActivityEntry {
    pub time: String,
    pub tool: String,
    pub summary: String,
    pub status: String,
    pub tokens: u64,
}

pub enum PendingOrigin {
    Mcp(mpsc::Sender<Result<(Value, String), String>>),
    InAppPlan(Vec<font_editor_agent::providers::PlannedStep>),
}

pub struct PendingPermission {
    pub tool: String,
    pub arguments: Value,
    pub summary: String,
    pub before_preview: String,
    pub after_preview: String,
    pub origin: PendingOrigin,
}

#[derive(Clone, Debug)]
pub struct SpacingSuggestion {
    pub label: String,
    pub glyph: String,
    pub left: Option<f64>,
    pub right: Option<f64>,
    pub applied: bool,
}

pub(crate) enum BgTaskResult {
    ModelsFetched {
        provider_id: String,
        result: Result<Vec<ModelInfo>, String>,
    },
    PlanReady(Result<(AiPlan, u64), String>),
    TutorReady(Result<(String, u64), String>),
    CritiqueReady(Result<(String, Vec<SpacingSuggestion>, u64), String>),
    ExplainReady(Result<(String, u64), String>),
    AssistReady { draft_id: u64, kind: crate::ai_drafts::DraftKind, result: Result<(String, u64), String> },
    P2Ready { draft_id: u64, release: bool, result: Result<(String, u64), String> },
}

pub struct AiState {
    pub config: AiConfig,
    pub models_cache: ModelsCache,
    pub presets: PresetsFile,
    pub tokens_used_session: u64,
    pub activity_log: Vec<AiActivityEntry>,
    pub activity_panel_open: bool,
    pub pending_permission: Option<PendingPermission>,

    // Settings UI form state
    pub add_provider_open: bool,
    pub edit_provider_idx: Option<usize>,
    pub form_name: String,
    pub form_format: ApiFormat,
    pub form_base_url: String,
    pub form_key: String,
    pub form_preset_idx: usize,
    pub model_search: String,
    pub test_status: String,
    pub test_busy: bool,
    pub missing_model_notice: String,
    pub stale_checked: bool,

    pub add_cli_open: bool,
    pub cli_name: String,
    pub cli_command: String,
    pub cli_prompt_args: String,
    pub cli_detections: Vec<CliDetection>,
    pub cli_checked: bool,
    pub cli_rx: Option<mpsc::Receiver<Vec<CliDetection>>>,
    pub copied_notice: Option<String>,
    pub mcp_notice: String,
    pub mcp_rx: Option<(McpClient, mpsc::Receiver<Result<(), McpInstallError>>)>,

    // Ctrl+K plan state
    pub plan_busy: bool,
    pub plan_pending: Option<AiPlan>,
    pub plan_error: String,

    // Tutor state (A1.8)
    pub tutor_open: bool,
    pub tutor_query: String,
    pub tutor_answer: String,
    pub tutor_busy: bool,

    // Spacing critique state (A1.8)
    pub critique_open: bool,
    pub critique_text: String,
    pub critique_items: Vec<SpacingSuggestion>,
    pub critique_busy: bool,

    // Finding explanation state (A2.2)
    pub explain_busy: bool,
    pub explain_answer: String,
    pub explain_notice_shown: bool,
    pub assist_busy: bool,

    pub(crate) bg_rx: Option<mpsc::Receiver<BgTaskResult>>,
}

impl Default for AiState {
    fn default() -> Self {
        Self {
            config: AiConfig::default(),
            models_cache: ModelsCache::default(),
            presets: PresetsFile::default(),
            tokens_used_session: 0,
            activity_log: Vec::new(),
            activity_panel_open: false,
            pending_permission: None,
            add_provider_open: false,
            edit_provider_idx: None,
            form_name: String::new(),
            form_format: ApiFormat::OpenAi,
            form_base_url: String::new(),
            form_key: String::new(),
            form_preset_idx: 0,
            model_search: String::new(),
            test_status: String::new(),
            test_busy: false,
            missing_model_notice: String::new(),
            stale_checked: false,
            add_cli_open: false,
            cli_name: String::new(),
            cli_command: String::new(),
            cli_prompt_args: String::new(),
            cli_detections: Vec::new(),
            cli_checked: false,
            cli_rx: None,
            copied_notice: None,
            mcp_notice: String::new(),
            mcp_rx: None,
            plan_busy: false,
            plan_pending: None,
            plan_error: String::new(),
            tutor_open: false,
            tutor_query: String::new(),
            tutor_answer: String::new(),
            tutor_busy: false,
            critique_open: false,
            critique_text: String::new(),
            critique_items: Vec::new(),
            critique_busy: false,
            explain_busy: false,
            explain_answer: String::new(),
            explain_notice_shown: false,
            assist_busy: false,
            bg_rx: None,
        }
    }
}

/// The session limit as shown; 0 means there is none.
fn token_limit_text(limit: u64) -> String {
    if limit == 0 { text::get("AI_TOKEN_UNLIMITED").to_string() } else { limit.to_string() }
}

fn current_hms() -> String {
    let secs = now_unix_secs() % 86400;
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

pub fn aksera_mcp_exe_path() -> String {
    if let Ok(exe) = std::env::current_exe() {
        let candidate = exe.with_file_name("aksera-mcp.exe");
        return candidate.to_string_lossy().into_owned();
    }
    "aksera-mcp.exe".to_string()
}

pub fn claude_desktop_config_snippet() -> String {
    let exe = aksera_mcp_exe_path().replace('\\', "\\\\");
    format!(
        "{{\n  \"mcpServers\": {{\n    \"aksera\": {{\n      \"command\": \"{exe}\"\n    }}\n  }}\n}}"
    )
}

pub fn codex_config_snippet() -> String {
    let exe = aksera_mcp_exe_path().replace('\\', "\\\\");
    format!("[mcp_servers.aksera]\ncommand = \"{exe}\"")
}

fn mcp_install_message(client: McpClient, result: &Result<(), McpInstallError>) -> String {
    let (key, detail) = match result {
        Ok(()) => ("AI_MCP_INSTALLED", String::new()),
        Err(McpInstallError::ServerMissing) => ("AI_MCP_SERVER_MISSING", String::new()),
        Err(McpInstallError::ClientMissing) => ("AI_MCP_CLIENT_MISSING", String::new()),
        Err(McpInstallError::SettingsDamaged(path)) => ("AI_MCP_SETTINGS_DAMAGED", path.to_string_lossy().into_owned()),
        Err(McpInstallError::Failed(reason)) => ("AI_MCP_INSTALL_FAILED", reason.clone()),
    };
    text::get(key).replace("{app}", client.name()).replace("{detail}", &detail)
}

impl EditorApp {
    pub fn ai_init(&mut self) {
        let root = self.stage.root.as_deref();
        let paths = PresetsFile::default_search_paths(root);
        self.ai.presets = PresetsFile::load_or_builtin(&paths);
        self.ai.config = AiConfig::load(root, &self.ai.presets);
        self.ai.models_cache = ModelsCache::load(root);
        if self.ai.config.mode == AiEngineMode::Cli {
            self.start_cli_detection();
        }
    }

    /// Starting the programs can take seconds, so it never runs on the UI thread.
    pub(crate) fn start_cli_detection(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.ai.cli_checked = true;
        self.ai.cli_rx = Some(rx);
        let clis = self.ai.config.clis.clone();
        std::thread::spawn(move || {
            let _ = tx.send(detect_clis(&clis));
        });
    }

    fn start_mcp_install(&mut self, client: McpClient) {
        let (tx, rx) = mpsc::channel();
        self.ai.mcp_notice = text::get("AI_MCP_INSTALLING").replace("{app}", client.name());
        self.ai.mcp_rx = Some((client, rx));
        let server = PathBuf::from(aksera_mcp_exe_path());
        std::thread::spawn(move || {
            let _ = tx.send(client.install(&server));
        });
    }

    fn poll_ai_setup(&mut self, ctx: &egui::Context) {
        if let Some(rx) = self.ai.cli_rx.take() {
            match rx.try_recv() {
                Ok(found) => {
                    if self.ai.config.pick_available_cli(&found) {
                        self.ai_save_config();
                    }
                    self.ai.cli_detections = found;
                    ctx.request_repaint();
                }
                Err(mpsc::TryRecvError::Empty) => self.ai.cli_rx = Some(rx),
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
        }
        if let Some((client, rx)) = self.ai.mcp_rx.take() {
            match rx.try_recv() {
                Ok(result) => {
                    self.ai.mcp_notice = mcp_install_message(client, &result);
                    if result.is_ok() && self.ai_permission == PermissionLevel::Off {
                        self.ai.mcp_notice.push(' ');
                        self.ai.mcp_notice.push_str(text::get("AI_MCP_NEEDS_PERMISSION"));
                    }
                    ctx.request_repaint();
                }
                Err(mpsc::TryRecvError::Empty) => self.ai.mcp_rx = Some((client, rx)),
                Err(mpsc::TryRecvError::Disconnected) => self.ai.mcp_notice.clear(),
            }
        }
        if self.ai.cli_rx.is_some() || self.ai.mcp_rx.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }

    pub fn ai_save_config(&self) {
        if let Some(root) = self.stage.root.as_deref() {
            let _ = self.ai.config.save(root);
        }
    }

    pub fn ai_is_inapp_ready(&self) -> bool {
        match self.ai.config.mode {
            AiEngineMode::Byok => {
                let Some(p) = self.ai.config.active_provider() else {
                    return false;
                };
                !p.selected_model.trim().is_empty()
                    && !self.ai.models_cache.models_for(&p.id).is_empty()
            }
            AiEngineMode::Cli => {
                let Some(c) = self.ai.config.active_cli() else {
                    return false;
                };
                self.ai
                    .cli_detections
                    .iter()
                    .any(|d| d.id == c.id && d.available)
            }
            AiEngineMode::Off | AiEngineMode::Mcp => false,
        }
    }

    /// Why `f` cannot send a request right now. None means it may run.
    /// Order: feature off, engine off or external only, engine not ready, no vision, token limit.
    pub fn ai_feature_blocker(&self, f: AiFeature) -> Option<String> {
        if !self.ai.config.features.is_on(f) {
            return Some(text::get("AI_FEATURE_OFF").to_string());
        }
        if matches!(self.ai.config.mode, AiEngineMode::Off | AiEngineMode::Mcp) {
            return Some(text::get("AI_INAPP_OFF").to_string());
        }
        if !self.ai_is_inapp_ready() {
            return Some(text::get("AI_TEST_FIRST").to_string());
        }
        if f.needs_vision() && !self.ai_selected_model_supports_vision() {
            return Some(text::get("AI_NO_VISION").to_string());
        }
        if self.ai.config.session_token_limit > 0
            && self.ai.tokens_used_session >= self.ai.config.session_token_limit
        {
            return Some(text::get("AI_TOKEN_LIMIT_REACHED").to_string());
        }
        None
    }

    /// True while an in-app AI request is running on the shared answer channel.
    pub fn ai_request_running(&self) -> bool {
        self.ai.plan_busy
            || self.ai.tutor_busy
            || self.ai.critique_busy
            || self.ai.explain_busy
            || self.ai.assist_busy
            || self.ai.test_busy
            || self.photo.free_ai_busy
    }

    /// Blocker plus the busy check. Every sender calls this before it changes any state.
    pub fn ai_feature_gate(&self, f: AiFeature) -> Option<String> {
        self.ai_feature_blocker(f).or_else(|| {
            self.ai_request_running().then(|| text::get("AI_BUSY").to_string())
        })
    }

    pub fn ai_selected_model_supports_vision(&self) -> bool {
        match self.ai.config.mode {
            AiEngineMode::Byok => {
                let Some(p) = self.ai.config.active_provider() else {
                    return false;
                };
                self.ai
                    .models_cache
                    .models_for(&p.id)
                    .iter()
                    .find(|m| m.id == p.selected_model)
                    .is_some_and(|m| m.supports_vision)
            }
            // The command-line path has no image input.
            _ => false,
        }
    }

    pub fn ai_log_activity(&mut self, tool: &str, summary: &str, status: &str, tokens: u64) {
        self.ai.tokens_used_session = self.ai.tokens_used_session.saturating_add(tokens);
        self.ai.activity_log.push(AiActivityEntry {
            time: current_hms(),
            tool: tool.to_string(),
            summary: summary.to_string(),
            status: status.to_string(),
            tokens,
        });
        if self.ai.activity_log.len() > 200 {
            let drain = self.ai.activity_log.len() - 200;
            self.ai.activity_log.drain(0..drain);
        }
    }

    pub fn set_ai_permission(&mut self, level: PermissionLevel) {
        let next = if !self.stage.settings.pro && level == PermissionLevel::AutoPro {
            PermissionLevel::Ask
        } else {
            level
        };
        self.ai_permission = next;
        if next == PermissionLevel::Off {
            self.mcp_bridge = None;
        } else if self.mcp_bridge.is_none() {
            if let Some(tp) = super::mcp_bridge::token_file_path(self.stage.root.as_deref()) {
                if let Ok(bridge) =
                    super::mcp_bridge::McpBridge::start(super::mcp_bridge::default_pipe_name(), tp)
                {
                    self.mcp_bridge = Some(bridge);
                }
            }
        }
    }

    pub fn poll_ai_background(&mut self, ctx: &egui::Context) {
        self.poll_ai_setup(ctx);
        let Some(rx) = self.ai.bg_rx.take() else {
            return;
        };
        let mut keep = true;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                BgTaskResult::ModelsFetched { provider_id, result } => {
                    self.ai.test_busy = false;
                    let en = text::english();
                    match result {
                        Ok(list) => {
                            let count = list.len();
                            if let Some(p) = self
                                .ai
                                .config
                                .providers
                                .iter_mut()
                                .find(|p| p.id == provider_id)
                            {
                                if !p.selected_model.is_empty()
                                    && !list.iter().any(|m| m.id == p.selected_model)
                                {
                                    p.selected_model.clear();
                                    self.ai.missing_model_notice =
                                        text::get("AI_MODEL_MISSING").to_string();
                                }
                                if p.selected_model.is_empty() {
                                    if let Some(first) = list.first() {
                                        p.selected_model = first.id.clone();
                                    }
                                }
                            }
                            self.ai.models_cache.providers.insert(
                                provider_id,
                                CachedProviderModels {
                                    fetched_at_unix: now_unix_secs(),
                                    models: list,
                                },
                            );
                            if let Some(root) = self.stage.root.as_deref() {
                                let _ = self.ai.models_cache.save(root);
                            }
                            self.ai_save_config();
                            self.ai.test_status = if en {
                                format!("Connected · {count} models loaded")
                            } else {
                                format!("Tersambung · {count} model dimuat")
                            };
                        }
                        Err(err) => {
                            self.ai.test_status = err;
                        }
                    }
                    keep = false;
                }
                BgTaskResult::PlanReady(res) => {
                    self.ai.plan_busy = false;
                    match res {
                        Ok((plan, tokens)) => {
                            self.ai_log_activity("plan", &plan.summary, "OK", tokens);
                            self.ai.plan_pending = Some(plan);
                            self.ai.plan_error.clear();
                        }
                        Err(e) => {
                            self.ai.plan_error = e;
                        }
                    }
                    keep = false;
                }
                BgTaskResult::TutorReady(res) => {
                    self.ai.tutor_busy = false;
                    match res {
                        Ok((ans, tokens)) => {
                            self.ai_log_activity("tutor", &self.ai.tutor_query.clone(), "OK", tokens);
                            self.ai.tutor_answer = ans;
                        }
                        Err(e) => {
                            self.ai.tutor_answer = e;
                        }
                    }
                    keep = false;
                }
                BgTaskResult::CritiqueReady(res) => {
                    self.ai.critique_busy = false;
                    match res {
                        Ok((summary, items, tokens)) => {
                            self.ai_log_activity("critique_spacing", &self.spacing.text.clone(), "OK", tokens);
                            self.ai.critique_text = summary;
                            self.ai.critique_items = items;
                        }
                        Err(e) => {
                            self.ai.critique_text = e;
                        }
                    }
                    keep = false;
                }
                BgTaskResult::AssistReady { draft_id, kind, result } => {
                    self.assist_receive(draft_id, kind, result);
                    keep = false;
                }
                BgTaskResult::P2Ready { draft_id, release, result } => {
                    if release {
                        self.p2_release_receive(draft_id, result);
                    } else {
                        self.p2_style_receive(draft_id, result);
                    }
                    keep = false;
                }
                BgTaskResult::ExplainReady(res) => {
                    self.ai.explain_busy = false;
                    match res {
                        Ok((ans, tokens)) => {
                            self.ai_log_activity("explain_finding", &self.active_name.clone(), "OK", tokens);
                            self.ai.explain_answer = ans;
                        }
                        Err(e) => {
                            self.ai.explain_answer = e;
                        }
                    }
                    keep = false;
                }
            }
            ctx.request_repaint();
        }
        if keep {
            self.ai.bg_rx = Some(rx);
            // Without this the answer stays hidden until the next mouse move or key press.
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }

    fn spawn_fetch_models(&mut self, provider: UserProvider, api_key: String) {
        let (tx, rx) = mpsc::channel();
        self.ai.bg_rx = Some(rx);
        self.ai.test_busy = true;
        self.ai.missing_model_notice.clear();
        let en = text::english();
        std::thread::spawn(move || {
            let res = fetch_models(&provider, &api_key).map_err(|e| e.localized(en));
            let _ = tx.send(BgTaskResult::ModelsFetched {
                provider_id: provider.id,
                result: res,
            });
        });
    }

    pub fn ai_settings_ui(&mut self, ui: &mut egui::Ui) {
        let en = text::english();
        // Auto-refresh models if cache > 24h when opening AI settings
        if !self.ai.stale_checked && !self.ai.test_busy {
            self.ai.stale_checked = true;
            if let Some(p) = self.ai.config.active_provider().cloned() {
                if self.ai.models_cache.is_stale(&p.id, now_unix_secs()) {
                    if let Ok(Some(key)) = keyring_store::load_api_key(&p.id) {
                        self.spawn_fetch_models(p, key);
                    }
                }
            }
        }

        ui.strong(text::get("AI_EXTERNAL"));
        let mut perm = self.ai_permission;
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut perm, PermissionLevel::Off, text::get("AI_PERM_OFF"));
            ui.radio_value(&mut perm, PermissionLevel::ReadOnly, text::get("AI_PERM_READ"));
            ui.radio_value(&mut perm, PermissionLevel::Ask, text::get("AI_PERM_ASK"));
            if self.stage.settings.pro {
                ui.radio_value(&mut perm, PermissionLevel::AutoPro, text::get("AI_PERM_AUTO"));
            }
        });
        if perm != self.ai_permission {
            self.set_ai_permission(perm);
        }
        ui.small(if self.mcp_bridge.is_some() {
            text::get("AI_MCP_STATUS_ON")
        } else {
            text::get("AI_MCP_STATUS_OFF")
        });

        ui.label(text::get("AI_MCP_INSTALL_HELP"));
        ui.horizontal_wrapped(|ui| {
            for client in McpClient::ALL {
                let label = text::get("AI_MCP_INSTALL").replace("{app}", client.name());
                let button = egui::Button::new(format!("{} {label}", ico::PLUGS_CONNECTED));
                if ui.add_enabled(self.ai.mcp_rx.is_none(), button).clicked() {
                    self.start_mcp_install(client);
                }
            }
        });
        if !self.ai.mcp_notice.is_empty() {
            ui.label(&self.ai.mcp_notice);
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(format!("{} {}", ico::COPY, text::get("AI_CONFIG_CLAUDE"))).clicked() {
                ui.ctx().copy_text(claude_desktop_config_snippet());
                self.ai.copied_notice = Some(text::get("COPIED").to_string());
            }
            if ui.button(format!("{} {}", ico::COPY, text::get("AI_CONFIG_CODEX"))).clicked() {
                ui.ctx().copy_text(codex_config_snippet());
                self.ai.copied_notice = Some(text::get("COPIED").to_string());
            }
            if let Some(msg) = &self.ai.copied_notice {
                ui.small(msg);
            }
        });
        ui.monospace(aksera_mcp_exe_path());

        ui.separator();
        ui.strong(text::get("AI_ENGINE"));
        ui.small(text::get("AI_ENGINE_HELP"));
        let mut mode = self.ai.config.mode;
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut mode, AiEngineMode::Off, text::get("AI_MODE_OFF"));
            ui.radio_value(&mut mode, AiEngineMode::Byok, text::get("AI_MODE_BYOK"));
            ui.radio_value(&mut mode, AiEngineMode::Cli, text::get("AI_MODE_CLI"));
            ui.radio_value(&mut mode, AiEngineMode::Mcp, text::get("AI_MODE_MCP"));
        });
        if mode != self.ai.config.mode {
            self.ai.config.mode = mode;
            self.ai_save_config();
        }
        ui.small(text::get(match self.ai.config.mode {
            AiEngineMode::Off => "AI_MODE_OFF_HELP",
            AiEngineMode::Byok => "AI_MODE_BYOK_HELP",
            AiEngineMode::Cli => "AI_MODE_CLI_HELP",
            AiEngineMode::Mcp => "AI_MODE_MCP_HELP",
        }));

        ui.horizontal(|ui| {
            ui.label(text::get("AI_TOKEN_LIMIT"));
            let mut lim = self.ai.config.session_token_limit;
            if ui
                .add(
                    egui::DragValue::new(&mut lim)
                        .range(0..=10_000_000)
                        .speed(500)
                        .custom_formatter(|n, _| token_limit_text(n as u64)),
                )
                .changed()
            {
                self.ai.config.session_token_limit = lim;
                self.ai_save_config();
            }
            ui.small(format!(
                "{}: {}",
                text::get("AI_TOKENS_USED"),
                self.ai.tokens_used_session
            ));
        });

        if self.ai.config.mode == AiEngineMode::Byok {
            ui.separator();
            ui.horizontal(|ui| {
                let add_btn = ui.button(format!("{} {}", ico::PLUS, text::get("AI_ADD_PROVIDER")));
                if add_btn.clicked() {
                    self.ai.add_provider_open = true;
                    self.ai.edit_provider_idx = None;
                    self.ai.form_name.clear();
                    self.ai.form_format = ApiFormat::OpenAi;
                    self.ai.form_base_url.clear();
                    self.ai.form_key.clear();
                }
                if !self.ai.presets.providers.is_empty() {
                    egui::ComboBox::from_id_salt("ai-preset-fill")
                        .selected_text(text::get("AI_PRESET_FILL"))
                        .show_ui(ui, |ui| {
                            for (i, pr) in self.ai.presets.providers.clone().into_iter().enumerate() {
                                if ui.button(&pr.name).clicked() {
                                    self.ai.form_preset_idx = i;
                                    self.ai.add_provider_open = true;
                                    self.ai.edit_provider_idx = None;
                                    self.ai.form_name = pr.name;
                                    self.ai.form_format = pr.api_format;
                                    self.ai.form_base_url = pr.base_url;
                                    self.ai.form_key.clear();
                                }
                            }
                        });
                }
            });

            if self.ai.add_provider_open {
                self.card(ui).show(ui, |ui| {
                    ui.strong(if self.ai.edit_provider_idx.is_some() {
                        text::get("AI_EDIT_PROVIDER")
                    } else {
                        text::get("AI_ADD_PROVIDER")
                    });
                    ui.horizontal(|ui| {
                        ui.label(text::get("AI_PROVIDER_NAME"));
                        ui.text_edit_singleline(&mut self.ai.form_name);
                    });
                    ui.horizontal(|ui| {
                        ui.label(text::get("AI_API_FORMAT"));
                        egui::ComboBox::from_id_salt("ai-api-format")
                            .selected_text(self.ai.form_format.label(en))
                            .show_ui(ui, |ui| {
                                for f in [ApiFormat::Anthropic, ApiFormat::OpenAi, ApiFormat::Gemini] {
                                    ui.selectable_value(&mut self.ai.form_format, f, f.label(en));
                                }
                            });
                    });
                    ui.horizontal(|ui| {
                        ui.label(text::get("AI_BASE_URL"));
                        ui.text_edit_singleline(&mut self.ai.form_base_url);
                    });
                    ui.horizontal(|ui| {
                        ui.label(text::get("AI_API_KEY"));
                        ui.add(egui::TextEdit::singleline(&mut self.ai.form_key).password(true));
                    });
                    ui.horizontal(|ui| {
                        let can_save = !self.ai.form_name.trim().is_empty()
                            && !self.ai.form_base_url.trim().is_empty();
                        if ui.add_enabled(can_save, egui::Button::new(text::SAVE())).clicked() {
                            let id = if let Some(idx) = self.ai.edit_provider_idx {
                                if let Some(p) = self.ai.config.providers.get_mut(idx) {
                                    p.name = self.ai.form_name.trim().to_string();
                                    p.api_format = self.ai.form_format;
                                    p.base_url = self.ai.form_base_url.trim().to_string();
                                    p.id.clone()
                                } else {
                                    format!("prov-{}", now_unix_secs())
                                }
                            } else {
                                let slug: String = self
                                    .ai
                                    .form_name
                                    .trim()
                                    .to_lowercase()
                                    .chars()
                                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                                    .collect();
                                let id = format!("{slug}-{}", now_unix_secs() % 100_000);
                                self.ai.config.providers.push(UserProvider {
                                    id: id.clone(),
                                    name: self.ai.form_name.trim().to_string(),
                                    api_format: self.ai.form_format,
                                    base_url: self.ai.form_base_url.trim().to_string(),
                                    selected_model: String::new(),
                                });
                                self.ai.config.active_provider_id = id.clone();
                                id
                            };
                            if !self.ai.form_key.trim().is_empty() {
                                let _ = keyring_store::save_api_key(&id, self.ai.form_key.trim());
                            }
                            self.ai.form_key.clear();
                            self.ai.add_provider_open = false;
                            self.ai_save_config();
                        }
                        if ui.button(text::CANCEL()).clicked() {
                            self.ai.form_key.clear();
                            self.ai.add_provider_open = false;
                        }
                    });
                });
            }

            let mut delete_idx = None;
            let mut duplicate_idx = None;
            let mut edit_idx = None;
            let providers_snapshot = self.ai.config.providers.clone();
            for (idx, p) in providers_snapshot.iter().enumerate() {
                let is_active = self.ai.config.active_provider_id == p.id
                    || (self.ai.config.active_provider_id.is_empty() && idx == 0);
                ui.horizontal(|ui| {
                    if ui.selectable_label(is_active, format!("{} ({})", p.name, p.api_format.label(en))).clicked() {
                        self.ai.config.active_provider_id = p.id.clone();
                        self.ai_save_config();
                    }
                    if ui.button(ico::PENCIL_SIMPLE).on_hover_text(text::get("AI_EDIT_PROVIDER")).clicked() {
                        edit_idx = Some(idx);
                    }
                    if ui.button(ico::COPY).on_hover_text(text::get("AI_DUPLICATE")).clicked() {
                        duplicate_idx = Some(idx);
                    }
                    if ui.button(ico::TRASH).on_hover_text(text::get("AI_DELETE_PROVIDER")).clicked() {
                        delete_idx = Some(idx);
                    }
                });
            }
            if let Some(idx) = edit_idx {
                if let Some(p) = self.ai.config.providers.get(idx).cloned() {
                    self.ai.edit_provider_idx = Some(idx);
                    self.ai.form_name = p.name;
                    self.ai.form_format = p.api_format;
                    self.ai.form_base_url = p.base_url;
                    self.ai.form_key.clear();
                    self.ai.add_provider_open = true;
                }
            }
            if let Some(idx) = duplicate_idx {
                if let Some(p) = self.ai.config.providers.get(idx).cloned() {
                    let mut copy = p;
                    copy.id = format!("{}-copy-{}", copy.id, now_unix_secs() % 10000);
                    copy.name = format!("{} (2)", copy.name);
                    self.ai.config.providers.push(copy);
                    self.ai_save_config();
                }
            }
            if let Some(idx) = delete_idx {
                let removed = self.ai.config.providers.remove(idx);
                let _ = keyring_store::delete_api_key(&removed.id);
                if self.ai.config.active_provider_id == removed.id {
                    self.ai.config.active_provider_id = self
                        .ai
                        .config
                        .providers
                        .first()
                        .map(|p| p.id.clone())
                        .unwrap_or_default();
                }
                self.ai_save_config();
            }

            if let Some(active) = self.ai.config.active_provider().cloned() {
                ui.separator();
                let has_key = keyring_store::has_api_key(&active.id);
                ui.horizontal(|ui| {
                    ui.small(if has_key {
                        text::get("AI_KEY_SAVED")
                    } else {
                        text::get("AI_KEY_MISSING")
                    });
                    if has_key && ui.button(text::get("AI_DELETE_KEY")).clicked() {
                        let _ = keyring_store::delete_api_key(&active.id);
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.ai.test_busy, egui::Button::new(text::get("AI_TEST_CONNECTION")))
                        .clicked()
                    {
                        let key = keyring_store::load_api_key(&active.id).ok().flatten().unwrap_or_default();
                        self.spawn_fetch_models(active.clone(), key);
                    }
                    let reload_btn = ui
                        .add_enabled(!self.ai.test_busy, egui::Button::new(ico::ARROWS_CLOCKWISE))
                        .on_hover_text(text::get("AI_RELOAD_MODELS"));
                    reload_btn.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !self.ai.test_busy, text::get("AI_RELOAD_MODELS")));
                    if reload_btn.clicked() {
                        let key = keyring_store::load_api_key(&active.id).ok().flatten().unwrap_or_default();
                        self.spawn_fetch_models(active.clone(), key);
                    }
                });
                if !self.ai.test_status.is_empty() {
                    ui.small(&self.ai.test_status);
                }
                if !self.ai.missing_model_notice.is_empty() {
                    ui.colored_label(Color32::from_rgb(200, 130, 30), &self.ai.missing_model_notice);
                }

                let models = self.ai.models_cache.models_for(&active.id).to_vec();
                if models.is_empty() {
                    ui.label(text::get("AI_TEST_FIRST"));
                } else {
                    ui.horizontal(|ui| {
                        ui.label(text::get("AI_MODEL"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.ai.model_search)
                                .desired_width(140.0)
                                .hint_text(text::get("AI_SEARCH_MODEL")),
                        );
                    });
                    let q = self.ai.model_search.to_lowercase();
                    let sel_text = if active.selected_model.is_empty() {
                        text::get("AI_TEST_FIRST").to_string()
                    } else {
                        active.selected_model.clone()
                    };
                    egui::ComboBox::from_id_salt("ai-model-select")
                        .selected_text(sel_text)
                        .width(ui.available_width().min(320.0))
                        .show_ui(ui, |ui| {
                            for m in models.iter().filter(|m| {
                                q.is_empty()
                                    || m.id.to_lowercase().contains(&q)
                                    || m.display_name.to_lowercase().contains(&q)
                            }) {
                                let label = if m.supports_vision {
                                    format!("{} {} ({})", ico::EYE, m.display_name, m.id)
                                } else {
                                    format!("{} ({})", m.display_name, m.id)
                                };
                                if ui
                                    .selectable_label(active.selected_model == m.id, label)
                                    .clicked()
                                {
                                    if let Some(p) = self.ai.config.active_provider_mut() {
                                        p.selected_model = m.id.clone();
                                    }
                                    self.ai_save_config();
                                }
                            }
                        });
                }
            }
        } else if self.ai.config.mode == AiEngineMode::Cli {
            if !self.ai.cli_checked && self.ai.cli_detections.is_empty() {
                self.start_cli_detection();
            }
            ui.separator();
            ui.horizontal(|ui| {
                let idle = self.ai.cli_rx.is_none();
                if ui.add_enabled(idle, egui::Button::new(text::get("AI_DETECT_CLI"))).clicked() {
                    self.start_cli_detection();
                }
                if ui.button(format!("{} {}", ico::PLUS, text::get("AI_ADD_CLI"))).clicked() {
                    self.ai.add_cli_open = !self.ai.add_cli_open;
                }
            });
            if self.ai.add_cli_open {
                self.card(ui).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(text::get("AI_PROVIDER_NAME"));
                        ui.text_edit_singleline(&mut self.ai.cli_name);
                    });
                    ui.horizontal(|ui| {
                        ui.label(text::get("AI_CLI_COMMAND"));
                        ui.text_edit_singleline(&mut self.ai.cli_command);
                    });
                    ui.horizontal(|ui| {
                        ui.label(text::get("AI_CLI_ARGS"));
                        ui.text_edit_singleline(&mut self.ai.cli_prompt_args);
                    });
                    if ui.button(text::SAVE()).clicked() && !self.ai.cli_command.trim().is_empty() {
                        let cmd = self.ai.cli_command.trim().to_string();
                        let name = if self.ai.cli_name.trim().is_empty() {
                            cmd.clone()
                        } else {
                            self.ai.cli_name.trim().to_string()
                        };
                        let args: Vec<String> = self
                            .ai
                            .cli_prompt_args
                            .split_whitespace()
                            .map(str::to_string)
                            .collect();
                        let id = format!("cli-{}", now_unix_secs() % 100_000);
                        self.ai.config.clis.push(UserCli {
                            id: id.clone(),
                            name,
                            command: cmd,
                            version_args: vec!["--version".into()],
                            prompt_args: args,
                            prompt_stdin: false,
                            image_input: Default::default(),
                        });
                        self.ai.config.active_cli_id = id;
                        self.start_cli_detection();
                        self.ai.add_cli_open = false;
                        self.ai_save_config();
                    }
                });
            }
            if self.ai.cli_rx.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(text::get("AI_CLI_CHECKING"));
                });
            } else if !self.ai.cli_detections.iter().any(|d| d.available) {
                ui.label(text::get("AI_CLI_NONE"));
            }
            let active = self.ai.config.active_cli().map(|c| c.id.clone()).unwrap_or_default();
            for det in &self.ai.cli_detections {
                let is_sel = active == det.id;
                let status = if det.available {
                    format!(
                        "{} {}",
                        text::get("AI_CLI_FOUND"),
                        det.version.as_deref().unwrap_or("")
                    )
                } else {
                    text::get("AI_CLI_NOT_FOUND").to_string()
                };
                if ui
                    .selectable_label(is_sel, format!("{} ({}) — {}", det.name, det.command, status))
                    .clicked()
                {
                    self.ai.config.active_cli_id = det.id.clone();
                    self.ai_save_config();
                }
            }
        }
        self.ai_features_ui(ui);
    }

    fn ai_features_ui(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.strong(text::get("AI_FEATURES"));
        let status = match self.ai.config.mode {
            AiEngineMode::Off => Some("AI_FEATURES_STATUS_OFF"),
            AiEngineMode::Mcp => Some("AI_FEATURES_STATUS_MCP"),
            _ if !self.ai_is_inapp_ready() => Some("AI_FEATURES_STATUS_NOT_READY"),
            _ => None,
        };
        if let Some(key) = status {
            ui.small(text::get(key));
        }
        for (f, name, desc, usage) in [
            (AiFeature::Plan, "AI_FEAT_PLAN_NAME", "AI_FEAT_PLAN_DESC", "AI_FEAT_PLAN_USE"),
            (AiFeature::Tutor, "AI_FEAT_TUTOR_NAME", "AI_FEAT_TUTOR_DESC", "AI_FEAT_TUTOR_USE"),
            (AiFeature::SpacingFeedback, "AI_FEAT_SPACING_NAME", "AI_FEAT_SPACING_DESC", "AI_FEAT_SPACING_USE"),
            (AiFeature::ExplainFinding, "AI_FEAT_EXPLAIN_NAME", "AI_FEAT_EXPLAIN_DESC", "AI_FEAT_EXPLAIN_USE"),
            (AiFeature::PhotoGuess, "AI_FEAT_PHOTO_NAME", "AI_FEAT_PHOTO_DESC", "AI_FEAT_PHOTO_USE"),
            (AiFeature::Consistency, "AI_FEAT_CONSIST_NAME", "AI_FEAT_CONSIST_DESC", "AI_FEAT_CONSIST_USE"),
            (AiFeature::Kerning, "AI_FEAT_KERN_NAME", "AI_FEAT_KERN_DESC", "AI_FEAT_KERN_USE"),
            (AiFeature::StyleSentence, "AI_FEAT_STYLE_NAME", "AI_FEAT_STYLE_DESC", "AI_FEAT_STYLE_USE"),
            (AiFeature::ReleasePackage, "AI_FEAT_RELEASE_NAME", "AI_FEAT_RELEASE_DESC", "AI_FEAT_RELEASE_USE"),
        ] {
            ui.add_space(4.0);
            let mut on = self.ai.config.features.is_on(f);
            if ui.checkbox(&mut on, text::get(name)).changed() {
                self.ai.config.features.set(f, on);
                self.ai_save_config();
            }
            ui.label(egui::RichText::new(text::get(desc)).weak());
            ui.label(egui::RichText::new(text::get(usage)).weak().small());
        }
    }

    pub fn ai_permission_ui(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.ai.pending_permission.take() else {
            return;
        };
        let mut decision: Option<bool> = None;
        egui::Window::new(text::get("AI_PERMISSION_TITLE"))
            .title_bar(false)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(440.0)
            .show(ctx, |ui| {
                if preferences::dialog_header(ui, text::get("AI_PERMISSION_TITLE")) {
                    decision = Some(false);
                }
                ui.strong(format!("{}: {}", text::get("AI_WANTS_TO"), pending.summary));
                ui.add_space(4.0);
                ui.columns(2, |cols| {
                    cols[0].strong(text::get("AI_BEFORE"));
                    cols[0].monospace(&pending.before_preview);
                    cols[1].strong(text::get("AI_AFTER"));
                    cols[1].monospace(&pending.after_preview);
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(text::get("AI_ALLOW")).clicked() {
                        decision = Some(true);
                    }
                    if ui.button(text::get("AI_DENY")).clicked() {
                        decision = Some(false);
                    }
                });
            });

        match decision {
            Some(true) => {
                let summary = pending.summary.clone();
                let tool = pending.tool.clone();
                match pending.origin {
                    PendingOrigin::Mcp(reply) => {
                        let policy = ExecutionPolicy {
                            permission: PermissionLevel::AutoPro,
                            pro: self.stage.settings.pro,
                            ui_blocked: false,
                            tokens_used: self.ai.tokens_used_session,
                            token_limit: self.ai.config.session_token_limit,
                        };
                        let res = execute_tool(self, &policy, &tool, pending.arguments)
                            .map(|o| (o.result, o.summary))
                            .map_err(|e| e.message);
                        let st = if res.is_ok() { text::get("AI_ALLOW") } else { "Error" };
                        self.ai_log_activity(&tool, &summary, st, 0);
                        let _ = reply.send(res);
                    }
                    PendingOrigin::InAppPlan(steps) => {
                        self.execute_plan_steps(&steps);
                        self.ai_log_activity(&tool, &summary, text::get("AI_ALLOW"), 0);
                    }
                }
            }
            Some(false) => {
                self.ai_log_activity(&pending.tool, &pending.summary, text::get("AI_DENY"), 0);
                if let PendingOrigin::Mcp(reply) = pending.origin {
                    let _ = reply.send(Err("Denied by user.".to_string()));
                }
            }
            None => {
                self.ai.pending_permission = Some(pending);
            }
        }
    }

    pub fn ai_activity_ui(&mut self, ctx: &egui::Context) {
        if !self.ai.activity_panel_open {
            return;
        }
        let mut open = true;
        egui::Window::new(text::get("AI_ACTIVITY"))
            .title_bar(false)
            .collapsible(false)
            .default_width(520.0)
            .show(ctx, |ui| {
                if preferences::dialog_header(ui, text::get("AI_ACTIVITY")) {
                    open = false;
                }
                ui.small(format!(
                    "{}: {} / {}",
                    text::get("AI_TOKENS_USED"),
                    self.ai.tokens_used_session,
                    token_limit_text(self.ai.config.session_token_limit)
                ));
                ui.separator();
                if self.ai.activity_log.is_empty() {
                    ui.label(text::get("AI_NO_ACTIVITY"));
                } else {
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        egui::Grid::new("ai-activity-grid").striped(true).show(ui, |ui| {
                            ui.strong(text::get("AI_TIME"));
                            ui.strong(text::get("AI_TOOL"));
                            ui.strong(text::get("AI_SUMMARY"));
                            ui.strong(text::get("AI_STATUS"));
                            ui.strong(text::get("AI_TOKENS"));
                            ui.end_row();
                            for row in self.ai.activity_log.iter().rev() {
                                ui.monospace(&row.time);
                                ui.label(localized_tool_label(&row.tool, text::english()));
                                ui.label(&row.summary);
                                ui.label(&row.status);
                                ui.monospace(row.tokens.to_string());
                                ui.end_row();
                            }
                        });
                    });
                }
            });
        if !open {
            self.ai.activity_panel_open = false;
        }
    }

    pub fn execute_plan_steps(&mut self, steps: &[font_editor_agent::providers::PlannedStep]) {
        let before = self.begin_ai_undo();
        let policy = ExecutionPolicy {
            permission: PermissionLevel::AutoPro,
            pro: self.stage.settings.pro,
            ui_blocked: false,
            tokens_used: self.ai.tokens_used_session,
            token_limit: self.ai.config.session_token_limit,
        };
        let mut applied = 0usize;
        for step in steps {
            if let Ok(out) = execute_tool(self, &policy, &step.tool, step.arguments.clone()) {
                if out.changed {
                    applied += 1;
                }
            }
        }
        let steps_txt = count_label("AI_COUNT_STEPS", applied, text::english());
        let label = format!("AI: {steps_txt}");
        self.commit_ai_undo(before, &label);
    }

    pub fn request_plan_from_query(&mut self, prompt: String) {
        if let Some(reason) = self.ai_feature_gate(AiFeature::Plan) {
            self.ai.plan_error = reason;
            return;
        }
        let meta = self.font_meta();
        let names = self.document.names();
        let sys = build_plan_system_prompt(&meta, &names);
        let mode = self.ai.config.mode;
        let provider = self.ai.config.active_provider().cloned();
        let cli = self.ai.config.active_cli().cloned();
        let en = text::english();

        let (tx, rx) = mpsc::channel();
        self.ai.bg_rx = Some(rx);
        self.ai.plan_busy = true;
        self.ai.plan_error.clear();
        self.ai.plan_pending = None;

        std::thread::spawn(move || {
            let res = match mode {
                AiEngineMode::Byok => {
                    let Some(p) = provider else {
                        let _ = tx.send(BgTaskResult::PlanReady(Err("No provider".into())));
                        return;
                    };
                    let key = keyring_store::load_api_key(&p.id).ok().flatten().unwrap_or_default();
                    match send_byok_prompt(&p, &key, &sys, &prompt, None) {
                        Ok(reply) => parse_ai_plan(&reply.text).map(|pl| (pl, reply.tokens_used)),
                        Err(e) => Err(e.localized(en)),
                    }
                }
                AiEngineMode::Cli => {
                    let Some(c) = cli else {
                        let _ = tx.send(BgTaskResult::PlanReady(Err("No CLI".into())));
                        return;
                    };
                    let combined = format!("{sys}\n\nUser request: {prompt}");
                    match run_cli_prompt(&c, &combined) {
                        Ok((txt, tok)) => parse_ai_plan(&txt).map(|pl| (pl, tok)),
                        Err(e) => Err(e),
                    }
                }
                _ => Err(text::in_language("AI_INAPP_OFF", en).to_string()),
            };
            let _ = tx.send(BgTaskResult::PlanReady(res));
        });
    }

    pub fn ai_tutor_ui(&mut self, ctx: &egui::Context) {
        if !self.ai.tutor_open {
            return;
        }
        let mut open = true;
        egui::Window::new(text::get("AI_TUTOR_TITLE"))
            .title_bar(false)
            .collapsible(false)
            .default_width(440.0)
            .show(ctx, |ui| {
                if preferences::dialog_header(ui, text::get("AI_TUTOR_TITLE")) {
                    open = false;
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.ai.tutor_query)
                        .desired_width(f32::INFINITY)
                        .hint_text(text::get("AI_TUTOR_HINT")),
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.ai.tutor_busy, egui::Button::new(text::get("AI_ASK_BTN")))
                        .clicked()
                    {
                        self.run_tutor_query();
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    ui.label(&self.ai.tutor_answer);
                });
            });
        if !open {
            self.ai.tutor_open = false;
        }
    }

    pub fn run_tutor_query(&mut self) {
        let q = self.ai.tutor_query.trim().to_string();
        if q.is_empty() {
            return;
        }
        let tutor_blocker = self.ai_feature_blocker(AiFeature::Tutor);
        let use_lessons = !self.ai.config.features.is_on(AiFeature::Tutor) || !self.ai_is_inapp_ready();
        if use_lessons {
            // Offline fallback: search built-in lessons & UI glossary
            let ql = q.to_lowercase();
            let mut hits = Vec::new();
            for (tk, bk) in [
                ("LESSON_SPACE_1_T", "LESSON_SPACE_1_B"),
                ("LESSON_SPACE_2_T", "LESSON_SPACE_2_B"),
                ("LESSON_SPACE_3_T", "LESSON_SPACE_3_B"),
                ("LESSON_SPACE_4_T", "LESSON_SPACE_4_B"),
                ("LESSON_CHECK_1_T", "LESSON_CHECK_1_B"),
                ("LESSON_CHECK_2_T", "LESSON_CHECK_2_B"),
                ("LESSON_STYLE_1_T", "LESSON_STYLE_1_B"),
                ("LESSON_STYLE_2_T", "LESSON_STYLE_2_B"),
                ("LESSON_HANDWRITING_T", "LESSON_HANDWRITING_B"),
            ] {
                let t = text::get(tk);
                let b = text::get(bk);
                if t.to_lowercase().contains(&ql) || b.to_lowercase().contains(&ql) {
                    hits.push(format!("{t}: {b}"));
                }
            }
            self.ai.tutor_answer = if hits.is_empty() {
                if text::english() {
                    "No matching built-in lesson found. Connect an AI engine in Settings > AI for open questions.".to_string()
                } else {
                    "Tidak ada pelajaran bawaan yang cocok. Sambungkan mesin AI di Pengaturan › AI untuk tanya jawab bebas.".to_string()
                }
            } else {
                hits.join("\n\n")
            };
            return;
        }
        if let Some(reason) = tutor_blocker.or_else(|| self.ai_request_running().then(|| text::get("AI_BUSY").to_string())) {
            self.ai.tutor_answer = reason;
            return;
        }

        let ctx_info = format!(
            "Active glyph: {}, findings: {}. Question: {}",
            self.active_name,
            self.scope_findings().len(),
            q
        );
        let mode = self.ai.config.mode;
        let provider = self.ai.config.active_provider().cloned();
        let cli = self.ai.config.active_cli().cloned();
        let en = text::english();
        let (tx, rx) = mpsc::channel();
        self.ai.bg_rx = Some(rx);
        self.ai.tutor_busy = true;
        std::thread::spawn(move || {
            let sys = "You are a concise typography tutor inside Aksera font editor.";
            let res = match mode {
                AiEngineMode::Byok => {
                    let Some(p) = provider else {
                        let _ = tx.send(BgTaskResult::TutorReady(Err("No provider".into())));
                        return;
                    };
                    let key = keyring_store::load_api_key(&p.id).ok().flatten().unwrap_or_default();
                    send_byok_prompt(&p, &key, sys, &ctx_info, None)
                        .map(|r| (r.text, r.tokens_used))
                        .map_err(|e| e.localized(en))
                }
                AiEngineMode::Cli => {
                    let Some(c) = cli else {
                        let _ = tx.send(BgTaskResult::TutorReady(Err("No CLI".into())));
                        return;
                    };
                    run_cli_prompt(&c, &format!("{sys}\n{ctx_info}"))
                }
                _ => Err("AI off".into()),
            };
            let _ = tx.send(BgTaskResult::TutorReady(res));
        });
    }

    pub fn request_spacing_critique(&mut self) {
        if let Some(reason) = self.ai_feature_gate(AiFeature::SpacingFeedback) {
            self.ai.critique_open = true;
            self.ai.critique_text = reason;
            return;
        }
        self.ai.critique_open = true;
        let policy = ExecutionPolicy {
            permission: PermissionLevel::ReadOnly,
            pro: self.stage.settings.pro,
            ui_blocked: false,
            tokens_used: self.ai.tokens_used_session,
            token_limit: self.ai.config.session_token_limit,
        };
        let render_args = serde_json::json!({ "text": self.spacing.text, "px": 120 });
        let png_b64 = match execute_tool(
            self,
            &policy,
            "render_text",
            render_args,
        ) {
            Ok(out) => out
                .result
                .get("png_base64")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            Err(e) => {
                self.ai.critique_text = e.message;
                return;
            }
        };

        let mode = self.ai.config.mode;
        let provider = self.ai.config.active_provider().cloned();
        let cli = self.ai.config.active_cli().cloned();
        let en = text::english();
        let txt = self.spacing.text.clone();
        let (tx, rx) = mpsc::channel();
        self.ai.bg_rx = Some(rx);
        self.ai.critique_busy = true;
        self.ai.critique_items.clear();

        std::thread::spawn(move || {
            let sys = "You are a type designer reviewing spacing. Give concise feedback.";
            let prompt = format!("Review spacing for sample text '{txt}'.");
            let res = match mode {
                AiEngineMode::Byok => {
                    let Some(p) = provider else {
                        let _ = tx.send(BgTaskResult::CritiqueReady(Err("No provider".into())));
                        return;
                    };
                    let key = keyring_store::load_api_key(&p.id).ok().flatten().unwrap_or_default();
                    send_byok_prompt(&p, &key, sys, &prompt, Some(&png_b64))
                        .map(|r| (r.text, Vec::new(), r.tokens_used))
                        .map_err(|e| e.localized(en))
                }
                AiEngineMode::Cli => {
                    let Some(c) = cli else {
                        let _ = tx.send(BgTaskResult::CritiqueReady(Err("No CLI".into())));
                        return;
                    };
                    run_cli_prompt(&c, &format!("{sys}\n{prompt}"))
                        .map(|(t, tok)| (t, Vec::new(), tok))
                }
                _ => Err("AI off".into()),
            };
            let _ = tx.send(BgTaskResult::CritiqueReady(res));
        });
    }

    pub fn request_explain_finding(&mut self, glyph_name: &str, code: &str, count: usize, detail: &str) {
        if let Some(reason) = self.ai_feature_gate(AiFeature::ExplainFinding) {
            self.ai.explain_answer = reason;
            return;
        }
        self.ai.explain_notice_shown = true;
        let g = self.get_named_glyph_model(glyph_name).unwrap_or_default();
        let (left, right) = g.bearings();
        let glyph_data = format!(
            "glyph={glyph_name}, width={:.0}, left={left:.0}, right={right:.0}, contours={}, nodes={}",
            g.width,
            g.contours.len(),
            g.node_count()
        );
        let png_b64 = if self.ai_selected_model_supports_vision() {
            let policy = ExecutionPolicy {
                permission: PermissionLevel::ReadOnly,
                pro: self.stage.settings.pro,
                ui_blocked: false,
                tokens_used: self.ai.tokens_used_session,
                token_limit: self.ai.config.session_token_limit,
            };
            execute_tool(self, &policy, "render_glyph", serde_json::json!({"name": glyph_name, "size": 256}))
                .ok()
                .and_then(|o| o.result.get("png_base64").and_then(Value::as_str).map(String::from))
        } else {
            None
        };
        let mode = self.ai.config.mode;
        let provider = self.ai.config.active_provider().cloned();
        let cli = self.ai.config.active_cli().cloned();
        let en = text::english();
        let prompt = explain_prompt(en, code, count, &glyph_data, detail);
        let (tx, rx) = mpsc::channel();
        self.ai.bg_rx = Some(rx);
        self.ai.explain_busy = true;
        self.ai.explain_answer.clear();

        std::thread::spawn(move || {
            let sys = "You are a concise typography quality assistant inside Aksera font editor.";
            let res = match mode {
                AiEngineMode::Byok => {
                    let Some(p) = provider else {
                        let _ = tx.send(BgTaskResult::ExplainReady(Err("No provider".into())));
                        return;
                    };
                    let key = keyring_store::load_api_key(&p.id).ok().flatten().unwrap_or_default();
                    send_byok_prompt(&p, &key, sys, &prompt, png_b64.as_deref())
                        .map(|r| (r.text, r.tokens_used))
                        .map_err(|e| e.localized(en))
                }
                AiEngineMode::Cli => {
                    let Some(c) = cli else {
                        let _ = tx.send(BgTaskResult::ExplainReady(Err("No CLI".into())));
                        return;
                    };
                    run_cli_prompt(&c, &format!("{sys}\n{prompt}"))
                }
                _ => Err("AI off".into()),
            };
            let _ = tx.send(BgTaskResult::ExplainReady(res));
        });
    }

    pub fn ai_critique_ui(&mut self, ctx: &egui::Context) {
        if !self.ai.critique_open {
            return;
        }
        let mut open = true;
        egui::Window::new(text::get("AI_CRITIQUE_TITLE"))
            .title_bar(false)
            .collapsible(false)
            .default_width(420.0)
            .show(ctx, |ui| {
                if preferences::dialog_header(ui, text::get("AI_CRITIQUE_TITLE")) {
                    open = false;
                }
                if self.ai.critique_busy {
                    ui.label(text::get("AI_THINKING"));
                } else {
                    ui.label(&self.ai.critique_text);
                    for item in &mut self.ai.critique_items {
                        ui.horizontal(|ui| {
                            ui.label(&item.label);
                            if !item.applied && ui.button(text::get("AI_APPLY_ONE")).clicked() {
                                item.applied = true;
                            }
                        });
                    }
                }
            });
        if !open {
            self.ai.critique_open = false;
        }
    }
}

/// Builds the "Ask AI" prompt for one check finding. Pure: no network, no state.
/// Known codes also carry the finding name and the same explanation the panel shows,
/// so the AI does not have to guess what "C3" means. Unknown codes keep the short form.
pub fn explain_prompt(en: bool, code: &str, count: usize, glyph_data: &str, detail: &str) -> String {
    if let Some(rule) = font_editor_core::check::RuleCode::from_code(code) {
        let name = rule.label(en);
        let meaning = text::in_language(&format!("EXPLAIN_{}", rule.as_str()), en);
        return if en {
            format!(
                "Explain check finding {code}, \"{name}\" (count {count}) on {glyph_data}.\nWhat the check means:\n{meaning}\nDetail: {detail}.\nGive concise practical advice."
            )
        } else {
            format!(
                "Jelaskan temuan periksa {code}, \"{name}\" (jumlah {count}) pada {glyph_data}.\nArti temuan:\n{meaning}\nRincian: {detail}.\nBeri saran praktis singkat."
            )
        };
    }
    if en {
        format!("Explain check finding {code} (count {count}) on {glyph_data}. Detail: {detail}. Give concise practical advice.")
    } else {
        format!("Jelaskan temuan periksa {code} (jumlah {count}) pada {glyph_data}. Rincian: {detail}. Beri saran praktis singkat.")
    }
}

pub fn tool_label_key(tool: &str) -> Option<&'static str> {
    match tool {
        "font_info" => Some("AI_ACT_FONT_INFO"),
        "load_skill" => Some("AI_ACT_LOAD_SKILL"),
        "propose_brief" => Some("AI_ACT_PROPOSE_BRIEF"),
        "list_glyphs" => Some("AI_ACT_LIST_GLYPHS"),
        "get_glyph" => Some("AI_ACT_GET_GLYPH"),
        "render_glyph" => Some("AI_ACT_RENDER_GLYPH"),
        "render_text" => Some("AI_ACT_RENDER_TEXT"),
        "get_spacing" => Some("AI_ACT_GET_SPACING"),
        "get_kerning" => Some("AI_ACT_GET_KERNING"),
        "list_groups" => Some("AI_ACT_LIST_GROUPS"),
        "list_commands" => Some("AI_ACT_LIST_COMMANDS"),
        "set_spacing" => Some("AI_ACT_SET_SPACING"),
        "set_kerning" => Some("AI_ACT_SET_KERNING"),
        "auto_space" => Some("AI_ACT_AUTO_SPACE"),
        "kern_to_distance" => Some("AI_ACT_KERN_TO_DISTANCE"),
        "set_group" => Some("AI_ACT_SET_GROUP"),
        "run_command" => Some("AI_ACT_RUN_COMMAND"),
        "plan" => Some("AI_ACT_PLAN"),
        "tutor" => Some("AI_ACT_TUTOR"),
        "critique_spacing" => Some("AI_ACT_CRITIQUE_SPACING"),
        "run_checks" => Some("AI_ACT_RUN_CHECKS"),
        "fix_findings" => Some("AI_ACT_FIX_FINDINGS"),
        "transform_glyphs" => Some("AI_ACT_TRANSFORM_GLYPHS"),
        "create_glyph" => Some("AI_ACT_CREATE_GLYPH"),
        "set_glyph_contours" => Some("AI_ACT_SET_GLYPH_CONTOURS"),
        "explain_finding" => Some("AI_ACT_EXPLAIN_FINDING"),
        _ => None,
    }
}

pub fn localized_tool_label(tool: &str, en: bool) -> String {
    if let Some(key) = tool_label_key(tool) {
        text::in_language(key, en).to_string()
    } else {
        tool.replace('_', " ")
    }
}

fn count_label(key: &str, n: usize, en: bool) -> String {
    let key = if n == 1 && key.starts_with("AI_COUNT_") { format!("{key}_ONE") } else { key.to_string() };
    text::in_language(&key, en).replace("{n}", &n.to_string())
}

/// Style effect ids of transform_glyphs, worded as in the Style panel.
fn effect_label(effect: &str, en: bool) -> &str {
    let (english, indonesian) = match effect {
        "weight" => ("Bolden / Thin", "Tebalkan / Tipiskan"),
        "slant" => ("Slant", "Miringkan"),
        "width" => ("Scale width", "Lebarkan / Sempitkan"),
        "round_corners" => ("Round corners", "Bulatkan sudut"),
        "outline" => ("Outline", "Outline"),
        "shadow" => ("Shadow", "Bayangan"),
        "ink_trap" => ("Ink trap", "Ink trap"),
        "stroke_to_shape" => ("Stroke to shape", "Goresan jadi bentuk"),
        _ => return effect,
    };
    if en { english } else { indonesian }
}

pub fn localized_tool_action_summary(tool: &str, args: &Value, en: bool) -> String {
    let base = localized_tool_label(tool, en);
    match tool {
        "load_skill" => match args.get("name").and_then(Value::as_str) {
            Some(name) => format!("{base} /{name}"),
            None => base,
        },
        "set_kerning" | "kern_to_distance" => {
            if let Some(n) = args.get("pairs").and_then(Value::as_array).map(|a| a.len()) {
                format!("{base} ({})", count_label("AI_COUNT_PAIRS", n, en))
            } else {
                base
            }
        }
        "set_spacing" => {
            if let Some(n) = args.get("items").and_then(Value::as_array).map(|a| a.len()) {
                format!("{base} ({})", count_label("AI_COUNT_GLYPHS", n, en))
            } else {
                base
            }
        }
        "auto_space" => {
            if let Some(n) = args.get("glyphs").and_then(Value::as_array).map(|a| a.len()) {
                format!("{base} ({})", count_label("AI_COUNT_GLYPHS", n, en))
            } else {
                base
            }
        }
        "set_group" => {
            let glyph = args.get("glyph").and_then(Value::as_str);
            let group = args.get("group").and_then(Value::as_str);
            match (glyph, group) {
                (Some(gl), Some(gr)) => format!("{base} ({gl} -> {gr})"),
                _ => base,
            }
        }
        "run_command" => {
            if let Some(id) = args.get("id").and_then(Value::as_str) {
                format!("{base} ({id})")
            } else {
                base
            }
        }
        "fix_findings" => {
            if let Some(n) = args.get("glyphs").and_then(Value::as_array).map(|a| a.len()) {
                format!("{base} ({})", count_label("AI_COUNT_GLYPHS", n, en))
            } else if let Some(n) = args.get("ids").and_then(Value::as_array).map(|a| a.len()) {
                format!("{base} ({n})")
            } else {
                base
            }
        }
        "transform_glyphs" => {
            let eff = effect_label(args.get("effect").and_then(Value::as_str).unwrap_or(""), en);
            if let Some(n) = args.get("glyphs").and_then(Value::as_array).map(|a| a.len()) {
                format!("{base} ({eff}, {})", count_label("AI_COUNT_GLYPHS", n, en))
            } else {
                base
            }
        }
        "create_glyph" | "set_glyph_contours" => {
            if let Some(name) = args.get("name").or_else(|| args.get("char")).and_then(Value::as_str) {
                format!("{base} ({name})")
            } else {
                base
            }
        }
        _ => base,
    }
}

pub fn localize_undo_label(label: &str, en: bool) -> String {
    let Some(rest) = label.strip_prefix("AI: ") else {
        return label.to_string();
    };
    if let Some(num_part) = rest.strip_prefix("set kerning on ") {
        let n = num_part.split_whitespace().next().unwrap_or("0");
        let base = localized_tool_label("set_kerning", en);
        let cnt = count_label("AI_COUNT_PAIRS", n.parse().unwrap_or(0), en);
        return format!("AI: {base} ({cnt})");
    }
    if let Some(num_part) = rest.strip_prefix("set spacing on ") {
        let n = num_part.split_whitespace().next().unwrap_or("0");
        let base = localized_tool_label("set_spacing", en);
        let cnt = count_label("AI_COUNT_GLYPHS", n.parse().unwrap_or(0), en);
        return format!("AI: {base} ({cnt})");
    }
    if let Some(num_part) = rest.strip_prefix("auto-space ") {
        let n = num_part.split_whitespace().next().unwrap_or("0");
        let base = localized_tool_label("auto_space", en);
        let cnt = count_label("AI_COUNT_GLYPHS", n.parse().unwrap_or(0), en);
        return format!("AI: {base} ({cnt})");
    }
    if let Some(num_part) = rest.strip_prefix("kern to distance on ") {
        let n = num_part.split_whitespace().next().unwrap_or("0");
        let base = localized_tool_label("kern_to_distance", en);
        let cnt = count_label("AI_COUNT_PAIRS", n.parse().unwrap_or(0), en);
        return format!("AI: {base} ({cnt})");
    }
    if rest.starts_with("add '") || rest.starts_with("remove '") {
        let base = localized_tool_label("set_group", en);
        return format!("AI: {base}");
    }
    if let Some(cmd) = rest.strip_prefix("run command '").and_then(|s| s.strip_suffix('\'')) {
        let base = localized_tool_label("run_command", en);
        return format!("AI: {base} ({cmd})");
    }
    if rest.starts_with("fix ") {
        let base = localized_tool_label("fix_findings", en);
        return format!("AI: {base}");
    }
    if rest.starts_with("transform ") {
        let base = localized_tool_label("transform_glyphs", en);
        return format!("AI: {base}");
    }
    if let Some(name) = rest.strip_prefix("create glyph '").and_then(|s| s.strip_suffix('\'')) {
        let base = localized_tool_label("create_glyph", en);
        return format!("AI: {base} ({name})");
    }
    if let Some(name) = rest.strip_prefix("draw glyph '").and_then(|s| s.strip_suffix('\'')) {
        let base = localized_tool_label("set_glyph_contours", en);
        return format!("AI: {base} ({name})");
    }
    label.to_string()
}

pub fn build_permission_preview(
    app: &EditorApp,
    tool: &str,
    args: &Value,
) -> (String, String, String) {
    let en = text::english();
    let action = localized_tool_label(tool, en);
    let before = match tool {
        "set_spacing" => {
            let g = args
                .get("items")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|item| item.get("glyph"))
                .and_then(|v| v.as_str())
                .unwrap_or(&app.active_name);
            if let Some(m) = app.get_named_glyph_model(g) {
                let (l, r) = m.bearings();
                format!("{g}: L={l:.0} W={:.0} R={r:.0}", m.width)
            } else {
                format!("{g}: -")
            }
        }
        "set_kerning" | "kern_to_distance" => {
            let count = args
                .get("pairs")
                .and_then(|v| v.as_array())
                .map_or(1, |a| a.len());
            count_label("AI_PREVIEW_PAIRS_BEFORE", count, en)
        }
        _ => text::in_language("AI_PREVIEW_BEFORE_STATE", en).replace("{action}", &action),
    };
    let after = match tool {
        "set_spacing" => {
            let count = args
                .get("items")
                .and_then(|v| v.as_array())
                .map_or(1, |a| a.len());
            count_label("AI_PREVIEW_SPACING_AFTER", count, en)
        }
        "set_kerning" | "kern_to_distance" => {
            let count = args
                .get("pairs")
                .and_then(|v| v.as_array())
                .map_or(1, |a| a.len());
            count_label("AI_PREVIEW_PAIRS_AFTER", count, en)
        }
        _ => text::in_language("AI_PREVIEW_AFTER_STATE", en).replace("{action}", &action),
    };
    let summary = localized_tool_action_summary(tool, args, en);
    (summary, before, after)
}
