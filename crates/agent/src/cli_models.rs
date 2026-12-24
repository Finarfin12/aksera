//! The models a command-line AI offers, and the model the user picked for it.
//!
//! Both list commands answer without a prompt, so asking costs no AI quota. Neither is a
//! promised contract, so their output is read loosely and any failure gives an empty list.

use crate::providers::{CliModelList, ModelInfo, UserCli, run_cli_cancellable};
use serde_json::Value;
use std::time::Duration;

const LIST_TIMEOUT: Duration = Duration::from_secs(15);

/// A model name is passed to the program as one argument, so it may not look like a
/// flag or carry control characters.
pub fn valid_model(value: &str) -> bool {
    !value.trim().is_empty() && !value.starts_with('-') && !value.chars().any(char::is_control)
}

/// True when the user's own arguments already name a model. Theirs win.
pub fn args_set_model(args: &[String]) -> bool {
    args.iter()
        .any(|a| a == "--model" || a == "-m" || a.starts_with("--model=") || a.starts_with("-m="))
}

/// The three top-level keys Aksera reads from Codex's `config.toml`.
/// Nothing else in the file is kept, logged, or returned in errors.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct CodexTopConfig {
    pub model: Option<String>,
    pub has_custom_provider: bool,
    pub has_profile: bool,
}

/// Strip a quoted TOML string value (basic or literal) on a single line.
fn parse_toml_string(raw: &str) -> Option<String> {
    let s = raw.trim();
    if let Some(rest) = s.strip_prefix('"') {
        let end = rest.find('"')?;
        return Some(rest[..end].to_string());
    }
    if let Some(rest) = s.strip_prefix('\'') {
        let end = rest.find('\'')?;
        return Some(rest[..end].to_string());
    }
    None
}

/// Read only top-level `model`, `model_provider`, and `profile` keys.
pub(crate) fn parse_codex_top_config(text: &str) -> CodexTopConfig {
    let mut cfg = CodexTopConfig::default();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        // Only top-level keys belong here; stop at the first table header.
        if trimmed.starts_with('[') {
            break;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        match k.trim() {
            "model" => {
                if let Some(val) = parse_toml_string(v)
                    && valid_model(&val)
                {
                    cfg.model = Some(val);
                }
            }
            "model_provider" => {
                if parse_toml_string(v).is_some_and(|s| !s.trim().is_empty()) {
                    cfg.has_custom_provider = true;
                }
            }
            "profile" => {
                if parse_toml_string(v).is_some_and(|s| !s.trim().is_empty()) {
                    cfg.has_profile = true;
                }
            }
            _ => {}
        }
    }
    cfg
}

pub(crate) fn read_codex_top_config() -> CodexTopConfig {
    let path = std::env::var_os("CODEX_HOME")
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .filter(|p| !p.is_empty())
                .map(|h| std::path::PathBuf::from(h).join(".codex"))
        })
        .map(|d| d.join("config.toml"));
    let Some(path) = path else {
        return CodexTopConfig::default();
    };
    std::fs::read_to_string(path)
        .map(|text| parse_codex_top_config(&text))
        .unwrap_or_default()
}

fn args_set_reasoning_effort(args: &[String]) -> bool {
    args.windows(2).any(|w| {
        (w[0] == "-c" || w[0] == "--config") && w[1].starts_with("model_reasoning_effort")
    }) || args
        .iter()
        .any(|a| a.starts_with("--config=model_reasoning_effort"))
}

/// Apply Codex speed flags (`--ignore-user-config`, `-c model_reasoning_effort="medium"`)
/// while preserving the user's top-level model and falling back when custom provider or
/// profile is set.
pub(crate) fn apply_codex_speed_args(
    cli: &UserCli,
    args: &mut Vec<String>,
    cfg: &CodexTopConfig,
    supports_ignore_user_config: bool,
) {
    if !supports_ignore_user_config || cfg.has_custom_provider || cfg.has_profile {
        return;
    }
    let Some(exec_idx) = args.iter().position(|a| a == "exec") else {
        return;
    };
    let mut at = exec_idx + 1;
    if !args.iter().any(|a| a == "--ignore-user-config") {
        args.insert(at, "--ignore-user-config".to_string());
        at += 1;
    }
    if !args_set_reasoning_effort(&cli.prompt_args) {
        args.splice(
            at..at,
            ["-c".to_string(), "model_reasoning_effort=\"medium\"".to_string()],
        );
        at += 2;
    }
    if cli.selected_model.is_none()
        && !args_set_model(&cli.prompt_args)
        && let Some(model) = cfg.model.as_deref().filter(|m| valid_model(m))
    {
        args.splice(at..at, ["--model".to_string(), model.to_string()]);
    }
}

