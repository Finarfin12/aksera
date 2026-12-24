//! Real-AI quality evaluation for Aksera 0.10.0 stage E (Test Plan section 2 #6).
//! 12 fixed prompts: 6 drawing (L, C, T, o, S, n), 3 spacing, 3 kerning.
//!
//! Run by hand:
//! `AKSERA_EVAL_CLI=codex AKSERA_EVAL_GROUP=draw AKSERA_EVAL_REVIEW=both AKSERA_EVAL_OUT=<dir> cargo test -p font-editor-agent --test real_ai_eval -- --ignored --nocapture`
//!
//! Env vars:
//! - `AKSERA_EVAL_CLI`: `codex` or `claude` (default `claude`)
//! - `AKSERA_EVAL_MODEL`: optional model override
//! - `AKSERA_EVAL_GROUP`: `draw`, `space`, `kern`, or `all` (default `all`)
//! - `AKSERA_EVAL_REVIEW`: `on`, `off`, or `both` (default `both`)
//! - `AKSERA_EVAL_RUNS`: runs per prompt per review mode (default `3`)
//! - `AKSERA_EVAL_OUT`: output directory for reports and PNG sheets
use font_editor_agent::chat_agent::{
    AgentMode, StagingFont, TurnRequest, TurnStatus, run_turn,
};
use font_editor_agent::providers::{
    AiConfig, CliImageInput, PresetsFile, UserCli, run_cli_prompt_images,
};
use font_editor_agent::render::{encode_rgba_png, render_glyph_png, render_text_png};
use font_editor_agent::{CommandEntry, FontHost, FontMeta, GlyphEntry};
use font_editor_core::{
    Contour, Glyph, KerningModel, Node, Point, check::{Severity, check_glyph}, ellipse, flatten_glyph_segments,
    rectangle,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

const MAX_REQUESTS: u32 = 16;

struct Fixture(BTreeMap<String, Glyph>, KerningModel);

impl FontHost for Fixture {
    fn font_meta(&self) -> FontMeta {
        FontMeta {
            family_name: "ZZTest Eval".into(),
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
                category: if name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                    "upper"
                } else {
                    "lower"
                }
                .into(),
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
        self.1.clone()
    }
    fn set_kerning_model(&mut self, model: KerningModel) -> Result<(), String> {
        self.1 = model;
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

fn glyph_h(lsb: f64, rsb: f64) -> Glyph {
    let inner_w = 480.0;
    let w = lsb + inner_w + rsb;
    Glyph {
        contours: vec![
            rectangle(Point::new(lsb, 0.0), Point::new(lsb + 85.0, 700.0)),
            rectangle(Point::new(lsb + inner_w - 85.0, 0.0), Point::new(lsb + inner_w, 700.0)),
            rectangle(Point::new(lsb + 85.0, 310.0), Point::new(lsb + inner_w - 85.0, 390.0)),
        ],
        width: w,
        ..Glyph::default()
    }
}

fn glyph_e_cap() -> Glyph {
    Glyph {
        contours: vec![
            rectangle(Point::new(60.0, 0.0), Point::new(145.0, 700.0)),
            rectangle(Point::new(145.0, 620.0), Point::new(470.0, 700.0)),
            rectangle(Point::new(145.0, 315.0), Point::new(430.0, 395.0)),
            rectangle(Point::new(145.0, 0.0), Point::new(480.0, 80.0)),
        ],
        width: 540.0,
        ..Glyph::default()
    }
}

fn glyph_n(lsb: f64, rsb: f64) -> Glyph {
    let inner_w = 400.0;
    let w = lsb + inner_w + rsb;
    Glyph {
        contours: vec![
            rectangle(Point::new(lsb, 0.0), Point::new(lsb + 80.0, 500.0)),
            rectangle(Point::new(lsb + inner_w - 80.0, 0.0), Point::new(lsb + inner_w, 500.0)),
            Contour {
                nodes: vec![
                    Node::corner(Point::new(lsb + 80.0, 420.0)),
                    Node::corner(Point::new(lsb + inner_w - 80.0, 420.0)),
                    Node::corner(Point::new(lsb + inner_w - 80.0, 500.0)),
                    Node::corner(Point::new(lsb + 80.0, 500.0)),
                ],
                closed: true,
            },
        ],
        width: w,
        ..Glyph::default()
    }
}

fn glyph_o(lsb: f64, rsb: f64) -> Glyph {
    let inner_w = 440.0;
    let w = lsb + inner_w + rsb;
    Glyph {
        contours: vec![
            ellipse(Point::new(lsb, -10.0), Point::new(lsb + inner_w, 510.0)),
            ellipse(Point::new(lsb + 80.0, 65.0), Point::new(lsb + inner_w - 80.0, 435.0)),
        ],
        width: w,
        ..Glyph::default()
    }
}

fn glyph_u() -> Glyph {
    Glyph {
        contours: vec![
            rectangle(Point::new(55.0, 0.0), Point::new(135.0, 500.0)),
            rectangle(Point::new(375.0, 0.0), Point::new(455.0, 500.0)),
            rectangle(Point::new(135.0, 0.0), Point::new(375.0, 80.0)),
        ],
        width: 510.0,
        ..Glyph::default()
    }
}

fn glyph_d() -> Glyph {
    Glyph {
        contours: vec![
            rectangle(Point::new(395.0, 0.0), Point::new(475.0, 750.0)),
            ellipse(Point::new(45.0, -10.0), Point::new(475.0, 510.0)),
            ellipse(Point::new(125.0, 65.0), Point::new(395.0, 435.0)),
        ],
        width: 530.0,
        ..Glyph::default()
    }
}

fn glyph_a_cap() -> Glyph {
    Glyph {
        contours: vec![
            Contour {
                nodes: vec![
                    Node::corner(Point::new(40.0, 0.0)),
                    Node::corner(Point::new(260.0, 700.0)),
                    Node::corner(Point::new(340.0, 700.0)),
                    Node::corner(Point::new(560.0, 0.0)),
                    Node::corner(Point::new(470.0, 0.0)),
                    Node::corner(Point::new(415.0, 185.0)),
                    Node::corner(Point::new(185.0, 185.0)),
                    Node::corner(Point::new(130.0, 0.0)),
                ],
                closed: true,
            },
            Contour {
                nodes: vec![
                    Node::corner(Point::new(210.0, 265.0)),
                    Node::corner(Point::new(390.0, 265.0)),
                    Node::corner(Point::new(300.0, 560.0)),
                ],
                closed: true,
            },
        ],
        width: 600.0,
        ..Glyph::default()
    }
}

fn glyph_v_cap() -> Glyph {
    Glyph {
        contours: vec![Contour {
            nodes: vec![
                Node::corner(Point::new(30.0, 700.0)),
                Node::corner(Point::new(120.0, 700.0)),
                Node::corner(Point::new(280.0, 130.0)),
                Node::corner(Point::new(440.0, 700.0)),
                Node::corner(Point::new(530.0, 700.0)),
                Node::corner(Point::new(320.0, 0.0)),
                Node::corner(Point::new(240.0, 0.0)),
            ],
            closed: true,
        }],
        width: 560.0,
        ..Glyph::default()
    }
}

fn glyph_t_cap() -> Glyph {
    Glyph {
        contours: vec![
            rectangle(Point::new(30.0, 620.0), Point::new(530.0, 700.0)),
            rectangle(Point::new(237.0, 0.0), Point::new(322.0, 620.0)),
        ],
        width: 560.0,
        ..Glyph::default()
    }
}

fn glyph_w_cap() -> Glyph {
    Glyph {
        contours: vec![Contour {
            nodes: vec![
                Node::corner(Point::new(25.0, 700.0)),
                Node::corner(Point::new(110.0, 700.0)),
                Node::corner(Point::new(205.0, 150.0)),
                Node::corner(Point::new(315.0, 640.0)),
                Node::corner(Point::new(395.0, 640.0)),
                Node::corner(Point::new(505.0, 150.0)),
                Node::corner(Point::new(600.0, 700.0)),
                Node::corner(Point::new(685.0, 700.0)),
                Node::corner(Point::new(545.0, 0.0)),
                Node::corner(Point::new(465.0, 0.0)),
                Node::corner(Point::new(355.0, 480.0)),
                Node::corner(Point::new(245.0, 0.0)),
                Node::corner(Point::new(165.0, 0.0)),
            ],
            closed: true,
        }],
        width: 710.0,
        ..Glyph::default()
    }
}

fn glyph_a_lower() -> Glyph {
    Glyph {
        contours: vec![
            rectangle(Point::new(375.0, 0.0), Point::new(455.0, 490.0)),
            ellipse(Point::new(50.0, -10.0), Point::new(455.0, 310.0)),
            ellipse(Point::new(130.0, 65.0), Point::new(375.0, 235.0)),
            rectangle(Point::new(120.0, 420.0), Point::new(375.0, 500.0)),
        ],
        width: 510.0,
        ..Glyph::default()
    }
}

#[derive(Clone)]
enum EvalKind {
    Draw { target: &'static str, ref_stem: f64 },
    Space { target: &'static str, ref_lsb: f64, ref_rsb: f64 },
    Kern { left: &'static str, right: &'static str, ref_val: i32 },
}

struct EvalCase {
    id: &'static str,
    group: &'static str,
    prompt: &'static str,
    active: Option<&'static str>,
    kind: EvalKind,
}

fn eval_cases() -> Vec<EvalCase> {
    vec![
        EvalCase {
            id: "draw-L",
            group: "draw",
            prompt: "Draw capital @L matching the 85-unit vertical stem and 80-unit horizontal bar of @H and @E.",
            active: Some("L"),
            kind: EvalKind::Draw { target: "L", ref_stem: 85.0 },
        },
        EvalCase {
            id: "draw-C",
            group: "draw",
            prompt: "Draw capital @C matching the 85-unit stroke weight and 700 cap height of @H and @E, with an open right side.",
            active: Some("C"),
            kind: EvalKind::Draw { target: "C", ref_stem: 85.0 },
        },
        EvalCase {
            id: "draw-T",
            group: "draw",
            prompt: "Draw capital @T matching the 85-unit vertical stem and 80-unit top bar of @H and @E.",
            active: Some("T"),
            kind: EvalKind::Draw { target: "T", ref_stem: 85.0 },
        },
        EvalCase {
            id: "draw-o",
            group: "draw",
            prompt: "Draw lowercase @o matching the 80-unit stroke weight and 500 x-height of @d and @u, with a slight overshoot.",
            active: Some("o"),
            kind: EvalKind::Draw { target: "o", ref_stem: 80.0 },
        },
        EvalCase {
            id: "draw-S",
            group: "draw",
            prompt: "Draw capital @S matching the 85-unit stroke weight and 700 cap height of @H and @E.",
            active: Some("S"),
            kind: EvalKind::Draw { target: "S", ref_stem: 85.0 },
        },
        EvalCase {
            id: "draw-n",
            group: "draw",
            prompt: "Draw lowercase @n matching the 80-unit vertical stems and 500 x-height arch of @u and @d.",
            active: Some("n"),
            kind: EvalKind::Draw { target: "n", ref_stem: 80.0 },
        },
        EvalCase {
            id: "space-H",
            group: "space",
            prompt: "Adjust the sidebearings of @H so both left and right sidebearings are 60 units.",
            active: Some("H"),
            kind: EvalKind::Space { target: "H", ref_lsb: 60.0, ref_rsb: 60.0 },
        },
        EvalCase {
            id: "space-n",
            group: "space",
            prompt: "Adjust the sidebearings of @n so both left and right sidebearings are 55 units.",
            active: Some("n"),
            kind: EvalKind::Space { target: "n", ref_lsb: 55.0, ref_rsb: 55.0 },
        },
        EvalCase {
            id: "space-o",
            group: "space",
            prompt: "Adjust the sidebearings of @o so both left and right sidebearings are 45 units.",
            active: Some("o"),
            kind: EvalKind::Space { target: "o", ref_lsb: 45.0, ref_rsb: 45.0 },
        },
        EvalCase {
            id: "kern-AV",
            group: "kern",
            prompt: "Set kerning for the pair @A and @V to -60 units.",
            active: None,
            kind: EvalKind::Kern { left: "A", right: "V", ref_val: -60 },
        },
        EvalCase {
            id: "kern-To",
            group: "kern",
            prompt: "Set kerning for the pair @T and @o to -40 units.",
            active: None,
            kind: EvalKind::Kern { left: "T", right: "o", ref_val: -40 },
        },
        EvalCase {
            id: "kern-Wa",
            group: "kern",
            prompt: "Set kerning for the pair @W and @a to -35 units.",
            active: None,
            kind: EvalKind::Kern { left: "W", right: "a", ref_val: -35 },
        },
    ]
}

fn fixture_for(case: &EvalCase) -> (Fixture, StagingFont) {
    let mut g = BTreeMap::new();
    match &case.kind {
        EvalKind::Draw { target, .. } => {
            g.insert("H".into(), glyph_h(60.0, 60.0));
            g.insert("E".into(), glyph_e_cap());
            g.insert("u".into(), glyph_u());
            g.insert("d".into(), glyph_d());
            g.insert((*target).into(), Glyph { width: 520.0, ..Glyph::default() });
        }
        EvalKind::Space { target, .. } => {
            g.insert("H".into(), glyph_h(10.0, 140.0));
            g.insert("n".into(), glyph_n(120.0, 15.0));
            g.insert("o".into(), glyph_o(5.0, 110.0));
            let _ = target;
        }
        EvalKind::Kern { .. } => {
            g.insert("A".into(), glyph_a_cap());
            g.insert("V".into(), glyph_v_cap());
            g.insert("T".into(), glyph_t_cap());
            g.insert("o".into(), glyph_o(45.0, 45.0));
            g.insert("W".into(), glyph_w_cap());
            g.insert("a".into(), glyph_a_lower());
        }
    }
    let host = Fixture(g.clone(), KerningModel::default());
    let staging = StagingFont::capture(&host);
    (host, staging)
}

/// Estimate horizontal stroke width using scanline intersections near the glyph mid-height.
fn estimate_stem_width(glyph: &Glyph) -> Option<f64> {
    let b = glyph.bounds()?;
    let h = b.y1 - b.y0;
    if h < 10.0 {
        return None;
    }
    let segs = flatten_glyph_segments(glyph, 2.0);
    let mut runs = Vec::new();
    for frac in [0.25, 0.35, 0.5, 0.65, 0.75] {
        let y = b.y0 + h * frac;
        let mut xs = Vec::new();
        for (p1, p2) in &segs {
            let (y1, y2) = (p1.y, p2.y);
            if (y1 <= y && y2 > y) || (y2 <= y && y1 > y) {
                let t = (y - y1) / (y2 - y1);
                xs.push(p1.x + t * (p2.x - p1.x));
            }
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        for pair in xs.chunks_exact(2) {
            let w = (pair[1] - pair[0]).abs();
            if w > 5.0 {
                runs.push(w);
            }
        }
    }
    if runs.is_empty() {
        return None;
    }
    runs.sort_by(|a, b| a.total_cmp(b));
    Some(runs[runs.len() / 2])
}

fn select_cli() -> UserCli {
    let want = std::env::var("AKSERA_EVAL_CLI").unwrap_or_else(|_| "claude".into());
    let mut cli = AiConfig::from_presets(&PresetsFile::load_or_builtin(&[]))
        .clis
        .into_iter()
        .find(|c| c.id == want)
        .unwrap_or_else(|| panic!("Unknown AKSERA_EVAL_CLI preset: {want}"));
    if let Ok(model) = std::env::var("AKSERA_EVAL_MODEL")
        && !model.trim().is_empty()
    {
        cli.selected_model = Some(model.trim().to_string());
    }
    cli
}

fn median(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(|a, b| a.total_cmp(b));
    let n = values.len();
    if n % 2 == 1 {
        Some(values[n / 2])
    } else {
        Some((values[n / 2 - 1] + values[n / 2]) / 2.0)
    }
}

fn save_sheet_png(dir: &PathBuf, name: &str, glyph: &Glyph, upm: i32) {
    if let Ok(png) = render_glyph_png(glyph, upm, 800.0, -200.0, 280) {
        let _ = std::fs::write(dir.join(format!("{name}.png")), png);
    }
}

#[test]
#[ignore]
fn real_ai_eval_12_prompts() {
    let cli = select_cli();
    let group_filter = std::env::var("AKSERA_EVAL_GROUP").unwrap_or_else(|_| "all".into());
    let review_filter = std::env::var("AKSERA_EVAL_REVIEW").unwrap_or_else(|_| "both".into());
    let runs: usize = std::env::var("AKSERA_EVAL_RUNS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3);
    let out_dir = PathBuf::from(
        std::env::var_os("AKSERA_EVAL_OUT").unwrap_or_else(|| "eval-out".into()),
    );
    let _ = std::fs::create_dir_all(&out_dir);

    let review_modes: Vec<bool> = match review_filter.as_str() {
        "on" => vec![true],
        "off" => vec![false],
        _ => vec![false, true],
    };

    let cases: Vec<EvalCase> = eval_cases()
        .into_iter()
        .filter(|c| group_filter == "all" || c.group == group_filter)
        .collect();

    let mut md = String::new();
    let _ = writeln!(
        md,
        "# Eval {group_filter} (cli={}, model={:?}, review={review_filter}, runs={runs})\n",
        cli.id, cli.selected_model
    );
    let _ = writeln!(
        md,
        "| id | review | run | status | review_state | passed | metric_diff | score | calls | tokens | dur_s |"
    );
    let _ = writeln!(md, "|---|---|---|---|---|---|---|---|---|---|---|");

    let mut diffs_off = Vec::<f64>::new();
    let mut diffs_on = Vec::<f64>::new();
    let mut passed_off = 0usize;
    let mut passed_on = 0usize;
    let mut total_off = 0usize;
    let mut total_on = 0usize;
    let mut tokens_off = 0u64;
    let mut tokens_on = 0u64;
    let mut dur_off = 0.0f64;
    let mut dur_on = 0.0f64;

    for case in &cases {
        for &review in &review_modes {
            for run in 1..=runs {
                let (mut host, staging) = fixture_for(case);
                let req = TurnRequest {
                    mode: AgentMode::Agent,
                    prompt: case.prompt.into(),
                    history: Vec::new(),
                    english: true,
                    pro: true,
                    ui_blocked: false,
                    tokens_used: 0,
                    token_limit: 0,
                    reads_images: cli.image_input != CliImageInput::None,
                    review,
                    skills: Vec::new(),
                    references: Vec::new(),
                    brief: String::new(),
                    active_glyph: case.active.map(str::to_string),
                    variant: None,
                };
                let cancel = AtomicBool::new(false);
                let started = Instant::now();
                let mut calls = 0u32;
                let outcome = run_turn(
                    staging,
                    &req,
                    &cancel,
                    |ask| {
                        if calls >= MAX_REQUESTS {
                            return Err("Request budget reached".into());
                        }
                        calls += 1;
                        let pictures: Vec<&str> =
                            ask.images.iter().map(|s| s.png_base64.as_str()).collect();
                        let res = run_cli_prompt_images(
                            &cli,
                            &format!("{}\n{}", ask.system, ask.user),
                            &pictures,
                            &cancel,
                        );
                        res.map(|(text, tokens, _)| (text, tokens))
                    },
                    |p| {
                        let _ = p;
                    },
                );
                let dur = started.elapsed().as_secs_f64();
                let ok_status = outcome.status == TurnStatus::Done;
                let mut passed = false;
                let mut metric_diff: Option<f64> = None;

                if let Some(change) = &outcome.change
                    && change.apply(&mut host, "eval").is_ok()
                {
                    match &case.kind {
                        EvalKind::Draw { target, ref_stem } => {
                            if let Some(g) = host.0.get(*target) {
                                let non_empty = !g.contours.is_empty();
                                let findings = check_glyph(target, g, &[]);
                                let has_err = findings
                                    .iter()
                                    .any(|f| f.severity == Severity::Error);
                                passed = ok_status && non_empty && !has_err;
                                if let Some(stem) = estimate_stem_width(g) {
                                    metric_diff = Some((stem - ref_stem).abs());
                                }
                                let tag = format!(
                                    "{}-{}-r{run}",
                                    case.id,
                                    if review { "on" } else { "off" }
                                );
                                save_sheet_png(&out_dir, &tag, g, 1000);
                            }
                        }
                        EvalKind::Space { target, ref_lsb, ref_rsb } => {
                            if let Some(g) = host.0.get(*target)
                                
                            {
                                let (lsb, rsb) = g.bearings();
                                let d = ((lsb - ref_lsb).abs() + (rsb - ref_rsb).abs()) / 2.0;
                                metric_diff = Some(d);
                                passed = ok_status && d <= 20.0;
                            }
                        }
                        EvalKind::Kern { left, right, ref_val } => {
                            let got = host.1.resolve(left, right).value;
                            let changed = got != 0;
                            let d = (got - ref_val).abs() as f64;
                            metric_diff = Some(d);
                            passed = ok_status && changed;
                        }
                    }
                } else {
                    // For safety keep a blank line in summary
                    let _ = (encode_rgba_png, render_text_png);
                }

                if review {
                    total_on += 1;
                    if passed {
                        passed_on += 1;
                    }
                    if let Some(d) = metric_diff {
                        diffs_on.push(d);
                    }
                    tokens_on += outcome.tokens;
                    dur_on += dur;
                } else {
                    total_off += 1;
                    if passed {
                        passed_off += 1;
                    }
                    if let Some(d) = metric_diff {
                        diffs_off.push(d);
                    }
                    tokens_off += outcome.tokens;
                    dur_off += dur;
                }

                let d_str = metric_diff
                    .map(|v| format!("{v:.1}"))
                    .unwrap_or_else(|| "-".into());
                let line = format!(
                    "| {} | {} | {run} | {:?} | {:?} | {} | {d_str} | {}->{} | {calls} | {} | {dur:.1} |",
                    case.id,
                    if review { "on" } else { "off" },
                    outcome.status,
                    outcome.review,
                    if passed { "PASS" } else { "FAIL" },
                    outcome.check_before,
                    outcome.check_after,
                    outcome.tokens,
                );
                println!("{line}");
                let _ = writeln!(md, "{line}");
            }
        }
    }

    let _ = writeln!(md, "\n## Summary");
    if total_off > 0 {
        let med = median(&mut diffs_off)
            .map(|v| format!("{v:.1}"))
            .unwrap_or_else(|| "-".into());
        let _ = writeln!(
            md,
            "- **review=off**: passed {passed_off}/{total_off}, median_diff={med}, avg_tokens={}, avg_dur={:.1}s",
            tokens_off / total_off as u64,
            dur_off / total_off as f64
        );
    }
    if total_on > 0 {
        let med = median(&mut diffs_on)
            .map(|v| format!("{v:.1}"))
            .unwrap_or_else(|| "-".into());
        let _ = writeln!(
            md,
            "- **review=on**: passed {passed_on}/{total_on}, median_diff={med}, avg_tokens={}, avg_dur={:.1}s",
            tokens_on / total_on as u64,
            dur_on / total_on as f64
        );
    }

    let report_name = format!("eval-{group_filter}-{review_filter}.md");
    let _ = std::fs::write(out_dir.join(report_name), &md);
    println!("\n{md}");
}