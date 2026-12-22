use super::*;
use egui_phosphor::regular as ico;
use kurbo::ParamCurve;
use font_editor_io::font_import::{
    default_ufo_destination, inspect_font_file, restricted_warning_text, summarize_font_file,
    import_font_to_ufo, CollectionEntry, FontImportResult, FontSummary, NotIncludedKind,
};
use font_editor_io::photo::{LetterKind, PhotoMetrics};
use font_editor_io::svg_import::{fit_svg_to_metrics, parse_svg_file, ParsedSvg};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

/// Extensions offered by the font file picker. WOFF/WOFF2 are not importable, so they are not offered.
pub const FONT_PICKER_EXTS: [&str; 4] = ["ttf", "otf", "ttc", "otc"];

pub enum FontImportMsg {
    Progress(usize, usize),
    Done(Result<FontImportResult, String>),
}

pub struct SvgImportState {
    pub open: bool,
    pub path: Option<PathBuf>,
    pub parsed: Option<ParsedSvg>,
    pub letter_kind: LetterKind,
    pub error: String,
}

impl Default for SvgImportState {
    fn default() -> Self {
        Self {
            open: false,
            path: None,
            parsed: None,
            letter_kind: LetterKind::Upper,
            error: String::new(),
        }
    }
}

pub struct FontOpenState {
    pub open: bool,
    pub source_path: Option<PathBuf>,
    pub collection: Vec<CollectionEntry>,
    pub selected_index: usize,
    pub summary: Option<FontSummary>,
    pub dest_dir_str: String,
    pub error: String,
    pub busy: bool,
    pub progress: (usize, usize),
    pub cancel_flag: Option<Arc<AtomicBool>>,
    pub rx: Option<mpsc::Receiver<FontImportMsg>>,
    pub last_not_included: Vec<NotIncludedKind>,
    pub show_not_included_popup: bool,
    pub show_excluded_banner: bool,
}

impl Default for FontOpenState {
    fn default() -> Self {
        Self {
            open: false,
            source_path: None,
            collection: Vec::new(),
            selected_index: 0,
            summary: None,
            dest_dir_str: String::new(),
            error: String::new(),
            busy: false,
            progress: (0, 0),
            cancel_flag: None,
            rx: None,
            last_not_included: Vec::new(),
            show_not_included_popup: false,
            show_excluded_banner: false,
        }
    }
}

pub struct ReadyFont {
    pub ufo: PathBuf,
    pub not_included: Vec<NotIncludedKind>,
}

#[derive(Default)]
pub struct ImportUiState {
    pub svg: SvgImportState,
    pub font: FontOpenState,
    pub ready_font: Option<ReadyFont>,
    pub kept_ufo: Option<String>,
    pub last_ready_kinds: Vec<NotIncludedKind>,
}

impl EditorApp {
    pub fn open_svg_import_dialog(&mut self) {
        if self.active_name.is_empty() || self.stage.overview {
            self.fail(text::get("NO_OPEN_GLYPH"));
            return;
        }
        let picked = rfd::FileDialog::new()
            .set_title(text::DIALOG_PICK_SVG())
            .add_filter("SVG", &["svg"])
            .pick_file();
        self.svg_file_picked(picked);
    }

    /// Result of the SVG file picker. Cancel (None) changes nothing; the import window opens only for a chosen file.
    pub fn svg_file_picked(&mut self, p: Option<PathBuf>) {
        let Some(p) = p else {
            return;
        };
        let first_ch = self
            .document
            .char_of(&self.active_name)
            .or_else(|| self.active_name.chars().next());
        self.import_ui.svg = SvgImportState {
            open: true,
            letter_kind: LetterKind::guess_from_char(first_ch),
            ..Default::default()
        };
        self.load_svg_from_path(p);
    }

