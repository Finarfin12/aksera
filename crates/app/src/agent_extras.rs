//! Step cards, request drafts, the queue and reference pictures of the Agent panel.

use super::*;
use crate::agent_panel::{Message, count_text, short, step_line};
use base64::Engine as _;
use egui_phosphor::regular as ico;
use font_editor_agent::chat_agent::{AgentMode, AskImage, ReviewState, ToolStep};
use std::sync::{Arc, OnceLock};
use crate::agent_brief_ui::brief_lines;
use font_editor_agent::font_brief::FontBrief;

pub(crate) const QUEUE_MAX: usize = 5;
pub(crate) const REFERENCE_MAX: usize = 3;
const REFERENCE_SIDE: u32 = 1200;
const REFERENCE_BYTES: usize = 1024 * 1024;
const SOURCE_BYTES: u64 = 20 * 1024 * 1024;
const SOURCE_SIDE: u32 = 8000;
const SOURCE_PIXELS: u64 = 40_000_000;
/// Glyph names shown on one card; the rest are only counted.
const CARD_NAMES: usize = 12;

/// One tool call of a turn and how it went.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Card {
    pub step: ToolStep,
    pub ok: bool,
    pub changed: Vec<String>,
}

/// A reference picture, already scaled and written again without its metadata.
#[derive(Clone)]
pub(crate) struct Reference {
    pub name: String,
    pub png: Arc<[u8]>,
    thumb: Arc<OnceLock<egui::TextureHandle>>,
}

impl std::fmt::Debug for Reference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Reference({}, {} bytes)", self.name, self.png.len())
    }
}

/// Everything one request is made of, so it can wait in the queue or be sent again.
#[derive(Clone, Debug)]
pub(crate) struct Draft {
    /// A skill named with `/` is part of the text.
    pub prompt: String,
    pub mode: AgentMode,
    pub references: Vec<Reference>,
    /// Number of independent choices requested (1, 2, or 3).
    pub choices: u8,
}

impl Draft {
    pub(crate) fn pictures(&self) -> Vec<AskImage> {
        self.references
            .iter()
            .enumerate()
            .map(|(i, r)| AskImage {
                label: format!("reference {}", i + 1),
                png_base64: base64::engine::general_purpose::STANDARD.encode(&r.png),
            })
            .collect()
    }
}

/// A request waiting for its chat to be free.
pub(crate) struct Queued {
    pub project: String,
    pub chat: usize,
    pub draft: Draft,
    /// The turn before it failed or was stopped; the user has to start the queue again.
    pub held: bool,
}

pub(crate) enum ReplyAction {
    Show(String),
    Retry,
    SaveBrief(Box<FontBrief>),
    ReviewBrief(Box<FontBrief>),
}

/// Reads a PNG or JPG, turns it upright, scales it down and writes it again as a plain PNG.
/// The error is the key of the message to show.
pub(crate) fn prepare_reference(bytes: &[u8]) -> Result<Vec<u8>, &'static str> {
    use image::{ImageDecoder, ImageFormat, imageops::FilterType};
    if bytes.len() as u64 > SOURCE_BYTES {
        return Err("AGENT_IMAGE_TOO_BIG");
    }
    let format = image::guess_format(bytes)
        .ok()
        .filter(|f| matches!(f, ImageFormat::Png | ImageFormat::Jpeg))
        .ok_or("AGENT_IMAGE_BAD")?;
    let mut decoder = image::ImageReader::with_format(std::io::Cursor::new(bytes), format)
        .into_decoder()
        .map_err(|_| "AGENT_IMAGE_BAD")?;
    // Checked before any pixel is decoded.
    let (w, h) = decoder.dimensions();
    if w > SOURCE_SIDE || h > SOURCE_SIDE || u64::from(w) * u64::from(h) > SOURCE_PIXELS {
        return Err("AGENT_IMAGE_TOO_BIG");
    }
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut picture = image::DynamicImage::from_decoder(decoder).map_err(|_| "AGENT_IMAGE_BAD")?;
    picture.apply_orientation(orientation);
    picture = if picture.color().has_alpha() {
        picture.to_rgba8().into()
    } else {
        picture.to_rgb8().into()
    };
    if picture.width().max(picture.height()) > REFERENCE_SIDE {
        picture = picture.resize(REFERENCE_SIDE, REFERENCE_SIDE, FilterType::Lanczos3);
    }
    loop {
        let mut out = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut out, ImageFormat::Png).map_err(|_| "AGENT_IMAGE_BAD")?;
        let out = out.into_inner();
        if out.len() <= REFERENCE_BYTES {
            return Ok(out);
        }
        let (w, h) = (picture.width() * 4 / 5, picture.height() * 4 / 5);
        picture = picture.resize(w.max(1), h.max(1), FilterType::Triangle);
    }
}

