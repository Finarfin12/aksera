//! Real-AI measurement for stage I (Test Plan #5): draw `a` on a test font containing `n`, `o`, `H`.
//! Run by hand:
//! `AKSERA_REAL_AI_LABEL=before AKSERA_REAL_AI_OUT=<dir> cargo test -p font-editor-agent --test real_ai_stage_i -- --ignored --nocapture`
use font_editor_agent::chat_agent::{
    AgentMode, Progress, StagingFont, TurnRequest, run_turn,
};
use font_editor_agent::providers::{AiConfig, CliImageInput, PresetsFile, UserCli, run_cli_prompt_images};
use font_editor_agent::render::render_glyph_png;
use font_editor_agent::{CommandEntry, FontHost, FontMeta, GlyphEntry};
use font_editor_core::{Contour, Glyph, KerningModel, Node, Point, ellipse, rectangle};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

const RUNS: usize = 3;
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
                category: if name == "H" { "upper" } else { "lower" }.into(),
                filled: !g.contours.is_empty() || !g.components.is_empty(),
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
    let mut glyphs = BTreeMap::new();
    // H: two 85-unit vertical stems and an 80-unit crossbar at y = 310..390.
    glyphs.insert(
        "H".into(),
        Glyph {
            contours: vec![
                rectangle(Point::new(60.0, 0.0), Point::new(145.0, 700.0)),
                rectangle(Point::new(455.0, 0.0), Point::new(540.0, 700.0)),
                rectangle(Point::new(145.0, 310.0), Point::new(455.0, 390.0)),
            ],
            width: 600.0,
            ..Glyph::default()
        },
    );
    // n: two vertical stems joined by a flat arch top.
    glyphs.insert(
        "n".into(),
        Glyph {
            contours: vec![
                rectangle(Point::new(60.0, 0.0), Point::new(140.0, 500.0)),
                rectangle(Point::new(380.0, 0.0), Point::new(460.0, 500.0)),
                Contour {
                    nodes: vec![
                        Node::corner(Point::new(140.0, 420.0)),
                        Node::corner(Point::new(380.0, 420.0)),
                        Node::corner(Point::new(380.0, 500.0)),
                        Node::corner(Point::new(140.0, 500.0)),
                    ],
                    closed: true,
                },
            ],
            width: 520.0,
            ..Glyph::default()
        },
    );
    // o: outer ellipse and inner counter ellipse.
    glyphs.insert(
        "o".into(),
        Glyph {
            contours: vec![
                ellipse(Point::new(50.0, -10.0), Point::new(490.0, 510.0)),
                ellipse(Point::new(130.0, 65.0), Point::new(410.0, 435.0)),
            ],
            width: 540.0,
            ..Glyph::default()
        },
    );
    // a: empty target glyph.
    glyphs.insert("a".into(), Glyph { width: 520.0, ..Glyph::default() });
    StagingFont::capture(&Fixture(glyphs))
}

fn codex_cli() -> UserCli {
    let mut cli = AiConfig::from_presets(&PresetsFile::load_or_builtin(&[]))
        .clis
        .into_iter()
        .find(|c| c.id == "codex")
        .expect("codex preset");
    if let Ok(model) = std::env::var("AKSERA_REAL_AI_MODEL")
        && !model.trim().is_empty()
    {
        cli.selected_model = Some(model.trim().to_string());
    }
    cli
}

#[test]
#[ignore]
fn real_ai_stage_i_draw_a_three_times() {
    let label = std::env::var("AKSERA_REAL_AI_LABEL").unwrap_or_else(|_| "run".into());
    let out_dir = std::env::var_os("AKSERA_REAL_AI_OUT").map(std::path::PathBuf::from);
    if let Some(ref d) = out_dir {
        let _ = std::fs::create_dir_all(d);
    }
    let cli = codex_cli();
    let runs = std::env::var("AKSERA_REAL_AI_RUNS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(RUNS);
    println!("=== stage_i label={label} model={:?} runs={runs} ===", cli.selected_model);
    let mut summary = format!("label={label} model={:?}\n", cli.selected_model);
    for i in 1..=runs {
        let req = TurnRequest {
            mode: AgentMode::Agent,
            prompt: "Gambar huruf a".into(),
            history: Vec::new(),
            english: false,
            pro: true,
            ui_blocked: false,
            tokens_used: 0,
            token_limit: 0,
            reads_images: cli.image_input != CliImageInput::None,
            review: true,
            skills: Vec::new(),
            references: Vec::new(),
            brief: String::new(),
            active_glyph: Some("a".into()),
            variant: None,
        };
        let cancel = AtomicBool::new(false);
        let started = Instant::now();
        let mut calls = 0u32;
        let mut first_draw_s: Option<f64> = None;
        let mut tool_log = Vec::<String>::new();
        let outcome = run_turn(
            fixture(),
            &req,
            &cancel,
            |ask| {
                if calls >= MAX_REQUESTS {
                    return Err("Request budget reached".into());
                }
                calls += 1;
                let pictures: Vec<&str> = ask.images.iter().map(|s| s.png_base64.as_str()).collect();
                let res = run_cli_prompt_images(&cli, &format!("{}\n{}", ask.system, ask.user), &pictures, &cancel);
                res.map(|(text, tokens, _)| (text, tokens))
            },
            |p| {
                if let Progress::ToolDone { step, ok, changed, shapes: _ } = p {
                    tool_log.push(format!("{}(ok={ok},chg={:?})", step.tool, changed));
                    if ok && !changed.is_empty() && first_draw_s.is_none() {
                        first_draw_s = Some(started.elapsed().as_secs_f64());
                    }
                }
            },
        );
        let dur_s = started.elapsed().as_secs_f64();
        let first = first_draw_s.map(|v| format!("{v:.1}s")).unwrap_or_else(|| "-".into());
        let line = format!(
            "run {i}: status={:?} review={:?} calls={calls} duration={dur_s:.1}s first_draw={first} tokens={} score={}->{} changed={:?} tools=[{}]",
            outcome.status,
            outcome.review,
            outcome.tokens,
            outcome.check_before,
            outcome.check_after,
            outcome.changed_glyphs,
            tool_log.join(", ")
        );
        println!("{line}");
        summary.push_str(&line);
        summary.push('\n');
        if let (Some(dir), Some(change)) = (&out_dir, &outcome.change) {
            let mut tmp = Fixture(BTreeMap::new());
            let base = fixture();
            for name in base.glyph_names() {
                if let Some(g) = base.get_glyph(&name) {
                    tmp.0.insert(name, g);
                }
            }
            if change.apply(&mut tmp, "eval").is_ok() {
                if let Some(g) = tmp.0.get("a") {
                    if let Ok(png) = render_glyph_png(g, 1000, 800.0, -200.0, 320) {
                        let _ = std::fs::write(dir.join(format!("{label}-run{i}-a.png")), png);
                    }
                }
            }
        }
    }
    if let Some(ref d) = out_dir {
        let _ = std::fs::write(d.join(format!("measure-{label}.txt")), summary);
    }
}
