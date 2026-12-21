use super::*;
use egui_phosphor::regular as ico;
use font_editor_io::{
    ExportFormat, ExportOutput, PreflightItem, PreflightKind, PreflightReport, PreflightSeverity,
    compile_document_to_ttf, encode_woff2, export_document, export_filename,
    fix_missing_notdef_and_space, preflight_check, sanitize_filename_part,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::AtomicBool,
    mpsc,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TestFontRecord {
    pub reg_value_name: String,
    pub font_path: String,
}

enum ExportBgMsg {
    Progress(f32),
    Done(Result<ExportOutput, String>),
}

pub struct ExportState {
    pub dialog_open: bool,
    pub preflight_open: bool,
    pub format: ExportFormat,
    pub dest_dir: String,
    pub overwrite_confirm: bool,
    pub preflight: Option<PreflightReport>,
    pub busy: bool,
    pub progress: f32,
    pub cancel_flag: Arc<AtomicBool>,
    rx: Option<mpsc::Receiver<ExportBgMsg>>,
    pub last_export_dir: Option<PathBuf>,
    pub browser_temp_dirs: Vec<PathBuf>,
    pub test_fonts: Vec<TestFontRecord>,
    pub state_path: Option<PathBuf>,
}

impl Drop for ExportState {
    fn drop(&mut self) {
        if let Some(p) = &self.state_path {
            uninstall_test_fonts_at(p, true);
        }
        for dir in self.browser_temp_dirs.drain(..) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

impl Default for ExportState {
    fn default() -> Self {
        Self {
            dialog_open: false,
            preflight_open: false,
            format: ExportFormat::default(),
            dest_dir: String::new(),
            overwrite_confirm: false,
            preflight: None,
            busy: false,
            progress: 0.0,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            rx: None,
            last_export_dir: None,
            browser_temp_dirs: Vec::new(),
            test_fonts: Vec::new(),
            state_path: None,
        }
    }
}

pub fn test_fonts_state_path(root: Option<&Path>) -> Option<PathBuf> {
    if let Some(r) = root {
        return Some(r.join("test-fonts.json"));
    }
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Aksera").join("test-fonts.json"))
}

pub fn local_windows_fonts_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|l| PathBuf::from(l).join("Microsoft").join("Windows").join("Fonts"))
}

pub fn load_test_font_records(path: &Path) -> Vec<TestFontRecord> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_test_font_records(path: &Path, records: &[TestFontRecord]) {
    if records.is_empty() {
        let _ = std::fs::remove_file(path);
        return;
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(records) {
        let _ = std::fs::write(path, json);
    }
}

#[cfg(windows)]
mod win_font_api {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    const HKEY_CURRENT_USER: isize = -0x7FFF_FFFF; // 0x80000001
    const KEY_SET_VALUE: u32 = 0x0002;
    const REG_SZ: u32 = 1;
    const HWND_BROADCAST: isize = 0xFFFF;
    const WM_FONTCHANGE: u32 = 0x001D;
    const SMTO_ABORTIFHUNG: u32 = 0x0002;

    unsafe extern "system" {
        fn AddFontResourceW(name: *const u16) -> i32;
        fn RemoveFontResourceW(name: *const u16) -> i32;
        fn SendMessageTimeoutW(
            hwnd: isize,
            msg: u32,
            wparam: usize,
            lparam: isize,
            flags: u32,
            timeout: u32,
            result: *mut usize,
        ) -> isize;
        fn RegCreateKeyExW(
            hkey: isize,
            subkey: *const u16,
            reserved: u32,
            class: *const u16,
            options: u32,
            sam: u32,
            sec: *const std::ffi::c_void,
            result: *mut isize,
            disp: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            hkey: isize,
            name: *const u16,
            reserved: u32,
            typ: u32,
            data: *const u8,
            cb_data: u32,
        ) -> i32;
        fn RegDeleteValueW(hkey: isize, name: *const u16) -> i32;
        fn RegCloseKey(hkey: isize) -> i32;
    }

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn fonts_subkey() -> Vec<u16> {
        to_wide(r"Software\Microsoft\Windows NT\CurrentVersion\Fonts")
    }

    pub fn broadcast_font_change() {
        let mut res: usize = 0;
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_FONTCHANGE,
                0,
                0,
                SMTO_ABORTIFHUNG,
                500,
                &mut res,
            );
        }
    }

    pub fn register_user_font(reg_value_name: &str, font_path: &Path) -> Result<(), String> {
        let path_str = font_path.to_string_lossy();
        let path_w = to_wide(&path_str);
        unsafe {
            AddFontResourceW(path_w.as_ptr());
        }
        let subkey = fonts_subkey();
        let mut hkey: isize = 0;
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                std::ptr::null(),
                0,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut hkey,
                std::ptr::null_mut(),
            )
        };
        if rc != 0 {
            return Err(format!("RegCreateKeyExW failed: {rc}"));
        }
        let val_name = to_wide(reg_value_name);
        let byte_len = (path_w.len() * 2) as u32;
        let rc2 = unsafe {
            RegSetValueExW(
                hkey,
                val_name.as_ptr(),
                0,
                REG_SZ,
                path_w.as_ptr() as *const u8,
                byte_len,
            )
        };
        unsafe {
            RegCloseKey(hkey);
        }
        if rc2 != 0 {
            return Err(format!("RegSetValueExW failed: {rc2}"));
        }
        broadcast_font_change();
        Ok(())
    }

    pub fn unregister_user_font(reg_value_name: &str, font_path: &Path) {
        let path_str = font_path.to_string_lossy();
        let path_w = to_wide(&path_str);
        unsafe {
            RemoveFontResourceW(path_w.as_ptr());
        }
        let subkey = fonts_subkey();
        let mut hkey: isize = 0;
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                std::ptr::null(),
                0,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut hkey,
                std::ptr::null_mut(),
            )
        };
        if rc == 0 {
            let val_name = to_wide(reg_value_name);
            unsafe {
                RegDeleteValueW(hkey, val_name.as_ptr());
                RegCloseKey(hkey);
            }
        }
        let _ = std::fs::remove_file(font_path);
        broadcast_font_change();
    }
}

