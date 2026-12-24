//! Real-AI check that the Agent draws a letter from a prompt (Phase 3B).
//! Run by hand, sends at most 8 requests, and writes the log plus an SVG beside it for a look:
//! `AKSERA_REAL_AI_OUT=<file> cargo test -p font-editor-agent --test real_ai_draw -- --ignored --nocapture`
use font_editor_agent::chat_agent::{
    AgentMode, StagingFont, TurnRequest, TurnStatus, run_turn,
};
use font_editor_agent::providers::{AiConfig, PresetsFile, UserCli, run_cli_prompt};
use font_editor_agent::{CommandEntry, FontHost, FontMeta, GlyphEntry};
use font_editor_core::boolean::{contours_to_bezpath, normalize_winding};
use font_editor_core::check::{RuleCode, check_glyph};
use font_editor_core::glyph_draft::typical_stem;
use font_editor_core::{Glyph, KerningModel, ellipse, rectangle};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;

const TOTAL_REQUESTS: u32 = 8;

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
                category: "upper".into(),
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
    let mut ring = vec![
        ellipse((40.0, -10.0).into(), (680.0, 710.0).into()),
        ellipse((130.0, 70.0).into(), (590.0, 630.0).into()),
    ];
    normalize_winding(&mut ring);
    let stem = vec![rectangle((80.0, 0.0).into(), (170.0, 700.0).into())];
    let glyphs = [("O", ring, 720.0), ("I", stem, 250.0)]
        .into_iter()
        .map(|(name, contours, width)| (name.to_string(), Glyph { contours, width, ..Glyph::default() }))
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

fn svg(font: &StagingFont) -> String {
    let (mut x, mut paths) = (0.0, String::new());
    for name in ["O", "S", "I"] {
        if let Some(g) = font.get_glyph(name) {
            let d = contours_to_bezpath(&g.contours).to_svg();
            paths += &format!("<path transform=\"translate({x} 800) scale(1 -1)\" d=\"{d}\"/>\n");
            x += g.width;
        }
    }
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {x} 1000\"><rect width=\"100%\" height=\"100%\" fill=\"white\"/>\n{paths}</svg>")
}

#[test]
#[ignore]
fn real_ai_draws_s_with_the_weight_of_o() {
    let path = std::env::var_os("AKSERA_REAL_AI_OUT")
        .expect("AKSERA_REAL_AI_OUT is required when running this ignored test");
    let cli = selected_cli();
    let mut budget = TOTAL_REQUESTS;
    let req = TurnRequest {
        brief: String::new(),
        references: Vec::new(),
        mode: AgentMode::Agent,
        prompt: "/buat-glyph buat huruf @S mengikuti ketebalan @O".into(),
        history: Vec::new(),
        english: false,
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
        "status={:?} work={:?} changed={:?} score={}->{} ms={}\nreply={}\nflagged={:?}\nrequests={}\n",
        outcome.status, outcome.work, outcome.changed_glyphs, outcome.check_before, outcome.check_after,
        outcome.duration_ms, outcome.reply, outcome.flagged, TOTAL_REQUESTS - budget
    ));
    let mut font = fixture();
    let reference = typical_stem(&font.get_glyph("O").unwrap()).unwrap();
    if let Some(change) = outcome.change {
        change.apply(&mut font, "AI: Agent").expect("the plan applies to the fixture");
    }
    let drawn = font.get_glyph("S");
    let stem = drawn.as_ref().and_then(typical_stem);
    out.push_str(&format!("stem O={reference} S={stem:?}\n"));
    std::fs::write(&path, &out).unwrap();
    std::fs::write(std::path::Path::new(&path).with_extension("svg"), svg(&font)).unwrap();

    assert_eq!(outcome.status, TurnStatus::Done, "Agent turn failed");
    let s = drawn.expect("S must exist");
    assert!(!s.contours.is_empty(), "S must have an outline");
    assert!(check_glyph("S", &s, &[]).iter().all(|f| f.code != RuleCode::C4), "S crosses itself");
    let stem = stem.expect("S has a measurable stroke");
    assert!((stem - reference).abs() <= 0.2 * reference, "stem {stem} is far from {reference}");
}
