use super::*;
use font_editor_core::{
    auto_space_bearings, flatten_glyph_segments, kern_to_gap, KerningModel,
    KERN1_PREFIX,
};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SpacingTool {
    Select,
    Kern,
    Hand,
    Zoom,
}

#[derive(Clone, Debug)]
pub enum SpacingAction {
    GlyphEdit { name: String, before: Glyph, after: Glyph },
    KerningEdit { before: KerningModel, after: KerningModel },
    Batch { glyphs: Vec<(String, Glyph, Glyph)>, kerning: Option<(KerningModel, KerningModel)> },
}

#[derive(Clone, Debug)]
pub enum SpacingDrag {
    Left { name: String, before: Glyph, start_x: f32, start_left: f64 },
    Right { name: String, before: Glyph, start_x: f32, start_right: f64 },
    Kern { left: String, right: String, before: KerningModel, start_x: f32, start_val: i32 },
    Pan { start_x: f32, start_pan: f32 },
}

pub const SAMPLE_TEXT: &str = "The quick brown fox jumps over the lazy dog.";

/// Smallest drawn size of the Preview strip, in pixels.
pub const PREVIEW_MIN_PX: f32 = 16.0;

/// Pixel size at which `total_units` font units fit `avail` pixels.
/// Never larger than `base`, never smaller than `PREVIEW_MIN_PX`.
pub fn preview_fit_px(base: f32, total_units: f32, upm: f32, avail: f32) -> f32 {
    if total_units <= 0.0 {
        return base;
    }
    let fit = avail * upm.max(1.0) / total_units;
    base.min(fit).max(PREVIEW_MIN_PX).min(base)
}

pub struct SpacingState {
    pub text: String,
    pub custom_text: String,
    pub preview_same: bool,
    pub size: f32,
    pub show_numbers: bool,
    pub kerning_enabled: bool,
    pub tool: SpacingTool,
    pub selected_index: Option<usize>,
    pub selected_pair: Option<usize>,
    pub pan_x: f32,
    pub pair_search: String,
    pub pair_sort_abs: bool,
    pub auto_scope: usize,
    pub tightness: f64,
    pub depth_ratio: f64,
    pub ref_lower: String,
    pub ref_upper: String,
    pub kern_scope: usize,
    pub kern_target: f64,
    pub kern_ignore_below: i32,
    pub new_group_name: String,
    pub group_glyph: String,
    pub pending_move: Option<(String, String, String)>,
    pub kern_model: KerningModel,
    pub kern_dirty: bool,
    pub past: Vec<SpacingAction>,
    pub future: Vec<SpacingAction>,
    pub preview_cache: BTreeMap<String, (u64, Vec<(Point, Point)>)>,
    pub drag: Option<SpacingDrag>,
    pub last_summary: String,
    pub typed_in_preview: bool,
}

impl Default for SpacingState {
    fn default() -> Self {
        Self {
            text: SAMPLE_TEXT.into(),
            custom_text: SAMPLE_TEXT.into(),
            preview_same: true,
            size: 160.0,
            show_numbers: true,
            kerning_enabled: true,
            tool: SpacingTool::Select,
            selected_index: Some(0),
            selected_pair: Some(0),
            pan_x: 0.0,
            pair_search: String::new(),
            pair_sort_abs: false,
            auto_scope: 1,
            tightness: 0.0,
            depth_ratio: 0.15,
            ref_lower: "n".into(),
            ref_upper: "H".into(),
            kern_scope: 1,
            kern_target: 80.0,
            kern_ignore_below: 5,
            new_group_name: format!("{KERN1_PREFIX}A"),
            group_glyph: String::new(),
            pending_move: None,
            kern_model: KerningModel::default(),
            kern_dirty: false,
            past: Vec::new(),
            future: Vec::new(),
            preview_cache: BTreeMap::new(),
            drag: None,
            last_summary: String::new(),
            typed_in_preview: false,
        }
    }
}

pub(crate) fn glyph_fingerprint(g: &Glyph) -> u64 {
    let mut h = DefaultHasher::new();
    g.width.to_bits().hash(&mut h);
    g.contours.len().hash(&mut h);
    for c in &g.contours {
        c.closed.hash(&mut h);
        c.nodes.len().hash(&mut h);
        for n in &c.nodes {
            n.p.x.to_bits().hash(&mut h);
            n.p.y.to_bits().hash(&mut h);
            n.incoming.map(|p| (p.x.to_bits(), p.y.to_bits())).hash(&mut h);
            n.outgoing.map(|p| (p.x.to_bits(), p.y.to_bits())).hash(&mut h);
        }
    }
    g.components.len().hash(&mut h);
    h.finish()
}

impl EditorApp {
    pub fn sync_kerning_from_doc(&mut self) {
        self.spacing.kern_model = self.document.kerning_model();
        self.spacing.kern_dirty = false;
    }

