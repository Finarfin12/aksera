//! Chats and the font brief of one project, kept in the app data folder.
//! API keys, pictures, waiting changes and glyph outlines are never written.

use super::*;
use crate::agent_extras::Card;
use crate::agent_panel::{ChangeState, Chats, Message};
use font_editor_agent::chat_agent::{ReviewState, ToolStep};
use font_editor_agent::font_brief::FontBrief;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub(crate) const CHAT_MAX: usize = 50;
pub(crate) const FILE_MAX: usize = 5 * 1024 * 1024;
const VERSION: u64 = 1;
/// Far above anything this version writes; a bigger file is left alone.
const READ_MAX: u64 = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct StoreFile {
    version: u64,
    #[serde(default)]
    brief: FontBrief,
    #[serde(default)]
    current: usize,
    #[serde(default)]
    chats: Vec<Vec<Saved>>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    user: bool,
    text: String,
    work: Vec<SavedStep>,
    flagged: Vec<String>,
    score: Option<(u32, u32)>,
    duration_ms: u64,
    tokens: u64,
    estimated: bool,
    changed: Vec<String>,
    state: String,
    review: String,
    cards: Vec<SavedCard>,
    attachments: Vec<String>,
    proposal: Option<FontBrief>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedStep {
    tool: String,
    args: Value,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct SavedCard {
    step: SavedStep,
    ok: bool,
    changed: Vec<String>,
}

const REVIEWS: [(ReviewState, &str); 7] = [
    (ReviewState::Off, "off"),
    (ReviewState::NotNeeded, "not_needed"),
    (ReviewState::NoImages, "no_images"),
    (ReviewState::TokenLimit, "token_limit"),
    (ReviewState::Kept, "kept"),
    (ReviewState::RolledBack, "rolled_back"),
    (ReviewState::Failed, "failed"),
];

/// Tool arguments without what belongs to the font or to a picture.
fn clean(value: &Value) -> Value {
    match value {
        Value::Object(map) => map
            .iter()
            .filter(|(key, _)| !matches!(key.as_str(), "contours" | "png_base64"))
            .map(|(key, value)| (key.clone(), clean(value)))
            .collect::<serde_json::Map<_, _>>()
            .into(),
        Value::Array(items) => items.iter().map(clean).collect::<Vec<_>>().into(),
        other => other.clone(),
    }
}

fn step_out(step: &ToolStep) -> SavedStep {
    SavedStep { tool: step.tool.clone(), args: clean(&step.args) }
}

fn step_in(step: SavedStep) -> ToolStep {
    ToolStep { tool: step.tool, args: step.args }
}

fn message_out(m: &Message) -> Saved {
    let state = match m.state {
        ChangeState::None => "none",
        ChangeState::Waiting => "waiting",
        ChangeState::Applied => "applied",
        ChangeState::Undone => "undone",
        ChangeState::Discarded => "discarded",
    };
    let review = REVIEWS.iter().find(|r| r.0 == m.review).map_or("off", |r| r.1);
    Saved {
        user: m.user,
        text: m.text.clone(),
        work: m.work.iter().map(step_out).collect(),
        flagged: m.flagged.clone(),
        score: m.score,
        duration_ms: m.duration_ms,
        tokens: m.tokens,
        estimated: m.estimated,
        changed: m.changed.clone(),
        state: state.to_string(),
        review: review.to_string(),
        cards: m.cards.iter().map(|c| SavedCard { step: step_out(&c.step), ok: c.ok, changed: c.changed.clone() }).collect(),
        attachments: m.attachments.clone(),
        proposal: m.proposal.as_deref().cloned(),
    }
}

fn message_in(s: Saved) -> Message {
    let mut m = Message::new(s.user, s.text);
    m.work = s.work.into_iter().map(step_in).collect();
    m.flagged = s.flagged;
    m.score = s.score;
    m.duration_ms = s.duration_ms;
    m.tokens = s.tokens;
    m.estimated = s.estimated;
    m.changed = s.changed;
    // The waiting change and the undo history are gone with the session that made them.
    m.state = match s.state.as_str() {
        "waiting" | "discarded" => ChangeState::Discarded,
        "undone" => ChangeState::Undone,
        _ => ChangeState::None,
    };
    m.review = REVIEWS.iter().find(|r| r.1 == s.review).map_or(ReviewState::Off, |r| r.0);
    m.cards = s.cards.into_iter().map(|c| Card { step: step_in(c.step), ok: c.ok, changed: c.changed }).collect();
    m.attachments = s.attachments;
    m.proposal = s.proposal.map(Box::new);
    m
}

fn file_of(chats: &Chats) -> StoreFile {
    let kept: Vec<usize> = (0..chats.list.len()).filter(|&i| !chats.list[i].is_empty()).collect();
    StoreFile {
        version: VERSION,
        brief: chats.brief.clone(),
        current: kept.iter().position(|&i| i == chats.current).unwrap_or(kept.len()),
        chats: kept.iter().map(|&i| chats.list[i].iter().map(message_out).collect()).collect(),
    }
}

fn size_of(file: &StoreFile) -> usize {
    serde_json::to_vec(file).map_or(0, |b| b.len())
}

/// Write through a temporary file. Nothing to keep removes the file.
fn store(path: &Path, chats: &Chats) -> std::io::Result<()> {
    let mut file = file_of(chats);
    if file.chats.is_empty() && file.brief.is_empty() {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    // Only chats in use are left here when the file is still too big: the copy on disk loses their oldest messages.
    while size_of(&file) > FILE_MAX {
        let Some(longest) = file.chats.iter_mut().max_by_key(|c| c.len()).filter(|c| !c.is_empty()) else {
            break;
        };
        longest.remove(0);
    }
    let bytes = serde_json::to_vec(&file)?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let written = std::fs::write(&temp, bytes).and_then(|()| std::fs::rename(&temp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

/// Keep a broken file for the user under a name that is not taken.
fn set_aside(path: &Path) -> bool {
    let free = (0..100)
        .map(|n| path.with_extension(if n == 0 { "json.rusak".to_string() } else { format!("json.{n}.rusak") }))
        .find(|p| !p.exists());
    free.is_some_and(|to| std::fs::rename(path, to).is_ok())
}

/// The chats in a file, and the key of a message when something is wrong with it.
/// `locked` chats are never written, so the file on disk stays as it is.
fn read(path: &Path) -> (Chats, Option<&'static str>) {
    let locked = |key| (Chats { locked: true, ..Chats::default() }, Some(key));
    let broken = || {
        let kept = set_aside(path);
        (Chats { locked: !kept, ..Chats::default() }, Some("AGENT_CHATS_BROKEN"))
    };
    match std::fs::metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Chats::default(), None),
        Ok(m) if m.len() > READ_MAX => return locked("AGENT_CHATS_BROKEN"),
        _ => {}
    }
    let Ok(bytes) = std::fs::read(path) else {
        return locked("AGENT_CHATS_BROKEN");
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return broken();
    };
    match value.get("version").and_then(Value::as_u64) {
        Some(v) if v > VERSION => return locked("AGENT_CHATS_NEWER"),
        Some(VERSION) => {}
        _ => return broken(),
    }
    let Ok(file) = serde_json::from_value::<StoreFile>(value) else {
        return broken();
    };
    let list: Vec<Vec<Message>> = file.chats.into_iter().map(|c| c.into_iter().map(message_in).collect()).collect();
    let mut chats = Chats { current: file.current.min(list.len()), list, brief: file.brief, locked: false, unsaved: false };
    // A new chat was open when the file was written.
    if !chats.list.is_empty() && chats.current == chats.list.len() {
        chats.list.push(Vec::new());
    }
    (chats, None)
}

/// The file name of a project, the same for every spelling of its path on Windows.
pub(crate) fn fingerprint(project: &str) -> String {
    let key = project.trim().replace('\\', "/");
    let key = if cfg!(windows) { key.to_lowercase() } else { key };
    Sha256::digest(key.trim_end_matches('/').as_bytes()).iter().take(16).map(|b| format!("{b:02x}")).collect()
}

impl EditorApp {
    /// Where the chats of a project are kept. A project that was never saved has no file.
    pub(crate) fn agent_chat_file(&self, project: &str) -> Option<PathBuf> {
        if project.trim().is_empty() {
            return None;
        }
        Some(self.stage.root.as_ref()?.join("agent-chats").join(format!("{}.json", fingerprint(project))))
    }

    fn agent_read(&mut self, project: &str) -> Chats {
        let Some(path) = self.agent_chat_file(project) else {
            return Chats::default();
        };
        let (chats, notice) = read(&path);
        if let Some(key) = notice {
            self.agent.notice = text::get(key).to_string();
        }
        chats
    }

    /// Read the chats of the open project, once.
    pub(crate) fn agent_load(&mut self) {
        if !self.agent.chats.contains_key(&self.path) {
            let project = self.path.clone();
            let chats = self.agent_read(&project);
            self.agent.chats.insert(project, chats);
        }
    }

    /// Drop the oldest chats over the limits, then write the file of the project.
    pub(crate) fn agent_save(&mut self, project: &str) {
        self.agent_trim(project);
        let Some(path) = self.agent_chat_file(project) else {
            return;
        };
        let Some(chats) = self.agent.chats.get(project).filter(|c| !c.locked && !c.unsaved) else {
            return;
        };
        if store(&path, chats).is_err() {
            self.agent.notice = text::get("AGENT_CHATS_NOT_SAVED").to_string();
        }
    }

    fn agent_trim(&mut self, project: &str) {
        loop {
            let busy = self.agent_busy_chats(project);
            let Some(chats) = self.agent.chats.get(project) else {
                return;
            };
            let count = chats.list.iter().filter(|c| !c.is_empty()).count();
            if count <= CHAT_MAX && size_of(&file_of(chats)) <= FILE_MAX {
                return;
            }
            let oldest = (0..chats.list.len()).find(|i| *i != chats.current && !busy.contains(i));
            let Some(oldest) = oldest else {
                return;
            };
            self.agent_drop_chat(project, oldest);
        }
    }

    /// Take one chat out of memory, keeping every other reference on its own chat.
    fn agent_drop_chat(&mut self, project: &str, index: usize) {
        let Some(chats) = self.agent.chats.get_mut(project).filter(|c| index < c.list.len()) else {
            return;
        };
        chats.list.remove(index);
        if chats.current > index {
            chats.current -= 1;
        }
        self.agent_remap(project, project, |i| match i.cmp(&index) {
            std::cmp::Ordering::Less => Some(i),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(i - 1),
        });
    }

    /// Delete one chat for good. Its queue, waiting change and running request go with it.
    pub(crate) fn agent_delete_chat(&mut self, index: usize) {
        let project = self.path.clone();
        let open = self.agent.chats.get(&project).is_some_and(|c| c.current == index);
        self.agent_drop_chat(&project, index);
        if open {
            self.agent_new_chat();
        }
        self.agent_save(&project);
    }

    /// Delete every chat of the open project. The brief stays.
    pub(crate) fn agent_delete_chats(&mut self) {
        let project = self.path.clone();
        for index in (0..self.agent.chats.get(&project).map_or(0, |c| c.list.len())).rev() {
            self.agent_drop_chat(&project, index);
        }
        if let Some(chats) = self.agent.chats.get_mut(&project) {
            chats.current = 0;
        }
        self.agent_save(&project);
    }

    /// The open project is not on disk: it was never saved, or saving it here failed.
    pub(crate) fn agent_unsaved(&self) -> bool {
        self.path.is_empty() || self.agent.chats.get(&self.path).is_some_and(|c| c.unsaved)
    }

    /// The unsaved project was thrown away, and its chats with it.
    pub(crate) fn agent_forget_unsaved(&mut self) {
        let mut gone: Vec<String> = self.agent.chats.iter().filter(|(_, c)| c.unsaved).map(|(k, _)| k.clone()).collect();
        gone.push(String::new());
        for project in gone {
            self.agent.chats.remove(&project);
            self.agent_remap(&project, &project, |_| None);
        }
    }

    /// The project at `previous` was saved under the current path: its chats go along.
    /// The file of the old location stays, because that project is still on disk.
    pub(crate) fn agent_follow_save(&mut self, previous: &str, saved: bool) {
        let next = self.path.clone();
        if previous == next {
            // A save that works after a failed one.
            if let Some(chats) = self.agent.chats.get_mut(&next).filter(|c| saved && c.unsaved) {
                chats.unsaved = false;
                self.agent_save(&next);
            }
            return;
        }
        let mut moved = match self.agent.chats.remove(previous) {
            Some(chats) => chats,
            None => self.agent_read(previous),
        };
        // Chats already kept for the new location stay, ahead of the ones that move.
        let mut target = match self.agent.chats.remove(&next) {
            Some(chats) => chats,
            None => self.agent_read(&next),
        };
        let offset = target.list.len();
        if !moved.list.is_empty() {
            target.current = offset + moved.current.min(moved.list.len() - 1);
            target.list.append(&mut moved.list);
        }
        if !moved.brief.is_empty() {
            target.brief = moved.brief;
        }
        target.unsaved = !saved;
        self.agent.chats.insert(next.clone(), target);
        self.agent_remap(previous, &next, |i| Some(i + offset));
        if saved {
            self.agent_save(&next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_extras::Queued;
    use font_editor_agent::chat_agent::StagingFont;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// An app with its own data folder and a saved project name, so chats have a file.
    struct Setup {
        app: EditorApp,
        root: PathBuf,
    }

    impl Drop for Setup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn setup(name: &str) -> Setup {
        let root = std::env::temp_dir().join(format!("ZZTest-chats-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut app = EditorApp::default();
        app.stage.root = Some(root.clone());
        app.path = root.join("ZZTest-A.ufo").to_string_lossy().into();
        Setup { app, root }
    }

    fn reopened(s: &Setup) -> EditorApp {
        let mut app = EditorApp::default();
        app.stage.root = Some(s.root.clone());
        app.path = s.app.path.clone();
        app.agent_load();
        app
    }

    fn add(app: &mut EditorApp, chats: &[&str]) {
        app.agent_load();
        let entry = app.agent.chats.get_mut(&app.path).unwrap();
        for text in chats {
            entry.list.push(vec![Message::new(true, *text), Message::new(false, format!("re {text}"))]);
        }
        entry.current = entry.list.len() - 1;
    }

    fn firsts(app: &EditorApp) -> Vec<String> {
        app.agent.chats[&app.path].list.iter().filter_map(|c| c.first().map(|m| m.text.clone())).collect()
    }

    fn file(app: &EditorApp) -> String {
        std::fs::read_to_string(app.agent_chat_file(&app.path).unwrap()).unwrap_or_default()
    }

    fn brief() -> FontBrief {
        FontBrief { style: "ZZTest grotesque".into(), stem: Some(80.0), ..FontBrief::default() }
    }

    fn queue(app: &mut EditorApp, chat: usize, held: bool) {
        app.agent.input = format!("queued {chat}");
        let draft = app.agent_draft();
        app.agent.queue.push(Queued { project: app.path.clone(), chat, draft, held });
    }

    fn places(app: &EditorApp) -> Vec<(String, usize)> {
        app.agent.queue.iter().map(|q| (q.draft.prompt.clone(), q.chat)).collect()
    }

    /// A turn that waits until the sender is used or dropped.
    fn start_waiting(app: &mut EditorApp) -> (std::sync::mpsc::Sender<()>, Arc<AtomicBool>) {
        let (release, gate) = std::sync::mpsc::channel::<()>();
        let cancel = Arc::new(AtomicBool::new(false));
        app.agent.input = "running".into();
        app.agent_start(&egui::Context::default(), cancel.clone(), Box::new(move |_| {
            gate.recv().ok();
            Ok((r#"{"tool_calls":[],"final_reply":"done"}"#.to_string(), 1))
        }));
        assert!(app.agent_running());
        (release, cancel)
    }

    fn finish(app: &mut EditorApp) {
        let started = std::time::Instant::now();
        while app.agent_running() {
            assert!(started.elapsed() < std::time::Duration::from_secs(20), "the turn did not finish");
            std::thread::sleep(std::time::Duration::from_millis(5));
            app.poll_agent(&egui::Context::default());
        }
    }

    #[test]
    fn tb35_chats_and_brief_come_back_and_old_cards_cannot_be_applied() {
        let mut s = setup("reload");
        add(&mut s.app, &["first", "second"]);
        let chats = s.app.agent.chats.get_mut(&s.app.path).unwrap();
        chats.current = 0;
        chats.brief = brief();
        chats.list[0][1].state = ChangeState::Waiting;
        chats.list[0][0].attachments = vec!["sketch.png".into()];
        chats.list[1][1].state = ChangeState::Applied;
        chats.list[1][1].review = ReviewState::Kept;
        let path = s.app.path.clone();
        s.app.agent_save(&path);
        let mut app = reopened(&s);
        assert_eq!(firsts(&app), ["first", "second"]);
        let chats = &app.agent.chats[&app.path];
        assert_eq!((chats.current, &chats.brief), (0, &brief()));
        assert_eq!(chats.list[0][1].state, ChangeState::Discarded);
        assert_eq!(chats.list[0][0].attachments, ["sketch.png"]);
        assert_eq!(chats.list[1][1].state, ChangeState::None, "no Undo for a change of an earlier session");
        assert_eq!(chats.list[1][1].review, ReviewState::Kept);
        let before = StagingFont::capture(&app);
        app.agent_apply();
        app.agent_undo();
        assert!(before.same_font(&StagingFont::capture(&app)));
    }

    #[test]
    fn a_new_empty_chat_is_still_the_open_one_after_reload() {
        let mut s = setup("empty-open");
        add(&mut s.app, &["first"]);
        s.app.agent_new_chat();
        let path = s.app.path.clone();
        s.app.agent_save(&path);
        let app = reopened(&s);
        assert!(app.agent_chat().is_empty());
        assert_eq!(firsts(&app), ["first"]);
    }

    #[test]
    fn tb36_the_chat_file_has_no_outlines_or_pictures_and_the_project_has_no_chats() {
        let mut s = setup("content");
        add(&mut s.app, &["ZZTest secret words"]);
        let step = ToolStep {
            tool: "set_glyph_contours".into(),
            args: serde_json::json!({ "name": "A", "width": 500, "contours": [{ "nodes": [1, 2] }], "deep": { "png_base64": "iVBOR" } }),
        };
        let chats = s.app.agent.chats.get_mut(&s.app.path).unwrap();
        chats.brief = brief();
        chats.list[0][1].work = vec![step.clone()];
        chats.list[0][1].cards = vec![Card { step, ok: true, changed: vec!["A".into()] }];
        let path = s.app.path.clone();
        s.app.agent_save(&path);
        let saved = file(&s.app);
        for absent in ["\"contours\"", "\"nodes\"", "png_base64", "iVBOR", "api_key", "\"retry\""] {
            assert!(!saved.contains(absent), "{absent} in {saved}");
        }
        assert!(saved.contains("set_glyph_contours"));
        (s.app.stage.info.family, s.app.stage.info.style) = ("ZZTest".into(), "Regular".into());
        s.app.save_all().unwrap();
        let mut folders = vec![PathBuf::from(&s.app.path)];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
                    assert!(!text.contains("ZZTest secret words") && !text.contains("ZZTest grotesque"), "{}", path.display());
                }
            }
        }
    }

    #[test]
    fn tb37_a_broken_file_is_set_aside_and_a_newer_one_is_left_alone() {
        let mut s = setup("broken");
        let path = s.app.path.clone();
        let target = s.app.agent_chat_file(&path).unwrap();
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, "{ not json").unwrap();
        s.app.agent_load();
        assert_eq!(s.app.agent.notice, text::get("AGENT_CHATS_BROKEN"));
        assert_eq!(std::fs::read_to_string(target.with_extension("json.rusak")).unwrap(), "{ not json");
        add(&mut s.app, &["after"]);
        s.app.agent_save(&path);
        assert!(file(&s.app).contains("after"));

        let newer = r#"{"version":2,"something":true}"#;
        std::fs::write(&target, newer).unwrap();
        s.app.agent.chats.clear();
        s.app.agent_load();
        assert_eq!(s.app.agent.notice, text::get("AGENT_CHATS_NEWER"));
        add(&mut s.app, &["not written"]);
        s.app.agent_save(&path);
        s.app.agent_delete_chats();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), newer);
    }

    #[test]
    fn at_most_fifty_chats_and_five_megabytes_oldest_first() {
        let mut s = setup("limits");
        let names: Vec<String> = (0..53).map(|i| format!("chat {i}")).collect();
        add(&mut s.app, &names.iter().map(String::as_str).collect::<Vec<_>>());
        queue(&mut s.app, 0, false);
        queue(&mut s.app, 10, false);
        let path = s.app.path.clone();
        s.app.agent_save(&path);
        let left = firsts(&s.app);
        assert_eq!(left.len(), CHAT_MAX);
        assert_eq!(left[0], "chat 0", "a chat with a waiting request stays");
        assert_eq!(left[1], "chat 4");
        assert_eq!(places(&s.app), [("queued 0".to_string(), 0), ("queued 10".to_string(), 7)]);
        assert_eq!(s.app.agent_chat()[0].text, "chat 52");

        s.app.agent.queue.clear();
        let big = "x".repeat(1024 * 1024);
        for chat in s.app.agent.chats.get_mut(&path).unwrap().list.iter_mut().take(8) {
            chat[1].text = big.clone();
        }
        s.app.agent_save(&path);
        assert!(file(&s.app).len() <= FILE_MAX);
        assert!(!firsts(&s.app).contains(&"chat 0".to_string()));
        assert_eq!(s.app.agent_chat()[0].text, "chat 52");

        // The open chat alone is too big: it loses old messages in the file only.
        s.app.agent_delete_chats();
        add(&mut s.app, &["only"]);
        let chat = &mut s.app.agent.chats.get_mut(&path).unwrap().list[0];
        for _ in 0..7 {
            chat.push(Message::new(false, big.clone()));
        }
        s.app.agent_save(&path);
        assert!(file(&s.app).len() <= FILE_MAX);
        assert_eq!(s.app.agent_chat().len(), 9);
    }

    #[test]
    fn deleting_keeps_queue_and_running_turn_on_their_own_chat_and_removes_the_data() {
        let mut s = setup("delete");
        add(&mut s.app, &["one", "two", "three"]);
        let path = s.app.path.clone();
        s.app.agent.chats.get_mut(&path).unwrap().brief = brief();
        let (release, cancel) = start_waiting(&mut s.app);
        queue(&mut s.app, 0, true);
        queue(&mut s.app, 2, true);
        s.app.agent_delete_chat(1);
        assert_eq!(places(&s.app), [("queued 0".to_string(), 0), ("queued 2".to_string(), 1)]);
        assert_eq!(s.app.agent_busy_chats(&path), [0, 1].into());
        assert!(!cancel.load(Ordering::SeqCst));
        assert!(!file(&s.app).contains("re two"));
        release.send(()).unwrap();
        finish(&mut s.app);
        assert_eq!(s.app.agent.chats[&path].list[1].last().unwrap().text, "done");
        assert_eq!(s.app.agent.chats[&path].list[0].last().unwrap().text, "re one");

        let (_release, cancel) = start_waiting(&mut s.app);
        s.app.agent_delete_chat(1);
        assert!(cancel.load(Ordering::SeqCst), "deleting the running chat stops it");
        assert!(!s.app.agent_running());
        assert!(s.app.agent_chat().is_empty());
        assert_eq!(places(&s.app), [("queued 0".to_string(), 0)]);
        assert_eq!(firsts(&s.app), ["one"]);
        assert!(!file(&s.app).contains("re three"));

        s.app.agent_delete_chats();
        assert!(s.app.agent.queue.is_empty());
        assert!(!file(&s.app).contains("re one"));
        assert!(file(&s.app).contains("ZZTest grotesque"), "the brief stays");
        s.app.agent_brief_keep(FontBrief::default());
        assert!(!s.app.agent_chat_file(&path).unwrap().exists());
    }

    #[test]
    fn tb38_first_save_and_save_as_take_chats_queue_and_turn_along() {
        let mut s = setup("save-as");
        let saved = s.app.path.clone();
        s.app.path.clear();
        add(&mut s.app, &["draft chat"]);
        s.app.agent_save("");
        assert!(!s.root.join("agent-chats").exists(), "an unsaved project stays in memory");
        s.app.path = saved.clone();
        s.app.agent_follow_save("", true);
        assert!(file(&s.app).contains("draft chat"));

        s.app.agent.chats.get_mut(&saved).unwrap().brief = brief();
        add(&mut s.app, &["second"]);
        let other = s.root.join("ZZTest-B.ufo").to_string_lossy().into_owned();
        // The destination already has a chat of its own.
        s.app.path = other.clone();
        add(&mut s.app, &["kept there"]);
        s.app.agent_save(&other);
        s.app.agent.chats.remove(&other);
        s.app.path = saved.clone();
        let (release, _cancel) = start_waiting(&mut s.app);
        queue(&mut s.app, 0, true);
        s.app.path = other.clone();
        s.app.agent_follow_save(&saved, true);
        assert_eq!(firsts(&s.app), ["kept there", "draft chat", "second"]);
        assert_eq!(places(&s.app), [("queued 0".to_string(), 1)]);
        assert_eq!(s.app.agent_busy_chats(&other), [1, 2].into());
        assert!(s.app.agent_busy_chats(&saved).is_empty());
        assert_eq!(s.app.agent.chats[&other].brief, brief());
        release.send(()).unwrap();
        finish(&mut s.app);
        assert_eq!(s.app.agent_chat().last().unwrap().text, "done");
        assert!(file(&s.app).contains("draft chat") && file(&s.app).contains("done"));
        let old = std::fs::read_to_string(s.app.agent_chat_file(&saved).unwrap()).unwrap();
        assert!(old.contains("draft chat"), "the old project keeps its chats");
    }

    #[test]
    fn a_failed_first_save_leaves_nothing_for_the_next_project_there() {
        let mut s = setup("save-failed");
        let target = s.app.path.clone();
        s.app.path.clear();
        add(&mut s.app, &["draft chat"]);
        s.app.agent.chats.get_mut("").unwrap().brief = brief();
        s.app.path = target.clone();
        s.app.agent_follow_save("", false);
        s.app.agent_save(&target);
        assert!(s.app.agent_unsaved());
        assert!(!s.root.join("agent-chats").exists(), "nothing is written for a failed save");

        // Another project is opened at that very location.
        s.app.agent_forget_unsaved();
        s.app.agent_load();
        assert!(s.app.agent.chats[&target].brief.is_empty());
        assert!(firsts(&s.app).is_empty());

        // The same failure, then a save that works.
        s.app.agent.chats.clear();
        s.app.path.clear();
        add(&mut s.app, &["second draft"]);
        s.app.path = target.clone();
        s.app.agent_follow_save("", false);
        s.app.agent_follow_save(&target, true);
        assert!(!s.app.agent_unsaved());
        assert!(file(&s.app).contains("second draft"));
    }

    #[test]
    fn continue_queue_releases_only_the_open_chat() {
        let mut s = setup("resume");
        add(&mut s.app, &["one", "two"]);
        queue(&mut s.app, 0, true);
        queue(&mut s.app, 1, true);
        let last = s.app.agent.queue.pop().unwrap();
        s.app.agent.queue.push(Queued { project: "other".into(), ..last });
        queue(&mut s.app, 1, true);
        s.app.agent_resume_queue();
        let held: Vec<bool> = s.app.agent.queue.iter().map(|q| q.held).collect();
        assert_eq!(held, [true, true, false]);
    }

    #[test]
    fn tb34_reviewing_a_suggestion_shows_its_words_and_saves_nothing_yet() {
        let mut s = setup("suggestion");
        s.app.agent_brief_keep(FontBrief { usage: "ZZTest books".into(), ..FontBrief::default() });
        s.app.agent_brief_open(Some(brief()));
        let form = s.app.agent.brief_form.as_ref().unwrap();
        assert_eq!((form.style.as_str(), form.usage.as_str(), form.stem.as_str()), ("ZZTest grotesque", "ZZTest books", "80"));
        assert!(s.app.agent_brief().style.is_empty());
        s.app.agent_brief_save();
        assert_eq!(s.app.agent_brief(), FontBrief { usage: "ZZTest books".into(), ..brief() });
        assert!(file(&s.app).contains("ZZTest grotesque"));
    }

    #[test]
    fn one_project_has_one_file_name() {
        assert_eq!(fingerprint("C:\\Fonts\\A.ufo"), fingerprint(" C:/Fonts/A.ufo/ "));
        assert_ne!(fingerprint("C:/Fonts/A.ufo"), fingerprint("C:/Fonts/B.ufo"));
        assert_eq!(fingerprint("C:/a").len(), 32);
    }
}