/// Apply Claude Code `--effort medium` when supported and not already set by the user.
pub(crate) fn apply_claude_effort_args(
    cli: &UserCli,
    args: &mut Vec<String>,
    supports_effort: bool,
) {
    if !supports_effort {
        return;
    }
    if cli
        .prompt_args
        .iter()
        .any(|a| a == "--effort" || a.starts_with("--effort="))
        || args
            .iter()
            .any(|a| a == "--effort" || a.starts_with("--effort="))
    {
        return;
    }
    args.extend(["--effort".to_string(), "medium".to_string()]);
}

/// Adds `--model <chosen>` to the arguments of one run, or leaves them as they are.
pub(crate) fn add_model_args(cli: &UserCli, args: &mut Vec<String>) {
    let Some(model) = cli.selected_model.as_deref().filter(|m| valid_model(m)) else {
        return;
    };
    if args_set_model(&cli.prompt_args) {
        return;
    }
    let at = match cli.model_list {
        CliModelList::None => return,
        CliModelList::Claude => args.len(),
        // An option of `exec`, so it goes after that word.
        CliModelList::Codex => match args.iter().position(|a| a == "exec") {
            Some(i) => i + 1,
            None => return,
        },
    };
    args.splice(at..at, ["--model".to_string(), model.to_string()]);
}

fn model(id: &str, name: Option<&str>, vision: bool) -> ModelInfo {
    let name = name.map(str::trim).filter(|n| !n.is_empty()).unwrap_or(id);
    ModelInfo {
        id: id.to_string(),
        display_name: name.chars().filter(|c| !c.is_control()).collect(),
        supports_vision: vision,
    }
}