fn png_of(image: &egui::ColorImage) -> Option<Vec<u8>> {
    let pixels: Vec<u8> = image.pixels().iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    let picture = image::RgbaImage::from_raw(image.width() as u32, image.height() as u32, pixels)?;
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

fn image_message(key: &str, name: &str) -> String {
    text::get(key).replace("{name}", name)
}

impl EditorApp {
    fn agent_take_reference(&mut self, name: &str, png: Result<Vec<u8>, &'static str>) {
        if !self.agent_reads_images() {
            self.agent.notice = text::get("AGENT_IMAGES_UNREADABLE").to_string();
        } else if self.agent.references.len() >= REFERENCE_MAX {
            self.agent.notice = text::get("AGENT_IMAGE_MAX").to_string();
        } else {
            match png {
                Ok(png) => {
                    self.agent.notice.clear();
                    self.agent.references.push(Reference { name: name.to_string(), png: png.into(), thumb: Arc::default() });
                }
                Err(key) => self.agent.notice = image_message(key, name),
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn agent_attach(&mut self, name: &str, bytes: &[u8]) {
        self.agent_take_reference(name, prepare_reference(bytes));
    }

    pub(crate) fn agent_attach_path(&mut self, path: &std::path::Path) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // The size is checked first so a huge file is never read.
        let png = match std::fs::metadata(path) {
            Ok(m) if m.len() > SOURCE_BYTES => Err("AGENT_IMAGE_TOO_BIG"),
            Ok(_) => std::fs::read(path).map_err(|_| "AGENT_IMAGE_BAD").and_then(|b| prepare_reference(&b)),
            Err(_) => Err("AGENT_IMAGE_BAD"),
        };
        self.agent_take_reference(&name, png);
    }

    pub(crate) fn agent_paste_picture(&mut self, image: &egui::ColorImage) {
        let name = format!("{}.png", text::get("AGENT_IMAGE_PASTED"));
        let png = png_of(image).ok_or("AGENT_IMAGE_BAD").and_then(|b| prepare_reference(&b));
        self.agent_take_reference(&name, png);
    }

    pub(crate) fn agent_attach_button(&mut self, ui: &mut egui::Ui) {
        let reads = self.agent_reads_images();
        let response = ui
            .add_enabled(reads, egui::Button::new(ico::PAPERCLIP))
            .on_hover_text(text::get("AGENT_ATTACH"))
            .on_disabled_hover_text(text::get("AGENT_IMAGES_UNREADABLE"));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, reads, text::get("AGENT_ATTACH")));
        if response.clicked()
            && let Some(paths) = rfd::FileDialog::new().add_filter("PNG, JPG", &["png", "jpg", "jpeg"]).pick_files()
        {
            for path in paths {
                self.agent_attach_path(&path);
            }
        }
    }

    pub(crate) fn agent_reference_strip(&mut self, ui: &mut egui::Ui) {
        if self.agent.references.is_empty() {
            return;
        }
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            for (i, r) in self.agent.references.iter().enumerate() {
                let thumb = r.thumb.get_or_init(|| {
                    let pixels = image::load_from_memory(&r.png)
                        .map(|p| p.thumbnail(96, 96).to_rgba8())
                        .unwrap_or_else(|_| image::RgbaImage::new(1, 1));
                    let size = [pixels.width() as usize, pixels.height() as usize];
                    let image = egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_raw());
                    ui.ctx().load_texture("agent-reference", image, egui::TextureOptions::LINEAR)
                });
                ui.add(egui::Image::new(thumb).max_size(egui::vec2(48.0, 48.0))).on_hover_text(&r.name);
                let x = ui.small_button(ico::X).on_hover_text(text::get("AGENT_IMAGE_REMOVE"));
                x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text::get("AGENT_IMAGE_REMOVE")));
                if x.clicked() {
                    remove = Some(i);
                }
            }
        });
        ui.small(text::get("AGENT_IMAGES_SENT"));
        if let Some(i) = remove {
            self.agent.references.remove(i);
        }
    }

    /// The chat requests go to now.
    fn agent_here(&mut self) -> (String, usize) {
        self.agent_load();
        let project = self.path.clone();
        let chats = self.agent.chats.entry(project.clone()).or_default();
        if chats.list.is_empty() {
            chats.list.push(Vec::new());
            chats.current = 0;
        }
        (project, chats.current)
    }

    fn is_here(&self, project: &str, chat: usize) -> bool {
        project == self.path && self.agent.chats.get(project).is_some_and(|c| c.current == chat)
    }

    /// Put a request behind the running turn. False when the queue of this chat is full.
    pub(crate) fn agent_enqueue(&mut self, draft: Draft) -> bool {
        let (project, chat) = self.agent_here();
        let waiting = self.agent.queue.iter().filter(|q| q.project == project && q.chat == chat);
        let (mut count, mut held) = (0, false);
        for q in waiting {
            count += 1;
            held |= q.held;
        }
        if count >= QUEUE_MAX {
            self.agent.notice = text::get("AGENT_QUEUE_FULL").to_string();
            return false;
        }
        self.agent.notice.clear();
        self.agent.queue.push(Queued { project, chat, draft, held });
        true
    }

    /// The turn of this chat did not finish well, so its queue waits for the user.
    pub(crate) fn agent_hold_queue(&mut self, project: &str, chat: usize) {
        for q in self.agent.queue.iter_mut().filter(|q| q.project == project && q.chat == chat) {
            q.held = true;
        }
    }

    /// Send the next waiting request of the open chat, unless something still needs the user.
    pub(crate) fn agent_pump(&mut self, ctx: &egui::Context) {
        if self.agent.running.is_some() || self.agent.pending.is_some() || self.gesture.is_some() {
            return;
        }
        let Some(next) = self.agent.queue.iter().position(|q| self.is_here(&q.project, q.chat)) else {
            return;
        };
        if self.agent.queue[next].held {
            return;
        }
        let q = self.agent.queue.remove(next);
        if !self.agent_send_draft(ctx, q.draft.clone()) {
            self.agent.queue.insert(next, q);
            let project = self.path.clone();
            let chat = self.agent.queue[next].chat;
            self.agent_hold_queue(&project, chat);
        }
    }

    /// Let the held requests of the open chat run again. Other chats stay held.
    pub(crate) fn agent_resume_queue(&mut self) {
        let Some(chat) = self.agent.chats.get(&self.path).map(|c| c.current) else {
            return;
        };
        for q in self.agent.queue.iter_mut().filter(|q| q.project == self.path && q.chat == chat) {
            q.held = false;
        }
    }

    pub(crate) fn agent_queue_list(&mut self, ui: &mut egui::Ui) {
        let mine: Vec<usize> = (0..self.agent.queue.len())
            .filter(|&i| self.is_here(&self.agent.queue[i].project, self.agent.queue[i].chat))
            .collect();
        if mine.is_empty() {
            return;
        }
        let held = self.agent.queue[mine[0]].held;
        let mut remove = None;
        let mut resume = false;
        self.card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.small(count_text("AGENT_QUEUE", mine.len()));
            for &i in &mine {
                ui.horizontal(|ui| {
                    let x = ui.small_button(ico::X).on_hover_text(text::get("AGENT_QUEUE_REMOVE"));
                    x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text::get("AGENT_QUEUE_REMOVE")));
                    if x.clicked() {
                        remove = Some(i);
                    }
                    ui.label(short(&self.agent.queue[i].draft.prompt));
                });
            }
            if held && self.agent.running.is_none() {
                ui.small(text::get("AGENT_QUEUE_HELD"));
                resume = ui.button(text::get("AGENT_QUEUE_RUN")).clicked();
            }
        });
        if let Some(i) = remove {
            self.agent.queue.remove(i);
        }
        if resume {
            self.agent_resume_queue();
        }
    }

    /// Send the request of a failed turn again, exactly once.
    pub(crate) fn agent_retry(&mut self, ctx: &egui::Context, message: usize) {
        if self.agent.running.is_some() {
            return;
        }
        let (project, chat) = self.agent_here();
        let Some(draft) = self.agent_message(&project, chat, message).and_then(|m| m.retry.take()) else {
            return;
        };
        if !self.agent_send_draft(ctx, (*draft).clone())
            && let Some(m) = self.agent_message(&project, chat, message)
        {
            m.retry = Some(draft);
        }
    }
}

