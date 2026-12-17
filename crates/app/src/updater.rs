use semver::Version;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub const GITHUB_RELEASES_API: &str = "https://api.github.com/repos/Finarfin12/aksera/releases/latest";
pub const GITHUB_RELEASES_WEB: &str = "https://github.com/Finarfin12/aksera/releases/latest";
pub const GITHUB_RELEASES_PREFIX: &str = "https://github.com/Finarfin12/aksera/releases/";
pub const GITHUB_DOWNLOAD_PREFIX: &str = "https://github.com/Finarfin12/aksera/releases/download/";

pub const MAX_RELEASE_JSON_BYTES: usize = 1024 * 1024; // 1 MB
pub const MAX_DOWNLOAD_BYTES: u64 = 200 * 1024 * 1024; // 200 MB
pub const MAX_REDIRECTS: u32 = 5;

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub tag_name: String,
    pub has_update: bool,
    pub release_notes: String,
    pub release_url: String,
    pub installed_mode: bool,
    pub asset: Option<ReleaseAsset>,
    pub sha256_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateErrorKind {
    Network,
    RateLimit,
    InvalidResponse,
    InvalidUrl,
    SizeMismatch,
    TooLarge,
    ChecksumMismatch,
    Cancelled,
    Io,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateError {
    pub kind: UpdateErrorKind,
    pub detail: String,
}

impl UpdateError {
    pub fn new(kind: UpdateErrorKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
        }
    }

    pub fn user_message(&self, en: bool) -> &'static str {
        match self.kind {
            UpdateErrorKind::Network => {
                if en {
                    "Could not connect to GitHub. Check your internet connection and try again."
                } else {
                    "Tidak bisa terhubung ke GitHub. Periksa internet lalu coba lagi."
                }
            }
            UpdateErrorKind::RateLimit => {
                if en {
                    "GitHub rate limit reached. Try again later."
                } else {
                    "Coba lagi nanti."
                }
            }
            UpdateErrorKind::InvalidResponse | UpdateErrorKind::InvalidUrl => {
                if en {
                    "Invalid update response from GitHub. Try again later."
                } else {
                    "Respons pembaruan tidak valid. Coba lagi nanti."
                }
            }
            UpdateErrorKind::SizeMismatch
            | UpdateErrorKind::TooLarge
            | UpdateErrorKind::ChecksumMismatch => {
                if en {
                    "Update file is corrupted or does not match. Try again later."
                } else {
                    "Berkas pembaruan rusak atau tidak cocok. Coba lagi nanti."
                }
            }
            UpdateErrorKind::Cancelled => {
                if en {
                    "Update download cancelled."
                } else {
                    "Unduhan pembaruan dibatalkan."
                }
            }
            UpdateErrorKind::Io => {
                if en {
                    "Could not save the update file. Check disk space and permissions."
                } else {
                    "Tidak bisa menyimpan berkas pembaruan. Periksa ruang disk dan izin."
                }
            }
        }
    }
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.detail)
    }
}

pub fn current_version() -> String {
    #[cfg(debug_assertions)]
    if let Ok(fake) = std::env::var("AKSERA_FAKE_VERSION") {
        let trimmed = fake.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    env!("CARGO_PKG_VERSION").to_string()
}

pub fn is_installed_mode(exe_dir: Option<&Path>) -> bool {
    exe_dir.is_some_and(|dir| dir.join("unins000.exe").is_file())
}

pub fn current_exe_installed_mode() -> bool {
    let exe = std::env::current_exe().ok();
    is_installed_mode(exe.as_deref().and_then(Path::parent))
}

fn parse_stable_version(raw: &str) -> Option<Version> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let v = Version::parse(trimmed).ok()?;
    if !v.pre.is_empty() {
        return None;
    }
    Some(v)
}

pub fn is_newer(latest_tag: &str, current_ver: &str) -> bool {
    let Some(latest) = parse_stable_version(latest_tag) else {
        return false;
    };
    let Some(current) = parse_stable_version(current_ver) else {
        return false;
    };
    latest > current
}

pub fn pick_asset(assets: &[ReleaseAsset], installed: bool) -> Option<&ReleaseAsset> {
    let suffix = if installed {
        "_x64-setup.exe"
    } else {
        "_x64-portable.zip"
    };
    assets
        .iter()
        .find(|a| a.name.starts_with("Aksera_") && a.name.ends_with(suffix))
}

