//! Registers the Aksera MCP server in Claude Desktop, Claude Code, and Codex.
use crate::providers::run_cli;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SERVER_NAME: &str = "aksera";
const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpClient {
    ClaudeDesktop,
    ClaudeCode,
    Codex,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpInstallError {
    /// `aksera-mcp.exe` is not next to the app.
    ServerMissing,
    /// The target app is not installed for this user.
    ClientMissing,
    /// The settings file is not valid; it was left untouched.
    SettingsDamaged(PathBuf),
    Failed(String),
}

impl McpClient {
    pub const ALL: [McpClient; 3] = [McpClient::ClaudeDesktop, McpClient::ClaudeCode, McpClient::Codex];

    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeDesktop => "Claude Desktop",
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    pub fn install(self, server: &Path) -> Result<(), McpInstallError> {
        if !server.is_file() {
            return Err(McpInstallError::ServerMissing);
        }
        match self {
            Self::ClaudeDesktop => {
                let dir = std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Claude"));
                install_in_desktop(&dir.ok_or(McpInstallError::ClientMissing)?, server)
            }
            Self::ClaudeCode => install_with_cli("claude", &["--scope", "user"], server),
            Self::Codex => install_with_cli("codex", &[], server),
        }
    }
}

/// Changes only `mcpServers.aksera.command`. The previous file is kept as a backup.
fn install_in_desktop(dir: &Path, server: &Path) -> Result<(), McpInstallError> {
    if !dir.is_dir() {
        return Err(McpInstallError::ClientMissing);
    }
    let failed = |e: std::io::Error| McpInstallError::Failed(e.to_string());
    let path = dir.join("claude_desktop_config.json");
    let before = match std::fs::read(&path) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(failed(e)),
    };
    let text = before.as_deref().unwrap_or_default();
    let text = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(text);
    let damaged = || McpInstallError::SettingsDamaged(path.clone());
    let mut root: Value = if text.trim_ascii().is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_slice(text).map_err(|_| damaged())?
    };
    let original = root.clone();
    let entry = root
        .as_object_mut()
        .ok_or_else(damaged)?
        .entry("mcpServers")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(damaged)?
        .entry(SERVER_NAME)
        .or_insert_with(|| json!({}));
    if !entry.is_object() {
        *entry = json!({});
    }
    entry["command"] = json!(server.to_string_lossy());
    if root == original {
        return Ok(());
    }
    if let Some(bytes) = &before {
        std::fs::write(dir.join("claude_desktop_config.json.aksera-backup"), bytes).map_err(failed)?;
    }
    let data = serde_json::to_vec_pretty(&root).map_err(|e| McpInstallError::Failed(e.to_string()))?;
    let pending = dir.join("claude_desktop_config.json.aksera-pending");
    std::fs::write(&pending, data).map_err(failed)?;
    std::fs::rename(&pending, &path).map_err(|e| {
        let _ = std::fs::remove_file(&pending);
        failed(e)
    })
}

