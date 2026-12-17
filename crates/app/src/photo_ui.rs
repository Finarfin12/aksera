use crate::{text, EditorApp};
use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, Stroke, TextureHandle, TextureOptions, Vec2};
use font_editor_core::{
    cleanup::auto_cleanup,
    Glyph,
};
use font_editor_io::{
    free_photo::{extract_free_photo_candidates, parse_ai_char_guesses, FreePhotoExtraction},
    handwriting::{
        generate_handwriting_sheet, import_handwriting_sheet_bytes, BoxImportStatus,
        ImportedSheetPage, PaperSize, SheetLayout,
    },
    photo::{
        clean_photo_gray_with_rotation, decode_photo_gray, trace_and_fit_to_metrics, CleanedPhoto,
        LetterKind, PhotoMetrics,
    },
};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SheetSetChoice {
    UpperAZ,
    LowerAZ,
    Digits09,
    BasicPunct,
    EmptyGlyphs,
    SelectedGlyphs,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReplaceMode {
    Replace,
    Append,
}

pub struct PhotoUiState {
    // A2.3 Single letter photo import
    pub letter_open: bool,
    pub letter_bytes: Option<Vec<u8>>,
    pub letter_ext: Option<String>,
    pub letter_threshold: f64,
    pub letter_rotate_deg: f64,
    pub letter_kind: LetterKind,
    pub letter_cleaned: Option<CleanedPhoto>,
    pub letter_preview_glyph: Option<Glyph>,
    pub letter_error: Option<String>,
    pub letter_tex: Option<TextureHandle>,

    // A2.4 Make handwriting sheet
    pub make_sheet_open: bool,
    pub sheet_set: SheetSetChoice,
    pub sheet_paper: PaperSize,
    pub sheet_last_pdf: Option<PathBuf>,
    pub sheet_status: Option<String>,

    // A2.4 Import handwriting sheet
    pub import_sheet_open: bool,
    pub sheet_layouts: Vec<SheetLayout>,
    pub fallback_layout_idx: usize,
    pub imported_pages: Vec<ImportedSheetPage>,
    pub import_sheet_notice: Option<String>,
    pub import_sheet_error: Option<String>,
    pub sheet_thumbs: BTreeMap<String, TextureHandle>,

    // A2.5 Free photo guess
    pub free_open: bool,
    pub free_extraction: Option<FreePhotoExtraction>,
    pub free_error: Option<String>,
    pub free_ai_busy: bool,
    pub free_ai_notice: Option<String>,
    pub free_ai_rx: Option<Receiver<Result<(String, u64), String>>>,
    pub free_thumbs: BTreeMap<usize, TextureHandle>,
}

impl Default for PhotoUiState {
    fn default() -> Self {
        Self {
            letter_open: false,
            letter_bytes: None,
            letter_ext: None,
            letter_threshold: 0.0,
            letter_rotate_deg: 0.0,
            letter_kind: LetterKind::Upper,
            letter_cleaned: None,
            letter_preview_glyph: None,
            letter_error: None,
            letter_tex: None,

            make_sheet_open: false,
            sheet_set: SheetSetChoice::UpperAZ,
            sheet_paper: PaperSize::A4,
            sheet_last_pdf: None,
            sheet_status: None,

            import_sheet_open: false,
            sheet_layouts: Vec::new(),
            fallback_layout_idx: 0,
            imported_pages: Vec::new(),
            import_sheet_notice: None,
            import_sheet_error: None,
            sheet_thumbs: BTreeMap::new(),

            free_open: false,
            free_extraction: None,
            free_error: None,
            free_ai_busy: false,
            free_ai_notice: None,
            free_ai_rx: None,
            free_thumbs: BTreeMap::new(),
        }
    }
}

fn png_bytes_to_color_image(bytes: &[u8]) -> Option<ColorImage> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        img.as_raw(),
    ))
}

fn cleaned_to_color_image(cleaned: &CleanedPhoto) -> ColorImage {
    let mut rgba = vec![255u8; cleaned.width * cleaned.height * 4];
    for (i, &l) in cleaned.binary_luma.iter().enumerate() {
        let v = if l < 128 { 20 } else { 250 };
        rgba[i * 4] = v;
        rgba[i * 4 + 1] = v;
        rgba[i * 4 + 2] = v;
        rgba[i * 4 + 3] = 255;
    }
    ColorImage::from_rgba_unmultiplied([cleaned.width, cleaned.height], &rgba)
}

