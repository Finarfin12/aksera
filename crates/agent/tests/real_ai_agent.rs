//! Real-AI check for the Agent panel loop (Phase 3A).
//! Run by hand, sends at most 6 requests total:
//! `AKSERA_REAL_AI_OUT=<file> cargo test -p font-editor-agent --test real_ai_agent -- --ignored --nocapture`
use font_editor_agent::chat_agent::{
    AgentMode, AskImage, StagingFont, TurnOutcome, TurnRequest, TurnStatus, run_turn,
};
use font_editor_agent::providers::{AiConfig, PresetsFile, UserCli, run_cli_prompt, run_cli_prompt_images};
use font_editor_agent::render::{render_glyph_png, to_base64};
use font_editor_agent::{CommandEntry, FontHost, FontMeta, GlyphEntry};
use font_editor_core::{Glyph, KerningModel, rectangle};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;

const TOTAL_REQUESTS: u32 = 6;

struct Fixture(BTreeMap<String, Glyph>);

impl FontHost for Fixture {
    fn font_meta(&self) -> FontMeta {
        FontMeta {
            family_name: "ZZTest Sans".into(),
            style_name: "Regular".into(),
            upm: 1000,
            ascender: 800.0,
            cap_height: 700.0,
            x_height: 500.0,
            descender: -200.0,
        }
    }
    fn list_glyphs(&self) -> Vec<GlyphEntry> {
        self.0
            .iter()
            .map(|(name, g)| GlyphEntry {
                name: name.clone(),
                unicode: name.chars().next().map(|c| c as u32),
                category: if name == "A" { "upper" } else { "lower" }.into(),
                filled: true,
                width: g.width,
            })
            .collect()
    }
    fn resolve_char(&self, ch: char) -> Option<String> {
        Some(ch.to_string()).filter(|n| self.0.contains_key(n))
    }
    fn get_glyph(&self, name: &str) -> Option<Glyph> {
        self.0.get(name).cloned()
    }
    fn get_resolved_glyph(&self, name: &str) -> Option<Glyph> {
        self.get_glyph(name)
    }
    fn set_glyph(&mut self, name: &str, glyph: Glyph) -> Result<(), String> {
        self.0.insert(name.into(), glyph);
        Ok(())
    }
    fn kerning_model(&self) -> KerningModel {
        KerningModel::default()
    }
    fn set_kerning_model(&mut self, _model: KerningModel) -> Result<(), String> {
        Ok(())
    }
    fn ai_commands(&self, _pro: bool) -> Vec<CommandEntry> {
        Vec::new()
    }
    fn run_ai_command(&mut self, _id: &str) -> Result<String, String> {
        Err("none".into())
    }
    fn begin_ai_undo(&mut self) -> Value {
        Value::Null
    }
    fn commit_ai_undo(&mut self, _snapshot: Value, _label: &str) {}
}

fn fixture() -> StagingFont {
    let glyphs = [("A", 700.0), ("n", 500.0)]
        .into_iter()
        .map(|(name, top)| {
            let glyph = Glyph {
                contours: vec![rectangle((10.0, 0.0).into(), (300.0, top).into())],
                width: 500.0,
                ..Glyph::default()
            };
            (name.to_string(), glyph)
        })
        .collect();
    StagingFont::capture(&Fixture(glyphs))
}

fn selected_cli() -> UserCli {
    let want = std::env::var("AKSERA_REAL_AI_CLI").unwrap_or_else(|_| "claude".into());
    AiConfig::from_presets(&PresetsFile::load_or_builtin(&[]))
        .clis
        .into_iter()
        .find(|c| c.id == want)
        .unwrap_or_else(|| panic!("Unknown AKSERA_REAL_AI_CLI preset: {want}"))
}

fn turn(
    cli: &UserCli,
    mode: AgentMode,
    prompt: &str,
    budget: &mut u32,
    out: &mut String,
) -> TurnOutcome {
    let req = TurnRequest {
        brief: String::new(),
        references: Vec::new(),
        mode,
        prompt: prompt.into(),
        history: Vec::new(),
        english: true,
        pro: true,
        ui_blocked: false,
        tokens_used: 0,
        token_limit: 0,
        reads_images: false,
        review: false,
        skills: Vec::new(),
        active_glyph: None,
        variant: None,
    };
    out.push_str(&format!("\n== {mode:?}: {prompt}\n"));
    let outcome = run_turn(
        fixture(),
        &req,
        &AtomicBool::new(false),
        |ask| {
            if *budget == 0 {
                return Err("Request budget of this test is used up.".into());
            }
            *budget -= 1;
            let answer = run_cli_prompt(cli, &format!("{}\n{}", ask.system, ask.user));
            match &answer {
                Ok((text, tokens)) => out.push_str(&format!("raw ({tokens} tokens): {text}\n")),
                Err(e) => out.push_str(&format!("ERROR: {e}\n")),
            }
            answer
        },
        |_| {},
    );
    out.push_str(&format!(
        "status={:?} work={:?} changed={:?} score={}->{}\nreply={}\n",
        outcome.status,
        outcome.work,
        outcome.changed_glyphs,
        outcome.check_before,
        outcome.check_after,
        outcome.reply
    ));
    outcome
}