pub(crate) fn elapsed_text(ms: u64) -> String {
    let seconds = format!("{:.1}", ms as f64 / 1000.0);
    let seconds = if text::english() { seconds } else { seconds.replace('.', ",") };
    text::get("AGENT_SECONDS").replace("{n}", &seconds)
}

/// True for read-only tools whose consecutive successful calls can merge into one row.
pub(crate) fn is_read_step(step: &ToolStep) -> bool {
    matches!(
        step.tool.as_str(),
        "get_glyph" | "render_glyph" | "get_spacing" | "get_kerning" | "list_glyphs" | "font_info" | "list_groups" | "run_checks" | "render_text"
    )
}

/// Extract glyph name(s) referenced by a read tool call, for the expandable list.
pub(crate) fn read_step_glyphs(step: &ToolStep) -> Vec<String> {
    if let Some(name) = step.args["name"].as_str().filter(|s| !s.is_empty()) {
        return vec![name.to_string()];
    }
    if let Some(ch) = step.args["char"].as_str().filter(|s| !s.is_empty()) {
        return vec![ch.to_string()];
    }
    if let Some(arr) = step.args["glyphs"].as_array() {
        return arr.iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
    }
    Vec::new()
}

/// Groups consecutive successful read calls of the same tool when there are 2 or more.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum CardGroup<'a> {
    Single(&'a Card),
    ReadBatch { tool: &'static str, cards: Vec<&'a Card>, glyphs: Vec<String> },
}

