//! Agent panel: a chat beside the canvas that runs design turns on a copy of the font.
//! Chats live in memory only and are never written into font files.

use super::*;
use egui_phosphor::regular as ico;
use font_editor_agent::chat_agent::{
    AgentMode, ApplyError, AskRequest, StagingFont, Progress, ReviewState, ToolStep, TurnOutcome, TurnRequest, TurnStatus,
    run_turn,
};
use font_editor_agent::skills::{
    SKILLS, active_token, complete_token, mention_candidates, skill_candidates, split_skill,
};
use crate::agent_choices::{CHOICE_MAX, Choice, ChoiceAction, ChoiceSet, agent_choices_ui};
use crate::agent_extras::{Card, Draft, Queued, Reference, ReplyAction, agent_cards, agent_reply, elapsed_text};
use crate::agent_brief_ui::BriefForm;
use crate::agent_skills_ui::SkillForm;
use font_editor_agent::font_brief::FontBrief;
use font_editor_agent::user_skills::UserSkill;
use font_editor_agent::providers::{AiEngineMode, CliImageInput, run_cli_prompt_images, send_byok_prompt_images};
use font_editor_core::KerningModel;
use font_editor_agent::{
    PermissionLevel, keyring_store,
};
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

pub(crate) const AGENT_MIN: f32 = 240.0;
pub(crate) const AGENT_MAX: f32 = 480.0;
pub(crate) const AGENT_DEFAULT: f32 = 260.0;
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
    /// `tokens` holds an estimate for at least one step.
    pub estimated: bool,
    pub changed: Vec<String>,
    pub state: ChangeState,
    pub review: ReviewState,
    /// The tool calls of the turn, failed ones included.
    pub cards: Vec<Card>,
    /// Names of the reference pictures sent with a request.
    pub attachments: Vec<String>,
    /// Set on the reply of a failed turn.
    pub retry: Option<Box<Draft>>,
    /// A font brief the agent suggests. It is kept only when the user saves it.
    pub proposal: Option<Box<FontBrief>>,
}

impl Message {
    pub(crate) fn new(user: bool, text: impl Into<String>) -> Self {
        Self {
            user,
            text: text.into(),
            work: Vec::new(),
            flagged: Vec::new(),
            score: None,
            duration_ms: 0,
            tokens: 0,
            estimated: false,
            changed: Vec::new(),
            state: ChangeState::None,
            review: ReviewState::Off,
            cards: Vec::new(),
            attachments: Vec::new(),
            retry: None,
            proposal: None,
        }
    }
}

/// The chats of one project.
#[derive(Default)]
pub(crate) struct Chats {
    pub list: Vec<Vec<Message>>,
    pub current: usize,
    pub brief: FontBrief,
    /// The file on disk must not be overwritten.
    pub locked: bool,
    /// A first save or Save as failed here, so nothing of this goes to disk yet.
    pub unsaved: bool,
}

enum Event {
    Progress(Progress),
    Done(Box<TurnOutcome>),
    ChoiceDone { index: u8, outcome: Box<TurnOutcome> },
    BatchDone { cancelled: bool },
}

pub(crate) struct Running {
    rx: mpsc::Receiver<Event>,
    cancel: Arc<AtomicBool>,
    project: String,
    chat: usize,
    draft: Draft,
    started: std::time::Instant,
    cards: Vec<Card>,
    /// The latest thought, or the tool running now.
    progress: Option<Progress>,
    /// The result is being checked with a picture.
    reviewing: bool,
    /// Current choice `(now, total)`.
    variant: (u8, u8),
    /// Completed choices so far in a multi-choice turn.
    completed: Vec<Choice>,
    /// Tokens spent by choices already completed in this run.
    tokens_so_far: u64,
    /// Last finished outcome metadata for summary display when stopped mid-batch.
    last_work: Vec<ToolStep>,
    last_flagged: Vec<String>,
    last_review: ReviewState,
    last_brief: Option<FontBrief>,
    last_reply: String,
    last_score: Option<(u32, u32)>,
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
    /// Pictures attached to the request being written.
    pub(crate) references: Vec<Reference>,
    pub(crate) queue: Vec<Queued>,
    /// Stands in for the chosen AI in tests.
    #[cfg(test)]
    pub(crate) engine: Option<Box<dyn FnMut() -> Ask>>,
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
    pub(crate) brief_form: Option<BriefForm>,
    pub(crate) running: Option<Running>,
    stopped: Vec<mpsc::Receiver<Event>>,
    /// Shared with the running turn's AI call; see `Message::estimated`.
    estimated: Arc<AtomicBool>,
    pub(crate) examples: crate::agent_examples::ExampleState,
    pub(crate) live: crate::agent_live::LivePreview,
    pub(crate) pending: Option<ChoiceSet>,
    pub(crate) choices_count: u8,
    applied: Option<Applied>,
}

impl Default for AgentState {
    fn default() -> Self {
        Self {
            references: Vec::new(),
            queue: Vec::new(),
            #[cfg(test)]
            engine: None,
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
            brief_form: None,
            running: None,
            stopped: Vec::new(),
            estimated: Arc::default(),
            examples: Default::default(),
            live: Default::default(),
            pending: None,
            choices_count: 1,
            applied: None,
        }
    }
}

/// One tool call in the current app language.
fn pictures<'a>(ask: &AskRequest<'a>) -> Vec<&'a str> {
    ask.images.iter().map(|i| i.png_base64.as_str()).collect()
}

pub(crate) fn step_line(step: &ToolStep) -> String {
    crate::ai_ui::localized_tool_action_summary(&step.tool, &step.args, text::english())
}

/// A long summary stays on one line in a list.
pub(crate) fn short(text: &str) -> String {
    match text.char_indices().nth(44) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_string(),
    }
}

