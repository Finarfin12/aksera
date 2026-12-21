//! Safe-draft cycle for the consistency check (F2) and one-click kerning (F3).
//!
//! Flow: local numbers -> draft -> optional AI words -> preview -> explicit apply.
//! A draft never touches the font. Apply re-checks that nothing changed since the
//! draft was made, runs all-or-nothing, and leaves one undo step.
use super::*;
use crate::ai_ui::BgTaskResult;
use font_editor_agent::assistance::{
    consistency_prompt, kerning_prompt, parse_consistency_answer, parse_kerning_answer,
    ConsistencyPromptItem, KernPromptItem,
};
use font_editor_agent::keyring_store;
use font_editor_agent::providers::{run_cli_prompt, send_byok_prompt, AiEngineMode, AiFeature};
use font_editor_core::consistency::{check_consistency, family_of, Finding, Metric, Severity};
use font_editor_core::kerning_draft::{
    apply_kern_proposals, build_kern_proposals, KernProposal, SkipReason,
};
use font_editor_core::{Glyph, KerningModel};
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::sync::mpsc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftKind {
    Consistency,
    Kerning,
}

impl DraftKind {
    fn feature(self) -> AiFeature {
        match self {
            DraftKind::Consistency => AiFeature::Consistency,
            DraftKind::Kerning => AiFeature::Kerning,
        }
    }
    fn tool(self) -> &'static str {
        match self {
            DraftKind::Consistency => "consistency_notes",
            DraftKind::Kerning => "kerning_advice",
        }
    }
}

pub fn metric_key(m: Metric) -> &'static str {
    match m {
        Metric::Top => "top",
        Metric::Bottom => "bottom",
        Metric::RelativeWidth => "width",
        Metric::Slant => "slant",
    }
}

#[derive(Clone, Debug)]
pub struct AssistDraft {
    pub id: u64,
    pub kind: DraftKind,
    pub fingerprint: u64,
    pub project_key: String,
    pub findings: Vec<Finding>,
    pub proposals: Vec<KernProposal>,
    /// One flag per finding / proposal: chosen for apply.
    pub selected: Vec<bool>,
    /// Findings the user dismissed with Ignore (consistency only).
    pub ignored: Vec<bool>,
    pub context_summary: String,
    pub ai_running: bool,
    pub ai_summary: String,
    pub ai_notes: BTreeMap<(String, String), String>,
    pub ai_error: String,
    /// AI-ranked order of proposal keys (kerning); empty until the AI answers.
    pub ai_order: Vec<(String, String)>,
}

#[derive(Default)]
pub struct AssistState {
    pub draft: Option<AssistDraft>,
    pub next_id: u64,
    pub open: bool,
    pub reference: String,
    pub notice: String,
    pub notice_is_error: bool,
    /// Test hook: an answer that replaces the network call (never set in the app).
    #[cfg(test)]
    pub mock_answer: Option<Result<String, String>>,
}

pub(crate) fn hash_glyph_set(glyphs: &[(String, Glyph)]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for (n, g) in glyphs {
        n.hash(&mut h);
        crate::spacing::glyph_fingerprint(g).hash(&mut h);
    }
    h.finish()
}

fn hash_kerning(m: &KerningModel) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{m:?}").hash(&mut h);
    h.finish()
}

fn num(v: f64) -> String {
    format!("{v:.0}")
}

impl EditorApp {
    fn assist_project_key(&self) -> String {
        format!("{}|{}", self.path, self.document.upm())
    }

    fn assist_glyph_names_for(&self, kind: DraftKind, pairs: &[(String, String)]) -> Vec<String> {
        match kind {
            DraftKind::Consistency => {
                let mut v: Vec<String> = self
                    .document
                    .names()
                    .into_iter()
                    .filter(|n| family_of(n).is_some())
                    .collect();
                v.sort();
                v
            }
            DraftKind::Kerning => {
                let mut v: Vec<String> = pairs
                    .iter()
                    .flat_map(|(l, r)| [l.clone(), r.clone()])
                    .collect();
                v.sort();
                v.dedup();
                v
            }
        }
    }

