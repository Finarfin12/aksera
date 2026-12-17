use font_editor_agent::{
    CommandEntry, ExecutionPolicy, FontHost, FontMeta, GlyphEntry, PermissionLevel, execute_tool,
};
use font_editor_core::{Glyph, KerningModel};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

#[derive(Deserialize)]
struct PipeRequest {
    token: String,
    tool: String,
    #[serde(default)]
    arguments: Value,
}

#[derive(Serialize)]
struct PipeResponse {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    summary: Option<String>,
}

pub struct PendingMcpCall {
    pub tool: String,
    pub arguments: Value,
    pub reply: mpsc::Sender<Result<(Value, String), String>>,
}

pub struct McpBridge {
    pub pipe_name: String,
    pub token_path: PathBuf,
    pub rx: mpsc::Receiver<PendingMcpCall>,
    stop: Arc<AtomicBool>,
}

impl Drop for McpBridge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = std::fs::remove_file(&self.token_path);
    }
}

pub fn default_pipe_name() -> String {
    if let Ok(p) = std::env::var("AKSERA_MCP_PIPE") {
        if !p.trim().is_empty() {
            return p;
        }
    }
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "user".to_string());
    let clean: String = user
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    format!(r"\\.\pipe\aksera-mcp-{clean}")
}

pub fn token_file_path(root: Option<&Path>) -> Option<PathBuf> {
    if let Ok(p) = std::env::var("AKSERA_MCP_TOKEN_FILE") {
        if !p.trim().is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    root.map(|r| r.join("mcp-token"))
}

fn generate_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("token rng: {e}"))?;
    let mut s = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    Ok(s)
}

impl McpBridge {
    pub fn start(pipe_name: String, token_path: PathBuf) -> Result<Self, String> {
        let token = generate_token()?;
        if let Some(parent) = token_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("token dir: {e}"))?;
        }
        std::fs::write(&token_path, &token).map_err(|e| format!("token write: {e}"))?;

        let (tx, rx) = mpsc::channel::<PendingMcpCall>();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let pipe_bg = pipe_name.clone();

        std::thread::Builder::new()
            .name("aksera-mcp-pipe".into())
            .spawn(move || {
                run_pipe_loop(&pipe_bg, &token, &tx, &stop_bg);
            })
            .map_err(|e| format!("pipe thread: {e}"))?;

        Ok(Self {
            pipe_name,
            token_path,
            rx,
            stop,
        })
    }
}

