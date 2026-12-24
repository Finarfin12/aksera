#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use font_editor_core::{Contour, Glyph, History, Node, Point, Snap};
use font_editor_io::Document;

use std::path::PathBuf;
mod text;
mod panels;
mod render;
mod guide;
mod stage2;
mod commands;
mod tour;
mod project_ui;
mod layout;
mod preferences;
mod brand;
mod spacing;
mod spacing_ui;
mod check_ui;
mod style_ui;
mod mcp_bridge;
mod ai_ui;
mod ai_drafts;
mod agent_examples;
mod ai_models_ui;
mod ai_assist_ui;
mod ai_p2;
mod export_ui;
mod photo_ui;
mod import_ui;
mod updater;
mod update_ui;
mod agent_brief_ui;
mod agent_choices;
mod agent_extras;
mod agent_live;
mod agent_panel;
mod agent_skills_ui;
mod agent_store;
#[cfg(test)] mod tests;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq)]
enum Tool { Select, Pen, Add, Rectangle, Ellipse, Hand, Zoom, ZoomOut, Measure, Eraser, Pencil, StemBrush, Knife, Ruler }
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part { Anchor, In, Out }
#[derive(Clone, Copy, PartialEq, Debug)]
struct Target { c: usize, n: usize, part: Part }
#[derive(Clone, Copy)]
enum Pending { New, Open, Save, Quit, Clear }
#[derive(Clone)]
struct GlyphBuffer { glyph: Glyph, saved: Glyph, history: History }
struct Gesture { before: Glyph, target: Target, offset: kurbo::Vec2 }
struct EditorApp {
    glyph: Glyph, saved: Glyph, document: Document, history: History,
    tool: Tool, selection: Option<Target>, active_contour: Option<usize>, gesture: Option<Gesture>,
    snap: Snap, scale: f32, pan: Vec2, fit: bool, dark: bool,
    path: String, status: String, pending: Option<Pending>, max_cpu_ms: f64,
    max_paint_ms: f64, samples: Vec<(f64,f64)>, was_dragging: bool,
    active_name: String, buffers: BTreeMap<String,GlyphBuffer>, category: usize,
    fill: bool, guides_visible: bool, reference: String, reference_visible: bool,
    transform_scale: f64, transform_rotation: f64, transform_slant: f64,
    shape_start: Option<Point>, file_error: bool, canvas_size: Vec2, canvas_rect: Rect, pixel_scale: f32,
    #[cfg(any(debug_assertions,feature="qa"))] qa_path: Option<PathBuf>,
    system_guide: guide::SystemGuide,
    stage:stage2::Stage,
    spacing:spacing::SpacingState,
    check:check_ui::CheckState,
    style:style_ui::StyleState,
    ai_permission:font_editor_agent::PermissionLevel,
    mcp_bridge:Option<mcp_bridge::McpBridge>,
    ai:ai_ui::AiState,
    assist:ai_drafts::AssistState,
    p2:ai_p2::P2State,
    export:export_ui::ExportState,
    photo:photo_ui::PhotoUiState,
    import_ui:import_ui::ImportUiState,
    update:update_ui::UpdateState,
    agent:agent_panel::AgentState,
}
impl Default for EditorApp {
    fn default()->Self {
        let glyph=Glyph::default();
        let mut app=Self {saved:glyph.clone(),glyph,document:Document::default(),history:History::default(),tool:Tool::Pen,selection:None,active_contour:None,gesture:None,snap:Snap::default(),scale:0.6,pan:Vec2::ZERO,fit:true,dark:false,path:String::new(),status:text::READY().into(),pending:None,max_cpu_ms:0.0,max_paint_ms:0.0,samples:vec![],was_dragging:false,
            active_name:"a".into(),buffers:BTreeMap::new(),category:1,fill:true,guides_visible:true,reference:"n".into(),reference_visible:true,transform_scale:100.0,transform_rotation:0.0,transform_slant:0.0,shape_start:None,file_error:false,canvas_size:Vec2::ZERO,canvas_rect:Rect::NOTHING,pixel_scale:1.0,
            #[cfg(any(debug_assertions,feature="qa"))] qa_path:std::env::args().collect::<Vec<_>>().windows(2).find(|a|a[0]=="--zztest-report").map(|a|PathBuf::from(&a[1])),stage:stage2::Stage::default(),system_guide:guide::SystemGuide::default(),spacing:spacing::SpacingState::default(),check:check_ui::CheckState::default(),style:style_ui::StyleState::default(),ai_permission:font_editor_agent::PermissionLevel::Off,mcp_bridge:None,ai:ai_ui::AiState::default(),assist:ai_drafts::AssistState::default(),p2:ai_p2::P2State::default(),export:export_ui::ExportState::default(),photo:photo_ui::PhotoUiState::default(),import_ui:import_ui::ImportUiState::default(),update:update_ui::UpdateState::default(),agent:agent_panel::AgentState::default()};
        for ch in ('A'..='Z').chain('a'..='z').chain('0'..='9') {app.document.ensure_char(ch);}
        #[cfg(any(debug_assertions,feature="qa"))]
        if std::env::args().any(|a|a=="--zztest-200") {
            for (cx,cy,rx,ry) in [(300.0,250.0,220.0,250.0),(300.0,250.0,100.0,140.0)] {
                let nodes=(0..100).map(|i|{let angle=i as f64*std::f64::consts::TAU/100.0;Node::corner((cx+rx*angle.cos(),cy+ry*angle.sin()).into())}).collect();
                app.glyph.contours.push(Contour{nodes,closed:true});
            }
            app.saved=app.glyph.clone();app.tool=Tool::Select;
        }
        #[cfg(any(debug_assertions,feature="qa"))]
        if let Some(path)=std::env::args().collect::<Vec<_>>().windows(2).find(|a|a[0]=="--zztest-open").map(|a|PathBuf::from(&a[1])) {
            if path.file_name().is_some_and(|n|n.to_string_lossy().starts_with("ZZTest")) {
                if let Ok((d,g))=Document::open(&path) {
                    app.active_name=d.preferred_name().unwrap();app.document=d;app.saved=g.clone();app.glyph=g;
                    app.path=path.to_string_lossy().into_owned();app.tool=Tool::Select;
                }
            }
        }
        app.stage.info=stage2::Info::load(&app.document);app
    }
}
impl EditorApp {
    fn dirty(&self)->bool {self.stage.metadata_dirty || self.stage.info!=stage2::Info::load(&self.document) || self.glyph!=self.saved || self.buffers.values().any(|b|b.glyph!=b.saved)}
    fn model(&self,name:&str)->Option<Glyph> {
        if name==self.active_name {Some(self.glyph.clone())}
        else {self.buffers.get(name).map(|b|b.glyph.clone()).or_else(||self.document.model(name).ok())}
    }
    fn switch_glyph(&mut self,name:String) {
        if name==self.active_name {return;}
        let next=if let Some(buffer)=self.buffers.remove(&name) {buffer}
        else {match self.document.model(&name) {Ok(g)=>GlyphBuffer{saved:g.clone(),glyph:g,history:History::default()},Err(e)=>{self.fail(e);return;}}};
        let old=GlyphBuffer{glyph:std::mem::replace(&mut self.glyph,next.glyph),saved:std::mem::replace(&mut self.saved,next.saved),history:std::mem::replace(&mut self.history,next.history)};
        self.buffers.insert(std::mem::replace(&mut self.active_name,name),old);
        self.reset_selection();self.gesture=None;self.shape_start=None;self.stage.live_mirror=false;self.stage.mirror_partner=None;self.stage.measure_line=None;self.fit=true;
        if !self.agent.live.is_empty() && !self.agent.live.auto_opening { self.agent.live.following = false; }
    }
    fn switch_char(&mut self,ch:char) {let before=self.document.find_char(ch).is_none().then(||self.snapshot());let name=self.document.ensure_char(ch);self.switch_glyph(name);if let Some(before)=before{self.stage.metadata_dirty=true;self.record_project(before);}}
    fn navigate(&mut self,delta:i32) {
        let chars=self.category_chars();
        if chars.is_empty(){return;}
        let current=self.document.char_of(&self.active_name).unwrap_or(chars[0]);
        let index=chars.iter().position(|&c|c==current).unwrap_or(0) as i32;
        let next=(index+delta).rem_euclid(chars.len() as i32) as usize;self.switch_char(chars[next]);
    }
    fn category_chars(&self)->Vec<char> {let q=self.stage.search.to_lowercase();font_editor_core::western_latin(self.category).into_iter().filter(|&c|q.is_empty()||c.to_string().to_lowercase().contains(&q)||format!("u+{:04x}",c as u32).contains(&q)||self.document.find_char(c).is_some_and(|n|n.to_lowercase().contains(&q))).collect()}
    fn save_all(&mut self)->Result<(),String> {
        if self.stage.info!=stage2::Info::load(&self.document)||self.stage.info.family.trim().is_empty()||self.stage.info.style.trim().is_empty(){let before=self.snapshot();self.stage.info.apply(&mut self.document,self.stage.settings.pro)?;self.stage.info=stage2::Info::load(&self.document);self.stage.metadata_dirty=true;self.record_project(before);}
        for (name,b) in &self.buffers {if b.glyph!=b.saved {self.document.set_model(name,&b.glyph)?;}}
        self.document.set_model(&self.active_name,&self.glyph)?;
        self.document.save_project(&PathBuf::from(self.path.trim()))?;
        self.stage.settings.last_path=Some(self.path.clone());self.persist_settings();self.stage.metadata_dirty=false;self.clear_recovery();
        self.saved=self.glyph.clone();for b in self.buffers.values_mut(){b.saved=b.glyph.clone();}Ok(())
    }
    fn screen(&self,p:Point,rect:Rect)->Pos2 {Pos2::new(rect.left()+self.pan.x+p.x as f32*self.scale,rect.bottom()+self.pan.y-p.y as f32*self.scale)}
    fn font(&self,p:Pos2,rect:Rect)->Point {Point::new(((p.x-rect.left()-self.pan.x)/self.scale) as f64,((rect.bottom()+self.pan.y-p.y)/self.scale) as f64)}
    fn snapped(&self,p:Point,alt:bool)->Point {if alt {p}else{self.snap.apply(p,8.0/self.scale as f64)}}
    fn point(&self,t:Target)->Option<Point> {let n=self.glyph.contours.get(t.c)?.nodes.get(t.n)?;match t.part {Part::Anchor=>Some(n.p),Part::In=>n.incoming,Part::Out=>n.outgoing}}
    fn hit(&self,p:Pos2,rect:Rect)->Option<Target> {
        let mut best=None;let mut dist=10.0;
        // Selected handles have priority; anchor hit testing remains available for every point.
        if let Some(sel)=self.selection {if let Some(c)=self.glyph.contours.get(sel.c){if let Some(n)=c.nodes.get(sel.n){for (part,pos) in [(Part::In,n.incoming),(Part::Out,n.outgoing)] {if let Some(pos)=pos {let d=self.screen(pos,rect).distance(p);if d<dist {dist=d;best=Some(Target{part,..sel});}}}}}}
        for (ci,c) in self.glyph.contours.iter().enumerate(){for (ni,n) in c.nodes.iter().enumerate(){let d=self.screen(n.p,rect).distance(p);if d<dist {dist=d;best=Some(Target{c:ci,n:ni,part:Part::Anchor});}}}
        best
    }
    fn record_edit(&mut self,before:Glyph){if before!=self.glyph{self.stage.project_future.clear();self.check.mark_dirty(&self.active_name);}self.history.record(before,&self.glyph);}
    fn edit(&mut self,action:impl FnOnce(&mut Glyph)) {let before=self.glyph.clone();action(&mut self.glyph);self.record_edit(before);}
    fn reset_selection(&mut self) {self.selection=None;self.active_contour=None;}
    fn undo(&mut self) {if self.stage.project_past.last().is_some_and(|(_,after)|self.project_matches(after)){let pair=self.stage.project_past.pop().unwrap();let mut target=pair.0.clone();target.path=self.path.clone();target.doc.inherit_disk_provenance(&self.document);self.restore_project(target);self.stage.metadata_dirty=true;self.stage.project_future.push(pair);}else{self.history.undo(&mut self.glyph);self.reset_selection();}}
    fn redo(&mut self) {if self.stage.project_future.last().is_some_and(|(before,_)|self.project_matches(before)){let pair=self.stage.project_future.pop().unwrap();let mut target=pair.1.clone();target.path=self.path.clone();target.doc.inherit_disk_provenance(&self.document);self.restore_project(target);self.stage.metadata_dirty=true;self.stage.project_past.push(pair);}else{self.history.redo(&mut self.glyph);self.reset_selection();}}
    fn delete(&mut self) {if let Some(t)=self.selection {self.edit(|g|{if t.part==Part::Anchor {g.delete(t.c,t.n);}else if let Some(n)=g.contours.get_mut(t.c).and_then(|c|c.nodes.get_mut(t.n)){if t.part==Part::In {n.incoming=None;}else{n.outgoing=None;}n.smooth=false;}});self.reset_selection();}}
    fn smooth(&mut self,smooth:bool) {if let Some(t)=self.selection {self.edit(|g|{if let Some(n)=g.contours.get_mut(t.c).and_then(|c|c.nodes.get_mut(t.n)){n.set_smooth(smooth);}});}}
    fn begin_pen(&mut self,p:Point)->Target {
        let ci=self.active_contour.filter(|&c|self.glyph.contours.get(c).is_some_and(|c|!c.closed)).unwrap_or_else(|| {self.glyph.contours.push(Contour::default());self.glyph.contours.len()-1});
        let c=&mut self.glyph.contours[ci];c.nodes.push(Node::corner(p));let t=Target{c:ci,n:c.nodes.len()-1,part:Part::Anchor};self.active_contour=Some(ci);self.selection=Some(t);t
    }
    fn close_pen(&mut self) {
        if let Some(ci)=self.active_contour {
            if self.stage.live_mirror && self.glyph.contours[ci].nodes.len()>=2 {
                let axis=self.glyph.width*0.5;
                self.edit(|g|{
                    let merged=font_editor_core::close_mirrored_contour(&g.contours[ci],axis,1.0);
                    g.contours[ci]=merged;
                });
                self.active_contour=None;
            } else if self.glyph.contours[ci].nodes.len()>=3 {
                self.edit(|g|g.contours[ci].closed=true);
                self.active_contour=None;
            }
        }
    }
    fn pen_can_close(&self,p:Pos2,rect:Rect)->bool {self.active_contour.is_some_and(|ci| {let c=&self.glyph.contours[ci];c.nodes.len()>=3&&self.screen(c.nodes[0].p,rect).distance(p)<12.0})}
    fn request(&mut self,op:Pending) {
        if self.stage.tour_active&&matches!(op,Pending::New|Pending::Open|Pending::Save){self.stage.next_path=None;self.fail(text::CANNOT_SAVE_TOUR());return;}
        if matches!(op,Pending::Open)&&self.stage.next_path.is_none()&&!self.native_dialog(false){return;}
        if matches!(op,Pending::Save)&&self.path.is_empty()&&self.stage.next_path.is_none()&&!self.native_dialog(true){return;}
        if matches!(op,Pending::Clear) {self.pending=Some(op);return;}
        let overwrite=matches!(op,Pending::Save)&&PathBuf::from(self.stage.next_path.as_deref().unwrap_or(&self.path).trim()).exists();
        if overwrite||(!matches!(op,Pending::Save)&&self.dirty()){self.pending=Some(op);}else{self.perform(op);}
    }
    fn cancel_pending(&mut self){self.pending=None;self.stage.next_path=None;self.font_import_kept();}
    fn confirm_pending(&mut self,op:Pending){self.perform(op);if matches!(op,Pending::Open){self.finish_font_open();}}
    fn perform(&mut self,op:Pending) {
        let previous_path=self.path.clone();
        if let Some(path)=self.stage.next_path.take(){self.path=path;}
        if matches!(op,Pending::Save){self.stage.settings.last_path=Some(self.path.clone());self.persist_settings();}
        match op {
            Pending::New=>{self.notify(text::READY());self.stage.project_past.clear();self.stage.project_future.clear();self.stage.base.clear();self.document=Document::default();self.glyph=Glyph::default();self.saved=self.glyph.clone();self.history=History::default();self.buffers.clear();self.path.clear();self.active_name="a".into();self.stage.metadata_dirty=false;self.stage.info=stage2::Info::load(&self.document);self.reset_selection();self.fit=true;self.restore_tabs(true);self.agent_forget_unsaved();self.agent.live.clear();}
            Pending::Open=>match Document::open(&PathBuf::from(self.path.trim())) {Ok((d,g))=>{self.stage.project_past.clear();self.stage.project_future.clear();self.stage.base.clear();self.active_name=d.preferred_name().unwrap();self.document=d;self.glyph=g;self.saved=self.glyph.clone();self.history=History::default();self.buffers.clear();self.snap.metric_y=self.document.metrics();self.reset_selection();self.fit=true;self.notify(text::LOADED());self.stage.metadata_dirty=false;self.stage.info=stage2::Info::load(&self.document);self.stage.settings.last_path=Some(self.path.clone());self.restore_tabs(false);self.persist_settings();self.agent_forget_unsaved();self.agent.live.clear();},Err(e)=>{self.path=previous_path;self.fail(e);}},
            Pending::Save=>match self.save_all(){Ok(())=>{self.stage.save_error.clear();self.notify(text::SAVED());self.agent_follow_save(&previous_path,true);},Err(e)=>{self.agent_follow_save(&previous_path,false);self.stage.save_error=e.clone();if self.stage.info!=stage2::Info::load(&self.document)||self.stage.info.family.trim().is_empty()||self.stage.info.style.trim().is_empty(){self.stage.error=e.clone();self.stage.tab=1;}self.fail(e);}},
            Pending::Quit=>{},
            Pending::Clear=>{self.edit(|g|{g.contours.clear();g.components.clear();});self.reset_selection();},
        }
    }
    fn zoom(&mut self,factor:f32,at:Pos2,rect:Rect) {let p=self.font(at,rect);self.scale=(self.scale*factor).clamp(0.08,16.0);self.pan.x=at.x-rect.left()-p.x as f32*self.scale;self.pan.y=at.y-rect.bottom()+p.y as f32*self.scale;}
    fn canvas(&mut self,ui:&mut egui::Ui,frame:&eframe::Frame) {
        let started=std::time::Instant::now();
        let (rect,response)=ui.allocate_exact_size(ui.available_size(),Sense::click_and_drag());
        self.canvas_rect=rect;
        if self.canvas_size!=rect.size() {self.fit=true;self.canvas_size=rect.size();}
        if self.fit {self.scale=((rect.height()-90.0)/1000.0).min((rect.width()-120.0)/700.0).clamp(0.08,2.0);self.pan=Vec2::new((rect.width()-600.0*self.scale)*0.5,-40.0-200.0*self.scale);self.fit=false;}
        let ctx=ui.ctx();let pointer=ctx.input(|i|i.pointer.interact_pos());let alt=ctx.input(|i|i.modifiers.alt);let shift=ctx.input(|i|i.modifiers.shift);let space=ctx.input(|i|i.key_down(egui::Key::Space));
        if response.hovered() {let scroll=ctx.input(|i|i.smooth_scroll_delta.y);if scroll!=0.0 {self.zoom((scroll*0.003).exp(),pointer.unwrap_or(rect.center()),rect);if !self.agent.live.is_empty(){self.agent.live.following=false;}}}
        self.zoom_box(ui,&response,rect,alt);
        if self.tool==Tool::Measure {
            if response.hovered(){ctx.set_cursor_icon(egui::CursorIcon::Crosshair);}
            if !space && response.drag_started_by(egui::PointerButton::Primary){
                if let Some(start)=ctx.input(|i|i.pointer.press_origin()){
                    let a=self.font(start,rect);
                    self.stage.measure_line=Some((a,a));
                }
            }
            if !space && response.dragged_by(egui::PointerButton::Primary){
                if let (Some((a,_)),Some(p))=(self.stage.measure_line,pointer){
                    let mut b=self.font(p,rect);
                    if shift {b=font_editor_core::lock_angle_45(a,b);}
                    self.stage.measure_line=Some((a,b));
                    if let Some(sp)=font_editor_core::measure_spans(&self.glyph,a,b).first() {
                        self.style.last_measure_width=Some(sp.thickness);
                    }
                }
            }
        }
        if self.tool==Tool::Pencil {
            if response.hovered(){ctx.set_cursor_icon(egui::CursorIcon::Crosshair);}
            if !space && response.drag_started_by(egui::PointerButton::Primary) {
                if let Some(start)=ctx.input(|i|i.pointer.press_origin()) {
                    self.style.pencil_trail.clear();
                    self.style.pencil_trail.push(self.font(start,rect));
                }
            }
            if !space && response.dragged_by(egui::PointerButton::Primary) {
                if let Some(p)=pointer {
                    let fp=self.font(p,rect);
                    if self.style.pencil_trail.last().is_none_or(|q|q.distance(fp)>1.5) {
                        self.style.pencil_trail.push(fp);
                    }
                }
            }
            if response.drag_stopped_by(egui::PointerButton::Primary) {
                let trail=std::mem::take(&mut self.style.pencil_trail);
                let close=trail.len()>=6 && self.screen(trail[0],rect).distance(self.screen(*trail.last().unwrap(),rect))<=8.0;
                if let Some(c)=font_editor_core::freehand::fit_pencil_stroke(&trail,self.style.pencil_smoothness,close) {
                    self.edit(|g|g.contours.push(c));
                }
            }
        }
        if self.tool==Tool::StemBrush {
            if response.hovered(){ctx.set_cursor_icon(egui::CursorIcon::Crosshair);}
            if !space && response.drag_started_by(egui::PointerButton::Primary) {
                if let Some(start)=ctx.input(|i|i.pointer.press_origin()) {
                    self.style.brush_trail.clear();
                    self.style.brush_trail.push(self.font(start,rect));
                }
            }
            if !space && response.dragged_by(egui::PointerButton::Primary) {
                if let Some(p)=pointer {
                    let fp=self.font(p,rect);
                    if self.style.brush_trail.last().is_none_or(|q|q.distance(fp)>2.0) {
                        self.style.brush_trail.push(fp);
                    }
                }
            }
            if response.drag_stopped_by(egui::PointerButton::Primary) {
                let trail=std::mem::take(&mut self.style.brush_trail);
                if let Some(shape)=font_editor_core::freehand::stroke_to_shape(&trail,self.style.brush_width,self.style.brush_round) {
                    self.edit(|g|{
                        let closed:Vec<_>=g.contours.iter().filter(|c|c.closed).cloned().collect();
                        if closed.is_empty() {
                            g.contours.push(shape);
                        } else if let Ok(mut merged)=font_editor_core::boolean::boolean_op(&closed,&[shape.clone()],font_editor_core::boolean::BoolOp::Union) {
                            font_editor_core::boolean::normalize_winding(&mut merged);
                            let open:Vec<_>=g.contours.iter().filter(|c|!c.closed).cloned().collect();
                            g.contours=merged;g.contours.extend(open);
                        } else {
                            g.contours.push(shape);
                        }
                    });
                }
            }
        }
        if self.tool==Tool::Knife && self.stage.settings.pro {
            if response.hovered(){ctx.set_cursor_icon(egui::CursorIcon::Crosshair);}
            if !space && response.drag_started_by(egui::PointerButton::Primary) {
                if let Some(start)=ctx.input(|i|i.pointer.press_origin()) {
                    let a=self.font(start,rect);
                    self.style.knife_line=Some((a,a));
                }
            }
            if !space && response.dragged_by(egui::PointerButton::Primary) {
                if let (Some((a,_)),Some(p))=(self.style.knife_line,pointer) {
                    self.style.knife_line=Some((a,self.font(p,rect)));
                }
            }
            if response.drag_stopped_by(egui::PointerButton::Primary) {
                if let Some((a,b))=self.style.knife_line.take() {
                    let before=self.glyph.clone();
                    let mut next=before.clone();
                    if font_editor_core::freehand::knife_cut(&mut next,a,b) {
                        self.glyph=next;
                        self.record_edit(before);
                        self.reset_selection();
                    }
                }
            }
        }
        if self.tool==Tool::Ruler && self.stage.settings.pro {
            if response.hovered(){ctx.set_cursor_icon(egui::CursorIcon::Crosshair);}
            if !space && response.drag_started_by(egui::PointerButton::Primary) {
                if let Some(start)=ctx.input(|i|i.pointer.press_origin()) {
                    let a=self.snapped(self.font(start,rect),alt);
                    self.style.ruler_line=Some((a,a));
                }
            }
            if !space && response.dragged_by(egui::PointerButton::Primary) {
                if let (Some((a,_)),Some(p))=(self.style.ruler_line,pointer) {
                    let mut b=self.font(p,rect);
                    if shift {b=font_editor_core::freehand::lock_angle_15(a,b);}
                    self.style.ruler_line=Some((a,b));
                }
            }
            if response.drag_stopped_by(egui::PointerButton::Primary) {
                if let Some((a,b))=self.style.ruler_line.take() {
                    let before=self.snapshot();
                    let added=if alt {
                        self.document.add_font_guideline(a,b)
                    } else {
                        let active=self.active_name.clone();
                        self.document.add_glyph_guideline(&active,a,b)
                    };
                    if added {
                        self.stage.metadata_dirty=true;
                        self.record_project(before);
                    }
                }
            }
        }
        let pan_drag=response.dragged_by(egui::PointerButton::Middle)||((space||self.tool==Tool::Hand)&&response.dragged_by(egui::PointerButton::Primary));self.stage.cursor=if response.hovered(){pointer.map(|p|{let f=self.font(p,rect);(f.x,f.y)})}else{None};if self.tool==Tool::Hand&&response.hovered(){ctx.set_cursor_icon(if pan_drag{egui::CursorIcon::Grabbing}else{egui::CursorIcon::Grab});}
        if pan_drag {self.pan+=ctx.input(|i|i.pointer.delta());if !self.agent.live.is_empty(){self.agent.live.following=false;}}
        if self.tool==Tool::Eraser && self.stage.settings.pro {
            if response.hovered(){ctx.set_cursor_icon(egui::CursorIcon::Crosshair);}
            if !space && response.drag_started_by(egui::PointerButton::Primary){
                if let Some(start)=ctx.input(|i|i.pointer.press_origin()){
                    self.check.eraser_trail.clear();
                    self.check.eraser_trail.push(self.font(start,rect));
                }
            }
            if !space && response.dragged_by(egui::PointerButton::Primary){
                if let Some(p)=pointer {
                    let fp=self.font(p,rect);
                    if self.check.eraser_trail.last().is_none_or(|q|q.distance(fp)>2.0){
                        self.check.eraser_trail.push(fp);
                    }
                }
            }
            if response.drag_stopped_by(egui::PointerButton::Primary){
                self.apply_eraser_trail();
            }
        }
        if !space && !matches!(self.tool,Tool::Hand|Tool::Zoom|Tool::ZoomOut|Tool::Measure|Tool::Eraser|Tool::Pencil|Tool::StemBrush|Tool::Knife|Tool::Ruler) && response.drag_started_by(egui::PointerButton::Primary) {
            if let Some(start)=ctx.input(|i|i.pointer.press_origin()) {
                let before=self.glyph.clone();
                if matches!(self.tool,Tool::Rectangle|Tool::Ellipse) {
                    self.shape_start=Some(self.snapped(self.font(start,rect),alt));
                    self.gesture=Some(Gesture{before,target:Target{c:usize::MAX,n:0,part:Part::Anchor},offset:kurbo::Vec2::ZERO});
                    self.active_contour=None;
                }
                else if self.tool==Tool::Select && self.hit(start,rect).is_none() && (self.screen((self.glyph.width,0.0).into(),rect).x-start.x).abs()<8.0 {
                    self.gesture=Some(Gesture{before,target:Target{c:usize::MAX,n:usize::MAX,part:Part::Anchor},offset:kurbo::Vec2::ZERO});
                }
                else if self.tool==Tool::Pen && !self.pen_can_close(start,rect) {let p=self.snapped(self.font(start,rect),alt);let t=self.begin_pen(p);self.glyph.contours[t.c].nodes[t.n].smooth=true;self.gesture=Some(Gesture{before,target:t,offset:kurbo::Vec2::ZERO});}
                else if self.tool==Tool::Select {
                    self.selection=self.hit(start,rect);
                    if let Some(t)=self.selection {
                        self.stage.mirror_partner=if self.stage.live_mirror {font_editor_core::find_mirror_node(&self.glyph,t.c,t.n,self.glyph.width*0.5,2.0)}else{None};
                        if let Some(p)=self.point(t){self.gesture=Some(Gesture{before,target:t,offset:p-self.font(start,rect)});}
                    } else if self.style.sketch_unlocked {
                        if let Some(sk)=self.document.sketch_data(&self.active_name) {
                            self.style.sketch_drag=Some((self.font(start,rect),sk.transform));
                        }
                    }
                }
            }
        }
        if !pan_drag && !matches!(self.tool,Tool::Measure|Tool::Pencil|Tool::StemBrush|Tool::Knife|Tool::Ruler) && response.dragged_by(egui::PointerButton::Primary) {
            if let (Some(p),Some((s0,tr0)))=(pointer,self.style.sketch_drag) {
                let fp=self.font(p,rect);
                let mut tr=tr0;
                tr[4]+=fp.x-s0.x;
                tr[5]+=fp.y-s0.y;
                let active=self.active_name.clone();
                self.document.set_sketch_transform(&active,tr);
                self.stage.metadata_dirty=true;
            }
            if let (Some(p),Some(gesture))=(pointer,self.gesture.as_ref()) {
            let t=gesture.target;let target=self.snapped(self.font(p,rect)+gesture.offset,alt);
            if t.c==usize::MAX && t.n==usize::MAX {self.glyph.width=target.x.clamp(1.0,10000.0);}
            else if let Some(start)=self.shape_start {
                self.glyph=gesture.before.clone();
                if (target.x-start.x).abs()>1.0 && (target.y-start.y).abs()>1.0 {
                    let contour=if self.tool==Tool::Ellipse {font_editor_core::ellipse(start,target)}else{font_editor_core::rectangle(start,target)};
                    if self.stage.live_mirror {
                        let axis=self.glyph.width*0.5;
                        let mirrored=font_editor_core::mirror_contour(&contour,axis);
                        self.glyph.contours.push(contour);
                        self.glyph.contours.push(mirrored);
                    } else {
                        self.glyph.contours.push(contour);
                    }
                }
            }
            else if let Some(n)=self.glyph.contours.get_mut(t.c).and_then(|c|c.nodes.get_mut(t.n)) {
                if self.tool==Tool::Pen {n.smooth=true;n.outgoing=Some(target);n.incoming=Some(n.p-(target-n.p));}
                else {
                    match t.part {Part::Anchor=>n.move_to(target),Part::In=>n.handle(true,target),Part::Out=>n.handle(false,target)}
                    if let Some((pc,pn))=self.stage.mirror_partner {
                        let axis=self.glyph.width*0.5;
                        let mt=font_editor_core::mirror_point(target,axis);
                        if let Some(mn)=self.glyph.contours.get_mut(pc).and_then(|c|c.nodes.get_mut(pn)) {
                            match t.part {Part::Anchor=>mn.move_to(mt),Part::In=>mn.handle(false,mt),Part::Out=>mn.handle(true,mt)}
                        }
                    }
                }
            }
        }}
        if response.drag_stopped_by(egui::PointerButton::Primary) {if let Some(gesture)=self.gesture.take(){self.record_edit(gesture.before);}self.shape_start=None;self.stage.mirror_partner=None;self.style.sketch_drag=None;}
        if response.clicked_by(egui::PointerButton::Primary)&&!space {if let Some(p)=pointer {match self.tool {
            Tool::Select=>self.selection=self.hit(p,rect),
            Tool::Pen=>{if self.pen_can_close(p,rect){self.close_pen();}else{let before=self.glyph.clone();self.begin_pen(self.snapped(self.font(p,rect),alt));self.record_edit(before);}},
            Tool::Add=>{let fp=self.font(p,rect);let mut nearest=None;for (ci,c) in self.glyph.contours.iter().enumerate(){if let Some((i,t,d))=c.nearest(fp){if nearest.is_none_or(|(_,_,_,old)|d<old){nearest=Some((ci,i,t,d));}}}if let Some((c,i,t,d))=nearest {if d<12.0/self.scale as f64 {let before=self.glyph.clone();if let Some(n)=self.glyph.contours[c].split(i,t){self.selection=Some(Target{c,n,part:Part::Anchor});}self.record_edit(before);}}},
            Tool::Rectangle|Tool::Ellipse|Tool::Hand|Tool::Measure|Tool::Eraser|Tool::Pencil|Tool::StemBrush|Tool::Knife|Tool::Ruler=>{},
            Tool::Zoom|Tool::ZoomOut=>{let up=(self.tool==Tool::Zoom)^alt;self.zoom_step(up,p,rect);},
        }}}
        let paint=ui.painter_at(rect);let bg=if self.dark {Color32::from_rgb(32,34,38)}else{Color32::from_rgb(252,252,253)};paint.rect_filled(rect,4.0,bg);
        let grid=if self.dark {Color32::from_rgb(44,46,50)}else{Color32::from_rgb(236,237,239)};
        if self.guides_visible && self.snap.step*self.scale as f64>=8.0 {let p0=self.font(rect.left_bottom(),rect);let p1=self.font(rect.right_top(),rect);let step=self.snap.step;
            for k in (p0.x/step).floor() as i32..=(p1.x/step).ceil() as i32 {let x=self.screen((k as f64*step,0.0).into(),rect).x;paint.line_segment([Pos2::new(x,rect.top()),Pos2::new(x,rect.bottom())],Stroke::new(0.5,grid));}
            for k in (p0.y/step).floor() as i32..=(p1.y/step).ceil() as i32 {let y=self.screen((0.0,k as f64*step).into(),rect).y;paint.line_segment([Pos2::new(rect.left(),y),Pos2::new(rect.right(),y)],Stroke::new(0.5,grid));}
        }
        let muted=if self.dark {Color32::from_rgb(170,178,192)}else{Color32::from_rgb(90,98,110)};
        if self.guides_visible {for (i,&y) in self.snap.metric_y.iter().enumerate() {let sy=self.screen((0.0,y).into(),rect).y;let color=if i==1{if self.dark{Color32::from_rgb(226,118,125)}else{Color32::from_rgb(176,50,60)}}else{muted};paint.line_segment([Pos2::new(rect.left(),sy),Pos2::new(rect.right(),sy)],Stroke::new(if i==1 {1.3}else{0.65},color));let names=[text::DESCENDER(),text::BASELINE(),text::XHEIGHT(),text::CAPHEIGHT(),text::ASCENDER()];paint.text(Pos2::new(rect.left()+9.0,sy-4.0),egui::Align2::LEFT_BOTTOM,format!("{} {y:.0}",names.get(i).copied().unwrap_or(text::METRICS())),egui::FontId::monospace(10.0),color);}}
        for x in [0.0,self.glyph.width] {let sx=self.screen((x,0.0).into(),rect).x;paint.line_segment([Pos2::new(sx,rect.top()),Pos2::new(sx,rect.bottom())],Stroke::new(if x==self.glyph.width{1.5}else{0.8},if x==self.glyph.width{Color32::from_rgb(40,103,160)}else{muted}));paint.text(Pos2::new(sx+5.0,rect.top()+6.0),egui::Align2::LEFT_TOP,if x==0.0{"0".into()}else{format!("{} {:.0}",text::WIDTH(),x)},egui::FontId::monospace(10.0),muted);}
        if self.guides_visible && self.snap.guides {let col=Color32::from_rgb(170,113,215);let sx=self.screen((self.snap.guide_x,0.0).into(),rect).x;let sy=self.screen((0.0,self.snap.guide_y).into(),rect).y;paint.line_segment([Pos2::new(sx,rect.top()),Pos2::new(sx,rect.bottom())],Stroke::new(1.0,col));paint.line_segment([Pos2::new(rect.left(),sy),Pos2::new(rect.right(),sy)],Stroke::new(1.0,col));}
        let ink=if self.dark {Color32::from_rgb(216,218,222)}else{Color32::from_rgb(53,55,59)};let accent=Color32::from_rgb(40,103,160);
        self.draw_sketch_and_guidelines(ui,&paint,rect);
        if self.guides_visible {if let Some(ch)=self.document.char_of(&self.active_name) {if let Some(g)=self.system_guide.fitted(ch,self.glyph.width,&self.snap.metric_y){render::filled(&paint,&g,|p|self.screen(p,rect),if self.dark{Color32::from_rgb(57,59,63)}else{Color32::from_rgb(226,227,229)});}}}
        if self.reference_visible {if let Some(g)=self.reference_model() {render::filled(&paint,&g,|p|self.screen(p,rect),if self.dark{Color32::from_rgb(60,62,66)}else{Color32::from_rgb(221,222,225)});}}
        if self.stage.compare_visible && !self.stage.compare_glyph.is_empty() && self.stage.compare_glyph!=self.active_name {
            if let Some(g)=self.resolved_model(&self.stage.compare_glyph) {
                let cmp_fill=if self.dark{Color32::from_rgba_unmultiplied(64,128,176,70)}else{Color32::from_rgba_unmultiplied(40,103,160,55)};
                let cmp_line=if self.dark{Color32::from_rgba_unmultiplied(110,175,225,130)}else{Color32::from_rgba_unmultiplied(40,103,160,120)};
                render::filled(&paint,&g,|p|self.screen(p,rect),cmp_fill);
                render::outline(&paint,&g,|p|self.screen(p,rect),cmp_line,1.0);
            }
        }
        if self.stage.overshoot_visible && self.snap.metric_y.len()>=4 {
            let upm=self.stage.info.upm.max(100) as f64;
            let bands=font_editor_core::OvershootBands{baseline:self.snap.metric_y[1],x_height:self.snap.metric_y[2],cap_height:self.snap.metric_y[3],width:upm*(self.stage.settings.preferences.overshoot/100.0)};
            let band_col=if self.dark{Color32::from_rgba_unmultiplied(235,175,65,42)}else{Color32::from_rgba_unmultiplied(215,135,20,40)};
            for (y0,y1) in bands.zones() {
                let sy0=self.screen((0.0,y1).into(),rect).y;
                let sy1=self.screen((0.0,y0).into(),rect).y;
                paint.rect_filled(Rect::from_min_max(Pos2::new(rect.left(),sy0),Pos2::new(rect.right(),sy1)),0.0,band_col);
            }
            let warn_col=if self.dark{Color32::from_rgb(245,165,65)}else{Color32::from_rgb(200,95,15)};
            for wp in font_editor_core::overshoot_warnings(&self.glyph,bands) {
                let sp=self.screen(wp,rect);
                paint.circle_stroke(sp,7.0,Stroke::new(1.8,warn_col));
            }
        }
        if self.stage.live_mirror {
            let axis_x=self.glyph.width*0.5;
            let sx=self.screen((axis_x,0.0).into(),rect).x;
            let mcol=if self.dark{Color32::from_rgba_unmultiplied(90,175,235,170)}else{Color32::from_rgba_unmultiplied(40,103,160,150)};
            let mut y=rect.top();
            while y<rect.bottom() {
                paint.line_segment([Pos2::new(sx,y),Pos2::new(sx,(y+8.0).min(rect.bottom()))],Stroke::new(1.2,mcol));
                y+=14.0;
            }
            if let Some(ci)=self.active_contour {
                if let Some(c)=self.glyph.contours.get(ci) {
                    let preview=Glyph{contours:vec![font_editor_core::mirror_contour(c,axis_x)],width:self.glyph.width,components:vec![],anchors:vec![]};
                    render::outline(&paint,&preview,|p|self.screen(p,rect),mcol,1.3);
                }
            }
        }
        let has_preview=self.agent.live.shapes.contains_key(&self.active_name);
        let draw_ink=if has_preview {Color32::from_rgba_unmultiplied(ink.r(),ink.g(),ink.b(),65)}else{ink};
        if !self.glyph.components.is_empty(){if let Some(mut resolved)=self.resolved_model(&self.active_name){resolved.contours.drain(0..self.glyph.contours.len());if self.fill{render::filled(&paint,&resolved,|p|self.screen(p,rect),draw_ink);}else{render::outline(&paint,&resolved,|p|self.screen(p,rect),draw_ink,1.2);}}}
        if self.fill {render::filled(&paint,&self.glyph,|p|self.screen(p,rect),draw_ink);}
        for (ci,c) in self.glyph.contours.iter().enumerate() {
            for i in 0..c.segments() {if let Some(b)=c.curve(i){let curve=egui::epaint::CubicBezierShape::from_points_stroke([self.screen(b.p0,rect),self.screen(b.p1,rect),self.screen(b.p2,rect),self.screen(b.p3,rect)],false,Color32::TRANSPARENT,Stroke::new(2.2,draw_ink));paint.add(curve);}}
            for (ni,n) in c.nodes.iter().enumerate(){let pos=self.screen(n.p,rect);let selected=self.selection.is_some_and(|t|t.c==ci&&t.n==ni);
                if selected {for h in [n.incoming,n.outgoing].into_iter().flatten(){let hp=self.screen(h,rect);paint.line_segment([pos,hp],Stroke::new(1.1,accent));paint.circle_filled(hp,self.stage.settings.preferences.handle_size,accent);paint.circle_stroke(hp,self.stage.settings.preferences.handle_size,Stroke::new(1.0,bg));}}
                let col=if selected {accent}else{draw_ink};if n.smooth {paint.circle_filled(pos,self.stage.settings.preferences.point_size,col);paint.circle_stroke(pos,self.stage.settings.preferences.point_size,Stroke::new(1.0,bg));}else{paint.rect_filled(Rect::from_center_size(pos,Vec2::splat(self.stage.settings.preferences.point_size*2.)),1.0,col);}
            }
        }
        if has_preview {
            let now=ctx.input(|i|i.time);
            let animate=ctx.global_style().animation_time>0.0;
            if let Some((preview,cursor,show_fill))=self.agent.live.glyph_frame(&self.active_name,now,animate) {
                let p_col=agent_live::preview_color(self.dark);
                if show_fill && self.fill {
                    render::filled(&paint,&preview,|p|self.screen(p,rect),Color32::from_rgba_unmultiplied(p_col.r(),p_col.g(),p_col.b(),140));
                }
                render::outline(&paint,&preview,|p|self.screen(p,rect),p_col,2.4);
                if let Some(pt)=cursor {
                    agent_live::draw_agent_cursor(&paint,self.screen(pt,rect),text::get("AGENT_CURSOR_LABEL"),self.dark);
                    ctx.request_repaint();
                }
            }
            let badge_col=agent_live::preview_color(self.dark);
            let badge_galley=paint.layout_no_wrap(text::get("AGENT_PREVIEW").to_string(),egui::FontId::proportional(11.0),Color32::WHITE);
            let badge_size=badge_galley.size()+Vec2::new(12.0,6.0);
            let badge_rect=Rect::from_min_size(Pos2::new(rect.right()-badge_size.x-10.0,rect.top()+10.0),badge_size);
            paint.rect_filled(badge_rect,6.0,badge_col);
            paint.galley(badge_rect.min+Vec2::new(6.0,3.0),badge_galley,Color32::WHITE);
        }
        if !self.agent.live.is_empty() && !self.agent.live.following {
            let mut follow_clicked=false;
            egui::Area::new(egui::Id::unique("agent-follow-btn"))
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::new(rect.right()-120.0,rect.bottom()-38.0))
                .show(ctx,|ui|{
                    if ui.button(text::get("AGENT_FOLLOW")).clicked(){follow_clicked=true;}
                });
            if follow_clicked {
                self.agent.live.following=true;
                if let Some(target)=self.agent.live.follow_target(){self.agent_follow_glyph(target);}
            }
        }
        if let Some(ci)=self.active_contour {if let (Some(last),Some(p))=(self.glyph.contours[ci].nodes.last(),pointer.filter(|_|response.hovered())) {paint.line_segment([self.screen(last.p,rect),p],Stroke::new(1.0,accent));}}
        if self.tool==Tool::Measure {
            if let Some((a,b))=self.stage.measure_line {
                let sa=self.screen(a,rect);let sb=self.screen(b,rect);
                let mc=if self.dark{Color32::from_rgb(95,185,245)}else{Color32::from_rgb(24,95,165)};
                paint.line_segment([sa,sb],Stroke::new(1.6,mc));
                paint.circle_filled(sa,3.5,mc);paint.circle_filled(sb,3.5,mc);
                let spans=font_editor_core::measure_spans(&self.glyph,a,b);
                for sp in &spans {
                    let s0=self.screen(sp.a,rect);let s1=self.screen(sp.b,rect);
                    let mid=s0.lerp(s1,0.5);
                    paint.circle_stroke(s0,3.5,Stroke::new(1.5,mc));paint.circle_stroke(s1,3.5,Stroke::new(1.5,mc));
                    paint.text(mid+Vec2::new(0.,-10.),egui::Align2::CENTER_BOTTOM,format!("{:.0}",sp.thickness),egui::FontId::monospace(11.0),mc);
                }
                let dist=a.distance(b);let angle=(b.y-a.y).atan2(b.x-a.x).to_degrees();
                paint.text(sb+Vec2::new(8.,-8.),egui::Align2::LEFT_BOTTOM,format!("{:.0} u · {:.0}°",dist,angle),egui::FontId::monospace(11.0),mc);
            }
        }
        self.draw_thickness_overlay(&paint,rect,ctx);
        self.draw_check_markers(&paint,rect);
        self.draw_eraser_trail(&paint,rect);
        self.draw_freehand_overlays(&paint,rect);
        let dragging=response.dragged_by(egui::PointerButton::Primary)&&!pan_drag;
        if dragging {let cpu=frame.info().cpu_usage.unwrap_or_default() as f64*1000.0;let paint_ms=started.elapsed().as_secs_f64()*1000.0;self.max_cpu_ms=self.max_cpu_ms.max(cpu);self.max_paint_ms=self.max_paint_ms.max(paint_ms);self.samples.push((cpu,paint_ms));ctx.request_repaint();}
        #[cfg(any(debug_assertions,feature="qa"))]
        if self.was_dragging&&!dragging {self.write_qa();}
        self.was_dragging=dragging;
    }
    #[cfg(any(debug_assertions,feature="qa"))]
    fn write_qa(&self) {
        let Some(path)=self.qa_path.as_ref() else {return;};
        let path=path.clone();
        if !path.file_name().is_some_and(|n|n.to_string_lossy().starts_with("ZZTest")){return;}
        let origin=self.screen((0.0,0.0).into(),self.canvas_rect);
        let mut s=format!("glyph={}\nnode_count={}\ncontours={}\nclosed={}\nhistory={:?}\nwidth={}\nbearings={:?}\nselection={:?}\nscale={}\norigin_ui={},{}\npixel_scale={}\nsamples={}\nmax_cpu_ms={}\nmax_canvas_cpu_ms={}\n",self.active_name,self.glyph.node_count(),self.glyph.contours.len(),self.glyph.contours.iter().filter(|c|c.closed).count(),self.history.counts(),self.glyph.width,self.glyph.bearings(),self.selection,self.scale,origin.x,origin.y,self.pixel_scale,self.samples.len(),self.max_cpu_ms,self.max_paint_ms);
        for (ci,c) in self.glyph.contours.iter().enumerate(){for (ni,n) in c.nodes.iter().enumerate(){s.push_str(&format!("node.{ci}.{ni}={},{},{:?},{:?},{}\n",n.p.x,n.p.y,n.incoming,n.outgoing,n.smooth));}}
        let guide=self.document.char_of(&self.active_name).and_then(|ch|self.system_guide.fitted(ch,self.glyph.width,&self.snap.metric_y));
        s.push_str(&format!("guide_visible={}\nguide_font_available={}\nguide_bounds={:?}\n",self.guides_visible,self.system_guide.available(),guide.and_then(|g|g.bounds())));
        s.push_str(&format!("keyboard={}\nmode_pro={}\ntour={}\ntour_step={}\nstatus={}\nfile_error={}\n",self.stage.last_key,self.stage.settings.pro,self.stage.tour_active,self.stage.settings.tour_step,self.status,self.file_error));
        s.push_str(&format!("tabs={}\noverview={}\nworkspace={}\ndock={}\ndock_width={}\ntool={}\n",self.stage.tabs.join(","),self.stage.overview,self.stage.tab,self.stage.settings.layout.dock,self.stage.settings.layout.dock_width,self.tool_name()));
        for (cpu,paint) in &self.samples {s.push_str(&format!("frame={cpu},{paint}\n"));}
        let _=std::fs::write(path,s);
    }
}
impl eframe::App for EditorApp {
    fn ui(&mut self,ui:&mut egui::Ui,frame:&mut eframe::Frame) {
        let ctx=ui.ctx().clone(); self.pixel_scale=ctx.pixels_per_point();
        #[cfg(any(debug_assertions,feature="qa"))]
        if std::env::args().any(|a|a=="--zztest-data") {
            if let Some(sz)=std::env::args().collect::<Vec<_>>().windows(2).find(|a|a[0]=="--zztest-size").map(|a|a[1].clone()) {
                if let Some((w,h))=sz.split_once('x').and_then(|(w,h)|Some((w.parse::<f32>().ok()?,h.parse::<f32>().ok()?))) {
                    let ppp=self.pixel_scale.max(1.0);
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::ZERO));
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(w/ppp,(h-32.0)/ppp)));
                }
            }
        }if self.stage.settings.dark.is_none(){let dark=ctx.system_theme()==Some(egui::Theme::Dark);if self.dark!=dark{self.dark=dark;Self::theme(&ctx,dark);}}
        #[cfg(any(debug_assertions,feature="qa"))]{let keys=ctx.input(|i|i.events.iter().filter(|e|matches!(e,egui::Event::Key{..})).map(|e|format!("{e:?}")).collect::<Vec<_>>().join(";"));if !keys.is_empty(){self.stage.last_key=keys;}}
        if ctx.input(|i|i.viewport().close_requested())&&self.stage.tour_active{self.pause_tour(false);}
        if ctx.input(|i|i.viewport().close_requested())&&self.dirty() {ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);self.pending=Some(Pending::Quit);}
        text::set_english(self.stage.settings.english.unwrap_or(false));
        if self.stage.title_english!=Some(text::english()){ctx.send_viewport_cmd(egui::ViewportCommand::Title(text::TITLE().into()));self.stage.title_english=Some(text::english());}
        self.status_tick(&ctx);
        self.check_tick(&ctx);
        self.poll_mcp_requests(&ctx);
        self.poll_ai_background(&ctx);
        self.poll_agent(&ctx);
        self.poll_export_background(&ctx);
        self.poll_import_background(&ctx);self.apply_ready_font_import();
        self.poll_update_background(&ctx);
        self.auto_check_update_tick(&ctx);
        self.handle_dropped_files(&ctx);
        self.handle_shortcuts(&ctx);
        if self.pending.is_some()||self.update.pending_installer.is_some()||self.stage.preferences_open||self.stage.recovery {ui.disable();}
        self.sync_tabs();self.shell(ui,frame);
        self.preferences_ui(&ctx);self.command_overlays(&ctx);self.project_popups(&ctx);self.ai_permission_ui(&ctx);self.ai_activity_ui(&ctx);self.ai_tutor_ui(&ctx);self.ai_critique_ui(&ctx);self.ai_assist_ui(&ctx);self.ai_p2_ui(&ctx);self.export_ui(&ctx);self.draw_photo_dialogs(&ctx);self.draw_import_dialogs(&ctx);self.agent_skill_dialog_ui(&ctx);self.agent_brief_dialog_ui(&ctx);self.update_install_confirm_ui(&ctx);self.tour_tick();self.tour_ui(&ctx);if self.stage.save_requested{self.stage.save_requested=false;self.request(Pending::Save);ctx.request_repaint();}self.autosave_tick();ctx.request_repaint_after(std::time::Duration::from_secs(1));
        #[cfg(any(debug_assertions,feature="qa"))]
        if !self.was_dragging && self.qa_path.is_some() {self.write_qa();}
        if let Some(op)=self.pending {egui::Window::new(text::CONFIRM()).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER,Vec2::ZERO).show(&ctx,|ui| {ui.label(if matches!(op,Pending::Save){text::REPLACE()}else if matches!(op,Pending::Clear){text::CLEAR_CONFIRM()}else{text::DISCARD()});ui.horizontal(|ui|{if ui.button(text::YES()).clicked(){self.pending=None;if matches!(op,Pending::Quit){self.stage.info=stage2::Info::load(&self.document);self.stage.metadata_dirty=false;self.clear_recovery();self.saved=self.glyph.clone();for b in self.buffers.values_mut(){b.saved=b.glyph.clone();}ctx.send_viewport_cmd(egui::ViewportCommand::Close);}else{self.confirm_pending(op);}}if ui.button(text::CANCEL()).clicked(){self.cancel_pending();}});});}
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.export_cleanup_on_exit();
    }
}
#[cfg(windows)]
mod win_instance {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateMutexW(attrs: *const std::ffi::c_void, initial_owner: i32, name: *const u16) -> isize;
        fn CloseHandle(handle: isize) -> i32;
        fn AttachConsole(dwProcessId: u32) -> i32;
    }
    pub struct MutexGuard(isize);
    impl Drop for MutexGuard {
        fn drop(&mut self) {
            if self.0 != 0 {
                unsafe { let _ = CloseHandle(self.0); }
            }
        }
    }
    pub fn acquire_marker_mutex() -> MutexGuard {
        let wide: Vec<u16> = OsStr::new("AkseraSingleInstance").encode_wide().chain(Some(0)).collect();
        let h = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
        MutexGuard(h)
    }
    pub fn attach_parent_console() {
        unsafe { let _ = AttachConsole(ATTACH_PARENT_PROCESS); }
    }
}