fn is_safe_segment(s: &str) -> bool {
    !s.is_empty()
        && !s.contains("..")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

pub fn validate_asset_url(url: &str, tag: &str, name: &str) -> bool {
    validate_asset_url_with_base(url, GITHUB_DOWNLOAD_PREFIX, tag, name)
}

pub fn validate_asset_url_with_base(url: &str, base_prefix: &str, tag: &str, name: &str) -> bool {
    if !is_safe_segment(tag) || !is_safe_segment(name) {
        return false;
    }
    let expected = format!("{base_prefix}{tag}/{name}");
    url == expected
}

pub fn release_page_url(html_url: &str) -> String {
    if html_url.starts_with(GITHUB_RELEASES_PREFIX) {
        html_url.to_string()
    } else {
        GITHUB_RELEASES_WEB.to_string()
    }
}

pub fn parse_sha256sums(text: &str, name: &str) -> Option<String> {
    let mut matched: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(fname_raw) = parts.next() else {
            continue;
        };
        if parts.next().is_some() {
            continue;
        }
        let fname = fname_raw.trim_start_matches('*');
        if fname != name {
            continue;
        }
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        if matched.is_some() {
            return None;
        }
        matched = Some(hash.to_ascii_lowercase());
    }
    matched
}

pub fn verify_sha256(path: &Path, expected_hex: &str) -> Result<(), UpdateError> {
    let mut file = File::open(path).map_err(|e| UpdateError::new(UpdateErrorKind::Io, e.to_string()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| UpdateError::new(UpdateErrorKind::Io, e.to_string()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let actual: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    if !actual.eq_ignore_ascii_case(expected_hex.trim()) {
        return Err(UpdateError::new(
            UpdateErrorKind::ChecksumMismatch,
            format!("expected {expected_hex}, got {actual}"),
        ));
    }
    Ok(())
}

fn ensure_rustls_provider() {
    font_editor_agent::providers::ensure_rustls_provider();
}

fn build_http_agent(https_only: bool, timeout_global_secs: u64, timeout_read_secs: u64) -> ureq::Agent {
    ensure_rustls_provider();
    let cfg = ureq::Agent::config_builder()
        .https_only(https_only)
        .max_redirects(MAX_REDIRECTS)
        .max_redirects_will_error(true)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_per_read(Some(Duration::from_secs(timeout_read_secs)))
        .timeout_global(Some(Duration::from_secs(timeout_global_secs)))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(cfg)
}

fn read_limited_bytes(
    reader: &mut dyn Read,
    max_bytes: usize,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<u8>, UpdateError> {
    let mut out = Vec::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Err(UpdateError::new(UpdateErrorKind::Cancelled, "cancelled"));
        }
        let n = reader
            .read(&mut buf)
            .map_err(|e| UpdateError::new(UpdateErrorKind::Network, e.to_string()))?;
        if n == 0 {
            break;
        }
        if out.len() + n > max_bytes {
            return Err(UpdateError::new(
                UpdateErrorKind::TooLarge,
                "response exceeds limit",
            ));
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

pub fn check_for_updates() -> Result<UpdateInfo, UpdateError> {
    check_for_updates_at(GITHUB_RELEASES_API, GITHUB_DOWNLOAD_PREFIX)
}

pub fn check_for_updates_at(api_url: &str, download_prefix: &str) -> Result<UpdateInfo, UpdateError> {
    let current = current_version();
    let https_only = api_url.starts_with("https://");
    let agent = build_http_agent(https_only, 10, 10);
    let user_agent = format!("Aksera/{current}");

    let mut resp = agent
        .get(api_url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", &user_agent)
        .call()
        .map_err(|e| UpdateError::new(UpdateErrorKind::Network, e.to_string()))?;

    let status = resp.status().as_u16();
    if status == 403 || status == 429 {
        return Err(UpdateError::new(
            UpdateErrorKind::RateLimit,
            format!("HTTP {status}"),
        ));
    }
    if !(200..300).contains(&status) {
        return Err(UpdateError::new(
            UpdateErrorKind::Network,
            format!("HTTP {status}"),
        ));
    }

    let bytes = {
        let mut reader = resp.body_mut().as_reader();
        read_limited_bytes(&mut reader, MAX_RELEASE_JSON_BYTES, None)?
    };
    let json: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|e| UpdateError::new(UpdateErrorKind::InvalidResponse, e.to_string()))?;

    let tag_name = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| UpdateError::new(UpdateErrorKind::InvalidResponse, "missing tag_name"))?
        .trim()
        .to_string();

    let latest_version = tag_name.trim_start_matches(['v', 'V']).to_string();
    let html_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let release_url = release_page_url(html_url);

    let raw_notes = json
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let release_notes: String = raw_notes.chars().take(600).collect();

    let assets: Vec<ReleaseAsset> = json
        .get("assets")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|item| serde_json::from_value(item.clone()).ok())
        .collect();

    let installed_mode = current_exe_installed_mode();
    let picked = pick_asset(&assets, installed_mode)
        .filter(|a| validate_asset_url_with_base(&a.browser_download_url, download_prefix, &tag_name, &a.name))
        .cloned();

    let sha256_url = assets
        .iter()
        .find(|a| {
            a.name == "SHA256SUMS.txt"
                && validate_asset_url_with_base(
                    &a.browser_download_url,
                    download_prefix,
                    &tag_name,
                    "SHA256SUMS.txt",
                )
        })
        .map(|a| a.browser_download_url.clone());

    let has_update = is_newer(&tag_name, &current);

    Ok(UpdateInfo {
        current_version: current,
        latest_version,
        tag_name,
        has_update,
        release_notes,
        release_url,
        installed_mode,
        asset: picked,
        sha256_url,
    })
}

struct TempDirGuard(PathBuf);
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn create_update_temp_dir() -> Result<TempDirGuard, UpdateError> {
    let mut rnd = [0u8; 8];
    let _ = getrandom::fill(&mut rnd);
    let hex: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
    let dir = std::env::temp_dir().join(format!("Aksera-update-{hex}"));
    fs::create_dir_all(&dir).map_err(|e| UpdateError::new(UpdateErrorKind::Io, e.to_string()))?;
    Ok(TempDirGuard(dir))
}

pub fn unique_download_path(dir: &Path, filename: &str) -> PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let p = Path::new(filename);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(filename);
    let ext = p.extension().and_then(|s| s.to_str());
    let mut n = 1u32;
    loop {
        let next_name = match ext {
            Some(e) if !e.is_empty() => format!("{stem} ({n}).{e}"),
            _ => format!("{stem} ({n})"),
        };
        let next = dir.join(next_name);
        if !next.exists() {
            return next;
        }
        n += 1;
    }
}

fn move_to_downloads(src: &Path, dst: &Path) -> Result<(), UpdateError> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| UpdateError::new(UpdateErrorKind::Io, e.to_string()))?;
    }
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            fs::copy(src, dst).map_err(|e| UpdateError::new(UpdateErrorKind::Io, e.to_string()))?;
            let _ = fs::remove_file(src);
            Ok(())
        }
    }
}