    fn assist_fingerprint(&self, kind: DraftKind, pairs: &[(String, String)]) -> u64 {
        let glyphs: Vec<(String, Glyph)> = self
            .assist_glyph_names_for(kind, pairs)
            .into_iter()
            .filter_map(|n| self.get_named_glyph_model(&n).map(|g| (n, g)))
            .collect();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.assist_project_key().hash(&mut h);
        hash_glyph_set(&glyphs).hash(&mut h);
        hash_kerning(&self.spacing.kern_model).hash(&mut h);
        h.finish()
    }

    fn assist_kern_pairs(&self) -> Vec<(String, String)> {
        match self.spacing.kern_scope {
            0 => self.selected_pair_names().into_iter().collect(),
            1 => {
                let items = self.edit_row_glyphs();
                items
                    .windows(2)
                    .filter_map(|w| Some((w[0].1.clone()?, w[1].1.clone()?)))
                    .collect()
            }
            _ => self.spacing.kern_model.pairs.keys().cloned().collect(),
        }
    }

    fn assist_pairs_for(&self, kind: DraftKind) -> Vec<(String, String)> {
        match kind {
            DraftKind::Kerning => self.assist_kern_pairs(),
            DraftKind::Consistency => Vec::new(),
        }
    }

    /// Step 1: local numbers only. Nothing is sent anywhere and the font is not changed.
    pub fn assist_build_draft(&mut self, kind: DraftKind) {
        let en = text::english();
        let upm = self.document.upm();
        let pairs = self.assist_pairs_for(kind);
        let fingerprint = self.assist_fingerprint(kind, &pairs);
        self.assist.next_id += 1;
        let mut draft = AssistDraft {
            id: self.assist.next_id,
            kind,
            fingerprint,
            project_key: self.assist_project_key(),
            findings: Vec::new(),
            proposals: Vec::new(),
            selected: Vec::new(),
            ignored: Vec::new(),
            context_summary: String::new(),
            ai_running: false,
            ai_summary: String::new(),
            ai_notes: BTreeMap::new(),
            ai_error: String::new(),
            ai_order: Vec::new(),
        };
        match kind {
            DraftKind::Consistency => {
                let glyphs: Vec<(String, Glyph)> = self
                    .assist_glyph_names_for(kind, &pairs)
                    .into_iter()
                    .filter_map(|n| self.get_named_glyph_model(&n).map(|g| (n, g)))
                    .collect();
                let reference = self.assist.reference.trim().to_string();
                let reference_name = if reference.is_empty() {
                    None
                } else if let Some(ch) = reference
                    .chars()
                    .next()
                    .filter(|_| reference.chars().count() == 1)
                {
                    self.document.find_char(ch)
                } else {
                    Some(reference.clone())
                };
                draft.findings = check_consistency(&glyphs, upm as f64, reference_name.as_deref());
                draft.selected = draft
                    .findings
                    .iter()
                    .map(|f| f.fix.is_some() && f.severity == Severity::NumericViolation)
                    .collect();
                draft.ignored = vec![false; draft.findings.len()];
                draft.context_summary = if en {
                    format!("{} glyphs measured locally, {} findings. Sent to the AI: only the findings (glyph names and numbers), no outlines, no file paths.", glyphs.len(), draft.findings.len())
                } else {
                    format!("{} glyph diukur lokal, {} temuan. Dikirim ke AI: hanya temuan (nama glyph dan angka), tanpa outline dan tanpa path file.", glyphs.len(), draft.findings.len())
                };
            }
            DraftKind::Kerning => {
                let ignore = if self.stage.settings.pro {
                    self.spacing.kern_ignore_below
                } else {
                    0
                };
                let this = &*self;
                let lookup = |n: &str| this.get_named_glyph_model(n);
                draft.proposals = build_kern_proposals(
                    &self.spacing.kern_model,
                    &lookup,
                    &pairs,
                    self.spacing.kern_target,
                    ignore,
                    upm,
                );
                draft.selected = draft.proposals.iter().map(|p| p.applicable()).collect();
                let ok = draft.proposals.iter().filter(|p| p.applicable()).count();
                draft.context_summary = if en {
                    format!("{} pairs checked locally, {} with a proposed value. Sent to the AI: only these pairs with old and new values, no outlines, no file paths.", draft.proposals.len(), ok)
                } else {
                    format!("{} pasangan dicek lokal, {} punya usulan nilai. Dikirim ke AI: hanya pasangan ini dengan nilai lama dan baru, tanpa outline dan tanpa path file.", draft.proposals.len(), ok)
                };
            }
        }
        self.assist.draft = Some(draft);
        self.assist.open = true;
        self.assist.notice.clear();
    }