    pub fn push_kerning_to_doc(&mut self) {
        if let Err(e) = self.document.apply_kerning_model(&self.spacing.kern_model) {
            self.fail(e);
        } else {
            self.spacing.kern_dirty = true;
            self.stage.metadata_dirty = true;
        }
    }

    pub fn cached_segments(&mut self, name: &str, glyph: &Glyph) -> Vec<(Point, Point)> {
        let fp = glyph_fingerprint(glyph);
        if let Some((old_fp, segs)) = self.spacing.preview_cache.get(name) {
            if *old_fp == fp {
                return segs.clone();
            }
        }
        let segs = flatten_glyph_segments(glyph, 0.8);
        self.spacing.preview_cache.insert(name.to_string(), (fp, segs.clone()));
        segs
    }

    pub fn record_spacing_glyph_edit(&mut self, name: &str, before: Glyph, after: Glyph) {
        if before == after {
            return;
        }
        self.spacing.past.push(SpacingAction::GlyphEdit {
            name: name.to_string(),
            before,
            after,
        });
        if self.spacing.past.len() > 256 {
            self.spacing.past.remove(0);
        }
        self.spacing.future.clear();
    }

    pub fn record_spacing_kern_edit(&mut self, before: KerningModel, after: KerningModel) {
        if before == after {
            return;
        }
        self.spacing.past.push(SpacingAction::KerningEdit { before, after });
        if self.spacing.past.len() > 256 {
            self.spacing.past.remove(0);
        }
        self.spacing.future.clear();
        self.push_kerning_to_doc();
    }

    pub fn set_named_glyph_model(&mut self, name: &str, model: Glyph) {
        if name == self.active_name {
            self.glyph = model.clone();
        } else if let Some(b) = self.buffers.get_mut(name) {
            b.glyph = model.clone();
        }
        let _ = self.document.set_model(name, &model);
    }

    pub fn get_named_glyph_model(&self, name: &str) -> Option<Glyph> {
        if name == self.active_name {
            Some(self.glyph.clone())
        } else if let Some(b) = self.buffers.get(name) {
            Some(b.glyph.clone())
        } else {
            self.document.model(name).ok()
        }
    }

    pub fn undo_spacing(&mut self) -> bool {
        let Some(action) = self.spacing.past.pop() else {
            return false;
        };
        match &action {
            SpacingAction::GlyphEdit { name, before, .. } => {
                self.set_named_glyph_model(name, before.clone());
            }
            SpacingAction::KerningEdit { before, .. } => {
                self.spacing.kern_model = before.clone();
                self.push_kerning_to_doc();
            }
            SpacingAction::Batch { glyphs, kerning } => {
                for (name, before, _) in glyphs {
                    self.set_named_glyph_model(name, before.clone());
                }
                if let Some((before, _)) = kerning {
                    self.spacing.kern_model = before.clone();
                    self.push_kerning_to_doc();
                }
            }
        }
        self.spacing.future.push(action);
        true
    }

    pub fn redo_spacing(&mut self) -> bool {
        let Some(action) = self.spacing.future.pop() else {
            return false;
        };
        match &action {
            SpacingAction::GlyphEdit { name, after, .. } => {
                self.set_named_glyph_model(name, after.clone());
            }
            SpacingAction::KerningEdit { after, .. } => {
                self.spacing.kern_model = after.clone();
                self.push_kerning_to_doc();
            }
            SpacingAction::Batch { glyphs, kerning } => {
                for (name, _, after) in glyphs {
                    self.set_named_glyph_model(name, after.clone());
                }
                if let Some((_, after)) = kerning {
                    self.spacing.kern_model = after.clone();
                    self.push_kerning_to_doc();
                }
            }
        }
        self.spacing.past.push(action);
        true
    }

    pub fn edit_row_glyphs(&self) -> Vec<(char, Option<String>)> {
        self.spacing
            .text
            .chars()
            .map(|ch| (ch, self.document.find_char(ch)))
            .collect()
    }

    pub fn selected_spacing_glyph(&self) -> Option<String> {
        let items = self.edit_row_glyphs();
        let idx = self.spacing.selected_index.unwrap_or(0);
        items.get(idx).and_then(|(_, n)| n.clone())
    }

    pub fn selected_pair_names(&self) -> Option<(String, String)> {
        let items = self.edit_row_glyphs();
        let idx = self.spacing.selected_pair?;
        let l = items.get(idx)?.1.clone()?;
        let r = items.get(idx + 1)?.1.clone()?;
        Some((l, r))
    }

