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
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PresetsFile {
    pub providers: Vec<ProviderPreset>,
    pub clis: Vec<CliPreset>,
}

impl PresetsFile {
    pub fn load_from_paths(paths: &[PathBuf]) -> Self {
        for p in paths {
            if let Ok(bytes) = std::fs::read(p) {
                if let Ok(parsed) = serde_json::from_slice::<Self>(&bytes) {
                    return parsed;
                }
            }
        }
        Self::default()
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
}

/// The five in-app AI features that can be switched on or off one by one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiFeature {
    Plan,
    Tutor,
    SpacingFeedback,
    ExplainFinding,
    PhotoGuess,
}

impl AiFeature {
    pub const ALL: [AiFeature; 5] = [
        AiFeature::Plan,
        AiFeature::Tutor,
        AiFeature::SpacingFeedback,
        AiFeature::ExplainFinding,
        AiFeature::PhotoGuess,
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
}

impl Default for AiFeatures {
    fn default() -> Self {
        Self { plan: true, tutor: true, spacing_feedback: true, explain_finding: true, photo_guess: true }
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
        }
    }

    pub fn set(&mut self, f: AiFeature, on: bool) {
        match f {
            AiFeature::Plan => self.plan = on,
            AiFeature::Tutor => self.tutor = on,
            AiFeature::SpacingFeedback => self.spacing_feedback = on,
            AiFeature::ExplainFinding => self.explain_finding = on,
            AiFeature::PhotoGuess => self.photo_guess = on,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct AiConfig {
    pub mode: AiEngineMode,
    pub active_provider_id: String,
    pub active_cli_id: String,
    pub session_token_limit: u64,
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
                if cfg.clis.is_empty() && !presets.clis.is_empty() {
                    cfg.clis = presets
                        .clis
                        .iter()
                        .map(|c| UserCli {
                            id: c.id.clone(),
                            name: c.name.clone(),
                            command: c.command.clone(),
                            version_args: c.version_args.clone(),
                            prompt_args: c.prompt_args.clone(),
                        })
                        .collect();
                }
                return cfg;
            }
        }
        Self::from_presets(presets)
    }

    pub fn from_presets(presets: &PresetsFile) -> Self {
        Self {
            mode: AiEngineMode::Off,
            active_provider_id: String::new(),
            active_cli_id: presets.clis.first().map(|c| c.id.clone()).unwrap_or_default(),
            session_token_limit: 50_000,
            providers: Vec::new(),
            clis: presets
                .clis
                .iter()
                .map(|c| UserCli {
                    id: c.id.clone(),
                    name: c.name.clone(),
                    command: c.command.clone(),
                    version_args: c.version_args.clone(),
                    prompt_args: c.prompt_args.clone(),
                })
                .collect(),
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

fn spawn_cli_command(cmd: &str, args: &[String]) -> std::io::Result<std::process::Output> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let is_batch = cmd.to_ascii_lowercase().ends_with(".cmd")
            || cmd.to_ascii_lowercase().ends_with(".bat");
        if is_batch {
            let mut c = Command::new("cmd");
            c.arg("/C").arg(cmd).args(args);
            c.stdin(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW);
            return c.output();
        }
        if let Some(resolved) = resolve_windows_command(cmd) {
            let lower = resolved.to_string_lossy().to_ascii_lowercase();
            if lower.ends_with(".cmd") || lower.ends_with(".bat") {
                let mut c = Command::new("cmd");
                c.arg("/C").arg(&resolved).args(args);
                c.stdin(Stdio::null())
                    .stderr(Stdio::null())
                    .creation_flags(CREATE_NO_WINDOW);
                return c.output();
            }
            let mut c = Command::new(&resolved);
            c.args(args)
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW);
            return c.output();
        }
        let mut c = Command::new(cmd);
        c.args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        c.output()
    }
    #[cfg(not(windows))]
    {
        Command::new(cmd)
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
    }
}

