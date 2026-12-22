//! Real-AI check for Phase 2 (F4 sentence style, F5 release package).
//! Run by hand, spends 4 requests total:
//! `AKSERA_REAL_AI_OUT=<file> cargo test -p font-editor-agent --test real_ai_p2 -- --ignored --nocapture`
use font_editor_agent::assistance::*;
use font_editor_agent::providers::{run_cli_prompt, AiConfig, PresetsFile, UserCli};

fn selected_cli() -> UserCli {
    let want = std::env::var("AKSERA_REAL_AI_CLI").unwrap_or_else(|_| "claude".into());
    let cfg = AiConfig::from_presets(&PresetsFile::load_or_builtin(&[]));
    cfg.clis
        .into_iter()
        .find(|c| c.id == want)
        .unwrap_or_else(|| panic!("Unknown AKSERA_REAL_AI_CLI preset: {want}"))
}

fn log(out: &mut String, s: String) {
    println!("{s}");
    out.push_str(&s);
    out.push('\n');
}

#[test]
#[ignore]
fn real_ai_p2_four_requests() {
    let path = std::env::var_os("AKSERA_REAL_AI_OUT")
        .expect("AKSERA_REAL_AI_OUT is required when running this ignored test");
    let cli = selected_cli();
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
                std::fs::write(&path, &out).unwrap();
                let answer = parse_style_answer(&text).expect("F4 must return valid JSON/schema");
                assert!(!answer.explanation.trim().is_empty());
                if sentence.contains("handwriting") {
                    assert_eq!(answer.effect, "unsupported");
                } else {
                    assert_eq!(answer.effect, "bolden");
                    assert!(
                        answer.amount.is_finite() && answer.amount > 0.0 && answer.amount <= 100.0
                    );
                }
            }
            Err(e) => {
                log(&mut out, format!("  ERROR: {e}"));
                std::fs::write(&path, &out).unwrap();
                panic!("F4 request failed: {e}");
            }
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
                std::fs::write(&path, &out).unwrap();
                let answer = parsed.as_ref().expect("F5 must return valid JSON/schema");
                assert!(answer.name.as_ref().is_some_and(|s| !s.trim().is_empty()));
                assert!(answer.short.as_ref().is_some_and(|s| !s.trim().is_empty()));
                assert!(answer.long.as_ref().is_some_and(|s| !s.trim().is_empty()));
                let specimen = answer.specimen.as_ref().expect("F5 specimen missing");
                assert!(!specimen.trim().is_empty());
                assert!(
                    specimen
                        .chars()
                        .all(|c| chars.contains(c) || c.is_whitespace()),
                    "F5 specimen uses unavailable characters"
                );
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
            Err(e) => {
                log(&mut out, format!("  ERROR: {e}"));
                std::fs::write(&path, &out).unwrap();
                panic!("F5 request failed: {e}");
            }
        }
    }
    std::fs::write(path, out).unwrap();
}
