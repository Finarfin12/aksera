use super::*;
use egui_phosphor::regular as ico;
use font_editor_core::boolean::{boolean_op, normalize_winding, remove_overlap, BoolOp};
use font_editor_core::check::{
    check_font_unicodes, check_glyph, fix_all_glyph, fix_finding, measure_stem_width,
    stem_thickness_map, Finding, RuleCode, Severity, StemBand,
};
use font_editor_core::cleanup::{
    add_extrema, auto_cleanup, balance_handles, eraser_capsule, harmonize_glyph,
    remove_redundant_points, round_coords, set_segment_tension, simplify_glyph,
};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

pub struct ScanJob {
    pub names: Vec<String>,
    pub next: usize,
    pub total: usize,
    pub results: BTreeMap<String, Vec<Finding>>,
}

pub struct CheckState {
    pub scope: usize, // 0 = Glyph ini, 1 = Glyph terpilih, 2 = Semua glyph
    pub show_ignored: bool,
    pub markers_visible: bool,
    pub thickness_map: bool,
    pub eraser_width: f64,
    pub eraser_trail: Vec<Point>,
    pub simplify_tol: f64,
    pub simplify_preview: Option<Glyph>,
    pub tension_pct: f64,
    pub last_edit_at: Option<Instant>,
    pub dirty_glyphs: BTreeSet<String>,
    pub cache: BTreeMap<String, Vec<Finding>>,
    pub c9_cache: Vec<Finding>,
    pub expanded: BTreeSet<RuleCode>,
    pub summary: String,
    pub scanning: Option<ScanJob>,
    pub dock_tab: usize, // 0 = Periksa, 1 = Rapikan
    pub panel_visible: bool,
    pub explain_code: Option<(RuleCode, String, usize, String)>,
}

impl Default for CheckState {
    fn default() -> Self {
        Self {
            scope: 0,
            show_ignored: false,
            markers_visible: true,
            thickness_map: false,
            eraser_width: 20.0,
            eraser_trail: Vec::new(),
            simplify_tol: 2.0,
            simplify_preview: None,
            tension_pct: 55.0,
            last_edit_at: None,
            dirty_glyphs: BTreeSet::new(),
            cache: BTreeMap::new(),
            c9_cache: Vec::new(),
            expanded: BTreeSet::new(),
            summary: String::new(),
            scanning: None,
            dock_tab: 0,
            panel_visible: true,
            explain_code: None,
        }
    }
}

impl CheckState {
    pub fn mark_dirty(&mut self, name: &str) {
        self.dirty_glyphs.insert(name.to_string());
        self.last_edit_at = Some(Instant::now());
        self.cache.remove(name);
        self.simplify_preview = None;
    }
}

pub fn rule_label(code: RuleCode) -> &'static str {
    let en = text::english();
    match (code, en) {
        (RuleCode::C1, false) => "Kontur terbuka",
        (RuleCode::C1, true) => "Open contour",
        (RuleCode::C2, false) => "Arah salah",
        (RuleCode::C2, true) => "Wrong direction",
        (RuleCode::C3, false) => "Titik ekstrem hilang",
        (RuleCode::C3, true) => "Missing extrema",
        (RuleCode::C4, false) => "Tumpang tindih",
        (RuleCode::C4, true) => "Overlapping contours",
        (RuleCode::C5, false) => "Kontur ganda",
        (RuleCode::C5, true) => "Duplicate contour",
        (RuleCode::C6, false) => "Kontur terlalu kecil",
        (RuleCode::C6, true) => "Tiny contour",
        (RuleCode::C7, false) => "Titik berlebih atau kembar",
        (RuleCode::C7, true) => "Redundant or duplicate points",
        (RuleCode::C8, false) => "Komponen bermasalah",
        (RuleCode::C8, true) => "Problematic component",
        (RuleCode::C9, false) => "Karakter ganda",
        (RuleCode::C9, true) => "Duplicate character",
    }
}