fn main()->eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        #[cfg(windows)]
        win_instance::attach_parent_console();
        println!("Aksera {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.iter().any(|a| a == "--uninstall-cleanup") {
        let purge = args.iter().any(|a| a == "--purge-user-data");
        export_ui::run_uninstall_cleanup(purge);
        return Ok(());
    }
    #[cfg(windows)]
    let _instance_mutex = win_instance::acquire_marker_mutex();
    let options=eframe::NativeOptions {viewport:egui::ViewportBuilder::default().with_inner_size([1440.0,860.0]).with_min_inner_size([1366.0,768.0]).with_icon(brand::window_icon()),..Default::default()};
    eframe::run_native(text::TITLE(),options,Box::new(|cc|{
        let dark=cc.egui_ctx.global_style().visuals.dark_mode;
        let mut app=EditorApp::default();app.dark=dark;app.stage_init();app.export_init();app.apply_preferences(&cc.egui_ctx);
        #[cfg(any(debug_assertions,feature="qa"))]{let args:Vec<String>=std::env::args().collect();if args.iter().any(|a|a=="--zztest-data"){if let Some(a)=args.windows(2).find(|a|a[0]=="--zztest-agent"){app.agent_seed_demo(if a[1]=="slash"{"/"}else{""});}}}
        let mut fonts=egui::FontDefinitions::default();
        egui_phosphor::add_to_fonts(&mut fonts,egui_phosphor::Variant::Regular);
        if let Some(bytes)=app.system_guide.font_bytes() {
            fonts.font_data.insert("guide-system".into(),egui::FontData::from_owned(bytes.to_vec()).into());
            fonts.families.insert(egui::FontFamily::Name("guide-system".into()),vec!["guide-system".into()]);
            fonts.families.get_mut(&egui::FontFamily::Proportional).unwrap().insert(0,"guide-system".into());
        }
        cc.egui_ctx.set_fonts(fonts);
        EditorApp::theme(&cc.egui_ctx,app.dark);
        Ok(Box::new(app))
    }))
}