pub(crate) fn count_text(key: &str, n: usize) -> String {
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
        reply.cards = reply.work.iter().map(|step| Card { step: step.clone(), ok: true, changed: Vec::new() }).collect();
        reply.cards[1].changed = vec!["A".into()];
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

    pub(crate) fn agent_message(&mut self, project: &str, chat: usize, message: usize) -> Option<&mut Message> {
        self.agent.chats.get_mut(project)?.list.get_mut(chat)?.get_mut(message)
    }

    /// Chats of `project` with work still pointing at them.
    pub(crate) fn agent_busy_chats(&self, project: &str) -> BTreeSet<usize> {
        let running = self.agent.running.iter().map(|r| (&r.project, r.chat));
        let pending = self.agent.pending.iter().map(|p| (&p.project, p.chat));
        let queued = self.agent.queue.iter().map(|q| (&q.project, q.chat));
        running.chain(pending).chain(queued).filter(|(p, _)| p.as_str() == project).map(|(_, chat)| chat).collect()
    }

    /// Chats changed place: move everything that points at one. `None` means the chat is gone.
    pub(crate) fn agent_remap(&mut self, from: &str, to: &str, map: impl Fn(usize) -> Option<usize>) {
        self.agent.queue.retain_mut(|q| {
            if q.project != from {
                return true;
            }
            let Some(chat) = map(q.chat) else {
                return false;
            };
            (q.project, q.chat) = (to.to_string(), chat);
            true
        });
        if let Some(mut run) = self.agent.running.take_if(|r| r.project == from) {
            match map(run.chat) {
                Some(chat) => {
                    (run.project, run.chat) = (to.to_string(), chat);
                    self.agent.running = Some(run);
                }
                None => {
                    run.cancel.store(true, Ordering::SeqCst);
                    self.agent.stopped.push(run.rx);
                }
            }
        }
        if let Some(mut p) = self.agent.pending.take_if(|p| p.project == from)
            && let Some(chat) = map(p.chat)
        {
            (p.project, p.chat) = (to.to_string(), chat);
            self.agent.pending = Some(p);
        }
        if let Some(mut a) = self.agent.applied.take_if(|a| a.project == from)
            && let Some(chat) = map(a.chat)
        {
            (a.project, a.chat) = (to.to_string(), chat);
            self.agent.applied = Some(a);
        }
    }

    pub(crate) fn agent_new_chat(&mut self) {
        self.agent_load();
        let chats = self.agent.chats.entry(self.path.clone()).or_default();
        if chats.list.last().is_none_or(|c| !c.is_empty()) {
            chats.list.push(Vec::new());
        }
        chats.current = chats.list.len() - 1;
        self.agent.notice.clear();
        self.agent.live.clear();
    }

    /// Open a glyph automatically while following the Agent without disabling follow mode.
    pub(crate) fn agent_follow_glyph(&mut self, name: String) {
        if !self.document.names().contains(&name) {
            return;
        }
        self.agent.live.auto_opening = true;
        self.open_glyph(name);
        self.fit = true;
        self.agent.live.auto_opening = false;
    }

    /// The existing AI permission still counts: read only stays read only.
    fn agent_turn_mode(&self, asked: AgentMode) -> AgentMode {
        if self.ai_permission == PermissionLevel::ReadOnly {
            AgentMode::Ask
        } else {
            asked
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
    pub(crate) fn agent_reads_images(&self) -> bool {
        match self.ai.config.mode {
            AiEngineMode::Byok => self.ai_selected_model_supports_vision(),
            AiEngineMode::Cli => self.ai.config.active_cli().is_some_and(|c| c.image_input != CliImageInput::None),
            _ => false,
        }
    }

    /// What the composer holds, as a request.
    pub(crate) fn agent_draft(&self) -> Draft {
        Draft {
            prompt: self.agent.input.trim().to_string(),
            mode: self.agent.mode,
            references: self.agent.references.clone(),
            choices: if self.agent.mode == AgentMode::Agent {
                self.agent.choices_count.clamp(1, CHOICE_MAX)
            } else {
                1
            },
        }
    }

    fn agent_clear_composer(&mut self) {
        self.agent.input.clear();
        self.agent.references.clear();
    }

    /// Send what the composer holds, or queue it behind the running turn.
    pub(crate) fn agent_send(&mut self, ctx: &egui::Context) {
        let draft = self.agent_draft();
        if draft.prompt.is_empty() {
            return;
        }
        let sent = if self.agent.running.is_some() {
            self.agent_enqueue(draft)
        } else {
            self.agent_send_draft(ctx, draft)
        };
        if sent {
            self.agent_clear_composer();
        }
    }

    /// Start a turn with the chosen AI. False when it could not start.
    pub(crate) fn agent_send_draft(&mut self, ctx: &egui::Context, draft: Draft) -> bool {
        #[cfg(test)]
        if let Some(mut engine) = self.agent.engine.take() {
            let ask = engine();
            self.agent.engine = Some(engine);
            return self.agent_run_draft(ctx, Arc::new(AtomicBool::new(false)), ask, draft);
        }
        if let Some(reason) = self.agent_blocker() {
            self.agent.notice = reason.to_string();
            return false;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let en = text::english();
        // Set when any step of this turn had no token numbers from the AI.
        self.agent.estimated = Arc::default();
        let estimated = self.agent.estimated.clone();
        let ask: Ask = match self.ai.config.mode {
            AiEngineMode::Byok => {
                let provider = self.ai.config.active_provider().cloned();
                Box::new(move |ask| {
                    let p = provider.as_ref().ok_or("No provider")?;
                    let key = keyring_store::load_api_key(&p.id).ok().flatten().unwrap_or_default();
                    send_byok_prompt_images(p, &key, ask.system, ask.user, &pictures(ask))
                        .map(|r| {
                            estimated.fetch_or(r.estimated, Ordering::Relaxed);
                            (r.text, r.tokens_used)
                        })
                        .map_err(|e| e.localized(en))
                })
            }
            _ => {
                let cli = self.ai.config.active_cli().cloned();
                Box::new(move |ask| {
                    let c = cli.as_ref().ok_or("No CLI")?;
                    run_cli_prompt_images(c, &format!("{}\n{}", ask.system, ask.user), &pictures(ask), &stop).map(
                        |(text, tokens, guessed)| {
                            estimated.fetch_or(guessed, Ordering::Relaxed);
                            (text, tokens)
                        },
                    )
                })
            }
        };
        self.agent_run_draft(ctx, cancel, ask, draft)
    }

    #[cfg(test)]
    pub(crate) fn agent_start(&mut self, ctx: &egui::Context, cancel: Arc<AtomicBool>, ask: Ask) {
        let draft = self.agent_draft();
        if !draft.prompt.is_empty() && self.agent_run_draft(ctx, cancel, ask, draft) {
            self.agent_clear_composer();
        }
    }

    fn agent_run_draft(&mut self, ctx: &egui::Context, cancel: Arc<AtomicBool>, mut ask: Ask, draft: Draft) -> bool {
        if self.agent.running.is_some() {
            return false;
        }
        if self.agent_over_limit() {
            self.agent.notice = text::get("AI_TOKEN_LIMIT_REACHED").to_string();
            return false;
        }
        if !draft.references.is_empty() && !self.agent_reads_images() {
            self.agent.notice = text::get("AGENT_IMAGES_UNREADABLE").to_string();
            return false;
        }
        let prompt = draft.prompt.clone();
        self.agent_load();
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
            mode: self.agent_turn_mode(draft.mode),
            references: draft.pictures(),
            prompt: prompt.clone(),
            history,
            english: text::english(),
            pro: self.stage.settings.pro,
            ui_blocked: self.stage.tour_active
                || self.stage.preferences_open
                || self.stage.help.is_some()
                || self.agent.skill_form.is_some()
                || self.agent.brief_form.is_some(),
            tokens_used: self.ai.tokens_used_session,
            token_limit: self.ai.config.session_token_limit,
            reads_images: self.agent_reads_images(),
            review: self.stage.settings.preferences.agent_review,
            skills: self.agent.skills.clone(),
            brief: self.agent_brief().to_prompt(),
            active_glyph: (!self.stage.overview && !self.active_name.is_empty()).then(|| self.active_name.clone()),
            variant: None,
        };
        let source = StagingFont::capture(self);
        let project = self.path.clone();
        let chats = self.agent.chats.entry(project.clone()).or_default();
        if chats.list.is_empty() {
            chats.list.push(Vec::new());
            chats.current = 0;
        }
        let chat = chats.current;
        let total = if req.mode == AgentMode::Agent { draft.choices.clamp(1, CHOICE_MAX) } else { 1 };
        let mut request = Message::new(true, prompt);
        request.attachments = draft.references.iter().map(|r| r.name.clone()).collect();
        chats.list[chat].push(request);
        let (tx, rx) = mpsc::channel();
        let stop = cancel.clone();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            if total == 1 {
                let outcome = run_turn(source, &req, &stop, &mut ask, |step| {
                    let _ = tx.send(Event::Progress(step));
                    repaint.request_repaint();
                });
                let _ = tx.send(Event::Done(Box::new(outcome)));
                repaint.request_repaint();
                return;
            }
            let mut used = req.tokens_used;
            let mut cancelled = false;
            for idx in 1..=total {
                if stop.load(Ordering::SeqCst) {
                    cancelled = true;
                    break;
                }
                if req.token_limit > 0 && used >= req.token_limit {
                    break;
                }
                let _ = tx.send(Event::Progress(Progress::Variant { now: idx, total }));
                repaint.request_repaint();
                let mut variant_req = TurnRequest {
                    mode: req.mode,
                    prompt: req.prompt.clone(),
                    history: req.history.clone(),
                    english: req.english,
                    pro: req.pro,
                    ui_blocked: req.ui_blocked,
                    tokens_used: used,
                    token_limit: req.token_limit,
                    reads_images: req.reads_images,
                    review: req.review,
                    skills: req.skills.clone(),
                    references: req.references.clone(),
                    brief: req.brief.clone(),
                    active_glyph: req.active_glyph.clone(),
                    variant: Some((idx, total)),
                };
                let outcome = run_turn(source.clone(), &variant_req, &stop, &mut ask, |step| {
                    let _ = tx.send(Event::Progress(step));
                    repaint.request_repaint();
                });
                used = used.saturating_add(outcome.tokens);
                variant_req.tokens_used = used;
                let was_cancelled = outcome.status == TurnStatus::Cancelled;
                let _ = tx.send(Event::ChoiceDone { index: idx, outcome: Box::new(outcome) });
                repaint.request_repaint();
                if was_cancelled {
                    cancelled = true;
                    break;
                }
            }
            let _ = tx.send(Event::BatchDone { cancelled });
            repaint.request_repaint();
        });
        self.agent.running = Some(Running {
            rx,
            cancel,
            project,
            chat,
            draft,
            started: std::time::Instant::now(),
            cards: Vec::new(),
            progress: None,
            reviewing: false,
            variant: (1, total),
            completed: Vec::new(),
            tokens_so_far: 0,
            last_work: Vec::new(),
            last_flagged: Vec::new(),
            last_review: ReviewState::Off,
            last_brief: None,
            last_reply: String::new(),
            last_score: None,
        });
        let project = self.path.clone();
        self.agent_save(&project);
        true
    }

    /// Stop at once. Completed choices stay offered; the running choice is thrown away.
    pub(crate) fn agent_stop(&mut self) {
        let Some(run) = self.agent.running.take() else {
            return;
        };
        run.cancel.store(true, Ordering::SeqCst);
        let kept = run.completed;
        let tokens = run.tokens_so_far;
        let duration_ms = run.started.elapsed().as_millis() as u64;
        if let Some(chat) = self.agent.chats.get_mut(&run.project).and_then(|c| c.list.get_mut(run.chat)) {
            let mut message = Message::new(false, text::get("AGENT_STOPPED"));
            message.cards = run.cards;
            message.tokens = tokens;
            message.duration_ms = duration_ms;
            message.estimated = self.agent.estimated.load(Ordering::Relaxed);
            if !kept.is_empty() {
                let first = &kept[0];
                message.changed = first.changed.clone();
                message.score = Some(first.score);
                message.review = first.review;
                message.state = ChangeState::Waiting;
            }
            chat.push(message);
            if !kept.is_empty() {
                let msg_idx = chat.len() - 1;
                let preview = kept[0].shapes.clone();
                self.agent.pending = Some(ChoiceSet {
                    project: run.project.clone(),
                    chat: run.chat,
                    message: msg_idx,
                    choices: kept,
                    selected: 0,
                });
                self.agent.live.replace_with_final(&run.project, run.chat, preview);
            } else {
                self.agent.live.clear();
            }
        } else {
            self.agent.live.clear();
        }
        self.agent_hold_queue(&run.project, run.chat);
        if tokens > 0 {
            self.ai_log_activity("agent", "agent", "STOPPED", tokens);
        }
        self.agent.stopped.push(run.rx);
        self.agent_save(&run.project);
    }

    pub(crate) fn poll_agent(&mut self, ctx: &egui::Context) {
        // Tokens of a stopped request still count against the session limit.
        let mut late = Vec::new();
        self.agent.stopped.retain(|rx| loop {
            match rx.try_recv() {
                Ok(Event::Done(out)) => late.push(out.tokens),
                Ok(Event::ChoiceDone { outcome, .. }) => late.push(outcome.tokens),
                Ok(Event::BatchDone { .. }) => break false,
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
        let now = ctx.input(|i| i.time);
        let animate = ctx.global_style().animation_time > 0.0;
        let mut follow_open = None;
        let mut outcome = None;
        let mut batch_done = None;
        let mut lost = false;
        if let Some(run) = self.agent.running.as_mut() {
            loop {
                match run.rx.try_recv() {
                    Ok(Event::Progress(Progress::Step { .. })) => {}
                    Ok(Event::Progress(Progress::Variant { now: v_now, total })) => {
                        run.variant = (v_now, total);
                        run.reviewing = false;
                        run.progress = None;
                    }
                    Ok(Event::Progress(Progress::ToolDone { step, ok, changed, shapes })) => {
                        run.cards.push(Card { step, ok, changed });
                        if ok && !shapes.is_empty() && run.project == self.path {
                            let next = self.agent.live.push_shapes(&run.project, run.chat, shapes, now, animate);
                            if next.is_some() {
                                follow_open = next;
                            }
                        }
                        run.progress = None;
                    }
                    Ok(Event::Progress(Progress::Reviewing)) => {
                        run.reviewing = true;
                        run.progress = None;
                    }
                    Ok(Event::Progress(step)) => run.progress = Some(step),
                    Ok(Event::ChoiceDone { index, outcome: out }) => {
                        let out = *out;
                        run.tokens_so_far = run.tokens_so_far.saturating_add(out.tokens);
                        run.last_flagged = out.flagged;
                        run.last_review = out.review;
                        run.last_brief = out.brief;
                        if !out.reply.is_empty() {
                            run.last_reply = out.reply;
                        }
                        if !out.work.is_empty() {
                            run.last_score = Some((out.check_before, out.check_after));
                            run.last_work.extend(out.work);
                        }
                        if let Some(change) = out.change {
                            let shapes = change.changed_shapes();
                            run.completed.push(Choice {
                                index,
                                change,
                                score: (out.check_before, out.check_after),
                                changed: out.changed_glyphs,
                                shapes,
                                review: out.review,
                            });
                        }
                        run.reviewing = false;
                        run.progress = None;
                    }
                    Ok(Event::BatchDone { cancelled }) => {
                        batch_done = Some(cancelled);
                        break;
                    }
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
        if !self.agent.live.is_empty() {
            let (tick_open, animating) = self.agent.live.tick(now, animate);
            if follow_open.is_none() {
                follow_open = tick_open;
            }
            if animating {
                ctx.request_repaint();
            }
        }
        if let Some(name) = follow_open
            && self.agent.live.following
            && self.gesture.is_none()
        {
            self.agent_follow_glyph(name);
        }
        if lost && let Some(run) = self.agent.running.take() {
            self.agent.live.clear();
            self.agent_hold_queue(&run.project, run.chat);
            if let Some(chat) = self.agent.chats.get_mut(&run.project).and_then(|c| c.list.get_mut(run.chat)) {
                let mut message = Message::new(false, text::get("AGENT_FAILED"));
                message.cards = run.cards;
                message.retry = Some(Box::new(run.draft));
                chat.push(message);
            }
            self.agent_save(&run.project);
        }
        if let Some(out) = outcome
            && let Some(run) = self.agent.running.take()
        {
            self.agent_finish(run, out);
        }
        if let Some(cancelled) = batch_done
            && let Some(run) = self.agent.running.take()
        {
            self.agent_finish_batch(run, cancelled);
        }
        self.agent_pump(ctx);
    }

    fn agent_finish_batch(&mut self, run: Running, cancelled: bool) {
        let Running {
            project,
            chat,
            draft,
            cards,
            started,
            completed,
            tokens_so_far,
            last_work,
            last_flagged,
            last_review,
            last_brief,
            last_reply,
            last_score,
            ..
        } = run;
        if cancelled {
            self.agent_hold_queue(&project, chat);
        }
        let status = if cancelled { "STOPPED" } else if completed.is_empty() { "ERROR" } else { "OK" };
        let summary = if cancelled {
            text::get("AGENT_STOPPED").to_string()
        } else if !last_reply.is_empty() {
            last_reply
        } else {
            count_text("AGENT_CHOICES_READY", completed.len())
        };
        let mut message = Message::new(false, summary);
        message.work = last_work;
        message.cards = cards;
        message.flagged = last_flagged;
        message.score = last_score;
        message.duration_ms = started.elapsed().as_millis() as u64;
        message.tokens = tokens_so_far;
        message.estimated = self.agent.estimated.load(Ordering::Relaxed);
        message.review = last_review;
        message.proposal = last_brief.map(Box::new);
        if completed.is_empty() && !cancelled {
            message.retry = Some(Box::new(draft));
        }
        if let Some(first) = completed.first() {
            message.changed = first.changed.clone();
            message.state = ChangeState::Waiting;
        }
        self.ai_log_activity("agent", &message.text.chars().take(80).collect::<String>(), status, tokens_so_far);
        let Some(list) = self.agent.chats.get_mut(&project).and_then(|c| c.list.get_mut(chat)) else {
            return;
        };
        list.push(message);
        let index = list.len() - 1;
        if !completed.is_empty() {
            let preview = completed[0].shapes.clone();
            self.agent.live.replace_with_final(&project, chat, preview);
            // Multiple choices always wait for explicit user confirmation.
            self.agent.pending = Some(ChoiceSet {
                project: project.clone(),
                chat,
                message: index,
                choices: completed,
                selected: 0,
            });
        } else {
            self.agent.live.clear();
        }
        self.agent_save(&project);
    }

    fn agent_finish(&mut self, run: Running, out: TurnOutcome) {
        let Running { project, chat, draft, cards, .. } = run;
        if out.status != TurnStatus::Done {
            self.agent_hold_queue(&project, chat);
        }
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
        message.cards = cards;
        if matches!(out.status, TurnStatus::Failed(_)) {
            message.retry = Some(Box::new(draft));
        }
        message.flagged = out.flagged;
        message.duration_ms = out.duration_ms;
        message.tokens = out.tokens;
        message.estimated = self.agent.estimated.load(Ordering::Relaxed);
        message.review = out.review;
        message.proposal = out.brief.map(Box::new);
        if out.change.is_some() {
            message.changed = out.changed_glyphs.clone();
            message.state = ChangeState::Waiting;
        }
        self.ai_log_activity("agent", &message.text.chars().take(80).collect::<String>(), status, out.tokens);
        let Some(list) = self.agent.chats.get_mut(&project).and_then(|c| c.list.get_mut(chat)) else {
            return;
        };
        list.push(message);
        let index = list.len() - 1;
        if let Some(change) = out.change {
            let shapes = change.changed_shapes();
            // Keep preview identical to the offered result (after review or rollback).
            self.agent.live.replace_with_final(&project, chat, shapes.clone());
            // Work cut off at the step limit is never applied without a look.
            let unfinished = out.status == TurnStatus::StepLimit;
            let choice = Choice {
                index: 1,
                change,
                score: (out.check_before, out.check_after),
                changed: out.changed_glyphs,
                shapes,
                review: out.review,
            };
            self.agent.pending = Some(ChoiceSet::single(project.clone(), chat, index, choice));
            if !unfinished && !self.agent_needs_confirm() {
                self.agent_apply();
            }
        } else {
            self.agent.live.clear();
        }
        self.agent_save(&project);
    }

    /// Write the selected waiting choice into the font as one undo step.
    pub(crate) fn agent_apply(&mut self) {
        let selected = self.agent.pending.as_ref().map_or(0, |p| p.selected);
        self.agent_apply_choice(selected);
    }

    /// Write one choice from the pending set into the font as one undo step.
    /// If the font changed meanwhile, all choices are refused and discarded.
    pub(crate) fn agent_apply_choice(&mut self, index: usize) {
        let Some(p) = self.agent.pending.take() else {
            return;
        };
        let Some(choice) = p.choices.get(index) else {
            return;
        };
        let depth = self.stage.project_past.len();
        let result = if p.project != self.path || self.ai_permission == PermissionLevel::ReadOnly {
            Err(ApplyError::Stale)
        } else {
            choice.change.apply(self, "Agent")
        };
        let applied_names = choice.changed.clone();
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
            if m.state == ChangeState::Applied {
                m.changed = applied_names;
            }
        }
        self.agent.live.clear();
        self.agent_save(&p.project);
    }

    pub(crate) fn agent_discard(&mut self) {
        self.agent.live.clear();
        if let Some(p) = self.agent.pending.take()
            && let Some(m) = self.agent_message(&p.project, p.chat, p.message) {
                m.state = ChangeState::Discarded;
                self.agent_save(&p.project);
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
        self.agent_save(&a.project);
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
        self.agent_load();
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
                flat(ui);
                ui.spacing_mut().item_spacing.x = 4.0;
                let mut open = None;
                let more = ui.menu_button(ico::DOTS_THREE, |ui| {
                    ui.menu_button(text::get("AGENT_SKILLS"), |ui| {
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
                    ui.separator();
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
                    if ui.button(text::get("AGENT_AI_SETTINGS")).clicked() {
                        ui.close();
                        self.open_ai_settings();
                    }
                    ui.separator();
                    if ui.button(text::get("AGENT_CLOSE")).clicked() {
                        ui.close();
                        self.agent.open = false;
                    }
                });
                label(&more.response, "AGENT_MORE");
                if let Some(name) = open {
                    self.agent_skill_open(name.as_deref());
                }
                if icon(ui, ico::NOTE_PENCIL, "AGENT_BRIEF").clicked() {
                    self.agent_brief_open(None);
                }
                let history = ui.menu_button(ico::CLOCK_COUNTER_CLOCKWISE, |ui| {
                    if self.agent_unsaved() {
                        ui.small(text::get("AGENT_UNSAVED_PROJECT"));
                    }
                    let Some(chats) = self.agent.chats.get_mut(&self.path).filter(|c| c.list.iter().any(|c| !c.is_empty())) else {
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
                        if i != chats.current {
                            self.agent.live.clear();
                        }
                        chats.current = i;
                    }
                    let current = chats.current;
                    let open = chats.list.get(current).is_some_and(|c| !c.is_empty());
                    ui.separator();
                    // Deleting takes a second click.
                    if open {
                        ui.menu_button(text::get("AGENT_DELETE_CHAT"), |ui| {
                            if ui.button(text::get("AGENT_DELETE_CONFIRM")).clicked() {
                                self.agent_delete_chat(current);
                                ui.close();
                            }
                        });
                    }
                    ui.menu_button(text::get("AGENT_DELETE_CHATS"), |ui| {
                        if ui.button(text::get("AGENT_DELETE_CONFIRM")).clicked() {
                            self.agent_delete_chats();
                            ui.close();
                        }
                    });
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
        let glyphs = self.document.names();
        let brief = self.agent_brief();
        let busy = self.agent.running.is_some();
        let mut show = None;
        let mut retry = None;
        let mut keep = None;
        let mut review = None;
        egui::ScrollArea::vertical()
            .id_salt(("agent-messages", messages.is_empty()))
            .auto_shrink([false, false])
            // Example prompts are read from the top, a conversation from its end.
            .stick_to_bottom(!messages.is_empty())
            .show(ui, |ui| {
                if messages.is_empty() {
                    self.agent_examples_ui(ui);
                }
                for (i, m) in messages.iter().enumerate() {
                    ui.push_id(i, |ui| {
                        if m.user {
                            ui.strong(&m.text);
                            for name in &m.attachments {
                                ui.weak(format!("{} {name}", ico::PAPERCLIP));
                            }
                        } else {
                            match agent_reply(ui, m, &glyphs, &brief, busy) {
                                Some(ReplyAction::SaveBrief(p)) => keep = Some(p),
                                Some(ReplyAction::ReviewBrief(p)) => review = Some(p),
                                Some(ReplyAction::Show(name)) => show = Some(name),
                                Some(ReplyAction::Retry) => retry = Some(i),
                                None => {}
                            }
                        }
                    });
                    ui.add_space(6.0);
                }
                if let Some(run) = &self.agent.running {
                    show = agent_cards(ui, &run.cards, &glyphs).or(show.take());
                    ui.horizontal(|ui| {
                        ui.spinner();
                        let label_text = if run.reviewing {
                            text::get("AGENT_REVIEWING").to_string()
                        } else if run.variant.1 > 1 {
                            text::get("AGENT_CHOICE_PROGRESS")
                                .replace("{now}", &run.variant.0.to_string())
                                .replace("{total}", &run.variant.1.to_string())
                        } else {
                            text::get("AGENT_WORKING").to_string()
                        };
                        ui.label(label_text);
                        ui.weak(elapsed_text(run.started.elapsed().as_millis() as u64));
                    });
                    match &run.progress {
                        Some(Progress::Thought(thought)) => {
                            ui.weak(thought);
                        }
                        Some(Progress::Tool(step)) => {
                            ui.weak(step_line(step));
                        }
                        Some(Progress::Step { .. } | Progress::ToolDone { .. } | Progress::Reviewing | Progress::Variant { .. }) | None => {}
                    }
                }
            });
        if let Some(name) = show {
            self.agent_show(&[name]);
        }
        if let Some(message) = retry {
            self.agent_retry(&ui.ctx().clone(), message);
        }
        if let Some(proposal) = keep {
            let mut brief = brief;
            brief.adopt(*proposal);
            self.agent_brief_keep(brief);
        }
        if let Some(proposal) = review {
            self.agent_brief_open(Some(*proposal));
        }
    }

    /// The bar for the change or choices waiting for Apply, or the last one applied.
    fn agent_strip(&mut self, ui: &mut egui::Ui) {
        if !self.agent.notice.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.agent.notice);
        }
        if self.agent.pending.as_ref().is_some_and(|p| p.project == self.path && p.choices.len() > 1) {
            let card_frame = self.card(ui);
            let upm = self.document.upm();
            let action = self.agent.pending.as_ref().and_then(|set| agent_choices_ui(ui, set, upm.into(), card_frame));
            match action {
                Some(ChoiceAction::Select(idx)) => {
                    if let Some(set) = self.agent.pending.as_mut() {
                        set.selected = idx;
                        if let Some(choice) = set.choices.get(idx) {
                            self.agent.live.replace_with_final(&set.project, set.chat, choice.shapes.clone());
                        }
                    }
                }
                Some(ChoiceAction::Apply(idx)) => self.agent_apply_choice(idx),
                Some(ChoiceAction::Discard) => self.agent_discard(),
                Some(ChoiceAction::Show(name)) => self.agent_show(&[name]),
                None => {}
            }
            return;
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
            let pasted: Vec<Arc<egui::ColorImage>> = ui.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::PasteImage(image) => Some(image.clone()),
                        _ => None,
                    })
                    .collect()
            });
            for image in pasted {
                self.agent_paste_picture(&image);
            }
        }
        self.agent_queue_list(ui);
        if !suggestions.is_empty() {
            egui::ScrollArea::vertical().id_salt("agent-suggestions").max_height(160.0).show(ui, |ui| {
                for (value, shown) in &suggestions {
                    if ui.selectable_label(false, shown).clicked() {
                        chosen = Some(value.clone());
                    }
                }
            });
        }
        let busy = self.agent.running.is_some();
        let blocker = if busy { None } else { self.agent_blocker() };
        let visuals = ui.visuals();
        let fill = if visuals.dark_mode { Color32::from_rgb(39, 41, 45) } else { Color32::WHITE };
        let stroke = if focused {
            Stroke::new(1.0, visuals.selection.bg_fill)
        } else {
            visuals.widgets.noninteractive.bg_stroke
        };
        egui::Frame::new()
            .fill(fill)
            .stroke(stroke)
            .corner_radius(12)
            .inner_margin(10)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.agent_reference_strip(ui);
                let rows = ui.text_style_height(&egui::TextStyle::Body) * 8.0;
                egui::ScrollArea::vertical()
                    .id_salt("agent-input")
                    .max_height(rows)
                    .min_scrolled_height(rows)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.agent.input)
                                .id(id)
                                .frame(egui::Frame::NONE)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY)
                                .hint_text(text::get("AGENT_PLACEHOLDER")),
                        );
                    });
                ui.add_space(4.0);
                send = self.agent_composer_row(ui, busy, blocker.is_none()) || send;
            });
        if let Some(choice) = chosen {
            self.agent_complete(&choice);
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            let end = egui::text::CCursor::new(self.agent.input.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            state.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
        }
        if self.agent.mode == AgentMode::Agent && self.ai_permission == PermissionLevel::ReadOnly {
            ui.small(text::get("AGENT_READ_ONLY"));
        }
        if let Some(reason) = blocker {
            ui.small(reason);
        }
        if send {
            self.agent_send(&ui.ctx().clone());
        }
    }

    /// Attachment and model on the left, mode and send on the right. True when the text is to be sent.
    fn agent_composer_row(&mut self, ui: &mut egui::Ui, busy: bool, ready: bool) -> bool {
        let typed = !self.agent.input.trim().is_empty();
        let mut send = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // While a turn runs the button stops it, or queues what was typed.
                let (glyph, key, enabled) = match (busy, typed) {
                    (true, false) => (ico::STOP, "AGENT_STOP", true),
                    (true, true) => (ico::ARROW_UP, "AGENT_QUEUE_ADD", true),
                    (false, _) => (ico::ARROW_UP, "AGENT_SEND", ready && typed),
                };
                let mut button = egui::Button::new(egui::RichText::new(glyph).color(Color32::WHITE))
                    .fill(ui.visuals().selection.bg_fill)
                    .corner_radius(14)
                    .min_size(egui::vec2(28.0, 28.0));
                if !enabled {
                    button = button.fill(ui.visuals().widgets.noninteractive.bg_stroke.color);
                }
                let response = ui.add_enabled(enabled, button);
                label(&response, key);
                if response.clicked() {
                    if busy && !typed {
                        self.agent_stop();
                    } else {
                        send = true;
                    }
                }
                flat(ui);
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (mode, glyph, key) in [
                        (AgentMode::Agent, ico::PEN_NIB, "AGENT_MODE_AGENT"),
                        (AgentMode::Ask, ico::CHAT_CIRCLE, "AGENT_MODE_ASK"),
                    ] {
                        let on = self.agent.mode == mode;
                        let response = ui.add(egui::Button::selectable(on, glyph).min_size(egui::vec2(28.0, 28.0)));
                        let name = text::get(key);
                        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
                        if response.on_hover_text(name).clicked() {
                            self.agent.mode = mode;
                        }
                    }
                    if self.agent.mode == AgentMode::Agent {
                        let count = self.agent.choices_count.clamp(1, CHOICE_MAX);
                        let text_label = text::get("AGENT_CHOICE_COUNT").replace("{n}", &count.to_string());
                        let tip = text::get("AGENT_CHOICES");
                        let response = ui.add(
                            egui::Button::selectable(count > 1, text_label).min_size(egui::vec2(26.0, 28.0)),
                        );
                        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
                        if response.on_hover_text(tip).clicked() {
                            self.agent.choices_count = if count >= CHOICE_MAX { 1 } else { count + 1 };
                        }
                    }
                });
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    self.agent_attach_button(ui);
                    self.agent_model_picker(ui);
                });
            });
        });
        send
    }

    /// Settings, opened on its AI section.
    fn open_ai_settings(&mut self) {
        self.dispatch("settings");
        self.stage.preferences_section = 5;
    }

    /// The model of the AI that is active in AI settings.
    fn agent_model_picker(&mut self, ui: &mut egui::Ui) {
        let Some(menu) = self.model_menu() else {
            if ui.add(egui::Button::new(text::get("AGENT_PICK_ENGINE")).truncate()).clicked() {
                self.open_ai_settings();
            }
            return;
        };
        self.ensure_models(false);
        let busy = self.ai.model_fetch.busy();
        let mut chosen: Option<Option<String>> = None;
        let mut settings = false;
        let button = egui::Button::new(menu.button_text()).truncate();
        let (response, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
            if menu.locked {
                ui.weak(text::get("AGENT_MODEL_IN_ARGS"));
            }
            ui.add_enabled_ui(!menu.locked, |ui| {
                if menu.follow && ui.selectable_label(menu.selected.is_none(), text::get("AGENT_MODEL_FOLLOW")).clicked() {
                    chosen = Some(None);
                    ui.close();
                }
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for (id, name) in &menu.models {
                        if ui.selectable_label(menu.selected.as_ref() == Some(id), name).clicked() {
                            chosen = Some(Some(id.clone()));
                            ui.close();
                        }
                    }
                });
            });
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(text::get("AGENT_MODEL_LOADING"));
                });
            }
            ui.separator();
            if ui.button(text::get("AGENT_AI_SETTINGS")).clicked() {
                settings = true;
                ui.close();
            }
        });
        let name = format!("{}: {}", text::get("AGENT_MODEL"), menu.button_text());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        response.on_hover_text(menu.hover_text());
        if let Some(model) = chosen {
            self.choose_model(model);
        }
        if settings {
            self.open_ai_settings();
        }
    }
}