impl EditorApp {
    pub fn photo_metrics(&self) -> PhotoMetrics {
        let fi = &self.document.font.font_info;
        PhotoMetrics {
            ascender: fi.ascender.map(f64::from).unwrap_or(800.0).max(400.0),
            cap_height: fi.cap_height.map(f64::from).unwrap_or(700.0).max(300.0),
            x_height: fi.x_height.map(f64::from).unwrap_or(500.0).max(200.0),
            descender: fi.descender.map(f64::from).unwrap_or(-200.0).min(-100.0),
        }
    }

    pub fn handwriting_dir(&self) -> PathBuf {
        if !self.path.trim().is_empty() {
            PathBuf::from(&self.path).join("handwriting")
        } else if let Some(root) = &self.stage.root {
            root.join("handwriting")
        } else {
            std::env::temp_dir().join("Aksera-handwriting")
        }
    }

    pub fn open_import_letter_photo_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Image", &["png", "jpg", "jpeg", "PNG", "JPG", "JPEG"])
            .pick_file()
        else {
            return;
        };
        let Ok(bytes) = std::fs::read(&path) else {
            self.fail(text::get("PHOTO_READ_ERR"));
            return;
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_string());
        let first_ch = self
            .document
            .font
            .get_glyph(&self.active_name)
            .and_then(|g| g.codepoints.iter().next());
        self.photo.letter_kind = LetterKind::guess_from_char(first_ch);
        self.photo.letter_bytes = Some(bytes);
        self.photo.letter_ext = ext;
        self.photo.letter_threshold = 0.0;
        self.photo.letter_rotate_deg = 0.0;
        self.photo.letter_tex = None;
        self.photo.letter_open = true;
        self.refresh_letter_photo_preview();
    }

    pub fn refresh_letter_photo_preview(&mut self) {
        let Some(bytes) = self.photo.letter_bytes.as_ref() else {
            return;
        };
        let en = text::english();
        let metrics = self.photo_metrics();
        match decode_photo_gray(bytes, self.photo.letter_ext.as_deref(), 600, en).and_then(|gray| {
            clean_photo_gray_with_rotation(
                &gray,
                self.photo.letter_threshold,
                self.photo.letter_rotate_deg,
                true,
                en,
            )
        }) {
            Ok(cleaned) => {
                let mut glyph = trace_and_fit_to_metrics(&cleaned, self.photo.letter_kind, &metrics);
                let _ = auto_cleanup(&mut glyph, None);
                self.photo.letter_cleaned = Some(cleaned);
                self.photo.letter_preview_glyph = Some(glyph);
                self.photo.letter_error = None;
                self.photo.letter_tex = None;
            }
            Err(e) => {
                self.photo.letter_cleaned = None;
                self.photo.letter_preview_glyph = None;
                self.photo.letter_error = Some(e);
                self.photo.letter_tex = None;
            }
        }
    }

    pub fn apply_import_letter_photo(&mut self, mode: ReplaceMode) -> bool {
        let (Some(mut traced), Some(cleaned)) = (
            self.photo.letter_preview_glyph.clone(),
            self.photo.letter_cleaned.clone(),
        ) else {
            return false;
        };
        let active = self.active_name.clone();
        let _ = self
            .document
            .import_sketch_bytes(&active, &active, &cleaned.bg_png_bytes);
        let _ = auto_cleanup(&mut traced, None);
        self.edit(|g| match mode {
            ReplaceMode::Replace => {
                g.contours = traced.contours.clone();
                g.width = traced.width;
            }
            ReplaceMode::Append => {
                g.contours.extend(traced.contours.clone());
            }
        });
        self.photo.letter_open = false;
        self.status = text::get("PHOTO_IMPORT_DONE").to_string();
        true
    }

    pub fn open_make_sheet_dialog(&mut self) {
        self.photo.make_sheet_open = true;
        self.photo.sheet_status = None;
    }

    pub fn generate_sheet_now(&mut self) -> Result<(PathBuf, PathBuf), String> {
        let mut pairs: Vec<(String, String)> = Vec::new();
        match self.photo.sheet_set {
            SheetSetChoice::UpperAZ => {
                for ch in 'A'..='Z' {
                    pairs.push((ch.to_string(), ch.to_string()));
                }
            }
            SheetSetChoice::LowerAZ => {
                for ch in 'a'..='z' {
                    pairs.push((ch.to_string(), ch.to_string()));
                }
            }
            SheetSetChoice::Digits09 => {
                for ch in '0'..='9' {
                    let name = self
                        .document
                        .font
                        .layers
                        .default_layer()
                        .iter()
                        .find(|g| g.codepoints.contains(ch))
                        .map(|g| g.name().to_string())
                        .unwrap_or_else(|| ch.to_string());
                    pairs.push((name, ch.to_string()));
                }
            }
            SheetSetChoice::BasicPunct => {
                for ch in ['.', ',', ':', ';', '!', '?', '-', '(', ')', '"', '\'', '/'] {
                    if let Some(g) = self
                        .document
                        .font
                        .layers
                        .default_layer()
                        .iter()
                        .find(|g| g.codepoints.contains(ch))
                    {
                        pairs.push((g.name().to_string(), ch.to_string()));
                    }
                }
            }
            SheetSetChoice::EmptyGlyphs => {
                for g in self.document.font.layers.default_layer().iter() {
                    if g.contours.is_empty() && g.components.is_empty() {
                        let lbl = g
                            .codepoints
                            .iter()
                            .next()
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| g.name().to_string());
                        pairs.push((g.name().to_string(), lbl));
                    }
                }
            }
            SheetSetChoice::SelectedGlyphs => {
                let mut names: Vec<String> = self.stage.tabs.clone();
                if names.is_empty() {
                    names.push(self.active_name.clone());
                }
                for name in names {
                    let lbl = self
                        .document
                        .font
                        .get_glyph(&name)
                        .and_then(|g| g.codepoints.iter().next().map(|c| c.to_string()))
                        .unwrap_or_else(|| name.clone());
                    pairs.push((name, lbl));
                }
            }
        }
        if pairs.is_empty() {
            return Err(text::get("SHEET_NO_GLYPHS").to_string());
        }
        let dir = self.handwriting_dir();
        let existing_count = std::fs::read_dir(&dir)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .count();
        let sheet_id = ((existing_count % 250) + 1) as u8;
        let id_str = format!("{sheet_id:03}");
        let metrics = self.photo_metrics();
        let (pdf, json, _) =
            generate_handwriting_sheet(sheet_id, &id_str, self.photo.sheet_paper, &pairs, &metrics, &dir)?;
        self.photo.sheet_last_pdf = Some(pdf.clone());
        self.photo.sheet_status = Some(format!("{} -> {}", text::get("SHEET_CREATED"), pdf.display()));
        Ok((pdf, json))
    }

    pub fn load_project_sheet_layouts(&mut self) {
        self.photo.sheet_layouts.clear();
        let dir = self.handwriting_dir();
        let Ok(rd) = std::fs::read_dir(&dir) else {
            return;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().is_some_and(|e| e == "json") {
                if let Ok(raw) = std::fs::read_to_string(&p) {
                    if let Ok(layout) = serde_json::from_str::<SheetLayout>(&raw) {
                        self.photo.sheet_layouts.push(layout);
                    }
                }
            }
        }
        self.photo
            .sheet_layouts
            .sort_by_key(|l| l.sheet_id);
    }

    pub fn open_import_sheet_dialog(&mut self) {
        self.load_project_sheet_layouts();
        self.photo.imported_pages.clear();
        self.photo.import_sheet_notice = None;
        self.photo.import_sheet_error = None;
        self.photo.sheet_thumbs.clear();
        self.photo.import_sheet_open = true;

        let Some(paths) = rfd::FileDialog::new()
            .add_filter("Image", &["png", "jpg", "jpeg", "PNG", "JPG", "JPEG"])
            .pick_files()
        else {
            return;
        };
        self.import_sheet_files(&paths);
    }

    pub fn import_sheet_files(&mut self, paths: &[PathBuf]) {
        let en = text::english();
        let metrics = self.photo_metrics();
        let mut existing_nonempty = HashSet::new();
        for g in self.document.font.layers.default_layer().iter() {
            let name = g.name().to_string();
            let populated = self
                .model(&name)
                .is_some_and(|m| !m.contours.is_empty() || !m.components.is_empty());
            if populated {
                existing_nonempty.insert(name);
            }
        }
        let fallback = self
            .photo
            .sheet_layouts
            .get(self.photo.fallback_layout_idx)
            .map(|l| (l.sheet_id, 1usize));

        for p in paths {
            let Ok(bytes) = std::fs::read(p) else {
                self.photo.import_sheet_error = Some(text::get("PHOTO_READ_ERR").to_string());
                continue;
            };
            let ext = p.extension().and_then(|e| e.to_str());
            match import_handwriting_sheet_bytes(
                &bytes,
                ext,
                &self.photo.sheet_layouts,
                fallback,
                &existing_nonempty,
                &metrics,
                en,
            ) {
                Ok(page) => {
                    if let Some(pos) = self.photo.imported_pages.iter().position(|old| {
                        old.sheet_id == page.sheet_id && old.page_num == page.page_num
                    }) {
                        self.photo.imported_pages[pos] = page;
                        self.photo.import_sheet_notice =
                            Some(text::get("SHEET_DUPLICATE_PAGE").to_string());
                    } else {
                        self.photo.imported_pages.push(page);
                    }
                    self.photo.import_sheet_error = None;
                }
                Err(e) => {
                    self.photo.import_sheet_error = Some(e);
                }
            }
        }
        self.photo.sheet_thumbs.clear();
    }

    pub fn apply_imported_sheet(&mut self) -> usize {
        let before = self.snapshot();
        let mut count = 0usize;
        let pages = self.photo.imported_pages.clone();
        for page in &pages {
            for b in &page.boxes {
                if !b.selected || b.status != BoxImportStatus::Ready {
                    continue;
                }
                let Some(mut glyph) = b.glyph.clone() else {
                    continue;
                };
                let _ = auto_cleanup(&mut glyph, None);
                let _ = self.document.import_sketch_bytes(
                    &b.glyph_name,
                    &b.glyph_name,
                    &b.bg_png_bytes,
                );
                self.set_named_glyph_model(&b.glyph_name, glyph);
                count += 1;
            }
        }
        if count > 0 {
            self.record_project(before);
            self.status = format!("{} ({count})", text::get("SHEET_IMPORT_DONE"));
        }
        self.photo.import_sheet_open = false;
        count
    }

    pub fn open_free_photo_dialog(&mut self) {
        self.photo.free_extraction = None;
        self.photo.free_error = None;
        self.photo.free_ai_notice = None;
        self.photo.free_thumbs.clear();
        self.photo.free_open = true;

        let Some(path) = rfd::FileDialog::new()
            .add_filter("Image", &["png", "jpg", "jpeg", "PNG", "JPG", "JPEG"])
            .pick_file()
        else {
            return;
        };
        let Ok(bytes) = std::fs::read(&path) else {
            self.photo.free_error = Some(text::get("PHOTO_READ_ERR").to_string());
            return;
        };
        let ext = path.extension().and_then(|e| e.to_str());
        self.load_free_photo_bytes(&bytes, ext);
    }

    pub fn load_free_photo_bytes(&mut self, bytes: &[u8], ext: Option<&str>) {
        let metrics = self.photo_metrics();
        let en = text::english();
        match extract_free_photo_candidates(bytes, ext, 0.0, &metrics, en) {
            Ok(ext_res) => {
                self.photo.free_extraction = Some(ext_res);
                self.photo.free_error = None;
                self.photo.free_thumbs.clear();
                if let Some(p) = self.ai.config.active_provider() {
                    let msg = text::get("FREE_PHOTO_SEND_NOTICE").replace("{provider}", &p.name);
                    self.photo.free_ai_notice = Some(msg);
                }
            }
            Err(e) => {
                self.photo.free_extraction = None;
                self.photo.free_error = Some(e);
            }
        }
    }

    pub fn free_photo_ai_blocker(&self) -> Option<String> {
        if !self.ai_is_inapp_ready() {
            return Some(text::get("FREE_PHOTO_AI_OFF").to_string());
        }
        if !self.ai_selected_model_supports_vision() {
            return Some(text::get("AI_NO_VISION").to_string());
        }
        None
    }

    pub fn request_free_photo_ai_guess(&mut self) {
        if let Some(reason) = self.free_photo_ai_blocker() {
            self.photo.free_error = Some(reason);
            return;
        }
        let Some(ext) = self.photo.free_extraction.as_ref() else {
            return;
        };
        let Some(provider) = self.ai.config.active_provider().cloned() else {
            return;
        };
        let api_key = font_editor_agent::keyring_store::load_api_key(&provider.id)
            .ok()
            .flatten()
            .unwrap_or_default();
        use base64::Engine as _;
        let png_b64 = base64::engine::general_purpose::STANDARD.encode(&ext.annotated_png_bytes);
        let count = ext.candidates.len();
        let (tx, rx) = mpsc::channel();
        self.photo.free_ai_rx = Some(rx);
        self.photo.free_ai_busy = true;
        std::thread::spawn(move || {
            let sys = "Identify each numbered letter box in the image. Reply ONLY with JSON mapping box number string to a single character, e.g. {\"1\":\"A\",\"2\":\"b\"}.";
            let usr = format!("Identify the {count} numbered boxes.");
            let res = font_editor_agent::providers::send_byok_prompt(
                &provider,
                &api_key,
                sys,
                &usr,
                Some(&png_b64),
            )
            .map(|r| (r.text, r.tokens_used))
            .map_err(|e| e.detail);
            let _ = tx.send(res);
        });
    }

    pub fn apply_free_photo_ai_reply(&mut self, json_text: &str) {
        let Some(ext) = self.photo.free_extraction.as_mut() else {
            return;
        };
        let map = parse_ai_char_guesses(json_text, ext.candidates.len());
        for cand in &mut ext.candidates {
            if let Some(ch) = map.get(&cand.index) {
                cand.guessed_char = ch.clone();
            }
        }
    }

    pub fn apply_free_photo_candidates(&mut self) -> usize {
        let Some(ext) = self.photo.free_extraction.clone() else {
            return 0;
        };
        let before = self.snapshot();
        let mut count = 0usize;
        for cand in &ext.candidates {
            if !cand.accepted {
                continue;
            }
            let ch_str = cand.guessed_char.trim();
            let mut chars = ch_str.chars();
            let (Some(ch), None) = (chars.next(), chars.next()) else {
                continue;
            };
            let found_name = self
                .document
                .font
                .layers
                .default_layer()
                .iter()
                .find(|g| g.codepoints.contains(ch))
                .map(|g| g.name().to_string());
            let target_name = found_name.unwrap_or_else(|| {
                self.document.ensure_char(ch);
                ch.to_string()
            });
            let mut glyph = cand.glyph.clone();
            let _ = auto_cleanup(&mut glyph, None);
            let _ = self
                .document
                .import_sketch_bytes(&target_name, &target_name, &cand.bg_png_bytes);
            self.set_named_glyph_model(&target_name, glyph);
            count += 1;
        }
        if count > 0 {
            self.record_project(before);
            self.status = format!("{} ({count})", text::get("FREE_PHOTO_DONE"));
        }
        self.photo.free_open = false;
        count
    }

    pub fn draw_photo_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(rx) = self.photo.free_ai_rx.take() {
            match rx.try_recv() {
                Ok(Ok((reply, tok))) => {
                    self.photo.free_ai_busy = false;
                    self.ai.tokens_used_session += tok;
                    self.apply_free_photo_ai_reply(&reply);
                }
                Ok(Err(e)) => {
                    self.photo.free_ai_busy = false;
                    self.photo.free_error = Some(e);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.photo.free_ai_rx = Some(rx);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.photo.free_ai_busy = false;
                }
            }
        }

        // 1. A2.3 Single letter photo import dialog
        if self.photo.letter_open {
            let mut open = true;
            egui::Window::new(text::get("IMPORT_LETTER_PHOTO"))
                .collapsible(false)
                .default_width(560.0)
                .show(ctx, |ui| {
                    if crate::preferences::dialog_header(ui, text::get("IMPORT_LETTER_PHOTO")) {
                        open = false;
                    }
                    let mut changed = false;
                    let en = text::english();
                    ui.horizontal(|ui| {
                        ui.label(text::get("PHOTO_THRESHOLD"));
                        if ui
                            .add(
                                egui::Slider::new(&mut self.photo.letter_threshold, -50.0..=50.0)
                                    .step_by(1.0)
                                    .custom_formatter(move |n, _| {
                                        let v = n.round() as i32;
                                        if v == 0 {
                                            if en { "Auto".to_string() } else { "Otomatis".to_string() }
                                        } else if v > 0 {
                                            format!("+{v}")
                                        } else {
                                            format!("{v}")
                                        }
                                    }),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(text::get("PHOTO_ROTATE"));
                        if ui
                            .add(
                                egui::Slider::new(&mut self.photo.letter_rotate_deg, -15.0..=15.0)
                                    .step_by(0.5)
                                    .suffix("°"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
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
                                .selectable_label(self.photo.letter_kind == kind, text::get(key))
                                .clicked()
                            {
                                self.photo.letter_kind = kind;
                                changed = true;
                            }
                        }
                    });
                    if changed {
                        self.refresh_letter_photo_preview();
                    }
                    if let Some(err) = &self.photo.letter_error {
                        ui.colored_label(Color32::from_rgb(200, 50, 50), err);
                    }
                    if let Some(cleaned) = &self.photo.letter_cleaned {
                        if self.photo.letter_tex.is_none() {
                            let ci = cleaned_to_color_image(cleaned);
                            self.photo.letter_tex = Some(ctx.load_texture(
                                "letter_photo_clean",
                                ci,
                                TextureOptions::LINEAR,
                            ));
                        }
                    }
                    ui.horizontal(|ui| {
                        if let Some(tex) = &self.photo.letter_tex {
                            let (rect, _) = ui.allocate_exact_size(Vec2::new(240.0, 220.0), egui::Sense::hover());
                            ui.painter().rect_filled(rect, 4.0, Color32::WHITE);
                            ui.painter().image(
                                tex.id(),
                                rect.shrink(8.0),
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            );
                            // Baseline guideline across preview
                            let base_y = rect.bottom() - 22.0;
                            ui.painter().line_segment(
                                [Pos2::new(rect.left() + 6.0, base_y), Pos2::new(rect.right() - 6.0, base_y)],
                                Stroke::new(1.2, Color32::from_rgb(35, 120, 220)),
                            );
                        }
                        if let Some(g) = &self.photo.letter_preview_glyph {
                            let (rect, _) = ui.allocate_exact_size(Vec2::new(240.0, 220.0), egui::Sense::hover());
                            let p = ui.painter_at(rect);
                            p.rect_filled(rect, 4.0, Color32::from_gray(245));
                            if let Some(b) = g.bounds() {
                                let bw = (b.x1 - b.x0).max(1.0) as f32;
                                let bh = (b.y1 - b.y0).max(1.0) as f32;
                                let s = ((rect.width() - 24.0) / bw).min((rect.height() - 24.0) / bh);
                                let ox = rect.center().x - ((b.x0 + b.x1) * 0.5) as f32 * s;
                                let oy = rect.center().y + ((b.y0 + b.y1) * 0.5) as f32 * s;
                                for c in &g.contours {
                                    if c.nodes.len() >= 2 {
                                        let pts: Vec<Pos2> = c
                                            .nodes
                                            .iter()
                                            .map(|n| Pos2::new(ox + n.p.x as f32 * s, oy - n.p.y as f32 * s))
                                            .collect();
                                        p.add(egui::Shape::closed_line(
                                            pts,
                                            Stroke::new(1.6, Color32::from_rgb(20, 20, 20)),
                                        ));
                                    }
                                }
                            }
                        }
                    });
                    ui.separator();
                    let has_existing = !self.glyph.contours.is_empty() || !self.glyph.components.is_empty();
                    ui.horizontal(|ui| {
                        let ready = self.photo.letter_preview_glyph.is_some();
                        if has_existing {
                            if ui.add_enabled(ready, egui::Button::new(text::get("PHOTO_REPLACE"))).clicked() {
                                self.apply_import_letter_photo(ReplaceMode::Replace);
                            }
                            if ui.add_enabled(ready, egui::Button::new(text::get("PHOTO_APPEND"))).clicked() {
                                self.apply_import_letter_photo(ReplaceMode::Append);
                            }
                        } else if ui.add_enabled(ready, egui::Button::new(text::get("PHOTO_INSERT"))).clicked() {
                            self.apply_import_letter_photo(ReplaceMode::Replace);
                        }
                        if ui.button(text::CANCEL()).clicked() {
                            open = false;
                        }
                    });
                });
            if !open {
                self.photo.letter_open = false;
            }
        }

        // 2. A2.4 Make handwriting sheet dialog
        if self.photo.make_sheet_open {
            let mut open = true;
            egui::Window::new(text::get("MAKE_HANDWRITING_SHEET"))
                .collapsible(false)
                .default_width(420.0)
                .show(ctx, |ui| {
                    if crate::preferences::dialog_header(ui, text::get("MAKE_HANDWRITING_SHEET")) {
                        open = false;
                    }
                    ui.label(text::get("SHEET_PRINT_HINT"));
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(text::get("SHEET_SET_LABEL"));
                        for (ch, key) in [
                            (SheetSetChoice::UpperAZ, "SHEET_SET_AZ"),
                            (SheetSetChoice::LowerAZ, "SHEET_SET_az"),
                            (SheetSetChoice::Digits09, "SHEET_SET_09"),
                            (SheetSetChoice::BasicPunct, "SHEET_SET_PUNCT"),
                            (SheetSetChoice::EmptyGlyphs, "SHEET_SET_EMPTY"),
                            (SheetSetChoice::SelectedGlyphs, "SHEET_SET_SEL"),
                        ] {
                            ui.selectable_value(&mut self.photo.sheet_set, ch, text::get(key));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(text::get("SHEET_PAPER_LABEL"));
                        ui.selectable_value(&mut self.photo.sheet_paper, PaperSize::A4, "A4");
                        ui.selectable_value(&mut self.photo.sheet_paper, PaperSize::Letter, "Letter");
                    });
                    if let Some(st) = &self.photo.sheet_status {
                        ui.label(st);
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button(text::get("SHEET_GENERATE_BTN")).clicked() {
                            if let Err(e) = self.generate_sheet_now() {
                                self.photo.sheet_status = Some(e);
                            }
                        }
                        if ui.button(text::CANCEL()).clicked() {
                            open = false;
                        }
                    });
                });
            if !open {
                self.photo.make_sheet_open = false;
            }
        }

        // 3. A2.4 Import handwriting sheet dialog
        if self.photo.import_sheet_open {
            let mut open = true;
            egui::Window::new(text::get("IMPORT_HANDWRITING_SHEET"))
                .collapsible(false)
                .default_width(680.0)
                .show(ctx, |ui| {
                    if crate::preferences::dialog_header(ui, text::get("IMPORT_HANDWRITING_SHEET")) {
                        open = false;
                    }
                    if let Some(n) = &self.photo.import_sheet_notice {
                        ui.colored_label(Color32::from_rgb(200, 140, 20), n);
                    }
                    if let Some(e) = &self.photo.import_sheet_error {
                        ui.colored_label(Color32::from_rgb(200, 50, 50), e);
                    }
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        for page in &mut self.photo.imported_pages {
                            ui.strong(format!("Aksera · {} · {}/{}", page.id_str, page.page_num, page.total_pages));
                            egui::Grid::new(format!("sheet_grid_{}_{}", page.sheet_id, page.page_num))
                                .num_columns(4)
                                .min_col_width(148.0)
                                .spacing([10.0, 10.0])
                                .show(ui, |ui| {
                                    for (i, b) in page.boxes.iter_mut().enumerate() {
                                        let key = format!("{}_{}_{}", page.sheet_id, page.page_num, b.glyph_name);
                                        if !self.photo.sheet_thumbs.contains_key(&key) {
                                            if let Some(ci) = png_bytes_to_color_image(&b.thumb_png_bytes) {
                                                self.photo.sheet_thumbs.insert(
                                                    key.clone(),
                                                    ctx.load_texture(&key, ci, TextureOptions::LINEAR),
                                                );
                                            }
                                        }
                                        ui.vertical(|ui| {
                                            ui.set_max_width(148.0);
                                            if let Some(tex) = self.photo.sheet_thumbs.get(&key) {
                                                ui.image((tex.id(), Vec2::new(64.0, 72.0)));
                                            }
                                            let (st_txt, st_col) = match &b.status {
                                                BoxImportStatus::Ready => (
                                                    text::get("BOX_READY").to_string(),
                                                    Color32::from_rgb(40, 150, 70),
                                                ),
                                                BoxImportStatus::Empty => (
                                                    text::get("BOX_EMPTY").to_string(),
                                                    ui.visuals().weak_text_color(),
                                                ),
                                                BoxImportStatus::Failed(r) => (
                                                    r.clone(),
                                                    Color32::from_rgb(200, 60, 60),
                                                ),
                                            };
                                            let lbl = if b.already_populated {
                                                format!("{} *", b.label)
                                            } else {
                                                b.label.clone()
                                            };
                                            ui.add_enabled(
                                                b.status == BoxImportStatus::Ready,
                                                egui::Checkbox::new(&mut b.selected, lbl),
                                            );
                                            ui.add(
                                                egui::Label::new(egui::RichText::new(st_txt).small().color(st_col))
                                                    .wrap(),
                                            );
                                        });
                                        if (i + 1) % 4 == 0 {
                                            ui.end_row();
                                        }
                                    }
                                });
                        }
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        let any_sel = self
                            .photo
                            .imported_pages
                            .iter()
                            .any(|p| p.boxes.iter().any(|b| b.selected));
                        if ui
                            .add_enabled(any_sel, egui::Button::new(text::get("SHEET_APPLY_BTN")))
                            .clicked()
                        {
                            self.apply_imported_sheet();
                        }
                        if ui.button(text::CANCEL()).clicked() {
                            open = false;
                        }
                    });
                });
            if !open {
                self.photo.import_sheet_open = false;
            }
        }

        // 4. A2.5 Free photo guess dialog
        if self.photo.free_open {
            let mut open = true;
            let blocker = self.free_photo_ai_blocker();
            egui::Window::new(text::get("IMPORT_FREE_PHOTO"))
                .collapsible(false)
                .default_width(580.0)
                .show(ctx, |ui| {
                    if crate::preferences::dialog_header(ui, text::get("IMPORT_FREE_PHOTO")) {
                        open = false;
                    }
                    if let Some(n) = &self.photo.free_ai_notice {
                        ui.label(n);
                    }
                    if let Some(e) = &self.photo.free_error {
                        ui.colored_label(Color32::from_rgb(200, 50, 50), e);
                    }
                    ui.horizontal(|ui| {
                        let can_ai = blocker.is_none() && self.photo.free_extraction.is_some() && !self.photo.free_ai_busy;
                        if ui
                            .add_enabled(can_ai, egui::Button::new(text::get("FREE_PHOTO_GUESS_BTN")))
                            .clicked()
                        {
                            self.request_free_photo_ai_guess();
                        }
                        if let Some(reason) = &blocker {
                            ui.label(reason);
                        }
                    });
                    if let Some(ext) = &mut self.photo.free_extraction {
                        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                            for cand in &mut ext.candidates {
                                if !self.photo.free_thumbs.contains_key(&cand.index) {
                                    if let Some(ci) = png_bytes_to_color_image(&cand.thumb_png_bytes) {
                                        self.photo.free_thumbs.insert(
                                            cand.index,
                                            ctx.load_texture(
                                                format!("free_cand_{}", cand.index),
                                                ci,
                                                TextureOptions::LINEAR,
                                            ),
                                        );
                                    }
                                }
                                ui.horizontal(|ui| {
                                    ui.label(format!("#{}", cand.index));
                                    if let Some(tex) = self.photo.free_thumbs.get(&cand.index) {
                                        ui.image((tex.id(), Vec2::new(48.0, 54.0)));
                                    }
                                    ui.add(egui::TextEdit::singleline(&mut cand.guessed_char).desired_width(36.0));
                                    if ui
                                        .selectable_label(cand.accepted, text::get("FREE_ACCEPT"))
                                        .clicked()
                                    {
                                        cand.accepted = true;
                                    }
                                    if ui
                                        .selectable_label(!cand.accepted, text::get("FREE_REJECT"))
                                        .clicked()
                                    {
                                        cand.accepted = false;
                                    }
                                });
                            }
                        });
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        let ready = self.photo.free_extraction.is_some();
                        if ui
                            .add_enabled(ready, egui::Button::new(text::get("FREE_APPLY_BTN")))
                            .clicked()
                        {
                            self.apply_free_photo_candidates();
                        }
                        if ui.button(text::CANCEL()).clicked() {
                            open = false;
                        }
                    });
                });
            if !open {
                self.photo.free_open = false;
            }
        }
    }
}
