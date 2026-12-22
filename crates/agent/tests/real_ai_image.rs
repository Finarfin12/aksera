//! Real-AI check that a picture reaches the CLI (0.10.0). One request per run, on a picture made here:
//! `AKSERA_REAL_AI_CLI=claude cargo test -p font-editor-agent --test real_ai_image -- --ignored --nocapture`
use font_editor_agent::providers::{AiConfig, PresetsFile, run_cli_prompt_images};
use font_editor_agent::render::{render_glyph_png, to_base64};
use font_editor_core::{Glyph, ellipse};
use std::sync::atomic::AtomicBool;

#[test]
#[ignore]
fn real_ai_reads_a_picture() {
    let want = std::env::var("AKSERA_REAL_AI_CLI").unwrap_or_else(|_| "claude".into());
    let cli = AiConfig::from_presets(&PresetsFile::load_or_builtin(&[]))
        .clis
        .into_iter()
        .find(|c| c.id == want)
        .unwrap_or_else(|| panic!("Unknown AKSERA_REAL_AI_CLI preset: {want}"));
    // Three dots side by side; the prompt does not say how many.
    let contours = [60.0, 360.0, 660.0]
        .map(|x| ellipse((x, 250.0).into(), (x + 220.0, 470.0).into()))
        .to_vec();
    let glyph = Glyph { contours, width: 940.0, ..Glyph::default() };
    let png = to_base64(&render_glyph_png(&glyph, 1000, 800.0, -200.0, 384).unwrap());
    let started = std::time::Instant::now();
    let (text, ..) = run_cli_prompt_images(
        &cli,
        "How many black dots are in the picture? Answer with one digit only.",
        &[&png],
        &AtomicBool::new(false),
    )
    .unwrap();
    println!("cli={} seconds={:.1} answer={text}", cli.id, started.elapsed().as_secs_f32());
    assert!(text.contains('3'), "{text}");
}
