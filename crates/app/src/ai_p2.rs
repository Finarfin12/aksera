//! P2 safe drafts: style sentence (F4) and release package (F5).
//!
//! F4: a sentence becomes ONE supported local effect plus an amount. The shape is always
//! computed locally from the ORIGINAL glyphs held in the draft, so the intensity slider never
//! accumulates and nothing is written (and no undo step exists) until Apply.
//! F5: a text package built from metadata the font really has. Nothing is published and no
//! font data changes unless the user deliberately applies the proposed name.
use super::*;
use crate::ai_ui::BgTaskResult;
use font_editor_agent::assistance::{
    clean_sentence, parse_release_answer, parse_style_answer, release_prompt, style_prompt,
    ReleasePromptFacts, StyleAnswer,
};
use font_editor_agent::keyring_store;
use font_editor_agent::providers::{run_cli_prompt, send_byok_prompt, AiEngineMode, AiFeature};
use font_editor_core::release_package::{
    build_package, flags_for, render_text, AiWords, ReleaseFacts, ReleasePackage,
};
use font_editor_core::style_intent::{style_preview, StyleIntent, StyleKind, StyleRefusal};
use font_editor_core::Glyph;
use std::hash::{Hash, Hasher};
use std::sync::mpsc;

#[derive(Clone, Debug)]
pub struct StyleDraft {
    pub id: u64,
    pub sentence: String,
    pub scope: usize,
    pub names: Vec<String>,
    /// Glyphs exactly as they were when the draft was made. Every preview starts here.
    pub originals: Vec<(String, Glyph)>,
    pub fingerprint: u64,
    pub project_key: String,
    pub intent: Option<StyleIntent>,
    pub explanation: String,
    pub refusal: Option<String>,
    pub clamped: bool,
    /// 0..=100 percent of the full effect.
    pub intensity: f64,
    pub ai_running: bool,
    pub ai_error: String,
    pub notice: String,
}

#[derive(Clone, Debug)]
pub struct ReleaseDraft {
    pub id: u64,
    /// Language of the draft, so its text stays in one language.
    pub en: bool,
    pub facts: ReleaseFacts,
    pub package: ReleasePackage,
    pub name: String,
    pub short_desc: String,
    pub long_desc: String,
    pub specimen: String,
    pub fingerprint: u64,
    pub ai_running: bool,
    pub ai_error: String,
    pub save_path: String,
    pub overwrite_ok: bool,
    pub confirm_name: bool,
    pub notice: String,
    pub notice_err: bool,
}

#[derive(Default)]
pub struct P2State {
    pub style: Option<StyleDraft>,
    pub release: Option<ReleaseDraft>,
    pub next_id: u64,
    pub sentence: String,
    /// Test hook: an answer that replaces the network call (never set in the app).
    #[cfg(test)]
    pub mock_answer: Option<Result<String, String>>,
}

fn t(en: bool, e: &str, i: &str) -> String {
    if en { e } else { i }.to_string()
}

fn glyphs_en(n: usize) -> String {
    format!("{n} {}", if n == 1 { "glyph" } else { "glyphs" })
}

pub fn refusal_text(en: bool, r: &StyleRefusal) -> String {
    match r {
        StyleRefusal::NoOutline => t(
            en,
            "has no outline to change",
            "tidak punya outline untuk diubah",
        ),
        StyleRefusal::BrokenSource(d) => {
            if en {
                format!("has a broken contour ({d})")
            } else {
                format!("punya kontur rusak ({d})")
            }
        }
        StyleRefusal::BrokenResult(d) => {
            if en {
                format!("the effect would break a contour ({d})")
            } else {
                format!("efek akan merusak kontur ({d})")
            }
        }
        StyleRefusal::HolesLost => t(
            en,
            "the effect would close a hole (counter)",
            "efek akan menutup lubang (counter)",
        ),
    }
}

pub fn kind_label(en: bool, k: StyleKind) -> &'static str {
    match (k, en) {
        (StyleKind::Bolden, true) => "Bolden / Thin",
        (StyleKind::Bolden, false) => "Tebalkan / Tipiskan",
        (StyleKind::Slant, true) => "Slant",
        (StyleKind::Slant, false) => "Miringkan",
        (StyleKind::ScaleWidth, true) => "Scale width",
        (StyleKind::ScaleWidth, false) => "Lebarkan / Sempitkan",
        (StyleKind::RoundCorners, true) => "Round corners",
        (StyleKind::RoundCorners, false) => "Bulatkan sudut",
        (StyleKind::Outline, _) => "Outline",
        (StyleKind::Shadow, true) => "Shadow",
        (StyleKind::Shadow, false) => "Bayangan",
        (StyleKind::InkTrap, _) => "Ink trap",
        (StyleKind::StrokeToShape, true) => "Stroke to shape",
        (StyleKind::StrokeToShape, false) => "Goresan jadi bentuk",
    }
}

