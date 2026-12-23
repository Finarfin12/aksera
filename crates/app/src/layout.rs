use super::*;
use egui_phosphor::regular as ico;
use serde::{Deserialize, Serialize};

pub const MAX_TABS: usize = 12;
pub const DOCK_MIN: f32 = 240.0;
pub const DOCK_MAX: f32 = 400.0;
pub const DOCK_DEFAULT: f32 = 280.0;
const RULER_TOP: f32 = 20.0;
const RULER_LEFT: f32 = 44.0;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub dock: bool,
    pub tools: bool,
    pub options: bool,
    pub status: bool,
    pub rulers: bool,
    pub preview_strip: bool,
    pub groups: [bool; 3],
    pub collapsed: [bool; 3],
    pub group_tab: [usize; 3],
    pub dock_width: f32,
}
impl Default for Layout {
    fn default() -> Self {
        Self { dock: true, tools: true, options: true, status: true, rulers: true, preview_strip: true, groups: [true; 3], collapsed: [false; 3], group_tab: [0; 3], dock_width: DOCK_DEFAULT }
    }
}
impl Layout {
    pub fn normalize(&mut self) {
        self.dock_width = if self.dock_width.is_finite() { self.dock_width.clamp(DOCK_MIN, DOCK_MAX) } else { DOCK_DEFAULT };
        for tab in &mut self.group_tab { *tab = (*tab).min(2); }
    }
}

pub fn push_tab(tabs: &mut Vec<String>, name: &str, max: usize) {
    if !tabs.iter().any(|t| t == name) { tabs.push(name.to_string()); }
    while tabs.len() > max {
        match tabs.iter().position(|t| t != name) { Some(i) => { tabs.remove(i); } None => break }
    }
}

fn group_titles() -> [String; 3] {
    [format!("{} / {}", text::GLYPHS(), text::REFERENCE()), format!("{} / {}", text::OUTLINE(), text::COMPONENTS()), format!("{} / {}", text::SPACING(), text::TRANSFORM())]
}
fn group_tabs(group: usize, pro: bool) -> Vec<&'static str> {
    match group {
        0 => vec![text::GLYPHS(), text::REFERENCE()],
        1 => { let mut v = vec![text::OUTLINE(), text::COMPONENTS()]; if pro { v.push(text::SNAP()); } v }
        _ => { let mut v = vec![text::SPACING(), text::TRANSFORM()]; if pro { v.push(text::POINT()); } v }
    }
}