pub fn download_and_verify<F>(
    info: &UpdateInfo,
    downloads_dir: &Path,
    cancel: &Arc<AtomicBool>,
    on_progress: F,
) -> Result<PathBuf, UpdateError>
where
    F: FnMut(u64, u64),
{
    download_and_verify_with(
        info,
        downloads_dir,
        cancel,
        on_progress,
        true,
        GITHUB_DOWNLOAD_PREFIX,
    )
}

pub fn download_and_verify_with<F>(
    info: &UpdateInfo,
    downloads_dir: &Path,
    cancel: &Arc<AtomicBool>,
    mut on_progress: F,
    https_only: bool,
    download_prefix: &str,
) -> Result<PathBuf, UpdateError>
where
    F: FnMut(u64, u64),
{
    let asset = info
        .asset
        .as_ref()
        .ok_or_else(|| UpdateError::new(UpdateErrorKind::InvalidResponse, "missing asset"))?;
    if !validate_asset_url_with_base(
        &asset.browser_download_url,
        download_prefix,
        &info.tag_name,
        &asset.name,
    ) {
        return Err(UpdateError::new(
            UpdateErrorKind::InvalidUrl,
            "invalid asset url",
        ));
    }
    if asset.size > MAX_DOWNLOAD_BYTES {
        return Err(UpdateError::new(
            UpdateErrorKind::TooLarge,
            "asset size exceeds 200 MB",
        ));
    }
    let sha_url = info
        .sha256_url
        .as_deref()
        .ok_or_else(|| UpdateError::new(UpdateErrorKind::ChecksumMismatch, "missing SHA256SUMS.txt"))?;
    if !validate_asset_url_with_base(sha_url, download_prefix, &info.tag_name, "SHA256SUMS.txt") {
        return Err(UpdateError::new(
            UpdateErrorKind::InvalidUrl,
            "invalid SHA256SUMS url",
        ));
    }

    let temp_guard = create_update_temp_dir()?;
    let user_agent = format!("Aksera/{}", info.current_version);

    // 1. Fetch SHA256SUMS.txt
    let sha_agent = build_http_agent(https_only, 15, 10);
    let mut sha_resp = sha_agent
        .get(sha_url)
        .header("User-Agent", &user_agent)
        .call()
        .map_err(|e| UpdateError::new(UpdateErrorKind::Network, e.to_string()))?;
    let sha_status = sha_resp.status().as_u16();
    if sha_status == 403 || sha_status == 429 {
        return Err(UpdateError::new(
            UpdateErrorKind::RateLimit,
            format!("HTTP {sha_status}"),
        ));
    }
    if !(200..300).contains(&sha_status) {
        return Err(UpdateError::new(
            UpdateErrorKind::Network,
            format!("SHA256SUMS HTTP {sha_status}"),
        ));
    }
    let sha_bytes = {
        let mut reader = sha_resp.body_mut().as_reader();
        read_limited_bytes(&mut reader, MAX_RELEASE_JSON_BYTES, Some(cancel.as_ref()))?
    };
    let sha_text = String::from_utf8_lossy(&sha_bytes);
    let expected_hash = parse_sha256sums(&sha_text, &asset.name).ok_or_else(|| {
        UpdateError::new(
            UpdateErrorKind::ChecksumMismatch,
            "missing or ambiguous hash entry",
        )
    })?;

    // 2. Download asset to temp file
    let dl_agent = build_http_agent(https_only, 300, 30);
    let mut dl_resp = dl_agent
        .get(&asset.browser_download_url)
        .header("User-Agent", &user_agent)
        .call()
        .map_err(|e| UpdateError::new(UpdateErrorKind::Network, e.to_string()))?;
    let dl_status = dl_resp.status().as_u16();
    if dl_status == 403 || dl_status == 429 {
        return Err(UpdateError::new(
            UpdateErrorKind::RateLimit,
            format!("HTTP {dl_status}"),
        ));
    }
    if !(200..300).contains(&dl_status) {
        return Err(UpdateError::new(
            UpdateErrorKind::Network,
            format!("download HTTP {dl_status}"),
        ));
    }

    if let Some(cl_val) = dl_resp
        .headers()
        .get("Content-Length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
    {
        if cl_val > MAX_DOWNLOAD_BYTES {
            return Err(UpdateError::new(
                UpdateErrorKind::TooLarge,
                "Content-Length exceeds 200 MB",
            ));
        }
    }

    let temp_file_path = temp_guard.0.join(&asset.name);
    let mut temp_file =
        File::create(&temp_file_path).map_err(|e| UpdateError::new(UpdateErrorKind::Io, e.to_string()))?;
    let mut downloaded: u64 = 0;
    let total = asset.size;
    on_progress(0, total);

    {
        let mut reader = dl_resp.body_mut().as_reader();
        let mut buf = [0u8; 64 * 1024];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(UpdateError::new(UpdateErrorKind::Cancelled, "cancelled"));
            }
            let n = reader
                .read(&mut buf)
                .map_err(|e| UpdateError::new(UpdateErrorKind::Network, e.to_string()))?;
            if n == 0 {
                break;
            }
            downloaded += n as u64;
            if downloaded > MAX_DOWNLOAD_BYTES {
                return Err(UpdateError::new(
                    UpdateErrorKind::TooLarge,
                    "downloaded bytes exceed 200 MB",
                ));
            }
            temp_file
                .write_all(&buf[..n])
                .map_err(|e| UpdateError::new(UpdateErrorKind::Io, e.to_string()))?;
            on_progress(downloaded, total);
        }
    }
    temp_file
        .flush()
        .map_err(|e| UpdateError::new(UpdateErrorKind::Io, e.to_string()))?;
    drop(temp_file);

    if downloaded != asset.size {
        return Err(UpdateError::new(
            UpdateErrorKind::SizeMismatch,
            format!("expected {} bytes, got {downloaded}", asset.size),
        ));
    }

    verify_sha256(&temp_file_path, &expected_hash)?;

    let dest_path = unique_download_path(downloads_dir, &asset.name);
    move_to_downloads(&temp_file_path, &dest_path)?;
    Ok(dest_path)
}