/// Turns the (untrusted) AI answer into a supported intent or a readable refusal.
pub fn intent_from_answer(en: bool, a: &StyleAnswer) -> Result<(StyleIntent, bool), String> {
    if a.effect == "unsupported" || a.effect == "none" {
        return Err(if a.explanation.is_empty() {
            t(
                en,
                "That request needs something Aksera's style effects cannot do.",
                "Permintaan itu butuh sesuatu yang tidak bisa dilakukan efek gaya Aksera.",
            )
        } else {
            a.explanation.clone()
        });
    }
    let Some(kind) = StyleKind::from_key(&a.effect) else {
        return Err(t(
            en,
            "The AI named an effect Aksera does not support, so nothing was prepared.",
            "AI menyebut efek yang tidak didukung Aksera, jadi tidak ada yang disiapkan.",
        ));
    };
    StyleIntent::clamped(kind, a.amount).ok_or_else(|| {
        t(
            en,
            "The AI gave no usable amount, so nothing was prepared.",
            "AI tidak memberi jumlah yang bisa dipakai, jadi tidak ada yang disiapkan.",
        )
    })
}

/// Every glyph at the draft's intensity, from the originals. All or nothing.
pub fn style_compute_all(d: &StyleDraft) -> Result<Vec<(String, Glyph)>, (String, StyleRefusal)> {
    let Some(intent) = d.intent else {
        return Ok(Vec::new());
    };
    let t = d.intensity / 100.0;
    let mut out = Vec::new();
    for (n, g) in &d.originals {
        match style_preview(g, &intent, t) {
            Ok(r) => out.push((n.clone(), r)),
            Err(e) => return Err((n.clone(), e)),
        }
    }
    Ok(out)
}

fn hash_originals(glyphs: &[(String, Glyph)]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for (n, g) in glyphs {
        n.hash(&mut h);
        crate::spacing::glyph_fingerprint(g).hash(&mut h);
    }
    h.finish()
}

fn facts_fingerprint(f: &ReleaseFacts) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{f:?}").hash(&mut h);
    h.finish()
}

impl EditorApp {
    fn p2_project_key(&self) -> String {
        format!("{}|{}", self.path, self.document.upm())
    }

    fn p2_scope_names(&self, scope: usize) -> Vec<String> {
        match scope {
            0 => vec![self.active_name.clone()],
            1 => {
                if self.stage.tabs.is_empty() {
                    vec![self.active_name.clone()]
                } else {
                    self.stage.tabs.clone()
                }
            }
            _ => self.document.names(),
        }
    }

    fn p2_read_originals(&self, names: &[String]) -> Vec<(String, Glyph)> {
        names
            .iter()
            .filter_map(|n| self.model(n).map(|g| (n.clone(), g)))
            .collect()
    }

    // ----- F4 ---------------------------------------------------------------------------

    pub fn p2_open_style(&mut self, scope: usize) {
        self.p2.next_id += 1;
        let names = self.p2_scope_names(scope);
        let originals = self.p2_read_originals(&names);
        let sentence = self.p2.sentence.clone();
        self.p2.style = Some(StyleDraft {
            id: self.p2.next_id,
            sentence,
            scope,
            names,
            fingerprint: hash_originals(&originals),
            originals,
            project_key: self.p2_project_key(),
            intent: None,
            explanation: String::new(),
            refusal: None,
            clamped: false,
            intensity: 100.0,
            ai_running: false,
            ai_error: String::new(),
            notice: String::new(),
        });
    }

    pub fn p2_style_stale(&self) -> bool {
        let Some(d) = self.p2.style.as_ref() else {
            return false;
        };
        if d.project_key != self.p2_project_key() {
            return true;
        }
        let now = self.p2_read_originals(&d.names);
        hash_originals(&now) != d.fingerprint
    }

    pub fn p2_cancel_ai(&mut self) {
        let running = self.p2.style.as_ref().is_some_and(|d| d.ai_running)
            || self.p2.release.as_ref().is_some_and(|d| d.ai_running);
        if running {
            self.ai.bg_rx = None;
            self.ai.assist_busy = false;
            if let Some(d) = self.p2.style.as_mut() {
                d.ai_running = false;
            }
            if let Some(d) = self.p2.release.as_mut() {
                d.ai_running = false;
            }
        }
    }

    pub fn p2_close_style(&mut self) {
        self.p2_cancel_ai();
        self.p2.style = None;
    }

    pub fn p2_close_release(&mut self) {
        self.p2_cancel_ai();
        self.p2.release = None;
    }