impl EditorApp {
    #[allow(dead_code)]
    pub fn tool_name(&self) -> &'static str {
        match self.tool { Tool::Select => "select", Tool::Pen => "pen", Tool::Add => "add", Tool::Rectangle => "rectangle", Tool::Ellipse => "ellipse", Tool::Hand => "hand", Tool::Zoom => "zoom", Tool::ZoomOut => "zoom-out", Tool::Measure => "measure", Tool::Eraser => "eraser", Tool::Pencil => "pencil", Tool::StemBrush => "stem_brush", Tool::Knife => "knife", Tool::Ruler => "ruler" }
    }
    pub fn sync_tabs(&mut self) {
        let names = self.document.names();
        self.stage.tabs.retain(|n| names.contains(n));
        if !self.stage.overview && names.contains(&self.active_name) { push_tab(&mut self.stage.tabs, &self.active_name.clone(), MAX_TABS); }
        if self.stage.tour_active { return; }
        let key = self.path.clone();
        let active = if self.stage.overview { String::new() } else { self.active_name.clone() };
        let changed = self.stage.settings.open_tabs.get(&key) != Some(&self.stage.tabs) || self.stage.settings.active_tabs.get(&key) != Some(&active);
        if changed {
            self.stage.settings.open_tabs.insert(key.clone(), self.stage.tabs.clone());
            self.stage.settings.active_tabs.insert(key, active);
            self.persist_settings();
        }
    }
    pub fn open_glyph(&mut self, name: String) {
        self.switch_glyph(name);
        self.stage.overview = false;
        self.stage.tab = 0;
        self.sync_tabs();
    }
    pub fn open_char(&mut self, ch: char) {
        self.switch_char(ch);
        self.stage.overview = false;
        self.stage.tab = 0;
        self.sync_tabs();
    }
    pub fn close_tab(&mut self, name: &str) {
        let Some(i) = self.stage.tabs.iter().position(|t| t == name) else { return; };
        self.stage.tabs.remove(i);
        if !self.stage.overview && name == self.active_name {
            if self.stage.tabs.is_empty() { self.stage.overview = true; }
            else { let next = self.stage.tabs[i.min(self.stage.tabs.len() - 1)].clone(); self.switch_glyph(next); }
        }
        self.sync_tabs();
    }
    pub fn restore_tabs(&mut self, fresh: bool) {
        self.stage.overview = false;
        if fresh { self.stage.tabs = vec![self.active_name.clone()]; return; }
        let names = self.document.names();
        let key = self.path.clone();
        let missing = self.stage.settings.open_tabs.get(&key).map_or(0, |stored| stored.iter().filter(|n| !names.contains(n)).count());
        let mut tabs: Vec<String> = Vec::new();
        for n in self.stage.settings.open_tabs.get(&key).cloned().unwrap_or_default() {
            if names.contains(&n) && !tabs.contains(&n) && tabs.len() < MAX_TABS { tabs.push(n); }
        }
        let active = self.stage.settings.active_tabs.get(&key).cloned();
        if tabs.is_empty() && active.as_deref() != Some("") { tabs.push(self.active_name.clone()); }
        self.stage.tabs = tabs;
        match active {
            Some(a) if a.is_empty() => self.stage.overview = true,
            Some(a) if self.stage.tabs.contains(&a) => self.switch_glyph(a),
            Some(_) if missing > 0 => { if let Some(first) = self.stage.tabs.first().cloned() { self.switch_glyph(first); } }
            _ => {}
        }
        if missing > 0 {
            // Store the cleaned list so the message appears only once.
            self.stage.settings.open_tabs.insert(key, self.stage.tabs.clone());
            self.notify(text::TABS_CLOSED().replace("{n}", &missing.to_string()));
        }
    }
    pub fn toggle_dock(&mut self) {
        self.stage.settings.layout.dock = !self.stage.settings.layout.dock;
        self.persist_settings();
    }
    pub fn reset_layout(&mut self) {
        self.stage.settings.layout = Layout::default();
        self.stage.dock_gen += 1;
        self.persist_settings();
    }
    pub fn reveal_tour_section(&mut self, section: &str) {
        self.stage.tab = 0;
        self.stage.overview = false;
        let l = &mut self.stage.settings.layout;
        l.dock = true; l.tools = true; l.options = true; l.status = true;
        if section == "dock_spacing" { l.groups[2] = true; l.collapsed[2] = false; l.group_tab[2] = 0; self.stage.tour_scroll = true; }
    }

    fn menu_group(&mut self, ui: &mut egui::Ui, groups: &[&str]) {
        let pro = self.stage.settings.pro;
        let mut action = None;
        for (i, g) in groups.iter().enumerate() {
            if i > 0 { ui.separator(); }
            for c in commands::COMMANDS.iter().filter(|c| c.group == *g && commands::available(c, pro)) {
                let mut b = egui::Button::new(commands::plain(c.key));
                if !c.shortcut.is_empty() { b = b.shortcut_text(c.shortcut); }
                if ui.add_enabled(self.command_enabled(c.id), b).clicked() { action = Some(c.id); ui.close(); }
            }
        }
        if let Some(a) = action { self.dispatch(a); }
    }

    fn bar_icon(&mut self, ui: &mut egui::Ui, id: &'static str) -> egui::Response {
        let c = commands::command(id);
        let title = commands::plain(c.key);
        let r = ui.add(egui::Button::new(egui::RichText::new(c.icon).size(16.0)).min_size(Vec2::splat(28.0)));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
        r.on_hover_text(format!("{} · {}",title,self.shortcut(c)))
    }

    fn agent_rail_button(&mut self, ui: &mut egui::Ui) {
        if self.bar_icon(ui, "toggle_agent").clicked() {
            self.dispatch("toggle_agent");
        }
    }

    fn agent_side(&mut self, ui: &mut egui::Ui) {
        if !self.agent.open {
            return;
        }
        let back = self.backdrop();
        let r = egui::Panel::left("agent")
            .default_size(agent_start_width())
            .size_range(agent_panel::AGENT_MIN..=agent_panel::AGENT_MAX)
            .resizable(true)
            .frame(egui::Frame::new().fill(back))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                self.agent_panel_ui(ui)
            });
        self.stage.sections.insert("agent", r.response.rect);
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            brand::mini_logo(ui, 18.0).on_hover_text(text::BRAND());
            if ui.available_width()>950.{ui.strong(text::BRAND());}
            ui.separator();
            ui.menu_button(text::PROJECT(), |ui| self.menu_group(ui, &["project"]));
            ui.menu_button(text::EDIT(), |ui| self.menu_group(ui, &["edit"]));
            ui.menu_button(text::GLYPH_MENU(), |ui| self.menu_group(ui, &["glyph", "spacing", "draw"]));
            ui.menu_button(text::VIEW(), |ui| {
                self.menu_group(ui, &["view"]);
                ui.separator();
                if ui.button(if self.dark { text::LIGHT() } else { text::DARK() }).clicked() {
                    self.dark = !self.dark; self.stage.settings.dark = Some(self.dark); Self::theme(ui.ctx(), self.dark); self.persist_settings(); ui.close();
                }
                ui.menu_button(text::LANGUAGE(), |ui| {
                    if ui.selectable_label(!text::english(), "Indonesia").clicked() { self.set_language(false); ui.close(); }
                    if ui.selectable_label(text::english(), "English").clicked() { self.set_language(true); ui.close(); }
                });
            });
            ui.menu_button(text::WINDOW_MENU(), |ui| {
                let titles = group_titles();
                {
                    let l = &mut self.stage.settings.layout;
                    ui.checkbox(&mut l.tools, text::TOOLBAR());
                    ui.checkbox(&mut l.options, text::OPTIONS_BAR());
                    ui.checkbox(&mut l.dock, text::DOCK());
                    ui.checkbox(&mut l.status, text::STATUS_BAR());
                    ui.checkbox(&mut l.rulers, text::RULERS());
                    ui.checkbox(&mut l.preview_strip, text::get("PREVIEW_PANEL"));
                    ui.checkbox(&mut self.check.panel_visible, if text::english() { "Check / Clean up / Style" } else { "Periksa / Rapikan / Gaya" });
                    ui.checkbox(&mut self.ai.activity_panel_open, text::get("AI_ACTIVITY"));
                    ui.checkbox(&mut self.export.dialog_open, text::get("EXPORT_FONT"));
                    ui.separator();
                    for (i, t) in titles.iter().enumerate() { ui.checkbox(&mut l.groups[i], t.as_str()); }
                }
                ui.separator();
                self.menu_group(ui, &["window"]);
            });
            ui.menu_button(text::HELP(), |ui| self.menu_group(ui, &["help"]));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let help=ui.menu_button(egui::RichText::new(ico::QUESTION).size(18.),|ui|{self.menu_group(ui,&["help"]);});help.response.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,true,text::HELP()));help.response.on_hover_text(format!("{} · F1",text::HELP()));
                if self.bar_icon(ui,"settings").clicked(){self.dispatch("settings");}
                if self.bar_icon(ui,"commands").clicked(){self.dispatch("commands");}
                self.save_status_icon(ui);
                ui.separator();
                let pro = ui.selectable_label(self.stage.settings.pro, text::PRO());
                let easy = ui.selectable_label(!self.stage.settings.pro, text::EASY());
                if pro.clicked() { self.set_mode(true); }
                if easy.clicked() { self.set_mode(false); }
                self.stage.sections.insert("mode", pro.rect.union(easy.rect));
                ui.separator();
                if self.command_ui(ui,"info",true,self.stage.tab==1,true).clicked() { self.dispatch("info"); }
                if self.command_ui(ui,"spacing_workspace",true,self.stage.tab==2,true).clicked() { self.dispatch("spacing_workspace"); }
                if self.command_ui(ui,"draw_workspace",true,self.stage.tab==0,true).clicked() { self.stage.tab = 0; }
            });
        });
    }

    fn options_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            match self.tool {
                Tool::Select => {
                    ui.label(format!("{}: {}", text::SELECTED_LABEL(), usize::from(self.selection.is_some())));
                    for id in ["smooth", "corner", "straighten"] {
                        let enabled = self.command_enabled(id);
                        if self.command_ui(ui, id, enabled, false, true).clicked() { self.dispatch(id); }
                    }
                }
                Tool::Pen => {
                    let enabled = self.command_enabled("close");
                    if self.command_ui(ui, "close", enabled, false, true).clicked() { self.dispatch("close"); }
                }
                Tool::Rectangle | Tool::Ellipse => {
                    ui.label(text::HELP_SHAPE());
                    ui.checkbox(&mut self.snap.grid, text::GRID());
                }
                Tool::Add => { ui.label(commands::plain(commands::command("insert").key)); }
                Tool::Hand => { ui.label(commands::plain(commands::command("hand").key)); }
                Tool::Zoom => { ui.label(commands::plain(commands::command("zoom_tool").key)); }
                Tool::ZoomOut => { ui.label(commands::plain(commands::command("zoom_small_tool").key)); }
                Tool::Measure => {
                    if let Some((a, b)) = self.stage.measure_line {
                        let dist = a.distance(b);
                        let angle = (b.y - a.y).atan2(b.x - a.x).to_degrees();
                        let spans = font_editor_core::measure_spans(&self.glyph, a, b);
                        let thick = if spans.is_empty() { "-".to_string() } else { spans.iter().map(|s| format!("{:.0}", s.thickness)).collect::<Vec<_>>().join(" / ") };
                        ui.label(format!("{}: {:.0}  ·  {}: {:.0}°  ·  {}: {}", text::get("MEASURE_DISTANCE"), dist, text::get("MEASURE_ANGLE"), angle, text::get("MEASURE_THICKNESS"), thick));
                    } else {
                        ui.label(commands::plain(commands::command("measure").key));
                    }
                }
                Tool::Eraser => {
                    let lbl = if text::english() { "Brush width" } else { "Lebar kuas" };
                    ui.label(lbl);
                    ui.add(egui::Slider::new(&mut self.check.eraser_width, 4.0..=200.0).suffix(" u"));
                }
                Tool::Pencil => {
                    let lbl = if text::english() { "Smoothness" } else { "Kehalusan" };
                    ui.label(lbl);
                    ui.add(egui::Slider::new(&mut self.style.pencil_smoothness, 1.0..=20.0));
                }
                Tool::StemBrush => {
                    let en = text::english();
                    ui.label(if en { "Thickness" } else { "Tebal" });
                    ui.add(egui::Slider::new(&mut self.style.brush_width, 4.0..=200.0).suffix(" u"));
                    let take_lbl = if en { "From Measure" } else { "Ambil dari Ukur" };
                    if ui.add_enabled(self.style.last_measure_width.is_some(), egui::Button::new(take_lbl)).clicked() {
                        if let Some(w) = self.style.last_measure_width {
                            self.style.brush_width = w.clamp(4.0, 200.0);
                        }
                    }
                    ui.selectable_value(&mut self.style.brush_round, true, if en { "Round" } else { "Bulat" });
                    ui.selectable_value(&mut self.style.brush_round, false, if en { "Flat" } else { "Datar" });
                }
                Tool::Knife => { ui.label(commands::plain(commands::command("knife").key)); }
                Tool::Ruler => { ui.label(commands::plain(commands::command("ruler").key)); }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.bar_icon(ui, "fit").clicked() { self.dispatch("fit"); }
                if self.bar_icon(ui, "zoom_in").clicked() { self.dispatch("zoom_in"); }
                ui.menu_button(format!("{:.0}% {}",self.scale*100.,ico::CARET_DOWN),|ui|{for n in[25,50,100,200,400,800]{if ui.button(format!("{n}%")).clicked(){self.zoom_to(n as f32/100.,self.canvas_rect.center(),self.canvas_rect);ui.close();}}if ui.button(text::FIT()).clicked(){self.fit=true;ui.close();}if ui.button(text::get("ACTUAL_SIZE")).clicked(){self.dispatch("actual_size");ui.close();}});
                if self.bar_icon(ui, "zoom_out").clicked() { self.dispatch("zoom_out"); }
                ui.separator();
                if self.stage.tab == 0 {
                    if self.command_ui(ui, "toggle_mirror", true, self.stage.live_mirror, true).clicked() { self.dispatch("toggle_mirror"); }
                }
                if self.command_ui(ui, "toggle_overshoot", true, self.stage.overshoot_visible, true).clicked() { self.dispatch("toggle_overshoot"); }
                if self.command_ui(ui, "toggle_check_markers", true, self.check.markers_visible, true).clicked() { self.dispatch("toggle_check_markers"); }
                if self.stage.settings.pro {
                    let has_ref = self.active_stem_ref().is_some();
                    let r = self.command_ui(ui, "toggle_thickness", has_ref, self.check.thickness_map, true);
                    if !has_ref {
                        let _ = r.on_disabled_hover_text(if text::english() { "Missing reference glyph n or H" } else { "Glyph acuan n atau H belum terisi" });
                    } else if r.clicked() {
                        self.dispatch("toggle_thickness");
                    }
                }
                self.view_toggle(ui,"GUIDE_ICON",ico::TEXT_AA,true);
                self.view_toggle(ui,"FILL_ICON",ico::SQUARE_HALF,false);
            });
        });
    }

    fn tool_bar(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 4.0;
        let pro = self.stage.settings.pro;
        let tools = [("select", Tool::Select), ("pen", Tool::Pen), ("pencil", Tool::Pencil), ("stem_brush", Tool::StemBrush), ("rectangle", Tool::Rectangle), ("ellipse", Tool::Ellipse), ("insert", Tool::Add), ("-", Tool::Select), ("measure", Tool::Measure), ("shape_eraser", Tool::Eraser), ("knife", Tool::Knife), ("ruler", Tool::Ruler), ("hand", Tool::Hand), ("zoom_tool", Tool::Zoom), ("zoom_small_tool",Tool::ZoomOut)];
        for (id, tool) in tools {
            if id == "-" { ui.separator(); continue; }
            if !commands::available(commands::command(id), pro) { continue; }
            if self.command_ui(ui, id, true, self.tool == tool, true).clicked() { self.dispatch(id); }
        }
    }

    fn snap_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| { ui.checkbox(&mut self.snap.grid, text::GRID()); ui.checkbox(&mut self.snap.metrics, text::METRICS()); ui.checkbox(&mut self.snap.guides, text::GUIDES()); });
        ui.horizontal(|ui| { ui.label(text::STEP()); ui.add(egui::DragValue::new(&mut self.snap.step).range(1.0..=200.0)); });
        ui.horizontal(|ui| { ui.label(text::GUIDE_X()); ui.add(egui::DragValue::new(&mut self.snap.guide_x).range(-10000.0..=10000.0)); });
        ui.horizontal(|ui| { ui.label(text::GUIDE_Y()); ui.add(egui::DragValue::new(&mut self.snap.guide_y).range(-10000.0..=10000.0)); });
        ui.small(format!("{} {:.2} ms · {} {:.2} ms", text::FRAME(), self.samples.last().map_or(0.0, |s| s.0), text::MAX(), self.max_cpu_ms));
        if self.panel_icon_button(ui, "reset_time", text::RESET_TIME(), true, "").clicked() { self.samples.clear(); self.max_cpu_ms = 0.0; self.max_paint_ms = 0.0; }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().interact_size.y = 20.0;
        ui.spacing_mut().button_padding.y = 1.0;
        ui.horizontal_centered(|ui| {
            if self.stage.tab == 0 {
                let chars = self.category_chars();
                let current = self.document.char_of(&self.active_name);
                let index = current.and_then(|c| chars.iter().position(|x| *x == c));
                let small = |icon: &str| egui::Button::new(egui::RichText::new(icon).size(12.0)).min_size(Vec2::new(22.0, 20.0));
                if ui.add(small(ico::CARET_LEFT)).on_hover_text(text::PREVIOUS()).clicked() { self.navigate(-1); }
                ui.monospace(format!("{}/{}", index.map_or("-".to_string(), |i| (i + 1).to_string()), chars.len()));
                if ui.add(small(ico::CARET_RIGHT)).on_hover_text(text::NEXT()).clicked() { self.navigate(1); }
                ui.separator();
            }
            let (errs, warns) = self.check_all_counts();
            let status_txt = format!("{} {errs}  {} {warns}", ico::PROHIBIT, ico::WARNING);
            let tip = if text::english() { "Open Check panel (All glyphs)" } else { "Buka panel Periksa (Semua glyph)" };
            let a11y = if text::english() {
                format!("Check issues: {errs} errors, {warns} warnings")
            } else {
                format!("Masalah periksa: {errs} galat, {warns} peringatan")
            };
            let resp = ui.add(egui::Button::new(egui::RichText::new(status_txt).size(11.5)).frame(false).min_size(Vec2::new(0.0, 18.0)));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, a11y.clone()));
            if resp.on_hover_text(tip).clicked() {
                self.stage.tab = 0;
                self.stage.settings.layout.dock = true;
                self.check.panel_visible = true;
                self.check.dock_tab = 0;
                self.check.scope = 2;
                self.run_check_now();
            }
            ui.separator();
            // One message slot: the last result or error, otherwise the active tool hint.
            let message = if !self.status.is_empty() {
                Some(if self.file_error { format!("{}: {}", text::ERROR(), self.status) } else { self.status.clone() })
            } else if self.stage.tab == 0 {
                Some(self.status_tool_hint().to_string())
            } else { None };
            if let Some(message) = message {
                if ui.add(egui::Label::new(egui::RichText::new(message).size(12.0)).sense(egui::Sense::click())).clicked() { self.clear_status(); }
            }
            if self.export.busy {
                ui.separator();
                ui.add(egui::ProgressBar::new(self.export.progress).desired_width(90.0).text(text::get("EXPORT_RUNNING")));
                if ui.small_button(text::CANCEL()).clicked() {
                    self.export.cancel_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            } else if self.status == text::get("EXPORT_DONE") {
                if let Some(dir) = self.export.last_export_dir.clone() {
                    if ui.small_button(text::get("OPEN_FOLDER")).clicked() {
                        super::export_ui::open_in_shell(&dir);
                    }
                }
            } else if self.import_ui.font.show_excluded_banner && !self.import_ui.font.last_not_included.is_empty() {
                if ui.small_button(text::get("SHOW_NOT_INCLUDED")).clicked() {
                    self.import_ui.font.show_not_included_popup = true;
                }
            }
            if let Some(ver) = self.update.banner_version.clone() {
                ui.separator();
                let msg = text::get("UPDATE_AVAILABLE_TITLE").replace("{ver}", &ver);
                ui.label(egui::RichText::new(msg).size(12.0));
                if ui.small_button(text::get("UPDATE_STATUS_VIEW")).clicked() {
                    self.stage.preferences_open = true;
                    self.stage.preferences_section = 6;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.monospace(if self.stage.settings.pro { text::PRO() } else { text::EASY() });
                if self.stage.tab == 0 {
                    ui.separator();
                    ui.monospace(format!("{:>4.0}%", self.scale * 100.0));
                    ui.separator();
                    if self.stage.settings.preferences.coordinates{ui.monospace(match self.stage.cursor { Some((x, y)) => format!("{x:>6.0}, {y:>6.0}"), None => format!("{:>6}  {:>6}", "", "") });}
                }
            });
        });
    }

    fn tab_strip(&mut self, ui: &mut egui::Ui) {
        let mut open = None;
        let mut close = None;
        let mut to_overview = false;
        egui::ScrollArea::horizontal().id_salt("doc-tabs").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.selectable_label(self.stage.overview, text::OVERVIEW()).clicked() { to_overview = true; }
                for name in self.stage.tabs.clone() {
                    let active = !self.stage.overview && name == self.active_name;
                    let dirty = if active { self.glyph != self.saved } else { self.buffers.get(&name).is_some_and(|b| b.glyph != b.saved) };
                    let label = if dirty { format!("{name} •") } else { name.clone() };
                    let tip = self.document.char_of(&name).map_or(name.clone(), |c| format!("{c}  ·  U+{:04X}", c as u32));
                    ui.add_space(4.0);
                    if ui.selectable_label(active, label).on_hover_text(tip).clicked() { open = Some(name.clone()); }
                    if preferences::close_button(ui).clicked() { close = Some(name); }
                }
            });
        });
        if to_overview { self.stage.overview = true; self.stage.tab = 0; }
        if let Some(n) = open { self.open_glyph(n); }
        if let Some(n) = close { self.close_tab(&n); }
    }

    fn ruler_step(&self) -> f64 {
        [10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0].into_iter().find(|s| s * self.scale as f64 >= 50.0).unwrap_or(10000.0)
    }

    fn draw_rulers(&self, ui: &egui::Ui, top: Rect, left: Rect, corner: Rect) {
        let canvas = self.canvas_rect;
        if canvas.width() < 10.0 { return; }
        let fill = if self.dark { Color32::from_rgb(36, 38, 43) } else { Color32::from_rgb(233, 235, 238) };
        let line = ui.visuals().widgets.noninteractive.bg_stroke.color;
        let text_color = ui.visuals().weak_text_color();
        let accent = Color32::from_rgb(40, 103, 160);
        let accent_text = if self.dark { Color32::from_rgb(120, 175, 230) } else { accent };
        let font = egui::FontId::proportional(12.0);
        for r in [top, left, corner] { ui.painter().rect_filled(r, 0.0, fill); }
        ui.painter().rect_stroke(corner, 0.0, Stroke::new(1.0, line), egui::StrokeKind::Inside);
        let step = self.ruler_step();
        let x0 = self.font(Pos2::new(canvas.left(), canvas.center().y), canvas).x;
        let x1 = self.font(Pos2::new(canvas.right(), canvas.center().y), canvas).x;
        let tp = ui.painter_at(top);
        tp.line_segment([Pos2::new(top.left(), top.bottom() - 0.5), Pos2::new(top.right(), top.bottom() - 0.5)], Stroke::new(1.0, line));
        let mut k = (x0 / step).floor() as i64;
        while (k as f64) * step <= x1 + step {
            let v = k as f64 * step;
            let sx = self.screen((v, 0.0).into(), canvas).x;
            tp.line_segment([Pos2::new(sx, top.bottom() - 7.0), Pos2::new(sx, top.bottom())], Stroke::new(1.0, text_color));
            tp.text(Pos2::new(sx + 3.0, top.top() + 1.0), egui::Align2::LEFT_TOP, format!("{v:.0}"), font.clone(), text_color);
            k += 1;
        }
        let y_top = self.font(Pos2::new(canvas.center().x, canvas.top()), canvas).y;
        let y_bottom = self.font(Pos2::new(canvas.center().x, canvas.bottom()), canvas).y;
        let lp = ui.painter_at(left);
        lp.line_segment([Pos2::new(left.right() - 0.5, left.top()), Pos2::new(left.right() - 0.5, left.bottom())], Stroke::new(1.0, line));
        let mut k = (y_bottom / step).floor() as i64;
        while (k as f64) * step <= y_top + step {
            let v = k as f64 * step;
            let sy = self.screen((0.0, v).into(), canvas).y;
            lp.line_segment([Pos2::new(left.right() - 7.0, sy), Pos2::new(left.right(), sy)], Stroke::new(1.0, text_color));
            lp.text(Pos2::new(left.right() - 9.0, sy - 1.0), egui::Align2::RIGHT_BOTTOM, format!("{v:.0}"), font.clone(), text_color);
            k += 1;
        }
        if let Some((x, y)) = self.stage.cursor {
            let p = self.screen((x, y).into(), canvas);
            tp.line_segment([Pos2::new(p.x, top.top()), Pos2::new(p.x, top.bottom())], Stroke::new(1.5, accent_text));
            lp.line_segment([Pos2::new(left.left(), p.y), Pos2::new(left.right(), p.y)], Stroke::new(1.5, accent_text));
        }
    }

    fn draw_area(&mut self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let area = ui.available_rect_before_wrap();
        let rulers = self.stage.settings.layout.rulers;
        let (top_h, left_w) = if rulers { (RULER_TOP, RULER_LEFT) } else { (0.0, 0.0) };
        let canvas_r = Rect::from_min_max(Pos2::new(area.left() + left_w, area.top() + top_h), area.max);
        let top = Rect::from_min_max(Pos2::new(canvas_r.left(), area.top()), Pos2::new(area.right(), canvas_r.top()));
        let left = Rect::from_min_max(Pos2::new(area.left(), canvas_r.top()), Pos2::new(canvas_r.left(), area.bottom()));
        let corner = Rect::from_min_max(area.min, canvas_r.min);
        ui.painter().rect_filled(canvas_r, 0.0, if self.dark { Color32::from_rgb(39, 41, 45) } else { Color32::from_rgb(252, 252, 253) });
        ui.scope_builder(egui::UiBuilder::new().max_rect(canvas_r), |ui| self.canvas(ui, frame));
        if rulers { self.draw_rulers(ui, top, left, corner); }
        self.stage.sections.insert("canvas", canvas_r);
        ui.allocate_rect(area, Sense::hover());
    }

    fn dock_content(&mut self, ui: &mut egui::Ui) {
        if self.stage.tab == 1 {
            self.card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.strong(text::METRICS_SUMMARY());
                ui.add_space(4.0);
                let i = &self.stage.info;
                egui::Grid::new("metrics-summary").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                    for (label, v) in [text::ASCENDER(), text::CAPHEIGHT(), text::XHEIGHT(), text::DESCENDER()].into_iter().zip(i.metrics) { ui.label(label); ui.monospace(format!("{v:.0}")); ui.end_row(); }
                    ui.label(text::UPM()); ui.monospace(i.upm.to_string()); ui.end_row();
                });
            });
            return;
        }
        let pro = self.stage.settings.pro;
        self.check_panel_card(ui);
        let titles = group_titles();
        let _ = titles;
        for g in 0..3 {
            if !self.stage.settings.layout.groups[g] { continue; }
            // Reserve the same tab footprint in Easy and Pro; hidden tabs have no interaction.
            let mut labels = group_tabs(g, true);
            let easy_tabs = group_tabs(g, false).len();
            let selected = g == 0 && self.stage.overview;
            if selected { labels[0] = text::SELECTED_GLYPH(); }
            let r = self.card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let collapsed = self.stage.settings.layout.collapsed[g];
                ui.horizontal_wrapped(|ui| {
                    let caret = ui.add(egui::Button::new(egui::RichText::new(if collapsed { ico::CARET_RIGHT } else { ico::CARET_DOWN }).size(12.0)).frame(false).min_size(Vec2::splat(24.0)));
                    if caret.clicked() { self.stage.settings.layout.collapsed[g] = !collapsed; }
                    let current = self.stage.settings.layout.group_tab[g].min(if pro { labels.len() - 1 } else { easy_tabs - 1 });
                    for (i, label) in labels.iter().enumerate() {
                        if ui.add_visible(pro || i < easy_tabs, egui::Button::selectable(!collapsed && current == i, *label)).clicked() { self.stage.settings.layout.group_tab[g] = i; self.stage.settings.layout.collapsed[g] = false; }
                    }
                });
                if !self.stage.settings.layout.collapsed[g] {
                    ui.separator();
                    let current = self.stage.settings.layout.group_tab[g].min(if pro { labels.len() - 1 } else { easy_tabs - 1 });
                    match (g, current) {
                        (0, 0) if selected => self.selected_glyph_ui(ui),
                        (0, 0) => self.glyph_map_ui(ui, false),
                        (0, _) => self.reference_ui(ui),
                        (1, 0) => self.outline_ui(ui),
                        (1, 1) => self.components_ui(ui),
                        (1, _) => self.snap_ui(ui),
                        (_, 0) => self.spacing_ui(ui),
                        (_, 1) => self.transform_ui(ui),
                        _ => self.point_ui(ui),
                    }
                }
            });
            if g == 2 {
                if std::mem::take(&mut self.stage.tour_scroll) { r.response.scroll_to_me(None); }
                self.stage.sections.insert("dock_spacing", r.response.rect);
            }
            ui.add_space(8.0);
        }
    }

    /// Dock content while the overview is open: facts about the selected card.
    fn selected_glyph_ui(&mut self, ui: &mut egui::Ui) {
        let name = self.active_name.clone();
        ui.strong(&name);
        egui::Grid::new("selected-glyph").num_columns(2).show(ui, |ui| {
            ui.label(text::UNICODE());
            ui.monospace(self.document.char_of(&name).map_or_else(|| "-".to_string(), |c| format!("U+{:04X}", c as u32)));
            ui.end_row();
            ui.label(text::WIDTH());
            ui.monospace(format!("{:.0}", self.glyph.width));
            ui.end_row();
            ui.label(text::CONTOUR_COUNT());
            ui.monospace(self.glyph.contours.len().to_string());
            ui.end_row();
        });
        if self.panel_icon_button(ui, "open_glyph", text::OPEN_GLYPH(), true, "").clicked() { self.open_glyph(name); }
    }

    pub fn shell(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.stage.sections.clear();
        self.stage.settings.layout.normalize();
        let before = self.stage.settings.layout.clone();
        let layout = before.clone();
        let draw = self.stage.tab == 0;
        let back = self.backdrop();
        egui::Panel::top("menu").exact_size(36.0).frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 4)).fill(back)).show(ui, |ui| self.menu_bar(ui));
        if layout.options && draw {
            egui::Panel::top("options").exact_size(32.0).frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 2)).fill(back)).show(ui, |ui| self.options_bar(ui));
        }
        if layout.status {
            egui::Panel::bottom("status").exact_size(24.0).frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 0)).fill(back)).show(ui, |ui| self.status_bar(ui));
        }
        // Outside the drawing tab there is no tools rail, so the Agent button gets its own.
        if !draw {
            if layout.tools {
                egui::Panel::left("agent-rail").exact_size(40.0).resizable(false).show_separator_line(false).frame(egui::Frame::new().inner_margin(egui::Margin::same(4)).fill(back)).show(ui, |ui| self.agent_rail_button(ui));
            }
            self.agent_side(ui);
        }
        if self.stage.tab == 2 {
            self.spacing_workspace_ui(ui);
            if self.stage.settings.layout != before && !self.stage.tour_active { self.persist_settings(); }
            return;
        }
        if layout.preview_strip && draw && !self.stage.overview {
            egui::Panel::bottom("preview-strip").exact_size(120.0).frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 4)).fill(back)).show(ui, |ui| {
                self.card(ui).show(ui, |ui| {
                    ui.set_min_size(Vec2::new(ui.available_width(), 96.0));
                    self.draw_preview_strip(ui);
                });
            });
        }
        if layout.tools && draw {
            let r = egui::Panel::left("tools").exact_size(40.0).resizable(false).show_separator_line(false).frame(egui::Frame::new().inner_margin(egui::Margin::same(4)).fill(back)).show(ui, |ui| {
                self.agent_rail_button(ui);
                ui.separator();
                self.tool_bar(ui)
            });
            self.stage.sections.insert("toolbar", r.response.rect);
        }
        if draw {
            self.agent_side(ui);
        }
        if layout.dock {
            let pointer_down = ui.ctx().input(|i| i.pointer.any_down());
            let r = egui::Panel::right(("dock", self.stage.dock_gen)).default_size(self.stage.settings.layout.dock_width).size_range(DOCK_MIN..=DOCK_MAX).resizable(true).show_separator_line(false).frame(egui::Frame::new().inner_margin(egui::Margin::same(8)).fill(back)).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("dock-scroll").auto_shrink([false, false]).show(ui, |ui| self.dock_content(ui));
            });
            let w = r.response.rect.width();
            if !pointer_down && (DOCK_MIN..=DOCK_MAX).contains(&w) && (w - self.stage.settings.layout.dock_width).abs() > 0.5 { self.stage.settings.layout.dock_width = w; }
        }
        egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin::same(8)).fill(back)).show(ui, |ui| {
            let whole = ui.available_rect_before_wrap();
            if !draw {
                let w = 640.0f32.min(whole.width());
                let rect = Rect::from_min_max(Pos2::new(whole.center().x - w / 2.0, whole.top()), Pos2::new(whole.center().x + w / 2.0, whole.bottom()));
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| { self.card(ui).show(ui, |ui| { ui.set_width(ui.available_width()); self.info_ui(ui); }); });
                self.stage.sections.insert("workspace", whole);
                self.stage.sections.insert("canvas", whole);
                return;
            }
            self.tab_strip(ui);
            ui.add_space(4.0);
            let strip = Rect::from_min_max(whole.min, Pos2::new(whole.right(), ui.cursor().top()));
            if self.stage.overview {
                let area = ui.available_rect_before_wrap();
                self.card(ui).show(ui, |ui| { ui.set_min_size(Vec2::new(area.width() - 18.0, (area.height() - 18.0).max(40.0))); self.glyph_map_ui(ui, true); });
                self.stage.sections.insert("canvas", area);
            } else {
                self.draw_area(ui, frame);
            }
            self.stage.sections.insert("workspace", strip.union(ui.min_rect()).intersect(whole));
        });
        if self.stage.settings.layout != before && !self.stage.tour_active { self.persist_settings(); }
    }

    pub(crate) fn status_tool_hint(&self) -> &'static str {
        match self.tool {
            Tool::Select => text::HELP_SELECT(),
            Tool::Pen => text::HELP_PEN(),
            Tool::Rectangle | Tool::Ellipse => text::HELP_SHAPE(),
            Tool::Add => text::HELP_ADD(),
            Tool::Hand => text::HELP_HAND(),
            Tool::Zoom => text::HELP_ZOOM(),
            Tool::ZoomOut => text::get("HELP_ZOOM_SMALL"),
            Tool::Measure => text::get("HELP_MEASURE"),
            Tool::Eraser => text::get("SHAPE_ERASER"),
            Tool::Pencil => text::get("HELP_PENCIL"),
            Tool::StemBrush => text::get("HELP_STEM_BRUSH"),
            Tool::Knife => text::get("HELP_KNIFE"),
            Tool::Ruler => text::get("HELP_RULER"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn push_tab_limits_and_closes_oldest_inactive() {
        let mut tabs: Vec<String> = Vec::new();
        for i in 0..12 { push_tab(&mut tabs, &format!("g{i}"), MAX_TABS); }
        assert_eq!(tabs.len(), 12);
        push_tab(&mut tabs, "g12", MAX_TABS);
        assert_eq!(tabs.len(), 12);
        assert!(!tabs.contains(&"g0".to_string()) && tabs.contains(&"g12".to_string()) && tabs.contains(&"g1".to_string()));
        push_tab(&mut tabs, "g5", MAX_TABS);
        assert_eq!(tabs.len(), 12);
        let mut single = vec!["x".to_string()];
        push_tab(&mut single, "x", 0);
        assert_eq!(single, vec!["x".to_string()]);
    }
    #[test]
    fn layout_defaults_serde_clamp_and_reset() {
        let d = Layout::default();
        assert!(d.dock && d.tools && d.options && d.status && d.rulers && d.groups == [true; 3] && d.collapsed == [false; 3] && d.dock_width == 280.0);
        let json = serde_json::to_string(&Layout { dock: false, dock_width: 333.0, collapsed: [false, true, false], ..Layout::default() }).unwrap();
        let back: Layout = serde_json::from_str(&json).unwrap();
        assert!(!back.dock && back.dock_width == 333.0 && back.collapsed[1]);
        let partial: Layout = serde_json::from_str("{\"dock\":false}").unwrap();
        assert!(!partial.dock && partial.tools && partial.dock_width == 280.0);
        let mut wide = Layout { dock_width: 9000.0, group_tab: [9, 1, 0], ..Layout::default() };
        wide.normalize();
        assert_eq!(wide.dock_width, DOCK_MAX);
        assert_eq!(wide.group_tab, [2, 1, 0]);
        let mut narrow = Layout { dock_width: 10.0, ..Layout::default() };
        narrow.normalize();
        assert_eq!(narrow.dock_width, DOCK_MIN);
        let mut nan = Layout { dock_width: f32::NAN, ..Layout::default() };
        nan.normalize();
        assert_eq!(nan.dock_width, DOCK_DEFAULT);
    }
    #[test]
    fn window_toggles_dock_and_reset_restore_defaults() {
        let mut app = EditorApp::default();
        app.stage.settings.layout.dock_width = 350.0;
        app.stage.settings.layout.collapsed[1] = true;
        app.stage.settings.layout.rulers = false;
        app.toggle_dock();
        assert!(!app.stage.settings.layout.dock);
        app.dispatch("toggle_dock");
        assert!(app.stage.settings.layout.dock);
        let generation = app.stage.dock_gen;
        app.dispatch("reset_layout");
        assert_eq!(app.stage.settings.layout, Layout::default());
        assert_eq!(app.stage.dock_gen, generation + 1);
    }
    #[test]
    fn tabs_open_close_limit_and_persist_across_reopen() {
        let mut app = EditorApp::default();
        app.path = "ZZTest-layout.ufo".into();
        app.restore_tabs(true);
        for n in ["B", "C", "D"] { app.open_glyph(n.into()); }
        assert_eq!(app.stage.tabs.len(), 2 + 2);
        app.close_tab("C");
        assert!(!app.stage.tabs.contains(&"C".to_string()));
        for n in ["E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q"] { app.open_glyph(n.into()); }
        assert_eq!(app.stage.tabs.len(), MAX_TABS);
        assert_eq!(app.active_name, "Q");
        assert!(app.stage.tabs.contains(&"Q".to_string()));
        let saved = app.stage.settings.clone();
        let json = serde_json::to_vec(&saved).unwrap();
        let mut again = EditorApp::default();
        again.path = "ZZTest-layout.ufo".into();
        again.stage.settings = serde_json::from_slice(&json).unwrap();
        again.restore_tabs(false);
        assert_eq!(again.stage.tabs, app.stage.tabs);
        assert_eq!(again.active_name, "Q");
        assert!(!again.stage.overview);
    }
    #[test]
    fn closing_last_tab_shows_overview_and_overview_is_restored() {
        let mut app = EditorApp::default();
        app.path = "ZZTest-overview.ufo".into();
        app.restore_tabs(true);
        let only = app.active_name.clone();
        app.close_tab(&only);
        assert!(app.stage.overview && app.stage.tabs.is_empty());
        app.sync_tabs();
        assert_eq!(app.stage.settings.active_tabs.get("ZZTest-overview.ufo").map(String::as_str), Some(""));
        let mut again = EditorApp::default();
        again.path = "ZZTest-overview.ufo".into();
        again.stage.settings = app.stage.settings.clone();
        again.restore_tabs(false);
        assert!(again.stage.overview);
    }
    #[test]
    fn hand_and_zoom_tools_are_real_commands() {
        let mut app = EditorApp::default();
        app.dispatch("hand");
        assert_eq!(app.tool_name(), "hand");
        app.dispatch("zoom_tool");
        assert_eq!(app.tool_name(), "zoom");
        assert!(commands::COMMANDS.iter().any(|c| c.id == "toggle_dock" && c.group == "window"));
    }
    #[test]
    fn tool_status_hints_follow_ui_language() {
        let mut app = EditorApp::default();
        let tools = [
            (Tool::Pen, "HELP_PEN"),
            (Tool::Pencil, "HELP_PENCIL"),
            (Tool::StemBrush, "HELP_STEM_BRUSH"),
            (Tool::Knife, "HELP_KNIFE"),
            (Tool::Ruler, "HELP_RULER"),
            (Tool::Eraser, "SHAPE_ERASER"),
        ];
        text::set_english(false);
        for (tool, key) in tools {
            app.tool = tool;
            let hint = app.status_tool_hint();
            assert_eq!(hint, text::in_language(key, false), "ID hint mismatch for {key}");
            assert_ne!(hint, text::in_language(key, true), "ID hint should differ from EN for {key}");
        }
        text::set_english(true);
        for (tool, key) in tools {
            app.tool = tool;
            let hint = app.status_tool_hint();
            assert_eq!(hint, text::in_language(key, true), "EN hint mismatch for {key}");
            assert_ne!(hint, text::in_language(key, false), "EN hint should differ from ID for {key}");
        }
        text::set_english(false);
        app.notify(text::READY());
        assert_eq!(app.status, text::in_language("READY", false));
        app.set_language(true);
        assert_eq!(app.status, text::in_language("READY", true));
        app.set_language(false);
        assert_eq!(app.status, text::in_language("READY", false));
    }
}

/// The Agent panel width at start. Test builds can ask for another one for screenshots.
fn agent_start_width() -> f32 {
    #[cfg(any(debug_assertions, feature = "qa"))]
    {
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|a| a == "--zztest-data")
            && let Some(width) = args.windows(2).find(|a| a[0] == "--zztest-agent-width").and_then(|a| a[1].parse().ok())
        {
            return width;
        }
    }
    agent_panel::AGENT_DEFAULT
}
