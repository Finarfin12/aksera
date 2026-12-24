//! Live canvas preview of glyphs the Agent has drawn in its working copy.
//! Nothing here enters the document, Undo history, or saved chats.

use std::collections::{BTreeMap, VecDeque};

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use font_editor_core::kurbo::{CubicBez, ParamCurve, ParamCurveArclen};
use font_editor_core::{Contour, Glyph, Node, Point};

/// Duration to animate one glyph outline contour by contour.
pub(crate) const DRAW_SECS: f64 = 1.2;
/// When more than this many glyphs wait in line, older ones appear complete at once.
const FAST_QUEUE_LIMIT: usize = 3;

#[derive(Clone, Debug)]
pub(crate) struct LivePreview {
    /// Latest preview glyph per name.
    pub shapes: BTreeMap<String, Glyph>,
    /// Glyphs waiting to be animated.
    pub queue: VecDeque<String>,
    /// Glyph animating now.
    pub current: Option<String>,
    /// Start time in seconds for `current`.
    pub started: f64,
    /// Automatically follow the glyph being drawn.
    pub following: bool,
    /// Project path the preview belongs to.
    pub project: String,
    /// Chat index the preview belongs to.
    pub chat: usize,
    /// Set briefly while the app itself opens a glyph to follow the Agent.
    pub auto_opening: bool,
}

impl Default for LivePreview {
    fn default() -> Self {
        Self {
            shapes: BTreeMap::new(),
            queue: VecDeque::new(),
            current: None,
            started: 0.0,
            following: true,
            project: String::new(),
            chat: 0,
            auto_opening: false,
        }
    }
}

impl LivePreview {
    pub(crate) fn is_empty(&self) -> bool {
        self.shapes.is_empty() && self.current.is_none() && self.queue.is_empty()
    }

    pub(crate) fn clear(&mut self) {
        self.shapes.clear();
        self.queue.clear();
        self.current = None;
        self.started = 0.0;
        self.following = true;
        self.project.clear();
        self.chat = 0;
        self.auto_opening = false;
    }

    /// Store newly drawn shapes from `Progress::ToolDone` and schedule animation.
    /// Returns the first glyph name that should become current if `following` is on.
    pub(crate) fn push_shapes(
        &mut self,
        project: &str,
        chat: usize,
        shapes: Vec<(String, Glyph)>,
        now: f64,
        animate: bool,
    ) -> Option<String> {
        if shapes.is_empty() {
            return None;
        }
        self.project = project.to_string();
        self.chat = chat;
        let mut focus = None;
        for (name, glyph) in shapes {
            self.shapes.insert(name.clone(), glyph);
            if animate {
                if self.current.as_deref() != Some(name.as_str()) {
                    self.queue.retain(|q| q != &name);
                    self.queue.push_back(name.clone());
                }
            } else {
                focus = Some(name);
            }
        }
        if !animate {
            self.queue.clear();
            self.current = None;
            return focus;
        }
        // When more than 3 glyphs are queued, skip straight to the newest.
        while self.queue.len() > FAST_QUEUE_LIMIT {
            self.queue.pop_front();
        }
        if self.current.is_none() {
            self.current = self.queue.pop_front();
            self.started = now;
            return self.current.clone();
        }
        // If queue overflowed while something was animating, jump ahead.
        if self.queue.len() >= FAST_QUEUE_LIMIT {
            self.current = self.queue.pop_back();
            self.queue.clear();
            self.started = now;
            return self.current.clone();
        }
        None
    }

    /// Replace preview shapes with exact final shapes from `StagedChange::after`.
    pub(crate) fn replace_with_final(&mut self, project: &str, chat: usize, shapes: Vec<(String, Glyph)>) {
        self.project = project.to_string();
        self.chat = chat;
        self.shapes.clear();
        for (name, glyph) in shapes {
            self.shapes.insert(name, glyph);
        }
        self.queue.clear();
        self.current = None;
    }

    /// Advance animation state. Returns `(newly_opened_glyph, still_animating)`.
    pub(crate) fn tick(&mut self, now: f64, animate: bool) -> (Option<String>, bool) {
        if !animate {
            let last = self.queue.pop_back().or_else(|| self.current.take());
            self.queue.clear();
            self.current = None;
            return (last, false);
        }
        let Some(_) = self.current else {
            if let Some(next) = self.queue.pop_front() {
                self.current = Some(next.clone());
                self.started = now;
                return (Some(next), true);
            }
            return (None, false);
        };
        if now - self.started >= DRAW_SECS {
            if let Some(next) = self.queue.pop_front() {
                self.current = Some(next.clone());
                self.started = now;
                return (Some(next), true);
            }
            self.current = None;
            return (None, false);
        }
        (None, true)
    }