    /// True when anything the draft was measured on has changed, or another project is open.
    pub fn assist_draft_is_stale(&self) -> bool {
        let Some(d) = &self.assist.draft else {
            return false;
        };
        if d.project_key != self.assist_project_key() {
            return true;
        }
        let pairs: Vec<(String, String)> = match d.kind {
            DraftKind::Kerning => d
                .proposals
                .iter()
                .map(|p| (p.left.clone(), p.right.clone()))
                .collect(),
            DraftKind::Consistency => Vec::new(),
        };
        self.assist_fingerprint(d.kind, &pairs) != d.fingerprint
    }

    pub fn assist_close(&mut self) {
        self.assist_cancel_ai();
        self.assist.draft = None;
        self.assist.open = false;
    }

    /// Cancel drops the pending answer. The font was never touched, so there is nothing to roll back.
    pub fn assist_cancel_ai(&mut self) {
        let running = self.assist.draft.as_ref().is_some_and(|d| d.ai_running);
        if running {
            self.ai.bg_rx = None;
            self.ai.assist_busy = false;
            if let Some(d) = self.assist.draft.as_mut() {
                d.ai_running = false;
            }
        }
    }

    pub(crate) fn assist_prompt_and_asked(&self) -> Option<(String, Vec<(String, String)>)> {
        let d = self.assist.draft.as_ref()?;
        let en = text::english();
        match d.kind {
            DraftKind::Kerning => {
                let items: Vec<KernPromptItem> = d
                    .proposals
                    .iter()
                    .filter(|p| p.applicable())
                    .map(|p| KernPromptItem {
                        left: p.left.clone(),
                        right: p.right.clone(),
                        old_value: p.old_value,
                        new_value: p.new_value,
                        gap_before: p.gap_before,
                        target_gap: p.target_gap,
                        other_affected: p.other_affected,
                    })
                    .collect();
                if items.is_empty() {
                    return None;
                }
                let asked = items
                    .iter()
                    .map(|i| (i.left.clone(), i.right.clone()))
                    .collect();
                Some((kerning_prompt(en, &items), asked))
            }
            DraftKind::Consistency => {
                let items: Vec<ConsistencyPromptItem> = d
                    .findings
                    .iter()
                    .map(|f| ConsistencyPromptItem {
                        glyph: f.glyph.clone(),
                        metric: metric_key(f.metric).to_string(),
                        value: f.value,
                        reference: f.reference_glyph.clone(),
                        reference_value: f.reference_value,
                        tolerance: f.tolerance,
                        violation: f.severity == Severity::NumericViolation,
                    })
                    .collect();
                if items.is_empty() {
                    return None;
                }
                let asked = items
                    .iter()
                    .map(|i| (i.glyph.clone(), i.metric.clone()))
                    .collect();
                Some((consistency_prompt(en, &items), asked))
            }
        }
    }