pub fn localized_finding_detail(item: &Finding, en: bool) -> String {
    let d = item.detail.as_str();
    match item.code {
        RuleCode::C1 if d == "open contour" => text::in_language("CHECK_DETAIL_OPEN_CONTOUR", en).to_string(),
        RuleCode::C2 if d == "outer should be CCW" => text::in_language("CHECK_DETAIL_OUTER_CCW", en).to_string(),
        RuleCode::C2 if d == "hole should be CW" => text::in_language("CHECK_DETAIL_HOLE_CW", en).to_string(),
        RuleCode::C3 => {
            if let Some(pos) = d.strip_prefix("extremum at ") {
                text::in_language("CHECK_DETAIL_EXTREMUM_AT", en).replace("{pos}", pos)
            } else {
                item.detail.clone()
            }
        }
        RuleCode::C4 if d == "overlapping contours" => text::in_language("CHECK_DETAIL_OVERLAP", en).to_string(),
        RuleCode::C5 => {
            if let Some(n) = d.strip_prefix("duplicate of contour ") {
                text::in_language("CHECK_DETAIL_DUP_CONTOUR", en).replace("{n}", n)
            } else {
                item.detail.clone()
            }
        }
        RuleCode::C6 => {
            if let Some(n) = d.strip_suffix(" node(s)") {
                text::in_language("CHECK_DETAIL_NODES", en).replace("{n}", n)
            } else {
                item.detail.clone()
            }
        }
        RuleCode::C7 if d == "duplicate point" => text::in_language("CHECK_DETAIL_DUP_POINT", en).to_string(),
        RuleCode::C7 if d == "redundant collinear point" => {
            text::in_language("CHECK_DETAIL_REDUNDANT_POINT", en).to_string()
        }
        RuleCode::C8 if d == "empty component base" => text::in_language("CHECK_DETAIL_EMPTY_COMP", en).to_string(),
        RuleCode::C8 => {
            if let Some(name) = d.strip_prefix("duplicate component '").and_then(|s| s.strip_suffix('\'')) {
                text::in_language("CHECK_DETAIL_DUP_COMP", en).replace("{name}", name)
            } else if let Some(rest) = d.strip_prefix("scaled component '") {
                if let Some((name, scale_part)) = rest.split_once("' (") {
                    let scale = scale_part.trim_end_matches(')');
                    text::in_language("CHECK_DETAIL_SCALED_COMP", en)
                        .replace("{name}", name)
                        .replace("{scale}", scale)
                } else {
                    item.detail.clone()
                }
            } else {
                item.detail.clone()
            }
        }
        RuleCode::C9 => {
            if let Some((code, names)) = d.split_once(" shared by ") {
                text::in_language("CHECK_DETAIL_SHARED_UNICODE", en)
                    .replace("{code}", code)
                    .replace("{names}", names)
            } else {
                item.detail.clone()
            }
        }
        _ => item.detail.clone(),
    }
}

pub fn format_finding_chip(item: &Finding, en: bool) -> String {
    let loc = item
        .pos
        .map(|p| format!("({:.0}, {:.0})", p.x, p.y))
        .unwrap_or_default();
    let detail = localized_finding_detail(item, en);
    format!("  {}  {} {}", item.glyph, loc, detail)
}

impl EditorApp {
    pub fn check_tick(&mut self, ctx: &egui::Context) {
        // Handle live check 500 ms after editing stops.
        if let Some(at) = self.check.last_edit_at {
            let wait = Duration::from_millis(500);
            if at.elapsed() >= wait {
                let dirty: Vec<String> = self.check.dirty_glyphs.iter().cloned().collect();
                self.check.dirty_glyphs.clear();
                self.check.last_edit_at = None;
                for name in dirty {
                    if let Some(g) = self.model(&name) {
                        let ig = self.document.check_ignore(&name);
                        let found = check_glyph(&name, &g, &ig);
                        self.check.cache.insert(name, found);
                    }
                }
                self.recompute_c9_cache();
            } else {
                ctx.request_repaint_after(wait - at.elapsed());
            }
        }

        // Advance incremental full-font scan if running (> 2000 glyphs stays responsive).
        if let Some(mut job) = self.check.scanning.take() {
            let batch = 80usize;
            let end = (job.next + batch).min(job.total);
            for i in job.next..end {
                let name = &job.names[i];
                if let Some(g) = self.model(name) {
                    let ig = self.document.check_ignore(name);
                    job.results.insert(name.clone(), check_glyph(name, &g, &ig));
                }
            }
            job.next = end;
            if job.next >= job.total {
                self.check.cache = job.results;
                self.recompute_c9_cache();
            } else {
                self.check.scanning = Some(job);
                ctx.request_repaint();
            }
        }
    }

