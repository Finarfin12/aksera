//! Real-AI check for Phase 2 (F4 sentence style, F5 release package).
//! Run by hand, spends 4 requests total:
//! `AKSERA_REAL_AI_OUT=<file> cargo test -p font-editor-agent --test real_ai_p2 -- --ignored --nocapture`
use font_editor_agent::assistance::*;
use font_editor_agent::providers::{run_cli_prompt, UserCli};

fn claude() -> UserCli {
    UserCli {
        id: "claude".into(),
        name: "Claude Code".into(),
        command: "claude".into(),
        version_args: vec![],
        prompt_args: vec!["-p".into(), "--output-format".into(), "text".into()],
        prompt_stdin: false,
    }
}

fn log(out: &mut String, s: String) {
    println!("{s}");
    out.push_str(&s);
    out.push('\n');
}

#[test]
#[ignore]
fn real_ai_p2_four_requests() {
    let Some(path) = std::env::var_os("AKSERA_REAL_AI_OUT") else {
        return;
    };
    let cli = claude();
    let mut out = String::new();
    // F4: one supported sentence, one unsupported sentence.
    for sentence in [
        "make the letters a bit heavier",
        "redraw every letter as flowing script handwriting",
    ] {
        let p = style_prompt(true, sentence);
        let r = run_cli_prompt(&cli, &p);
        log(&mut out, format!("F4 sentence={sentence:?}"));
        match r {
            Ok((text, ms)) => {
                log(
                    &mut out,
                    format!("  raw ({ms} ms): {}", text.replace('\n', " ")),
                );
                log(
                    &mut out,
                    format!("  parsed: {:?}", parse_style_answer(&text)),
                );
            }
            Err(e) => log(&mut out, format!("  ERROR: {e}")),
        }
    }
    // F5: English and Indonesian, facts only.
    let chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZ abcdefghijklmnopqrstuvwxyz0123456789";
    for (en, license) in [(true, false), (false, true)] {
        let f = ReleasePromptFacts {
            family: "ZZTest Sans".into(),
            style: "Regular".into(),
            glyph_count: 63,
            chars: chars.into(),
            has_copyright: true,
            has_license: license,
        };
        let r = run_cli_prompt(&cli, &release_prompt(en, &f));
        log(&mut out, format!("F5 en={en} license_present={license}"));
        match r {
            Ok((text, ms)) => {
                log(
                    &mut out,
                    format!("  raw ({ms} ms): {}", text.replace('\n', " ")),
                );
                let parsed = parse_release_answer(&text);
                if let Ok(a) = &parsed {
                    if let Some(s) = &a.specimen {
                        let bad: Vec<char> = s
                            .chars()
                            .filter(|c| !chars.contains(*c) && !c.is_whitespace())
                            .collect();
                        log(&mut out, format!("  specimen chars outside list: {bad:?}"));
                    }
                }
                log(&mut out, format!("  parsed: {parsed:?}"));
            }
            Err(e) => log(&mut out, format!("  ERROR: {e}")),
        }
    }
    std::fs::write(path, out).unwrap();
}
