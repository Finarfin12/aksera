//! Agent panel: a chat beside the canvas that runs design turns on a copy of the font.
//! Chats live in memory only and are never written into font files.

use super::*;
use egui_phosphor::regular as ico;
use font_editor_agent::chat_agent::{
    AgentMode, ApplyError, AskRequest, StagedChange, StagingFont, Progress, ReviewState, ToolStep, TurnOutcome, TurnRequest, TurnStatus,
    run_turn,
};
use font_editor_agent::skills::{
    SKILLS, active_token, complete_token, mention_candidates, skill_candidates, split_skill,
};
use crate::agent_skills_ui::SkillForm;
use font_editor_agent::user_skills::UserSkill;
use font_editor_agent::providers::{AiEngineMode, CliImageInput, run_cli_prompt_images, send_byok_prompt_images};
use font_editor_core::KerningModel;
use font_editor_agent::{
    PermissionLevel, keyring_store,
};
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

pub(crate) const AGENT_MIN: f32 = 280.0;
pub(crate) const AGENT_MAX: f32 = 480.0;
pub(crate) const AGENT_DEFAULT: f32 = 340.0;
const COMPOSER_ID: &str = "agent-composer-input";

/// One model call: the request to (answer, tokens).
pub(crate) type Ask = Box<dyn FnMut(&AskRequest<'_>) -> Result<(String, u64), String> + Send>;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ChangeState {
    None,
    Waiting,
    Applied,
    Undone,
    Discarded,
}

#[derive(Clone, Debug)]
pub(crate) struct Message {
    pub user: bool,
    pub text: String,
    pub work: Vec<ToolStep>,
    pub flagged: Vec<String>,
    pub score: Option<(u32, u32)>,
    pub duration_ms: u64,
    pub tokens: u64,
    pub changed: Vec<String>,
    pub state: ChangeState,
    pub review: ReviewState,
}

impl Message {
    fn new(user: bool, text: impl Into<String>) -> Self {
        Self {
            user,
            text: text.into(),
            work: Vec::new(),
            flagged: Vec::new(),
            score: None,
            duration_ms: 0,
            tokens: 0,
            changed: Vec::new(),
            state: ChangeState::None,
            review: ReviewState::Off,
        }
    }
}

/// The chats of one project.
#[derive(Default)]
pub(crate) struct Chats {
    pub list: Vec<Vec<Message>>,
    pub current: usize,
}

enum Event {
    Progress(Progress),
    Done(Box<TurnOutcome>),
}

struct Running {
    rx: mpsc::Receiver<Event>,
    cancel: Arc<AtomicBool>,
    project: String,
    chat: usize,
    /// The latest thought or tool call.
    progress: Option<Progress>,
    /// The request being sent and the limit of this turn.
    step: Option<(usize, usize)>,
    /// The result is being checked with a picture.
    reviewing: bool,
}

/// A change waiting for Apply.
struct Pending {
    change: StagedChange,
    project: String,
    chat: usize,
    message: usize,
}

/// The last applied change, the only one Undo can take back from the panel.
struct Applied {
    project: String,
    chat: usize,
    message: usize,
    depth: usize,
    kerning: KerningModel,
}

pub(crate) struct AgentState {
    pub open: bool,
    pub mode: AgentMode,
    pub auto: bool,
    pub input: String,
    pub chats: HashMap<String, Chats>,
    pub highlight: BTreeSet<String>,
    pub notice: String,
    pub(crate) skills: Vec<UserSkill>,
    /// The folder the skills were read from.
    pub(crate) skills_folder: Option<std::path::PathBuf>,
    pub(crate) skill_form: Option<SkillForm>,
    running: Option<Running>,
    stopped: Vec<mpsc::Receiver<Event>>,
    pending: Option<Pending>,
    applied: Option<Applied>,
}

impl Default for AgentState {
    fn default() -> Self {
        Self {
            open: false,
            mode: AgentMode::Ask,
            auto: false,
            input: String::new(),
            chats: HashMap::new(),
            highlight: BTreeSet::new(),
            notice: String::new(),
            skills: Vec::new(),
            skills_folder: None,
            skill_form: None,
            running: None,
            stopped: Vec::new(),
            pending: None,
            applied: None,
        }
    }
}

/// One tool call in the current app language.
fn pictures<'a>(ask: &AskRequest<'a>) -> Vec<&'a str> {
    ask.images.iter().map(|i| i.png_base64.as_str()).collect()
}

fn step_of(now: usize, limit: usize) -> String {
    text::get("AGENT_STEP_OF").replace("{n}", &now.to_string()).replace("{max}", &limit.to_string())
}

fn step_line(step: &ToolStep) -> String {
    crate::ai_ui::localized_tool_action_summary(&step.tool, &step.args, text::english())
}

/// A long summary stays on one line in a list.
fn short(text: &str) -> String {
    match text.char_indices().nth(44) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_string(),
    }
}

fn count_text(key: &str, n: usize) -> String {
    let key = if n == 1 { format!("{key}_ONE") } else { key.to_string() };
    text::get(&key).replace("{n}", &n.to_string())
}

impl EditorApp {
    pub(crate) fn toggle_agent(&mut self) {
        self.agent.open = !self.agent.open;
    }

    /// Sample chat for window screenshots with a throwaway profile. No AI is called.
    #[cfg(any(debug_assertions, feature = "qa"))]
    pub(crate) fn agent_seed_demo(&mut self, input: &str) {
        let english = text::english();
        self.stage.welcome = false;
        self.stage.recovery = false;
        self.agent.open = true;
        self.agent.mode = AgentMode::Agent;
        self.agent_new_chat();
        let mut reply = Message::new(false, if english { "Sample reply: sidebearings of A set to 50 units." } else { "Contoh balasan: jarak sisi A diatur ke 50 unit." });
        reply.work = vec![
            ToolStep { tool: "get_spacing".into(), args: serde_json::json!({ "glyphs": ["A"] }) },
            ToolStep { tool: "set_spacing".into(), args: serde_json::json!({ "items": [{ "glyph": "A", "left": 50, "right": 50 }] }) },
        ];
        reply.flagged = vec![if english { "Sample item that needs attention" } else { "Contoh hal yang perlu perhatian" }.into()];
        reply.score = Some((86, 92));
        reply.duration_ms = 4200;
        reply.tokens = 512;
        reply.changed = vec!["A".into()];
        reply.state = ChangeState::Applied;
        let ask = Message::new(true, if english { "Tidy the spacing of @A" } else { "Rapikan spasi @A" });
        if let Some(chat) = self.agent.chats.get_mut(&self.path).and_then(|c| c.list.get_mut(c.current)) {
            chat.extend([ask, reply]);
        }
        self.agent.input = input.into();
    }