    /// Sends the sentence. Only the short sentence leaves the computer: no outlines, no paths.
    pub fn p2_style_request(&mut self, ctx: &egui::Context) {
        let Some(sentence) = self.p2.style.as_ref().map(|d| clean_sentence(&d.sentence)) else {
            return;
        };
        if sentence.is_empty() {
            return;
        }
        if let Some(reason) = self.ai_feature_gate(AiFeature::StyleSentence) {
            if let Some(d) = self.p2.style.as_mut() {
                d.ai_error = reason;
            }
            return;
        }
        self.p2.sentence = sentence.clone();
        let prompt = style_prompt(text::english(), &sentence);
        let id = self.p2.style.as_ref().map(|d| d.id).unwrap_or(0);
        if let Some(d) = self.p2.style.as_mut() {
            d.ai_running = true;
            d.ai_error.clear();
            d.notice.clear();
        }
        self.p2_send(ctx, id, false, prompt);
    }

    pub(crate) fn p2_style_receive(&mut self, id: u64, result: Result<(String, u64), String>) {
        self.ai.assist_busy = false;
        let en = text::english();
        if !self.p2.style.as_ref().is_some_and(|d| d.id == id) {
            self.ai_log_activity(
                "style_sentence",
                "dropped: draft closed or replaced",
                "IGNORED",
                0,
            );
            return;
        }
        match result {
            Err(e) => {
                self.ai_log_activity("style_sentence", "request failed", "ERR", 0);
                if let Some(d) = self.p2.style.as_mut() {
                    d.ai_running = false;
                    d.ai_error = e;
                }
            }
            Ok((answer, tokens)) => match parse_style_answer(&answer) {
                Err(e) => {
                    self.ai_log_activity("style_sentence", "unusable answer", "ERR", tokens);
                    if let Some(d) = self.p2.style.as_mut() {
                        d.ai_running = false;
                        d.ai_error = e.message(en);
                    }
                }
                Ok(a) => {
                    self.ai_log_activity("style_sentence", "ok", "OK", tokens);
                    if let Some(d) = self.p2.style.as_mut() {
                        d.ai_running = false;
                        d.explanation = a.explanation.clone();
                        match intent_from_answer(en, &a) {
                            Ok((intent, clamped)) => {
                                d.intent = Some(intent);
                                d.clamped = clamped;
                                d.refusal = None;
                                d.intensity = 100.0;
                            }
                            Err(why) => {
                                d.intent = None;
                                d.clamped = false;
                                d.refusal = Some(why);
                            }
                        }
                    }
                }
            },
        }
    }

    /// All-or-nothing apply from the originals. One project undo step; nothing before this.
    pub fn p2_style_apply(&mut self) -> Result<usize, String> {
        let en = text::english();
        let Some(d) = self.p2.style.clone() else {
            return Err(t(en, "No draft.", "Tidak ada draf."));
        };
        if self.p2_style_stale() {
            return Err(t(
                en,
                "The font changed after this draft was made. Refresh the draft first.",
                "Font berubah setelah draf dibuat. Segarkan draf dulu.",
            ));
        }
        let Some(intent) = d.intent else {
            return Err(t(en, "Nothing to apply.", "Tidak ada yang diterapkan."));
        };
        if intent.kind.is_pro() && !self.stage.settings.pro {
            return Err(t(en, "This effect needs Pro.", "Efek ini butuh Pro."));
        }
        if d.intensity < 0.05 {
            return Err(t(
                en,
                "Intensity is 0, so nothing would change.",
                "Intensitas 0, jadi tidak ada yang berubah.",
            ));
        }
        let results = match style_compute_all(&d) {
            Ok(r) => r,
            Err((name, why)) => {
                return Err(if en {
                    format!("{name}: {}. Nothing was changed.", refusal_text(en, &why))
                } else {
                    format!("{name}: {}. Tidak ada yang diubah.", refusal_text(en, &why))
                });
            }
        };
        let before = self.snapshot();
        let mut changed = 0usize;
        for (name, g) in results {
            let current = self.model(&name);
            if current.as_ref() == Some(&g) {
                continue;
            }
            changed += 1;
            if name == self.active_name {
                self.glyph = g;
            } else if let Some(buf) = self.buffers.get_mut(&name) {
                buf.glyph = g;
            } else {
                let saved = self.document.model(&name).unwrap_or_else(|_| g.clone());
                self.buffers.insert(
                    name.clone(),
                    GlyphBuffer {
                        glyph: g,
                        saved,
                        history: History::default(),
                    },
                );
            }
            self.check.mark_dirty(&name);
        }
        if changed > 0 {
            self.stage.metadata_dirty = true;
            self.record_project(before);
            self.run_check_now();
        }
        let msg = if en {
            format!("Style applied to {}", glyphs_en(changed))
        } else {
            format!("Gaya diterapkan ke {changed} glyph")
        };
        self.notify(msg);
        self.p2_close_style();
        Ok(changed)
    }

    // ----- F5 ---------------------------------------------------------------------------