/// Buttons without a box until they are pointed at.
pub(crate) fn flat(ui: &mut egui::Ui) {
    let inactive = &mut ui.visuals_mut().widgets.inactive;
    inactive.weak_bg_fill = Color32::TRANSPARENT;
    inactive.bg_stroke = Stroke::NONE;
}

pub(crate) fn label(response: &egui::Response, key: &'static str) {
    let name = text::get(key);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    response.clone().on_hover_text(name);
}

fn icon(ui: &mut egui::Ui, glyph: &str, key: &'static str) -> egui::Response {
    let response = ui.button(glyph);
    label(&response, key);
    response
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
        release.send(()).unwrap();
        wait(&mut app, &ctx);
        let reply = app.agent_chat().last().unwrap().clone();
        assert_eq!(reply.state, ChangeState::Waiting);
        assert_eq!(reply.text, text::get("AGENT_STEP_LIMIT_READY"));
        assert_eq!(reply.tokens, 60, "the safety limit is 60 requests");
        assert!(reply.retry.is_none(), "a turn that waits for a decision is not a failed one");
        assert!(before.same_font(&StagingFont::capture(&app)), "nothing changes before Apply");
        app.agent_apply();
        assert!(!before.same_font(&StagingFont::capture(&app)));
        assert_eq!(app.agent_chat().last().unwrap().state, ChangeState::Applied);
    }

    fn cli(image_input: CliImageInput) -> UserCli {
        UserCli { id: "c".into(), name: "c".into(), command: "c".into(), version_args: vec![], prompt_args: vec![], prompt_stdin: true, image_input, model_list: Default::default(), selected_model: None }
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
    fn enter_during_a_turn_queues_the_typed_text() {
        let (mut app, ctx) = focused_composer("hello");
        let (release, gate) = mpsc::channel::<()>();
        app.agent_start(&ctx, Arc::new(AtomicBool::new(false)), Box::new(move |_| {
            gate.recv().ok();
            Ok((r#"{"final_reply":"ok"}"#.to_string(), 1))
        }));
        assert!(app.agent_running());
        app.agent.input = "next request".into();
        composer_frame(&mut app, &ctx, egui::Modifiers::NONE, Some(egui::Key::Enter));
        assert_eq!(app.agent.input, "");
        assert_eq!(app.agent.queue.len(), 1);
        assert_eq!(app.agent.queue[0].draft.prompt, "next request");
        app.agent.queue.clear();
        release.send(()).unwrap();
        wait(&mut app, &ctx);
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

    // Stage H: the compact panel.

    /// Named widgets of one frame of the whole panel, with their right edges.
    fn drawn(app: &mut EditorApp, ctx: &egui::Context, width: f32) -> Vec<(String, egui::accesskit::Role, f64)> {
        ctx.enable_accesskit();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1366.0, 768.0));
        let mut nodes = Vec::new();
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                egui::Panel::left("agent-test").exact_size(width).show(ui, |ui| app.agent_panel_ui(ui));
            });
            out.textures_delta.clear();
            if let Some(update) = out.platform_output.accesskit_update {
                nodes = update
                    .nodes
                    .iter()
                    .filter_map(|(_, n)| {
                        let name = n.label().or_else(|| n.value()).unwrap_or_default().to_string();
                        Some((name, n.role(), n.bounds()?.x1))
                    })
                    .collect();
            }
        }
        nodes
    }

    fn named(nodes: &[(String, egui::accesskit::Role, f64)], key: &str) -> bool {
        nodes.iter().any(|(name, ..)| name == text::get(key))
    }

    #[test]
    fn tb43_tb45_nothing_overflows_and_every_button_has_a_name() {
        for english in [true, false] {
            text::set_english(english);
            for width in [AGENT_MIN, AGENT_DEFAULT, AGENT_MAX] {
                let (mut app, ctx) = (app(), egui::Context::default());
                app.ai.config.mode = AiEngineMode::Cli;
                app.ai.config.clis = vec![cli(CliImageInput::None)];
                app.ai.config.clis[0].name = "A command line tool with a very long name".into();
                app.ai.config.active_cli_id = "c".into();
                let nodes = drawn(&mut app, &ctx, width);
                for (name, _, right) in nodes.iter().filter(|(name, ..)| name != "Resize panel") {
                    assert!(*right <= f64::from(width) + 0.5, "{width} {english}: {name} ends at {right}");
                }
                for (name, role, _) in &nodes {
                    if *role == egui::accesskit::Role::Button {
                        assert!(!name.is_empty() && !name.starts_with(|c| ('\u{e000}'..='\u{f8ff}').contains(&c)), "{name:?}");
                    }
                }
                for key in ["AGENT_NEW_CHAT", "AGENT_HISTORY", "AGENT_BRIEF", "AGENT_MORE", "AGENT_ATTACH", "AGENT_SEND", "AGENT_MODE_ASK", "AGENT_MODE_AGENT", "AGENT_OTHER_EXAMPLES"] {
                    assert!(named(&nodes, key), "{width} {english}: {key} {nodes:?}");
                }
                let shown = app.agent_starters().iter().filter(|s| nodes.iter().any(|(n, ..)| n == *s)).count();
                assert!(shown == 4 || shown == 6, "{shown}");
                assert!(app.agent.input.is_empty());
            }
        }
    }

    #[test]
    fn tb46_the_round_button_sends_queues_or_stops() {
        let (mut app, ctx) = (app(), egui::Context::default());
        app.agent.input = "hello".into();
        assert!(named(&drawn(&mut app, &ctx, AGENT_DEFAULT), "AGENT_SEND"));
        app.agent.input = String::new();
        start(&mut app, &ctx, scripted());
        app.agent.input = String::new();
        assert!(named(&drawn(&mut app, &ctx, AGENT_DEFAULT), "AGENT_STOP"));
        app.agent.input = "next".into();
        let nodes = drawn(&mut app, &ctx, AGENT_DEFAULT);
        assert!(named(&nodes, "AGENT_QUEUE_ADD") && !named(&nodes, "AGENT_STOP"), "{nodes:?}");
        wait(&mut app, &ctx);
    }

    /// One frame of the examples at this time. Returns when egui wants the next one.
    fn examples_frame(app: &mut EditorApp, ctx: &egui::Context, time: f64, focused: bool) -> std::time::Duration {
        let input = egui::RawInput { time: Some(time), focused, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            egui::Panel::left("agent-test").exact_size(AGENT_DEFAULT).show(ui, |ui| app.agent_examples_ui(ui));
        });
        out.textures_delta.clear();
        out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
    }

    #[test]
    fn tb47_examples_change_every_ten_seconds_and_pause() {
        let (mut app, ctx) = (app(), egui::Context::default());
        for time in [0.0, 0.1, 5.0, 9.9] {
            examples_frame(&mut app, &ctx, time, true);
        }
        assert_eq!(app.agent.examples.round(), 0);
        let wait = examples_frame(&mut app, &ctx, 9.95, true);
        assert!(wait > std::time::Duration::ZERO, "no continuous redraw");
        examples_frame(&mut app, &ctx, 10.2, true);
        assert_eq!(app.agent.examples.round(), 1);
        // A window that is not in front, or text in the input, holds the list.
        examples_frame(&mut app, &ctx, 40.0, false);
        app.agent.input = "typing".into();
        examples_frame(&mut app, &ctx, 70.0, true);
        examples_frame(&mut app, &ctx, 71.0, true);
        let wait = examples_frame(&mut app, &ctx, 72.0, true);
        assert_eq!(app.agent.examples.round(), 1);
        assert!(wait > std::time::Duration::from_secs(60), "{wait:?}");
        app.agent.input.clear();
        examples_frame(&mut app, &ctx, 75.0, true);
        assert_eq!(app.agent.examples.round(), 1);
        examples_frame(&mut app, &ctx, 83.0, true);
        assert_eq!(app.agent.examples.round(), 2);
    }

    // Stage F: step cards, retry, queue, reference pictures and the token limit.

    type Seen = Arc<Mutex<Vec<(String, Vec<String>)>>>;

    /// An AI that records each request and gives the listed answers in turn.
    fn engine(app: &mut EditorApp, answers: Vec<Result<&'static str, &'static str>>, tokens: u64) -> Seen {
        let seen: Seen = Arc::default();
        let log = seen.clone();
        let answers = Arc::new(Mutex::new(std::collections::VecDeque::from(answers)));
        app.agent.engine = Some(Box::new(move || {
            let (log, answers) = (log.clone(), answers.clone());
            Box::new(move |ask: &AskRequest| {
                let images = ask.images.iter().map(|i| i.png_base64.clone()).collect();
                log.lock().unwrap().push((ask.user.to_string(), images));
                let next = answers.lock().unwrap().pop_front().unwrap_or(Ok(r#"{"tool_calls":[],"final_reply":"ok"}"#));
                next.map(|a| (a.to_string(), tokens)).map_err(String::from)
            })
        }));
        seen
    }

    fn reading_cli(app: &mut EditorApp, input: CliImageInput) {
        app.ai.config.mode = AiEngineMode::Cli;
        app.ai.config.active_cli_id = "c".into();
        app.ai.config.clis = vec![cli(input)];
    }

    fn picture(width: u32, height: u32, format: image::ImageFormat) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::from(image::RgbImage::from_pixel(width, height, image::Rgb([10, 20, 30])))
            .write_to(&mut out, format)
            .unwrap();
        out.into_inner()
    }

    fn send(app: &mut EditorApp, ctx: &egui::Context, prompt: &str) {
        app.agent.input = prompt.into();
        app.agent_send(ctx);
    }

    fn requests(app: &mut EditorApp) -> Vec<String> {
        app.agent_chat().iter().filter(|m| m.user).map(|m| m.text.clone()).collect()
    }

    const SPACING: &str = r#"{"tool_calls":[{"name":"set_spacing","arguments":{"items":[{"glyph":"A","left":40,"right":40}]}}]}"#;

    #[test]
    fn tb27_each_tool_call_gets_a_card_failed_ones_too() {
        let (mut app, ctx) = (app(), egui::Context::default());
        let bad = r#"{"tool_calls":[{"name":"set_spacing","arguments":{"items":[{"glyph":"nothing","left":1,"right":1}]}}]}"#;
        engine(&mut app, vec![Ok(bad), Ok(SPACING)], 5);
        send(&mut app, &ctx, "tidy");
        wait(&mut app, &ctx);
        let reply = app.agent_chat().last().unwrap().clone();
        let seen: Vec<(&str, bool, &[String])> =
            reply.cards.iter().map(|c| (c.step.tool.as_str(), c.ok, c.changed.as_slice())).collect();
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert_eq!(seen[0], ("set_spacing", false, &[][..]));
        assert_eq!(seen[1], ("set_spacing", true, &["A".to_string()][..]));
        assert_eq!(reply.tokens, 15);
        // The step counter is gone from the panel and from the strings.
        assert_eq!(text::in_language("AGENT_STEP_OF", true), "?");
        app.agent_show(&["A".to_string()]);
        assert_eq!(app.active_name, "A");
    }

    #[test]
    fn tb28_try_again_sends_the_same_request_once() {
        let (mut app, ctx) = (app(), egui::Context::default());
        reading_cli(&mut app, CliImageInput::ClaudeStream);
        let seen = engine(&mut app, vec![Err("offline")], 1);
        app.agent_attach("sketch.png", &picture(20, 20, image::ImageFormat::Png));
        send(&mut app, &ctx, "/tidy the A");
        wait(&mut app, &ctx);
        assert!(app.agent.references.is_empty(), "sent pictures leave the composer");
        let failed = app.agent_chat().len() - 1;
        assert!(app.agent_chat()[failed].retry.is_some());
        app.agent.mode = AgentMode::Ask;
        app.agent_retry(&ctx, failed);
        app.agent_retry(&ctx, failed);
        wait(&mut app, &ctx);
        app.agent_retry(&ctx, failed);
        assert!(!app.agent_running());
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].1, seen[1].1, "the same pictures");
        assert_eq!(seen[0].1.len(), 1);
        assert_eq!(requests(&mut app), ["/tidy the A", "/tidy the A"]);
        assert_eq!(app.agent_chat().last().unwrap().state, ChangeState::None);
    }

    #[test]
    fn tb29_queued_requests_run_in_order_and_stop_at_a_problem() {
        let (mut app, ctx) = (app(), egui::Context::default());
        app.agent.mode = AgentMode::Ask;
        engine(&mut app, vec![], 1);
        send(&mut app, &ctx, "first");
        for name in ["second", "third", "fourth", "fifth", "sixth"] {
            send(&mut app, &ctx, name);
        }
        assert_eq!(app.agent.queue.len(), 5);
        send(&mut app, &ctx, "seventh");
        assert_eq!(app.agent.queue.len(), 5);
        assert_eq!(app.agent.notice, text::get("AGENT_QUEUE_FULL"));
        assert_eq!(app.agent.input, "seventh", "a request that did not fit stays in the box");
        wait(&mut app, &ctx);
        assert_eq!(requests(&mut app), ["first", "second", "third", "fourth", "fifth", "sixth"]);
        assert!(app.agent.queue.is_empty());

        // A failed turn holds the queue until the user continues it.
        engine(&mut app, vec![Err("offline")], 1);
        send(&mut app, &ctx, "broken");
        send(&mut app, &ctx, "after broken");
        wait(&mut app, &ctx);
        app.poll_agent(&ctx);
        assert!(!app.agent_running());
        assert_eq!(app.agent.queue.len(), 1);
        assert!(app.agent.queue[0].held);
        app.agent.queue[0].held = false;
        app.poll_agent(&ctx);
        wait(&mut app, &ctx);
        assert_eq!(requests(&mut app).last().unwrap(), "after broken");

        // So does stopping.
        send(&mut app, &ctx, "stopped");
        send(&mut app, &ctx, "after stopped");
        app.agent_stop();
        app.poll_agent(&ctx);
        assert!(!app.agent_running() && app.agent.queue[0].held);
        app.agent.queue.clear();

        // And a change that waits for the user's decision.
        app.agent.mode = AgentMode::Agent;
        engine(&mut app, vec![Ok(SPACING)], 1);
        send(&mut app, &ctx, "change");
        send(&mut app, &ctx, "after change");
        let started = Instant::now();
        while app.agent_running() {
            assert!(started.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
            app.poll_agent(&ctx);
        }
        assert!(app.agent.pending.is_some());
        app.poll_agent(&ctx);
        assert!(!app.agent_running() && app.agent.queue.len() == 1);
        app.agent_apply();
        app.poll_agent(&ctx);
        wait(&mut app, &ctx);
        assert_eq!(requests(&mut app).last().unwrap(), "after change");
    }

    #[test]
    fn tb30_reference_pictures_are_checked_scaled_and_cleaned() {
        use image::ImageFormat::{Jpeg, Png};
        let wide = crate::agent_extras::prepare_reference(&picture(2000, 1000, Jpeg)).unwrap();
        let out = image::load_from_memory_with_format(&wide, Png).unwrap();
        assert_eq!((out.width(), out.height()), (1200, 600));
        // A JPEG with an EXIF block comes out without it.
        let mut with_exif = picture(8, 8, Jpeg);
        let exif = b"Exif\0\0SECRET-PLACE";
        let mut segment = vec![0xFF, 0xE1];
        segment.extend((exif.len() as u16 + 2).to_be_bytes());
        segment.extend(exif);
        with_exif.splice(2..2, segment);
        let clean = crate::agent_extras::prepare_reference(&with_exif).unwrap();
        assert!(!clean.windows(6).any(|w| w == b"SECRET"));

        let mut app = app();
        reading_cli(&mut app, CliImageInput::ClaudeStream);
        app.agent_attach("broken.png", b"not a picture");
        assert_eq!(app.agent.notice, text::get("AGENT_IMAGE_BAD").replace("{name}", "broken.png"));
        app.agent_attach("huge.png", &vec![0; 20 * 1024 * 1024 + 1]);
        assert_eq!(app.agent.notice, text::get("AGENT_IMAGE_TOO_BIG").replace("{name}", "huge.png"));
        app.agent_paste_picture(&egui::ColorImage::filled([4, 4], egui::Color32::RED));
        for n in 0..3 {
            app.agent_attach(&format!("{n}.png"), &picture(4, 4, Png));
        }
        assert_eq!(app.agent.references.len(), 3);
        assert_eq!(app.agent.notice, text::get("AGENT_IMAGE_MAX"));
    }

    #[test]
    fn tb31_an_ai_without_pictures_gets_none() {
        let (mut app, ctx) = (app(), egui::Context::default());
        reading_cli(&mut app, CliImageInput::None);
        let seen = engine(&mut app, vec![], 1);
        app.agent_attach("sketch.png", &picture(8, 8, image::ImageFormat::Png));
        assert!(app.agent.references.is_empty());
        assert_eq!(app.agent.notice, text::get("AGENT_IMAGES_UNREADABLE"));
        // Attached first, then the AI was changed: nothing is sent.
        reading_cli(&mut app, CliImageInput::ClaudeStream);
        app.agent_attach("sketch.png", &picture(8, 8, image::ImageFormat::Png));
        reading_cli(&mut app, CliImageInput::None);
        send(&mut app, &ctx, "look");
        assert!(!app.agent_running());
        assert_eq!(app.agent.input, "look");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn tb41_no_limit_by_default_and_a_user_limit_still_stops() {
        let (mut app, ctx) = (app(), egui::Context::default());
        assert_eq!(app.ai.config.session_token_limit, 0);
        engine(&mut app, vec![Ok(SPACING)], 40_000);
        send(&mut app, &ctx, "long work");
        wait(&mut app, &ctx);
        assert_eq!(app.agent_chat().last().unwrap().tokens, 80_000);
        app.agent_discard();
        app.ai.config.session_token_limit = 1000;
        app.agent.input = "more".into();
        app.agent_send(&ctx);
        assert!(!app.agent_running());
        assert_eq!(app.agent.notice, text::get("AI_TOKEN_LIMIT_REACHED"));
    }

    #[test]
    fn ai_settings_button_opens_the_ai_section() {
        let mut app = app();
        app.open_ai_settings();
        assert!(app.stage.preferences_open);
        assert_eq!(app.stage.preferences_section, 5);
    }

    #[test]
    fn suggestions_follow_what_is_open() {
        let mut app = app();
        app.stage.overview = true;
        let font = app.agent_starters();
        app.stage.overview = false;
        app.agent_show(&["A".to_string()]);
        let drawn = app.agent_starters();
        app.set_glyph("A", Glyph { width: 500.0, ..Glyph::default() }).unwrap();
        let empty = app.agent_starters();
        assert!(drawn != font && empty != drawn && empty.iter().any(|s| s.contains('A')), "{empty:?}");
        for starter in font.iter().chain(&drawn).chain(&empty) {
            assert!(!starter.contains("{g}") && !starter.contains('('), "{starter}");
        }
    }

    // Stage I: live preview, follow behavior, and overview separation.

    #[test]
    fn tb54_tb55_tb56_live_preview_before_finish_matches_final_and_clears() {
        let (mut app, ctx) = (app(), egui::Context::default());
        let before = StagingFont::capture(&app);
        let depth = app.stage.project_past.len();
        let (reached, at_first) = mpsc::channel();
        let (release, gate) = mpsc::channel::<()>();
        let mut calls = 0;
        let drawn = r#"{"tool_calls":[{"name":"set_glyph_contours","arguments":{"name":"A","contours":[{"nodes":[{"x":40,"y":0},{"x":240,"y":0},{"x":240,"y":600},{"x":40,"y":600}]}]}}]}"#;
        start(&mut app, &ctx, Box::new(move |_| {
            calls += 1;
            if calls == 1 {
                return Ok((drawn.to_string(), 5));
            }
            if calls == 2 {
                reached.send(()).unwrap();
                gate.recv().ok();
            }
            Ok((r#"{"tool_calls":[],"final_reply":"done"}"#.to_string(), 5))
        }));
        at_first.recv_timeout(Duration::from_secs(10)).unwrap();
        app.poll_agent(&ctx);
        // TB-54: preview is already visible while the turn is running; doc, dirty, Undo untouched.
        assert!(app.agent.live.shapes.contains_key("A"));
        assert!(before.same_font(&StagingFont::capture(&app)));
        assert_eq!(app.stage.project_past.len(), depth);
        // TB-59: overview filled count reads the document, not live preview.
        assert!(!app.agent.live.shapes.is_empty());

        release.send(()).unwrap();
        wait(&mut app, &ctx);
        // TB-55: final preview matches StagedChange::after exactly.
        let staged = app.agent.pending.as_ref().unwrap().active().unwrap().change.changed_shapes();
        assert_eq!(app.agent.live.shapes.get("A"), staged.iter().find(|(n, _)| n == "A").map(|(_, g)| g));
        app.agent_apply();
        // TB-56: Apply clears preview; one Undo restores original font.
        assert!(app.agent.live.is_empty());
        assert_eq!(app.stage.project_past.len(), depth + 1);
        app.agent_undo();
        assert!(before.same_font(&StagingFont::capture(&app)));

        // TB-56: Discard, New chat, and Stop also clear preview.
        engine(&mut app, vec![Ok(SPACING)], 1);
        send(&mut app, &ctx, "again");
        wait(&mut app, &ctx);
        assert!(!app.agent.live.is_empty());
        app.agent_discard();
        assert!(app.agent.live.is_empty());

        engine(&mut app, vec![Ok(SPACING)], 1);
        send(&mut app, &ctx, "again2");
        wait(&mut app, &ctx);
        assert!(!app.agent.live.is_empty());
        app.agent_new_chat();
        assert!(app.agent.live.is_empty());
    }

    #[test]
    fn tb57_follow_pauses_on_manual_glyph_switch_and_resumes_on_follow_glyph() {
        let mut app = app();
        let g = Glyph { contours: vec![rectangle((20.0, 0.0).into(), (220.0, 500.0).into())], width: 500.0, ..Glyph::default() };
        app.agent.live.push_shapes(&app.path.clone(), 0, vec![("A".into(), g.clone()), ("n".into(), g)], 0.0, true);
        assert!(app.agent.live.following);
        // Automatic follow keeps following enabled.
        app.agent_follow_glyph("A".into());
        assert_eq!(app.active_name, "A");
        assert!(app.agent.live.following);
        // Manual switch pauses following.
        app.switch_glyph("n".into());
        assert!(!app.agent.live.following);
        // Pressing Follow Agent re-enables and jumps to the target.
        app.agent.live.following = true;
        app.agent_follow_glyph("A".into());
        assert_eq!(app.active_name, "A");
        assert!(app.agent.live.following);
    }

    #[test]
    fn tb21_tb22_tb25_three_choices_independent_apply_one_undo_and_count_tokens() {
        let (mut app, ctx) = (app(), egui::Context::default());
        app.agent.auto = true; // multiple choices always require confirmation
        app.agent.choices_count = 3;
        let before = StagingFont::capture(&app);
        let depth = app.stage.project_past.len();
        let counter = Arc::new(Mutex::new(0u64));
        let counter_ref = counter.clone();
        start(&mut app, &ctx, Box::new(move |ask| {
            let mut n = counter_ref.lock().unwrap();
            *n += 1;
            let call = *n;
            if call % 2 == 1 {
                let side = 20 + ((call + 1) / 2) * 15;
                assert!(ask.user.contains(&format!("Option {} of 3", (call + 1) / 2)));
                Ok((format!(r#"{{"tool_calls":[{{"name":"set_spacing","arguments":{{"items":[{{"glyph":"A","left":{side},"right":{side}}}]}}}}]}}"#), 10))
            } else {
                Ok((r#"{"tool_calls":[],"final_reply":"done"}"#.to_string(), 5))
            }
        }));
        wait(&mut app, &ctx);
        let pending = app.agent.pending.as_ref().unwrap();
        assert_eq!(pending.choices.len(), 3);
        let w1 = pending.choices[0].shapes.iter().find(|(n, _)| n == "A").unwrap().1.width;
        let w2 = pending.choices[1].shapes.iter().find(|(n, _)| n == "A").unwrap().1.width;
        let w3 = pending.choices[2].shapes.iter().find(|(n, _)| n == "A").unwrap().1.width;
        // TB-21: each choice started from the same untouched font and differs independently.
        assert_ne!(w1, w2);
        assert_ne!(w2, w3);
        assert!(before.same_font(&StagingFont::capture(&app)));
        // TB-25: all tokens from all 3 choices counted.
        assert_eq!(app.agent_chat().last().unwrap().tokens, 45);
        assert_eq!(app.ai.tokens_used_session, 45);

        // TB-22: applying choice 2 writes only choice 2 in one Undo step.
        app.agent_apply_choice(1);
        assert_eq!(app.get_glyph("A").unwrap().width, w2);
        assert_eq!(app.stage.project_past.len(), depth + 1);
        app.agent_undo();
        assert!(before.same_font(&StagingFont::capture(&app)));
        assert_eq!(app.stage.project_past.len(), depth);
    }

    #[test]
    fn tb23_stop_on_second_choice_keeps_first_choice_offered() {
        let (mut app, ctx) = (app(), egui::Context::default());
        app.agent.choices_count = 3;
        let (at_second, wait_second) = mpsc::channel();
        let (release, gate) = mpsc::channel::<()>();
        let counter = Arc::new(Mutex::new(0u64));
        let counter_ref = counter.clone();
        start(&mut app, &ctx, Box::new(move |_| {
            let mut n = counter_ref.lock().unwrap();
            *n += 1;
            let call = *n;
            if call == 1 {
                Ok((r#"{"tool_calls":[{"name":"set_spacing","arguments":{"items":[{"glyph":"A","left":45,"right":45}]}}]}"#.to_string(), 12))
            } else if call == 2 {
                Ok((r#"{"tool_calls":[],"final_reply":"first done"}"#.to_string(), 8))
            } else {
                at_second.send(()).ok();
                gate.recv().ok();
                Ok((r#"{"tool_calls":[],"final_reply":"cancelled"}"#.to_string(), 7))
            }
        }));
        wait_second.recv_timeout(Duration::from_secs(10)).unwrap();
        app.poll_agent(&ctx);
        app.agent_stop();
        release.send(()).ok();
        let started = Instant::now();
        while !app.agent.stopped.is_empty() {
            assert!(started.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
            app.poll_agent(&ctx);
        }
        let pending = app.agent.pending.as_ref().expect("choice 1 stays offered after Stop");
        assert_eq!(pending.choices.len(), 1);
        assert_eq!(pending.choices[0].index, 1);
        // TB-25: tokens from choice 1 (20) and late stopped choice 2 (7) both count.
        assert_eq!(app.ai.tokens_used_session, 27);
        app.agent_apply();
        assert_eq!(app.agent_chat().last().unwrap().state, ChangeState::Applied);
    }

    #[test]
    fn tb24_font_edited_refuses_all_waiting_choices() {
        let (mut app, ctx) = (app(), egui::Context::default());
        app.agent.choices_count = 2;
        let counter = Arc::new(Mutex::new(0u64));
        let counter_ref = counter.clone();
        start(&mut app, &ctx, Box::new(move |_| {
            let mut n = counter_ref.lock().unwrap();
            *n += 1;
            if *n % 2 == 1 {
                let side = 30 + *n * 5;
                Ok((format!(r#"{{"tool_calls":[{{"name":"set_spacing","arguments":{{"items":[{{"glyph":"A","left":{side},"right":{side}}}]}}}}]}}"#), 5))
            } else {
                Ok((r#"{"tool_calls":[],"final_reply":"ok"}"#.to_string(), 5))
            }
        }));
        wait(&mut app, &ctx);
        assert_eq!(app.agent.pending.as_ref().unwrap().choices.len(), 2);
        let mut glyph = app.get_glyph("A").unwrap();
        glyph.width = 888.0;
        app.set_glyph("A", glyph).unwrap();
        let edited = StagingFont::capture(&app);
        app.agent_apply_choice(0);
        assert!(edited.same_font(&StagingFont::capture(&app)));
        assert!(app.agent.pending.is_none());
        assert_eq!(app.agent_chat().last().unwrap().state, ChangeState::Discarded);
        assert_eq!(app.agent.notice, text::get("AGENT_STALE"));
    }
}