pub(crate) fn group_cards(cards: &[Card]) -> Vec<CardGroup<'_>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < cards.len() {
        let first = &cards[i];
        if first.ok && is_read_step(&first.step) {
            let mut j = i + 1;
            while j < cards.len() && cards[j].ok && cards[j].step.tool == first.step.tool {
                j += 1;
            }
            if j - i >= 2 {
                let slice: Vec<&Card> = cards[i..j].iter().collect();
                let mut glyphs = Vec::new();
                for c in &slice {
                    for g in read_step_glyphs(&c.step) {
                        if !glyphs.contains(&g) {
                            glyphs.push(g);
                        }
                    }
                }
                out.push(CardGroup::ReadBatch { tool: match first.step.tool.as_str() {
                    "get_glyph" => "get_glyph",
                    "render_glyph" => "render_glyph",
                    "get_spacing" => "get_spacing",
                    "get_kerning" => "get_kerning",
                    "list_glyphs" => "list_glyphs",
                    "font_info" => "font_info",
                    "list_groups" => "list_groups",
                    "run_checks" => "run_checks",
                    _ => "render_text",
                }, cards: slice, glyphs });
                i = j;
                continue;
            }
        }
        out.push(CardGroup::Single(first));
        i += 1;
    }
    out
}

/// The cards of a turn. Returns the glyph the user clicked.
pub(crate) fn agent_cards(ui: &mut egui::Ui, cards: &[Card], glyphs: &[String]) -> Option<String> {
    let mut clicked = None;
    for (i, group) in group_cards(cards).into_iter().enumerate() {
        match group {
            CardGroup::ReadBatch { tool, cards: batch, glyphs: read_names } => {
                ui.push_id(("batch", i), |ui| {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let header = if matches!(tool, "get_glyph" | "render_glyph") && !read_names.is_empty() {
                            format!("{} {}", ico::CHECK, text::get("AGENT_READ_GLYPHS").replace("{n}", &read_names.len().to_string()))
                        } else {
                            format!("{} {} ×{}", ico::CHECK, step_line(&batch[0].step), batch.len())
                        };
                        egui::CollapsingHeader::new(egui::RichText::new(header).small())
                            .id_salt(("read-batch", i, batch.len()))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    for name in &read_names {
                                        if glyphs.contains(name) {
                                            if ui.link(name).clicked() {
                                                clicked = Some(name.clone());
                                            }
                                        } else {
                                            ui.weak(name);
                                        }
                                    }
                                });
                            });
                    });
                });
            }
            CardGroup::Single(card) => {
                ui.push_id(("card", i), |ui| {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            if card.ok {
                                ui.label(ico::CHECK);
                            } else {
                                ui.colored_label(ui.visuals().warn_fg_color, ico::WARNING);
                            }
                            ui.small(step_line(&card.step));
                            if !card.ok {
                                ui.colored_label(ui.visuals().warn_fg_color, text::get("AGENT_STEP_FAILED"));
                            }
                        });
                        if !card.changed.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                for name in card.changed.iter().take(CARD_NAMES) {
                                    // A glyph that only exists in the waiting change cannot be opened yet.
                                    if glyphs.contains(name) {
                                        if ui.link(name).clicked() {
                                            clicked = Some(name.clone());
                                        }
                                    } else {
                                        ui.weak(name);
                                    }
                                }
                                if card.changed.len() > CARD_NAMES {
                                    ui.weak(format!("+{}", card.changed.len() - CARD_NAMES));
                                }
                            });
                        }
                    });
                });
            }
        }
    }
    clicked
}