#[cfg(not(windows))]
mod win_font_api {
    use std::path::Path;
    pub fn register_user_font(_reg_value_name: &str, _font_path: &Path) -> Result<(), String> {
        Err("Windows only".into())
    }
    pub fn unregister_user_font(_reg_value_name: &str, font_path: &Path) {
        let _ = std::fs::remove_file(font_path);
    }
}

pub fn install_test_font_to(
    ttf_bytes: &[u8],
    fonts_dir: &Path,
    state_path: &Path,
    family_with_suffix: &str,
    style: &str,
    register_in_os: bool,
) -> Result<TestFontRecord, String> {
    uninstall_test_fonts_at(state_path, register_in_os);
    std::fs::create_dir_all(fonts_dir).map_err(|e| format!("create fonts dir: {e}"))?;
    let stem = sanitize_filename_part(&format!("{family_with_suffix}-{style}"));
    let dest = fonts_dir.join(format!("Aksera-Uji-{stem}.ttf"));
    std::fs::write(&dest, ttf_bytes).map_err(|e| format!("write test font: {e}"))?;
    let reg_value_name = format!("{family_with_suffix} {style} (TrueType)");
    let rec = TestFontRecord {
        reg_value_name: reg_value_name.clone(),
        font_path: dest.to_string_lossy().into_owned(),
    };
    save_test_font_records(state_path, std::slice::from_ref(&rec));
    if register_in_os {
        win_font_api::register_user_font(&reg_value_name, &dest)?;
    }
    Ok(rec)
}