#[test]
#[ignore]
fn real_ai_agent_ask_then_spacing_fix() {
    let path = std::env::var_os("AKSERA_REAL_AI_OUT")
        .expect("AKSERA_REAL_AI_OUT is required when running this ignored test");
    let cli = selected_cli();
    let mut budget = TOTAL_REQUESTS;
    let mut out = format!("cli={}\n", cli.id);

    // The second case keeps at least four of the six requests.
    let mut ask_budget = 2;
    let ask = turn(
        &cli,
        AgentMode::Ask,
        "How wide is @A? Answer with the number.",
        &mut ask_budget,
        &mut out,
    );
    budget -= 2 - ask_budget;
    let fix = turn(
        &cli,
        AgentMode::Agent,
        "Set the left and right sidebearing of @A to 50 units.",
        &mut budget,
        &mut out,
    );
    out.push_str(&format!("requests={}\n", TOTAL_REQUESTS - budget));
    println!("{out}");
    std::fs::write(&path, &out).unwrap();

    assert_eq!(ask.status, TurnStatus::Done, "Ask turn failed");
    assert!(ask.change.is_none(), "Ask must not change the font");
    assert!(ask.reply.contains("500"), "Ask reply lacks the width");
    assert_eq!(fix.status, TurnStatus::Done, "Agent turn failed");
    assert_eq!(fix.changed_glyphs, vec!["A".to_string()]);
    let mut font = fixture();
    let change = fix.change.expect("Agent turn must stage a change");
    change.apply(&mut font, "AI: Agent").expect("the plan applies to the fixture");
    let a = font.get_glyph("A").unwrap();
    assert_eq!(a.width, 390.0, "lsb 50 + outline 290 + rsb 50");
}

/// A reference picture reaches the model through a whole turn (0.10.0). At most 2 requests:
/// `AKSERA_REAL_AI_CLI=codex cargo test -p font-editor-agent --test real_ai_agent reference -- --ignored --nocapture`
#[test]
#[ignore]
fn real_ai_agent_reads_a_reference_picture() {
    let cli = selected_cli();
    // A hand-made capital H. The font of this test holds only A and n, so only the picture tells.
    let bar = |a: (f64, f64), b: (f64, f64)| rectangle(a.into(), b.into());
    let sketch = Glyph {
        contours: vec![
            bar((100.0, 0.0), (220.0, 700.0)),
            bar((480.0, 0.0), (600.0, 700.0)),
            bar((220.0, 300.0), (480.0, 400.0)),
        ],
        width: 700.0,
        ..Glyph::default()
    };
    let png = to_base64(&render_glyph_png(&sketch, 1000, 800.0, -200.0, 600).unwrap());
    let req = TurnRequest {
        brief: String::new(),
        references: vec![AskImage { label: "sketch.png".into(), png_base64: png }],
        mode: AgentMode::Ask,
        prompt: "Which capital letter is drawn in my reference picture? Answer with that one letter.".into(),
        history: Vec::new(),
        english: true,
        pro: true,
        ui_blocked: false,
        tokens_used: 0,
        token_limit: 0,
        reads_images: true,
        review: false,
        skills: Vec::new(),
        active_glyph: None,
        variant: None,
    };
    let mut requests = 0;
    let outcome = run_turn(
        fixture(),
        &req,
        &AtomicBool::new(false),
        |ask| {
            requests += 1;
            if requests > 2 {
                return Err("Request budget of this test is used up.".into());
            }
            let images: Vec<&str> = ask.images.iter().map(|i| i.png_base64.as_str()).collect();
            let prompt = format!("{}\n{}", ask.system, ask.user);
            let (text, tokens, estimated) =
                run_cli_prompt_images(&cli, &prompt, &images, &AtomicBool::new(false))?;
            println!("images={} tokens={tokens} estimated={estimated} raw={text}", images.len());
            Ok((text, tokens))
        },
        |_| {},
    );
    println!("cli={} image_input={:?} reply={}", cli.id, cli.image_input, outcome.reply);
    assert_eq!(outcome.status, TurnStatus::Done, "{}", outcome.reply);
    assert!(outcome.reply.split(|c: char| !c.is_alphanumeric()).any(|w| w == "H"), "{}", outcome.reply);
}