    #[cfg(test)]
    pub(crate) fn agent_running(&self) -> bool {
        self.agent.running.is_some()
    }

    pub(crate) fn agent_chat(&self) -> &[Message] {
        self.agent
            .chats
            .get(&self.path)
            .and_then(|c| c.list.get(c.current))
            .map_or(&[], Vec::as_slice)
    }

    fn agent_message(&mut self, project: &str, chat: usize, message: usize) -> Option<&mut Message> {
        self.agent.chats.get_mut(project)?.list.get_mut(chat)?.get_mut(message)
    }

    pub(crate) fn agent_new_chat(&mut self) {
        let chats = self.agent.chats.entry(self.path.clone()).or_default();
        if chats.list.last().is_none_or(|c| !c.is_empty()) {
            chats.list.push(Vec::new());
        }
        chats.current = chats.list.len() - 1;
        self.agent.notice.clear();
    }

    /// The existing AI permission still counts: read only stays read only.
    fn agent_turn_mode(&self) -> AgentMode {
        if self.ai_permission == PermissionLevel::ReadOnly {
            AgentMode::Ask
        } else {
            self.agent.mode
        }
    }

    fn agent_needs_confirm(&self) -> bool {
        !self.agent.auto || !self.stage.settings.pro || self.ai_permission == PermissionLevel::Ask
    }

