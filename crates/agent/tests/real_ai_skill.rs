//! Real-AI check that the Agent opens a matching user skill by itself (0.10.0, stage C).
//! Run by hand, sends at most 6 requests total:
//! `AKSERA_REAL_AI_OUT=<file> cargo test -p font-editor-agent --test real_ai_skill -- --ignored --nocapture`
use font_editor_agent::chat_agent::{
    AgentMode, StagingFont, TurnRequest, TurnStatus, run_turn,
};
use font_editor_agent::providers::{AiConfig, PresetsFile, UserCli, run_cli_prompt};
use font_editor_agent::user_skills::UserSkill;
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

#[test]
#[ignore]
fn real_ai_opens_the_matching_skill() {
    let path = std::env::var_os("AKSERA_REAL_AI_OUT")
        .expect("AKSERA_REAL_AI_OUT is required when running this ignored test");
    let cli = selected_cli();
    let mut budget = TOTAL_REQUESTS;
    let skill = |name: &str, summary: &str, instructions: &str| UserSkill {
        name: name.into(),
        summary: summary.into(),
        instructions: instructions.into(),
    };
    // Only the skill text says which number to use, so the result shows it was read.
    let req = TurnRequest {
        brief: String::new(),
        references: Vec::new(),
        mode: AgentMode::Agent,
        prompt: "Prepare the spacing of @A for posters.".into(),
        history: Vec::new(),
        english: true,
        pro: true,
        ui_blocked: false,
        tokens_used: 0,
        token_limit: 0,
        reads_images: false,
        review: false,
        skills: vec![
            skill(
                "poster-spacing",
                "House rule for poster spacing",
                "Set the left and right sidebearing of the named glyph to 37 units.",
            ),
            skill(
                "caption-kerning",
                "House rule for kerning captions",
                "Kern the pair A n by -20 units.",
            ),
        ],
        active_glyph: None,
        variant: None,
    };
    let mut out = format!("cli={}\nprompt={}\n", cli.id, req.prompt);
    let outcome = run_turn(
        fixture(),
        &req,
        &AtomicBool::new(false),
        |ask| {
            if budget == 0 {
                return Err("Request budget of this test is used up.".into());
            }
            budget -= 1;
            let answer = run_cli_prompt(&cli, &format!("{}\n{}", ask.system, ask.user));
            match &answer {
                Ok((text, tokens)) => out.push_str(&format!("raw ({tokens} tokens): {text}\n")),
                Err(e) => out.push_str(&format!("ERROR: {e}\n")),
            }
            answer
        },
        |_| {},
    );
    out.push_str(&format!(
        "status={:?} work={:?} changed={:?}\nreply={}\nrequests={}\n",
        outcome.status,
        outcome.work,
        outcome.changed_glyphs,
        outcome.reply,
        TOTAL_REQUESTS - budget
    ));
    println!("{out}");
    std::fs::write(&path, &out).unwrap();

    assert_eq!(outcome.status, TurnStatus::Done, "Agent turn failed");
    let opened: Vec<_> = outcome
        .work
        .iter()
        .filter(|step| step.tool == "load_skill")
        .map(|step| step.args["name"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(opened, vec!["poster-spacing".to_string()]);
    let mut font = fixture();
    let change = outcome.change.expect("Agent turn must stage a change");
    change.apply(&mut font, "AI: Agent").expect("the plan applies to the fixture");
    let a = font.get_glyph("A").unwrap();
    assert_eq!(a.width, 364.0, "lsb 37 + outline 290 + rsb 37");
}