    pub fn p2_release_facts(&self) -> ReleaseFacts {
        let f = &self.document.font.font_info;
        let mut chars: Vec<char> = self
            .document
            .font
            .layers
            .default_layer()
            .iter()
            .flat_map(|g| g.codepoints.iter())
            .collect();
        chars.sort();
        chars.dedup();
        let version = match (f.version_major, f.version_minor) {
            (None, None) => String::new(),
            (a, b) => format!("{}.{}", a.unwrap_or(0), b.unwrap_or(0)),
        };
        ReleaseFacts {
            family: f.family_name.clone().unwrap_or_default(),
            style: f.style_name.clone().unwrap_or_default(),
            copyright: f.copyright.clone().unwrap_or_default(),
            version,
            license: f
                .open_type_name_license
                .clone()
                .filter(|l| !l.trim().is_empty()),
            glyph_count: self.document.names().len(),
            chars,
        }
    }

    pub fn p2_open_release(&mut self) {
        self.p2.next_id += 1;
        let facts = self.p2_release_facts();
        let en = text::english();
        let package = build_package(&facts, None, en);
        let save_path = if self.export.dest_dir.trim().is_empty() {
            String::new()
        } else {
            let stem: String = facts
                .family
                .chars()
                .map(|c| if c.is_alphanumeric() { c } else { '-' })
                .collect();
            let stem = if stem.trim_matches('-').is_empty() {
                "font".to_string()
            } else {
                stem
            };
            std::path::Path::new(self.export.dest_dir.trim())
                .join(format!("{stem}-release.txt"))
                .to_string_lossy()
                .into_owned()
        };
        self.p2.release = Some(ReleaseDraft {
            id: self.p2.next_id,
            en,
            fingerprint: facts_fingerprint(&facts),
            name: package.name.clone(),
            short_desc: package.short_desc.clone(),
            long_desc: package.long_desc.clone(),
            specimen: package.specimen.clone(),
            facts,
            package,
            ai_running: false,
            ai_error: String::new(),
            save_path,
            overwrite_ok: false,
            confirm_name: false,
            notice: String::new(),
            notice_err: false,
        });
    }

    pub fn p2_release_stale(&self) -> bool {
        self.p2
            .release
            .as_ref()
            .is_some_and(|d| facts_fingerprint(&self.p2_release_facts()) != d.fingerprint)
    }

    /// The package with the user's edits, rendered as UTF-8 text.
    pub fn p2_release_text(&self) -> String {
        let Some(d) = self.p2.release.as_ref() else {
            return String::new();
        };
        let mut p = d.package.clone();
        p.name = d.name.trim().to_string();
        p.short_desc = d.short_desc.trim().to_string();
        p.long_desc = d.long_desc.trim().to_string();
        p.specimen = d.specimen.trim().to_string();
        render_text(&p, &d.facts, d.en)
    }

    pub fn p2_release_request(&mut self, ctx: &egui::Context) {
        if self.p2.release.is_none() {
            return;
        }
        if let Some(reason) = self.ai_feature_gate(AiFeature::ReleasePackage) {
            if let Some(d) = self.p2.release.as_mut() {
                d.ai_error = reason;
            }
            return;
        }
        let (id, facts) = {
            let d = self.p2.release.as_ref().unwrap();
            (d.id, d.facts.clone())
        };
        let prompt = release_prompt(
            text::english(),
            &ReleasePromptFacts {
                family: facts.family.clone(),
                style: facts.style.clone(),
                glyph_count: facts.glyph_count,
                chars: facts.chars.iter().collect(),
                has_copyright: !facts.copyright.trim().is_empty(),
                has_license: facts.license.is_some(),
            },
        );
        if let Some(d) = self.p2.release.as_mut() {
            d.ai_running = true;
            d.ai_error.clear();
            d.notice.clear();
        }
        self.p2_send(ctx, id, true, prompt);
    }

    pub(crate) fn p2_release_receive(&mut self, id: u64, result: Result<(String, u64), String>) {
        self.ai.assist_busy = false;
        let en = text::english();
        if !self.p2.release.as_ref().is_some_and(|d| d.id == id) {
            self.ai_log_activity(
                "release_package",
                "dropped: draft closed or replaced",
                "IGNORED",
                0,
            );
            return;
        }
        match result {
            Err(e) => {
                self.ai_log_activity("release_package", "request failed", "ERR", 0);
                if let Some(d) = self.p2.release.as_mut() {
                    d.ai_running = false;
                    d.ai_error = e;
                }
            }
            Ok((answer, tokens)) => match parse_release_answer(&answer) {
                Err(e) => {
                    self.ai_log_activity("release_package", "unusable answer", "ERR", tokens);
                    if let Some(d) = self.p2.release.as_mut() {
                        d.ai_running = false;
                        d.ai_error = e.message(en);
                    }
                }
                Ok(a) => {
                    self.ai_log_activity("release_package", "ok", "OK", tokens);
                    if let Some(d) = self.p2.release.as_mut() {
                        d.ai_running = false;
                        let words = AiWords {
                            name: a.name,
                            short_desc: a.short,
                            long_desc: a.long,
                            specimen: a.specimen,
                        };
                        let p = build_package(&d.facts, Some(&words), d.en);
                        d.name = p.name.clone();
                        d.short_desc = p.short_desc.clone();
                        d.long_desc = p.long_desc.clone();
                        d.specimen = p.specimen.clone();
                        d.package = p;
                    }
                }
            },
        }
    }