    /// Why Send cannot run right now.
    pub(crate) fn agent_blocker(&self) -> Option<&'static str> {
        if matches!(self.ai.config.mode, AiEngineMode::Off | AiEngineMode::Mcp) {
            return Some(text::get("AI_INAPP_OFF"));
        }
        if !self.ai_is_inapp_ready() {
            return Some(text::get("AI_TEST_FIRST"));
        }
        None
    }

    fn agent_over_limit(&self) -> bool {
        let limit = self.ai.config.session_token_limit;
        limit > 0 && self.ai.tokens_used_session >= limit
    }

    /// Whether the chosen AI can be shown a picture. A command without a known way to take one cannot.
    fn agent_reads_images(&self) -> bool {
        match self.ai.config.mode {
            AiEngineMode::Byok => self.ai_selected_model_supports_vision(),
            AiEngineMode::Cli => self.ai.config.active_cli().is_some_and(|c| c.image_input != CliImageInput::None),
            _ => false,
        }
    }

    pub(crate) fn agent_send(&mut self, ctx: &egui::Context) {
        if let Some(reason) = self.agent_blocker() {
            self.agent.notice = reason.to_string();
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let en = text::english();
        let ask: Ask = match self.ai.config.mode {
            AiEngineMode::Byok => {
                let provider = self.ai.config.active_provider().cloned();
                Box::new(move |ask| {
                    let p = provider.as_ref().ok_or("No provider")?;
                    let key = keyring_store::load_api_key(&p.id).ok().flatten().unwrap_or_default();
                    send_byok_prompt_images(p, &key, ask.system, ask.user, &pictures(ask))
                        .map(|r| (r.text, r.tokens_used))
                        .map_err(|e| e.localized(en))
                })
            }
            _ => {
                let cli = self.ai.config.active_cli().cloned();
                Box::new(move |ask| {
                    let c = cli.as_ref().ok_or("No CLI")?;
                    run_cli_prompt_images(c, &format!("{}\n{}", ask.system, ask.user), &pictures(ask), &stop)
                })
            }
        };
        self.agent_start(ctx, cancel, ask);
    }

    pub(crate) fn agent_start(&mut self, ctx: &egui::Context, cancel: Arc<AtomicBool>, mut ask: Ask) {
        let prompt = self.agent.input.trim().to_string();
        if prompt.is_empty() || self.agent.running.is_some() {
            return;
        }
        if self.agent_over_limit() {
            self.agent.notice = text::get("AI_TOKEN_LIMIT_REACHED").to_string();
            return;
        }
        self.agent_discard();
        self.agent.notice.clear();
        self.agent_skills_refresh(false);
        // Earlier (request, reply) pairs of this chat.
        let history: Vec<(String, String)> = self
            .agent_chat()
            .windows(2)
            .filter(|w| w[0].user && !w[1].user)
            .map(|w| (w[0].text.clone(), w[1].text.clone()))
            .collect();
        let req = TurnRequest {
            mode: self.agent_turn_mode(),
            prompt: prompt.clone(),
            history,
            english: text::english(),
            pro: self.stage.settings.pro,
            ui_blocked: self.stage.tour_active
                || self.stage.preferences_open
                || self.stage.help.is_some()
                || self.agent.skill_form.is_some(),
            tokens_used: self.ai.tokens_used_session,
            token_limit: self.ai.config.session_token_limit,
            reads_images: self.agent_reads_images(),
            review: self.stage.settings.preferences.agent_review,
            skills: self.agent.skills.clone(),
        };
        let source = StagingFont::capture(self);
        let project = self.path.clone();
        let chats = self.agent.chats.entry(project.clone()).or_default();
        if chats.list.is_empty() {
            chats.list.push(Vec::new());
            chats.current = 0;
        }
        let chat = chats.current;
        chats.list[chat].push(Message::new(true, prompt));
        self.agent.input.clear();
        let (tx, rx) = mpsc::channel();
        let stop = cancel.clone();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let outcome = run_turn(source, &req, &stop, &mut ask, |step| {
                let _ = tx.send(Event::Progress(step));
                repaint.request_repaint();
            });
            let _ = tx.send(Event::Done(Box::new(outcome)));
            repaint.request_repaint();
        });
        self.agent.running = Some(Running { rx, cancel, project, chat, progress: None, step: None, reviewing: false });
    }

    /// Stop at once. The copy the worker edits is thrown away, so the font stays as it was.
    pub(crate) fn agent_stop(&mut self) {
        let Some(run) = self.agent.running.take() else {
            return;
        };
        run.cancel.store(true, Ordering::SeqCst);
        if let Some(chat) = self.agent.chats.get_mut(&run.project).and_then(|c| c.list.get_mut(run.chat)) {
            chat.push(Message::new(false, text::get("AGENT_STOPPED")));
        }
        self.agent.stopped.push(run.rx);
    }

    pub(crate) fn poll_agent(&mut self, ctx: &egui::Context) {
        // Tokens of a stopped request still count against the session limit.
        let mut late = Vec::new();
        self.agent.stopped.retain(|rx| loop {
            match rx.try_recv() {
                Ok(Event::Done(out)) => late.push(out.tokens),
                Ok(_) => {}
                Err(mpsc::TryRecvError::Empty) => break true,
                Err(mpsc::TryRecvError::Disconnected) => break false,
            }
        });
        for tokens in late {
            self.ai_log_activity("agent", "agent", "STOPPED", tokens);
        }
        // Never change the font in the middle of a drag.
        if self.gesture.is_some() {
            return;
        }
        let mut outcome = None;
        let mut lost = false;
        if let Some(run) = self.agent.running.as_mut() {
            loop {
                match run.rx.try_recv() {
                    Ok(Event::Progress(Progress::Step { now, limit })) => run.step = Some((now, limit)),
                    Ok(Event::Progress(Progress::Reviewing)) => {
                        run.reviewing = true;
                        run.progress = None;
                    }
                    Ok(Event::Progress(step)) => run.progress = Some(step),
                    Ok(Event::Done(out)) => {
                        outcome = Some(*out);
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(std::time::Duration::from_millis(150));
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        lost = true;
                        break;
                    }
                }
            }
        }
        if lost
            && let Some(run) = self.agent.running.take()
                && let Some(chat) = self.agent.chats.get_mut(&run.project).and_then(|c| c.list.get_mut(run.chat)) {
                    chat.push(Message::new(false, text::get("AGENT_FAILED")));
                }
        let Some(out) = outcome else {
            return;
        };
        let Some(run) = self.agent.running.take() else {
            return;
        };
        self.agent_finish(run.project, run.chat, out);
    }

    fn agent_finish(&mut self, project: String, chat: usize, out: TurnOutcome) {
        let (status, note) = match &out.status {
            TurnStatus::Done => ("OK", None),
            TurnStatus::Cancelled => ("STOPPED", Some(text::get("AGENT_STOPPED").to_string())),
            TurnStatus::StepLimit => {
                let key = if out.change.is_some() { "AGENT_STEP_LIMIT_READY" } else { "AGENT_STEP_LIMIT" };
                ("LIMIT", Some(text::get(key).to_string()))
            }
            TurnStatus::Failed(e) => ("ERROR", Some(format!("{} {e}", text::get("AGENT_FAILED")))),
        };
        let mut message = Message::new(false, note.unwrap_or_else(|| out.reply.clone()));
        if !out.work.is_empty() {
            message.score = Some((out.check_before, out.check_after));
        }
        message.work = out.work;
        message.flagged = out.flagged;
        message.duration_ms = out.duration_ms;
        message.tokens = out.tokens;
        message.review = out.review;
        if out.change.is_some() {
            message.changed = out.changed_glyphs;
            message.state = ChangeState::Waiting;
        }
        self.ai_log_activity("agent", &message.text.chars().take(80).collect::<String>(), status, out.tokens);
        let Some(list) = self.agent.chats.get_mut(&project).and_then(|c| c.list.get_mut(chat)) else {
            return;
        };
        list.push(message);
        let index = list.len() - 1;
        if let Some(change) = out.change {
            // Work cut off at the step limit is never applied without a look.
            let unfinished = out.status == TurnStatus::StepLimit;
            self.agent.pending = Some(Pending { change, project, chat, message: index });
            if !unfinished && !self.agent_needs_confirm() {
                self.agent_apply();
            }
        }
    }

    /// Write the waiting change into the font as one undo step.
    pub(crate) fn agent_apply(&mut self) {
        let Some(p) = self.agent.pending.take() else {
            return;
        };
        let depth = self.stage.project_past.len();
        let result = if p.project != self.path || self.ai_permission == PermissionLevel::ReadOnly {
            Err(ApplyError::Stale)
        } else {
            p.change.apply(self, "Agent")
        };
        let state = match result {
            Ok(()) => {
                self.agent.applied = Some(Applied {
                    project: p.project.clone(),
                    chat: p.chat,
                    message: p.message,
                    depth: self.stage.project_past.len(),
                    kerning: self.document.kerning_model(),
                });
                self.fit = true;
                ChangeState::Applied
            }
            Err(e) => {
                if self.stage.project_past.len() > depth {
                    self.undo();
                    self.spacing.kern_model = self.document.kerning_model();
                }
                self.agent.notice = match e {
                    ApplyError::Stale => text::get("AGENT_STALE").to_string(),
                    ApplyError::Failed(e) => format!("{} {e}", text::get("AGENT_FAILED")),
                };
                ChangeState::Discarded
            }
        };
        if let Some(m) = self.agent_message(&p.project, p.chat, p.message) {
            m.state = state;
        }
    }

    pub(crate) fn agent_discard(&mut self) {
        if let Some(p) = self.agent.pending.take()
            && let Some(m) = self.agent_message(&p.project, p.chat, p.message) {
                m.state = ChangeState::Discarded;
            }
    }

    /// Take the whole turn back, but only while it is still the last change.
    pub(crate) fn agent_undo(&mut self) {
        let possible = self.agent.applied.as_ref().is_some_and(|a| {
            a.project == self.path
                && a.depth == self.stage.project_past.len()
                && a.kerning == self.document.kerning_model()
                && self.stage.project_past.last().is_some_and(|(_, after)| self.project_matches(after))
        });
        if !possible {
            self.agent.notice = text::get("AGENT_UNDO_BLOCKED").to_string();
            return;
        }
        let Some(a) = self.agent.applied.take() else {
            return;
        };
        self.undo();
        self.spacing.kern_model = self.document.kerning_model();
        self.agent.highlight.clear();
        self.agent.notice.clear();
        if let Some(m) = self.agent_message(&a.project, a.chat, a.message) {
            m.state = ChangeState::Undone;
        }
    }

    /// Mark the changed glyphs and open the first one.
    pub(crate) fn agent_show(&mut self, names: &[String]) {
        self.agent.highlight = names.iter().cloned().collect();
        let all = self.document.names();
        let Some(first) = names.iter().find(|n| all.contains(n)) else {
            return;
        };
        if let Some(ch) = self.document.char_of(first)
            && let Some(category) = (0..5).find(|&i| font_editor_core::western_latin(i).contains(&ch)) {
                self.category = category;
            }
        self.open_glyph(first.clone());
    }

    pub(crate) fn agent_panel_ui(&mut self, ui: &mut egui::Ui) {
        self.agent_skills_refresh(false);
        let back = self.backdrop();
        egui::Panel::top("agent-head")
            .frame(egui::Frame::new().inner_margin(egui::Margin::same(6)).fill(back))
            .show(ui, |ui| self.agent_header(ui));
        egui::Panel::bottom("agent-compose")
            .frame(egui::Frame::new().inner_margin(egui::Margin::same(6)).fill(back))
            .show(ui, |ui| {
                self.agent_strip(ui);
                self.agent_composer(ui);
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(egui::Margin::same(6)).fill(back))
            .show(ui, |ui| self.agent_messages(ui));
    }

    fn agent_header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.strong(text::get("AGENT"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon(ui, ico::X, "AGENT_CLOSE").clicked() {
                    self.agent.open = false;
                }
                let settings = ui.menu_button(ico::GEAR, |ui| {
                    let pro = self.stage.settings.pro;
                    ui.label(text::get("AGENT_APPLY_MODE"));
                    ui.radio_value(&mut self.agent.auto, false, text::get("AGENT_CONFIRM"));
                    ui.add_enabled_ui(pro, |ui| {
                        ui.radio_value(&mut self.agent.auto, true, text::get("AGENT_AUTO"));
                    });
                    if !pro {
                        ui.small(text::get("AGENT_AUTO_PRO"));
                    }
                    ui.separator();
                    if ui.checkbox(&mut self.stage.settings.preferences.agent_review, text::get("AGENT_REVIEW")).changed() {
                        self.persist_settings();
                    }
                    ui.separator();
                    if ui.button(text::get("AGENT_AI_SETTINGS")).clicked() {
                        ui.close();
                        self.dispatch("preferences");
                    }
                });
                label(&settings.response, "AGENT_SETTINGS");
                let mut open = None;
                let skills = ui.menu_button("/", |ui| {
                    let mut chosen = None;
                    for skill in &SKILLS {
                        let name = format!("{}  {}", skill.slash(text::english()), if text::english() { skill.title_en } else { skill.title_id });
                        let hint = if text::english() { skill.summary_en } else { skill.summary_id };
                        let allowed = skill.allowed_modes.contains(&self.agent.mode);
                        if ui.add_enabled(allowed, egui::Button::new(name)).on_hover_text(hint).clicked() {
                            chosen = Some(skill.slash(text::english()).to_string());
                            ui.close();
                        }
                    }
                    if !self.agent.skills.is_empty() {
                        ui.separator();
                        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                            for skill in &self.agent.skills {
                                ui.horizontal(|ui| {
                                    let name = format!("/{}  {}", skill.name, short(&skill.summary));
                                    if ui.button(name).on_hover_text(&skill.summary).clicked() {
                                        chosen = Some(format!("/{}", skill.name));
                                        ui.close();
                                    }
                                    let hint = text::get("AGENT_SKILL_EDIT_NAMED").replace("{name}", &skill.name);
                                    let edit = ui.button(ico::PENCIL_SIMPLE).on_hover_text(&hint);
                                    edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &hint));
                                    if edit.clicked() {
                                        open = Some(Some(skill.name.clone()));
                                        ui.close();
                                    }
                                });
                            }
                        });
                    }
                    ui.separator();
                    if ui.button(text::get("AGENT_SKILL_NEW")).clicked() {
                        open = Some(None);
                        ui.close();
                    }
                    if let Some(slash) = chosen {
                        let rest = split_skill(&self.agent.input, &self.agent.skills).1.to_string();
                        self.agent.input = format!("{slash} {rest}");
                    }
                });
                label(&skills.response, "AGENT_SKILLS");
                if let Some(name) = open {
                    self.agent_skill_open(name.as_deref());
                }
                let history = ui.menu_button(ico::CLOCK_COUNTER_CLOCKWISE, |ui| {
                    let Some(chats) = self.agent.chats.get_mut(&self.path) else {
                        ui.weak(text::get("AGENT_NO_HISTORY"));
                        return;
                    };
                    let mut chosen = None;
                    for (i, chat) in chats.list.iter().enumerate().rev() {
                        let Some(first) = chat.first() else { continue };
                        let title: String = first.text.chars().take(40).collect();
                        if ui.selectable_label(i == chats.current, title).clicked() {
                            chosen = Some(i);
                            ui.close();
                        }
                    }
                    if let Some(i) = chosen {
                        chats.current = i;
                    }
                });
                label(&history.response, "AGENT_HISTORY");
                if icon(ui, ico::PLUS, "AGENT_NEW_CHAT").clicked() {
                    self.agent_new_chat();
                }
            });
        });
    }

    fn agent_messages(&mut self, ui: &mut egui::Ui) {
        let messages = self.agent_chat().to_vec();
        egui::ScrollArea::vertical()
            .id_salt("agent-messages")
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if messages.is_empty() {
                    ui.weak(text::get("AGENT_EMPTY"));
                }
                for (i, m) in messages.iter().enumerate() {
                    ui.push_id(i, |ui| {
                        if m.user {
                            self.card(ui).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(&m.text);
                            });
                        } else {
                            agent_reply(ui, m);
                        }
                    });
                    ui.add_space(6.0);
                }
                if let Some(run) = &self.agent.running {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(text::get(if run.reviewing { "AGENT_REVIEWING" } else { "AGENT_WORKING" }));
                        if let Some((now, limit)) = run.step {
                            ui.weak(step_of(now, limit));
                        }
                    });
                    match &run.progress {
                        Some(Progress::Thought(thought)) => {
                            ui.weak(thought);
                        }
                        Some(Progress::Tool(step)) => {
                            ui.weak(step_line(step));
                        }
                        Some(Progress::Step { .. } | Progress::Reviewing) | None => {}
                    }
                }
            });
    }

    /// The bar for the change that waits for Apply, or the last one applied.
    fn agent_strip(&mut self, ui: &mut egui::Ui) {
        if !self.agent.notice.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.agent.notice);
        }
        let latest = self
            .agent_chat()
            .iter()
            .rev()
            .find(|m| matches!(m.state, ChangeState::Waiting | ChangeState::Applied))
            .map(|m| (m.state.clone(), m.changed.clone()));
        let Some((state, names)) = latest else {
            return;
        };
        let waiting = state == ChangeState::Waiting;
        self.card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let key = if waiting { "AGENT_WILL_CHANGE" } else { "AGENT_CHANGED" };
            ui.label(count_text(key, names.len()));
            if waiting {
                ui.small(names.join(", "));
            }
            ui.horizontal_wrapped(|ui| {
                if waiting {
                    if ui.button(text::get("AGENT_APPLY")).clicked() {
                        self.agent_apply();
                    }
                    if ui.button(text::get("AGENT_DISCARD")).clicked() {
                        self.agent_discard();
                    }
                } else {
                    if ui.button(text::get("AGENT_SHOW")).clicked() {
                        self.agent_show(&names);
                    }
                    if ui.button(text::get("AGENT_UNDO")).clicked() {
                        self.agent_undo();
                    }
                }
            });
        });
    }

    fn agent_suggestions(&self) -> Vec<(String, String)> {
        match active_token(&self.agent.input) {
            Some(('@', query)) => {
                let glyphs = self.document.names();
                let groups: Vec<String> = self.document.kerning_model().groups.keys().cloned().collect();
                mention_candidates(query, &glyphs, &groups, 8)
                    .into_iter()
                    .map(|c| (c.clone(), c))
                    .collect()
            }
            Some(('/', query)) => skill_candidates(query, self.agent.mode, &self.agent.skills)
                .into_iter()
                .map(|s| {
                    let slash = s.slash(text::english());
                    let shown = format!("{slash}  {}", short(s.title(text::english())));
                    (slash, shown)
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn agent_complete(&mut self, choice: &str) {
        self.agent.input = complete_token(&self.agent.input, choice);
    }

    fn agent_composer(&mut self, ui: &mut egui::Ui) {
        let id = egui::Id::unique(COMPOSER_ID);
        let focused = ui.memory(|m| m.has_focus(id));
        let suggestions = self.agent_suggestions();
        let mut chosen = None;
        let mut send = false;
        if focused {
            // The panel shortcut also works while typing here.
            let toggle = commands::command("toggle_agent");
            if let Some((modifiers, key)) = preferences::parse_shortcut(&self.shortcut(toggle))
                && ui.input_mut(|i| i.consume_key(modifiers, key)) {
                    self.agent.open = false;
                }
            ui.input_mut(|i| {
                // egui ignores an extra Shift when matching, and Shift+Enter is a new line.
                if i.modifiers.shift {
                    return;
                }
                if !suggestions.is_empty() && i.consume_key(egui::Modifiers::NONE, egui::Key::Tab) {
                    chosen = Some(suggestions[0].0.clone());
                }
                send = i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
            });
        }
        if !suggestions.is_empty() {
            egui::ScrollArea::vertical().id_salt("agent-suggestions").max_height(160.0).show(ui, |ui| {
                for (value, shown) in &suggestions {
                    if ui.selectable_label(false, shown).clicked() {
                        chosen = Some(value.clone());
                    }
                }
            });
        }
        ui.add(
            egui::TextEdit::multiline(&mut self.agent.input)
                .id(id)
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .hint_text(text::get("AGENT_PLACEHOLDER")),
        );
        if let Some(choice) = chosen {
            self.agent_complete(&choice);
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            let end = egui::text::CCursor::new(self.agent.input.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            state.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
        }
        self.agent_engine_picker(ui);
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.agent.mode, AgentMode::Ask, text::get("AGENT_MODE_ASK"));
            ui.selectable_value(&mut self.agent.mode, AgentMode::Agent, text::get("AGENT_MODE_AGENT"));
            if self.agent.mode == AgentMode::Agent {
                ui.separator();
                ui.selectable_value(&mut self.agent.auto, false, text::get("AGENT_CONFIRM"));
                let pro = self.stage.settings.pro;
                if ui
                    .add_enabled(pro, egui::Button::selectable(self.agent.auto, text::get("AGENT_AUTO")))
                    .on_disabled_hover_text(text::get("AGENT_AUTO_PRO"))
                    .clicked()
                {
                    self.agent.auto = true;
                }
            }
        });
        if self.agent.mode == AgentMode::Agent && self.ai_permission == PermissionLevel::ReadOnly {
            ui.small(text::get("AGENT_READ_ONLY"));
        }
        if self.agent.running.is_some() {
            if ui.button(text::get("AGENT_STOP")).clicked() {
                self.agent_stop();
            }
        } else {
            let blocker = self.agent_blocker();
            let ready = blocker.is_none() && !self.agent.input.trim().is_empty();
            if ui.add_enabled(ready, egui::Button::new(text::get("AGENT_SEND"))).clicked() {
                send = true;
            }
            if let Some(reason) = blocker {
                ui.small(reason);
            }
        }
        if send && self.agent.running.is_none() {
            self.agent_send(&ui.ctx().clone());
        }
    }

    /// Provider or command line tool, and the model of a provider.
    fn agent_engine_picker(&mut self, ui: &mut egui::Ui) {
        let config = &self.ai.config;
        let current = match config.mode {
            AiEngineMode::Byok => config.active_provider().map(|p| p.name.clone()),
            AiEngineMode::Cli => config.active_cli().map(|c| c.name.clone()),
            _ => None,
        }
        .unwrap_or_else(|| text::get("AGENT_PICK_ENGINE").to_string());
        let mut chosen: Option<(AiEngineMode, String)> = None;
        let mut model = None;
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("agent-engine").selected_text(current).show_ui(ui, |ui| {
                for p in &self.ai.config.providers {
                    let on = self.ai.config.mode == AiEngineMode::Byok && self.ai.config.active_provider_id == p.id;
                    if ui.selectable_label(on, &p.name).clicked() {
                        chosen = Some((AiEngineMode::Byok, p.id.clone()));
                    }
                }
                for c in &self.ai.config.clis {
                    let on = self.ai.config.mode == AiEngineMode::Cli && self.ai.config.active_cli_id == c.id;
                    if ui.selectable_label(on, &c.name).clicked() {
                        chosen = Some((AiEngineMode::Cli, c.id.clone()));
                    }
                }
            });
            if self.ai.config.mode == AiEngineMode::Byok
                && let Some(p) = self.ai.config.active_provider() {
                    egui::ComboBox::from_id_salt("agent-model").selected_text(&p.selected_model).show_ui(ui, |ui| {
                        for m in self.ai.models_cache.models_for(&p.id) {
                            if ui.selectable_label(m.id == p.selected_model, &m.display_name).clicked() {
                                model = Some(m.id.clone());
                            }
                        }
                    });
                }
        });
        if let Some(model) = model {
            if let Some(p) = self.ai.config.active_provider_mut() {
                p.selected_model = model;
            }
            self.ai_save_config();
        }
        if let Some((mode, id)) = chosen {
            self.ai.config.mode = mode;
            if mode == AiEngineMode::Byok {
                self.ai.config.active_provider_id = id;
            } else {
                self.ai.config.active_cli_id = id;
                self.start_cli_detection();
            }
            self.ai_save_config();
        }
    }
}