    pub fn recompute_c9_cache(&mut self) {
        let entries: Vec<(String, Option<char>)> = self
            .document
            .names()
            .into_iter()
            .map(|n| {
                let ch = self.document.char_of(&n);
                (n, ch)
            })
            .collect();
        let ig = self.document.all_check_ignores();
        self.check.c9_cache = check_font_unicodes(&entries, &ig);
    }

    pub fn run_check_now(&mut self) {
        let names = self.document.names();
        if names.len() > 2000 && self.check.scope == 2 {
            self.check.scanning = Some(ScanJob {
                total: names.len(),
                next: 0,
                names,
                results: BTreeMap::new(),
            });
            return;
        }
        let target_names: Vec<String> = match self.check.scope {
            0 | 1 => vec![self.active_name.clone()],
            _ => names,
        };
        for name in target_names {
            if let Some(g) = self.model(&name) {
                let ig = self.document.check_ignore(&name);
                self.check.cache.insert(name.clone(), check_glyph(&name, &g, &ig));
            }
        }
        self.recompute_c9_cache();
    }

    pub fn check_all_counts(&self) -> (usize, usize) {
        let mut errs = 0usize;
        let mut warns = 0usize;
        for list in self.check.cache.values() {
            for f in list {
                if f.ignored {
                    continue;
                }
                match f.severity {
                    Severity::Error => errs += 1,
                    Severity::Warning => warns += 1,
                }
            }
        }
        for f in &self.check.c9_cache {
            if !f.ignored {
                errs += 1;
            }
        }
        (errs, warns)
    }

    pub fn glyph_error_tooltip(&self, name: &str) -> Option<String> {
        let mut rules: Vec<&'static str> = Vec::new();
        let mut count = 0usize;
        if let Some(list) = self.check.cache.get(name) {
            for f in list {
                if !f.ignored && f.severity == Severity::Error {
                    count += 1;
                    let lbl = rule_label(f.code);
                    if !rules.contains(&lbl) {
                        rules.push(lbl);
                    }
                }
            }
        }
        for f in &self.check.c9_cache {
            if !f.ignored && f.glyph == name {
                count += 1;
                let lbl = rule_label(f.code);
                if !rules.contains(&lbl) {
                    rules.push(lbl);
                }
            }
        }
        if count == 0 {
            None
        } else if text::english() {
            Some(format!("{count} errors: {}", rules.join(", ")))
        } else {
            Some(format!("{count} galat: {}", rules.join(", ")))
        }
    }

    pub fn scope_findings(&self) -> Vec<Finding> {
        let mut out = Vec::new();
        match self.check.scope {
            0 | 1 => {
                if let Some(list) = self.check.cache.get(&self.active_name) {
                    out.extend(list.iter().cloned());
                }
                out.extend(
                    self.check
                        .c9_cache
                        .iter()
                        .filter(|f| f.glyph == self.active_name)
                        .cloned(),
                );
            }
            _ => {
                for list in self.check.cache.values() {
                    out.extend(list.iter().cloned());
                }
                out.extend(self.check.c9_cache.iter().cloned());
            }
        }
        if !self.check.show_ignored {
            out.retain(|f| !f.ignored);
        }
        out.sort_by_key(|f| (f.severity, f.code, f.glyph.clone()));
        out
    }

    pub fn stem_references(&self) -> (Option<f64>, Option<f64>) {
        let xh = self.snap.metric_y.get(2).copied().unwrap_or(500.0) * 0.5;
        let ch = self.snap.metric_y.get(3).copied().unwrap_or(700.0) * 0.5;
        let n_w = self.model("n").and_then(|g| measure_stem_width(&g, xh));
        let h_w = self.model("H").and_then(|g| measure_stem_width(&g, ch));
        (n_w, h_w)
    }