pub fn user_downloads_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(p) = win_known_downloads() {
            return p;
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.trim().is_empty() {
            return PathBuf::from(profile).join("Downloads");
        }
    }
    std::env::temp_dir()
}

#[cfg(windows)]
fn win_known_downloads() -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }
    const FOLDERID_DOWNLOADS: Guid = Guid {
        data1: 0x374DE290,
        data2: 0x123F,
        data3: 0x4565,
        data4: [0x91, 0x64, 0x39, 0xC4, 0x92, 0x5E, 0x46, 0x7B],
    };
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetKnownFolderPath(
            rfid: *const Guid,
            flags: u32,
            token: isize,
            ppsz_path: *mut *mut u16,
        ) -> i32;
    }
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoTaskMemFree(pv: *mut std::ffi::c_void);
    }

    let mut ptr: *mut u16 = std::ptr::null_mut();
    let hr = unsafe { SHGetKnownFolderPath(&FOLDERID_DOWNLOADS, 0, 0, &mut ptr) };
    if hr != 0 || ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    unsafe {
        while *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        let os = OsString::from_wide(slice);
        CoTaskMemFree(ptr as *mut std::ffi::c_void);
        Some(PathBuf::from(os))
    }
}

pub fn launch_installer(path: &Path) -> Result<(), String> {
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub fn reveal_in_explorer(path: &Path) -> Result<(), String> {
    let mut cmd = Command::new("explorer.exe");
    cmd.arg("/select,").arg(path);
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EditorApp, text};
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::thread;

    struct TestDir(PathBuf);
    impl TestDir {
        fn new(label: &str) -> Self {
            let mut rnd = [0u8; 4];
            let _ = getrandom::fill(&mut rnd);
            let hex: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
            let p = std::env::temp_dir().join(format!("ZZTest-updater-{label}-{hex}"));
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(bytes);
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }

    fn spawn_test_server<F>(max_conns: usize, handler: F) -> String
    where
        F: Fn(&str, std::net::TcpStream) + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handler = Arc::new(handler);
        thread::spawn(move || {
            for stream in listener.incoming().take(max_conns) {
                if let Ok(stream) = stream {
                    let h = handler.clone();
                    thread::spawn(move || {
                        let mut reader = BufReader::new(stream.try_clone().unwrap());
                        let mut req_line = String::new();
                        let _ = reader.read_line(&mut req_line);
                        let path = req_line.split_whitespace().nth(1).unwrap_or("/");
                        // drain headers
                        loop {
                            let mut line = String::new();
                            if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
                                break;
                            }
                        }
                        h(path, stream);
                    });
                }
            }
        });
        format!("http://127.0.0.1:{}", addr.port())
    }

    fn write_http_response(mut stream: std::net::TcpStream, status: &str, headers: &[(&str, &str)], body: &[u8]) {
        let mut head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
        for (k, v) in headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        head.push_str("\r\n");
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(body);
        let _ = stream.flush();
    }

    #[test]
    fn t200_is_newer_and_tag_parsing() {
        assert!(is_newer("v0.6.6", "0.6.5"));
        assert!(!is_newer("0.6.5", "0.6.5"));
        assert!(!is_newer("0.6.4", "0.6.5"));
        assert!(is_newer("v1.0.0", "0.6.5"));
        assert!(!is_newer("0.7.0-beta.1", "0.6.5"));
        assert!(!is_newer("abc", "0.6.5"));
        assert!(!is_newer("", "0.6.5"));
    }

    #[test]
    fn t201_pick_asset_and_installed_mode() {
        let td = TestDir::new("mode");
        assert!(!is_installed_mode(Some(&td.0)));
        fs::write(td.0.join("unins000.exe"), b"stub").unwrap();
        assert!(is_installed_mode(Some(&td.0)));

        let assets = vec![
            ReleaseAsset {
                name: "Aksera_0.6.4_x64-portable.zip".into(),
                browser_download_url: "https://github.com/Finarfin12/aksera/releases/download/v0.6.4/Aksera_0.6.4_x64-portable.zip".into(),
                size: 21_147_143,
            },
            ReleaseAsset {
                name: "Aksera_0.6.4_x64-setup.exe".into(),
                browser_download_url: "https://github.com/Finarfin12/aksera/releases/download/v0.6.4/Aksera_0.6.4_x64-setup.exe".into(),
                size: 15_016_032,
            },
            ReleaseAsset {
                name: "SHA256SUMS.txt".into(),
                browser_download_url: "https://github.com/Finarfin12/aksera/releases/download/v0.6.4/SHA256SUMS.txt".into(),
                size: 351,
            },
        ];

        assert_eq!(pick_asset(&assets, true).unwrap().name, "Aksera_0.6.4_x64-setup.exe");
        assert_eq!(pick_asset(&assets, false).unwrap().name, "Aksera_0.6.4_x64-portable.zip");
        assert!(pick_asset(&assets[2..], true).is_none());
        assert_eq!(
            release_page_url("https://evil.example/releases/v0.6.5"),
            GITHUB_RELEASES_WEB
        );
        assert_eq!(
            release_page_url("https://github.com/Finarfin12/aksera/releases/tag/v0.6.5"),
            "https://github.com/Finarfin12/aksera/releases/tag/v0.6.5"
        );
    }

    #[test]
    fn t202_validate_asset_url() {
        let valid = "https://github.com/Finarfin12/aksera/releases/download/v0.6.5/Aksera_0.6.5_x64-setup.exe";
        assert!(validate_asset_url(valid, "v0.6.5", "Aksera_0.6.5_x64-setup.exe"));
        assert!(!validate_asset_url(
            "https://github.com/Other/aksera/releases/download/v0.6.5/Aksera_0.6.5_x64-setup.exe",
            "v0.6.5",
            "Aksera_0.6.5_x64-setup.exe"
        ));
        assert!(!validate_asset_url(valid, "v0.6.4", "Aksera_0.6.5_x64-setup.exe"));
        assert!(!validate_asset_url(
            "http://github.com/Finarfin12/aksera/releases/download/v0.6.5/Aksera_0.6.5_x64-setup.exe",
            "v0.6.5",
            "Aksera_0.6.5_x64-setup.exe"
        ));
        assert!(!validate_asset_url(
            "https://github.com/Finarfin12/aksera/releases/download/v0.6.5/../evil.exe",
            "v0.6.5",
            "../evil.exe"
        ));
        assert!(!validate_asset_url(
            "https://github.com/Finarfin12/aksera/releases/download/v0.6.5/a/b.exe",
            "v0.6.5",
            "a/b.exe"
        ));
        assert!(!validate_asset_url(
            "https://github.com/Finarfin12/aksera/releases/download/v0.6.5/a%2Fb.exe",
            "v0.6.5",
            "a%2Fb.exe"
        ));
        assert!(!validate_asset_url(
            "https://github.com/Finarfin12/aksera/releases/download/v0.6.5/a b.exe",
            "v0.6.5",
            "a b.exe"
        ));
        assert!(!validate_asset_url(
            "https://github.com.evil/Finarfin12/aksera/releases/download/v0.6.5/Aksera_0.6.5_x64-setup.exe",
            "v0.6.5",
            "Aksera_0.6.5_x64-setup.exe"
        ));
    }

    #[test]
    fn t203_parse_sha256sums_and_verify() {
        let valid_hex = "A1b2c3d4e5f60718293a4b5c6d7e8f901234567890abcdef1234567890abcdef";
        let txt = format!("{valid_hex}  Aksera_0.6.5_x64-setup.exe\n");
        assert_eq!(
            parse_sha256sums(&txt, "Aksera_0.6.5_x64-setup.exe").as_deref(),
            Some(valid_hex.to_ascii_lowercase().as_str())
        );
        assert!(parse_sha256sums(&txt, "other.zip").is_none());

        let dup = format!("{valid_hex}  a.zip\n{valid_hex}  a.zip\n");
        assert!(parse_sha256sums(&dup, "a.zip").is_none());

        let short_63 = format!("{}  a.zip\n", "a".repeat(63));
        assert!(parse_sha256sums(&short_63, "a.zip").is_none());

        let td = TestDir::new("sha");
        let p = td.0.join("ZZTest-sample.bin");
        let payload = b"Aksera test binary payload";
        fs::write(&p, payload).unwrap();
        let expected = sha256_hex(payload);
        assert!(verify_sha256(&p, &expected).is_ok());
        assert!(verify_sha256(&p, &expected.to_ascii_uppercase()).is_ok());
        let bad = "0".repeat(64);
        assert_eq!(verify_sha256(&p, &bad).unwrap_err().kind, UpdateErrorKind::ChecksumMismatch);
    }

    #[test]
    fn t204_local_server_download_and_collision_rename() {
        let payload = vec![0x5Au8; 1024 * 1024];
        let hash = sha256_hex(&payload);
        let sums = format!("{hash}  Aksera_9.9.9_x64-portable.zip\n");
        let payload_arc = Arc::new(payload);
        let sums_arc = Arc::new(sums);

        let base = spawn_test_server(6, move |path, stream| {
            if path == "/download/v9.9.9/SHA256SUMS.txt" {
                write_http_response(stream, "200 OK", &[], sums_arc.as_bytes());
            } else if path == "/download/v9.9.9/Aksera_9.9.9_x64-portable.zip" {
                write_http_response(stream, "200 OK", &[], &payload_arc);
            } else {
                write_http_response(stream, "404 Not Found", &[], b"");
            }
        });

        let dl_prefix = format!("{base}/download/");
        let info = UpdateInfo {
            current_version: "0.6.5".into(),
            latest_version: "9.9.9".into(),
            tag_name: "v9.9.9".into(),
            has_update: true,
            release_notes: "Test notes".into(),
            release_url: GITHUB_RELEASES_WEB.into(),
            installed_mode: false,
            asset: Some(ReleaseAsset {
                name: "Aksera_9.9.9_x64-portable.zip".into(),
                browser_download_url: format!("{dl_prefix}v9.9.9/Aksera_9.9.9_x64-portable.zip"),
                size: 1024 * 1024,
            }),
            sha256_url: Some(format!("{dl_prefix}v9.9.9/SHA256SUMS.txt")),
        };

        let td = TestDir::new("t204");
        let cancel = Arc::new(AtomicBool::new(false));
        let mut last_prog = (0u64, 0u64);
        let saved1 = download_and_verify_with(
            &info,
            &td.0,
            &cancel,
            |d, t| {
                last_prog = (d, t);
            },
            false,
            &dl_prefix,
        )
        .unwrap();
        assert_eq!(saved1.file_name().unwrap().to_str().unwrap(), "Aksera_9.9.9_x64-portable.zip");
        assert_eq!(last_prog, (1024 * 1024, 1024 * 1024));

        let saved2 = download_and_verify_with(
            &info,
            &td.0,
            &cancel,
            |_, _| {},
            false,
            &dl_prefix,
        )
        .unwrap();
        assert_eq!(saved2.file_name().unwrap().to_str().unwrap(), "Aksera_9.9.9_x64-portable (1).zip");
    }

    #[test]
    fn t205_local_server_error_cases() {
        let td = TestDir::new("t205");
        let cancel = Arc::new(AtomicBool::new(false));

        // 1. JSON rusak
        let bad_json_srv = spawn_test_server(1, |_, s| write_http_response(s, "200 OK", &[], b"{bad json"));
        let err = check_for_updates_at(&bad_json_srv, &format!("{bad_json_srv}/dl/")).unwrap_err();
        assert_eq!(err.kind, UpdateErrorKind::InvalidResponse);

        // 2. 403 / 429
        let rate_srv = spawn_test_server(1, |_, s| write_http_response(s, "429 Too Many Requests", &[], b"{}"));
        let err = check_for_updates_at(&rate_srv, &format!("{rate_srv}/dl/")).unwrap_err();
        assert_eq!(err.kind, UpdateErrorKind::RateLimit);
        assert!(!err.user_message(false).is_empty());
        assert!(!err.user_message(true).is_empty());

        // 3. Redirect 6 kali
        let redir_srv = spawn_test_server(8, |path, s| {
            let next = match path {
                "/" => "/r1",
                "/r1" => "/r2",
                "/r2" => "/r3",
                "/r3" => "/r4",
                "/r4" => "/r5",
                _ => "/r6",
            };
            write_http_response(s, "302 Found", &[("Location", next)], b"");
        });
        let err = check_for_updates_at(&redir_srv, &format!("{redir_srv}/dl/")).unwrap_err();
        assert_eq!(err.kind, UpdateErrorKind::Network);

        // 4. Size mismatch & > 200 MB header
        let payload = b"12345";
        let hash = sha256_hex(payload);
        let sums = format!("{hash}  Aksera_9.9.9_x64-portable.zip\n");
        let mismatch_srv = spawn_test_server(4, move |path, s| {
            if path == "/dl/v9.9.9/SHA256SUMS.txt" {
                write_http_response(s, "200 OK", &[], sums.as_bytes());
            } else if path == "/dl/v9.9.9/Aksera_9.9.9_x64-portable.zip" {
                write_http_response(s, "200 OK", &[], b"12345");
            } else if path == "/dl/v9.9.9/huge.zip" {
                let head = "HTTP/1.1 200 OK\r\nContent-Length: 220000000\r\nConnection: close\r\n\r\n";
                let mut s = s;
                let _ = s.write_all(head.as_bytes());
            }
        });
        let dl_prefix = format!("{mismatch_srv}/dl/");
        let info_mismatch = UpdateInfo {
            current_version: "0.6.5".into(),
            latest_version: "9.9.9".into(),
            tag_name: "v9.9.9".into(),
            has_update: true,
            release_notes: String::new(),
            release_url: GITHUB_RELEASES_WEB.into(),
            installed_mode: false,
            asset: Some(ReleaseAsset {
                name: "Aksera_9.9.9_x64-portable.zip".into(),
                browser_download_url: format!("{dl_prefix}v9.9.9/Aksera_9.9.9_x64-portable.zip"),
                size: 999,
            }),
            sha256_url: Some(format!("{dl_prefix}v9.9.9/SHA256SUMS.txt")),
        };
        let err = download_and_verify_with(&info_mismatch, &td.0, &cancel, |_, _| {}, false, &dl_prefix).unwrap_err();
        assert_eq!(err.kind, UpdateErrorKind::SizeMismatch);

        // 5. > 200 MB
        let mut info_huge = info_mismatch;
        info_huge.asset.as_mut().unwrap().size = 220_000_000;
        let err = download_and_verify_with(&info_huge, &td.0, &cancel, |_, _| {}, false, &dl_prefix).unwrap_err();
        assert_eq!(err.kind, UpdateErrorKind::TooLarge);

        // 6. Slow response timeout
        let slow_srv = spawn_test_server(1, |_, _s| {
            thread::sleep(Duration::from_secs(11));
        });
        let err = check_for_updates_at(&slow_srv, &format!("{slow_srv}/dl/")).unwrap_err();
        assert_eq!(err.kind, UpdateErrorKind::Network);

        assert_eq!(fs::read_dir(&td.0).unwrap().count(), 0);
    }

    #[test]
    fn t206_cancel_and_preferences_roundtrip() {
        let payload = vec![0x33u8; 256 * 1024];
        let hash = sha256_hex(&payload);
        let sums = format!("{hash}  Aksera_9.9.9_x64-portable.zip\n");
        let payload_arc = Arc::new(payload);
        let base = spawn_test_server(2, move |path, s| {
            if path == "/dl/v9.9.9/SHA256SUMS.txt" {
                write_http_response(s, "200 OK", &[], sums.as_bytes());
            } else {
                write_http_response(s, "200 OK", &[], &payload_arc);
            }
        });
        let dl_prefix = format!("{base}/dl/");
        let info = UpdateInfo {
            current_version: "0.6.5".into(),
            latest_version: "9.9.9".into(),
            tag_name: "v9.9.9".into(),
            has_update: true,
            release_notes: String::new(),
            release_url: GITHUB_RELEASES_WEB.into(),
            installed_mode: false,
            asset: Some(ReleaseAsset {
                name: "Aksera_9.9.9_x64-portable.zip".into(),
                browser_download_url: format!("{dl_prefix}v9.9.9/Aksera_9.9.9_x64-portable.zip"),
                size: 256 * 1024,
            }),
            sha256_url: Some(format!("{dl_prefix}v9.9.9/SHA256SUMS.txt")),
        };

        let td = TestDir::new("t206");
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_clone = cancel.clone();
        let err = download_and_verify_with(
            &info,
            &td.0,
            &cancel,
            move |d, _| {
                if d > 0 {
                    cancel_clone.store(true, Ordering::Relaxed);
                }
            },
            false,
            &dl_prefix,
        )
        .unwrap_err();
        assert_eq!(err.kind, UpdateErrorKind::Cancelled);
        assert_eq!(fs::read_dir(&td.0).unwrap().count(), 0);

        // Preferences roundtrip and legacy settings.json without auto_check_update
        let legacy: crate::stage2::Settings = serde_json::from_str("{}").unwrap();
        assert!(!legacy.preferences.auto_check_update);
        let mut s = crate::stage2::Settings::default();
        s.preferences.auto_check_update = true;
        crate::preferences::write_settings(&td.0, &s).unwrap();
        let (loaded, warn) = crate::preferences::load_settings(Some(&td.0));
        assert!(warn.is_none());
        assert!(loaded.preferences.auto_check_update);
    }

    #[test]
    fn t208_auto_check_defaults_and_text_rules() {
        let app = EditorApp::default();
        assert!(!app.stage.settings.preferences.auto_check_update);
        for key in [
            "UPDATES",
            "INSTALLED_VERSION",
            "PORTABLE_MODE",
            "CHECK_UPDATES",
            "CHECKING_UPDATES",
            "AUTO_CHECK_UPDATE",
            "UP_TO_DATE",
            "UPDATE_AVAILABLE_TITLE",
            "DOWNLOAD_AND_INSTALL",
            "DOWNLOAD_ZIP",
            "OPEN_RELEASE_PAGE",
            "VIEW_ON_GITHUB",
            "UPDATE_PORTABLE_DONE",
            "UPDATE_STATUS_VIEW",
            "UPDATE_DONT_SAVE",
            "UPDATE_SAVE_PROMPT",
        ] {
            for en in [false, true] {
                let s = text::in_language(key, en);
                assert!(!s.is_empty() && s != "?", "missing key {key} en={en}");
                let low = s.to_lowercase();
                assert!(!low.contains("opsional") && !low.contains("default"));
                assert!(!s.contains('(') && !s.contains(')'));
            }
        }
    }
}