pub fn uninstall_test_fonts_at(state_path: &Path, unregister_in_os: bool) {
    let records = load_test_font_records(state_path);
    for rec in &records {
        let p = Path::new(&rec.font_path);
        if unregister_in_os {
            win_font_api::unregister_user_font(&rec.reg_value_name, p);
        } else {
            let _ = std::fs::remove_file(p);
        }
    }
    let _ = std::fs::remove_file(state_path);
}

pub fn uninstall_cleanup_in(roots: &[PathBuf], purge_user_data: bool, unregister_in_os: bool) {
    for root in roots {
        let state_path = root.join("test-fonts.json");
        uninstall_test_fonts_at(&state_path, unregister_in_os);
    }
    if purge_user_data {
        let mut provider_ids = Vec::new();
        for root in roots {
            let providers_path = root.join("ai-providers.json");
            if let Ok(raw) = std::fs::read_to_string(&providers_path) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                    if let Some(arr) = val.get("providers").and_then(|v| v.as_array()) {
                        for item in arr {
                            if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                                provider_ids.push(id.to_string());
                            }
                        }
                    }
                }
            }
        }
        font_editor_agent::keyring_store::delete_all_aksera_keys(&provider_ids);
        for root in roots {
            if root.exists() {
                let _ = std::fs::remove_dir_all(root);
            }
        }
    }
}

pub fn run_uninstall_cleanup(purge_user_data: bool) {
    let mut roots = Vec::new();
    if let Some(a) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        roots.push(PathBuf::from(a).join("Aksera"));
    }
    if let Some(l) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(l).join("Aksera");
        if !roots.contains(&p) {
            roots.push(p);
        }
    }
    uninstall_cleanup_in(&roots, purge_user_data, true);
}
pub fn build_browser_test_html(
    family_name: &str,
    woff2_filename: &str,
    dark: bool,
    en: bool,
) -> String {
    let bg = if dark { "#16181c" } else { "#f7f6f2" };
    let fg = if dark { "#f1f3f5" } else { "#1a1c20" };
    let card = if dark { "#21242b" } else { "#ffffff" };
    let border = if dark { "#343944" } else { "#dcd9d0" };
    let title = if en {
        format!("Aksera Font Test - {family_name}")
    } else {
        format!("Uji Font Aksera - {family_name}")
    };
    let note = if en {
        "Local offline preview. Missing glyphs fall back to a bright magenta Comic Sans style."
    } else {
        "Pratinjau lokal offline. Huruf yang belum ada memakai font cadangan mencolok."
    };
    let type_label = if en { "Type here" } else { "Ketik di sini" };
    let pangram_id = "Warga desa fajar kini melihat gajah, zebra, qori, vas, xylofon, dan kuncup.";
    let pangram_en = crate::spacing::SAMPLE_TEXT;
    let sizes_html = [14, 18, 24, 36, 48, 72]
        .iter()
        .map(|sz| {
            format!(
                "<div class=\"sz\"><span class=\"tag\">{sz}px</span><span class=\"sample\" style=\"font-size:{sz}px\">{pangram_en}</span></div>"
            )
        })
        .collect::<Vec<_>>()
        .join("\n      ");

    format!(
        r#"<!doctype html>
<html lang="{lang}">
<head>
<meta charset="utf-8">
<title>{title}</title>
<style>
  @font-face {{
    font-family: 'AkseraTestFont';
    src: url('./{woff2_filename}') format('woff2');
    font-display: swap;
  }}
  @font-face {{
    font-family: 'AkseraFallback';
    src: local('Comic Sans MS'), local('Impact');
  }}
  body {{
    margin: 0; padding: 28px;
    background: {bg}; color: {fg};
    font-family: system-ui, -apple-system, sans-serif;
  }}
  .wrap {{ max-width: 980px; margin: 0 auto; }}
  .note {{ font-size: 13px; opacity: 0.8; margin-bottom: 18px; }}
  .card {{
    background: {card}; border: 1px solid {border};
    border-radius: 10px; padding: 18px; margin-bottom: 16px;
  }}
  .sample {{
    font-family: 'AkseraTestFont', 'Comic Sans MS', 'Impact', fantasy;
    line-height: 1.35; word-break: break-word;
  }}
  .sz {{ display: flex; align-items: baseline; gap: 14px; margin: 8px 0; }}
  .tag {{ font-size: 12px; opacity: 0.65; min-width: 42px; }}
  textarea {{
    width: 100%; box-sizing: border-box; min-height: 110px;
    background: {bg}; color: {fg}; border: 1px solid {border};
    border-radius: 8px; padding: 12px; font-size: 32px;
    font-family: 'AkseraTestFont', 'Comic Sans MS', 'Impact', fantasy;
  }}
</style>
</head>
<body>
<div class="wrap">
  <h2>{title}</h2>
  <p class="note">{note}</p>
  <div class="card">
    <div class="sample" style="font-size:32px">{pangram_id}</div>
    <div class="sample" style="font-size:32px;margin-top:8px">{pangram_en}</div>
  </div>
  <div class="card">
    <div class="sample" style="font-size:34px">ABCDEFGHIJKLMNOPQRSTUVWXYZ</div>
    <div class="sample" style="font-size:34px">abcdefghijklmnopqrstuvwxyz</div>
    <div class="sample" style="font-size:34px">0123456789</div>
  </div>
  <div class="card">
    {sizes_html}
  </div>
  <div class="card">
    <div style="font-size:13px;margin-bottom:6px">{type_label}</div>
    <textarea>{pangram_id}</textarea>
  </div>
</div>
</body>
</html>"#,
        lang = if en { "en" } else { "id" }
    )
}