    pub fn apply_pair_delta(&mut self, delta: i32) {
        let Some((l, r)) = self.selected_pair_names() else { return; };
        let upm = self.document.upm();
        let before = self.spacing.kern_model.clone();
        let cur = before.resolve(&l, &r).value;
        let next = (cur + delta).clamp(-upm, upm);
        if let Err(e) = self.spacing.kern_model.set_effective(&l, &r, next, upm) {
            self.fail(e);
            return;
        }
        let after = self.spacing.kern_model.clone();
        self.record_spacing_kern_edit(before, after);
    }

    pub fn run_auto_space(&mut self) {
        let upm = self.document.upm() as f64;
        let _ = upm;
        let xh = self.document.font.font_info.x_height.map(f64::from).unwrap_or(500.0);
        let ch = self.document.font.font_info.cap_height.map(f64::from).unwrap_or(700.0);
        let allow_neg = self.stage.settings.pro;
        let ratio = if self.stage.settings.pro { self.spacing.depth_ratio } else { 0.15 };
        let tightness = self.spacing.tightness;
        let ref_l_name = self.spacing.ref_lower.clone();
        let ref_u_name = self.spacing.ref_upper.clone();
        let ref_l = self.get_named_glyph_model(&ref_l_name).filter(|g| g.bounds().is_some());
        let ref_u = self.get_named_glyph_model(&ref_u_name).filter(|g| g.bounds().is_some());

        let targets: Vec<String> = match self.spacing.auto_scope {
            0 => self.selected_spacing_glyph().into_iter().collect(),
            1 => self.document.names().into_iter().filter(|n| self.document.char_of(n).is_some_and(|c| c.is_ascii_lowercase())).collect(),
            2 => self.document.names().into_iter().filter(|n| self.document.char_of(n).is_some_and(|c| c.is_ascii_uppercase() || c.is_ascii_digit())).collect(),
            _ => self.document.names(),
        };

        let mut changes = Vec::new();
        let mut skipped = 0usize;
        for name in targets {
            let Some(before) = self.get_named_glyph_model(&name) else { skipped += 1; continue; };
            let c = self.document.char_of(&name);
            let (ref_opt, height) = if c.is_some_and(|ch| ch.is_ascii_lowercase()) {
                (ref_l.as_ref(), xh)
            } else if c.is_some_and(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit()) {
                (ref_u.as_ref(), ch)
            } else {
                skipped += 1;
                continue;
            };
            let Some(ref_g) = ref_opt else { skipped += 1; continue; };
            let Some((nl, nr)) = auto_space_bearings(&before, ref_g, 0.0, height, ratio, tightness, allow_neg) else {
                skipped += 1;
                continue;
            };
            let mut after = before.clone();
            after.set_left(nl);
            after.set_right(nr);
            if after != before {
                self.set_named_glyph_model(&name, after.clone());
                changes.push((name, before, after));
            }
        }
        let changed = changes.len();
        if !changes.is_empty() {
            self.spacing.past.push(SpacingAction::Batch { glyphs: changes, kerning: None });
            self.spacing.future.clear();
        }
        self.spacing.last_summary = text::get("AUTO_SUMMARY")
            .replace("{c}", &changed.to_string())
            .replace("{s}", &skipped.to_string());
        self.notify(self.spacing.last_summary.clone());
    }

    pub fn run_kern_to_distance(&mut self) {
        let upm = self.document.upm();
        let ignore = if self.stage.settings.pro { self.spacing.kern_ignore_below } else { 0 };
        let target = self.spacing.kern_target;
        let pairs: Vec<(String, String)> = match self.spacing.kern_scope {
            0 => self.selected_pair_names().into_iter().collect(),
            1 => {
                let items = self.edit_row_glyphs();
                items.windows(2).filter_map(|w| Some((w[0].1.clone()?, w[1].1.clone()?))).collect()
            }
            _ => self.spacing.kern_model.pairs.keys().cloned().collect(),
        };
        let before = self.spacing.kern_model.clone();
        let mut changed = 0usize;
        let mut skipped = 0usize;
        for (l, r) in pairs {
            if KerningModel::is_kern_group(&l) || KerningModel::is_kern_group(&r) {
                skipped += 1;
                continue;
            }
            let (Some(lg), Some(rg)) = (self.get_named_glyph_model(&l), self.get_named_glyph_model(&r)) else {
                skipped += 1;
                continue;
            };
            let cur = self.spacing.kern_model.resolve(&l, &r).value;
            if let Some(next) = kern_to_gap(&lg, &rg, cur, target, ignore, upm) {
                if next != cur {
                    if self.spacing.kern_model.set_effective(&l, &r, next, upm).is_ok() {
                        changed += 1;
                    }
                }
            } else {
                skipped += 1;
            }
        }
        let after = self.spacing.kern_model.clone();
        if changed > 0 {
            self.record_spacing_kern_edit(before, after);
        }
        self.spacing.last_summary = text::get("KERN_SUMMARY")
            .replace("{c}", &changed.to_string())
            .replace("{s}", &skipped.to_string());
        self.notify(self.spacing.last_summary.clone());
    }