    pub fn load_svg_from_path(&mut self, path: PathBuf) {
        let en = text::english();
        self.import_ui.svg.open = true;
        self.import_ui.svg.path = Some(path.clone());
        match parse_svg_file(&path, en) {
            Ok(parsed) => {
                self.import_ui.svg.parsed = Some(parsed);
                self.import_ui.svg.error.clear();
            }
            Err(e) => {
                self.import_ui.svg.parsed = None;
                self.import_ui.svg.error = e;
            }
        }
    }

    pub fn apply_svg_import(&mut self, append: bool) {
        let Some(parsed) = self.import_ui.svg.parsed.clone() else {
            return;
        };
        let m = self.document.metrics();
        let metrics = PhotoMetrics {
            descender: m[0],
            x_height: m[2],
            cap_height: m[3],
            ascender: m[4],
        };
        let imported = fit_svg_to_metrics(&parsed, self.import_ui.svg.letter_kind, metrics);
        self.edit(|g| {
            if append {
                let mut max_x = 0.0f64;
                for c in &g.contours {
                    for n in &c.nodes {
                        max_x = max_x.max(n.p.x);
                    }
                }
                let shift = if g.contours.is_empty() {
                    0.0
                } else {
                    max_x + 50.0
                };
                for mut c in imported.contours {
                    for n in &mut c.nodes {
                        n.p.x += shift;
                        if let Some(ref mut p) = n.incoming {
                            p.x += shift;
                        }
                        if let Some(ref mut p) = n.outgoing {
                            p.x += shift;
                        }
                    }
                    g.contours.push(c);
                }
            } else {
                g.contours = imported.contours;
                g.width = imported.width;
            }
        });
        self.fit = true;
        self.import_ui.svg.open = false;
        self.notify(text::get("SVG_IMPORT_DONE"));
    }

    pub fn open_font_file_dialog(&mut self) {
        if self.import_ui.font.busy {
            return;
        }
        let picked = rfd::FileDialog::new()
            .set_title(text::DIALOG_PICK_FONT())
            .add_filter("Font", &FONT_PICKER_EXTS)
            .pick_file();
        self.font_file_picked(picked);
    }

    /// Result of the font file picker. Cancel (None) changes nothing; a running import is never replaced.
    pub fn font_file_picked(&mut self, p: Option<PathBuf>) {
        let Some(p) = p else {
            return;
        };
        if self.import_ui.font.busy {
            return;
        }
        self.import_ui.font = FontOpenState {
            open: true,
            ..Default::default()
        };
        self.load_font_source(p);
    }

    pub fn load_font_source(&mut self, path: PathBuf) {
        let en = text::english();
        self.import_ui.font.open = true;
        self.import_ui.font.source_path = Some(path.clone());
        self.import_ui.font.collection.clear();
        self.import_ui.font.summary = None;
        self.import_ui.font.error.clear();
        self.import_ui.font.selected_index = 0;

        match inspect_font_file(&path, en) {
            Ok(entries) => {
                self.import_ui.font.collection = entries;
                self.refresh_font_summary();
            }
            Err(e) => {
                self.import_ui.font.error = e;
            }
        }
    }

    pub fn refresh_font_summary(&mut self) {
        let Some(path) = self.import_ui.font.source_path.clone() else {
            return;
        };
        let en = text::english();
        match summarize_font_file(&path, self.import_ui.font.selected_index, en) {
            Ok(sum) => {
                self.import_ui.font.dest_dir_str =
                    default_ufo_destination(&sum.family, &sum.style)
                        .to_string_lossy()
                        .into_owned();
                self.import_ui.font.summary = Some(sum);
                self.import_ui.font.error.clear();
            }
            Err(e) => {
                self.import_ui.font.summary = None;
                self.import_ui.font.error = e;
            }
        }
    }

