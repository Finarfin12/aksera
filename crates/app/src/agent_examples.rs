//! Example requests in the empty chat: a pool of 16 for what is open now,
//! shown a few at a time and changed every ten seconds while nobody is looking closely.

use super::*;
use egui_phosphor::regular as ico;
use font_editor_agent::FontHost as _;
use std::time::Duration;

pub(crate) const POOL: usize = 16;
const ROTATE_SECS: f64 = 10.0;
const ROW_HEIGHT: f32 = 40.0;

/// Which part of the pool is on screen, and since when.
#[derive(Default)]
pub(crate) struct ExampleState {
    /// Project, chat and pool the order belongs to.
    key: Option<(String, usize, String)>,
    order: Vec<usize>,
    round: usize,
    /// When the ten seconds of this round started.
    since: f64,
    changed: f64,
}

#[cfg(test)]
impl ExampleState {
    pub(crate) fn round(&self) -> usize {
        self.round
    }
}

/// What is open decides which pool is used.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Subject {
    Font,
    Drawn,
    Empty,
}

impl Subject {
    fn key(self) -> &'static str {
        match self {
            Self::Font => "AGENT_EXAMPLE_FONT_",
            Self::Drawn => "AGENT_EXAMPLE_DRAWN_",
            Self::Empty => "AGENT_EXAMPLE_EMPTY_",
        }
    }
}

/// A shuffled order of `0..len`, the same for the same seed.
pub(crate) fn shuffled(len: usize, seed: u64) -> Vec<usize> {
    let mut order: Vec<usize> = (0..len).collect();
    let mut state = seed | 1;
    for i in (1..len).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        order.swap(i, (state % (i as u64 + 1)) as usize);
    }
    order
}

/// The examples of one round. Rounds walk through the order one after another,
/// so every example is shown before one comes back.
pub(crate) fn visible(order: &[usize], count: usize, round: usize) -> Vec<usize> {
    let len = order.len();
    if len == 0 {
        return Vec::new();
    }
    (0..count.min(len))
        .map(|i| order[(round.wrapping_mul(count) + i) % len])
        .collect()
}

impl EditorApp {
    fn agent_subject(&self) -> (Subject, String) {
        let name = self.active_name.clone();
        let glyph = if self.stage.overview {
            None
        } else {
            self.get_glyph(&name)
        };
        match glyph {
            Some(g) if g.contours.is_empty() && g.components.is_empty() => (Subject::Empty, name),
            Some(_) => (Subject::Drawn, name),
            None => (Subject::Font, String::new()),
        }
    }

    /// The whole pool that fits what is open now: a drawn glyph, an empty one, or the whole font.
    pub(crate) fn agent_starters(&self) -> Vec<String> {
        let (subject, name) = self.agent_subject();
        (1..=POOL)
            .map(|i| text::get(&format!("{}{i}", subject.key())).replace("{g}", &name))
            .collect()
    }

    /// A click only fills the input.
    pub(crate) fn agent_examples_ui(&mut self, ui: &mut egui::Ui) {
        let (subject, name) = self.agent_subject();
        let pool = self.agent_starters();
        let chat = self.agent.chats.get(&self.path).map_or(0, |c| c.current);
        let key = (self.path.clone(), chat, format!("{}{name}", subject.key()));
        let now = ui.input(|i| i.time);
        if self.agent.examples.key.as_ref() != Some(&key) {
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64);
            self.agent.examples = ExampleState {
                key: Some(key),
                order: shuffled(POOL, seed),
                round: 0,
                since: now,
                changed: 0.0,
            };
        }
        let count = if ui.available_height() >= 6.0 * (ROW_HEIGHT + 4.0) + 64.0 {
            6
        } else {
            4
        };
        let mut next = false;
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                crate::agent_panel::flat(ui);
                let other = ui.button(ico::ARROWS_CLOCKWISE);
                crate::agent_panel::label(&other, "AGENT_OTHER_EXAMPLES");
                next = other.clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new(text::get("AGENT_EMPTY")).weak())
                            .wrap(),
                    );
                });
            });
        });
        let examples = &self.agent.examples;
        let shown = visible(&examples.order, count, examples.round);
        // A short fade after a change, unless animations are off.
        let fade = ui.style().animation_time as f64 * 2.0;
        let age = now - examples.changed;
        let mut focused = false;
        let mut chosen = None;
        let list = ui.scope(|ui| {
            if examples.changed > 0.0 && fade > 0.0 && age < fade {
                ui.multiply_opacity((age / fade).max(0.15) as f32);
                ui.ctx().request_repaint();
            }
            crate::agent_panel::flat(ui);
            ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                for i in shown {
                    let Some(example) = pool.get(i) else { continue };
                    let size = egui::vec2(ui.available_width(), ROW_HEIGHT);
                    let response = ui.add(egui::Button::new(example).wrap().min_size(size));
                    focused |= response.has_focus();
                    if response.clicked() {
                        chosen = Some(example.clone());
                    }
                }
            });
        });
        let paused = focused
            || !self.agent.input.is_empty()
            || !ui.input(|i| i.focused)
            || ui.rect_contains_pointer(list.response.rect);
        let state = &mut self.agent.examples;
        if next || (!paused && now - state.since >= ROTATE_SECS) {
            state.round += 1;
            (state.since, state.changed) = (now, now);
            ui.ctx().request_repaint();
        } else if paused {
            state.since = now;
        }
        if !paused {
            ui.ctx().request_repaint_after(Duration::from_secs_f64(
                (ROTATE_SECS - (now - state.since)).max(0.1),
            ));
        }
        if let Some(example) = chosen {
            self.agent.input = example;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn tb47_every_example_is_shown_before_one_returns() {
        for count in [4, 6] {
            let order = shuffled(POOL, 42);
            let mut seen = Vec::new();
            for round in 0..POOL.div_ceil(count) {
                let part = visible(&order, count, round);
                assert_eq!(part.iter().collect::<BTreeSet<_>>().len(), count);
                seen.extend(part);
            }
            assert_eq!(
                seen[..POOL].iter().collect::<BTreeSet<_>>().len(),
                POOL,
                "count {count}"
            );
        }
        assert_ne!(shuffled(POOL, 1), shuffled(POOL, 99));
    }

    #[test]
    fn tb44_each_state_has_sixteen_distinct_prompts() {
        for english in [true, false] {
            text::set_english(english);
            for subject in [Subject::Font, Subject::Drawn, Subject::Empty] {
                let all: BTreeSet<String> = (1..=POOL)
                    .map(|i| text::get(&format!("{}{i}", subject.key())).replace("{g}", "A"))
                    .collect();
                assert_eq!(all.len(), POOL, "{subject:?} {english}");
                for line in all {
                    assert!(
                        !line.is_empty() && !line.contains(['{', '}', '(', ')']),
                        "{line}"
                    );
                }
            }
        }
    }
}