impl EditorApp {
    pub fn export_init(&mut self) {
        self.export.state_path = test_fonts_state_path(self.stage.root.as_deref());
        if let Some(p) = &self.export.state_path {
            uninstall_test_fonts_at(p, true);
        }
    }

    pub fn export_cleanup_on_exit(&mut self) {
        if let Some(p) = test_fonts_state_path(self.stage.root.as_deref()) {
            uninstall_test_fonts_at(&p, true);
        }
        for dir in self.export.browser_temp_dirs.drain(..) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    pub fn open_export_dialog(&mut self) {
        self.export.dialog_open = true;
        self.export.overwrite_confirm = false;
        if self.export.dest_dir.is_empty() {
            let default_dir = if !self.path.is_empty() {
                Path::new(&self.path)
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join("export")
            } else {
                std::env::temp_dir().join("Aksera-Export")
            };
            self.export.dest_dir = default_dir.to_string_lossy().into_owned();
        }
    }

    pub fn run_preflight_on_current(&mut self) -> PreflightReport {
        if let Ok(doc) = self.flushed() {
            preflight_check(&doc)
        } else {
            preflight_check(&self.document)
        }
    }

    pub fn fix_preflight_item(&mut self, item: &PreflightItem) {
        match item.kind {
            PreflightKind::MissingNotdef | PreflightKind::MissingSpace => {
                let before = self.snapshot();
                let mut doc = self.flushed().unwrap_or_else(|_| self.document.clone());
                if fix_missing_notdef_and_space(&mut doc) {
                    self.document = doc;
                    self.stage.metadata_dirty = true;
                    self.record_project(before);
                    self.run_check_now();
                }
            }
            PreflightKind::OutlineError(code) => {
                if let Some(g) = &item.glyph {
                    self.open_glyph(g.clone());
                    let before = self.glyph.clone();
                    if font_editor_core::check::fix_finding(&mut self.glyph, code, None) {
                        self.history.record(before, &self.glyph);
                        self.run_check_now();
                    }
                }
            }
            _ => {}
        }
        let report = self.run_preflight_on_current();
        if !report.has_errors() && report.items.is_empty() {
            self.export.preflight_open = false;
        }
        self.export.preflight = Some(report);
    }

    pub fn show_preflight_item(&mut self, item: &PreflightItem) {
        match item.kind {
            PreflightKind::MissingFamilyStyle => {
                self.stage.tab = 1;
            }
            _ => {
                if let Some(g) = &item.glyph {
                    self.open_glyph(g.clone());
                    if matches!(item.kind, PreflightKind::OutlineError(_)) {
                        self.stage.settings.layout.dock = true;
                        self.check.panel_visible = true;
                        self.check.dock_tab = 0;
                        self.run_check_now();
                    }
                }
            }
        }
    }

    fn export_dest_conflicts(&self) -> bool {
        let dir = Path::new(&self.export.dest_dir);
        let fam = self.stage.info.family.trim();
        let sty = self.stage.info.style.trim();
        let fam = if fam.is_empty() { "Untitled" } else { fam };
        let sty = if sty.is_empty() { "Regular" } else { sty };
        let ttf_exists = self.export.format.ttf && dir.join(export_filename(fam, sty, "ttf")).exists();
        let woff2_exists =
            self.export.format.woff2 && dir.join(export_filename(fam, sty, "woff2")).exists();
        ttf_exists || woff2_exists
    }

    pub fn start_export_flow(&mut self, allow_overwrite: bool) {
        if !self.export.format.ttf && !self.export.format.woff2 {
            self.fail(text::get("EXPORT_NO_FORMAT"));
            return;
        }
        if self.export.dest_dir.trim().is_empty() {
            self.fail(text::get("EXPORT_NO_FOLDER"));
            return;
        }
        let report = self.run_preflight_on_current();
        if report.has_errors() {
            self.export.preflight = Some(report);
            self.export.preflight_open = true;
            return;
        }
        if !allow_overwrite && self.export_dest_conflicts() {
            self.export.overwrite_confirm = true;
            return;
        }

        let doc = match self.flushed() {
            Ok(d) => d,
            Err(e) => {
                self.fail(e);
                return;
            }
        };
        let out_dir = PathBuf::from(&self.export.dest_dir);
        let fmt = self.export.format;
        let cancel = Arc::new(AtomicBool::new(false));
        self.export.cancel_flag = Arc::clone(&cancel);
        self.export.busy = true;
        self.export.progress = 0.05;
        self.export.dialog_open = false;
        self.export.overwrite_confirm = false;
        self.export.preflight = if report.items.is_empty() { None } else { Some(report) };

        let (tx, rx) = mpsc::channel();
        self.export.rx = Some(rx);
        std::thread::spawn(move || {
            let res = export_document(&doc, &out_dir, fmt, &cancel, &mut |p| {
                let _ = tx.send(ExportBgMsg::Progress(p));
            });
            let _ = tx.send(ExportBgMsg::Done(res));
        });
    }

    pub fn poll_export_background(&mut self, ctx: &egui::Context) {
        let Some(rx) = self.export.rx.take() else {
            return;
        };
        let mut keep = true;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                ExportBgMsg::Progress(p) => {
                    self.export.progress = p;
                }
                ExportBgMsg::Done(res) => {
                    self.export.busy = false;
                    self.export.progress = 0.0;
                    keep = false;
                    match res {
                        Ok(out) if out.cancelled => {
                            self.notify(text::get("EXPORT_CANCELLED"));
                        }
                        Ok(out) => {
                            let dir = out
                                .ttf_path
                                .as_ref()
                                .or(out.woff2_path.as_ref())
                                .and_then(|p| p.parent())
                                .map(Path::to_path_buf);
                            self.export.last_export_dir = dir;
                            self.notify(text::get("EXPORT_DONE"));
                        }
                        Err(e) => {
                            self.fail(e);
                        }
                    }
                }
            }
            ctx.request_repaint();
        }
        if keep {
            self.export.rx = Some(rx);
        }
    }

    pub fn run_test_in_windows(&mut self) {
        let report = self.run_preflight_on_current();
        if report.has_errors() {
            self.export.preflight = Some(report);
            self.export.preflight_open = true;
            return;
        }
        let doc = match self.flushed() {
            Ok(d) => d,
            Err(e) => {
                self.fail(e);
                return;
            }
        };
        let fam = doc
            .font
            .font_info
            .family_name
            .as_deref()
            .unwrap_or("Aksera");
        let sty = doc
            .font
            .font_info
            .style_name
            .as_deref()
            .unwrap_or("Regular");
        let suffix = if text::english() { " Test" } else { " Uji" };
        let test_fam = format!("{fam}{suffix}");
        let ttf = match compile_document_to_ttf(&doc, Some(&test_fam)) {
            Ok(b) => b,
            Err(e) => {
                self.fail(e);
                return;
            }
        };
        let Some(fonts_dir) = local_windows_fonts_dir() else {
            self.fail("LOCALAPPDATA not found");
            return;
        };
        let Some(state_path) = test_fonts_state_path(self.stage.root.as_deref()) else {
            self.fail("Test font state path not found");
            return;
        };
        match install_test_font_to(&ttf, &fonts_dir, &state_path, &test_fam, sty, true) {
            Ok(rec) => {
                self.export.test_fonts = vec![rec];
                self.notify(text::get("TEST_WINDOWS_OK"));
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn run_test_in_browser(&mut self) {
        let report = self.run_preflight_on_current();
        if report.has_errors() {
            self.export.preflight = Some(report);
            self.export.preflight_open = true;
            return;
        }
        let doc = match self.flushed() {
            Ok(d) => d,
            Err(e) => {
                self.fail(e);
                return;
            }
        };
        let ttf = match compile_document_to_ttf(&doc, None) {
            Ok(b) => b,
            Err(e) => {
                self.fail(e);
                return;
            }
        };
        let woff2 = match encode_woff2(&ttf) {
            Ok(b) => b,
            Err(e) => {
                self.fail(e);
                return;
            }
        };
        let dir = std::env::temp_dir().join(format!(
            "aksera-browser-test-{}-{}",
            std::process::id(),
            self.export.browser_temp_dirs.len()
        ));
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.fail(e.to_string());
            return;
        }
        let woff2_path = dir.join("font.woff2");
        if let Err(e) = std::fs::write(&woff2_path, &woff2) {
            self.fail(e.to_string());
            return;
        }
        let fam = doc
            .font
            .font_info
            .family_name
            .as_deref()
            .unwrap_or("Aksera");
        let html = build_browser_test_html(fam, "font.woff2", self.dark, text::english());
        let html_path = dir.join("index.html");
        if let Err(e) = std::fs::write(&html_path, html) {
            self.fail(e.to_string());
            return;
        }
        self.export.browser_temp_dirs.push(dir);
        open_in_shell(&html_path);
        self.notify(text::get("TEST_BROWSER_OK"));
    }

    pub fn export_ui(&mut self, ctx: &egui::Context) {
        if self.export.dialog_open {
            let mut open = true;
            egui::Window::new(text::get("EXPORT_FONT"))
                .title_bar(false)
                .collapsible(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(440.0)
                .show(ctx, |ui| {
                    if preferences::dialog_header(ui, text::get("EXPORT_FONT")) {
                        open = false;
                    }
                    ui.horizontal(|ui| {
                        ui.strong(text::get("EXPORT_FORMAT"))
                            .on_hover_text(text::get("EXPORT_OTF_SOON"));
                        ui.checkbox(&mut self.export.format.ttf, "TTF")
                            .on_hover_text(text::get("EXPORT_OTF_SOON"));
                        ui.checkbox(&mut self.export.format.woff2, "WOFF2")
                            .on_hover_text(text::get("EXPORT_OTF_SOON"));
                    });
                    ui.add_space(6.0);
                    ui.strong(text::get("EXPORT_FOLDER"));
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.export.dest_dir)
                                .desired_width(300.0),
                        );
                        if ui.button(text::get("CHOOSE_FOLDER")).clicked() {
                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                self.export.dest_dir = folder.to_string_lossy().into_owned();
                            }
                        }
                    });
                    ui.add_space(6.0);
                    let fam = if self.stage.info.family.trim().is_empty() {
                        "Untitled"
                    } else {
                        self.stage.info.family.trim()
                    };
                    let sty = if self.stage.info.style.trim().is_empty() {
                        "Regular"
                    } else {
                        self.stage.info.style.trim()
                    };
                    ui.strong(text::get("EXPORT_FILES"));
                    if self.export.format.ttf {
                        ui.monospace(export_filename(fam, sty, "ttf"));
                    }
                    if self.export.format.woff2 {
                        ui.monospace(export_filename(fam, sty, "woff2"));
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button(text::get("EXPORT_RUN")).clicked() {
                            self.start_export_flow(false);
                        }
                        if ui.button(text::CANCEL()).clicked() {
                            open = false;
                        }
                        if ui
                            .button(if text::english() { "Release package" } else { "Paket rilis" })
                            .clicked()
                        {
                            self.p2_open_release();
                        }
                    });
                });
            if !open {
                self.export.dialog_open = false;
            }
        }

        if self.export.overwrite_confirm {
            let mut close_confirm = false;
            egui::Window::new(text::CONFIRM())
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(text::get("EXPORT_OVERWRITE"));
                    ui.horizontal(|ui| {
                        if ui.button(text::YES()).clicked() {
                            close_confirm = true;
                            self.start_export_flow(true);
                        }
                        if ui.button(text::CANCEL()).clicked() {
                            close_confirm = true;
                        }
                    });
                });
            if close_confirm {
                self.export.overwrite_confirm = false;
            }
        }

        if self.export.preflight_open {
            if let Some(report) = self.export.preflight.clone() {
                let mut open = true;
                let mut fix_target: Option<PreflightItem> = None;
                let mut show_target: Option<PreflightItem> = None;
                egui::Window::new(text::get("PREFLIGHT_TITLE"))
                    .title_bar(false)
                    .collapsible(false)
                    .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                    .default_width(480.0)
                    .show(ctx, |ui| {
                        if preferences::dialog_header(ui, text::get("PREFLIGHT_TITLE")) {
                            open = false;
                        }
                        if report.has_errors() {
                            ui.label(text::get("PREFLIGHT_BLOCKED"));
                        } else {
                            ui.label(text::get("PREFLIGHT_WARNINGS"));
                        }
                        ui.separator();
                        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                            let en = text::english();
                            for item in &report.items {
                                ui.horizontal(|ui| {
                                    let (icon, color) = match item.severity {
                                        PreflightSeverity::Error => {
                                            (ico::PROHIBIT, ui.visuals().error_fg_color)
                                        }
                                        PreflightSeverity::Warning => {
                                            (ico::WARNING, ui.visuals().warn_fg_color)
                                        }
                                    };
                                    ui.colored_label(color, icon);
                                    let msg = if en { &item.message_en } else { &item.message_id };
                                    ui.label(msg);
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if item.fixable
                                                && ui.small_button(text::get("FIX_ITEM")).clicked()
                                            {
                                                fix_target = Some(item.clone());
                                            }
                                            if (item.glyph.is_some()
                                                || matches!(
                                                    item.kind,
                                                    PreflightKind::MissingFamilyStyle
                                                ))
                                                && ui.small_button(text::get("SHOW_ITEM")).clicked()
                                            {
                                                show_target = Some(item.clone());
                                            }
                                        },
                                    );
                                });
                            }
                        });
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button(text::get("WINDOW_CLOSE")).clicked() {
                                open = false;
                            }
                        });
                    });
                if !open {
                    self.export.preflight_open = false;
                }
                if let Some(item) = show_target {
                    self.show_preflight_item(&item);
                }
                if let Some(item) = fix_target {
                    self.fix_preflight_item(&item);
                }
            } else {
                self.export.preflight_open = false;
            }
        }
    }
}

pub fn open_in_shell(path: &Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", &path.to_string_lossy()])
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
}