    pub fn draw_preview_strip(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        ui.allocate_rect(rect, Sense::hover());
        let p = ui.painter().with_clip_rect(rect);
        let muted = ui.visuals().weak_text_color();
        let label_text = text::get("PREVIEW_STRIP_LABEL");
        let label_galley = ui.painter().layout_no_wrap(label_text.to_string(), egui::FontId::proportional(11.0), muted);
        let label_pos = Pos2::new(rect.left() + 6.0, rect.top() + 2.0);
        let label_rect = Rect::from_min_size(label_pos, label_galley.size());
        p.galley(label_pos, label_galley, muted);
        let label_resp = ui
            .interact(label_rect.expand(4.0), ui.scope_id().with("preview-strip-label"), Sense::hover())
            .on_hover_text(text::get("PREVIEW_STRIP_HELP"));
        label_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label_text));

        let text_str = if self.spacing.preview_same { self.spacing.text.clone() } else { self.spacing.custom_text.clone() };
        let upm = self.document.upm() as f32;
        let base_px = (rect.height() * 0.62).clamp(24.0, 96.0);
        let chars: Vec<char> = text_str.chars().collect();
        // Total advance in font units with the same rules as the drawing loop below.
        let mut total_units = 0.0f32;
        let fill_mode = self.fill;
        // One lookup per distinct character (name, base advance, has_shape, outline segments, resolved glyph), not per position.
        type Seen = (Option<String>, f32, bool, Vec<(Point, Point)>, Option<Glyph>);
        let mut seen: std::collections::HashMap<char, Seen> = std::collections::HashMap::new();
        for &ch in &chars {
            if seen.contains_key(&ch) {
                continue;
            }
            let mut entry: Seen = (None, upm * 0.5, false, Vec::new(), None);
            if let Some(name) = self.document.find_char(ch) {
                if let Some(g) = self.get_named_glyph_model(&name) {
                    let has_shape = g.node_count() > 0 || !g.components.is_empty();
                    let adv = if has_shape || ch == ' ' { g.width as f32 } else { upm * 0.5 };
                    let (segs, resolved_opt) = if has_shape {
                        let resolved = self.resolved_model(&name).unwrap_or_else(|| g.clone());
                        if fill_mode {
                            (Vec::new(), Some(resolved))
                        } else {
                            (self.cached_segments(&name, &resolved), None)
                        }
                    } else {
                        (Vec::new(), None)
                    };
                    entry = (Some(name), adv, has_shape, segs, resolved_opt);
                }
            }
            seen.insert(ch, entry);
        }
        // Advance of each position with the same rules for measuring and drawing.
        let mut advances: Vec<f32> = Vec::with_capacity(chars.len());
        for (i, ch) in chars.iter().enumerate() {
            let (name, base, ..) = &seen[ch];
            let mut adv = *base;
            if let (Some(name), true, Some(next_ch)) = (name, self.spacing.kerning_enabled, chars.get(i + 1)) {
                if let Some((Some(next_name), ..)) = seen.get(next_ch) {
                    adv += self.spacing.kern_model.resolve(name, next_name).value as f32;
                }
            }
            total_units += adv;
            advances.push(adv);
        }
        let px_size = preview_fit_px(base_px, total_units, upm, rect.width() - 24.0);
        let scale = px_size / upm.max(1.0);
        let baseline_y = rect.bottom() - rect.height() * 0.24;
        let fallback_font = egui::FontId::proportional((px_size * 0.95).clamp(16.0, 92.0));
        let fallback_y = baseline_y + px_size * 0.18;
        let mut x = rect.left() + 14.0;
        let ink = ui.visuals().text_color();
        let mut clicked: Option<char> = None;
        let pointer_in_strip = ui.input(|i| i.pointer.hover_pos().or(i.pointer.latest_pos())).is_some_and(|pt| rect.contains(pt));
        for (i, &ch) in chars.iter().enumerate() {
            if x > rect.right() - 10.0 {
                break;
            }
            let (name, _, has_shape, segs, resolved_opt) = &seen[&ch];
            let x_start = x;
            let step = if name.is_some() { advances[i] * scale } else { upm * 0.5 * scale };
            let kind = match (name.is_some(), *has_shape) {
                (true, true) => "PREVIEW_CHAR_DRAWN",
                (true, false) => "PREVIEW_CHAR_EMPTY",
                (false, _) => "PREVIEW_CHAR_MISSING",
            };
            if preview_char_is_clickable(ch, name.is_some()) && step > 1.0 {
                let cell = Rect::from_min_max(Pos2::new(x_start, rect.top() + 14.0), Pos2::new((x_start + step).min(rect.right()), rect.bottom()));
                // Letters get a widget only while the pointer is over the strip (a mouse always
                // arrives first), which keeps a 200-letter preview cheap during canvas edits.
                if pointer_in_strip {
                    let resp = ui
                        .interact(cell, ui.scope_id().with(("preview-char", i)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(text::get(kind).replace("{c}", &ch.to_string()));
                    if resp.clicked() {
                        clicked = Some(ch);
                    }
                }
            }
            if name.is_some() {
                if *has_shape {
                    if fill_mode {
                        if let Some(resolved) = resolved_opt {
                            render::glyph_shape(
                                &p,
                                resolved,
                                |pt| Pos2::new(x + pt.x as f32 * scale, baseline_y - pt.y as f32 * scale),
                                ink,
                                1.5,
                                true,
                            );
                        }
                    } else {
                        for (a, b) in segs {
                            p.line_segment(
                                [Pos2::new(x + a.x as f32 * scale, baseline_y - a.y as f32 * scale), Pos2::new(x + b.x as f32 * scale, baseline_y - b.y as f32 * scale)],
                                Stroke::new(1.5, ink),
                            );
                        }
                    }
                } else if !ch.is_whitespace() {
                    let w = upm * 0.5 * scale;
                    draw_preview_fallback(ui.ctx(), &p, ch, x, w, fallback_y, &fallback_font, muted);
                }
                x += advances[i] * scale;
                continue;
            }
            let w = upm * 0.5 * scale;
            if !ch.is_whitespace() {
                draw_preview_fallback(ui.ctx(), &p, ch, x, w, fallback_y, &fallback_font, muted);
            }
            x += w;
        }
        if let Some(ch) = clicked {
            self.open_char(ch);
        }
    }
}

