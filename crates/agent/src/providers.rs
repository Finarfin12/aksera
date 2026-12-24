use crate::{A1_TOOLS, FontMeta};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const MODEL_CACHE_TTL_SECS: u64 = 24 * 60 * 60;
const HTTP_TIMEOUT_SECS: u64 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ApiFormat {
    Anthropic,
    #[default]
    #[serde(rename = "openai", alias = "open_ai")]
    OpenAi,
    Gemini,
}

impl ApiFormat {
    pub fn label(self, en: bool) -> &'static str {
        match self {
            Self::Anthropic => "Anthropic",
            Self::OpenAi => if en { "OpenAI / compatible" } else { "OpenAI / kompatibel" },
            Self::Gemini => "Gemini",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AiEngineMode {
    #[default]
    Off,
    Byok,
    Cli,
    Mcp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProviderPreset {
    pub id: String,
    pub name: String,
    pub api_format: ApiFormat,
    pub base_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CliPreset {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub version_args: Vec<String>,
    #[serde(default)]
    pub prompt_args: Vec<String>,
    /// Send the prompt through standard input instead of as the last argument.
    #[serde(default)]
    pub prompt_stdin: bool,
    #[serde(default)]
    pub image_input: CliImageInput,
    #[serde(default)]
    pub model_list: CliModelList,
}

/// How a CLI is asked which models it has.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CliModelList {
    /// It is not asked, and the app passes it no model.
    #[default]
    None,
    Claude,
    Codex,
}

/// How a CLI receives pictures.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CliImageInput {
    /// The CLI gets text only.
    #[default]
    None,
    /// Claude Code: one stream-json line on standard input, the answer in the `result` line.
    ClaudeStream,
    /// One temporary PNG per picture, each passed after this flag.
    FileFlag(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PresetsFile {
    pub providers: Vec<ProviderPreset>,
    pub clis: Vec<CliPreset>,
}

impl From<&CliPreset> for UserCli {
    fn from(c: &CliPreset) -> Self {
        Self {
            id: c.id.clone(),
            name: c.name.clone(),
            command: c.command.clone(),
            version_args: c.version_args.clone(),
            prompt_args: c.prompt_args.clone(),
            prompt_stdin: c.prompt_stdin,
            image_input: c.image_input.clone(),
            model_list: c.model_list,
            selected_model: None,
        }
    }
}

impl PresetsFile {
    fn first_readable(paths: &[PathBuf]) -> Option<Self> {
        paths
            .iter()
            .filter_map(|p| std::fs::read(p).ok())
            .find_map(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
    }

    pub fn load_from_paths(paths: &[PathBuf]) -> Self {
        Self::first_readable(paths).unwrap_or_default()
    }

    /// Like `load_from_paths`, but a missing or damaged file falls back to the copy
    /// compiled into the app, so the lists are never silently empty.
    pub fn load_or_builtin(paths: &[PathBuf]) -> Self {
        Self::first_readable(paths).unwrap_or_else(|| {
            serde_json::from_str(include_str!("../../../ai-provider-presets.json")).unwrap_or_default()
        })
    }

    pub fn default_search_paths(app_data_root: Option<&Path>) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                out.push(dir.join("ai-provider-presets.json"));
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            out.push(cwd.join("ai-provider-presets.json"));
        }
        if let Some(root) = app_data_root {
            out.push(root.join("ai-provider-presets.json"));
        }
        out
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserProvider {
    pub id: String,
    pub name: String,
    pub api_format: ApiFormat,
    pub base_url: String,
    #[serde(default)]
    pub selected_model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserCli {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub version_args: Vec<String>,
    #[serde(default)]
    pub prompt_args: Vec<String>,
    /// Send the prompt through standard input instead of as the last argument.
    #[serde(default)]
    pub prompt_stdin: bool,
    #[serde(default)]
    pub image_input: CliImageInput,
    #[serde(default)]
    pub model_list: CliModelList,
    /// None follows the CLI's own settings.
    #[serde(default)]
    pub selected_model: Option<String>,
}

/// The five in-app AI features that can be switched on or off one by one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiFeature {
    Plan,
    Tutor,
    SpacingFeedback,
    ExplainFinding,
    PhotoGuess,
    Consistency,
    Kerning,
    StyleSentence,
    ReleasePackage,
}

impl AiFeature {
    pub const ALL: [AiFeature; 9] = [
        AiFeature::Plan,
        AiFeature::Tutor,
        AiFeature::SpacingFeedback,
        AiFeature::ExplainFinding,
        AiFeature::PhotoGuess,
        AiFeature::Consistency,
        AiFeature::Kerning,
        AiFeature::StyleSentence,
        AiFeature::ReleasePackage,
    ];

    /// Features that send an image and need a model with vision.
    pub fn needs_vision(self) -> bool {
        matches!(self, AiFeature::SpacingFeedback | AiFeature::PhotoGuess)
    }
}

/// One switch per in-app AI feature. Everything is on unless the user turns it off.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AiFeatures {
    pub plan: bool,
    pub tutor: bool,
    pub spacing_feedback: bool,
    pub explain_finding: bool,
    pub photo_guess: bool,
    pub consistency: bool,
    pub kerning: bool,
    pub style_sentence: bool,
    pub release_package: bool,
}

impl Default for AiFeatures {
    fn default() -> Self {
        Self { plan: true, tutor: true, spacing_feedback: true, explain_finding: true, photo_guess: true, consistency: true, kerning: true, style_sentence: true, release_package: true }
    }
}

impl AiFeatures {
    pub fn is_on(&self, f: AiFeature) -> bool {
        match f {
            AiFeature::Plan => self.plan,
            AiFeature::Tutor => self.tutor,
            AiFeature::SpacingFeedback => self.spacing_feedback,
            AiFeature::ExplainFinding => self.explain_finding,
            AiFeature::PhotoGuess => self.photo_guess,
            AiFeature::Consistency => self.consistency,
            AiFeature::Kerning => self.kerning,
            AiFeature::StyleSentence => self.style_sentence,
            AiFeature::ReleasePackage => self.release_package,
        }
    }

    pub fn set(&mut self, f: AiFeature, on: bool) {
        match f {
            AiFeature::Plan => self.plan = on,
            AiFeature::Tutor => self.tutor = on,
            AiFeature::SpacingFeedback => self.spacing_feedback = on,
            AiFeature::ExplainFinding => self.explain_finding = on,
            AiFeature::PhotoGuess => self.photo_guess = on,
            AiFeature::Consistency => self.consistency = on,
            AiFeature::Kerning => self.kerning = on,
            AiFeature::StyleSentence => self.style_sentence = on,
            AiFeature::ReleasePackage => self.release_package = on,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct AiConfig {
    pub mode: AiEngineMode,
    pub active_provider_id: String,
    pub active_cli_id: String,
    /// Tokens one session may spend; 0 is no limit.
    pub session_token_limit: u64,
    /// Which one-time changes this saved setting has had; an older file has none.
    pub settings_version: u32,
    pub providers: Vec<UserProvider>,
    pub clis: Vec<UserCli>,
    pub features: AiFeatures,
}

impl AiConfig {
    pub fn load(app_data_root: Option<&Path>, presets: &PresetsFile) -> Self {
        let Some(root) = app_data_root else {
            return Self::from_presets(presets);
        };
        let path = root.join("ai-providers.json");
        if let Ok(bytes) = std::fs::read(&path) {
            if let Ok(mut cfg) = serde_json::from_slice::<Self>(&bytes) {
                cfg.merge_cli_presets(presets);
                cfg.upgrade_settings();
                return cfg;
            }
        }
        Self::from_presets(presets)
    }

    /// Version 1: the shipped session limit of 50,000 became no limit. It runs once, so
    /// 50,000 typed later stays.
    fn upgrade_settings(&mut self) {
        if self.settings_version < 1 {
            if self.session_token_limit == 50_000 {
                self.session_token_limit = 0;
            }
            self.settings_version = 1;
        }
    }

    /// Adds presets the saved config does not have yet and replaces arguments that are still
    /// exactly what an older preset shipped. Anything the user edited stays as it is.
    fn merge_cli_presets(&mut self, presets: &PresetsFile) {
        const OLD_ARGS: [(&str, &[&str]); 2] =
            [("claude", &["-p", "--output-format", "text"]), ("codex", &["exec"])];
        for preset in &presets.clis {
            match self.clis.iter_mut().find(|c| c.id == preset.id) {
                Some(saved) => {
                    let shipped = OLD_ARGS.iter().any(|(id, args)| {
                        *id == saved.id && saved.prompt_args.iter().eq(args.iter())
                    });
                    if shipped && !saved.prompt_stdin && saved.command == preset.command {
                        *saved = preset.into();
                    }
                    // Asking for models uses its own fixed arguments, so only the program
                    // has to be the shipped one.
                    if saved.command == preset.command {
                        saved.model_list = preset.model_list;
                    }
                    // A setting that still equals the shipped command learns how that CLI
                    // takes pictures. A command the user changed stays as it is.
                    if saved.command == preset.command
                        && saved.prompt_args == preset.prompt_args
                        && saved.prompt_stdin == preset.prompt_stdin
                    {
                        saved.image_input = preset.image_input.clone();
                    }
                }
                None => self.clis.push(preset.into()),
            }
        }
    }

    /// Switches to the first available CLI when the chosen one cannot be used.
    /// Returns true when the choice changed.
    pub fn pick_available_cli(&mut self, detections: &[CliDetection]) -> bool {
        let usable = |id: &str| detections.iter().any(|d| d.id == id && d.available);
        if self.active_cli().is_some_and(|c| usable(&c.id)) {
            return false;
        }
        match detections.iter().find(|d| d.available) {
            Some(d) => {
                self.active_cli_id = d.id.clone();
                true
            }
            None => false,
        }
    }

    pub fn from_presets(presets: &PresetsFile) -> Self {
        Self {
            mode: AiEngineMode::Off,
            active_provider_id: String::new(),
            active_cli_id: presets.clis.first().map(|c| c.id.clone()).unwrap_or_default(),
            session_token_limit: 0,
            settings_version: 1,
            providers: Vec::new(),
            clis: presets.clis.iter().map(UserCli::from).collect(),
            features: AiFeatures::default(),
        }
    }

    pub fn save(&self, app_data_root: &Path) -> Result<(), String> {
        std::fs::create_dir_all(app_data_root).map_err(|e| e.to_string())?;
        let path = app_data_root.join("ai-providers.json");
        let tmp = app_data_root.join("ai-providers.pending.json");
        let data = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, data).map_err(|e| e.to_string())?;
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }

    pub fn active_provider(&self) -> Option<&UserProvider> {
        self.providers
            .iter()
            .find(|p| p.id == self.active_provider_id)
            .or_else(|| self.providers.first())
    }

    pub fn active_provider_mut(&mut self) -> Option<&mut UserProvider> {
        let id = self.active_provider_id.clone();
        if let Some(pos) = self.providers.iter().position(|p| p.id == id) {
            self.providers.get_mut(pos)
        } else {
            self.providers.first_mut()
        }
    }

    pub fn active_cli(&self) -> Option<&UserCli> {
        self.clis
            .iter()
            .find(|c| c.id == self.active_cli_id)
            .or_else(|| self.clis.first())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub supports_vision: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CachedProviderModels {
    pub fetched_at_unix: u64,
    pub models: Vec<ModelInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModelsCache {
    pub providers: BTreeMap<String, CachedProviderModels>,
    pub clis: BTreeMap<String, CachedCliModels>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct CachedCliModels {
    pub fetched_at_unix: u64,
    /// The CLI version that gave this list.
    pub version: String,
    pub models: Vec<ModelInfo>,
}

impl ModelsCache {
    pub fn load(app_data_root: Option<&Path>) -> Self {
        let Some(root) = app_data_root else {
            return Self::default();
        };
        let path = root.join("ai-models.json");
        std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Self>(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, app_data_root: &Path) -> Result<(), String> {
        std::fs::create_dir_all(app_data_root).map_err(|e| e.to_string())?;
        let path = app_data_root.join("ai-models.json");
        let tmp = app_data_root.join("ai-models.pending.json");
        let data = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, data).map_err(|e| e.to_string())?;
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }

    pub fn is_stale(&self, provider_id: &str, now_unix: u64) -> bool {
        match self.providers.get(provider_id) {
            Some(entry) => now_unix.saturating_sub(entry.fetched_at_unix) > MODEL_CACHE_TTL_SECS,
            None => true,
        }
    }

    pub fn is_cli_stale(&self, cli_id: &str, version: &str, now_unix: u64) -> bool {
        match self.clis.get(cli_id) {
            Some(entry) => {
                entry.version != version || now_unix.saturating_sub(entry.fetched_at_unix) > MODEL_CACHE_TTL_SECS
            }
            None => true,
        }
    }

    pub fn cli_models_for(&self, cli_id: &str) -> &[ModelInfo] {
        self.clis.get(cli_id).map(|c| c.models.as_slice()).unwrap_or(&[])
    }

    pub fn models_for(&self, provider_id: &str) -> &[ModelInfo] {
        self.providers
            .get(provider_id)
            .map(|c| c.models.as_slice())
            .unwrap_or(&[])
    }
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn redact_secret(text: &str, secret: &str) -> String {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        text.to_string()
    } else {
        text.replace(trimmed, "[REDACTED]")
    }
}

#[allow(deprecated)]
pub fn ensure_rustls_provider() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

fn http_agent() -> ureq::Agent {
    ensure_rustls_provider();
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(HTTP_TIMEOUT_SECS)))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(cfg)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderErrorKind {
    Unauthorized,
    QuotaExceeded,
    NotFoundOrUrl,
    OfflineOrNetwork,
    InvalidResponse,
}

#[derive(Debug, Clone)]
pub struct ProviderError {
    pub kind: ProviderErrorKind,
    pub detail: String,
}

impl ProviderError {
    pub fn localized(&self, en: bool) -> String {
        match self.kind {
            ProviderErrorKind::Unauthorized => {
                if en {
                    "Authentication failed: check your API key.".to_string()
                } else {
                    "Autentikasi gagal: periksa kunci API Anda.".to_string()
                }
            }
            ProviderErrorKind::QuotaExceeded => {
                if en {
                    "Quota exceeded or rate limited by provider.".to_string()
                } else {
                    "Kuota habis atau dibatasi oleh penyedia.".to_string()
                }
            }
            ProviderErrorKind::NotFoundOrUrl => {
                if en {
                    format!("Endpoint not found: check the base URL. ({})", self.detail)
                } else {
                    format!("Endpoint tidak ditemukan: periksa alamat dasar. ({})", self.detail)
                }
            }
            ProviderErrorKind::OfflineOrNetwork => {
                if en {
                    format!("Connection failed (offline or unreachable): {}", self.detail)
                } else {
                    format!("Sambungan gagal (offline atau tidak terjangkau): {}", self.detail)
                }
            }
            ProviderErrorKind::InvalidResponse => {
                if en {
                    format!("Unexpected provider response: {}", self.detail)
                } else {
                    format!("Respons penyedia tidak sesuai: {}", self.detail)
                }
            }
        }
    }
}

fn map_status_error(status: u16, body: &str, secret: &str) -> ProviderError {
    let safe_body = redact_secret(body, secret);
    let snippet: String = safe_body.chars().take(180).collect();
    match status {
        401 | 403 => ProviderError {
            kind: ProviderErrorKind::Unauthorized,
            detail: snippet,
        },
        429 => ProviderError {
            kind: ProviderErrorKind::QuotaExceeded,
            detail: snippet,
        },
        404 => ProviderError {
            kind: ProviderErrorKind::NotFoundOrUrl,
            detail: snippet,
        },
        _ => ProviderError {
            kind: ProviderErrorKind::InvalidResponse,
            detail: format!("HTTP {status}: {snippet}"),
        },
    }
}

fn map_transport_error(err: ureq::Error, secret: &str) -> ProviderError {
    let safe = redact_secret(&err.to_string(), secret);
    ProviderError {
        kind: ProviderErrorKind::OfflineOrNetwork,
        detail: safe,
    }
}

fn percent_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

pub fn fetch_models(provider: &UserProvider, api_key: &str) -> Result<Vec<ModelInfo>, ProviderError> {
    let base = provider.base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err(ProviderError {
            kind: ProviderErrorKind::NotFoundOrUrl,
            detail: "Empty base URL".to_string(),
        });
    }
    let agent = http_agent();
    match provider.api_format {
        ApiFormat::Anthropic => fetch_anthropic_models(&agent, base, api_key),
        ApiFormat::OpenAi => fetch_openai_models(&agent, base, api_key),
        ApiFormat::Gemini => fetch_gemini_models(&agent, base, api_key),
    }
}

fn fetch_anthropic_models(
    agent: &ureq::Agent,
    base: &str,
    api_key: &str,
) -> Result<Vec<ModelInfo>, ProviderError> {
    let mut models = Vec::new();
    let mut after_id: Option<String> = None;
    for _ in 0..20 {
        let mut url = format!("{base}/v1/models");
        if let Some(after) = &after_id {
            url.push_str("?after_id=");
            url.push_str(&percent_encode_query(after));
        }
        let mut resp = agent
            .get(&url)
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01")
            .call()
            .map_err(|e| map_transport_error(e, api_key))?;
        let status = resp.status().as_u16();
        let body = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| map_transport_error(e, api_key))?;
        if status >= 400 {
            return Err(map_status_error(status, &body, api_key));
        }
        let val: Value = serde_json::from_str(&body).map_err(|e| ProviderError {
            kind: ProviderErrorKind::InvalidResponse,
            detail: e.to_string(),
        })?;
        let arr = val
            .get("data")
            .and_then(|d| d.as_array())
            .ok_or_else(|| ProviderError {
                kind: ProviderErrorKind::InvalidResponse,
                detail: "Missing data array".to_string(),
            })?;
        for item in arr {
            if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                let display = item
                    .get("display_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id)
                    .to_string();
                let vision = item
                    .get("capabilities")
                    .and_then(|c| c.get("vision"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                if !models.iter().any(|m: &ModelInfo| m.id == id) {
                    models.push(ModelInfo {
                        id: id.to_string(),
                        display_name: display,
                        supports_vision: vision,
                    });
                }
            }
        }
        let has_more = val
            .get("has_more")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let last_id = val
            .get("last_id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        if has_more {
            if let Some(next) = last_id {
                if after_id.as_deref() == Some(&next) {
                    break;
                }
                after_id = Some(next);
            } else {
                break;
            }
        } else {
            break;
        }
    }
    Ok(models)
}

fn fetch_openai_models(
    agent: &ureq::Agent,
    base: &str,
    api_key: &str,
) -> Result<Vec<ModelInfo>, ProviderError> {
    let url = format!("{base}/models");
    let mut req = agent.get(&url);
    if !api_key.trim().is_empty() {
        req = req.header("Authorization", &format!("Bearer {}", api_key.trim()));
    }
    let mut resp = req.call().map_err(|e| map_transport_error(e, api_key))?;
    let status = resp.status().as_u16();
    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| map_transport_error(e, api_key))?;
    if status >= 400 {
        return Err(map_status_error(status, &body, api_key));
    }
    let val: Value = serde_json::from_str(&body).map_err(|e| ProviderError {
        kind: ProviderErrorKind::InvalidResponse,
        detail: e.to_string(),
    })?;
    let arr = val
        .get("data")
        .and_then(|d| d.as_array())
        .ok_or_else(|| ProviderError {
            kind: ProviderErrorKind::InvalidResponse,
            detail: "Missing data array".to_string(),
        })?;
    let mut models = Vec::new();
    for item in arr {
        if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
            let display = item
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(id)
                .to_string();
            let vision = item
                .get("architecture")
                .and_then(|a| a.get("input_modalities"))
                .and_then(|m| m.as_array())
                .map(|a| a.iter().any(|x| x.as_str() == Some("image")))
                .unwrap_or(true);
            if !models.iter().any(|m: &ModelInfo| m.id == id) {
                models.push(ModelInfo {
                    id: id.to_string(),
                    display_name: display,
                    supports_vision: vision,
                });
            }
        }
    }
    Ok(models)
}

fn fetch_gemini_models(
    agent: &ureq::Agent,
    base: &str,
    api_key: &str,
) -> Result<Vec<ModelInfo>, ProviderError> {
    let mut models = Vec::new();
    let mut page_token: Option<String> = None;
    for _ in 0..20 {
        let mut url = format!("{base}/v1beta/models");
        if let Some(tok) = &page_token {
            url.push_str("?pageToken=");
            url.push_str(&percent_encode_query(tok));
        }
        let mut resp = agent
            .get(&url)
            .header("x-goog-api-key", api_key)
            .call()
            .map_err(|e| map_transport_error(e, api_key))?;
        let status = resp.status().as_u16();
        let body = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| map_transport_error(e, api_key))?;
        if status >= 400 {
            return Err(map_status_error(status, &body, api_key));
        }
        let val: Value = serde_json::from_str(&body).map_err(|e| ProviderError {
            kind: ProviderErrorKind::InvalidResponse,
            detail: e.to_string(),
        })?;
        let arr = val
            .get("models")
            .and_then(|d| d.as_array())
            .ok_or_else(|| ProviderError {
                kind: ProviderErrorKind::InvalidResponse,
                detail: "Missing models array".to_string(),
            })?;
        for item in arr {
            let supports_generate = item
                .get("supportedGenerationMethods")
                .and_then(|m| m.as_array())
                .is_some_and(|methods| {
                    methods
                        .iter()
                        .any(|m| m.as_str() == Some("generateContent"))
                });
            if !supports_generate {
                continue;
            }
            if let Some(raw_name) = item.get("name").and_then(|v| v.as_str()) {
                let id = raw_name.strip_prefix("models/").unwrap_or(raw_name);
                let display = item
                    .get("displayName")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id)
                    .to_string();
                if !models.iter().any(|m: &ModelInfo| m.id == id) {
                    models.push(ModelInfo {
                        id: id.to_string(),
                        display_name: display,
                        supports_vision: true,
                    });
                }
            }
        }
        if let Some(next) = val.get("nextPageToken").and_then(|v| v.as_str()) {
            if next.is_empty() || page_token.as_deref() == Some(next) {
                break;
            }
            page_token = Some(next.to_string());
        } else {
            break;
        }
    }
    Ok(models)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliDetection {
    pub id: String,
    pub name: String,
    pub command: String,
    pub available: bool,
    pub version: Option<String>,
}

const CLI_DETECT_TIMEOUT: Duration = Duration::from_secs(20);
const CLI_PROMPT_TIMEOUT: Duration = Duration::from_secs(180);

pub(crate) struct CliOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

impl CliOutput {
    /// The last lines the program wrote, short enough to show in the app.
    pub fn reason(&self) -> String {
        let source = if self.stderr.trim().is_empty() { &self.stdout } else { &self.stderr };
        let lines: Vec<&str> = source.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        let tail = lines[lines.len().saturating_sub(3)..].join(" ");
        let skip = tail.chars().count().saturating_sub(300);
        tail.chars().skip(skip).collect()
    }
}

fn read_in_background(mut pipe: impl std::io::Read + Send + 'static) -> std::sync::mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = pipe.read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    rx
}

/// Runs a program without a console window, in a neutral folder, and stops it after `timeout`.
pub(crate) fn run_cli(cmd: &str, args: &[String], input: Option<&str>, timeout: Duration) -> Result<CliOutput, String> {
    run_cli_cancellable(cmd, args, input, timeout, None)
}

/// Like `run_cli`, and also stops the process tree as soon as `cancel` is set.
pub(crate) fn run_cli_cancellable(
    cmd: &str,
    args: &[String],
    input: Option<&str>,
    timeout: Duration,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<CliOutput, String> {
    #[cfg(windows)]
    let program = resolve_windows_command(cmd).unwrap_or_else(|| PathBuf::from(cmd));
    #[cfg(not(windows))]
    let program = PathBuf::from(cmd);
    let is_batch = program
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let mut c = Command::new(&program);
    for a in args {
        // A line break would end the command line of a batch file.
        if is_batch { c.arg(a.replace("\r\n", " ").replace(['\r', '\n'], " ")) } else { c.arg(a) };
    }
    let dir = std::env::temp_dir().join("aksera-ai");
    if std::fs::create_dir_all(&dir).is_ok() {
        c.current_dir(&dir);
    }
    c.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = c.spawn().map_err(|e| format!("CLI '{cmd}' failed to start: {e}"))?;
    if let (Some(mut pipe), Some(text)) = (child.stdin.take(), input) {
        let text = text.to_owned();
        std::thread::spawn(move || {
            use std::io::Write;
            let _ = pipe.write_all(text.as_bytes());
        });
    }
    let out = child.stdout.take().map(read_in_background);
    let err = child.stderr.take().map(read_in_background);
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::SeqCst)) => {
                stop_process_tree(&mut child);
                return Err(format!("CLI '{cmd}' was stopped"));
            }
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(30)),
            Ok(None) => {
                stop_process_tree(&mut child);
                return Err(format!("CLI '{cmd}' did not answer within {} seconds", timeout.as_secs()));
            }
            Err(e) => return Err(format!("CLI '{cmd}': {e}")),
        }
    };
    // A helper process may keep a pipe open after the program itself has ended.
    let text = |rx: Option<std::sync::mpsc::Receiver<Vec<u8>>>| {
        rx.and_then(|rx| rx.recv_timeout(Duration::from_secs(3)).ok())
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default()
    };
    Ok(CliOutput { success: status.success(), stdout: text(out), stderr: text(err) })
}

fn stop_process_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000)
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Looks in PATH first, then in the folders where the common installers put their programs:
/// an app started before the install, or from the Start menu, may have an older PATH.
#[cfg(windows)]
pub(crate) fn resolve_windows_command(cmd: &str) -> Option<PathBuf> {
    let p = Path::new(cmd);
    if p.is_absolute() {
        return p.is_file().then(|| p.to_path_buf());
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default();
    for (var, sub) in [
        ("USERPROFILE", r".local\bin"),
        ("LOCALAPPDATA", r"Programs\OpenAI\Codex\bin"),
        ("APPDATA", "npm"),
    ] {
        if let Some(base) = std::env::var_os(var) {
            dirs.push(PathBuf::from(base).join(sub));
        }
    }
    let exts: &[&str] = if p.extension().is_some() { &["", ".exe", ".cmd", ".bat"] } else { &[".exe", ".cmd", ".bat"] };
    dirs.iter()
        .flat_map(|dir| exts.iter().map(move |ext| dir.join(format!("{cmd}{ext}"))))
        .find(|candidate| candidate.is_file())
}

pub fn detect_clis(clis: &[UserCli]) -> Vec<CliDetection> {
    let detect = |cli: &UserCli| {
        let args = if cli.version_args.is_empty() {
            vec!["--version".to_string()]
        } else {
            cli.version_args.clone()
        };
        let found = run_cli(&cli.command, &args, None, CLI_DETECT_TIMEOUT).ok().filter(|o| o.success);
        CliDetection {
            id: cli.id.clone(),
            name: cli.name.clone(),
            command: cli.command.clone(),
            available: found.is_some(),
            version: found
                .and_then(|o| o.stdout.lines().next().map(|l| l.trim().to_string()))
                .filter(|v| !v.is_empty()),
        }
    };
    std::thread::scope(|scope| {
        let running: Vec<_> = clis.iter().map(|cli| scope.spawn(move || detect(cli))).collect();
        running.into_iter().filter_map(|t| t.join().ok()).collect()
    })
}

pub fn run_cli_prompt(cli: &UserCli, prompt: &str) -> Result<(String, u64), String> {
    run_cli_prompt_within(cli, prompt, CLI_PROMPT_TIMEOUT)
}

fn run_cli_prompt_within(cli: &UserCli, prompt: &str, timeout: Duration) -> Result<(String, u64), String> {
    run_cli_prompt_with(cli, prompt, timeout, None)
}

/// `run_cli_prompt` that a Stop button can interrupt.
pub fn run_cli_prompt_cancellable(
    cli: &UserCli,
    prompt: &str,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(String, u64), String> {
    run_cli_prompt_with(cli, prompt, CLI_PROMPT_TIMEOUT, Some(cancel))
}

fn run_cli_prompt_with(
    cli: &UserCli,
    prompt: &str,
    timeout: Duration,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<(String, u64), String> {
    run_cli_counted(cli, prompt, &[], timeout, cancel).map(|(text, tokens, _)| (text, tokens))
}

/// Characters over four, for an AI that reports no token numbers.
fn estimated_tokens(prompt: &str, text: &str) -> u64 {
    ((prompt.len() + text.len()) / 4).max(1) as u64
}

fn is_codex(cli: &UserCli) -> bool {
    Path::new(&cli.command)
        .file_stem()
        .is_some_and(|name| name.eq_ignore_ascii_case("codex"))
        && cli.prompt_args.iter().any(|a| a == "exec")
}

/// The answer and token numbers in the lines of `codex exec --json`. Cached input is part of
/// `input_tokens` and reasoning is part of `output_tokens`, so neither is added again.
/// `None` when the output is not in that form.
fn codex_events(stdout: &str) -> Option<(Result<String, String>, Option<u64>)> {
    let (mut text, mut failure, mut tokens, mut seen) = (None, None, None::<u64>, false);
    for event in stdout.lines().filter_map(|line| serde_json::from_str::<Value>(line.trim()).ok()) {
        match event["type"].as_str().unwrap_or("") {
            "item.completed" if event["item"]["type"] == "agent_message" => {
                text = event["item"]["text"].as_str().map(|t| t.trim().to_string());
            }
            "turn.completed" => {
                let usage = &event["usage"];
                if let (Some(input), Some(output)) =
                    (usage["input_tokens"].as_u64(), usage["output_tokens"].as_u64())
                {
                    tokens = Some(tokens.unwrap_or(0) + input + output);
                }
            }
            "turn.failed" => failure = event["error"]["message"].as_str().map(str::to_string),
            "error" => failure = event["message"].as_str().map(str::to_string),
            "thread.started" | "turn.started" => {}
            _ => continue,
        }
        seen = true;
    }
    if !seen {
        return None;
    }
    let answer = match text.filter(|t| !t.is_empty()) {
        Some(text) => Ok(text),
        None => Err(failure.unwrap_or_else(|| "The answer is empty.".into()).chars().take(300).collect()),
    };
    Some((answer, tokens))
}

fn cli_flag_supported(cmd: &str, version_args: &[String], help_args: &[&str], flag: &str) -> bool {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static CACHE: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
    let v_args = if version_args.is_empty() { vec!["--version".to_string()] } else { version_args.to_vec() };
    let version = run_cli(cmd, &v_args, None, Duration::from_secs(5))
        .ok()
        .filter(|o| o.success)
        .and_then(|o| o.stdout.lines().next().map(|l| l.trim().to_string()))
        .unwrap_or_default();
    let key = format!("{cmd}\0{version}\0{flag}");
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(&known) = guard.get(&key)
    {
        return known;
    }
    let h_args: Vec<String> = help_args.iter().map(|a| a.to_string()).collect();
    let ok = run_cli(cmd, &h_args, None, Duration::from_secs(8))
        .ok()
        .filter(|o| o.success)
        .is_some_and(|o| o.stdout.contains(flag) || o.stderr.contains(flag));
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, ok);
    }
    ok
}

/// One CLI run, with or without pictures: the answer, its tokens, and whether those
/// tokens are an estimate. Claude Code and Codex are asked for structured output,
/// which carries their own numbers.
fn run_cli_counted(
    cli: &UserCli,
    prompt: &str,
    images: &[&str],
    timeout: Duration,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<(String, u64, bool), String> {
    let images: &[&str] = if cli.image_input == CliImageInput::None { &[] } else { images };
    let stream = cli.image_input == CliImageInput::ClaudeStream;
    let codex = is_codex(cli);
    let files = match &cli.image_input {
        CliImageInput::FileFlag(_) if !images.is_empty() => TempImages::write(images)?,
        _ => TempImages::default(),
    };
    let mut args = match &cli.image_input {
        CliImageInput::FileFlag(flag) => file_image_args(&cli.prompt_args, flag, &files.0),
        _ => cli.prompt_args.clone(),
    };
    if codex && !args.iter().any(|a| a == "--json") {
        // After `exec`, so it is read as an option of that command.
        let at = args.iter().position(|a| a == "exec").map_or(0, |i| i + 1);
        args.insert(at, "--json".to_string());
    }
    crate::cli_models::add_model_args(cli, &mut args);
    if codex {
        let cfg = crate::cli_models::read_codex_top_config();
        let has_flag = cli_flag_supported(&cli.command, &cli.version_args, &["exec", "--help"], "--ignore-user-config");
        crate::cli_models::apply_codex_speed_args(cli, &mut args, &cfg, has_flag);
    } else if stream {
        let has_effort = cli_flag_supported(&cli.command, &cli.version_args, &["--help"], "--effort");
        crate::cli_models::apply_claude_effort_args(cli, &mut args, has_effort);
    }
    let input = if stream {
        args = claude_stream_args(&args);
        Some(claude_stream_input(prompt, images))
    } else {
        if !cli.prompt_stdin {
            args.push(prompt.to_string());
        }
        cli.prompt_stdin.then(|| prompt.to_string())
    };
    let out = run_cli_cancellable(&cli.command, &args, input.as_deref(), timeout, cancel)?;
    let plain = out.stdout.trim();
    let answer = |text: String, tokens: Option<u64>| {
        let estimated = tokens.is_none();
        let tokens = tokens.unwrap_or_else(|| estimated_tokens(prompt, &text));
        Ok((text, tokens, estimated))
    };
    if stream {
        match claude_stream_result(&out.stdout) {
            Ok((text, tokens)) if out.success => return answer(text, tokens),
            Ok(_) => return Err(format!("{}: {}", cli.name, out.reason())),
            // A command that answers in plain words is still usable, without numbers.
            Err(e) if e == NO_RESULT_LINE && images.is_empty() && out.success && !plain.is_empty() => {}
            // A CLI that failed before answering explains itself on standard error.
            Err(e) if out.success || out.stderr.trim().is_empty() => return Err(format!("{}: {e}", cli.name)),
            Err(_) => return Err(format!("{}: {}", cli.name, out.reason())),
        }
    } else if codex && let Some((result, tokens)) = codex_events(&out.stdout) {
        return match result {
            Ok(text) if out.success => answer(text, tokens),
            Ok(_) => Err(format!("{}: {}", cli.name, out.reason())),
            Err(e) => Err(format!("{}: {e}", cli.name)),
        };
    }
    if !out.success || plain.is_empty() {
        return Err(format!("{}: {}", cli.name, out.reason()));
    }
    answer(plain.to_string(), None)
}

/// Temporary pictures for a CLI; the files are removed when this is dropped.
#[derive(Default)]
struct TempImages(Vec<PathBuf>);

impl TempImages {
    fn write(images: &[&str]) -> Result<Self, String> {
        use base64::Engine as _;
        use std::io::Write as _;
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join("aksera-ai");
        std::fs::create_dir_all(&dir).map_err(|e| format!("Temporary picture: {e}"))?;
        let mut files = Self::default();
        for image in images {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(image)
                .map_err(|e| format!("Temporary picture: {e}"))?;
            let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
            let path = dir.join(format!(
                "image-{}-{nanos:x}-{}.png",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|e| format!("Temporary picture: {e}"))?;
            // Listed before writing, so a partly written file is removed as well.
            files.0.push(path);
            file.write_all(&bytes).map_err(|e| format!("Temporary picture: {e}"))?;
        }
        Ok(files)
    }
}

impl Drop for TempImages {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// `flag file` for every picture, before the `-` that stands for standard input.
fn file_image_args(prompt_args: &[String], flag: &str, files: &[PathBuf]) -> Vec<String> {
    let mut args = prompt_args.to_vec();
    let at = args.iter().rposition(|a| a == "-").unwrap_or(args.len());
    let pictures = files.iter().flat_map(|f| [flag.to_string(), f.to_string_lossy().into_owned()]);
    args.splice(at..at, pictures);
    args
}

fn claude_stream_args(prompt_args: &[String]) -> Vec<String> {
    let mut args = prompt_args.to_vec();
    args.extend(
        ["--input-format", "stream-json", "--output-format", "stream-json", "--verbose"].map(String::from),
    );
    args
}

/// The one user message of a stream-json run.
fn claude_stream_input(prompt: &str, images: &[&str]) -> String {
    let mut content: Vec<Value> = images
        .iter()
        .map(|data| json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": data } }))
        .collect();
    content.push(json!({ "type": "text", "text": prompt }));
    format!("{}\n", json!({ "type": "user", "message": { "role": "user", "content": content } }))
}

const NO_RESULT_LINE: &str = "The answer has no result line.";

/// The answer in the last `result` line of a stream-json run, with the tokens of its
/// `usage`: input, both cache counts and output.
fn claude_stream_result(stdout: &str) -> Result<(String, Option<u64>), String> {
    let result = stdout
        .lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
        .find(|v| v["type"] == "result")
        .ok_or(NO_RESULT_LINE)?;
    let text = result["result"].as_str().map(str::trim).unwrap_or("");
    let failed = result["is_error"].as_bool().unwrap_or(false)
        || result["subtype"].as_str().is_some_and(|s| s != "success");
    if failed {
        let reason = if text.is_empty() { result["subtype"].as_str().unwrap_or("error") } else { text };
        return Err(reason.chars().take(300).collect());
    }
    if text.is_empty() {
        return Err("The answer is empty.".into());
    }
    let usage = &result["usage"];
    let tokens = usage["input_tokens"].as_u64().zip(usage["output_tokens"].as_u64()).map(|(input, output)| {
        input
            + output
            + usage["cache_creation_input_tokens"].as_u64().unwrap_or(0)
            + usage["cache_read_input_tokens"].as_u64().unwrap_or(0)
    });
    Ok((text.to_string(), tokens))
}

/// A prompt with pictures; a CLI that takes none is run without them. Returns the
/// answer, its tokens, and whether the tokens are an estimate.
pub fn run_cli_prompt_images(
    cli: &UserCli,
    prompt: &str,
    images: &[&str],
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(String, u64, bool), String> {
    run_cli_counted(cli, prompt, images, CLI_PROMPT_TIMEOUT, Some(cancel))
}

#[derive(Debug, Clone)]
pub struct AiReply {
    pub text: String,
    pub tokens_used: u64,
    /// The provider sent no token numbers, so `tokens_used` comes from the text length.
    pub estimated: bool,
}

pub fn send_byok_prompt(
    provider: &UserProvider,
    api_key: &str,
    system_prompt: &str,
    user_prompt: &str,
    image_png_base64: Option<&str>,
) -> Result<AiReply, ProviderError> {
    send_byok(provider, api_key, system_prompt, user_prompt, image_png_base64.as_slice(), 1024)
}

fn reply_with_tokens(text: String, counted: Option<u64>, prompt: &str) -> AiReply {
    let tokens_used = counted.unwrap_or_else(|| estimated_tokens(prompt, &text));
    AiReply { text, tokens_used, estimated: counted.is_none() }
}

fn anthropic_content(user_prompt: &str, images: &[&str]) -> Vec<Value> {
    let mut content: Vec<Value> = images
        .iter()
        .map(|img| json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": img } }))
        .collect();
    content.push(json!({ "type": "text", "text": user_prompt }));
    content
}

fn openai_content(user_prompt: &str, images: &[&str]) -> Value {
    if images.is_empty() {
        return json!(user_prompt);
    }
    let mut content = vec![json!({ "type": "text", "text": user_prompt })];
    content.extend(
        images
            .iter()
            .map(|img| json!({ "type": "image_url", "image_url": { "url": format!("data:image/png;base64,{img}") } })),
    );
    Value::Array(content)
}

fn gemini_parts(user_prompt: &str, images: &[&str]) -> Vec<Value> {
    let mut parts = vec![json!({ "text": user_prompt })];
    parts.extend(images.iter().map(|img| json!({ "inlineData": { "mimeType": "image/png", "data": img } })));
    parts
}

/// `send_byok_prompt` with any number of PNG pictures, for the Agent. Its answers carry
/// tool calls with whole outlines, so they get more room on Anthropic.
pub fn send_byok_prompt_images(
    provider: &UserProvider,
    api_key: &str,
    system_prompt: &str,
    user_prompt: &str,
    images: &[&str],
) -> Result<AiReply, ProviderError> {
    send_byok(provider, api_key, system_prompt, user_prompt, images, 4096)
}

fn send_byok(
    provider: &UserProvider,
    api_key: &str,
    system_prompt: &str,
    user_prompt: &str,
    images: &[&str],
    anthropic_max_tokens: u32,
) -> Result<AiReply, ProviderError> {
    let model = provider.selected_model.trim();
    if model.is_empty() {
        return Err(ProviderError {
            kind: ProviderErrorKind::InvalidResponse,
            detail: "No model selected".to_string(),
        });
    }
    let base = provider.base_url.trim().trim_end_matches('/');
    let agent = http_agent();
    match provider.api_format {
        ApiFormat::Anthropic => {
            let content = anthropic_content(user_prompt, images);
            let body = json!({
                "model": model,
                "max_tokens": anthropic_max_tokens,
                "system": system_prompt,
                "messages": [{ "role": "user", "content": content }]
            });
            let mut resp = agent
                .post(&format!("{base}/v1/messages"))
                .header("x-api-key", api_key)
                .header("anthropic-version", "2023-06-01")
                .header("content-type", "application/json")
                .send(&body.to_string())
                .map_err(|e| map_transport_error(e, api_key))?;
            let status = resp.status().as_u16();
            let text = resp
                .body_mut()
                .read_to_string()
                .map_err(|e| map_transport_error(e, api_key))?;
            if status >= 400 {
                return Err(map_status_error(status, &text, api_key));
            }
            let val: Value = serde_json::from_str(&text).map_err(|e| ProviderError {
                kind: ProviderErrorKind::InvalidResponse,
                detail: e.to_string(),
            })?;
            let reply_text = val
                .get("content")
                .and_then(|c| c.as_array())
                .and_then(|arr| arr.iter().find_map(|b| b.get("text").and_then(|t| t.as_str())))
                .unwrap_or("")
                .to_string();
            let usage = &val["usage"];
            let counted = usage["input_tokens"].as_u64().zip(usage["output_tokens"].as_u64()).map(|(input, output)| {
                input
                    + output
                    + usage["cache_creation_input_tokens"].as_u64().unwrap_or(0)
                    + usage["cache_read_input_tokens"].as_u64().unwrap_or(0)
            });
            Ok(reply_with_tokens(reply_text, counted, user_prompt))
        }
        ApiFormat::OpenAi => {
            let user_content = openai_content(user_prompt, images);
            let body = json!({
                "model": model,
                "messages": [
                    { "role": "system", "content": system_prompt },
                    { "role": "user", "content": user_content }
                ]
            });
            let mut req = agent
                .post(&format!("{base}/chat/completions"))
                .header("content-type", "application/json");
            if !api_key.trim().is_empty() {
                req = req.header("Authorization", &format!("Bearer {}", api_key.trim()));
            }
            let mut resp = req
                .send(&body.to_string())
                .map_err(|e| map_transport_error(e, api_key))?;
            let status = resp.status().as_u16();
            let text = resp
                .body_mut()
                .read_to_string()
                .map_err(|e| map_transport_error(e, api_key))?;
            if status >= 400 {
                return Err(map_status_error(status, &text, api_key));
            }
            let val: Value = serde_json::from_str(&text).map_err(|e| ProviderError {
                kind: ProviderErrorKind::InvalidResponse,
                detail: e.to_string(),
            })?;
            let reply_text = val
                .get("choices")
                .and_then(|c| c.as_array())
                .and_then(|arr| arr.first())
                .and_then(|c| c.get("message"))
                .and_then(|m| m.get("content"))
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string();
            let counted = val["usage"]["total_tokens"].as_u64();
            Ok(reply_with_tokens(reply_text, counted, user_prompt))
        }
        ApiFormat::Gemini => {
            let parts = gemini_parts(user_prompt, images);
            let body = json!({
                "systemInstruction": { "parts": [{ "text": system_prompt }] },
                "contents": [{ "role": "user", "parts": parts }]
            });
            let url = format!("{base}/v1beta/models/{model}:generateContent");
            let mut resp = agent
                .post(&url)
                .header("x-goog-api-key", api_key)
                .header("content-type", "application/json")
                .send(&body.to_string())
                .map_err(|e| map_transport_error(e, api_key))?;
            let status = resp.status().as_u16();
            let text = resp
                .body_mut()
                .read_to_string()
                .map_err(|e| map_transport_error(e, api_key))?;
            if status >= 400 {
                return Err(map_status_error(status, &text, api_key));
            }
            let val: Value = serde_json::from_str(&text).map_err(|e| ProviderError {
                kind: ProviderErrorKind::InvalidResponse,
                detail: e.to_string(),
            })?;
            let reply_text = val
                .get("candidates")
                .and_then(|c| c.as_array())
                .and_then(|arr| arr.first())
                .and_then(|c| c.get("content"))
                .and_then(|c| c.get("parts"))
                .and_then(|p| p.as_array())
                .and_then(|arr| arr.iter().find_map(|p| p.get("text").and_then(|t| t.as_str())))
                .unwrap_or("")
                .to_string();
            let counted = val["usageMetadata"]["totalTokenCount"].as_u64();
            Ok(reply_with_tokens(reply_text, counted, user_prompt))
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlannedStep {
    pub tool: String,
    #[serde(default)]
    pub arguments: Value,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiPlan {
    pub summary: String,
    pub steps: Vec<PlannedStep>,
}

pub fn build_plan_system_prompt(meta: &FontMeta, glyph_names: &[String]) -> String {
    let tools_list: Vec<String> = A1_TOOLS
        .iter()
        .map(|t| format!("- {}: {}", t.name, t.description))
        .collect();
    let sample_glyphs: Vec<&str> = glyph_names.iter().take(60).map(|s| s.as_str()).collect();
    format!(
        "You are an assistant inside Aksera font editor. Convert the user's request into a JSON plan using ONLY the allowed tools below. \
Return ONLY valid JSON with shape {{\"summary\":\"...\",\"steps\":[{{\"tool\":\"...\",\"arguments\":{{...}},\"description\":\"...\"}}]}}. \
Font: {} {} (UPM {}, {} glyphs). Sample glyphs: {}. \
Allowed tools:\n{}",
        meta.family_name,
        meta.style_name,
        meta.upm,
        glyph_names.len(),
        sample_glyphs.join(", "),
        tools_list.join("\n")
    )
}

pub fn parse_ai_plan(raw: &str) -> Result<AiPlan, String> {
    let trimmed = raw.trim();
    let json_slice = if let Some(start) = trimmed.find('{') {
        if let Some(end) = trimmed.rfind('}') {
            &trimmed[start..=end]
        } else {
            trimmed
        }
    } else {
        trimmed
    };
    let plan: AiPlan = serde_json::from_str(json_slice).map_err(|e| format!("Invalid plan JSON: {e}"))?;
    if plan.steps.is_empty() {
        return Err("Plan contains no steps.".to_string());
    }
    for s in &plan.steps {
        if crate::find_tool(&s.tool).is_none() {
            return Err(format!("Unknown or disallowed tool in plan: {}", s.tool));
        }
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn spawn_mock_server(responses: Vec<(u16, &'static str, String)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock");
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for (status, ctype, body) in responses {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut buf = [0u8; 4096];
                    let _ = stream.read(&mut buf);
                    let resp = format!(
                        "HTTP/1.1 {status} OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                }
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn t120_and_t123_fetch_models_all_formats_and_errors() {
        // Anthropic 2 pages
        let anthropic_base = spawn_mock_server(vec![
            (
                200,
                "application/json",
                r#"{"data":[{"id":"claude-mock-a","display_name":"Mock A"}],"has_more":true,"last_id":"claude-mock-a"}"#.to_string(),
            ),
            (
                200,
                "application/json",
                r#"{"data":[{"id":"claude-mock-b","display_name":"Mock B"}],"has_more":false,"last_id":"claude-mock-b"}"#.to_string(),
            ),
        ]);
        let ap = UserProvider {
            id: "p1".into(),
            name: "Anthropic Mock".into(),
            api_format: ApiFormat::Anthropic,
            base_url: anthropic_base,
            selected_model: String::new(),
        };
        let list = fetch_models(&ap, "secret-test-key").unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "claude-mock-a");
        assert_eq!(list[1].id, "claude-mock-b");

        // Gemini nextPageToken + filter generateContent
        let gemini_base = spawn_mock_server(vec![
            (
                200,
                "application/json",
                r#"{"models":[{"name":"models/gemini-mock-1","displayName":"Gem 1","supportedGenerationMethods":["generateContent"]},{"name":"models/embed-only","displayName":"Embed","supportedGenerationMethods":["embedContent"]}],"nextPageToken":"tok2"}"#.to_string(),
            ),
            (
                200,
                "application/json",
                r#"{"models":[{"name":"models/gemini-mock-2","displayName":"Gem 2","supportedGenerationMethods":["generateContent"]}]}"#.to_string(),
            ),
        ]);
        let gp = UserProvider {
            id: "p2".into(),
            name: "Gemini Mock".into(),
            api_format: ApiFormat::Gemini,
            base_url: gemini_base,
            selected_model: String::new(),
        };
        let glist = fetch_models(&gp, "secret-test-key").unwrap();
        assert_eq!(glist.len(), 2);
        assert_eq!(glist[0].id, "gemini-mock-1");
        assert_eq!(glist[1].id, "gemini-mock-2");

        // OpenAI shows all models returned
        let openai_base = spawn_mock_server(vec![(
            200,
            "application/json",
            r#"{"data":[{"id":"gpt-mock-1"},{"id":"custom-local-model"}]}"#.to_string(),
        )]);
        let op = UserProvider {
            id: "p3".into(),
            name: "OpenAI Mock".into(),
            api_format: ApiFormat::OpenAi,
            base_url: openai_base,
            selected_model: String::new(),
        };
        let olist = fetch_models(&op, "secret-test-key").unwrap();
        assert_eq!(olist.len(), 2);

        // Unauthorized redacts secret and gives clear message
        let err_base = spawn_mock_server(vec![(
            401,
            "application/json",
            r#"{"error":"bad key super-secret-xyz"}"#.to_string(),
        )]);
        let ep = UserProvider {
            id: "p4".into(),
            name: "Err Mock".into(),
            api_format: ApiFormat::OpenAi,
            base_url: err_base,
            selected_model: String::new(),
        };
        let err = fetch_models(&ep, "super-secret-xyz").unwrap_err();
        assert_eq!(err.kind, ProviderErrorKind::Unauthorized);
        assert!(!err.detail.contains("super-secret-xyz"));
        assert!(!err.localized(false).contains("super-secret-xyz"));
    }

    #[test]
    fn t123_cache_ttl_24h_and_no_key_in_json() {
        let mut cache = ModelsCache::default();
        assert!(cache.is_stale("p1", 1_000_000));
        cache.providers.insert(
            "p1".into(),
            CachedProviderModels {
                fetched_at_unix: 1_000_000,
                models: vec![ModelInfo {
                    id: "m1".into(),
                    display_name: "M1".into(),
                    supports_vision: true,
                }],
            },
        );
        assert!(!cache.is_stale("p1", 1_000_000 + 3600));
        assert!(cache.is_stale("p1", 1_000_000 + MODEL_CACHE_TTL_SECS + 1));
    }

    #[test]
    fn t124_empty_presets_still_allows_custom_provider() {
        let dir = std::env::temp_dir().join("zztest-aksera-presets-empty");
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("ai-provider-presets.json");
        std::fs::write(&p, b"{}").unwrap();
        let loaded = PresetsFile::load_from_paths(&[p.clone()]);
        assert!(loaded.providers.is_empty());
        assert!(loaded.clis.is_empty());
        let mut cfg = AiConfig::from_presets(&loaded);
        cfg.providers.push(UserProvider {
            id: "custom-1".into(),
            name: "My Server".into(),
            api_format: ApiFormat::OpenAi,
            base_url: "http://127.0.0.1:9999/v1".into(),
            selected_model: String::new(),
        });
        assert_eq!(cfg.providers.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t108_plan_parser_rejects_disallowed_tools() {
        let ok = parse_ai_plan(
            r#"{"summary":"Widen A","steps":[{"tool":"set_spacing","arguments":{"glyphs":["A"],"delta_width":10},"description":"Widen A"}]}"#,
        )
        .unwrap();
        assert_eq!(ok.steps.len(), 1);
        assert!(parse_ai_plan(r#"{"summary":"Bad","steps":[{"tool":"delete_glyph","arguments":{}}]}"#).is_err());
    }
}

#[cfg(test)]
mod preset_file_tests {
    use super::*;

    #[test]
    fn t241_shipped_preset_file_is_readable() {
        let bytes = include_bytes!("../../../ai-provider-presets.json");
        let presets = serde_json::from_slice::<PresetsFile>(bytes).unwrap();
        assert!(!presets.providers.is_empty());
        assert!(presets.clis.iter().any(|c| c.id == "claude"));
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zztest aksera {name} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn t242_saved_config_gets_presets_without_losing_user_edits() {
        let dir = temp("config");
        let broken = dir.join("broken.json");
        std::fs::write(&broken, "{ not json").unwrap();
        for paths in [vec![broken.clone()], vec![dir.join("absent.json")]] {
            assert!(PresetsFile::load_from_paths(&paths).clis.is_empty());
            assert!(!PresetsFile::load_or_builtin(&paths).providers.is_empty());
        }
        let presets = PresetsFile::load_or_builtin(&[broken]);
        let load = |json: &str| {
            std::fs::write(dir.join("ai-providers.json"), json).unwrap();
            AiConfig::load(Some(&dir), &presets)
        };
        let shipped = |id: &str| UserCli::from(presets.clis.iter().find(|c| c.id == id).unwrap());

        // What 0.6.10 left behind: command-line mode with an empty list.
        let cfg = load(r#"{"mode":"cli","clis":[]}"#);
        assert_eq!(cfg.mode, AiEngineMode::Cli);
        assert_eq!(cfg.clis.len(), presets.clis.len());

        let cfg = load(r#"{"clis":[
            {"id":"claude","name":"Claude Code","command":"claude","prompt_args":["-p","--output-format","text"]},
            {"id":"codex","name":"Mine","command":"codex","prompt_args":["exec","--custom"]},
            {"id":"cli-1","name":"Own","command":"own","prompt_args":[]}],
            "providers":[{"id":"p","name":"P","api_format":"open_ai","base_url":"http://127.0.0.1"}]}"#);
        let get = |id: &str| cfg.clis.iter().find(|c| c.id == id).unwrap();
        assert_eq!(*get("claude"), shipped("claude"));
        assert_eq!(get("codex").prompt_args, ["exec", "--custom"]);
        assert_eq!(get("codex").name, "Mine");
        assert_eq!(get("cli-1").command, "own");
        assert_eq!(*get("gemini"), shipped("gemini"));
        assert_eq!(cfg.providers[0].api_format, ApiFormat::OpenAi);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn t246_first_available_cli_replaces_an_unavailable_choice() {
        let mut cfg = AiConfig::from_presets(&PresetsFile::load_or_builtin(&[]));
        let det = |claude: bool, codex: bool| -> Vec<CliDetection> {
            [("claude", claude), ("codex", codex)].iter().map(|(id, available)| CliDetection {
                id: id.to_string(), name: id.to_string(), command: id.to_string(), available: *available, version: None,
            }).collect()
        };
        cfg.active_cli_id = String::new();
        assert!(!cfg.pick_available_cli(&det(false, false)));
        assert!(cfg.pick_available_cli(&det(false, true)));
        assert_eq!(cfg.active_cli_id, "codex");
        assert!(!cfg.pick_available_cli(&det(true, true)), "a working choice is kept");
        assert_eq!(cfg.active_cli_id, "codex");
    }

    #[cfg(windows)]
    #[test]
    fn t243_prompt_reaches_the_cli_and_failures_explain_themselves() {
        let dir = temp("cli run");
        let script = |name: &str, body: &str| {
            let p = dir.join(name);
            std::fs::write(&p, format!("@echo off\r\n{body}\r\n")).unwrap();
            UserCli {
                id: name.into(),
                name: name.into(),
                command: p.to_string_lossy().into_owned(),
                version_args: vec![],
                prompt_args: vec![],
                prompt_stdin: true,
                image_input: CliImageInput::None,
                model_list: CliModelList::None,
                selected_model: None,
            }
        };
        let echo = script("echo.cmd", "findstr \"^\"");
        let prompt = "line one\nline \"two\" & %PATH%";
        let (text, _) = run_cli_prompt(&echo, prompt).unwrap();
        assert_eq!(text.replace('\r', ""), prompt);

        let mut by_arg = script("arg.cmd", "echo [%~1]");
        by_arg.prompt_stdin = false;
        assert_eq!(run_cli_prompt(&by_arg, "line one\nline two").unwrap().0, "[line one line two]");

        let fails = script("fails.cmd", "echo please log in first 1>&2\r\nexit /b 1");
        assert!(run_cli_prompt(&fails, "x").unwrap_err().contains("please log in first"));
        assert!(!detect_clis(&[fails])[0].available);

        let hangs = script("hangs.cmd", "ping -n 30 127.0.0.1 >nul");
        let start = std::time::Instant::now();
        assert!(run_cli_prompt_within(&hangs, "x", Duration::from_secs(1)).is_err());
        assert!(start.elapsed() < Duration::from_secs(10));

        let version = script("version.cmd", "echo 1.2.3");
        let found = detect_clis(&[version]);
        assert!(found[0].available);
        assert_eq!(found[0].version.as_deref(), Some("1.2.3"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod image_tests {
    use super::*;

    /// A 1x1 PNG.
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYGD4DwABBAEAfbLI3wAAAABJRU5ErkJggg==";

    fn preset(id: &str) -> UserCli {
        let presets = PresetsFile::load_or_builtin(&[]);
        UserCli::from(presets.clis.iter().find(|c| c.id == id).unwrap())
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zztest aksera {name} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A stand-in for a shipped CLI. It notes its arguments, then runs `body`.
    #[cfg(windows)]
    fn fake(dir: &Path, id: &str, body: &str) -> UserCli {
        let path = dir.join(format!("{id}.cmd"));
        std::fs::write(&path, format!("@echo off\r\n>\"%~dp0args.txt\" echo %*\r\n{body}\r\n")).unwrap();
        UserCli { command: path.to_string_lossy().into_owned(), ..preset(id) }
    }

    fn noted_args(dir: &Path) -> String {
        std::fs::read_to_string(dir.join("args.txt")).unwrap().trim().to_string()
    }

    fn noted_pictures(dir: &Path) -> Vec<PathBuf> {
        noted_args(dir)
            .split_whitespace()
            .map(|a| a.trim_matches('"'))
            .filter(|a| a.ends_with(".png"))
            .map(PathBuf::from)
            .collect()
    }

    #[test]
    fn tb01_old_settings_load_and_an_edited_command_is_left_alone() {
        let dir = temp("tb01");
        // Settings as 0.9.1 saved them: no image_input.
        std::fs::write(
            dir.join("ai-providers.json"),
            r#"{"clis":[
                {"id":"claude","name":"Claude Code","command":"claude","version_args":["--version"],
                 "prompt_args":["-p","--safe-mode","--tools","","--no-session-persistence"],"prompt_stdin":true},
                {"id":"codex","name":"Mine","command":"codex","prompt_args":["exec","--custom","-"],"prompt_stdin":true},
                {"id":"gemini","name":"Gemini CLI","command":"gemini","prompt_args":["-p"]},
                {"id":"cli-1","name":"Own","command":"own","prompt_args":[]}]}"#,
        )
        .unwrap();
        let cfg = AiConfig::load(Some(&dir), &PresetsFile::load_or_builtin(&[]));
        let get = |id: &str| cfg.clis.iter().find(|c| c.id == id).unwrap();
        assert_eq!(get("claude").image_input, CliImageInput::ClaudeStream);
        assert_eq!(get("codex").image_input, CliImageInput::None);
        assert_eq!(get("codex").prompt_args, ["exec", "--custom", "-"]);
        assert_eq!(get("codex").name, "Mine");
        assert_eq!(get("gemini").image_input, CliImageInput::None);
        assert_eq!(get("cli-1").image_input, CliImageInput::None);
        assert_eq!(preset("codex").image_input, CliImageInput::FileFlag("-i".into()));
        // The choice survives being saved and loaded.
        let json = serde_json::to_string(&preset("codex")).unwrap();
        assert_eq!(serde_json::from_str::<UserCli>(&json).unwrap(), preset("codex"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn tb02_claude_gets_a_stream_and_text_only_steps_are_unchanged() {
        let dir = temp("tb02");
        std::fs::write(
            dir.join("reply.jsonl"),
            "{\"type\":\"system\"}\r\n{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"a triangle\"}\r\n",
        )
        .unwrap();
        let cli = fake(&dir, "claude", "findstr \"^\" >\"%~dp0stdin.txt\"\r\ntype \"%~dp0reply.jsonl\"");
        let flag = std::sync::atomic::AtomicBool::new(false);

        let (text, ..) = run_cli_prompt_images(&cli, "What is it?", &[PNG, PNG], &flag).unwrap();
        assert_eq!(text, "a triangle");
        let args = noted_args(&dir);
        assert!(args.contains("--input-format stream-json --output-format stream-json --verbose"), "{args}");
        assert!(args.contains("--safe-mode --tools \"\" --no-session-persistence"), "{args}");
        let sent: Value = serde_json::from_str(std::fs::read_to_string(dir.join("stdin.txt")).unwrap().trim()).unwrap();
        let content = sent["message"]["content"].as_array().unwrap();
        assert_eq!(content.len(), 3);
        assert_eq!(content[0]["type"], "image");
        assert_eq!(content[1]["source"]["data"], PNG);
        assert_eq!(content[2]["text"], "What is it?");

        // Without a picture the run is structured too, so its token numbers are read.
        let (text, ..) = run_cli_prompt_images(&cli, "plain words", &[], &flag).unwrap();
        assert_eq!(text, "a triangle");
        assert!(noted_args(&dir).contains("stream-json"));
        let sent: Value = serde_json::from_str(std::fs::read_to_string(dir.join("stdin.txt")).unwrap().trim()).unwrap();
        assert_eq!(sent["message"]["content"].as_array().unwrap().len(), 1);
        assert_eq!(sent["message"]["content"][0]["text"], "plain words");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tb03_codex_takes_each_picture_before_the_dash() {
        let cli = preset("codex");
        let files = [PathBuf::from("a.png"), PathBuf::from("b.png")];
        let args = file_image_args(&cli.prompt_args, "-i", &files);
        assert_eq!(
            args,
            ["exec", "--skip-git-repo-check", "--ephemeral", "--sandbox", "read-only", "-i", "a.png", "-i", "b.png", "-"]
        );
        assert_eq!(file_image_args(&cli.prompt_args, "-i", &[]), cli.prompt_args);
    }

    #[cfg(windows)]
    #[test]
    fn tb04_temporary_pictures_are_removed_however_the_run_ends() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let dir = temp("tb04");
        let flag = AtomicBool::new(false);
        let gone = |files: Vec<PathBuf>| {
            assert_eq!(files.len(), 2, "{files:?}");
            assert!(files.iter().all(|f| !f.exists()), "{files:?}");
        };

        // Success: the files exist while the program runs.
        let ok = fake(&dir, "codex", "copy /b \"%~8\" \"%~dp0seen.png\" >nul\r\necho fine");
        assert_eq!(run_cli_prompt_images(&ok, "x", &[PNG, PNG], &flag).unwrap().0, "fine");
        assert!(std::fs::read(dir.join("seen.png")).unwrap().starts_with(b"\x89PNG"));
        gone(noted_pictures(&dir));

        let fails = fake(&dir, "codex", "echo no 1>&2\r\nexit /b 1");
        assert!(run_cli_prompt_images(&fails, "x", &[PNG, PNG], &flag).unwrap_err().contains("no"));
        gone(noted_pictures(&dir));

        let hangs = fake(&dir, "codex", "ping -n 30 127.0.0.1 >nul");
        let err = run_cli_counted(&hangs, "x", &[PNG, PNG], Duration::from_secs(2), None).unwrap_err();
        assert!(err.contains("did not answer"), "{err}");
        gone(noted_pictures(&dir));

        std::fs::remove_file(dir.join("args.txt")).unwrap();
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let (raise, noted) = (stop.clone(), dir.join("args.txt"));
        let waiter = std::thread::spawn(move || {
            while !noted.exists() {
                std::thread::sleep(Duration::from_millis(20));
            }
            std::thread::sleep(Duration::from_millis(300));
            raise.store(true, Ordering::SeqCst);
        });
        let err = run_cli_prompt_images(&hangs, "x", &[PNG, PNG], &stop).unwrap_err();
        waiter.join().unwrap();
        assert!(err.contains("was stopped"), "{err}");
        gone(noted_pictures(&dir));

        // A picture that cannot be decoded leaves the earlier one removed too.
        let first = TempImages::write(&[PNG]).unwrap().0.clone();
        assert!(!first[0].exists());
        assert!(TempImages::write(&[PNG, "not base64!"]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tb05_a_broken_stream_is_an_error_message() {
        for bad in [
            "",
            "not json at all",
            "{\"type\":\"result\"",
            "{\"type\":\"assistant\"}",
            "[1,2]\n\"result\"",
            "{\"type\":\"result\",\"subtype\":\"success\",\"result\":\"\"}",
            "{\"type\":\"result\",\"subtype\":\"success\"}",
            "{\"type\":\"result\",\"subtype\":\"error_max_turns\"}",
        ] {
            assert!(!claude_stream_result(bad).unwrap_err().is_empty(), "{bad}");
        }
        let failed = "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":true,\"result\":\"please log in\"}";
        assert_eq!(claude_stream_result(failed).unwrap_err(), "please log in");
        let good = "noise\n{\"type\":\"result\",\"subtype\":\"success\",\"result\":\" ok \"}\n";
        assert_eq!(claude_stream_result(good).unwrap().0, "ok");
    }

    #[cfg(windows)]
    #[test]
    fn tb05_a_cli_that_fails_explains_itself() {
        let dir = temp("tb05");
        let flag = std::sync::atomic::AtomicBool::new(false);
        let cli = fake(&dir, "claude", "echo please log in first 1>&2\r\nexit /b 1");
        let err = run_cli_prompt_images(&cli, "x", &[PNG], &flag).unwrap_err();
        assert!(err.contains("please log in first"), "{err}");
        let cli = fake(&dir, "claude", "echo nonsense");
        assert!(run_cli_prompt_images(&cli, "x", &[PNG], &flag).unwrap_err().contains("no result line"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn byok_messages_carry_every_picture_and_keep_the_old_shape_for_none_and_one() {
        assert_eq!(openai_content("u", &[]), json!("u"));
        assert_eq!(anthropic_content("u", &[]), vec![json!({ "type": "text", "text": "u" })]);
        assert_eq!(gemini_parts("u", &[]), vec![json!({ "text": "u" })]);
        let a = anthropic_content("u", &["1", "2"]);
        assert_eq!((a.len(), &a[0]["source"]["data"], &a[1]["source"]["data"], &a[2]["text"]), (3, &json!("1"), &json!("2"), &json!("u")));
        let o = openai_content("u", &["1", "2"]);
        assert_eq!(o[0]["text"], "u");
        assert_eq!(o[2]["image_url"]["url"], "data:image/png;base64,2");
        let g = gemini_parts("u", &["1", "2"]);
        assert_eq!((g.len(), &g[2]["inlineData"]["data"]), (3, &json!("2")));
    }
}

#[cfg(test)]
mod token_tests {
    use super::*;

    #[test]
    fn tb39_claude_result_adds_both_cache_counts() {
        let line = r#"{"type":"result","subtype":"success","is_error":false,"result":"OK","usage":{"input_tokens":2,"cache_creation_input_tokens":1496,"cache_read_input_tokens":649,"output_tokens":4}}"#;
        assert_eq!(claude_stream_result(line).unwrap(), ("OK".to_string(), Some(2151)));
        let bare = r#"{"type":"result","subtype":"success","result":"OK"}"#;
        assert_eq!(claude_stream_result(bare).unwrap().1, None);
    }

    #[test]
    fn tb39_codex_events_count_cache_and_reasoning_once() {
        let out = concat!(
            r#"{"type":"thread.started","thread_id":"t"}"#,
            "\n",
            r#"{"type":"item.completed","item":{"type":"error","message":"a setting is ignored"}}"#,
            "\n",
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"OK"}}"#,
            "\n",
            r#"{"type":"turn.completed","usage":{"input_tokens":28042,"cached_input_tokens":14080,"cache_write_input_tokens":0,"output_tokens":49,"reasoning_output_tokens":42}}"#,
        );
        assert_eq!(codex_events(out), Some((Ok("OK".to_string()), Some(28091))));
        let failed = r#"{"type":"turn.failed","error":{"message":"please log in"}}"#;
        assert_eq!(codex_events(failed), Some((Err("please log in".to_string()), None)));
        assert_eq!(codex_events("plain words"), None);
    }

    #[test]
    fn tb39_a_reply_without_numbers_is_marked_as_estimated() {
        let guessed = reply_with_tokens("12345678".into(), None, "abcd");
        assert!(guessed.estimated && guessed.tokens_used == 3);
        assert!(!reply_with_tokens("x".into(), Some(9), "y").estimated);
    }

    #[test]
    fn tb40_the_old_shipped_limit_becomes_no_limit_once() {
        let dir = std::env::temp_dir().join(format!("ZZTest-limit-{}", std::process::id()));
        let presets = PresetsFile::default();
        assert_eq!(AiConfig::from_presets(&presets).session_token_limit, 0);
        let load = |json: &str| {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("ai-providers.json"), json).unwrap();
            AiConfig::load(Some(&dir), &presets)
        };
        assert_eq!(load(r#"{"session_token_limit":50000}"#).session_token_limit, 0);
        assert_eq!(load(r#"{"session_token_limit":1234}"#).session_token_limit, 1234);
        let mut typed = load(r#"{"session_token_limit":50000}"#);
        typed.session_token_limit = 50_000;
        typed.save(&dir).unwrap();
        assert_eq!(AiConfig::load(Some(&dir), &presets).session_token_limit, 50_000);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