fn install_with_cli(command: &str, scope: &[&str], server: &Path) -> Result<(), McpInstallError> {
    #[cfg(windows)]
    if crate::providers::resolve_windows_command(command).is_none() {
        return Err(McpInstallError::ClientMissing);
    }
    let server = server.to_string_lossy();
    let run = |verb: &str, tail: &[&str]| {
        let args: Vec<String> =
            ["mcp", verb].iter().chain(scope).chain([&SERVER_NAME]).chain(tail).map(|a| a.to_string()).collect();
        run_cli(command, &args, None, TIMEOUT).map_err(McpInstallError::Failed)
    };
    let mut out = run("add", &["--", &server])?;
    if !out.success && format!("{}{}", out.stdout, out.stderr).contains("already exists") {
        run("remove", &[])?;
        out = run("add", &["--", &server])?;
    }
    if out.success { Ok(()) } else { Err(McpInstallError::Failed(out.reason())) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zztest aksera mcp {name} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn t244_desktop_install_keeps_everything_else() {
        let dir = temp("desktop");
        let path = dir.join("claude_desktop_config.json");
        let backup = dir.join("claude_desktop_config.json.aksera-backup");
        let server = Path::new(r"C:\My Fonts\aksera-mcp.exe");
        let read = || serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap();

        assert_eq!(install_in_desktop(&dir.join("absent"), server), Err(McpInstallError::ClientMissing));
        assert!(!dir.join("absent").exists());

        install_in_desktop(&dir, server).unwrap();
        assert_eq!(read(), json!({"mcpServers": {"aksera": {"command": r"C:\My Fonts\aksera-mcp.exe"}}}));
        assert!(!backup.exists());

        let old = "\u{feff}{\"theme\":\"dark\",\"mcpServers\":{\"other\":{\"command\":\"x\",\"args\":[\"1\"]},\"aksera\":{\"command\":\"old\",\"env\":{\"A\":\"1\"}}}}";
        std::fs::write(&path, old).unwrap();
        install_in_desktop(&dir, server).unwrap();
        let expected = json!({"theme": "dark", "mcpServers": {
            "other": {"command": "x", "args": ["1"]},
            "aksera": {"command": r"C:\My Fonts\aksera-mcp.exe", "env": {"A": "1"}}}});
        assert_eq!(read(), expected);
        assert_eq!(std::fs::read(&backup).unwrap(), old.as_bytes());

        // A second click changes nothing, not even the backup.
        install_in_desktop(&dir, server).unwrap();
        assert_eq!(read(), expected);
        assert_eq!(std::fs::read(&backup).unwrap(), old.as_bytes());

        for bad in ["{ broken", "[]", r#"{"mcpServers":[]}"#] {
            std::fs::write(&path, bad).unwrap();
            assert_eq!(install_in_desktop(&dir, server), Err(McpInstallError::SettingsDamaged(path.clone())));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), bad);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn t245_cli_install_passes_paths_with_spaces_and_replaces_an_old_entry() {
        let dir = temp("cli");
        let log = dir.join("log.txt");
        let server = dir.join("aksera-mcp.exe");
        std::fs::write(&server, b"").unwrap();
        let script = |body: &str| {
            let p = dir.join("fake.cmd");
            let _ = std::fs::remove_file(&log);
            std::fs::write(&p, format!("@echo off\r\necho %*>>\"%~dp0log.txt\"\r\n{body}\r\n")).unwrap();
            p.to_string_lossy().into_owned()
        };
        let lines = || -> Vec<String> {
            std::fs::read_to_string(&log).unwrap().lines().map(|l| l.trim().replace('"', "")).collect()
        };
        let path = server.to_string_lossy().into_owned();

        install_with_cli(&script("exit /b 0"), &[], &server).unwrap();
        assert_eq!(lines(), [format!("mcp add aksera -- {path}")]);

        let exists = "if \"%2\"==\"remove\" (echo.>\"%~dp0removed\"& exit /b 0)\r\nif exist \"%~dp0removed\" exit /b 0\r\necho MCP server aksera already exists 1>&2\r\nexit /b 1";
        install_with_cli(&script(exists), &["--scope", "user"], &server).unwrap();
        assert_eq!(lines(), [
            format!("mcp add --scope user aksera -- {path}"),
            "mcp remove --scope user aksera".to_string(),
            format!("mcp add --scope user aksera -- {path}"),
        ]);

        let err = install_with_cli(&script("echo no permission 1>&2\r\nexit /b 1"), &[], &server).unwrap_err();
        assert_eq!(err, McpInstallError::Failed("no permission".into()));
        assert_eq!(install_with_cli("zztest-absent-cli", &[], &server), Err(McpInstallError::ClientMissing));
        assert_eq!(McpClient::Codex.install(&dir.join("none.exe")), Err(McpInstallError::ServerMissing));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