    pub fn active_stem_ref(&self) -> Option<f64> {
        let (n_w, h_w) = self.stem_references();
        let ch = self.document.char_of(&self.active_name);
        match ch {
            Some(c) if c.is_ascii_uppercase() || c.is_ascii_digit() => h_w.or(n_w),
            _ => n_w.or(h_w),
        }
    }

    pub fn check_panel_card(&mut self, ui: &mut egui::Ui) {
        if !self.check.panel_visible {
            return;
        }
        let en = text::english();
        self.card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(self.check.dock_tab == 0, if en { "Check" } else { "Periksa" })
                    .clicked()
                {
                    self.check.dock_tab = 0;
                    self.run_check_now();
                }
                if ui
                    .selectable_label(self.check.dock_tab == 1, if en { "Clean up" } else { "Rapikan" })
                    .clicked()
                {
                    self.check.dock_tab = 1;
                }
                if ui
                    .selectable_label(self.check.dock_tab == 2, if en { "Style" } else { "Gaya" })
                    .clicked()
                {
                    self.check.dock_tab = 2;
                }
            });
            ui.separator();
            if self.check.dock_tab == 0 {
                self.check_dock_ui(ui);
            } else if self.check.dock_tab == 1 {
                self.cleanup_dock_ui(ui);
            } else {
                self.style_dock_ui(ui);
            }
        });
        ui.add_space(8.0);
    }

    fn check_dock_ui(&mut self, ui: &mut egui::Ui) {
        let en = text::english();
        let scopes = if en {
            ["This glyph", "Selected glyphs", "All glyphs"]
        } else {
            ["Glyph ini", "Glyph terpilih", "Semua glyph"]
        };
        let prev_scope = self.check.scope;
        ui.horizontal(|ui| {
            ui.label(if en { "Scope" } else { "Cakupan" });
            egui::ComboBox::from_id_salt("check-scope")
                .selected_text(scopes[self.check.scope.min(2)])
                .show_ui(ui, |ui| {
                    for (i, label) in scopes.iter().enumerate() {
                        ui.selectable_value(&mut self.check.scope, i, *label);
                    }
                });
            let refresh = ui
                .add(egui::Button::new(ico::ARROWS_CLOCKWISE).min_size(Vec2::splat(26.0)))
                .on_hover_text(if en { "Run check · F7" } else { "Jalankan cek · F7" });
            if refresh.clicked() {
                self.run_check_now();
            }
        });
        if self.check.scope != prev_scope {
            self.run_check_now();
        }

        if let Some(job) = &self.check.scanning {
            let frac = (job.next as f32) / (job.total.max(1) as f32);
            ui.add(egui::ProgressBar::new(frac).text(format!("{}/{}", job.next, job.total)));
            if ui.button(if en { "Cancel" } else { "Batalkan" }).clicked() {
                self.check.scanning = None;
            }
            return;
        }

        ui.checkbox(
            &mut self.check.show_ignored,
            if en { "Show ignored" } else { "Tampilkan yang diabaikan" },
        );

        let findings = self.scope_findings();
        if findings.is_empty() {
            ui.horizontal(|ui| {
                ui.colored_label(Color32::from_rgb(46, 160, 88), ico::CHECK_CIRCLE);
                ui.label(if en {
                    "No issues in this scope."
                } else {
                    "Tidak ada masalah di cakupan ini."
                });
            });
        } else {
            // Group by rule code.
            let mut groups: BTreeMap<(Severity, RuleCode), Vec<Finding>> = BTreeMap::new();
            for f in findings {
                groups.entry((f.severity, f.code)).or_default().push(f);
            }
            let mut fix_req: Option<(RuleCode, Option<String>, Option<usize>)> = None;
            let mut jump_req: Option<Finding> = None;
            let mut ignore_req: Option<(String, RuleCode)> = None;

            for ((sev, code), items) in groups {
                let expanded = self.check.expanded.contains(&code);
                let icon = match sev {
                    Severity::Error => (ico::PROHIBIT, Color32::from_rgb(208, 66, 66)),
                    Severity::Warning => (ico::WARNING, Color32::from_rgb(214, 150, 32)),
                };
                ui.horizontal(|ui| {
                    let caret = if expanded { ico::CARET_DOWN } else { ico::CARET_RIGHT };
                    if ui
                        .add(egui::Button::new(caret).frame(false).min_size(Vec2::splat(20.0)))
                        .clicked()
                    {
                        if expanded {
                            self.check.expanded.remove(&code);
                        } else {
                            self.check.expanded.insert(code);
                        }
                    }
                    ui.colored_label(icon.1, icon.0);
                    let row_lbl = format!("{} ({})", rule_label(code), items.len());
                    if ui.add(egui::Label::new(row_lbl).wrap().sense(egui::Sense::click())).clicked() {
                        if expanded {
                            self.check.expanded.remove(&code);
                        } else {
                            self.check.expanded.insert(code);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    let first = &items[0];
                    if code.auto_fixable()
                        && ui
                            .small_button(if en { "Fix" } else { "Perbaiki" })
                            .clicked()
                    {
                        fix_req = Some((
                            code,
                            (self.check.scope != 2).then(|| first.glyph.clone()),
                            first.contour,
                        ));
                    }
                    let ignore_lbl = if en { "Ignore" } else { "Abaikan" };
                    let menu_resp = ui.menu_button(ico::EYE_SLASH, |ui| {
                        if ui
                            .button(if en {
                                "Ignore in this glyph"
                            } else {
                                "Abaikan di glyph ini"
                            })
                            .clicked()
                        {
                            ignore_req = Some((first.glyph.clone(), code));
                            ui.close();
                        }
                    }).response;
                    menu_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, ignore_lbl));
                    menu_resp.on_hover_text(ignore_lbl);
                    let explain_lbl = text::get("EXPLAIN");
                    let q_btn = ui
                        .small_button(ico::QUESTION)
                        .on_hover_text(explain_lbl);
                    q_btn.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, explain_lbl));
                    if q_btn.clicked() {
                        if self.check.explain_code.as_ref().is_some_and(|e| e.0 == code) {
                            self.check.explain_code = None;
                        } else {
                            self.check.explain_code = Some((
                                code,
                                first.glyph.clone(),
                                items.len(),
                                first.detail.clone(),
                            ));
                            self.ai.explain_answer.clear();
                        }
                    }
                });
                if expanded {
                    for item in items.iter().take(12) {
                        let line = format_finding_chip(item, en);
                        if ui.small_button(line).clicked() {
                            jump_req = Some(item.clone());
                        }
                    }
                }
                if let Some((exp_code, exp_glyph, exp_count, exp_detail)) = self.check.explain_code.clone() {
                    if exp_code == code {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.strong(format!("{} — {}", code.as_str(), rule_label(code)));
                            let key = match code {
                                RuleCode::C1 => "EXPLAIN_C1",
                                RuleCode::C2 => "EXPLAIN_C2",
                                RuleCode::C3 => "EXPLAIN_C3",
                                RuleCode::C4 => "EXPLAIN_C4",
                                RuleCode::C5 => "EXPLAIN_C5",
                                RuleCode::C6 => "EXPLAIN_C6",
                                RuleCode::C7 => "EXPLAIN_C7",
                                RuleCode::C8 => "EXPLAIN_C8",
                                RuleCode::C9 => "EXPLAIN_C9",
                            };
                            ui.label(text::in_language(key, en));
                            if self.ai_is_inapp_ready() && self.ai.config.features.explain_finding {
                                ui.add_space(4.0);
                                if !self.ai.explain_notice_shown {
                                    ui.small(text::get("EXPLAIN_SEND_SUMMARY"));
                                }
                                if self.ai.explain_busy {
                                    ui.spinner();
                                } else if ui.small_button(text::get("EXPLAIN_ASK_AI")).clicked() {
                                    self.request_explain_finding(&exp_glyph, code.as_str(), exp_count, &exp_detail);
                                }
                                if !self.ai.explain_answer.is_empty() {
                                    ui.add_space(3.0);
                                    ui.label(&self.ai.explain_answer);
                                }
                            }
                        });
                    }
                }
            }

            if let Some((gname, code)) = ignore_req {
                let mut list = self.document.check_ignore(&gname);
                let s = code.as_str().to_string();
                if !list.contains(&s) {
                    list.push(s);
                }
                self.document.set_check_ignore(&gname, &list);
                self.stage.metadata_dirty = true;
                self.check.mark_dirty(&gname);
                self.run_check_now();
            }

            if let Some((code, target_glyph, contour)) = fix_req {
                if let Some(gn) = target_glyph {
                    if gn == self.active_name {
                        let before = self.glyph.clone();
                        if fix_finding(&mut self.glyph, code, contour) {
                            self.record_edit(before);
                        }
                    }
                } else {
                    let before = self.glyph.clone();
                    if fix_finding(&mut self.glyph, code, contour) {
                        self.record_edit(before);
                    }
                }
                self.check.mark_dirty(&self.active_name);
                self.run_check_now();
            }

            if let Some(f) = jump_req {
                if f.glyph != self.active_name {
                    self.open_glyph(f.glyph.clone());
                }
                if let (Some(ci), Some(ni)) = (f.contour, f.node) {
                    if self.glyph.contours.get(ci).and_then(|c| c.nodes.get(ni)).is_some() {
                        self.selection = Some(Target { c: ci, n: ni, part: Part::Anchor });
                    }
                }
                if let Some(p) = f.pos {
                    let r = self.canvas_rect;
                    self.pan = Vec2::new(
                        r.width() * 0.5 - p.x as f32 * self.scale,
                        -r.height() * 0.5 + p.y as f32 * self.scale,
                    );
                }
            }

            ui.add_space(4.0);
            if ui
                .button(if en { "Fix all" } else { "Perbaiki semua" })
                .clicked()
            {
                let before = self.glyph.clone();
                let ig = self.document.check_ignore(&self.active_name);
                let (fixed, manual) = fix_all_glyph(&mut self.glyph, &ig);
                if fixed > 0 {
                    self.record_edit(before);
                }
                self.check.summary = if en {
                    format!("{fixed} fixes applied; {manual} require manual review")
                } else {
                    format!("{fixed} perbaikan diterapkan; {manual} perlu dicek manual")
                };
                self.check.mark_dirty(&self.active_name);
                self.run_check_now();
            }
        }

        if !self.check.summary.is_empty() {
            ui.add_space(4.0);
            ui.small(&self.check.summary);
        }
    }

    fn cleanup_dock_ui(&mut self, ui: &mut egui::Ui) {
        let en = text::english();
        let pro = self.stage.settings.pro;
        let has_components = !self.glyph.components.is_empty();

        if ui
            .button(if en { "Auto clean up" } else { "Rapikan otomatis" })
            .clicked()
        {
            let before = self.glyph.clone();
            let rep = auto_cleanup(&mut self.glyph, None);
            if self.glyph != before {
                self.record_edit(before);
            }
            let comp_note = if rep.skipped_components > 0 {
                if en {
                    " (components skipped, decompose first)"
                } else {
                    " (komponen dilewati, uraikan dulu)"
                }
            } else {
                ""
            };
            self.check.summary = if en {
                format!(
                    "Overlap: {}, Winding: {}, Extrema: {}, Points: {}, Rounded: {}{comp_note}",
                    rep.overlap_removed,
                    rep.winding_fixed,
                    rep.extrema_added,
                    rep.points_removed,
                    rep.rounded
                )
            } else {
                format!(
                    "Tumpang tindih: {}, Arah: {}, Ekstrem: {}, Titik: {}, Bulat: {}{comp_note}",
                    rep.overlap_removed,
                    rep.winding_fixed,
                    rep.extrema_added,
                    rep.points_removed,
                    rep.rounded
                )
            };
        }

        ui.horizontal_wrapped(|ui| {
            if ui
                .button(if en { "Remove overlap" } else { "Hapus tumpang tindih" })
                .clicked()
            {
                let before = self.glyph.clone();
                if self.glyph.contours.iter().all(|c| c.closed) {
                    if let Ok(res) = remove_overlap(&self.glyph.contours) {
                        if !res.is_empty() {
                            self.glyph.contours = res;
                            self.record_edit(before);
                        }
                    }
                }
            }
            if ui
                .button(if en { "Fix direction" } else { "Perbaiki arah" })
                .clicked()
            {
                let before = self.glyph.clone();
                normalize_winding(&mut self.glyph.contours);
                self.record_edit(before);
            }
            if ui
                .button(if en { "Add extrema" } else { "Tambah titik ekstrem" })
                .clicked()
            {
                let before = self.glyph.clone();
                add_extrema(&mut self.glyph, None);
                self.record_edit(before);
            }
            if ui
                .button(if en { "Round coordinates" } else { "Bulatkan koordinat" })
                .clicked()
            {
                let before = self.glyph.clone();
                round_coords(&mut self.glyph, None);
                self.record_edit(before);
            }
            if ui
                .button(if en { "Remove redundant" } else { "Hapus titik berlebih" })
                .clicked()
            {
                let before = self.glyph.clone();
                remove_redundant_points(&mut self.glyph, None);
                self.record_edit(before);
            }
        });

        // Boolean operations for 2+ contours.
        let can_bool = self.glyph.contours.len() >= 2 && self.glyph.contours.iter().all(|c| c.closed);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(can_bool, egui::Button::new(if en { "Union" } else { "Gabung" }))
                .clicked()
            {
                self.run_bool_op(BoolOp::Union);
            }
            if ui
                .add_enabled(can_bool, egui::Button::new(if en { "Subtract" } else { "Potong" }))
                .clicked()
            {
                self.run_bool_op(BoolOp::Difference);
            }
            if pro {
                if ui
                    .add_enabled(can_bool, egui::Button::new(if en { "Intersect" } else { "Irisan" }))
                    .clicked()
                {
                    self.run_bool_op(BoolOp::Intersection);
                }
            }
        });

        // Simplify with tolerance slider and preview before Apply.
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(if en { "Simplify" } else { "Sederhanakan" });
            let sl = ui.add(egui::Slider::new(&mut self.check.simplify_tol, 0.5..=10.0));
            if sl.changed() {
                let mut preview = self.glyph.clone();
                simplify_glyph(&mut preview, None, self.check.simplify_tol);
                self.check.simplify_preview = Some(preview);
            }
            if ui.button(if en { "Apply" } else { "Terapkan" }).clicked() {
                let before = self.glyph.clone();
                simplify_glyph(&mut self.glyph, None, self.check.simplify_tol);
                self.check.simplify_preview = None;
                self.record_edit(before);
            }
        });

        if pro {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(if en { "Balance handles" } else { "Seimbangkan gagang" })
                    .clicked()
                {
                    let before = self.glyph.clone();
                    balance_handles(&mut self.glyph, None);
                    self.record_edit(before);
                }
                if ui
                    .button(if en { "Harmonize" } else { "Harmonisasi" })
                    .clicked()
                {
                    let before = self.glyph.clone();
                    harmonize_glyph(&mut self.glyph, None);
                    self.record_edit(before);
                }
            });
            ui.horizontal(|ui| {
                ui.label(if en { "Tension" } else { "Ketegangan" });
                ui.add(egui::Slider::new(&mut self.check.tension_pct, 0.0..=100.0).suffix("%"));
                if ui.button(if en { "Apply" } else { "Terapkan" }).clicked() {
                    if let Some(t) = self.selection {
                        let before = self.glyph.clone();
                        if set_segment_tension(&mut self.glyph, t.c, t.n, self.check.tension_pct) {
                            self.record_edit(before);
                        }
                    }
                }
            });
        }

        if has_components {
            ui.small(if en {
                "Components are skipped; decompose first if needed."
            } else {
                "Komponen dilewati, uraikan dulu bila perlu."
            });
        }
        if !self.check.summary.is_empty() {
            ui.add_space(4.0);
            ui.small(&self.check.summary);
        }
    }

    fn run_bool_op(&mut self, op: BoolOp) {
        if self.glyph.contours.len() < 2 {
            return;
        }
        let before = self.glyph.clone();
        let last = self.glyph.contours.len() - 1;
        let a = &self.glyph.contours[..last];
        let b = &self.glyph.contours[last..];
        if let Ok(res) = boolean_op(a, b, op) {
            self.glyph.contours = res;
            self.reset_selection();
            self.record_edit(before);
        }
    }

    pub fn draw_check_markers(&self, paint: &egui::Painter, rect: Rect) {
        if !self.check.markers_visible {
            return;
        }
        let Some(list) = self.check.cache.get(&self.active_name) else {
            return;
        };
        for f in list {
            if f.ignored {
                continue;
            }
            if let Some(pos) = f.pos {
                let sp = self.screen(pos, rect);
                let col = match f.severity {
                    Severity::Error => Color32::from_rgb(220, 60, 60),
                    Severity::Warning => Color32::from_rgb(225, 165, 35),
                };
                paint.circle_stroke(sp, 8.0, Stroke::new(2.0, col));
            }
        }
    }

    pub fn draw_thickness_overlay(&self, paint: &egui::Painter, rect: Rect, ctx: &egui::Context) {
        if !self.check.thickness_map || !self.stage.settings.pro {
            return;
        }
        let Some(ref_w) = self.active_stem_ref() else {
            return;
        };
        let samples = stem_thickness_map(&self.glyph, ref_w);
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        for s in samples {
            let a = self.screen(s.p0, rect);
            let b = self.screen(s.p1, rect);
            let col = match s.band {
                StemBand::Neutral => Color32::from_rgba_unmultiplied(120, 128, 140, 160),
                StemBand::Thick => Color32::from_rgba_unmultiplied(235, 120, 32, 220),
                StemBand::Thin => Color32::from_rgba_unmultiplied(45, 130, 225, 220),
            };
            paint.line_segment([a, b], Stroke::new(4.0, col));
            if let Some(ptr) = pointer {
                if ptr.y >= a.y - 6.0 && ptr.y <= a.y + 6.0 && ptr.x >= a.x.min(b.x) && ptr.x <= a.x.max(b.x) {
                    paint.text(
                        ptr + Vec2::new(10.0, -10.0),
                        egui::Align2::LEFT_BOTTOM,
                        format!("{:.0} ({:.0}%)", s.width, ((s.width - ref_w) / ref_w) * 100.0),
                        egui::FontId::monospace(11.0),
                        col,
                    );
                }
            }
        }
    }

    pub fn draw_eraser_trail(&self, paint: &egui::Painter, rect: Rect) {
        if let Some(preview) = &self.check.simplify_preview {
            render::outline(
                paint,
                preview,
                |p| self.screen(p, rect),
                Color32::from_rgba_unmultiplied(40, 120, 210, 140),
                1.5,
            );
        }
        if self.tool != Tool::Eraser || self.check.eraser_trail.is_empty() {
            return;
        }
        let col = Color32::from_rgba_unmultiplied(220, 50, 50, 140);
        let stroke_w = (self.check.eraser_width as f32 * self.scale).max(4.0);
        let pts: Vec<Pos2> = self
            .check
            .eraser_trail
            .iter()
            .map(|&p| self.screen(p, rect))
            .collect();
        if pts.len() == 1 {
            paint.circle_filled(pts[0], stroke_w * 0.5, col);
        } else {
            for win in pts.windows(2) {
                paint.line_segment([win[0], win[1]], Stroke::new(stroke_w, col));
            }
        }
    }

    pub fn apply_eraser_trail(&mut self) {
        let trail = std::mem::take(&mut self.check.eraser_trail);
        if trail.is_empty() || self.glyph.contours.is_empty() {
            return;
        }
        if !self.glyph.contours.iter().all(|c| c.closed) {
            return;
        }
        let Some(capsule) = eraser_capsule(&trail, self.check.eraser_width) else {
            return;
        };
        if let Ok(res) = boolean_op(&self.glyph.contours, &[capsule], BoolOp::Difference) {
            if res != self.glyph.contours {
                let before = self.glyph.clone();
                self.glyph.contours = res;
                self.reset_selection();
                self.record_edit(before);
            }
        }
    }
}