/// A preview letter can be clicked to open (or add) its glyph: any visible letter, digit or
/// punctuation mark that exists in the font, or can sensibly be added to it.
fn preview_char_is_clickable(ch: char, in_font: bool) -> bool {
    !ch.is_whitespace() && !ch.is_control() && (in_font || ch.is_alphanumeric() || ch.is_ascii_punctuation())
}

fn draw_preview_fallback(
    ctx: &egui::Context,
    p: &egui::Painter,
    ch: char,
    x: f32,
    w: f32,
    fallback_y: f32,
    font_id: &egui::FontId,
    muted: Color32,
) {
    let shown = if ctx.fonts_mut(|f| f.has_glyph(font_id, ch)) { ch } else { '·' };
    p.text(Pos2::new(x + w * 0.5, fallback_y), egui::Align2::CENTER_BOTTOM, shown.to_string(), font_id.clone(), muted);
}

#[cfg(test)]
mod stage3_undo_tests {
    use super::*;

    #[test]
    fn t48_spacing_timeline_undo_is_chronological_and_persists_across_tabs() {
        let mut a = EditorApp::default();
        let o = a.document.find_char('o').unwrap();
        let n = a.document.find_char('n').unwrap();
        let av_a = a.document.find_char('A').unwrap();
        let av_v = a.document.find_char('V').unwrap();
        for name in [&o, &n, &av_a, &av_v] {
            let mut g = Glyph::default();
            g.contours.push(font_editor_core::rectangle((50.0, 0.0).into(), (450.0, 500.0).into()));
            a.set_named_glyph_model(name, g);
        }
        // 1) edit left of 'o'
        let before_o = a.get_named_glyph_model(&o).unwrap();
        let mut after_o = before_o.clone();
        after_o.set_left(80.0);
        a.set_named_glyph_model(&o, after_o.clone());
        a.record_spacing_glyph_edit(&o, before_o.clone(), after_o.clone());
        // 2) edit kerning A|V
        let before_k = a.spacing.kern_model.clone();
        a.spacing.kern_model.set_effective(&av_a, &av_v, -60, 1000).unwrap();
        let after_k = a.spacing.kern_model.clone();
        a.record_spacing_kern_edit(before_k.clone(), after_k);
        // 3) edit right of 'n'
        let before_n = a.get_named_glyph_model(&n).unwrap();
        let mut after_n = before_n.clone();
        after_n.set_right(90.0);
        a.set_named_glyph_model(&n, after_n.clone());
        a.record_spacing_glyph_edit(&n, before_n.clone(), after_n.clone());

        // Switch to Draw workspace and back to Spacing: timeline remains intact
        a.stage.tab = 0;
        a.stage.tab = 2;
        assert_eq!(a.spacing.past.len(), 3);

        // Undo 3 times in reverse chronological order
        assert!(a.undo_spacing());
        assert_eq!(a.get_named_glyph_model(&n).unwrap(), before_n);
        assert_eq!(a.spacing.kern_model.resolve(&av_a, &av_v).value, -60);

        assert!(a.undo_spacing());
        assert_eq!(a.spacing.kern_model.resolve(&av_a, &av_v).value, 0);
        assert_eq!(a.get_named_glyph_model(&o).unwrap(), after_o);

        assert!(a.undo_spacing());
        assert_eq!(a.get_named_glyph_model(&o).unwrap(), before_o);
        assert_eq!(a.spacing.past.len(), 0);
        assert_eq!(a.spacing.future.len(), 3);
    }