/// What became of the picture check, when there is something to tell.
fn review_note(review: ReviewState) -> Option<&'static str> {
    match review {
        ReviewState::Off | ReviewState::NotNeeded => None,
        ReviewState::NoImages => Some("AGENT_REVIEW_NO_IMAGES"),
        ReviewState::TokenLimit => Some("AGENT_REVIEW_TOKEN_LIMIT"),
        ReviewState::Kept => Some("AGENT_REVIEW_KEPT"),
        ReviewState::RolledBack => Some("AGENT_REVIEW_ROLLED_BACK"),
        ReviewState::Failed => Some("AGENT_REVIEW_FAILED"),
    }
}

/// One finished reply of the agent.
pub(crate) fn agent_reply(
    ui: &mut egui::Ui,
    m: &Message,
    glyphs: &[String],
    brief: &FontBrief,
    busy: bool,
) -> Option<ReplyAction> {
    let mut action = agent_cards(ui, &m.cards, glyphs).map(ReplyAction::Show);
    ui.label(&m.text);
    if let Some(key) = review_note(m.review) {
        ui.small(text::get(key));
    }
    if let Some((before, after)) = m.score {
        ui.strong(format!("{}: {before} → {after}", text::get("AGENT_SCORE")));
    }
    if !m.flagged.is_empty() {
        ui.strong(text::get("AGENT_ATTENTION"));
        for line in &m.flagged {
            ui.label(format!("• {line}"));
        }
    }
    if let Some(proposal) = &m.proposal {
        let mut merged = brief.clone();
        merged.adopt((**proposal).clone());
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.strong(text::get("BRIEF_SUGGESTION"));
            for (key, value) in brief_lines(proposal) {
                ui.label(format!("{}: {value}", text::get(key)));
            }
            if merged == *brief {
                ui.weak(text::get("BRIEF_SAVED"));
                return;
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(text::get("BRIEF_SAVE")).clicked() {
                    action = Some(ReplyAction::SaveBrief(proposal.clone()));
                }
                if ui.button(text::get("BRIEF_REVIEW")).clicked() {
                    action = Some(ReplyAction::ReviewBrief(proposal.clone()));
                }
            });
        });
    }
    let state = match m.state {
        crate::agent_panel::ChangeState::Undone => Some("AGENT_STATE_UNDONE"),
        crate::agent_panel::ChangeState::Discarded => Some("AGENT_STATE_DISCARDED"),
        _ => None,
    };
    if let Some(key) = state {
        ui.weak(text::get(key));
    }
    ui.horizontal_wrapped(|ui| {
        if m.retry.is_some() && ui.add_enabled(!busy, egui::Button::new(text::get("AGENT_RETRY")).small()).clicked() {
            action = Some(ReplyAction::Retry);
        }
        if ui.small_button(text::get("AGENT_COPY")).clicked() {
            ui.ctx().copy_text(m.text.clone());
        }
        if m.duration_ms > 0 {
            ui.weak(elapsed_text(m.duration_ms));
        }
        if m.tokens > 0 {
            let tokens = count_text("AGENT_TOKENS", m.tokens as usize);
            ui.weak(if m.estimated { format!("±{tokens}") } else { tokens });
        }
        if !m.changed.is_empty() {
            ui.weak(count_text("AGENT_GLYPH_COUNT", m.changed.len()));
        }
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_card(tool: &str, name: &str, ok: bool) -> Card {
        Card {
            step: ToolStep { tool: tool.into(), args: serde_json::json!({ "name": name }) },
            ok,
            changed: Vec::new(),
        }
    }

    #[test]
    fn tb63_consecutive_read_cards_merge_into_one_row() {
        let cards = vec![
            read_card("get_glyph", "n", true),
            read_card("get_glyph", "o", true),
            read_card("get_glyph", "H", true),
            read_card("get_glyph", "O", true),
            read_card("get_glyph", "bad", false),
            Card {
                step: ToolStep { tool: "set_glyph_contours".into(), args: serde_json::json!({ "name": "a" }) },
                ok: true,
                changed: vec!["a".into()],
            },
            read_card("get_glyph", "a", true),
        ];
        let groups = group_cards(&cards);
        assert_eq!(groups.len(), 4);
        match &groups[0] {
            CardGroup::ReadBatch { tool, cards: b, glyphs } => {
                assert_eq!(*tool, "get_glyph");
                assert_eq!(b.len(), 4);
                assert_eq!(glyphs, &["n", "o", "H", "O"]);
            }
            _ => panic!("expected ReadBatch"),
        }
        assert!(matches!(groups[1], CardGroup::Single(c) if !c.ok));
        assert!(matches!(groups[2], CardGroup::Single(c) if c.step.tool == "set_glyph_contours"));
        assert!(matches!(groups[3], CardGroup::Single(c) if c.step.tool == "get_glyph"));
    }
}