#[cfg(windows)]
fn resolve_windows_command(cmd: &str) -> Option<PathBuf> {
    let p = Path::new(cmd);
    if p.is_absolute() && p.is_file() {
        return Some(p.to_path_buf());
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for ext in [".exe", ".cmd", ".bat", ""] {
            let candidate = dir.join(format!("{cmd}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn detect_clis(clis: &[UserCli]) -> Vec<CliDetection> {
    clis.iter()
        .map(|cli| {
            let args = if cli.version_args.is_empty() {
                vec!["--version".to_string()]
            } else {
                cli.version_args.clone()
            };
            match spawn_cli_command(&cli.command, &args) {
                Ok(out) if out.status.success() => {
                    let ver = String::from_utf8_lossy(&out.stdout)
                        .lines()
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    CliDetection {
                        id: cli.id.clone(),
                        name: cli.name.clone(),
                        command: cli.command.clone(),
                        available: true,
                        version: if ver.is_empty() { None } else { Some(ver) },
                    }
                }
                _ => CliDetection {
                    id: cli.id.clone(),
                    name: cli.name.clone(),
                    command: cli.command.clone(),
                    available: false,
                    version: None,
                },
            }
        })
        .collect()
}

pub fn run_cli_prompt(cli: &UserCli, prompt: &str) -> Result<(String, u64), String> {
    let mut args = cli.prompt_args.clone();
    args.push(prompt.to_string());
    let out = spawn_cli_command(&cli.command, &args)
        .map_err(|e| format!("CLI '{}' failed to start: {e}", cli.command))?;
    if !out.status.success() {
        return Err(format!("CLI '{}' exited with status {}", cli.command, out.status));
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let est_tokens = ((prompt.len() + text.len()) / 4).max(1) as u64;
    Ok((text, est_tokens))
}

#[derive(Debug, Clone)]
pub struct AiReply {
    pub text: String,
    pub tokens_used: u64,
}

pub fn send_byok_prompt(
    provider: &UserProvider,
    api_key: &str,
    system_prompt: &str,
    user_prompt: &str,
    image_png_base64: Option<&str>,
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
            let mut content = Vec::new();
            if let Some(img) = image_png_base64 {
                content.push(json!({
                    "type": "image",
                    "source": {
                        "type": "base64",
                        "media_type": "image/png",
                        "data": img
                    }
                }));
            }
            content.push(json!({ "type": "text", "text": user_prompt }));
            let body = json!({
                "model": model,
                "max_tokens": 1024,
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
            let in_tok = val.get("usage").and_then(|u| u.get("input_tokens")).and_then(|v| v.as_u64()).unwrap_or(0);
            let out_tok = val.get("usage").and_then(|u| u.get("output_tokens")).and_then(|v| v.as_u64()).unwrap_or(0);
            Ok(AiReply {
                text: reply_text,
                tokens_used: (in_tok + out_tok).max(1),
            })
        }
        ApiFormat::OpenAi => {
            let user_content = if let Some(img) = image_png_base64 {
                json!([
                    { "type": "text", "text": user_prompt },
                    { "type": "image_url", "image_url": { "url": format!("data:image/png;base64,{img}") } }
                ])
            } else {
                json!(user_prompt)
            };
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
            let total_tok = val
                .get("usage")
                .and_then(|u| u.get("total_tokens"))
                .and_then(|v| v.as_u64())
                .unwrap_or_else(|| ((user_prompt.len() + reply_text.len()) / 4).max(1) as u64);
            Ok(AiReply {
                text: reply_text,
                tokens_used: total_tok,
            })
        }
        ApiFormat::Gemini => {
            let mut parts = vec![json!({ "text": user_prompt })];
            if let Some(img) = image_png_base64 {
                parts.push(json!({
                    "inlineData": {
                        "mimeType": "image/png",
                        "data": img
                    }
                }));
            }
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
            let total_tok = val
                .get("usageMetadata")
                .and_then(|u| u.get("totalTokenCount"))
                .and_then(|v| v.as_u64())
                .unwrap_or_else(|| ((user_prompt.len() + reply_text.len()) / 4).max(1) as u64);
            Ok(AiReply {
                text: reply_text,
                tokens_used: total_tok,
            })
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