#[cfg(windows)]
fn run_pipe_loop(
    pipe_name: &str,
    expected_token: &str,
    tx: &mpsc::Sender<PendingMcpCall>,
    stop: &AtomicBool,
) {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{FromRawHandle, RawHandle};

    const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
    const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
    const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
    const PIPE_WAIT: u32 = 0x0000_0000;
    const INVALID_HANDLE_VALUE: isize = -1;
    const ERROR_PIPE_CONNECTED: u32 = 535;

    unsafe extern "system" {
        fn CreateNamedPipeW(
            lpName: *const u16,
            dwOpenMode: u32,
            dwPipeMode: u32,
            nMaxInstances: u32,
            nOutBufferSize: u32,
            nInBufferSize: u32,
            nDefaultTimeOut: u32,
            lpSecurityAttributes: *const std::ffi::c_void,
        ) -> RawHandle;
        fn ConnectNamedPipe(hNamedPipe: RawHandle, lpOverlapped: *mut std::ffi::c_void) -> i32;
        fn DisconnectNamedPipe(hNamedPipe: RawHandle) -> i32;
        fn FlushFileBuffers(hFile: RawHandle) -> i32;
        fn GetLastError() -> u32;
    }

    let wide: Vec<u16> = std::ffi::OsStr::new(pipe_name)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    while !stop.load(Ordering::Relaxed) {
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                16,
                65536,
                65536,
                0,
                std::ptr::null(),
            )
        };
        if handle as isize == INVALID_HANDLE_VALUE {
            std::thread::sleep(std::time::Duration::from_millis(100));
            continue;
        }
        let ok = unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) };
        let err = unsafe { GetLastError() };
        if ok == 0 && err != ERROR_PIPE_CONNECTED {
            drop(unsafe { std::fs::File::from_raw_handle(handle) });
            continue;
        }
        if stop.load(Ordering::Relaxed) {
            unsafe { DisconnectNamedPipe(handle) };
            drop(unsafe { std::fs::File::from_raw_handle(handle) });
            break;
        }

        // Wrap handle in File for safe Read/Write, then disconnect before File drops.
        let mut file = unsafe { std::fs::File::from_raw_handle(handle) };
        let mut line = String::new();
        let read_res = {
            let mut reader = BufReader::new(&mut file);
            reader.read_line(&mut line)
        };
        let resp = match read_res {
            Ok(0) => PipeResponse {
                ok: false,
                result: None,
                error: Some("Empty request".to_string()),
                summary: None,
            },
            Ok(_) => match serde_json::from_str::<PipeRequest>(&line) {
                Ok(req) => {
                    if !constant_time_eq(req.token.as_bytes(), expected_token.as_bytes()) {
                        PipeResponse {
                            ok: false,
                            result: None,
                            error: Some("Unauthorized: invalid or missing MCP token.".to_string()),
                            summary: None,
                        }
                    } else {
                        let (rtx, rrx) = mpsc::channel();
                        if tx
                            .send(PendingMcpCall {
                                tool: req.tool,
                                arguments: req.arguments,
                                reply: rtx,
                            })
                            .is_err()
                        {
                            PipeResponse {
                                ok: false,
                                result: None,
                                error: Some("Application is closing.".to_string()),
                                summary: None,
                            }
                        } else {
                            match rrx.recv_timeout(std::time::Duration::from_secs(60)) {
                                Ok(Ok((val, summary))) => PipeResponse {
                                    ok: true,
                                    result: Some(val),
                                    error: None,
                                    summary: Some(summary),
                                },
                                Ok(Err(msg)) => PipeResponse {
                                    ok: false,
                                    result: None,
                                    error: Some(msg),
                                    summary: None,
                                },
                                Err(_) => PipeResponse {
                                    ok: false,
                                    result: None,
                                    error: Some("Application did not respond in time.".to_string()),
                                    summary: None,
                                },
                            }
                        }
                    }
                }
                Err(e) => PipeResponse {
                    ok: false,
                    result: None,
                    error: Some(format!("Invalid JSON request: {e}")),
                    summary: None,
                },
            },
            Err(e) => PipeResponse {
                ok: false,
                result: None,
                error: Some(format!("Pipe read error: {e}")),
                summary: None,
            },
        };

        if let Ok(mut out) = serde_json::to_string(&resp) {
            out.push('\n');
            let _ = file.write_all(out.as_bytes());
            let _ = file.flush();
        }
        unsafe {
            FlushFileBuffers(handle);
            DisconnectNamedPipe(handle);
        }
        drop(file);
    }
}