/// `codex debug models`: only the models Codex itself lists, in its order.
pub fn parse_codex_models(stdout: &str) -> Vec<ModelInfo> {
    let Ok(root) = serde_json::from_str::<Value>(stdout.trim()) else {
        return Vec::new();
    };
    let mut found: Vec<(i64, ModelInfo)> = root["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["visibility"] == "list")
        .filter_map(|m| {
            let id = m["slug"].as_str().filter(|id| valid_model(id))?;
            let vision = m["input_modalities"]
                .as_array()
                .is_some_and(|list| list.iter().any(|x| x == "image"));
            let priority = m["priority"].as_i64().unwrap_or(i64::MAX);
            Some((priority, model(id, m["display_name"].as_str(), vision)))
        })
        .collect();
    found.sort_by_key(|(priority, _)| *priority);
    found.into_iter().map(|(_, m)| m).collect()
}

/// The answer to Claude Code's `initialize` request. That answer also carries account
/// details: nothing but the model names is read out of it, and it is never kept or shown.
pub fn parse_claude_models(stdout: &str) -> Vec<ModelInfo> {
    for line in stdout.lines() {
        let Ok(event) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if event["type"] != "control_response" {
            continue;
        }
        let Some(list) = event["response"]["response"]["models"].as_array() else {
            continue;
        };
        return list
            .iter()
            .filter_map(|m| {
                // `default` is the app's own "follow the CLI settings" entry.
                let id = m["value"]
                    .as_str()
                    .filter(|id| valid_model(id) && *id != "default")?;
                Some(model(id, m["displayName"].as_str(), true))
            })
            .collect();
    }
    Vec::new()
}

/// Asks the CLI for its models. Errors are dropped on purpose: the output may hold
/// account details, so it must not reach a message or a log.
pub fn fetch_cli_models(cli: &UserCli) -> Vec<ModelInfo> {
    let strings = |args: &[&str]| args.iter().map(|a| a.to_string()).collect::<Vec<_>>();
    let (args, input) = match cli.model_list {
        CliModelList::None => return Vec::new(),
        CliModelList::Codex => (strings(&["debug", "models"]), None),
        CliModelList::Claude => (
            strings(&[
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--safe-mode",
                "--no-session-persistence",
            ]),
            Some(
                "{\"type\":\"control_request\",\"request_id\":\"r1\",\"request\":{\"subtype\":\"initialize\"}}\n",
            ),
        ),
    };
    match run_cli_cancellable(&cli.command, &args, input, LIST_TIMEOUT, None) {
        Ok(out) if out.success => match cli.model_list {
            CliModelList::Codex => parse_codex_models(&out.stdout),
            _ => parse_claude_models(&out.stdout),
        },
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{CliImageInput, run_cli_prompt, run_cli_prompt_images};

    // Every value here is made up; no real account or model output is kept in the tests.
    const CODEX: &str = r#"{"models":[
        {"slug":"demo-small","display_name":"Demo Small","visibility":"list","priority":2,"input_modalities":["text"],"extra":{"x":1}},
        {"slug":"demo-secret","display_name":"Hidden","visibility":"hide","priority":0},
        {"slug":"demo-big","display_name":"Demo Big","visibility":"list","priority":1,"input_modalities":["text","image"]},
        {"slug":"--yolo","display_name":"Flag","visibility":"list","priority":3}
    ]}"#;
    const CLAUDE: &str = concat!(
        "{\"type\":\"system\",\"subtype\":\"hook\"}\n",
        "not json\n",
        "{\"type\":\"control_response\",\"response\":{\"subtype\":\"success\",\"request_id\":\"r1\",\"response\":{",
        "\"account\":{\"email\":\"someone@example.test\",\"organization\":\"Demo Org\"},",
        "\"models\":[{\"value\":\"default\",\"displayName\":\"Default\"},",
        "{\"value\":\"demo-fast\",\"displayName\":\"Demo Fast\",\"description\":\"x\"},",
        "{\"value\":\"demo-deep[1m]\"},{\"value\":\"-bad\"},{\"displayName\":\"No value\"}]}}}\n",
    );

    fn ids(list: &[ModelInfo]) -> Vec<&str> {
        list.iter().map(|m| m.id.as_str()).collect()
    }

    #[test]
    fn tb48_both_samples_give_the_right_list() {
        let codex = parse_codex_models(CODEX);
        assert_eq!(ids(&codex), ["demo-big", "demo-small"]);
        assert_eq!(codex[0].display_name, "Demo Big");
        assert!(codex[0].supports_vision && !codex[1].supports_vision);
        let claude = parse_claude_models(CLAUDE);
        assert_eq!(ids(&claude), ["demo-fast", "demo-deep[1m]"]);
        assert_eq!(claude[1].display_name, "demo-deep[1m]");
    }

    #[test]
    fn tb52_account_details_never_leave_the_parser() {
        let text = format!("{:?}", parse_claude_models(CLAUDE));
        assert!(
            !text.contains("example.test") && !text.contains("Demo Org"),
            "{text}"
        );
    }

    #[test]
    fn tb49_broken_output_gives_an_empty_list() {
        for out in [
            "",
            "nonsense",
            "{\"models\":7}",
            "{\"type\":\"control_response\"}",
            "[1,2]",
        ] {
            assert!(parse_codex_models(out).is_empty(), "{out}");
            assert!(parse_claude_models(out).is_empty(), "{out}");
        }
        let missing = UserCli {
            command: "aksera-no-such-program".into(),
            model_list: CliModelList::Claude,
            ..plain("x")
        };
        assert!(fetch_cli_models(&missing).is_empty());
    }

    fn plain(command: &str) -> UserCli {
        UserCli {
            id: "c".into(),
            name: "c".into(),
            command: command.into(),
            version_args: vec![],
            prompt_args: vec![],
            prompt_stdin: true,
            image_input: CliImageInput::None,
            model_list: CliModelList::None,
            selected_model: None,
        }
    }

    fn args_of(cli: &UserCli) -> Vec<String> {
        let mut args = cli.prompt_args.clone();
        add_model_args(cli, &mut args);
        args
    }

    #[test]
    fn tb50_the_model_is_added_once_and_the_users_own_flag_wins() {
        let words = |s: &str| s.split(' ').map(str::to_string).collect::<Vec<_>>();
        let mut claude = UserCli {
            model_list: CliModelList::Claude,
            prompt_args: words("-p --safe-mode"),
            ..plain("claude")
        };
        assert_eq!(
            args_of(&claude),
            words("-p --safe-mode"),
            "no choice, no change"
        );
        claude.selected_model = Some("demo-fast".into());
        assert_eq!(args_of(&claude), words("-p --safe-mode --model demo-fast"));
        let mut codex = UserCli {
            model_list: CliModelList::Codex,
            prompt_args: words("exec --ephemeral -"),
            ..claude.clone()
        };
        assert_eq!(
            args_of(&codex),
            words("exec --model demo-fast --ephemeral -")
        );
        for own in [
            "exec -m mine -",
            "exec --model mine -",
            "exec --model=mine -",
        ] {
            codex.prompt_args = words(own);
            assert_eq!(args_of(&codex), words(own));
        }
        for bad in ["-x", "a\nb", " "] {
            claude.selected_model = Some(bad.into());
            assert_eq!(args_of(&claude), words("-p --safe-mode"), "{bad:?}");
        }
    }

    /// The real run path, with a script that echoes its arguments.
    #[cfg(windows)]
    #[test]
    fn tb50_a_real_run_gets_the_model_with_and_without_a_picture() {
        let dir = std::env::temp_dir().join(format!("aksera-model-args-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("codex.cmd");
        std::fs::write(&script, "@echo off\r\necho %*\r\n").unwrap();
        let cli = UserCli {
            prompt_args: vec!["exec".into(), "-".into()],
            image_input: CliImageInput::FileFlag("-i".into()),
            model_list: CliModelList::Codex,
            selected_model: Some("demo-fast".into()),
            ..plain(&script.to_string_lossy())
        };
        let text = run_cli_prompt(&cli, "hello").unwrap().0;
        assert_eq!(text.matches("--model demo-fast").count(), 1, "{text}");
        let stop = std::sync::atomic::AtomicBool::new(false);
        let text = run_cli_prompt_images(&cli, "hello", &["aGk="], &stop)
            .unwrap()
            .0;
        assert_eq!(text.matches("--model demo-fast").count(), 1, "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tb61_codex_speed_args_preserve_model_and_respect_custom_config() {
        let words = |s: &str| s.split(' ').map(str::to_string).collect::<Vec<_>>();
        let cli = UserCli {
            model_list: CliModelList::Codex,
            prompt_args: words("exec --skip-git-repo-check --ephemeral --sandbox read-only -"),
            ..plain("codex")
        };
        let cfg = parse_codex_top_config(
            "# comment\nmodel = \"gpt-demo\"\nmodel_reasoning_effort = \"xhigh\"\napi_key = \"SECRET-VALUE\"\n[mcp_servers.x]\ncommand = \"node\"\nprofile = \"ignored-in-table\"\n",
        );
        assert_eq!(
            cfg,
            CodexTopConfig {
                model: Some("gpt-demo".into()),
                has_custom_provider: false,
                has_profile: false,
            }
        );
        // Secret values and table keys never enter CodexTopConfig.
        assert!(!format!("{cfg:?}").contains("SECRET"));

        let mut args = cli.prompt_args.clone();
        apply_codex_speed_args(&cli, &mut args, &cfg, true);
        assert_eq!(args.iter().filter(|a| *a == "--ignore-user-config").count(), 1);
        assert_eq!(args.iter().filter(|a| *a == "model_reasoning_effort=\"medium\"").count(), 1);
        assert_eq!(args.iter().filter(|a| *a == "--model").count(), 1);
        assert!(args.windows(2).any(|w| w == ["--model", "gpt-demo"]));

        // User's selected_model wins over config.toml model.
        let mut chosen = cli.clone();
        chosen.selected_model = Some("demo-alt".into());
        let mut args = chosen.prompt_args.clone();
        add_model_args(&chosen, &mut args);
        apply_codex_speed_args(&chosen, &mut args, &cfg, true);
        assert_eq!(args.iter().filter(|a| *a == "--model").count(), 1);
        assert!(args.windows(2).any(|w| w == ["--model", "demo-alt"]));

        // Custom provider or profile keeps user config untouched.
        for raw in [
            "model = \"gpt-demo\"\nmodel_provider = \"custom\"\n",
            "model = \"gpt-demo\"\nprofile = \"work\"\n",
        ] {
            let custom = parse_codex_top_config(raw);
            let mut args = cli.prompt_args.clone();
            apply_codex_speed_args(&cli, &mut args, &custom, true);
            assert_eq!(args, cli.prompt_args, "{raw}");
        }

        // User's own reasoning effort flag is not duplicated.
        let mut own = cli.clone();
        own.prompt_args = words("exec -c model_reasoning_effort=\"high\" -");
        let mut args = own.prompt_args.clone();
        apply_codex_speed_args(&own, &mut args, &cfg, true);
        assert!(!args.iter().any(|a| a == "model_reasoning_effort=\"medium\""));
        assert_eq!(args.iter().filter(|a| *a == "--ignore-user-config").count(), 1);
    }

    #[test]
    fn tb62_older_codex_without_ignore_flag_uses_old_args_and_claude_effort() {
        let words = |s: &str| s.split(' ').map(str::to_string).collect::<Vec<_>>();
        let codex = UserCli {
            model_list: CliModelList::Codex,
            prompt_args: words("exec --ephemeral -"),
            ..plain("codex")
        };
        let cfg = parse_codex_top_config("model = \"gpt-demo\"\n");
        let mut args = codex.prompt_args.clone();
        apply_codex_speed_args(&codex, &mut args, &cfg, false);
        assert_eq!(args, codex.prompt_args);

        let claude = UserCli {
            model_list: CliModelList::Claude,
            prompt_args: words("-p --safe-mode"),
            ..plain("claude")
        };
        let mut args = claude.prompt_args.clone();
        apply_claude_effort_args(&claude, &mut args, true);
        assert_eq!(args, words("-p --safe-mode --effort medium"));
        apply_claude_effort_args(&claude, &mut args, true);
        assert_eq!(args.iter().filter(|a| *a == "--effort").count(), 1);

        let mut own_effort = claude.clone();
        own_effort.prompt_args = words("-p --effort high --safe-mode");
        let mut args = own_effort.prompt_args.clone();
        apply_claude_effort_args(&own_effort, &mut args, true);
        assert_eq!(args, own_effort.prompt_args);
    }
}