fn label(response: &egui::Response, key: &'static str) {
    let name = text::get(key);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    response.clone().on_hover_text(name);
}

fn icon(ui: &mut egui::Ui, glyph: &str, key: &'static str) -> egui::Response {
    let response = ui.button(glyph);
    label(&response, key);
    response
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

fn agent_reply(ui: &mut egui::Ui, m: &Message) {
    ui.label(&m.text);
    if !m.work.is_empty() {
        egui::CollapsingHeader::new(text::get("AGENT_WORK")).default_open(true).show(ui, |ui| {
            for line in &m.work {
                ui.small(step_line(line));
            }
            if let Some(key) = review_note(m.review) {
                ui.small(text::get(key));
            }
        });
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
    let state = match m.state {
        ChangeState::Undone => Some("AGENT_STATE_UNDONE"),
        ChangeState::Discarded => Some("AGENT_STATE_DISCARDED"),
        _ => None,
    };
    if let Some(key) = state {
        ui.weak(text::get(key));
    }
    ui.horizontal_wrapped(|ui| {
        if ui.small_button(text::get("AGENT_COPY")).clicked() {
            ui.ctx().copy_text(m.text.clone());
        }
        if m.duration_ms > 0 {
            let seconds = format!("{:.1}", m.duration_ms as f64 / 1000.0);
            let seconds = if text::english() { seconds } else { seconds.replace('.', ",") };
            ui.weak(text::get("AGENT_SECONDS").replace("{n}", &seconds));
        }
        if m.tokens > 0 {
            ui.weak(count_text("AGENT_TOKENS", m.tokens as usize));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use font_editor_agent::FontHost;
    use font_editor_agent::providers::UserCli;
    use font_editor_core::rectangle;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    fn app() -> EditorApp {
        let mut app = EditorApp::default();
        app.stage.settings.pro = true;
        for (name, top) in [("A", 700.0), ("n", 500.0)] {
            if !app.document.names().iter().any(|n| n == name) {
                app.create_glyph(name, name.chars().next().map(u32::from), 500.0).unwrap();
            }
            let glyph = Glyph { contours: vec![rectangle((10.0, 0.0).into(), (300.0, top).into())], width: 500.0, ..Glyph::default() };
            app.set_glyph(name, glyph).unwrap();
        }
        app.agent.open = true;
        app.agent.mode = AgentMode::Agent;
        app
    }

    fn scripted() -> Ask {
        let answers = [
            r#"{"tool_calls":[{"name":"set_spacing","arguments":{"items":[{"glyph":"A","left":40,"right":40}]}}]}"#,
            r#"{"tool_calls":[{"name":"set_kerning","arguments":{"pairs":[{"left":"A","right":"n","value":-30}]}}]}"#,
            r#"{"tool_calls":[],"final_reply":"Spacing tidied."}"#,
        ];
        let mut next = 0;
        Box::new(move |_| {
            next += 1;
            Ok((answers[(next - 1).min(2)].to_string(), 10))
        })
    }

    fn start(app: &mut EditorApp, ctx: &egui::Context, ask: Ask) {
        app.agent.input = "tidy @A".into();
        app.agent_start(ctx, Arc::new(AtomicBool::new(false)), ask);
    }

    fn wait(app: &mut EditorApp, ctx: &egui::Context) {
        let started = Instant::now();
        while app.agent_running() {
            assert!(started.elapsed() < Duration::from_secs(20), "the turn did not finish");
            std::thread::sleep(Duration::from_millis(5));
            app.poll_agent(ctx);
        }
    }

    #[test]
    fn ta06_apply_is_one_undo_and_the_panel_undo_restores_the_font() {
        let (mut app, ctx) = (app(), egui::Context::default());
        let before = StagingFont::capture(&app);
        let depth = app.stage.project_past.len();
        start(&mut app, &ctx, scripted());
        wait(&mut app, &ctx);
        let reply = app.agent_chat().last().unwrap().clone();
        assert_eq!(reply.state, ChangeState::Waiting);
        assert_eq!(reply.changed, ["A", "n"]);
        assert!(reply.score.is_some() && reply.tokens == 30);
        assert!(before.same_font(&StagingFont::capture(&app)), "nothing changes before Apply");
        app.agent_apply();
        assert_eq!(app.stage.project_past.len(), depth + 1);
        assert!(!before.same_font(&StagingFont::capture(&app)));
        app.agent_undo();
        assert!(before.same_font(&StagingFont::capture(&app)), "{}", app.agent.notice);
        assert_eq!(app.stage.project_past.len(), depth);
        assert_eq!(app.agent_chat().last().unwrap().state, ChangeState::Undone);
    }

    #[test]
    fn ta06_automatic_applies_and_plain_undo_takes_the_whole_turn() {
        let (mut app, ctx) = (app(), egui::Context::default());
        app.agent.auto = true;
        let before = StagingFont::capture(&app);
        start(&mut app, &ctx, scripted());
        wait(&mut app, &ctx);
        assert_eq!(app.agent_chat().last().unwrap().state, ChangeState::Applied);
        app.dispatch("undo");
        assert!(before.same_font(&StagingFont::capture(&app)));
    }

    #[test]
    fn ta06_panel_undo_refuses_when_newer_changes_exist() {
        let (mut app, ctx) = (app(), egui::Context::default());
        app.agent.auto = true;
        start(&mut app, &ctx, scripted());
        wait(&mut app, &ctx);
        let mut kerning = app.document.kerning_model();
        kerning.pairs.insert(("A".into(), "n".into()), -99);
        app.set_kerning_model(kerning.clone()).unwrap();
        app.agent_undo();
        assert_eq!(app.document.kerning_model(), kerning);
        assert!(!app.agent.notice.is_empty());
    }

    #[test]
    fn tb08_work_at_the_step_limit_waits_even_in_automatic() {
        let (mut app, ctx) = (app(), egui::Context::default());
        app.agent.auto = true;
        assert!(!app.agent_needs_confirm(), "Automatic with Pro applies a finished turn by itself");
        let before = StagingFont::capture(&app);
        let (reached, at_first) = mpsc::channel();
        let (release, gate) = mpsc::channel::<()>();
        let mut calls = 0;
        start(&mut app, &ctx, Box::new(move |_| {
            calls += 1;
            if calls == 1 {
                reached.send(()).unwrap();
                gate.recv().ok();
            }
            let side = 20 + calls;
            Ok((format!(r#"{{"tool_calls":[{{"name":"set_spacing","arguments":{{"items":[{{"glyph":"A","left":{side},"right":{side}}}]}}}}]}}"#), 1))
        }));
        at_first.recv_timeout(Duration::from_secs(10)).unwrap();
        app.poll_agent(&ctx);
        assert_eq!(app.agent.running.as_ref().unwrap().step, Some((1, 24)));
        // The app language is global and another test may switch it.
        assert_eq!(text::in_language("AGENT_STEP_OF", true), "Step {n} of {max}");
        assert_eq!(text::in_language("AGENT_STEP_OF", false), "Langkah {n} dari {max}");
        let shown = step_of(5, 24);
        assert!(["Step 5 of 24", "Langkah 5 dari 24"].contains(&shown.as_str()));
        release.send(()).unwrap();
        wait(&mut app, &ctx);
        let reply = app.agent_chat().last().unwrap().clone();
        assert_eq!(reply.state, ChangeState::Waiting);
        assert_eq!(reply.text, text::get("AGENT_STEP_LIMIT_READY"));
        assert_eq!(reply.tokens, 24);
        assert!(before.same_font(&StagingFont::capture(&app)), "nothing changes before Apply");
        app.agent_apply();
        assert!(!before.same_font(&StagingFont::capture(&app)));
        assert_eq!(app.agent_chat().last().unwrap().state, ChangeState::Applied);
    }

    fn cli(image_input: CliImageInput) -> UserCli {
        UserCli { id: "c".into(), name: "c".into(), command: "c".into(), version_args: vec![], prompt_args: vec![], prompt_stdin: true, image_input }
    }

    #[test]
    fn tb11_only_a_command_with_a_picture_input_reads_images() {
        let mut app = app();
        app.ai.config.mode = AiEngineMode::Cli;
        app.ai.config.active_cli_id = "c".into();
        for (input, reads) in [
            (CliImageInput::ClaudeStream, true),
            (CliImageInput::FileFlag("-i".into()), true),
            (CliImageInput::None, false),
        ] {
            app.ai.config.clis = vec![cli(input)];
            assert_eq!(app.agent_reads_images(), reads);
        }
        // Other features still treat every command as text only.
        app.ai.config.clis = vec![cli(CliImageInput::ClaudeStream)];
        assert!(!app.ai_selected_model_supports_vision());
    }

    #[test]
    fn tb09_the_reply_keeps_what_became_of_the_picture_check() {
        let (mut app, ctx) = (app(), egui::Context::default());
        app.ai.config.mode = AiEngineMode::Cli;
        app.ai.config.active_cli_id = "c".into();
        app.ai.config.clis = vec![cli(CliImageInput::ClaudeStream)];
        assert!(app.stage.settings.preferences.agent_review, "the check starts switched on");
        start(&mut app, &ctx, scripted());
        wait(&mut app, &ctx);
        let reply = app.agent_chat().last().unwrap().clone();
        assert_eq!((reply.review, reply.text.as_str()), (ReviewState::Kept, "Spacing tidied."));
        assert_eq!(reply.state, ChangeState::Waiting);

        app.stage.settings.preferences.agent_review = false;
        start(&mut app, &ctx, scripted());
        wait(&mut app, &ctx);
        assert_eq!(app.agent_chat().last().unwrap().review, ReviewState::Off);
    }

    #[test]
    fn tb09_the_switch_is_saved_and_older_settings_start_with_it_on() {
        let old: crate::preferences::Preferences = serde_json::from_str("{}").unwrap();
        assert!(old.agent_review);
        let off = crate::preferences::Preferences { agent_review: false, ..old };
        let read: crate::preferences::Preferences = serde_json::from_str(&serde_json::to_string(&off).unwrap()).unwrap();
        assert!(!read.agent_review);
    }

    #[test]
    fn ta07_a_font_edited_meanwhile_is_not_overwritten() {
        let (mut app, ctx) = (app(), egui::Context::default());
        start(&mut app, &ctx, scripted());
        wait(&mut app, &ctx);
        let mut glyph = app.get_glyph("A").unwrap();
        glyph.width = 777.0;
        app.set_glyph("A", glyph).unwrap();
        let edited = StagingFont::capture(&app);
        let depth = app.stage.project_past.len();
        app.agent_apply();
        assert!(edited.same_font(&StagingFont::capture(&app)));
        assert_eq!(app.stage.project_past.len(), depth);
        assert_eq!(app.agent_chat().last().unwrap().state, ChangeState::Discarded);
        assert_eq!(app.agent.notice, text::get("AGENT_STALE"));
    }

    #[test]
    fn ta08_stop_leaves_no_partial_change() {
        let (mut app, ctx) = (app(), egui::Context::default());
        app.agent.auto = true;
        let before = StagingFont::capture(&app);
        let depth = app.stage.project_past.len();
        let (reached, at_second) = mpsc::channel();
        let (release, gate) = mpsc::channel::<()>();
        let mut inner = scripted();
        let calls = Mutex::new(0);
        start(&mut app, &ctx, Box::new(move |ask| {
            let mut n = calls.lock().unwrap();
            *n += 1;
            if *n == 2 {
                reached.send(()).unwrap();
                gate.recv().ok();
            }
            inner(ask)
        }));
        at_second.recv_timeout(Duration::from_secs(20)).unwrap();
        app.agent_stop();
        assert!(!app.agent_running());
        release.send(()).unwrap();
        let started = Instant::now();
        while !app.agent.stopped.is_empty() {
            assert!(started.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
            app.poll_agent(&ctx);
        }
        assert!(before.same_font(&StagingFont::capture(&app)));
        assert_eq!(app.stage.project_past.len(), depth);
        assert_eq!(app.agent_chat().last().unwrap().text, text::get("AGENT_STOPPED"));
        assert!(app.ai.tokens_used_session > 0, "tokens of the stopped request still count");
    }

    #[test]
    fn ta09_completion_inserts_glyphs_and_skills_in_the_composer() {
        let mut app = app();
        app.agent.input = "look at @".into();
        assert!(app.agent_suggestions().iter().any(|(v, _)| v.starts_with('@')));
        app.agent_complete("@A");
        assert_eq!(app.agent.input, "look at @A ");
        app.agent.input = "/".into();
        let (slash, _) = app.agent_suggestions()[0].clone();
        app.agent_complete(&slash);
        assert_eq!(app.agent.input, format!("{slash} "));
    }

    #[test]
    fn ta10_show_opens_and_marks_the_changed_glyphs() {
        let mut app = app();
        app.stage.overview = true;
        app.stage.tab = 2;
        app.agent_show(&["A".into(), "n".into()]);
        assert_eq!(app.active_name, "A");
        assert!(!app.stage.overview && app.stage.tab == 0);
        assert!(app.agent.highlight.contains("n"));
    }

    #[test]
    fn ta11_every_agent_string_is_plain_in_both_languages() {
        let keys: BTreeSet<&str> = include_str!("../../../strings/en/ui.json")
            .lines()
            .filter_map(|l| l.trim().strip_prefix('"')?.split_once('"').map(|(k, _)| k))
            .filter(|k| k.starts_with("AGENT") || *k == "HELP_AGENT")
            .collect();
        assert!(keys.len() > 30);
        for key in keys {
            for en in [false, true] {
                let value = text::in_language(key, en);
                let low = value.to_lowercase();
                assert!(value != "?" && !low.contains("opsional") && !low.contains("default"), "{key}: {value}");
                assert!(!value.contains(['(', ')']) && !low.contains("ufo"), "{key}: {value}");
            }
        }
    }

    /// One frame of the composer with these keys held and pressed.
    fn composer_frame(app: &mut EditorApp, ctx: &egui::Context, modifiers: egui::Modifiers, key: Option<egui::Key>) {
        let mut events = vec![egui::Event::ModifiersChanged(modifiers)];
        if let Some(key) = key {
            events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
        }
        let input = egui::RawInput { events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            egui::Panel::left("agent-test").exact_size(AGENT_DEFAULT).show(ui, |ui| app.agent_composer(ui));
        });
        out.textures_delta.clear();
    }

    fn focused_composer(text: &str) -> (EditorApp, egui::Context) {
        let (mut app, ctx) = (app(), egui::Context::default());
        app.agent.input = text.into();
        composer_frame(&mut app, &ctx, egui::Modifiers::NONE, None);
        ctx.memory_mut(|m| m.request_focus(egui::Id::unique(COMPOSER_ID)));
        composer_frame(&mut app, &ctx, egui::Modifiers::NONE, None);
        (app, ctx)
    }

    #[test]
    fn enter_sends_and_shift_enter_adds_a_line() {
        // No AI engine is set in this profile, so a send attempt shows up as a notice.
        let (mut app, ctx) = focused_composer("hello");
        composer_frame(&mut app, &ctx, egui::Modifiers::SHIFT, Some(egui::Key::Enter));
        assert!(app.agent.notice.is_empty(), "Shift+Enter must not send");
        assert!(app.agent.input.contains('\n'), "{:?}", app.agent.input);
        let typed = app.agent.input.clone();
        composer_frame(&mut app, &ctx, egui::Modifiers::NONE, Some(egui::Key::Enter));
        assert!(!app.agent.notice.is_empty(), "Enter must send");
        assert_eq!(app.agent.input, typed);
    }

    #[test]
    fn enter_during_a_turn_keeps_the_typed_text() {
        let (mut app, ctx) = focused_composer("hello");
        let (release, gate) = mpsc::channel::<()>();
        app.agent_start(&ctx, Arc::new(AtomicBool::new(false)), Box::new(move |_| {
            gate.recv().ok();
            Ok((r#"{"final_reply":"ok"}"#.to_string(), 1))
        }));
        assert!(app.agent_running());
        app.agent.input = "next request".into();
        composer_frame(&mut app, &ctx, egui::Modifiers::NONE, Some(egui::Key::Enter));
        assert_eq!(app.agent.input, "next request");
        release.send(()).unwrap();
        wait(&mut app, &ctx);
        assert_eq!(app.agent.input, "next request");
    }

    #[test]
    fn a_follow_up_sends_the_earlier_request_and_reply() {
        let (mut app, ctx) = (app(), egui::Context::default());
        let (seen, prompts) = mpsc::channel();
        for prompt in ["first question", "second question"] {
            let seen = seen.clone();
            app.agent.input = prompt.into();
            app.agent_start(&ctx, Arc::new(AtomicBool::new(false)), Box::new(move |ask| {
                seen.send(ask.user.to_string()).unwrap();
                Ok((r#"{"final_reply":"first answer"}"#.to_string(), 1))
            }));
            wait(&mut app, &ctx);
        }
        let second = prompts.try_iter().nth(1).unwrap();
        assert!(second.contains("Earlier request: first question\nEarlier reply: first answer"), "{second}");
    }

    #[test]
    fn every_agent_tool_has_a_label_in_both_languages() {
        for tool in font_editor_agent::A1_TOOLS {
            let key = crate::ai_ui::tool_label_key(tool.name).unwrap_or_else(|| panic!("no label: {}", tool.name));
            for english in [true, false] {
                assert_ne!(text::in_language(key, english), "?", "{key}");
            }
        }
    }

    #[test]
    fn work_lines_follow_the_app_language() {
        let step = |tool: &str, args: serde_json::Value| ToolStep { tool: tool.into(), args };
        let one = step("set_spacing", serde_json::json!({ "items": [{}] }));
        let two = step("set_spacing", serde_json::json!({ "items": [{}, {}] }));
        let style = step("transform_glyphs", serde_json::json!({ "effect": "slant", "glyphs": ["A"] }));
        let checks = step("run_checks", serde_json::json!({}));
        text::set_english(true);
        assert_eq!(step_line(&one), "Set spacing (1 glyph)");
        assert_eq!(step_line(&two), "Set spacing (2 glyphs)");
        assert_eq!(step_line(&style), "Transform glyph style (Slant, 1 glyph)");
        assert_eq!(step_line(&checks), "Run glyph checks");
        text::set_english(false);
        assert_eq!(step_line(&one), "Atur spasi (1 glyph)");
        assert_eq!(step_line(&two), "Atur spasi (2 glyph)");
        assert_eq!(step_line(&style), "Ubah gaya glyph (Miringkan, 1 glyph)");
        assert_eq!(step_line(&checks), "Periksa glyph");
        text::set_english(true);
    }

    #[test]
    fn counts_use_the_singular_only_for_one() {
        text::set_english(true);
        for (key, one, many) in [
            ("AGENT_CHANGED", "Changed 1 glyph", "Changed 2 glyphs"),
            ("AGENT_WILL_CHANGE", "Ready to change 1 glyph", "Ready to change 2 glyphs"),
            ("AGENT_TOKENS", "1 token", "2 tokens"),
        ] {
            assert_eq!(count_text(key, 1), one);
            assert_eq!(count_text(key, 2), many);
        }
        text::set_english(false);
        assert_eq!(count_text("AGENT_CHANGED", 1), "1 glyph diubah");
        assert_eq!(count_text("AGENT_CHANGED", 2), "2 glyph diubah");
        text::set_english(true);
    }

    #[test]
    fn ta09_skill_names_follow_the_app_language() {
        let mut app = app();
        app.agent.input = "/".into();
        for english in [true, false] {
            text::set_english(english);
            let shown: Vec<String> = app.agent_suggestions().into_iter().map(|s| s.0).collect();
            assert!(!shown.is_empty());
            for skill in SKILLS.iter() {
                assert!(!shown.contains(&skill.slash(!english).to_string()), "{shown:?}");
            }
            assert!(shown.contains(&SKILLS[0].slash(english).to_string()), "{shown:?}");
        }
        text::set_english(true);
    }

    #[test]
    fn panel_toggles_and_draws_at_both_widths() {
        let mut app = app();
        app.agent.open = false;
        app.dispatch("toggle_agent");
        assert!(app.agent.open);
        let ctx = egui::Context::default();
        start(&mut app, &ctx, scripted());
        wait(&mut app, &ctx);
        app.agent.input = "@".into();
        for width in [AGENT_MIN, AGENT_MAX] {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::Panel::left("agent-test").exact_size(width).show(ui, |ui| app.agent_panel_ui(ui));
            });
            out.textures_delta.clear();
        }
        app.agent_new_chat();
        assert!(app.agent_chat().is_empty());
    }
}