    pub fn p2_release_save(&mut self) {
        let en = text::english();
        let text_out = self.p2_release_text();
        let Some(d) = self.p2.release.as_mut() else {
            return;
        };
        let path = std::path::PathBuf::from(d.save_path.trim());
        if d.save_path.trim().is_empty() {
            d.notice = t(
                en,
                "Choose where to save the file.",
                "Pilih lokasi simpan berkas.",
            );
            d.notice_err = true;
            return;
        }
        if path.exists() && !d.overwrite_ok {
            d.notice = t(
                en,
                "A file already exists there. Pick another name or location, or tick overwrite.",
                "Sudah ada berkas di sana. Pilih nama atau lokasi lain, atau centang timpa.",
            );
            d.notice_err = true;
            return;
        }
        match std::fs::write(&path, text_out.as_bytes()) {
            Ok(()) => {
                d.notice = if en {
                    format!("Saved: {}", path.display())
                } else {
                    format!("Tersimpan: {}", path.display())
                };
                d.notice_err = false;
                d.overwrite_ok = false;
            }
            Err(e) => {
                d.notice = format!("{e}");
                d.notice_err = true;
            }
        }
    }

    /// Deliberate: only this changes the font's family name, and only after a confirmation.
    pub fn p2_release_apply_name(&mut self) -> Result<(), String> {
        let en = text::english();
        if self.p2_release_stale() {
            return Err(t(
                en,
                "The font metadata changed after this draft was made. Refresh the draft first.",
                "Metadata font berubah setelah draf dibuat. Segarkan draf dulu.",
            ));
        }
        let Some(name) = self.p2.release.as_ref().map(|d| d.name.trim().to_string()) else {
            return Err(t(en, "No draft.", "Tidak ada draf."));
        };
        if name.is_empty() {
            return Err(t(en, "The name is empty.", "Nama masih kosong."));
        }
        let mut info = stage2::Info::load(&self.document);
        info.family = name;
        info.full_name = String::new();
        info.apply(&mut self.document, self.stage.settings.pro)?;
        self.stage.info = stage2::Info::load(&self.document);
        self.stage.metadata_dirty = true;
        self.notify(t(en, "Family name updated", "Nama keluarga diperbarui"));
        // Metadata changed on purpose, so rebuild the draft's facts.
        if let Some(d) = self.p2.release.as_mut() {
            d.confirm_name = false;
        }
        let facts = self.p2_release_facts();
        if let Some(d) = self.p2.release.as_mut() {
            d.fingerprint = facts_fingerprint(&facts);
            d.package.flags = flags_for(&facts, d.en);
            d.facts = facts;
        }
        Ok(())
    }

    // ----- shared send ------------------------------------------------------------------

    fn p2_send(&mut self, ctx: &egui::Context, draft_id: u64, release: bool, prompt: String) {
        let (tx, rx) = mpsc::channel();
        self.ai.bg_rx = Some(rx);
        self.ai.assist_busy = true;
        #[cfg(test)]
        if let Some(ans) = self.p2.mock_answer.take() {
            let _ = tx.send(BgTaskResult::P2Ready {
                draft_id,
                release,
                result: ans.map(|t| (t, 0)),
            });
            ctx.request_repaint();
            return;
        }
        let mode = self.ai.config.mode;
        let provider = self.ai.config.active_provider().cloned();
        let cli = self.ai.config.active_cli().cloned();
        let en = text::english();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let sys = "You are a concise typography assistant inside the Aksera font editor. You never invent numbers.";
            let res = match mode {
                AiEngineMode::Byok => match provider {
                    None => Err("No provider".to_string()),
                    Some(p) => {
                        let key = keyring_store::load_api_key(&p.id)
                            .ok()
                            .flatten()
                            .unwrap_or_default();
                        send_byok_prompt(&p, &key, sys, &prompt, None)
                            .map(|r| (r.text, r.tokens_used))
                            .map_err(|e| e.localized(en))
                    }
                },
                AiEngineMode::Cli => match cli {
                    None => Err("No CLI".to_string()),
                    Some(c) => run_cli_prompt(&c, &format!("{sys}\n{prompt}")),
                },
                _ => Err("AI off".to_string()),
            };
            let _ = tx.send(BgTaskResult::P2Ready {
                draft_id,
                release,
                result: res,
            });
            repaint.request_repaint();
        });
    }
}

// ----- dialogs ------------------------------------------------------------------------

impl EditorApp {
    pub fn ai_p2_ui(&mut self, ctx: &egui::Context) {
        self.p2_style_dialog(ctx);
        self.p2_release_dialog(ctx);
    }