#[cfg(not(windows))]
fn run_pipe_loop(
    _pipe_name: &str,
    _expected_token: &str,
    _tx: &mpsc::Sender<PendingMcpCall>,
    _stop: &AtomicBool,
) {
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn handle_agent_call(
    app: &mut super::EditorApp,
    permission: PermissionLevel,
    tool: &str,
    arguments: Value,
) -> Result<(Value, String), String> {
    let policy = ExecutionPolicy {
        permission,
        pro: app.stage.settings.pro,
        ui_blocked: app.stage.tour_active || app.stage.preferences_open || app.stage.help.is_some(),
        tokens_used: 0,
        token_limit: 0,
    };
    match execute_tool(app, &policy, tool, arguments) {
        Ok(out) => {
            if let Some(label) = out.undo_label.as_deref() {
                app.notify(label.to_string());
            }
            Ok((out.result, out.summary))
        }
        Err(e) => Err(e.message),
    }
}

impl FontHost for super::EditorApp {
    fn font_meta(&self) -> FontMeta {
        let info = &self.stage.info;
        FontMeta {
            family_name: info.family.clone(),
            style_name: info.style.clone(),
            upm: self.document.upm(),
            ascender: info.metrics[0],
            cap_height: info.metrics[1],
            x_height: info.metrics[2],
            descender: info.metrics[3],
        }
    }

    fn list_glyphs(&self) -> Vec<GlyphEntry> {
        self.document
            .names()
            .into_iter()
            .map(|name| {
                let g = self.get_named_glyph_model(&name).unwrap_or_default();
                let ch = self.document.char_of(&name);
                let cat = match ch {
                    Some(c) if c.is_ascii_uppercase() => "upper",
                    Some(c) if c.is_ascii_lowercase() => "lower",
                    Some(c) if c.is_ascii_digit() => "digits",
                    Some(c) if c.is_ascii_punctuation() || c.is_ascii_graphic() => "punct",
                    _ => "other",
                };
                GlyphEntry {
                    name,
                    unicode: ch.map(|c| c as u32),
                    category: cat.to_string(),
                    filled: g.node_count() > 0 || !g.components.is_empty(),
                    width: g.width,
                }
            })
            .collect()
    }

    fn resolve_char(&self, ch: char) -> Option<String> {
        self.document.find_char(ch)
    }

    fn get_glyph(&self, name: &str) -> Option<Glyph> {
        self.get_named_glyph_model(name)
    }

    fn get_resolved_glyph(&self, name: &str) -> Option<Glyph> {
        self.resolved_model(name)
    }

    fn set_glyph(&mut self, name: &str, glyph: Glyph) -> Result<(), String> {
        self.set_named_glyph_model(name, glyph);
        Ok(())
    }

    fn kerning_model(&self) -> KerningModel {
        self.document.kerning_model()
    }

    fn set_kerning_model(&mut self, model: KerningModel) -> Result<(), String> {
        self.document.apply_kerning_model(&model)?;
        self.spacing.kern_model = model;
        Ok(())
    }

    fn ai_commands(&self, pro: bool) -> Vec<CommandEntry> {
        super::commands::COMMANDS
            .iter()
            .filter(|c| c.ai && super::commands::available(c, pro))
            .map(|c| CommandEntry {
                id: c.id.to_string(),
                title: super::commands::plain(c.key).to_string(),
                shortcut: self.shortcut(c),
                pro: c.pro,
            })
            .collect()
    }

    fn run_ai_command(&mut self, id: &str) -> Result<String, String> {
        let cmd = super::commands::COMMANDS
            .iter()
            .find(|c| c.id == id && c.ai)
            .ok_or_else(|| format!("Command '{id}' is not AI-safe."))?;
        if !super::commands::available(cmd, self.stage.settings.pro) {
            return Err(format!("Command '{id}' requires Pro mode."));
        }
        self.dispatch(id);
        Ok(self.status.clone())
    }

    fn begin_ai_undo(&mut self) -> Value {
        if self.stage.ai_undo_depth == 0 {
            let proj = self.snapshot();
            self.stage.held = Some(proj);
        }
        self.stage.ai_undo_depth += 1;
        json!({})
    }

    fn commit_ai_undo(&mut self, _snapshot: Value, label: &str) {
        if self.stage.ai_undo_depth > 0 {
            self.stage.ai_undo_depth -= 1;
        }
        if self.stage.ai_undo_depth == 0 {
            if let Some(before) = self.stage.held.take() {
                self.record_project(before);
            }
            let localized = super::ai_ui::localize_undo_label(label, super::text::english());
            self.notify(localized);
        }
    }

    fn check_ignore_for(&self, name: &str) -> Vec<String> {
        self.document.check_ignore(name)
    }

    fn create_glyph(&mut self, name: &str, unicode: Option<u32>, width: f64) -> Result<(), String> {
        let ch = unicode.and_then(char::from_u32);
        self.document.create_empty_glyph(name, ch, width)?;
        self.stage.metadata_dirty = true;
        self.check.mark_dirty(name);
        Ok(())
    }
}

impl super::EditorApp {
    pub(super) fn poll_mcp_requests(&mut self, ctx: &eframe::egui::Context) {
        let mut pending = Vec::new();
        if let Some(bridge) = &self.mcp_bridge {
            while let Ok(req) = bridge.rx.try_recv() {
                pending.push(req);
            }
        }
        if pending.is_empty() {
            return;
        }
        let perm = self.ai_permission;
        for req in pending {
            let is_write = font_editor_agent::find_tool(&req.tool).is_some_and(|t| t.is_write);
            if perm == PermissionLevel::Ask && is_write {
                let (summary, before_preview, after_preview) =
                    super::ai_ui::build_permission_preview(self, &req.tool, &req.arguments);
                self.ai.pending_permission = Some(super::ai_ui::PendingPermission {
                    tool: req.tool,
                    arguments: req.arguments,
                    summary,
                    before_preview,
                    after_preview,
                    origin: super::ai_ui::PendingOrigin::Mcp(req.reply),
                });
                continue;
            }
            let tool_name = req.tool.clone();
            let args_for_log = req.arguments.clone();
            let res = handle_agent_call(self, perm, &req.tool, req.arguments);
            let status = if res.is_ok() { "OK" } else { "Denied/Error" };
            let summary = match &res {
                Ok(_) => super::ai_ui::localized_tool_action_summary(
                    &tool_name,
                    &args_for_log,
                    super::text::english(),
                ),
                Err(e) => e.clone(),
            };
            self.ai_log_activity(&tool_name, &summary, status, 0);
            let _ = req.reply.send(res);
        }
        ctx.request_repaint();
    }
}