    /// Progress in `0.0..=1.0` for `name`. Returns `1.0` when not animating.
    pub(crate) fn progress_for(&self, name: &str, now: f64, animate: bool) -> f64 {
        if !animate || self.current.as_deref() != Some(name) {
            return 1.0;
        }
        ((now - self.started) / DRAW_SECS).clamp(0.0, 1.0)
    }

    /// Return the partial (or complete) glyph, optional cursor point, and whether fill should show.
    pub(crate) fn glyph_frame(&self, name: &str, now: f64, animate: bool) -> Option<(Glyph, Option<Point>, bool)> {
        let glyph = self.shapes.get(name)?;
        let progress = self.progress_for(name, now, animate);
        if progress >= 1.0 {
            return Some((glyph.clone(), None, true));
        }
        let (partial, cursor) = partial_glyph(glyph, progress);
        Some((partial, cursor, false))
    }

    /// The glyph to open when the user presses "Follow Agent".
    pub(crate) fn follow_target(&self) -> Option<String> {
        self.current
            .clone()
            .or_else(|| self.queue.back().cloned())
            .or_else(|| self.shapes.keys().next().cloned())
    }
}

/// Slice a glyph by arc length across all its contours.
/// Returns the partial glyph (with open in-progress contour) and the current tip on the curve.
pub(crate) fn partial_glyph(glyph: &Glyph, progress: f64) -> (Glyph, Option<Point>) {
    let p = progress.clamp(0.0, 1.0);
    if p >= 1.0 {
        return (glyph.clone(), None);
    }
    let mut total_len = 0.0;
    let mut seg_lens: Vec<Vec<(CubicBez, f64)>> = Vec::with_capacity(glyph.contours.len());
    for c in &glyph.contours {
        let mut list = Vec::with_capacity(c.segments());
        for i in 0..c.segments() {
            if let Some(bez) = c.curve(i) {
                let len = c.curve_length(i).max(0.0);
                total_len += len;
                list.push((bez, len));
            }
        }
        seg_lens.push(list);
    }
    if total_len <= 1e-6 {
        return (glyph.clone(), glyph.contours.first().and_then(|c| c.nodes.first()).map(|n| n.p));
    }
    let mut remaining = total_len * p;
    let mut out_contours = Vec::new();
    let mut cursor: Option<Point> = None;

    for (ci, list) in seg_lens.into_iter().enumerate() {
        if remaining <= 0.0 {
            break;
        }
        let src = &glyph.contours[ci];
        let mut out = Contour { nodes: Vec::new(), closed: false };
        let mut contour_done = true;
        for (si, (bez, len)) in list.into_iter().enumerate() {
            if remaining <= 0.0 {
                contour_done = false;
                break;
            }
            if len <= 1e-6 || remaining >= len {
                if out.nodes.is_empty() {
                    out.nodes.push(Node { p: bez.p0, incoming: None, outgoing: None, smooth: false });
                }
                if let Some(last) = out.nodes.last_mut() {
                    last.outgoing = Some(bez.p1);
                }
                out.nodes.push(Node { p: bez.p3, incoming: Some(bez.p2), outgoing: None, smooth: false });
                cursor = Some(bez.p3);
                remaining -= len;
            } else {
                // Find parameter t matching the remaining arc length on this cubic segment.
                let t = param_at_arclen(bez, remaining, len);
                let sub = bez.subsegment(0.0..t);
                if out.nodes.is_empty() {
                    out.nodes.push(Node { p: sub.p0, incoming: None, outgoing: None, smooth: false });
                }
                if let Some(last) = out.nodes.last_mut() {
                    last.outgoing = Some(sub.p1);
                }
                out.nodes.push(Node { p: sub.p3, incoming: Some(sub.p2), outgoing: None, smooth: false });
                cursor = Some(sub.p3);
                remaining = 0.0;
                contour_done = false;
                let _ = si;
                break;
            }
        }
        if contour_done && src.closed && out.nodes.len() >= 2 {
            // Merge closing segment back onto the first node.
            if let (Some(last), Some(first)) = (out.nodes.pop(), out.nodes.first_mut()) {
                first.incoming = last.incoming;
                out.closed = true;
            }
        }
        if !out.nodes.is_empty() {
            out_contours.push(out);
        }
    }

    (
        Glyph {
            contours: out_contours,
            width: glyph.width,
            components: Vec::new(),
            anchors: Vec::new(),
        },
        cursor,
    )
}