    fn p2_ai_row(
        &self,
        ui: &mut egui::Ui,
        feature: AiFeature,
        running: bool,
        ask_label: &str,
        err: &str,
        ask: &mut bool,
        cancel: &mut bool,
    ) {
        let en = text::english();
        let blocker = self.ai_feature_blocker(feature);
        let busy_other = self.ai_request_running() && !running;
        ui.horizontal(|ui| {
            if running {
                ui.spinner();
                if ui.button(text::get("ASSIST_CANCEL_AI")).clicked() {
                    *cancel = true;
                }
            } else if let Some(b) = &blocker {
                ui.small(b.as_str());
            } else if ui
                .add_enabled(!busy_other, egui::Button::new(ask_label))
                .clicked()
            {
                *ask = true;
            }
            if busy_other {
                ui.small(text::get("AI_BUSY"));
            }
        });
        if !err.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, err);
        }
        let _ = en;
    }

    fn p2_style_dialog(&mut self, ctx: &egui::Context) {
        if self.p2.style.is_none() {
            return;
        }
        let en = text::english();
        let stale = self.p2_style_stale();
        let pro_ok = self.stage.settings.pro;
        let upm = self.document.upm() as f64;
        let dark = ctx.global_style().visuals.dark_mode;
        let before_c = if dark {
            egui::Color32::from_rgb(150, 150, 150)
        } else {
            egui::Color32::from_rgb(110, 110, 110)
        };
        let after_c = if dark {
            egui::Color32::from_rgb(90, 190, 255)
        } else {
            egui::Color32::from_rgb(0, 100, 200)
        };
        let title = if en {
            "Describe style with a sentence"
        } else {
            "Jelaskan gaya dengan kalimat"
        };
        // Preview glyphs come from the originals, never from earlier previews.
        let computed = self.p2.style.as_ref().map(style_compute_all);
        let mut d = self.p2.style.clone().unwrap();
        let running = d.ai_running;
        let (mut close, mut apply, mut ask, mut cancel, mut refresh) =
            (false, false, false, false, false);
        let mut apply_err: Option<String> = None;
        let mut sentence_edit = d.sentence.clone();
        let mut intensity = d.intensity;
        egui::Window::new(title)
            .id(egui::Id::unique("p2-style"))
            .title_bar(false)
            .collapsible(false)
            .resizable(true)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .default_width(520.0)
            .show(ctx, |ui| {
                if preferences::dialog_header(ui, title) {
                    close = true;
                }
                if stale {
                    ui.colored_label(ui.visuals().warn_fg_color, text::get("ASSIST_STALE_BANNER"));
                    if ui.button(text::get("ASSIST_REFRESH")).clicked() {
                        refresh = true;
                    }
                }
                ui.small(if en {
                    "Only your sentence is sent to the AI. The shape is computed on your computer."
                } else {
                    "Hanya kalimatmu yang dikirim ke AI. Bentuknya dihitung di komputermu."
                });
                let scope_label = match d.scope {
                    0 => if en { "the active glyph" } else { "glyph aktif" }.to_string(),
                    1 => if en { format!("{} open", glyphs_en(d.names.len())) } else { format!("{} glyph terbuka", d.names.len()) },
                    _ => if en { format!("all {}", glyphs_en(d.names.len())) } else { format!("semua {} glyph", d.names.len()) },
                };
                ui.label(if en { format!("Scope: {scope_label}") } else { format!("Cakupan: {scope_label}") });
                ui.add(
                    egui::TextEdit::multiline(&mut sentence_edit)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .char_limit(200)
                        .hint_text(if en { "e.g. a little bolder and slightly slanted" } else { "mis. sedikit lebih tebal dan agak miring" }),
                );
                self.p2_ai_row(
                    ui,
                    AiFeature::StyleSentence,
                    running,
                    if en { "Interpret sentence" } else { "Tafsirkan kalimat" },
                    &d.ai_error,
                    &mut ask,
                    &mut cancel,
                );
                ui.separator();
                if let Some(why) = &d.refusal {
                    ui.colored_label(ui.visuals().warn_fg_color, why.as_str());
                } else if let Some(intent) = d.intent {
                    ui.strong(if en { "Interpretation" } else { "Tafsiran" });
                    ui.label(format!(
                        "{}: {} {}",
                        kind_label(en, intent.kind),
                        fmt_amount(intent.amount * (d.intensity / 100.0)),
                        intent.kind.unit()
                    ));
                    if !d.explanation.is_empty() {
                        ui.small(d.explanation.as_str());
                    }
                    if d.clamped {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            if en { "The amount was outside the safe range and was limited." } else { "Jumlah di luar batas aman dan sudah dibatasi." },
                        );
                    }
                    if intent.kind.is_pro() && !pro_ok {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            if en { "This effect needs Pro, so Apply is off." } else { "Efek ini butuh Pro, jadi Terapkan nonaktif." },
                        );
                    }
                    ui.horizontal(|ui| {
                        ui.label(if en { "Intensity" } else { "Intensitas" });
                        ui.add(egui::Slider::new(&mut intensity, 0.0..=100.0).suffix("%"));
                    });
                    match &computed {
                        Some(Ok(rs)) if !rs.is_empty() => {
                            let span = rs
                                .iter()
                                .map(|(_, g)| g.width as f64)
                                .fold(upm, f64::max)
                                * 1.3;
                            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                                for ((n, orig), (_, new)) in d.originals.iter().zip(rs.iter()).take(12) {
                                    ui.horizontal(|ui| {
                                        ui.label(n.as_str());
                                        crate::ai_assist_ui::draw_outlines(
                                            ui,
                                            egui::vec2(180.0, 90.0),
                                            upm,
                                            &[(orig, 0.0, before_c), (new, 0.0, after_c)],
                                            span,
                                        );
                                    });
                                }
                                if d.originals.len() > 12 {
                                    ui.small(if en {
                                        format!("... and {} more", d.originals.len() - 12)
                                    } else {
                                        format!("... dan {} lagi", d.originals.len() - 12)
                                    });
                                }
                            });
                        }
                        Some(Err((n, why))) => {
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                format!("{n}: {}", refusal_text(en, why)),
                            );
                        }
                        _ => {}
                    }
                } else {
                    ui.small(if en {
                        "Write a sentence and press Interpret. Nothing changes until you press Apply."
                    } else {
                        "Tulis kalimat lalu tekan Tafsirkan. Tidak ada yang berubah sebelum kamu menekan Terapkan."
                    });
                }
                if !d.notice.is_empty() {
                    ui.colored_label(ui.visuals().error_fg_color, d.notice.as_str());
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let pro_block = d.intent.is_some_and(|i| i.kind.is_pro()) && !pro_ok;
                    let can = d.intent.is_some()
                        && !stale
                        && !pro_block
                        && intensity >= 0.05
                        && matches!(&computed, Some(Ok(_)));
                    if ui
                        .add_enabled(can, egui::Button::new(text::get("ASSIST_APPLY")))
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button(text::get("ASSIST_CANCEL")).clicked() {
                        close = true;
                    }
                });
            });
        d.sentence = sentence_edit;
        d.intensity = intensity;
        if let Some(cur) = self.p2.style.as_mut() {
            cur.sentence = d.sentence.clone();
            cur.intensity = d.intensity;
        }
        if cancel {
            self.p2_cancel_ai();
        }
        if ask {
            self.p2_style_request(ctx);
        }
        if refresh {
            let sentence = d.sentence.clone();
            let scope = d.scope;
            self.p2_cancel_ai();
            self.p2.sentence = sentence;
            self.p2_open_style(scope);
        }
        if apply {
            if let Err(e) = self.p2_style_apply() {
                apply_err = Some(e);
            }
        }
        if let (Some(e), Some(cur)) = (apply_err, self.p2.style.as_mut()) {
            cur.notice = e;
        }
        if close {
            self.p2_close_style();
        }
    }

    fn p2_release_dialog(&mut self, ctx: &egui::Context) {
        if self.p2.release.is_none() {
            return;
        }
        let en = text::english();
        let stale = self.p2_release_stale();
        let title = if en { "Release package" } else { "Paket rilis" };
        let mut d = self.p2.release.clone().unwrap();
        let running = d.ai_running;
        let (mut close, mut ask, mut cancel, mut refresh) = (false, false, false, false);
        let (mut copy, mut save, mut apply_name, mut browse) = (false, false, false, false);
        egui::Window::new(title)
            .id(egui::Id::unique("p2-release"))
            .title_bar(false)
            .collapsible(false)
            .resizable(true)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .default_width(560.0)
            .show(ctx, |ui| {
                if preferences::dialog_header(ui, title) {
                    close = true;
                }
                if stale {
                    ui.colored_label(ui.visuals().warn_fg_color, text::get("ASSIST_STALE_BANNER"));
                    if ui.button(text::get("ASSIST_REFRESH")).clicked() {
                        refresh = true;
                    }
                }
                ui.small(if en {
                    "A text package built from this font's own metadata. Nothing is published. Only family, style, glyph count and available characters are sent to the AI."
                } else {
                    "Paket teks dari metadata font ini sendiri. Tidak ada yang dipublikasikan. Hanya keluarga, gaya, jumlah glyph, dan karakter yang ada yang dikirim ke AI."
                });
                egui::ScrollArea::vertical().max_height(fields_height(ctx.content_rect().height())).auto_shrink([false, true]).show(ui, |ui| {
                    ui.label(if en { "Name" } else { "Nama" });
                    ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(f32::INFINITY).char_limit(80));
                    ui.label(if en { "Short description" } else { "Deskripsi singkat" });
                    ui.add(egui::TextEdit::singleline(&mut d.short_desc).desired_width(f32::INFINITY).char_limit(160));
                    ui.label(if en { "Long description" } else { "Deskripsi panjang" });
                    ui.add(egui::TextEdit::multiline(&mut d.long_desc).desired_rows(4).desired_width(f32::INFINITY).char_limit(1200));
                    ui.label(if en { "Specimen text" } else { "Teks contoh" });
                    ui.add(egui::TextEdit::singleline(&mut d.specimen).desired_width(f32::INFINITY).char_limit(160));
                    ui.separator();
                    ui.strong(if en { "License" } else { "Lisensi" });
                    ui.label(d.package.license.as_str());
                    if !d.package.flags.is_empty() {
                        ui.strong(if en { "Checks" } else { "Pemeriksaan" });
                        for f in &d.package.flags {
                            ui.colored_label(ui.visuals().warn_fg_color, format!("• {f}"));
                        }
                    }
                });
                ui.separator();
                self.p2_ai_row(
                    ui,
                    AiFeature::ReleasePackage,
                    running,
                    if en { "Ask AI for words" } else { "Minta kata dari AI" },
                    &d.ai_error,
                    &mut ask,
                    &mut cancel,
                );
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut d.save_path).desired_width(360.0));
                    if ui.button(if en { "Browse" } else { "Pilih" }).clicked() {
                        browse = true;
                    }
                });
                ui.checkbox(
                    &mut d.overwrite_ok,
                    if en { "Overwrite if the file exists" } else { "Timpa jika berkas sudah ada" },
                );
                ui.horizontal(|ui| {
                    if ui.button(if en { "Copy text" } else { "Salin teks" }).clicked() {
                        copy = true;
                    }
                    if ui.button(if en { "Save UTF-8 text" } else { "Simpan teks UTF-8" }).clicked() {
                        save = true;
                    }
                });
                ui.separator();
                ui.small(if en {
                    "Set the font's family name to the name above. This changes the font."
                } else {
                    "Jadikan nama di atas sebagai nama keluarga font. Ini mengubah font."
                });
                ui.horizontal(|ui| {
                    ui.checkbox(
                        &mut d.confirm_name,
                        if en { "Yes, change the family name" } else { "Ya, ubah nama keluarga" },
                    );
                    if ui
                        .add_enabled(
                            d.confirm_name && !stale && !d.name.trim().is_empty(),
                            egui::Button::new(if en { "Apply name" } else { "Terapkan nama" }),
                        )
                        .clicked()
                    {
                        apply_name = true;
                    }
                });
                if !d.notice.is_empty() {
                    let c = if d.notice_err { ui.visuals().error_fg_color } else { ui.visuals().text_color() };
                    ui.colored_label(c, d.notice.as_str());
                }
                ui.separator();
                if ui.button(text::get("ASSIST_CANCEL")).clicked() {
                    close = true;
                }
            });
        // Keep the user's edits first, then run the actions on the stored draft.
        let (name, short, long, spec, path, ow, cn) = (
            d.name.clone(),
            d.short_desc.clone(),
            d.long_desc.clone(),
            d.specimen.clone(),
            d.save_path.clone(),
            d.overwrite_ok,
            d.confirm_name,
        );
        if let Some(cur) = self.p2.release.as_mut() {
            cur.name = name;
            cur.short_desc = short;
            cur.long_desc = long;
            cur.specimen = spec;
            cur.save_path = path;
            cur.overwrite_ok = ow;
            cur.confirm_name = cn;
        }
        if browse {
            if let Some(p) = rfd::FileDialog::new()
                .add_filter("text", &["txt"])
                .save_file()
            {
                if let Some(cur) = self.p2.release.as_mut() {
                    cur.save_path = p.to_string_lossy().into_owned();
                }
            }
        }
        if cancel {
            self.p2_cancel_ai();
        }
        if ask {
            self.p2_release_request(ctx);
        }
        if copy {
            let t = self.p2_release_text();
            ctx.copy_text(t);
            if let Some(cur) = self.p2.release.as_mut() {
                cur.notice = if en {
                    "Copied to the clipboard".into()
                } else {
                    "Disalin ke clipboard".into()
                };
                cur.notice_err = false;
            }
        }
        if save {
            self.p2_release_save();
        }
        if apply_name {
            let r = self.p2_release_apply_name();
            if let Some(cur) = self.p2.release.as_mut() {
                match r {
                    Ok(()) => {
                        cur.notice = if en {
                            "Family name updated".into()
                        } else {
                            "Nama keluarga diperbarui".into()
                        };
                        cur.notice_err = false;
                    }
                    Err(e) => {
                        cur.notice = e;
                        cur.notice_err = true;
                    }
                }
            }
        }
        if refresh {
            self.p2_cancel_ai();
            self.p2_open_release();
        }
        if close {
            self.p2_close_release();
        }
    }
}

/// Height of the scrolling fields, so the buttons below stay inside a small window.
pub(crate) fn fields_height(window: f32) -> f32 {
    (window - 440.0).clamp(120.0, 360.0)
}

fn fmt_amount(v: f64) -> String {
    if (v - v.round()).abs() < 0.05 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.1}")
    }
}