    /// Step 2 (optional): ask the AI for words only. Numbers stay local.
    pub fn assist_request_ai(&mut self, ctx: &egui::Context) {
        let Some(kind) = self.assist.draft.as_ref().map(|d| d.kind) else {
            return;
        };
        if let Some(reason) = self.ai_feature_gate(kind.feature()) {
            if let Some(d) = self.assist.draft.as_mut() {
                d.ai_error = reason;
            }
            return;
        }
        let Some((prompt, _asked)) = self.assist_prompt_and_asked() else {
            if let Some(d) = self.assist.draft.as_mut() {
                d.ai_error = text::get("ASSIST_NOTHING_TO_SEND").to_string();
            }
            return;
        };
        let draft_id = self.assist.draft.as_ref().map(|d| d.id).unwrap_or(0);
        let (tx, rx) = mpsc::channel();
        self.ai.bg_rx = Some(rx);
        self.ai.assist_busy = true;
        if let Some(d) = self.assist.draft.as_mut() {
            d.ai_running = true;
            d.ai_error.clear();
        }
        #[cfg(test)]
        if let Some(ans) = self.assist.mock_answer.take() {
            let _ = tx.send(BgTaskResult::AssistReady {
                draft_id,
                kind,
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
            let _ = tx.send(BgTaskResult::AssistReady {
                draft_id,
                kind,
                result: res,
            });
            repaint.request_repaint();
        });
    }

    /// Called from `poll_ai_background`. Late or cancelled answers are dropped.
    pub(crate) fn assist_receive(
        &mut self,
        draft_id: u64,
        kind: DraftKind,
        result: Result<(String, u64), String>,
    ) {
        self.ai.assist_busy = false;
        let en = text::english();
        let current = self
            .assist
            .draft
            .as_ref()
            .is_some_and(|d| d.id == draft_id && d.kind == kind);
        if !current {
            self.ai_log_activity(
                kind.tool(),
                "dropped: draft closed or replaced",
                "IGNORED",
                0,
            );
            return;
        }
        let Some((_, asked)) = self.assist_prompt_and_asked() else {
            return;
        };
        match result {
            Err(e) => {
                self.ai_log_activity(kind.tool(), "request failed", "ERR", 0);
                if let Some(d) = self.assist.draft.as_mut() {
                    d.ai_running = false;
                    d.ai_error = e;
                }
            }
            Ok((answer, tokens)) => match kind {
                DraftKind::Kerning => match parse_kerning_answer(&answer, &asked) {
                    Ok(adv) => {
                        self.ai_log_activity(kind.tool(), "ok", "OK", tokens);
                        if let Some(d) = self.assist.draft.as_mut() {
                            d.ai_running = false;
                            d.ai_summary = adv.summary;
                            d.ai_notes = adv.notes;
                            d.ai_order = adv.order;
                        }
                    }
                    Err(e) => {
                        self.ai_log_activity(kind.tool(), "unusable answer", "ERR", tokens);
                        if let Some(d) = self.assist.draft.as_mut() {
                            d.ai_running = false;
                            d.ai_error = e.message(en);
                        }
                    }
                },
                DraftKind::Consistency => match parse_consistency_answer(&answer, &asked) {
                    Ok(adv) => {
                        self.ai_log_activity(kind.tool(), "ok", "OK", tokens);
                        if let Some(d) = self.assist.draft.as_mut() {
                            d.ai_running = false;
                            d.ai_summary = adv.summary;
                            d.ai_notes = adv.notes;
                        }
                    }
                    Err(e) => {
                        self.ai_log_activity(kind.tool(), "unusable answer", "ERR", tokens);
                        if let Some(d) = self.assist.draft.as_mut() {
                            d.ai_running = false;
                            d.ai_error = e.message(en);
                        }
                    }
                },
            },
        }
    }

    fn assist_fail(&mut self, msg: String) -> Result<usize, String> {
        self.assist.notice = msg.clone();
        self.assist.notice_is_error = true;
        self.fail(msg.clone());
        Err(msg)
    }

    /// Step 3: the explicit Apply. Never called automatically, whatever the AI permission level is.
    /// Returns how many targets changed. On any error the font is exactly as before.
    pub fn assist_apply(&mut self) -> Result<usize, String> {
        let en = text::english();
        let Some(d) = self.assist.draft.clone() else {
            return Err("no draft".into());
        };
        if self.assist_draft_is_stale() {
            let m = text::get("ASSIST_STALE").to_string();
            return self.assist_fail(m);
        }
        let upm = self.document.upm();
        let mut fix_total: Option<usize> = None;
        let changed = match d.kind {
            DraftKind::Kerning => {
                let chosen: Vec<&KernProposal> = d
                    .proposals
                    .iter()
                    .zip(&d.selected)
                    .filter(|(p, s)| **s && p.applicable())
                    .map(|(p, _)| p)
                    .collect();
                if chosen.is_empty() {
                    let m = text::get("ASSIST_NONE_SELECTED").to_string();
                    return self.assist_fail(m);
                }
                let before = self.spacing.kern_model.clone();
                match apply_kern_proposals(&before, &chosen, upm) {
                    Ok(after) => {
                        self.spacing.kern_model = after.clone();
                        self.record_spacing_kern_edit(before, after);
                        chosen.len()
                    }
                    Err(e) => {
                        let m = if en {
                            format!("Kerning was not applied: {e}")
                        } else {
                            format!("Kerning tidak diterapkan: {e}")
                        };
                        return self.assist_fail(m);
                    }
                }
            }
            DraftKind::Consistency => {
                // One fix of each kind per glyph, so two findings never move a glyph twice.
                let mut plan: BTreeMap<String, Vec<font_editor_core::consistency::SafeFix>> =
                    BTreeMap::new();
                for ((f, sel), ign) in d.findings.iter().zip(&d.selected).zip(&d.ignored) {
                    if !*sel || *ign {
                        continue;
                    }
                    if let Some(fix) = f.fix {
                        let list = plan.entry(f.glyph.clone()).or_default();
                        if !list
                            .iter()
                            .any(|x| std::mem::discriminant(x) == std::mem::discriminant(&fix))
                        {
                            list.push(fix);
                        }
                    }
                }
                if plan.is_empty() {
                    let m = text::get("ASSIST_NONE_SELECTED").to_string();
                    return self.assist_fail(m);
                }
                let mut changes: Vec<(String, Glyph, Glyph)> = Vec::new();
                for (name, fixes) in &plan {
                    let Some(before) = self.get_named_glyph_model(name) else {
                        let m = if en {
                            format!("Glyph {name} is gone, nothing applied.")
                        } else {
                            format!("Glyph {name} hilang, tidak ada yang diterapkan.")
                        };
                        return self.assist_fail(m);
                    };
                    let mut after = before.clone();
                    for fx in fixes {
                        fx.apply(&mut after);
                    }
                    changes.push((name.clone(), before, after));
                }
                // All fixes were computed before the first write; the write phase is rolled back on error.
                for i in 0..changes.len() {
                    let (n, _, after) = &changes[i];
                    if self.document.set_model(n, after).is_err() {
                        for (n2, b2, _) in changes.iter().take(i) {
                            let _ = self.document.set_model(n2, b2);
                        }
                        let m = text::get("ASSIST_APPLY_FAILED").to_string();
                        return self.assist_fail(m);
                    }
                }
                for (n, _, after) in &changes {
                    self.set_named_glyph_model(n, after.clone());
                }
                let count = changes.len();
                fix_total = Some(
                    d.findings
                        .iter()
                        .zip(&d.selected)
                        .zip(&d.ignored)
                        .filter(|((f, s), i)| **s && !**i && f.fix.is_some())
                        .count(),
                );
                self.spacing
                    .past
                    .push(crate::spacing::SpacingAction::Batch {
                        glyphs: changes,
                        kerning: None,
                    });
                self.spacing.future.clear();
                self.stage.metadata_dirty = true;
                count
            }
        };
        self.assist.draft = None;
        self.assist.open = false;
        self.assist.notice.clear();
        let msg = match fix_total {
            Some(fixes) if fixes != changed => text::get("ASSIST_APPLIED_FIXES")
                .replace("{n}", &fixes.to_string())
                .replace("{g}", &changed.to_string()),
            _ => text::get("ASSIST_APPLIED").replace("{n}", &changed.to_string()),
        };
        self.notify(msg);
        Ok(changed)
    }
}

pub fn skip_reason_key(r: &SkipReason) -> &'static str {
    match r {
        SkipReason::MissingGlyph => "ASSIST_SKIP_MISSING",
        SkipReason::NoMeasurableShape => "ASSIST_SKIP_NOSHAPE",
        SkipReason::GroupName => "ASSIST_SKIP_GROUP",
        SkipReason::NoChange => "ASSIST_SKIP_NOCHANGE",
        SkipReason::GroupConflict => "ASSIST_SKIP_CONFLICT",
    }
}

pub fn fmt_num(v: f64) -> String {
    num(v)
}
