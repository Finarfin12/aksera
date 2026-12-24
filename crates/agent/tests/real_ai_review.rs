//! Real-AI check of the picture review (0.10.0), on a font made here. Run by hand:
//! `AKSERA_REAL_AI_CLI=claude AKSERA_REAL_AI_OUT=<folder> cargo test -p font-editor-agent --test real_ai_review -- --ignored --nocapture`
use font_editor_agent::chat_agent::{AgentMode, Progress, ReviewState, StagingFont, TurnRequest, TurnStatus, run_turn};
use font_editor_agent::providers::{AiConfig, CliImageInput, PresetsFile, UserCli, run_cli_prompt_images};
use font_editor_agent::{CommandEntry, FontHost, FontMeta, GlyphEntry};
use font_editor_core::{Glyph, KerningModel, rectangle};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

const MAX_REQUESTS: u32 = 16;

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
fn real_ai_checks_its_drawing_with_a_picture() {
    let folder = std::path::PathBuf::from(std::env::var_os("AKSERA_REAL_AI_OUT").expect("AKSERA_REAL_AI_OUT is required"));
    let cli = selected_cli();
    let req = TurnRequest {
        brief: String::new(),
        references: Vec::new(),
        mode: AgentMode::Agent,
        prompt: "Redraw @A as a capital letter A with two slanted strokes and a crossbar, strokes about 80 units thick.".into(),
        history: Vec::new(),
        english: true,
        pro: true,
        ui_blocked: false,
        tokens_used: 0,
        token_limit: 0,
        reads_images: cli.image_input != CliImageInput::None,
        review: true,
        skills: Vec::new(),
        active_glyph: None,
        variant: None,
    };
    let cancel = AtomicBool::new(false);
    let (mut requests, mut pictured, mut out) = (0, 0, format!("cli={}\n", cli.id));
    let started = Instant::now();
    let mut review_started = None;
    let outcome = run_turn(
        fixture(),
        &req,
        &cancel,
        |ask| {
            if requests == MAX_REQUESTS {
                return Err("Request budget of this test is used up.".into());
            }
            requests += 1;
            if let Some(png) = ask.images.first() {
                pictured += 1;
                std::fs::write(folder.join(format!("review-{}.png.b64", cli.id)), &png.png_base64).unwrap();
            }
            let pictures: Vec<&str> = ask.images.iter().map(|s| s.png_base64.as_str()).collect();
            let answer = run_cli_prompt_images(&cli, &format!("{}\n{}", ask.system, ask.user), &pictures, &cancel);
            match &answer {
                Ok((text, tokens, estimated)) => out.push_str(&format!("raw ({tokens} tokens, estimated {estimated}, {} pictures): {text}\n", pictures.len())),
                Err(e) => out.push_str(&format!("ERROR: {e}\n")),
            }
            answer.map(|(text, tokens, _)| (text, tokens))
        },
        |step| {
            if step == Progress::Reviewing {
                review_started = Some(Instant::now());
            }
        },
    );
    out.push_str(&format!(
        "status={:?} review={:?} score={}->{} changed={:?} requests={requests} pictured={pictured} seconds={:.1} review_seconds={:.1} tokens={}\nwork={:?}\nreply={}\n",
        outcome.status,
        outcome.review,
        outcome.check_before,
        outcome.check_after,
        outcome.changed_glyphs,
        started.elapsed().as_secs_f32(),
        review_started.map_or(0.0, |t| t.elapsed().as_secs_f32()),
        outcome.tokens,
        outcome.work,
        outcome.reply
    ));
    println!("{out}");
    std::fs::write(folder.join(format!("review-{}.txt", cli.id)), &out).unwrap();

    assert_eq!(outcome.status, TurnStatus::Done);
    assert!(pictured > 0, "no picture was sent");
    assert!(matches!(outcome.review, ReviewState::Kept | ReviewState::RolledBack), "{:?}", outcome.review);
}