/// Binary search for `t` in `0.0..=1.0` where `bez.subsegment(0.0..t).arclen()` equals `target`.
fn param_at_arclen(bez: CubicBez, target: f64, total: f64) -> f64 {
    if total <= 1e-6 || target <= 0.0 {
        return 0.0;
    }
    if target >= total {
        return 1.0;
    }
    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    for _ in 0..14 {
        let mid = (lo + hi) * 0.5;
        if bez.subsegment(0.0..mid).arclen(0.5) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) * 0.5
}

/// Accent color for preview strokes and fills.
pub(crate) fn preview_color(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(95, 175, 240)
    } else {
        Color32::from_rgb(35, 110, 185)
    }
}

/// Draw the animated Agent cursor pill labeled `Agent` at `pos`.
pub(crate) fn draw_agent_cursor(painter: &egui::Painter, pos: Pos2, label: &str, dark: bool) {
    let accent = preview_color(dark);
    // Pointer dot right on the curve point.
    painter.circle_filled(pos, 4.5, accent);
    painter.circle_stroke(pos, 5.5, Stroke::new(1.5, Color32::WHITE));
    // Small pill badge offset slightly below-right.
    let text_pos = pos + Vec2::new(10.0, 10.0);
    let galley = painter.layout_no_wrap(label.to_string(), egui::FontId::proportional(11.0), Color32::WHITE);
    let rect = Rect::from_min_size(text_pos, galley.size() + Vec2::new(10.0, 4.0));
    painter.rect_filled(rect, 6.0, accent);
    painter.galley(rect.min + Vec2::new(5.0, 2.0), galley, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use font_editor_core::{ellipse, rectangle};

    fn square() -> Glyph {
        Glyph {
            contours: vec![rectangle(Point::new(0.0, 0.0), Point::new(400.0, 400.0))],
            width: 500.0,
            ..Glyph::default()
        }
    }

    fn on_curve(glyph: &Glyph, p: Point, tol: f64) -> bool {
        glyph
            .contours
            .iter()
            .filter_map(|c| c.nearest(p))
            .any(|(_, _, d)| d <= tol)
    }

    #[test]
    fn tb58_cursor_stays_on_curve_and_finishes_on_time() {
        let g = Glyph {
            contours: vec![ellipse(Point::new(50.0, 0.0), Point::new(450.0, 500.0))],
            width: 500.0,
            ..Glyph::default()
        };
        for step in 1..10 {
            let t = step as f64 / 10.0;
            let (partial, cursor) = partial_glyph(&g, t);
            let pt = cursor.expect("cursor during animation");
            assert!(on_curve(&g, pt, 1.5), "t={t} cursor={pt:?} not on curve");
            assert!(!partial.contours.is_empty());
            assert!(partial.contours.iter().any(|c| !c.closed), "fill waits until closed");
        }
        let mut live = LivePreview::default();
        live.push_shapes("p", 0, vec![("a".into(), g.clone())], 10.0, true);
        let (_, animating) = live.tick(10.5, true);
        assert!(animating);
        let (_, cursor, filled) = live.glyph_frame("a", 10.5, true).unwrap();
        assert!(cursor.is_some() && !filled);
        // After DRAW_SECS animation ends and stops requesting repaints.
        let (_, animating) = live.tick(10.0 + DRAW_SECS + 0.01, true);
        assert!(!animating);
        let (final_g, cursor, filled) = live.glyph_frame("a", 10.0 + DRAW_SECS + 0.01, true).unwrap();
        assert!(cursor.is_none() && filled && final_g == g);
    }

    #[test]
    fn tb58_no_animation_shows_full_shape_immediately() {
        let g = square();
        let mut live = LivePreview::default();
        live.push_shapes("p", 0, vec![("a".into(), g.clone())], 0.0, false);
        let (shown, cursor, filled) = live.glyph_frame("a", 0.0, false).unwrap();
        assert_eq!(shown, g);
        assert!(cursor.is_none() && filled);
        assert!(!live.tick(0.0, false).1);
    }

    #[test]
    fn tb56_queue_overflow_jumps_and_clear_empties_everything() {
        let g = square();
        let mut live = LivePreview::default();
        live.push_shapes(
            "p",
            0,
            vec![
                ("a".into(), g.clone()),
                ("b".into(), g.clone()),
                ("c".into(), g.clone()),
                ("d".into(), g.clone()),
            ],
            0.0,
            true,
        );
        assert_eq!(live.shapes.len(), 4);
        assert!(live.queue.len() <= FAST_QUEUE_LIMIT);
        live.clear();
        assert!(live.is_empty());
        assert!(live.following);
    }
}