    #[test]
    fn t41_preview_200_chars_under_16ms() {
        let mut a = EditorApp::default();
        for (ch, left, right) in [
            ('H', 60.0, 540.0),
            ('O', 50.0, 550.0),
            ('n', 55.0, 460.0),
            ('o', 45.0, 470.0),
            ('A', 20.0, 580.0),
            ('V', 20.0, 580.0),
        ] {
            let name = a.document.ensure_char(ch);
            let mut g = Glyph::default();
            g.width = right + left;
            g.contours.push(font_editor_core::rectangle((left, 0.0).into(), (right, 680.0).into()));
            a.set_named_glyph_model(&name, g);
        }
        let ga = a.document.find_char('A').unwrap();
        let gv = a.document.find_char('V').unwrap();
        let go = a.document.find_char('O').unwrap();
        let gl = a.document.find_char('o').unwrap();
        a.spacing.kern_model.add_to_group("public.kern1.A", &ga, false).unwrap();
        a.spacing.kern_model.add_to_group("public.kern1.A", &go, false).unwrap();
        a.spacing.kern_model.add_to_group("public.kern2.V", &gv, false).unwrap();
        a.spacing.kern_model.add_to_group("public.kern2.V", &gl, false).unwrap();
        a.spacing.kern_model.pairs.insert(("public.kern1.A".into(), "public.kern2.V".into()), -80);

        let sample: String = "AVATAR HOHOHOH nonono ".chars().cycle().take(200).collect();
        assert_eq!(sample.chars().count(), 200);
        a.spacing.text = sample;
        a.spacing.preview_same = true;
        a.spacing.kerning_enabled = true;

        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1920.0, 140.0))),
            ..Default::default()
        };
        // Warm cache
        let mut warm = ctx.run_ui(raw_input.clone(), |ui| {
            a.draw_preview_strip(ui);
        });
        warm.textures_delta.clear();

        let mut times_ms = Vec::with_capacity(60);
        for step in 0..60 {
            // Mutate 'A' slightly each frame to simulate dragging a point while previewing 200 chars
            let mut g = a.get_named_glyph_model(&ga).unwrap();
            g.contours[0].nodes[0].p.x = 20.0 + (step % 5) as f64;
            a.set_named_glyph_model(&ga, g);

            let t0 = std::time::Instant::now();
            let mut out = ctx.run_ui(raw_input.clone(), |ui| {
                a.draw_preview_strip(ui);
            });
            let elapsed = t0.elapsed().as_secs_f64() * 1000.0;
            out.textures_delta.clear();
            times_ms.push(elapsed);
        }
        times_ms.sort_by(|x, y| x.partial_cmp(y).unwrap());
        let sum: f64 = times_ms.iter().sum();
        let mean = sum / times_ms.len() as f64;
        let p95 = times_ms[(times_ms.len() * 95 / 100).min(times_ms.len() - 1)];
        let max = *times_ms.last().unwrap();
        println!("T-41 benchmark (200 chars, live point drag, {} frames): mean={:.3}ms p95={:.3}ms max={:.3}ms", times_ms.len(), mean, p95, max);
        assert!(p95 <= 16.0, "T-41 p95 frame time exceeded 16ms: {p95:.3}ms");
    }

    fn collect_shapes_flat(
        shapes: &[egui::epaint::ClippedShape],
        texts: &mut Vec<(String, f32, Color32)>,
        rects: &mut usize,
        lines: &mut usize,
        meshes: &mut usize,
    ) {
        fn walk(
            s: &egui::epaint::Shape,
            texts: &mut Vec<(String, f32, Color32)>,
            rects: &mut usize,
            lines: &mut usize,
            meshes: &mut usize,
        ) {
            match s {
                egui::epaint::Shape::Text(t) => {
                    texts.push((t.galley.job.text.clone(), t.pos.x, t.override_text_color.unwrap_or(Color32::TRANSPARENT)));
                }
                egui::epaint::Shape::Rect(_) => *rects += 1,
                egui::epaint::Shape::LineSegment { .. } => *lines += 1,
                egui::epaint::Shape::Mesh(m) if !m.indices.is_empty() => *meshes += 1,
                egui::epaint::Shape::Vec(v) => {
                    for child in v {
                        walk(child, texts, rects, lines, meshes);
                    }
                }
                _ => {}
            }
        }
        for cs in shapes {
            walk(&cs.shape, texts, rects, lines, meshes);
        }
    }

    #[test]
    fn t164_preview_strip_fallback_labels_and_knife_icon() {
        assert_eq!(commands::command("knife").icon, egui_phosphor::regular::KNIFE);
        assert_eq!(text::in_language("PREVIEW_STRIP_LABEL", false), "Pratinjau");
        assert_eq!(text::in_language("PREVIEW_STRIP_LABEL", true), "Preview");
        assert_eq!(
            text::in_language("PREVIEW_STRIP_HELP", false),
            "Teks contoh dengan font yang sedang dibuat. Huruf abu-abu belum digambar."
        );
        assert_eq!(
            text::in_language("PREVIEW_STRIP_HELP", true),
            "Sample text in your font. Gray letters are not drawn yet."
        );
        for lang in [false, true] {
            for k in ["PREVIEW_STRIP_LABEL", "PREVIEW_STRIP_HELP"] {
                let s = text::in_language(k, lang).to_lowercase();
                assert!(!s.contains("opsional") && !s.contains("default"), "forbidden word in {k}: {s}");
            }
        }

        let mut a = EditorApp::default();
        let ga = a.document.ensure_char('a');
        let mut glyph_a = Glyph::default();
        glyph_a.width = 500.0;
        glyph_a.contours.push(font_editor_core::rectangle((50.0, 0.0).into(), (450.0, 500.0).into()));
        a.set_named_glyph_model(&ga, glyph_a);

        a.spacing.text = "ab \u{E000}".to_string();
        a.spacing.preview_same = true;

        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 120.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw_input.clone(), |ui| {
            a.draw_preview_strip(ui);
        });
        out.textures_delta.clear();

        let mut texts = Vec::new();
        let mut rects = 0;
        let mut lines = 0;
        let mut meshes = 0;
        collect_shapes_flat(&out.shapes, &mut texts, &mut rects, &mut lines, &mut meshes);
        assert_eq!(rects, 0, "no placeholder boxes should be drawn");
        assert!(meshes >= 1 || lines >= 4, "drawn glyph 'a' should emit filled mesh or contour line segments");
        assert!(texts.iter().any(|(t, _, _)| t == "Pratinjau" || t == "Preview"));
        assert!(!texts.iter().any(|(t, _, _)| t == "a"), "drawn 'a' must not emit fallback text");
        assert!(texts.iter().any(|(t, _, _)| t == "b"), "undrawn 'b' must emit gray fallback text");
        assert!(texts.iter().any(|(t, _, _)| t == "·"), "unsupported char must emit middot fallback");
        assert!(!texts.iter().any(|(t, _, _)| t == " "), "space must stay blank");

        // Verify 0.5 em advance for empty/missing glyphs:
        let b_x = texts.iter().find(|(t, _, _)| t == "b").unwrap().1;
        let dot_x = texts.iter().find(|(t, _, _)| t == "·").unwrap().1;
        assert!((dot_x - b_x) > 10.0, "empty glyph and space must advance horizontally");

        // Now draw 'b' and verify 'b' switches from fallback text to glyph geometry without reload
        let gb = a.document.ensure_char('b');
        let mut glyph_b = Glyph::default();
        glyph_b.width = 500.0;
        glyph_b.contours.push(font_editor_core::rectangle((50.0, 0.0).into(), (450.0, 680.0).into()));
        a.set_named_glyph_model(&gb, glyph_b);

        let mut out2 = ctx.run_ui(raw_input, |ui| {
            a.draw_preview_strip(ui);
        });
        out2.textures_delta.clear();
        let mut texts2 = Vec::new();
        let mut rects2 = 0;
        let mut lines2 = 0;
        let mut meshes2 = 0;
        collect_shapes_flat(&out2.shapes, &mut texts2, &mut rects2, &mut lines2, &mut meshes2);
        assert_eq!(rects2, 0);
        assert!(meshes2 > meshes || lines2 > lines, "drawing 'b' should add glyph geometry");
        assert!(!texts2.iter().any(|(t, _, _)| t == "b"), "'b' should no longer emit fallback text");
    }

    #[test]
    fn t165_measure_and_ruler_toolbar_icons_are_not_swapped() {
        // Ruler (guideline) uses the ruler; Measure (distance and angle) uses the dividers.
        assert_eq!(commands::command("ruler").icon, egui_phosphor::regular::RULER);
        assert_eq!(commands::command("measure").icon, egui_phosphor::regular::COMPASS_TOOL);
        assert_ne!(commands::command("ruler").icon, commands::command("measure").icon);
    }

    #[test]
    fn t166_preview_letter_hints_and_click_opens_glyph() {
        for lang in [false, true] {
            for k in ["PREVIEW_CHAR_DRAWN", "PREVIEW_CHAR_EMPTY", "PREVIEW_CHAR_MISSING"] {
                let s = text::in_language(k, lang);
                assert!(s.contains("{c}"), "{k} must name the letter");
                let low = s.to_lowercase();
                assert!(!low.contains("opsional") && !low.contains("default") && !low.contains("optional"), "forbidden word in {k}: {s}");
            }
        }
        assert!(preview_char_is_clickable('T', true));
        assert!(preview_char_is_clickable('Q', false));
        assert!(!preview_char_is_clickable(' ', true));
        assert!(!preview_char_is_clickable('\u{E000}', false));

        // Regression for the "empty box at T" report: a T whose only contour is a rectangle is a
        // drawn glyph, so it is drawn as an outline (4 lines, no gray fallback letter) and the
        // letters after it still follow its advance.
        let mut a = EditorApp::default();
        let gt = a.document.ensure_char('T');
        let mut glyph_t = Glyph::default();
        glyph_t.width = 500.0;
        glyph_t.contours.push(font_editor_core::rectangle((30.0, 40.0).into(), (470.0, 740.0).into()));
        a.set_named_glyph_model(&gt, glyph_t);
        a.spacing.text = "Th".to_string();
        a.spacing.preview_same = true;

        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 120.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw_input.clone(), |ui| {
            a.draw_preview_strip(ui);
        });
        out.textures_delta.clear();
        let (mut texts, mut rects, mut lines, mut meshes) = (Vec::new(), 0, 0, 0);
        collect_shapes_flat(&out.shapes, &mut texts, &mut rects, &mut lines, &mut meshes);
        assert!(meshes >= 1 || lines >= 4, "T must be drawn from its contour");
        assert!(!texts.iter().any(|(t, _, _)| t == "T"), "drawn T must not fall back to gray text");
        assert!(texts.iter().any(|(t, _, _)| t == "h"), "undrawn h stays gray fallback text");

        // Clicking the T cell opens glyph T.
        a.active_name = "a".to_string();
        let click_at = Pos2::new(14.0 + 20.0, 70.0);
        let ev = |pressed: bool| egui::Event::PointerButton {
            pos: click_at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        for events in [vec![egui::Event::PointerMoved(click_at)], vec![ev(true)], vec![ev(false)]] {
            let input = egui::RawInput { events, ..raw_input.clone() };
            let _ = ctx.run_ui(input, |ui| {
                a.draw_preview_strip(ui);
            });
        }
        assert_eq!(a.active_name, gt, "clicking T in the preview must open the T glyph");
    }

    fn count_meshes_and_lines(shapes: &[egui::epaint::ClippedShape]) -> (usize, usize) {
        let mut meshes = 0;
        let mut lines = 0;
        fn walk(s: &egui::epaint::Shape, meshes: &mut usize, lines: &mut usize) {
            match s {
                egui::epaint::Shape::Mesh(m) if !m.indices.is_empty() => *meshes += 1,
                egui::epaint::Shape::LineSegment { .. } => *lines += 1,
                egui::epaint::Shape::Vec(v) => {
                    for child in v {
                        walk(child, meshes, lines);
                    }
                }
                _ => {}
            }
        }
        for cs in shapes {
            walk(&cs.shape, &mut meshes, &mut lines);
        }
        (meshes, lines)
    }

    #[test]
    fn t4_t5_preview_strip_follows_fill_toggle() {
        let mut a = EditorApp::default();
        let ga = a.document.ensure_char('H');
        let mut glyph_h = Glyph::default();
        glyph_h.width = 500.0;
        glyph_h.contours.push(font_editor_core::rectangle((50.0, 0.0).into(), (450.0, 680.0).into()));
        a.set_named_glyph_model(&ga, glyph_h);
        a.spacing.text = "H".to_string();
        a.spacing.preview_same = true;

        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 120.0))),
            ..Default::default()
        };

        // T4: fill = true -> non-empty filled Mesh, no outline LineSegments
        a.fill = true;
        let mut out_fill = ctx.run_ui(raw_input.clone(), |ui| {
            a.draw_preview_strip(ui);
        });
        out_fill.textures_delta.clear();
        let (fill_meshes, fill_lines) = count_meshes_and_lines(&out_fill.shapes);
        assert!(fill_meshes >= 1, "T4: fill=true must emit a filled Mesh");
        assert_eq!(fill_lines, 0, "T4: closed glyph with fill=true must not emit outline line segments");

        // T5: fill = false -> outline LineSegments, no filled Mesh
        a.fill = false;
        let mut out_outline = ctx.run_ui(raw_input, |ui| {
            a.draw_preview_strip(ui);
        });
        out_outline.textures_delta.clear();
        let (outline_meshes, outline_lines) = count_meshes_and_lines(&out_outline.shapes);
        assert_eq!(outline_meshes, 0, "T5: fill=false must not emit a filled Mesh");
        assert!(outline_lines >= 4, "T5: fill=false must emit outline line segments");
    }
}
