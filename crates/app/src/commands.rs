use super::*;
pub struct Command{pub id:&'static str,pub key:&'static str,pub shortcut:&'static str,pub pro:bool,pub stage:u8,pub group:&'static str,pub icon:&'static str,pub help:&'static str,pub ai:bool}
use egui_phosphor::regular as ico;
macro_rules! c{($id:literal,$key:literal,$shortcut:literal,$pro:expr,$group:literal,$icon:expr,$help:literal,$ai:expr)=>{Command{id:$id,key:$key,shortcut:$shortcut,pro:$pro,stage:2,group:$group,icon:$icon,help:$help,ai:$ai}};}
pub static COMMANDS:&[Command]=&[
 c!("smooth","SMOOTH","",false,"edit",ico::PENCIL_SIMPLE,"SMOOTH",true),
 c!("corner","CORNER","",false,"edit",ico::PENCIL_SIMPLE,"CORNER",true),
 c!("straighten","STRAIGHTEN","",false,"edit",ico::PENCIL_SIMPLE,"STRAIGHTEN",true),
 c!("delete_point","DELETE","Delete",false,"edit",ico::PENCIL_SIMPLE,"DELETE",true),
 c!("clear","CLEAR","",false,"edit",ico::PENCIL_SIMPLE,"CLEAR",false),
 c!("close","CLOSE","",false,"edit",ico::PENCIL_SIMPLE,"CLOSE",true),
 c!("mirror_h","MIRROR_H","",false,"edit",ico::PENCIL_SIMPLE,"MIRROR_H",true),
 c!("mirror_v","MIRROR_V","",false,"edit",ico::PENCIL_SIMPLE,"MIRROR_V",true),
 c!("transform","APPLY","",false,"edit",ico::PENCIL_SIMPLE,"APPLY",false),
 c!("reference_copy","COPY_CONTOURS","",false,"edit",ico::PENCIL_SIMPLE,"COPY_CONTOURS",false),
 c!("new","NEW","Ctrl+N",false,"project",ico::FILE_PLUS,"NEW_PROJECT",false),c!("open","OPEN","Ctrl+O",false,"project",ico::FOLDER_OPEN,"DIALOG_OPEN",false),c!("save","SAVE","Ctrl+S",false,"project",ico::FLOPPY_DISK,"SAVED",false),c!("save_as","SAVE_AS","Ctrl+Shift+S",false,"project",ico::FLOPPY_DISK,"DIALOG_SAVE",false),c!("export","EXPORT_FONT","Ctrl+Shift+E",false,"project",ico::EXPORT,"HELP_EXPORT",false),c!("make_sheet","MAKE_HANDWRITING_SHEET","",false,"project",ico::FILE_PDF,"HELP_MAKE_SHEET",false),c!("import_sheet","IMPORT_HANDWRITING_SHEET","",false,"project",ico::IMAGES,"HELP_IMPORT_SHEET",false),c!("import_svg","IMPORT_SVG","",false,"project",ico::FILE_SVG,"HELP_IMPORT_SVG",false),c!("open_font","OPEN_FONT","",false,"project",ico::TEXT_AA,"HELP_OPEN_FONT",false),c!("test_windows","TEST_WINDOWS","",false,"project",ico::MONITOR,"HELP_TEST_WINDOWS",false),c!("test_browser","TEST_BROWSER","",false,"project",ico::GLOBE,"HELP_TEST_BROWSER",false),
 c!("undo","UNDO","Ctrl+Z",false,"edit",ico::ARROW_U_UP_LEFT,"UNDO",false),c!("redo","REDO","Ctrl+Y",false,"edit",ico::ARROW_U_UP_RIGHT,"REDO",false),c!("reverse","FLIP_CONTOUR","",false,"edit",ico::ARROWS_CLOCKWISE,"FLIP_CONTOUR",true),
 c!("select","SELECT","V",false,"draw",ico::CURSOR,"HELP_SELECT",true),c!("pen","PEN","P",false,"draw",ico::PEN_NIB,"HELP_PEN",true),c!("rectangle","RECTANGLE","R",false,"draw",ico::SQUARE,"HELP_SHAPE",true),c!("ellipse","ELLIPSE","E",false,"draw",ico::CIRCLE,"HELP_SHAPE",true),c!("insert","ADD","A",false,"draw",ico::PLUS_CIRCLE,"HELP_ADD",true),
 c!("zoom_out","ZOOM_OUT","Ctrl+-",false,"view",ico::MINUS,"ZOOM_OUT",true),c!("fit","FIT","Ctrl+0",false,"view",ico::CORNERS_OUT,"FIT",true),c!("zoom_in","ZOOM_IN","Ctrl+=",false,"view",ico::PLUS,"ZOOM_IN",true),
 c!("center","CENTER","",false,"spacing",ico::ALIGN_CENTER_HORIZONTAL_SIMPLE,"CENTER",true),c!("add_glyph","ADD_GLYPH","",false,"glyph",ico::PLUS,"ADD_GLYPH",false),c!("delete_glyph","REMOVE_GLYPH","",false,"glyph",ico::TRASH,"REMOVE_CONFIRM",false),c!("accent","ACCENT","",false,"glyph",ico::STACK,"ACCENT",false),c!("rename","RENAME","",true,"glyph",ico::PENCIL_SIMPLE,"RENAME_HINT",false),
 c!("info","FONTINFO","Ctrl+3",false,"view",ico::INFO,"FONTINFO",true),c!("spacing_workspace","SPACING_WORKSPACE","Ctrl+2",false,"view",ico::ARROWS_HORIZONTAL,"HELP_SPACING_WS",true),c!("tour","TOUR","",false,"help",ico::PLAY,"WELCOME_TEXT",false),c!("lessons","LESSONS","",false,"help",ico::BOOK_OPEN,"WELCOME_TEXT",false),c!("commands","SEARCH_COMMAND","Ctrl+K",false,"help",ico::MAGNIFYING_GLASS,"SEARCH_COMMAND",false),c!("quickhelp","QUICK_HELP","F1",false,"help",ico::QUESTION,"QUICK_HELP",false),
 c!("toggle_fill","FILL_ICON","",false,"view",ico::SQUARE_HALF,"FILL_ICON",true),c!("toggle_guides","GUIDE_ICON","",false,"view",ico::TEXT_AA,"GUIDE_ICON",true),
 c!("settings","SETTINGS","Ctrl+,",false,"project",ico::GEAR,"SETTINGS",false),c!("check_updates","CHECK_UPDATES","",false,"project",ico::ARROWS_CLOCKWISE,"HELP_CHECK_UPDATE",false),c!("about","ABOUT","",false,"help",ico::INFO,"ABOUT_TEXT",false),c!("draw_workspace","DRAW_WORKSPACE","Ctrl+1",false,"view",ico::PEN_NIB,"DRAW_WORKSPACE",true),c!("actual_size","ACTUAL_SIZE","Ctrl+Alt+0",false,"view",ico::MAGNIFYING_GLASS,"ACTUAL_SIZE",true),c!("zoom_small_tool","ZOOM_SMALL_TOOL","Shift+Z",false,"draw",ico::MAGNIFYING_GLASS_MINUS,"HELP_ZOOM_SMALL",true),
 c!("hand","HAND","H",false,"draw",ico::HAND,"HELP_HAND",true),c!("zoom_tool","ZOOM_TOOL","Z",false,"draw",ico::MAGNIFYING_GLASS_PLUS,"HELP_ZOOM",true),c!("measure","MEASURE_TOOL","M",false,"draw",ico::COMPASS_TOOL,"HELP_MEASURE",true),c!("shape_eraser","SHAPE_ERASER","Shift+E",true,"draw",ico::ERASER,"SHAPE_ERASER",true),c!("pencil","PENCIL","N",false,"draw",ico::PENCIL,"HELP_PENCIL",true),c!("stem_brush","STEM_BRUSH","B",false,"draw",ico::PAINT_BRUSH,"HELP_STEM_BRUSH",true),c!("knife","KNIFE","K",true,"draw",ico::KNIFE,"HELP_KNIFE",true),c!("ruler","RULER","G",true,"draw",ico::RULER,"HELP_RULER",true),c!("import_sketch","IMPORT_SKETCH","",false,"glyph",ico::IMAGE,"HELP_IMPORT_SKETCH",false),c!("import_photo","IMPORT_LETTER_PHOTO","",false,"glyph",ico::CAMERA,"HELP_IMPORT_PHOTO",false),c!("import_free_photo","IMPORT_FREE_PHOTO","",false,"glyph",ico::SPARKLE,"HELP_IMPORT_FREE_PHOTO",false),c!("toggle_mirror","LIVE_MIRROR","",false,"view",ico::FLIP_HORIZONTAL,"HELP_MIRROR",true),c!("toggle_overshoot","OVERSHOOT_ZONE","",false,"view",ico::CIRCLE_DASHED,"HELP_OVERSHOOT",true),c!("toggle_check_markers","CHECK_MARKERS","",false,"view",ico::WARNING_CIRCLE,"CHECK_MARKERS",true),c!("toggle_thickness","THICKNESS_MAP","",true,"view",ico::SQUARES_FOUR,"THICKNESS_MAP",true),c!("check_panel","CHECK_PANEL","F7",false,"window",ico::CHECK_SQUARE,"CHECK_PANEL",true),c!("style_panel","STYLE_PANEL","",false,"window",ico::SPARKLE,"HELP_STYLE_PANEL",true),c!("ai_activity","AI_ACTIVITY","",false,"window",ico::ROBOT,"AI_ACTIVITY",false),c!("ai_tutor","AI_TUTOR_MENU","",false,"help",ico::CHAT_CIRCLE_TEXT,"AI_TUTOR_TITLE",false),c!("toggle_agent","AGENT","Ctrl+J",false,"window",ico::CHAT_CIRCLE_TEXT,"HELP_AGENT",false),c!("toggle_dock","TOGGLE_DOCK","Tab",false,"window",ico::SIDEBAR_SIMPLE,"TOGGLE_DOCK",true),c!("reset_layout","RESET_LAYOUT","",false,"window",ico::SIDEBAR_SIMPLE,"RESET_LAYOUT",true),
];
pub fn available(c:&Command,pro:bool)->bool{c.stage<=2&&(!c.pro||pro)}
pub fn command(id:&str)->&'static Command{COMMANDS.iter().find(|c|c.id==id).unwrap()}
pub fn plain(key:&str)->&'static str{let s=text::get(key);s.split(" · ").next().unwrap_or(s)}
impl EditorApp{
 pub fn command_enabled(&self,id:&str)->bool{match id{"undo"=>self.history.counts().0>0||self.stage.project_past.last().is_some_and(|(_,after)|self.project_matches(after)),"redo"=>self.history.counts().1>0||self.stage.project_future.last().is_some_and(|(before,_)|self.project_matches(before)),"smooth"|"corner"|"straighten"|"delete_point"|"reverse"=>self.selection.is_some(),"clear"|"center"|"mirror_h"|"mirror_v"|"transform"=>self.glyph.node_count()>0||!self.glyph.components.is_empty(),"close"=>self.active_contour.is_some(),"reference_copy"=>self.reference_model().is_some_and(|g|g.node_count()>0),"import_svg"=>!self.active_name.is_empty()&&!self.stage.overview,_=>true}}
 pub fn command_ui(&mut self,ui:&mut egui::Ui,id:&str,enabled:bool,selected:bool,icon:bool)->egui::Response{
  let c=command(id);let title=plain(c.key);let geometry=icon&&["smooth","corner","straighten","close","delete_point","clear","reverse","reference_copy","center","mirror_h","mirror_v","transform"].contains(&id);let label=if icon{egui::RichText::new(if geometry{" "}else{c.icon}).size(18.)}else{egui::RichText::new(title).size(13.)};let response=ui.add_enabled(enabled,egui::Button::new(label).min_size(if icon{Vec2::splat(28.)}else{Vec2::new(0.,28.)}).selected(selected));if geometry{self.action_geometry(ui,&response,id,enabled);}response.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,enabled,title));if response.hovered(){self.stage.hovered=Some(c.id);}let shortcut=self.shortcut(c);let tip=if shortcut.is_empty(){title.to_string()}else{format!("{} · {}",title,shortcut)};let reason=match id{"close"=>text::get("NO_OPEN_CONTOUR"),"clear"|"center"|"mirror_h"|"mirror_v"|"transform"=>text::get("NO_SHAPE"),"reference_copy"=>text::get("NO_REFERENCE_SHAPE"),"import_svg"=>text::get("NO_OPEN_GLYPH"),_=>text::get("NO_SELECTION")};if enabled{response.on_hover_text(tip)}else{response.on_disabled_hover_text(format!("{}\n{}",tip,reason))}

 }
 pub fn dispatch(&mut self,id:&str){if !available(command(id),self.stage.settings.pro){return;}match id{
 "new"=>self.request(Pending::New),"open"=>self.request(Pending::Open),"save"=>self.stage.save_requested=true,"save_as"=>{if self.native_dialog(true){self.request(Pending::Save);}},"export"=>self.open_export_dialog(),"test_windows"=>self.run_test_in_windows(),"test_browser"=>self.run_test_in_browser(),
 "smooth"=>self.smooth(true),"corner"=>self.smooth(false),"straighten"=>{if let Some(t)=self.selection{self.edit(|g|{let n=&mut g.contours[t.c].nodes[t.n];n.incoming=None;n.outgoing=None;n.smooth=false;});}},"delete_point"=>self.delete(),"clear"=>self.request(Pending::Clear),"close"=>self.close_pen(),"mirror_h"=>self.transform_active(1.,0.,0.,true,false),"mirror_v"=>self.transform_active(1.,0.,0.,false,true),"transform"=>{let(s,r,t)=(self.transform_scale*0.01,self.transform_rotation,self.transform_slant);self.transform_active(s,r,t,false,false);self.transform_scale=100.;self.transform_rotation=0.;self.transform_slant=0.;},"reference_copy"=>{if let Some(reference)=self.reference_model(){self.edit(|g|g.contours.extend(reference.contours));}},
 "undo"=>if self.stage.tab==2{self.undo_spacing();}else{self.undo()},"redo"=>if self.stage.tab==2{self.redo_spacing();}else{self.redo()},"select"=>{self.tool=Tool::Select;self.active_contour=None;self.stage.measure_line=None;},"pen"=>{self.tool=Tool::Pen;self.active_contour=None;self.stage.measure_line=None;},"rectangle"=>{self.tool=Tool::Rectangle;self.active_contour=None;self.stage.measure_line=None;},"ellipse"=>{self.tool=Tool::Ellipse;self.active_contour=None;self.stage.measure_line=None;},"insert"=>{self.tool=Tool::Add;self.active_contour=None;self.stage.measure_line=None;},"hand"=>{self.tool=Tool::Hand;self.active_contour=None;self.stage.measure_line=None;},"zoom_tool"=>{self.tool=Tool::Zoom;self.active_contour=None;self.stage.measure_line=None;},"measure"=>{self.tool=Tool::Measure;self.active_contour=None;},"shape_eraser"=>{self.tool=Tool::Eraser;self.active_contour=None;self.stage.measure_line=None;},"pencil"=>{self.tool=Tool::Pencil;self.active_contour=None;self.stage.measure_line=None;},"stem_brush"=>{self.tool=Tool::StemBrush;self.active_contour=None;self.stage.measure_line=None;},"knife"=>{self.tool=Tool::Knife;self.active_contour=None;self.stage.measure_line=None;},"ruler"=>{self.tool=Tool::Ruler;self.active_contour=None;self.stage.measure_line=None;},"import_sketch"=>self.import_sketch_dialog(),"import_photo"=>self.open_import_letter_photo_dialog(),"import_free_photo"=>self.open_free_photo_dialog(),"make_sheet"=>self.open_make_sheet_dialog(),"import_sheet"=>self.open_import_sheet_dialog(),"import_svg"=>self.open_svg_import_dialog(),"open_font"=>self.open_font_file_dialog(),"toggle_dock"=>self.toggle_dock(),"reset_layout"=>self.reset_layout(),
 "toggle_agent"=>self.toggle_agent(),"toggle_fill"=>self.fill=!self.fill,"toggle_guides"=>self.guides_visible=!self.guides_visible,"toggle_mirror"=>self.stage.live_mirror=!self.stage.live_mirror,"toggle_overshoot"=>self.stage.overshoot_visible=!self.stage.overshoot_visible,"toggle_check_markers"=>self.check.markers_visible=!self.check.markers_visible,"toggle_thickness"=>self.check.thickness_map=!self.check.thickness_map,"check_panel"=>{self.stage.tab=0;self.stage.settings.layout.dock=true;self.check.panel_visible=true;self.check.dock_tab=0;self.run_check_now();},"style_panel"=>{self.stage.tab=0;self.stage.settings.layout.dock=true;self.check.panel_visible=true;self.check.dock_tab=2;},"ai_activity"=>{self.ai.activity_panel_open=!self.ai.activity_panel_open;},"ai_tutor"=>{self.ai.tutor_open=true;},"settings"=>self.stage.preferences_open=true,"check_updates"=>{self.stage.preferences_open=true;self.stage.preferences_section=6;self.start_update_check(false);},"about"=>self.stage.help=Some("about"),"draw_workspace"=>self.stage.tab=0,"spacing_workspace"=>{self.sync_kerning_from_doc();self.stage.tab=2;},"zoom_small_tool"=>{self.tool=Tool::ZoomOut;self.active_contour=None;self.stage.measure_line=None;},"actual_size"=>self.zoom_to(1.,self.canvas_rect.center(),self.canvas_rect),"fit"=>self.fit=true,"zoom_out"=>self.zoom_step(false,self.canvas_rect.center(),self.canvas_rect),"zoom_in"=>self.zoom_step(true,self.canvas_rect.center(),self.canvas_rect),"center"=>{self.center_active();self.stage.centered=true;},
 "reverse"=>{if let Some(t)=self.selection{self.edit(|g|{if let Some(c)=g.contours.get_mut(t.c){c.nodes.reverse();for n in &mut c.nodes{std::mem::swap(&mut n.incoming,&mut n.outgoing);}}});self.reset_selection();}},
 "info"=>{self.stage.tab=1;},"tour"=>self.start_tour(false),"lessons"=>self.stage.lesson=true,"commands"=>{self.stage.palette=true;self.stage.query.clear();},"quickhelp"=>self.stage.help=self.stage.hovered.or(Some("pen")),
 "add_glyph"=>{self.stage.popup=Some("add");self.stage.error.clear();},"delete_glyph"=>self.stage.popup=Some("remove"),"accent"=>{self.stage.popup=Some("accent");self.stage.base=self.active_name.clone();self.stage.error.clear();},"rename"=>{self.stage.popup=Some("rename");self.stage.error.clear();},_=>{}}
 }
 pub fn command_overlays(&mut self,ctx:&egui::Context){
  if self.stage.palette{let mut open=true;let ai_ready=self.ai_is_inapp_ready()&&self.ai.config.features.plan;let window_id=egui::Id::unique("command-search");let just_opened=!ctx.memory(|m|m.areas().visible_last_frame(&egui::LayerId::new(egui::Order::Middle,window_id)));let top=60.;egui::Window::new(text::SEARCH_COMMAND()).id(window_id).title_bar(false).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP,Vec2::new(0.,top)).default_width(440.).show(ctx,|ui|{
   if preferences::dialog_header(ui,text::SEARCH_COMMAND()){open=false;}
   let hint=if ai_ready{text::get("AI_ASK_PLAN")}else{text::SEARCH_COMMAND()};
   let response=ui.add(egui::TextEdit::singleline(&mut self.stage.query).desired_width(f32::INFINITY).hint_text(hint));if self.stage.query.is_empty(){response.request_focus();}
   // The title and search field stay put; everything below scrolls inside the space left on screen.
   let frame=ui.spacing().window_margin.sum().y+2.*ui.visuals().window_stroke.width;let room=(ctx.content_rect().height()-top-24.-frame-ui.min_rect().height()-ui.spacing().item_spacing.y).max(80.);
   let mut list=egui::ScrollArea::vertical().auto_shrink([false,true]).max_height(room);if just_opened||response.changed(){list=list.vertical_scroll_offset(0.);}
   list.show(ui,|ui|{
   let q=self.stage.query.to_lowercase();let mut clicked=None;let mut matched=0usize;for c in COMMANDS.iter().filter(|c|available(c,self.stage.settings.pro)){let id=text::in_language(c.key,false);let en=text::in_language(c.key,true);if q.is_empty()||id.to_lowercase().contains(&q)||en.to_lowercase().contains(&q){matched+=1;if ui.add_enabled(self.command_enabled(c.id),egui::Button::new(format!("{}   {}",plain(c.key),c.shortcut))).clicked(){clicked=Some(c.id);}}}
   if ai_ready && !self.stage.query.trim().is_empty() && (matched==0 || self.stage.query.trim().contains(' ')) {
       ui.separator();
       if ui.add_enabled(!self.ai.plan_busy, egui::Button::new(format!("{} {}", ico::SPARKLE, text::get("AI_PLAN_TITLE")))).clicked() {
           let prompt = self.stage.query.clone();
           self.request_plan_from_query(prompt);
       }
   }
   if self.ai.plan_busy { ui.small(text::get("AI_THINKING")); }
   if !self.ai.plan_error.is_empty() { ui.colored_label(ui.visuals().error_fg_color, &self.ai.plan_error); }
   if let Some(plan) = self.ai.plan_pending.clone() {
       ui.separator();
       ui.strong(text::get("AI_PLAN_TITLE"));
       ui.label(&plan.summary);
       for (idx, step) in plan.steps.iter().enumerate() {
           ui.small(format!("{}. {} — {}", idx + 1, step.tool, step.description));
       }
       ui.horizontal(|ui| {
           if ui.button(text::get("AI_RUN_PLAN")).clicked() {
               self.ai.plan_pending = None;
               self.stage.palette = false;
               self.execute_plan_steps(&plan.steps);
           }
           if ui.button(text::CANCEL()).clicked() {
               self.ai.plan_pending = None;
           }
       });
   }
   if let Some(id)=clicked{self.stage.palette=false;self.dispatch(id);}
   });
  });if !open{self.stage.palette=false;}}
  if let Some(id)=self.stage.help{let c=command(id);let position=if id=="about"{ctx.content_rect().center()-Vec2::new(190.,130.)}else{let p=ctx.pointer_hover_pos().unwrap_or(ctx.content_rect().center());Pos2::new(p.x.min(ctx.content_rect().right()-330.),p.y.min(ctx.content_rect().bottom()-150.))};let mut open=true;let title=if id=="about"{text::get("ABOUT")}else{text::QUICK_HELP()};egui::Window::new(title).id(egui::Id::unique("quick-help")).title_bar(false).default_pos(position).default_width(if id=="about"{380.}else{300.}).collapsible(false).show(ctx,|ui|{if preferences::dialog_header(ui,title){open=false;}if id=="about"{brand::long_logo(ui,self.dark,320.);ui.add_space(6.);ui.label(text::get(c.help));ui.small(format!("Aksera {}",env!("CARGO_PKG_VERSION")));}else{ui.strong(plain(c.key));ui.monospace(c.shortcut);ui.label(if id=="save"&&!self.stage.settings_error.is_empty(){self.stage.settings_error.as_str()}else{text::get(c.help)});}});if !open{self.stage.help=None;}}
 }
}
#[cfg(test)]mod tests{use super::*;#[test]fn t75_only_implemented_commands(){assert!(COMMANDS.iter().all(|c|c.stage<=2));assert!(!COMMANDS.iter().any(|c|["kerning","preview"].contains(&c.id)));assert!(COMMANDS.iter().any(|c|text::in_language(c.key,false).to_lowercase().contains("tengahkan")&&text::in_language(c.key,true).to_lowercase().contains("center")));let mut ids=std::collections::BTreeSet::new();assert!(COMMANDS.iter().all(|c|ids.insert(c.id)));assert!(!available(command("rename"),false));}}
impl EditorApp{
 pub fn handle_shortcuts(&mut self,ctx:&egui::Context){
  if self.stage.recovery||self.stage.preferences_open||self.agent.skill_form.is_some()||self.agent.brief_form.is_some(){return;}
  if ctx.input_mut(|i|i.consume_key(egui::Modifiers::COMMAND,egui::Key::K)){self.dispatch("commands");}
  if ctx.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::F1)){self.dispatch("quickhelp");}
  if ctx.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)){if self.stage.tour_active{self.pause_tour(false);}self.stage.palette=false;self.stage.help=None;self.selection=None;self.active_contour=None;}
  if ctx.egui_wants_keyboard_input()||self.pending.is_some(){return;}
  if ctx.input_mut(|i|i.consume_key(egui::Modifiers::COMMAND|egui::Modifiers::SHIFT,egui::Key::Z)){self.redo();}
  let events=ctx.input(|i|i.events.clone());for e in events{if let egui::Event::Key{key,modifiers,pressed:true,repeat:false,..}=e{let action=COMMANDS.iter().filter(|c|available(c,self.stage.settings.pro)).find(|c|preferences::parse_shortcut(&self.shortcut(c)).is_some_and(|(m,k)|k==key&&m.alt==modifiers.alt&&m.shift==modifiers.shift&&(m.ctrl||m.command)==(modifiers.ctrl||modifiers.command))).map(|c|c.id);if let Some(id)=action{self.dispatch(id);}else if !modifiers.ctrl&&!modifiers.command&&!modifiers.alt{if key==egui::Key::Plus{self.dispatch("zoom_in");}if key==egui::Key::Minus{self.dispatch("zoom_out");}if key==egui::Key::Num0{self.dispatch("fit");}}}}
  if self.stage.tab==2 && !ctx.egui_wants_keyboard_input() && self.pending.is_none() {
      if ctx.input_mut(|i|i.consume_key(egui::Modifiers::ALT|egui::Modifiers::SHIFT,egui::Key::ArrowLeft)){self.apply_pair_delta(-1);}
      if ctx.input_mut(|i|i.consume_key(egui::Modifiers::ALT|egui::Modifiers::SHIFT,egui::Key::ArrowRight)){self.apply_pair_delta(1);}
      if ctx.input_mut(|i|i.consume_key(egui::Modifiers::ALT,egui::Key::ArrowLeft)){self.apply_pair_delta(-10);}
      if ctx.input_mut(|i|i.consume_key(egui::Modifiers::ALT,egui::Key::ArrowRight)){self.apply_pair_delta(10);}
      if ctx.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowLeft)){if let Some(p)=self.spacing.selected_pair.as_mut(){*p=p.saturating_sub(1);}}
      if ctx.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowRight)){let max=self.spacing.text.chars().count().saturating_sub(2);if let Some(p)=self.spacing.selected_pair.as_mut(){*p=(*p+1).min(max);}}
  }
  if ctx.input_mut(|i|i.consume_key(egui::Modifiers::ALT,egui::Key::ArrowLeft)){self.navigate(-1);}if ctx.input_mut(|i|i.consume_key(egui::Modifiers::ALT,egui::Key::ArrowRight)){self.navigate(1);}
  if self.stage.popup.is_none()&&self.stage.tab==0&&self.stage.overview&&ctx.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Enter)){let n=self.active_name.clone();self.open_glyph(n);}
 }
}
#[cfg(test)]mod shortcut_tests{use super::*;#[test]fn fast_chord_release_same_frame_opens_palette(){let mut app=EditorApp::default();let ctx=egui::Context::default();let mut input=egui::RawInput::default();for(key,pressed,modifiers)in[(egui::Key::K,true,egui::Modifiers::COMMAND),(egui::Key::K,false,egui::Modifiers::COMMAND)]{input.events.push(egui::Event::Key{key,physical_key:Some(key),pressed,repeat:false,modifiers});}let mut output=ctx.run_ui(input,|ui|app.handle_shortcuts(ui.ctx()));output.textures_delta.clear();assert!(app.stage.palette);}}