    pub fn start_font_import(&mut self) {
        let Some(src) = self.import_ui.font.source_path.clone() else {
            return;
        };
        let dest = PathBuf::from(self.import_ui.font.dest_dir_str.trim());
        let en = text::english();
        if dest.exists() {
            self.import_ui.font.error = if en {
                "Destination folder already exists. Choose a different folder.".to_string()
            } else {
                "Folder tujuan sudah ada. Pilih folder lain.".to_string()
            };
            return;
        }
        let idx = self.import_ui.font.selected_index;
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_clone = cancel.clone();
        let (tx, rx) = mpsc::channel();
        self.import_ui.font.busy = true;
        self.import_ui.font.progress = (0, self.import_ui.font.summary.as_ref().map(|s| s.glyph_count).unwrap_or(0));
        self.import_ui.font.cancel_flag = Some(cancel);
        self.import_ui.font.rx = Some(rx);
        self.import_ui.font.error.clear();

        std::thread::spawn(move || {
            let res = import_font_to_ufo(&src, idx, &dest, en, Some(&cancel_clone), |done, total| {
                let _ = tx.send(FontImportMsg::Progress(done, total));
            });
            let _ = tx.send(FontImportMsg::Done(res));
        });
    }

    pub fn poll_import_background(&mut self, ctx: &egui::Context) {
        let mut finished: Option<Result<FontImportResult, String>> = None;
        if let Some(rx) = &self.import_ui.font.rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    FontImportMsg::Progress(d, t) => {
                        self.import_ui.font.progress = (d, t);
                    }
                    FontImportMsg::Done(res) => {
                        finished = Some(res);
                    }
                }
            }
        }
        if self.import_ui.font.busy {
            ctx.request_repaint();
        }
        if let Some(res) = finished {
            self.import_ui.font.busy = false;
            self.import_ui.font.rx = None;
            self.import_ui.font.cancel_flag = None;
            self.font_import_finished(res);
        }
    }

    /// Stores a finished import. The project is opened later by `apply_ready_font_import`.
    pub fn font_import_finished(&mut self, res: Result<FontImportResult, String>) {
        match res {
            Ok(ok) => {
                self.import_ui.font.open = false;
                self.import_ui.ready_font = Some(ReadyFont {
                    ufo: ok.ufo_path,
                    not_included: ok.not_included,
                });
            }
            Err(e) => {
                self.import_ui.font.error = e;
            }
        }
    }

    /// Opens a finished import through the normal confirmation path, once no other confirmation
    /// is open and the tour is not running. Called every frame.
    pub fn apply_ready_font_import(&mut self) {
        if self.import_ui.ready_font.is_none()
            || self.pending.is_some()
            || self.stage.tour_active
            || self.stage.next_path.is_some()
        {
            return;
        }
        let Some(ready) = self.import_ui.ready_font.take() else {
            return;
        };
        let ufo = ready.ufo.to_string_lossy().into_owned();
        self.import_ui.kept_ufo = Some(ufo.clone());
        self.import_ui.last_ready_kinds = ready.not_included;
        self.stage.next_path = Some(ufo);
        self.request(Pending::Open);
        if self.pending.is_none() {
            self.finish_font_open();
        }
    }

    /// After an Open that came from a font import: overview, banner and message only if the project really opened.
    pub fn finish_font_open(&mut self) {
        let Some(ufo) = self.import_ui.kept_ufo.take() else {
            return;
        };
        let kinds = std::mem::take(&mut self.import_ui.last_ready_kinds);
        if self.path == ufo {
            self.import_ui.font.show_excluded_banner = !kinds.is_empty();
            self.import_ui.font.last_not_included = kinds;
            self.stage.overview = true;
            self.notify(text::get("FONT_OPENED_PROJECT"));
        }
    }

    /// The user kept the current project: the imported project stays on disk and the message says where.
    pub fn font_import_kept(&mut self) {
        if let Some(ufo) = self.import_ui.kept_ufo.take() {
            self.import_ui.last_ready_kinds.clear();
            self.notify(text::get("FONT_IMPORT_KEPT").replace("{path}", &ufo));
        }
    }

    pub fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let paths: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        self.handle_dropped_paths(paths);
    }

    pub fn handle_dropped_paths(&mut self, paths: Vec<PathBuf>) {
        for p in paths {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            // With the Agent panel open, pictures become reference pictures.
            if self.agent.open && matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
                self.agent_attach_path(&p);
                continue;
            }
            if ext == "svg" {
                if self.active_name.is_empty() || self.stage.overview {
                    self.fail(text::get("NO_OPEN_GLYPH"));
                } else {
                    self.load_svg_from_path(p);
                }
                break;
            } else if matches!(ext.as_str(), "ttf" | "otf" | "ttc" | "otc" | "woff" | "woff2") {
                if self.path.is_empty() {
                    self.load_font_source(p);
                }
                break;
            }
        }
    }

    pub fn draw_import_dialogs(&mut self, ctx: &egui::Context) {
        self.draw_svg_import_dialog(ctx);
        self.draw_font_open_dialog(ctx);
        self.draw_not_included_popup(ctx);
    }

    fn draw_svg_import_dialog(&mut self, ctx: &egui::Context) {
        if !self.import_ui.svg.open {
            return;
        }
        let en = text::english();
        let mut close_clicked = false;
        let mut replace_clicked = false;
        let mut append_clicked = false;

        egui::Window::new(text::get("IMPORT_SVG_TITLE"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .title_bar(false)
            .show(ctx, |ui| {
                ui.set_width(540.0);
                if crate::preferences::dialog_header(ui, text::get("IMPORT_SVG_TITLE")) {
                    close_clicked = true;
                }
                ui.add_space(6.0);

                if !self.import_ui.svg.error.is_empty() {
                    ui.colored_label(Color32::from_rgb(200, 60, 60), &self.import_ui.svg.error);
                    ui.add_space(8.0);
                }

                if let Some(parsed) = self.import_ui.svg.parsed.clone() {
                    let m = self.document.metrics();
                    let metrics = PhotoMetrics {
                        descender: m[0],
                        x_height: m[2],
                        cap_height: m[3],
                        ascender: m[4],
                    };
                    let preview = fit_svg_to_metrics(&parsed, self.import_ui.svg.letter_kind, metrics);

                    // Preview box with metric lines
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(520.0, 200.0), egui::Sense::hover());
                    let painter = ui.painter_at(rect);
                    let bg = if self.dark { Color32::from_rgb(28, 30, 34) } else { Color32::from_rgb(248, 249, 251) };
                    painter.rect_filled(rect, 6.0, bg);

                    let scale = (rect.height() as f64 * 0.72) / (m[4] - m[0]).max(400.0);
                    let base_y = rect.bottom() as f64 - 28.0 + m[0] * scale;
                    let origin_x = rect.left() as f64 + 80.0;
                    let to_screen = |p: Point| Pos2::new((origin_x + p.x * scale) as f32, (base_y - p.y * scale) as f32);

                    for (y_val, col) in [
                        (0.0, Color32::from_rgba_unmultiplied(210, 70, 70, 140)),
                        (m[2], Color32::from_rgba_unmultiplied(120, 120, 140, 100)),
                        (m[3], Color32::from_rgba_unmultiplied(80, 130, 200, 120)),
                        (m[4], Color32::from_rgba_unmultiplied(120, 120, 140, 100)),
                    ] {
                        let sy = (base_y - y_val * scale) as f32;
                        painter.line_segment([Pos2::new(rect.left() + 8.0, sy), Pos2::new(rect.right() - 8.0, sy)], Stroke::new(1.0, col));
                    }

                    let stroke_col = if self.dark { Color32::from_rgb(230, 235, 242) } else { Color32::from_rgb(30, 35, 44) };
                    for c in &preview.contours {
                        let mut spts = Vec::new();
                        for si in 0..c.segments() {
                            if let Some(bez) = c.curve(si) {
                                for k in 0..16 {
                                    spts.push(to_screen(bez.eval(k as f64 / 16.0)));
                                }
                            }
                        }
                        if spts.len() >= 2 {
                            painter.add(egui::Shape::closed_line(spts, Stroke::new(1.8, stroke_col)));
                        }
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        ui.label(text::get("LETTER_KIND_LABEL"));
                        for (kind, key) in [
                            (LetterKind::Upper, "KIND_UPPER"),
                            (LetterKind::Lower, "KIND_LOWER"),
                            (LetterKind::Ascender, "KIND_ASCENDER"),
                            (LetterKind::Descender, "KIND_DESCENDER"),
                            (LetterKind::Digit, "KIND_DIGIT"),
                            (LetterKind::Punct, "KIND_PUNCT"),
                        ] {
                            if ui
                                .selectable_label(self.import_ui.svg.letter_kind == kind, text::get(key))
                                .clicked()
                            {
                                self.import_ui.svg.letter_kind = kind;
                            }
                        }
                    });

                    if !parsed.warnings.is_empty() {
                        ui.add_space(6.0);
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            for w in &parsed.warnings {
                                ui.horizontal(|ui| {
                                    ui.colored_label(Color32::from_rgb(210, 150, 30), ico::WARNING);
                                    ui.label(w.kind.label(w.count, en));
                                });
                            }
                        });
                    }
                }

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let has_parsed = self.import_ui.svg.parsed.is_some();
                    if ui.add_enabled(has_parsed, egui::Button::new(text::get("PHOTO_REPLACE"))).clicked() {
                        replace_clicked = true;
                    }
                    if ui.add_enabled(has_parsed, egui::Button::new(text::get("PHOTO_APPEND"))).clicked() {
                        append_clicked = true;
                    }
                    if ui.button(text::CANCEL()).clicked() {
                        close_clicked = true;
                    }
                });
            });

        if replace_clicked {
            self.apply_svg_import(false);
        } else if append_clicked {
            self.apply_svg_import(true);
        } else if close_clicked {
            self.import_ui.svg.open = false;
        }
    }

    fn draw_font_open_dialog(&mut self, ctx: &egui::Context) {
        if !self.import_ui.font.open {
            return;
        }
        let en = text::english();
        let mut close_clicked = false;
        let mut open_clicked = false;
        let mut browse_clicked = false;
        let mut reselect_idx: Option<usize> = None;

        egui::Window::new(text::get("OPEN_FONT_TITLE"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .title_bar(false)
            .show(ctx, |ui| {
                ui.set_width(520.0);
                if crate::preferences::dialog_header(ui, text::get("OPEN_FONT_TITLE")) {
                    close_clicked = true;
                }
                ui.add_space(6.0);

                if self.import_ui.font.collection.len() > 1 {
                    ui.strong(text::get("FONT_COLLECTION_PICK"));
                    for entry in &self.import_ui.font.collection {
                        let lbl = format!("{} — {}", entry.family, entry.style);
                        if ui
                            .selectable_label(self.import_ui.font.selected_index == entry.index, lbl)
                            .clicked()
                        {
                            reselect_idx = Some(entry.index);
                        }
                    }
                    ui.add_space(6.0);
                }

                if let Some(sum) = self.import_ui.font.summary.clone() {
                    egui::Grid::new("font_open_summary")
                        .num_columns(2)
                        .spacing([14.0, 4.0])
                        .show(ui, |ui| {
                            ui.label(text::get("FAMILY_LABEL"));
                            ui.strong(&sum.family);
                            ui.end_row();
                            ui.label(text::get("STYLE_LABEL"));
                            ui.strong(&sum.style);
                            ui.end_row();
                            ui.label(text::get("GLYPH_COUNT_LABEL"));
                            ui.label(sum.glyph_count.to_string());
                            ui.end_row();
                            ui.label("Units per em");
                            ui.label(sum.units_per_em.to_string());
                            ui.end_row();
                            ui.label(text::get("OUTLINE_FORMAT_LABEL"));
                            ui.label(&sum.outline_format);
                            ui.end_row();
                            ui.label(text::get("EMBED_PERMISSION_LABEL"));
                            ui.label(&sum.license_text);
                            ui.end_row();
                        });

                    if sum.restricted_embedding {
                        ui.add_space(6.0);
                        egui::Frame::group(ui.style())
                            .fill(Color32::from_rgba_unmultiplied(230, 175, 40, 35))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.colored_label(Color32::from_rgb(220, 160, 20), ico::WARNING);
                                    ui.label(restricted_warning_text(en));
                                });
                            });
                    }

                    if !sum.not_included.is_empty() {
                        ui.add_space(6.0);
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.strong(text::get("NOT_INCLUDED_TITLE"));
                            for kind in &sum.not_included {
                                ui.label(format!("• {}", kind.label(en)));
                            }
                        });
                    }

                    ui.add_space(8.0);
                    ui.label(text::get("DEST_FOLDER_LABEL"));
                    ui.horizontal(|ui| {
                        ui.add_enabled(
                            !self.import_ui.font.busy,
                            egui::TextEdit::singleline(&mut self.import_ui.font.dest_dir_str)
                                .desired_width(380.0),
                        );
                        if ui
                            .add_enabled(!self.import_ui.font.busy, egui::Button::new(text::get("BROWSE")))
                            .clicked()
                        {
                            browse_clicked = true;
                        }
                    });
                }

                let dest_exists = !self.import_ui.font.dest_dir_str.trim().is_empty()
                    && PathBuf::from(self.import_ui.font.dest_dir_str.trim()).exists();
                if dest_exists {
                    ui.colored_label(
                        Color32::from_rgb(200, 60, 60),
                        text::get("DEST_FOLDER_EXISTS"),
                    );
                }

                if !self.import_ui.font.error.is_empty() {
                    ui.colored_label(Color32::from_rgb(200, 60, 60), &self.import_ui.font.error);
                }

                ui.add_space(8.0);
                if self.import_ui.font.busy {
                    let (done, total) = self.import_ui.font.progress;
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(format!("glyph {done}/{total}"));
                        if ui.button(text::CANCEL()).clicked() {
                            if let Some(flag) = &self.import_ui.font.cancel_flag {
                                flag.store(true, Ordering::Relaxed);
                            }
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        let can_open = self.import_ui.font.summary.is_some()
                            && !self.import_ui.font.dest_dir_str.trim().is_empty()
                            && !dest_exists;
                        if ui
                            .add_enabled(can_open, egui::Button::new(text::get("OPEN_BTN")))
                            .clicked()
                        {
                            open_clicked = true;
                        }
                        if ui.button(text::CANCEL()).clicked() {
                            close_clicked = true;
                        }
                    });
                }
            });

        if let Some(idx) = reselect_idx {
            self.import_ui.font.selected_index = idx;
            self.refresh_font_summary();
        }
        if browse_clicked {
            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                if let Some(sum) = &self.import_ui.font.summary {
                    let name = format!("{}-{}.ufo", sum.family, sum.style);
                    self.import_ui.font.dest_dir_str = folder.join(name).to_string_lossy().into_owned();
                } else {
                    self.import_ui.font.dest_dir_str = folder.to_string_lossy().into_owned();
                }
            }
        }
        if open_clicked {
            self.start_font_import();
        } else if close_clicked && !self.import_ui.font.busy {
            self.import_ui.font.open = false;
        }
    }

    fn draw_not_included_popup(&mut self, ctx: &egui::Context) {
        if !self.import_ui.font.show_not_included_popup {
            return;
        }
        let en = text::english();
        let mut close = false;
        egui::Window::new(text::get("NOT_INCLUDED_TITLE"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .title_bar(false)
            .show(ctx, |ui| {
                if crate::preferences::dialog_header(ui, text::get("NOT_INCLUDED_TITLE")) {
                    close = true;
                }
                ui.add_space(6.0);
                for kind in &self.import_ui.font.last_not_included {
                    ui.label(format!("• {}", kind.label(en)));
                }
                ui.add_space(8.0);
                if ui.button(text::CLOSE()).clicked() {
                    close = true;
                }
            });
        if close {
            self.import_ui.font.show_not_included_popup = false;
        }
    }
}
