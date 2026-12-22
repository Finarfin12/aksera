use super::*;
use serde::{Serialize, Deserialize};
use std::{path::Path, time::{SystemTime, UNIX_EPOCH, Duration}};

pub const ZOOM_STEPS: &[f32] = &[0.10,0.25,0.33,0.50,0.67,1.0,1.5,2.0,3.0,4.0,6.0,8.0,16.0];
pub fn close_button(ui:&mut egui::Ui)->egui::Response {
    close_icon_button(ui,text::WINDOW_CLOSE())
}
pub fn close_icon_button(ui:&mut egui::Ui,label:&str)->egui::Response {
    let r=ui.add(egui::Button::new("").min_size(Vec2::splat(28.)));
    let center=r.rect.center();let stroke=Stroke::new(1.5,ui.visuals().text_color());
    ui.painter().line_segment([center+Vec2::new(-5.,-5.),center+Vec2::new(5.,5.)],stroke);
    ui.painter().line_segment([center+Vec2::new(-5.,5.),center+Vec2::new(5.,-5.)],stroke);
    r.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,true,label));
    r.on_hover_text(label)
}
pub fn dialog_header(ui:&mut egui::Ui,title:&str)->bool {
    let mut close=false;ui.horizontal(|ui|{ui.strong(title);ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{close=close_button(ui).clicked();});});ui.separator();close
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Preferences {
    pub startup_mode: u8, pub reopen: bool, pub ui_size: u32, pub coordinates: bool,
    pub autosave: bool, pub interval: u64, pub backups: usize,
    pub grid: bool, pub metrics: bool, pub guides: bool, pub grid_step: f64,
    pub guide_font: String, pub overshoot: f64, pub point_size: f32, pub handle_size: f32,
    pub auto_check_update: bool,
    /// The Agent looks at a picture of what it changed.
    pub agent_review: bool,
    pub shortcuts: BTreeMap<String,String>,
}
impl Default for Preferences {fn default()->Self {Self {startup_mode:2,reopen:false,ui_size:100,coordinates:true,autosave:false,interval:1,backups:3,grid:true,metrics:true,guides:true,grid_step:25.,guide_font:"segoeui.ttf".into(),overshoot:1.5,point_size:4.,handle_size:3.,auto_check_update:false,agent_review:true,shortcuts:BTreeMap::new()}}}
impl Preferences {pub fn normalize(&mut self) {
    self.startup_mode=self.startup_mode.min(2); if ![90,100,110,125].contains(&self.ui_size){self.ui_size=100;}
    if ![1,2,5,10].contains(&self.interval){self.interval=1;} self.backups=self.backups.min(10);
    if !self.grid_step.is_finite(){self.grid_step=25.;}self.grid_step=self.grid_step.clamp(1.,200.);
    if !self.overshoot.is_finite(){self.overshoot=1.5;}self.overshoot=self.overshoot.clamp(0.,10.);
    self.point_size=if self.point_size.is_finite(){self.point_size.clamp(2.,10.)}else{4.};
    self.handle_size=if self.handle_size.is_finite(){self.handle_size.clamp(2.,8.)}else{3.};
    if Path::new(&self.guide_font).file_name().and_then(|s|s.to_str())!=Some(self.guide_font.as_str()){self.guide_font="segoeui.ttf".into();}
}}
fn timestamp()->u128 {SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()}
pub fn write_settings(root:&Path,s:&stage2::Settings)->Result<(),String>{
    std::fs::create_dir_all(root).map_err(|e|e.to_string())?;
    let tmp=root.join("settings.pending.json");
    std::fs::write(&tmp,serde_json::to_vec_pretty(s).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
    // Windows rename cannot replace an existing file. Preserve the previous bytes on failure.
    let target=root.join("settings.json"); let old=std::fs::read(&target).ok();
    if target.exists(){std::fs::remove_file(&target).map_err(|e|e.to_string())?;}
    if let Err(e)=std::fs::rename(&tmp,&target){if let Some(bytes)=old {let _=std::fs::write(&target,bytes);}return Err(e.to_string());}Ok(())
}
pub fn load_settings(root:Option<&Path>)->(stage2::Settings,Option<String>){
    let Some(root)=root else{return(Default::default(),None)};
    let path=root.join("settings.json");let bytes=match std::fs::read(&path){Ok(b)=>b,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return(Default::default(),None),Err(e)=>return(Default::default(),Some(e.to_string()))};
    match serde_json::from_slice::<stage2::Settings>(&bytes){Ok(mut s)=>{s.preferences.normalize();(s,None)},Err(_)=>{
        match std::fs::write(root.join(format!("settings.rusak-{}.json",timestamp())),&bytes){Ok(())=>(Default::default(),Some(text::get("SETTINGS_CORRUPT").into())),Err(_)=>(Default::default(),Some(text::get("SETTINGS_BACKUP_ERROR").into()))}
    }}
}
pub fn copy_tree(from:&Path,to:&Path)->Result<(),String>{
    std::fs::create_dir_all(to).map_err(|e|e.to_string())?;
    for e in std::fs::read_dir(from).map_err(|e|e.to_string())?{let e=e.map_err(|e|e.to_string())?;let ty=e.file_type().map_err(|e|e.to_string())?;
        if ty.is_symlink(){return Err("Symbolic links are not migrated".into());}
        if ty.is_dir(){copy_tree(&e.path(),&to.join(e.file_name()))?;}else{std::fs::copy(e.path(),to.join(e.file_name())).map_err(|e|e.to_string())?;}
    }Ok(())
}
/// Only the application data directory is migrated. Test callers provide an isolated parent.
pub fn migrate_data(root:Option<&Path>,test:Option<&Path>)->Option<String>{
    let target=root?;
    let (old,new)=if let Some(t)=test {
        let name=t.file_name()?.to_str()?;if !name.starts_with("ZZTest-")||!name.ends_with("FontEditor"){return None;}
        (target.with_file_name(name),target.to_path_buf())
    }else{(target.with_file_name("FontEditor"),target.to_path_buf())};
    if !old.exists()||new.exists(){return None;}
    match std::fs::rename(&old,&new){Ok(())=>Some(text::get("MIGRATED").into()),Err(_)=>{
        let staging=new.with_file_name(format!("{}.migration-{}",new.file_name()?.to_string_lossy(),timestamp()));
        let copied=copy_tree(&old,&staging).and_then(|_|std::fs::rename(&staging,&new).map_err(|e|e.to_string()));
        if copied.is_err(){let _=std::fs::remove_dir_all(&staging);}
        match copied{Ok(())=>Some(text::get("MIGRATION_COPIED").into()),Err(_)=>Some(text::get("MIGRATION_FAILED").into())}
    }}
}

#[cfg(test)]mod tests {
    use super::*;
    struct Fixture(PathBuf);
    impl Fixture{fn new(label:&str)->Self{let p=std::env::temp_dir().join(format!("ZZTest-Aksera214-{label}-{}",timestamp()));std::fs::create_dir_all(&p).unwrap();Self(p)}}
    impl Drop for Fixture{fn drop(&mut self){std::fs::remove_dir_all(&self.0).expect("test fixture cleanup");}}
    #[test]fn t120_brand_and_binary(){for en in[false,true]{assert_eq!(text::in_language("TITLE",en),"Aksera");assert_eq!(text::in_language("BRAND",en),"Aksera");}assert!(include_str!("../Cargo.toml").contains("name = \"aksera\""));}
    #[test]fn t121_migration_preserves_settings_and_tabs(){let f=Fixture::new("migration");let old=f.0.join("FontEditor");let new=f.0.join("Aksera");std::fs::create_dir(&old).unwrap();let mut s=stage2::Settings::default();s.open_tabs.insert("ZZTest.ufo".into(),vec!["a".into(),"b".into()]);write_settings(&old,&s).unwrap();let before=std::fs::read(old.join("settings.json")).unwrap();assert!(migrate_data(Some(&new),None).is_some());assert!(!old.exists());assert_eq!(std::fs::read(new.join("settings.json")).unwrap(),before);assert!(load_settings(Some(&new)).0.open_tabs.contains_key("ZZTest.ufo"));}
    #[cfg(windows)]#[test]fn t121_locked_rename_copies_preserving_source(){use std::os::windows::fs::OpenOptionsExt;let f=Fixture::new("copy");let old=f.0.join("FontEditor");let new=f.0.join("Aksera");std::fs::create_dir(&old).unwrap();std::fs::write(old.join("settings.json"),b"{}").unwrap();let lock=std::fs::OpenOptions::new().read(true).share_mode(1).open(old.join("settings.json")).unwrap();let msg=migrate_data(Some(&new),None).unwrap();assert_eq!(msg,text::get("MIGRATION_COPIED"));assert!(old.exists());assert_eq!(std::fs::read(new.join("settings.json")).unwrap(),b"{}");drop(lock);}
    #[test]fn t124_zoom_steps_and_anchor_are_exact(){let mut a=EditorApp::default();let rect=Rect::from_min_size(Pos2::ZERO,Vec2::new(800.,600.));let at=Pos2::new(125.,200.);let original=a.font(at,rect);a.zoom_step(true,at,rect);assert!((a.scale-0.67).abs()<0.00001);assert!((a.font(at,rect)-original).hypot()<0.001);a.zoom_step(false,at,rect);assert_eq!(a.scale,0.5);for s in ZOOM_STEPS{assert!(step_zoom(*s,true)>=*s);assert!(step_zoom(*s,false)<=*s);}}
    #[test]fn t126_alt_chord_does_not_trigger_fit(){let mut a=EditorApp::default();a.fit=false;a.canvas_rect=Rect::from_min_size(Pos2::ZERO,Vec2::splat(600.));let ctx=egui::Context::default();let mut input=egui::RawInput::default();input.events.push(egui::Event::Key{key:egui::Key::Num0,physical_key:None,pressed:true,repeat:false,modifiers:egui::Modifiers::COMMAND|egui::Modifiers::ALT});let mut output=ctx.run_ui(input,|ui|a.handle_shortcuts(ui.ctx()));output.textures_delta.clear();assert!(!a.fit);assert_eq!(a.scale,1.);assert_ne!(parse_shortcut("Ctrl+0"),parse_shortcut("Ctrl+Alt+0"));}
    #[test]fn t127_settings_roundtrip_preserves_unrelated_state(){let f=Fixture::new("roundtrip");let mut s=stage2::Settings::default();s.english=Some(true);s.preferences.ui_size=125;s.preferences.coordinates=false;s.open_tabs.insert("ZZTest.ufo".into(),vec!["a".into()]);write_settings(&f.0,&s).unwrap();let(g,w)=load_settings(Some(&f.0));assert!(w.is_none());assert_eq!(g.preferences,s.preferences);assert_eq!(g.open_tabs,s.open_tabs);assert_eq!(g.english,Some(true));}
    #[test]fn t128_autosave_saves_project_and_limits_backups(){let f=Fixture::new("autosave");let mut a=EditorApp::default();a.stage.root=Some(f.0.join("data"));a.path=f.0.join("ZZTest-project.ufo").to_string_lossy().into();a.stage.info.family="ZZTest Family".into();a.stage.info.style="Regular".into();a.save_all().unwrap();a.stage.settings.preferences.autosave=true;a.stage.settings.preferences.backups=2;for width in[620.,640.,660.]{a.edit(|g|g.width=width);a.stage.preference_save_at=std::time::Instant::now()-Duration::from_secs(61);a.preferences_autosave();assert!(!a.file_error,"{}",a.status);assert_eq!(Document::open(Path::new(&a.path)).unwrap().1.width,width);}assert_eq!(std::fs::read_dir(f.0.join("data/backups")).unwrap().count(),2);}
    #[test]fn t129_shortcut_conflict_does_not_mutate(){let mut a=EditorApp::default();assert!(!a.set_shortcut("pen","V"));assert!(a.stage.settings.preferences.shortcuts.is_empty());assert!(a.set_shortcut("pen","Shift+P"));assert_eq!(a.shortcut(commands::command("pen")),"Shift+P");a.stage.settings.preferences.shortcuts.clear();assert_eq!(a.shortcut(commands::command("pen")),"P");}
    #[test]fn t130_corrupt_settings_bytes_preserved(){let f=Fixture::new("corrupt");std::fs::write(f.0.join("settings.json"),b"broken settings").unwrap();let(s,w)=load_settings(Some(&f.0));assert!(w.is_some());assert_eq!(s.preferences,Preferences::default());let backup=std::fs::read_dir(&f.0).unwrap().filter_map(Result::ok).find(|e|e.file_name().to_string_lossy().starts_with("settings.rusak-")).unwrap();assert_eq!(std::fs::read(backup.path()).unwrap(),b"broken settings");write_settings(&f.0,&s).unwrap();assert!(load_settings(Some(&f.0)).1.is_none());}
    #[test]fn t139_close_button_specs(){assert_eq!(text::in_language("WINDOW_CLOSE",false),"Tutup");assert_eq!(text::in_language("WINDOW_CLOSE",true),"Close");let ctx=egui::Context::default();let mut rect=Rect::NOTHING;let mut close_out=ctx.run_ui(egui::RawInput::default(),|ui|{rect=close_button(ui).rect;});assert!(rect.width()>=28.&&rect.height()>=28.);let close_shapes=format!("{:?}",close_out.shapes);close_out.textures_delta.clear();let mut app=EditorApp::default();let mut contour_out=ctx.run_ui(egui::RawInput::default(),|ui|{app.command_ui(ui,"close",true,false,true);});let contour_shapes=format!("{:?}",contour_out.shapes);contour_out.textures_delta.clear();assert_ne!(close_shapes,contour_shapes);}
#[test]fn t138_actions_preserve_undo_and_have_distinct_shapes(){let mut a=EditorApp::default();a.edit(|g|g.contours.push(font_editor_core::rectangle((0.,0.).into(),(100.,200.).into())));a.selection=Some(Target{c:0,n:0,part:Part::Anchor});let original=a.glyph.clone();for id in["smooth","corner","straighten"]{a.glyph=original.clone();if id=="corner"{a.glyph.contours[0].nodes[0].set_smooth(true);}if id=="straighten"{a.glyph.contours[0].nodes[0].outgoing=Some((20.,30.).into());}let before=a.glyph.clone();let count=a.history.counts().0;a.dispatch(id);if a.history.counts().0>count{a.undo();}assert_eq!(a.glyph,before);a.selection=Some(Target{c:0,n:0,part:Part::Anchor});}let ctx=egui::Context::default();let mut shapes=Vec::new();for id in["smooth","corner","straighten","close"]{let mut out=ctx.run_ui(egui::RawInput::default(),|ui|{a.command_ui(ui,id,true,false,true);});shapes.push(format!("{:?}",out.shapes));out.textures_delta.clear();}for i in 0..4{for j in i+1..4{assert_ne!(shapes[i],shapes[j]);}}}
#[test]fn t141_panel_action_icons_distinct_and_undoable(){
    let mut a=EditorApp::default();
    assert!(!a.command_enabled("delete_point"));
    assert!(!a.command_enabled("clear"));
    assert!(!a.command_enabled("close"));
    assert!(!a.command_enabled("reverse"));
    assert!(!a.command_enabled("center"));
    assert!(!a.command_enabled("mirror_h"));
    assert!(!a.command_enabled("mirror_v"));
    assert!(!a.command_enabled("transform"));
    let ctx=egui::Context::default();
    let ids=["smooth","corner","straighten","close","delete_point","clear","reverse","reference_copy","center","mirror_h","mirror_v","transform"];
    let mut shapes=Vec::new();
    for id in ids{
        let mut rect=Rect::NOTHING;
        let mut out=ctx.run_ui(egui::RawInput::default(),|ui|{rect=a.command_ui(ui,id,true,false,true).rect;});
        assert!(rect.width()>=28.&&rect.height()>=28.,"{id} smaller than 28x28: {rect:?}");
        shapes.push(format!("{:?}",out.shapes));
        out.textures_delta.clear();
    }
    for i in 0..shapes.len(){for j in (i+1)..shapes.len(){assert_ne!(shapes[i],shapes[j],"{} and {} share identical shapes",ids[i],ids[j]);}}
    for extra in["open_glyph","insert_component","reset_time"]{
        let mut rect=Rect::NOTHING;
        let mut out=ctx.run_ui(egui::RawInput::default(),|ui|{rect=a.panel_icon_button(ui,extra,extra,true,"").rect;});
        assert!(rect.width()>=28.&&rect.height()>=28.,"{extra} smaller than 28x28");
        let s=format!("{:?}",out.shapes);
        out.textures_delta.clear();
        assert!(shapes.iter().all(|prev|prev!=&s),"{extra} collides with existing icon");
        shapes.push(s);
    }
    // Undo check on delete_point and reverse
    a.edit(|g|g.contours.push(font_editor_core::rectangle((0.,0.).into(),(100.,200.).into())));
    let before=a.glyph.clone();
    a.selection=Some(Target{c:0,n:0,part:Part::Anchor});
    a.dispatch("reverse");
    assert_ne!(a.glyph,before);
    a.undo();
    assert_eq!(a.glyph,before);
    a.selection=Some(Target{c:0,n:0,part:Part::Anchor});
    a.dispatch("delete_point");
    assert_eq!(a.glyph.node_count(),before.node_count()-1);
    a.undo();
    assert_eq!(a.glyph,before);
    // Disabled reason strings exist in both ID and EN
    for key in["NO_SELECTION","NO_OPEN_CONTOUR","NO_SHAPE","NO_REFERENCE_SHAPE","NO_COMPONENT_BASE"]{
        assert!(!text::in_language(key,false).is_empty());
        assert!(!text::in_language(key,true).is_empty());
    }
}
#[test]fn t142_glyph_category_icons_single_row(){
    let mut a=EditorApp::default();
    let expected=[
        ("CAT_TIP_0","Kapital (A–Z)","Uppercase (A–Z)"),
        ("CAT_TIP_1","Huruf kecil (a–z)","Lowercase (a–z)"),
        ("CAT_TIP_2","Angka (0–9)","Figures (0–9)"),
        ("CAT_TIP_3","Tanda baca","Punctuation"),
        ("CAT_TIP_4","Tambahan","Extras"),
    ];
    for (k,id,en) in expected {
        assert_eq!(text::in_language(k,false),id);
        assert_eq!(text::in_language(k,true),en);
    }
    let ctx=egui::Context::default();
    let mut out=ctx.run_ui(egui::RawInput::default(),|ui|{
        ui.set_max_width(208.0);
        a.glyph_map_ui(ui,false);
    });
    out.textures_delta.clear();
    // Verify 5 distinct category char sets exist
    let mut prev=Vec::new();
    for i in 0..5 {
        a.category=i;
        let chars=a.category_chars();
        assert!(!chars.is_empty());
        assert_ne!(chars,prev);
        prev=chars;
    }
}
}
pub fn step_zoom(scale:f32,up:bool)->f32 {
    if up{ZOOM_STEPS.iter().copied().find(|s|*s>scale+0.001).unwrap_or(16.)}
    else{ZOOM_STEPS.iter().copied().rev().find(|s|*s<scale-0.001).unwrap_or(0.1)}
}
pub fn modifier_key(key:egui::Key)->bool{matches!(key,egui::Key::ShiftLeft|egui::Key::ShiftRight|egui::Key::ControlLeft|egui::Key::ControlRight|egui::Key::AltLeft|egui::Key::AltRight|egui::Key::SuperLeft|egui::Key::SuperRight)}
pub fn captured_key(events:&[egui::Event])->Option<(egui::Key,egui::Modifiers)>{events.iter().find_map(|e|if let egui::Event::Key{key,modifiers,pressed:true,repeat:false,..}=e{if modifier_key(*key){None}else{Some((*key,*modifiers))}}else{None})}
pub fn parse_shortcut(s:&str)->Option<(egui::Modifiers,egui::Key)> {
    let mut mods=egui::Modifiers::NONE;
    if s.contains("Ctrl+"){mods|=egui::Modifiers::COMMAND;}if s.contains("Shift+"){mods|=egui::Modifiers::SHIFT;}if s.contains("Alt+"){mods|=egui::Modifiers::ALT;}
    let name=if s.ends_with('+'){"+"}else{s.rsplit('+').next()?};
    let key=match name {"="=>egui::Key::Equals,"-"=>egui::Key::Minus,"+"=>egui::Key::Plus,","=>egui::Key::Comma,"0"=>egui::Key::Num0,"1"=>egui::Key::Num1,"2"=>egui::Key::Num2,"3"=>egui::Key::Num3,_=>egui::Key::from_name(name)?};if modifier_key(key){return None;}Some((mods,key))
}
pub fn chord(key:egui::Key,m:egui::Modifiers)->String{format!("{}{}{}{}",if m.ctrl||m.command{"Ctrl+"}else{""},if m.alt{"Alt+"}else{""},if m.shift{"Shift+"}else{""},key.name())}
impl EditorApp {
    pub fn view_toggle(&mut self,ui:&mut egui::Ui,key:&str,icon:&str,guides:bool){
        let active=if guides{self.guides_visible}else{self.fill};
        let response=ui.add(egui::Button::new(egui::RichText::new(icon).size(18.)).selected(active).min_size(Vec2::splat(28.)));
        response.widget_info(||egui::WidgetInfo::labeled(egui::Role::CheckBox,true,text::get(key)));
        if response.hovered(){self.stage.hovered=Some(if guides{"toggle_guides"}else{"toggle_fill"});}if response.on_hover_text(text::get(key)).clicked(){if guides{self.guides_visible=!active;}else{self.fill=!active;}}
    }
    pub fn save_status_icon(&mut self,ui:&mut egui::Ui){
        use egui_phosphor::regular as ico;
        let busy=self.stage.save_requested;
        let (icon,key)=if !self.stage.save_error.is_empty(){(ico::WARNING,"SAVE_FAILED")}else if busy{(ico::SPINNER,"SAVE_BUSY")}else if self.dirty(){(ico::CIRCLE,"CHANGED")}else{(ico::CHECK,"CLEAN")};
        let response=ui.add(egui::Button::new(egui::RichText::new(icon).size(18.)).min_size(Vec2::splat(28.)));
        response.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,true,text::get(key)));
        if response.on_hover_text(format!("{} · Ctrl+S",text::get(key))).clicked(){if !self.stage.save_error.is_empty(){self.stage.settings_error=self.stage.save_error.clone();self.stage.help=Some("save");}else{self.dispatch("save");}}
        if busy{ui.ctx().request_repaint_after(Duration::from_millis(100));}
    }
    pub fn panel_icon_button(&self,ui:&mut egui::Ui,icon_id:&str,title:&str,enabled:bool,disabled_reason:&str)->egui::Response{
        let r=ui.add_enabled(enabled,egui::Button::new(" ").min_size(Vec2::splat(28.)));
        self.action_geometry(ui,&r,icon_id,enabled);
        r.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,enabled,title));
        if enabled{r.on_hover_text(title)}else if disabled_reason.is_empty(){r}else{r.on_disabled_hover_text(format!("{title}\n{disabled_reason}"))}
    }
    pub fn action_geometry(&self,ui:&egui::Ui,r:&egui::Response,id:&str,enabled:bool){
        let p=ui.painter();let center=r.rect.center();
        let base_col=if enabled{ui.visuals().text_color()}else{ui.visuals().weak_text_color()};
        let col=if id=="clear"&&enabled&&r.hovered(){ui.visuals().error_fg_color}else{base_col};
        let stroke=Stroke::new(1.35,col);let v=|x:f32,y:f32|center+Vec2::new(x,y);
        match id{
            "smooth"=>{p.line_segment([v(-9.,0.),v(9.,0.)],stroke);p.circle_filled(center,3.,col);p.circle_stroke(v(-9.,0.),1.5,stroke);p.circle_stroke(v(9.,0.),1.5,stroke);},
            "corner"=>{p.line_segment([v(-8.,6.),center],stroke);p.line_segment([center,v(8.,-6.)],stroke);p.rect_filled(Rect::from_center_size(center,Vec2::splat(5.)),0.,col);p.line_segment([center,v(8.,5.)],stroke);},
            "straighten"=>{p.line_segment([v(-8.,4.),v(8.,-4.)],stroke);for pt in[v(-8.,4.),v(8.,-4.)]{p.rect_filled(Rect::from_center_size(pt,Vec2::splat(4.)),0.,col);}},
            "delete_point"=>{p.circle_filled(v(-3.5,1.),3.4,col);p.line_segment([v(1.5,-3.),v(7.5,-3.)],Stroke::new(1.6,col));},
            "clear"=>{p.rect_stroke(Rect::from_center_size(center,Vec2::new(13.,14.)),1.5,stroke,egui::StrokeKind::Middle);p.line_segment([v(-7.,7.),v(7.,-7.)],Stroke::new(1.5,col));},
            "reverse"=>{
                let rad=6.5;
                let arc=|from_deg:f32,to_deg:f32|{let pts:Vec<Pos2>=(0..=8).map(|i|{let a=(from_deg+(to_deg-from_deg)*(i as f32/8.)).to_radians();v(rad*a.cos(),rad*a.sin())}).collect();p.add(egui::Shape::line(pts,stroke));};
                arc(-155.,-25.);arc(25.,155.);
                // Top-right arrow pointing down-right
                p.line_segment([v(6.0,-2.8),v(6.8,-6.6)],stroke);
                p.line_segment([v(6.0,-2.8),v(2.6,-4.2)],stroke);
                // Bottom-left arrow pointing up-left
                p.line_segment([v(-6.0,2.8),v(-6.8,6.6)],stroke);
                p.line_segment([v(-6.0,2.8),v(-2.6,4.2)],stroke);
            },
            "reference_copy"=>{
                p.rect_stroke(Rect::from_center_size(v(-2.2,2.0),Vec2::new(9.5,10.5)),1.0,stroke,egui::StrokeKind::Middle);
                p.line_segment([v(-2.0,-5.5),v(6.5,-5.5)],stroke);
                p.line_segment([v(6.5,-5.5),v(6.5,3.5)],stroke);
                p.line_segment([v(-2.0,-5.5),v(-2.0,-3.2)],stroke);
                p.line_segment([v(6.5,3.5),v(2.8,3.5)],stroke);
            },
            "center"=>{
                p.line_segment([v(0.,-8.),v(0.,8.)],Stroke::new(1.0,col));
                p.rect_filled(Rect::from_center_size(center,Vec2::new(6.,9.)),1.0,col);
                p.line_segment([v(-8.,0.),v(-4.5,0.)],stroke);
                p.line_segment([v(8.,0.),v(4.5,0.)],stroke);
            },
            "mirror_h"=>{
                p.line_segment([v(0.,-7.5),v(0.,7.5)],Stroke::new(1.1,col));
                p.add(egui::Shape::convex_polygon(vec![v(-2.5,-5.5),v(-2.5,5.5),v(-8.,2.5)],col,Stroke::NONE));
                p.add(egui::Shape::closed_line(vec![v(2.5,-5.5),v(2.5,5.5),v(8.,2.5)],stroke));
            },
            "mirror_v"=>{
                p.line_segment([v(-7.5,0.),v(7.5,0.)],Stroke::new(1.1,col));
                p.add(egui::Shape::convex_polygon(vec![v(-5.5,-2.5),v(5.5,-2.5),v(2.5,-8.)],col,Stroke::NONE));
                p.add(egui::Shape::closed_line(vec![v(-5.5,2.5),v(5.5,2.5),v(2.5,8.)],stroke));
            },
            "transform"=>{
                p.add(egui::Shape::closed_line(vec![v(-4.,-6.5),v(7.,-6.5),v(4.,6.5),v(-7.,6.5)],stroke));
                for pt in[v(-4.,-6.5),v(7.,-6.5),v(4.,6.5),v(-7.,6.5)]{p.rect_filled(Rect::from_center_size(pt,Vec2::splat(2.8)),0.,col);}
            },
            "open_glyph"=>{
                p.rect_stroke(Rect::from_center_size(v(-1.5,1.5),Vec2::splat(11.)),1.0,stroke,egui::StrokeKind::Middle);
                p.line_segment([v(-1.5,1.5),v(6.5,-6.5)],Stroke::new(1.5,col));
                p.line_segment([v(6.5,-6.5),v(2.5,-6.5)],stroke);
                p.line_segment([v(6.5,-6.5),v(6.5,-2.5)],stroke);
            },
            "insert_component"=>{
                p.add(egui::Shape::closed_line(vec![v(-2.,-6.5),v(3.5,-1.),v(-2.,4.5),v(-7.5,-1.)],stroke));
                p.line_segment([v(3.5,4.5),v(8.5,4.5)],Stroke::new(1.4,col));
                p.line_segment([v(6.,2.),v(6.,7.)],Stroke::new(1.4,col));
            },
            "reset_time"=>{
                let rad=6.0;
                let pts:Vec<Pos2>=(0..=14).map(|i|{let a=(-40.+290.*(i as f32/14.)).to_radians();v(rad*a.cos(),rad*a.sin())}).collect();
                p.add(egui::Shape::line(pts,stroke));
                p.line_segment([v(4.6,-3.8),v(4.6,-7.2)],stroke);
                p.line_segment([v(4.6,-3.8),v(1.2,-3.8)],stroke);
            },
            _=>{p.line_segment([v(-7.,6.),v(-7.,-6.)],stroke);p.line_segment([v(-7.,-6.),v(7.,-6.)],stroke);p.line_segment([v(7.,-6.),v(7.,6.)],stroke);p.line_segment([v(7.,6.),v(-7.,6.)],Stroke::new(2.,col));p.circle_filled(v(-7.,6.),2.5,col);}
        }
    }
    pub fn shortcut(&self,c:&commands::Command)->String{self.stage.settings.preferences.shortcuts.get(c.id).cloned().unwrap_or_else(||c.shortcut.into())}
    pub fn set_shortcut(&mut self,id:&str,value:&str)->bool {
        let Some(parsed)=parse_shortcut(value)else{return false};
        if commands::COMMANDS.iter().any(|c|c.id!=id&&parse_shortcut(&self.shortcut(c))==Some(parsed)){return false;}
        self.stage.settings.preferences.shortcuts.insert(id.into(),value.into());true
    }
    pub fn apply_preferences(&mut self,ctx:&egui::Context){
        self.stage.settings.preferences.normalize();let s=&self.stage.settings.preferences;
        self.snap.grid=s.grid;self.snap.metrics=s.metrics;self.snap.guides=s.guides;self.snap.step=s.grid_step;
        ctx.options_mut(|o|o.zoom_with_keyboard=false);ctx.set_zoom_factor(s.ui_size as f32/100.);
        if let Some(d)=self.stage.settings.dark{self.dark=d;}else{self.dark=ctx.system_theme()==Some(egui::Theme::Dark);}
        Self::theme(ctx,self.dark);
        self.system_guide.set_font(&s.guide_font);
    }
    pub fn zoom_to(&mut self,scale:f32,at:Pos2,rect:Rect){self.zoom(scale/self.scale,at,rect);}
    pub fn zoom_step(&mut self,up:bool,at:Pos2,rect:Rect){self.zoom_to(step_zoom(self.scale,up),at,rect);}
    pub fn zoom_box(&mut self,ui:&egui::Ui,response:&egui::Response,rect:Rect,alt:bool){
        if !matches!(self.tool,Tool::Zoom|Tool::ZoomOut){self.stage.zoom_start=None;return;}
        let up=(self.tool==Tool::Zoom)^alt;
        if response.hovered(){ui.ctx().set_cursor_icon(if up{egui::CursorIcon::ZoomIn}else{egui::CursorIcon::ZoomOut});}
        if up&&response.drag_started_by(egui::PointerButton::Primary){self.stage.zoom_start=ui.ctx().input(|i|i.pointer.press_origin());}
        if let(Some(a),Some(b))=(self.stage.zoom_start,ui.ctx().pointer_interact_pos()){
            let area=Rect::from_two_pos(a,b);ui.painter().rect_stroke(area,0.,ui.visuals().selection.stroke,egui::StrokeKind::Inside);
            if response.drag_stopped_by(egui::PointerButton::Primary){if area.width()>5.&&area.height()>5.{let point=self.font(area.center(),rect);let target=(self.scale*(rect.width()/area.width()).min(rect.height()/area.height())).clamp(0.08,16.);self.scale=target;self.pan=Vec2::new(rect.width()*0.5-point.x as f32*target,-rect.height()*0.5+point.y as f32*target);}self.stage.zoom_start=None;}
        }
    }
    pub fn preferences_autosave(&mut self){
        let p=&self.stage.settings.preferences;
        if !p.autosave||self.stage.tour_active||self.stage.recovery||self.path.is_empty()||!self.dirty()||self.stage.preference_save_at.elapsed()<Duration::from_secs(p.interval*60){return;}
        self.stage.preference_save_at=std::time::Instant::now();
        let backups=p.backups;
        let result=(||->Result<(),String>{
            if backups>0{let root=self.stage.root.as_ref().ok_or_else(||text::DATA_ROOT_ERROR().to_string())?.join("backups");std::fs::create_dir_all(&root).map_err(|e|e.to_string())?;copy_tree(Path::new(&self.path),&root.join(format!("project-{}.ufo",timestamp())))?;
                let mut entries=std::fs::read_dir(&root).map_err(|e|e.to_string())?.filter_map(Result::ok).filter(|e|e.file_name().to_string_lossy().starts_with("project-")).collect::<Vec<_>>();entries.sort_by_key(|e|e.file_name());let excess=entries.len().saturating_sub(backups);for e in entries.into_iter().take(excess){std::fs::remove_dir_all(e.path()).map_err(|e|e.to_string())?;}
            }self.save_all()
        })();match result{Ok(())=>self.notify(text::AUTOSAVED()),Err(e)=>self.fail(e)}
    }
    pub fn preferences_ui(&mut self,ctx:&egui::Context){
        if !self.stage.preferences_open{return;}
        let before=serde_json::to_vec(&self.stage.settings).unwrap();let old_font=self.stage.settings.preferences.guide_font.clone();
        let modal=egui::Modal::new(egui::Id::unique("settings")).show(ctx,|ui|{
            ui.set_width(720.);ui.set_min_height(500.);
            ui.horizontal(|ui|{ui.heading(text::get("SETTINGS"));ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{if close_button(ui).clicked(){self.stage.preferences_open=false;}});});ui.separator();
            ui.horizontal_top(|ui|{
                ui.vertical(|ui|{ui.set_width(155.);ui.add(egui::TextEdit::singleline(&mut self.stage.preferences_search).desired_width(150.).hint_text(text::SEARCH_COMMAND()));for(i,key)in["GENERAL","APPEARANCE","SAVING","CANVAS","SHORTCUTS","AI","UPDATES"].iter().enumerate(){if text::get(key).to_lowercase().contains(&self.stage.preferences_search.to_lowercase())&&ui.selectable_label(self.stage.preferences_section==i,text::get(key)).clicked(){self.stage.preferences_section=i;}}});
                ui.separator();ui.vertical(|ui|{ui.set_width(525.);egui::ScrollArea::vertical().max_height(410.).show(ui,|ui|{
                    match self.stage.preferences_section {
                        0=>{
                            ui.label(text::LANGUAGE());ui.horizontal(|ui|{if ui.selectable_label(!text::english(),"Indonesia").clicked(){self.set_language(false);}if ui.selectable_label(text::english(),"English").clicked(){self.set_language(true);}});
                            ui.label(text::get("START_MODE"));let p=&mut self.stage.settings.preferences;
                            for(i,key)in["EASY","PRO","LAST_USED"].iter().enumerate(){ui.radio_value(&mut p.startup_mode,i as u8,text::get(key));}
                            ui.checkbox(&mut p.reopen,text::get("REOPEN_LAST"));if ui.button(text::get("RESTART")).clicked(){self.stage.preferences_open=false;self.start_tour(true);}
                        },
                        1=>{ui.label(text::get("APPEARANCE"));ui.horizontal(|ui|{ui.selectable_value(&mut self.stage.settings.dark,Some(false),text::LIGHT());ui.selectable_value(&mut self.stage.settings.dark,Some(true),text::DARK());ui.selectable_value(&mut self.stage.settings.dark,None,text::get("SYSTEM_THEME"));});let p=&mut self.stage.settings.preferences;ui.label(text::get("UI_SIZE"));ui.horizontal(|ui|{for n in[90,100,110,125]{ui.selectable_value(&mut p.ui_size,n,format!("{n}%"));}});ui.checkbox(&mut self.stage.settings.layout.rulers,text::RULERS());ui.checkbox(&mut p.coordinates,text::get("COORDINATES"));},
                        2=>{let p=&mut self.stage.settings.preferences;ui.checkbox(&mut p.autosave,text::get("AUTO_SAVE"));ui.label(text::get("AUTO_INTERVAL"));ui.horizontal(|ui|{for n in[1,2,5,10]{ui.selectable_value(&mut p.interval,n,format!("{n} {}",text::get("MINUTES")));}});ui.label(text::get("BACKUP_COUNT"));ui.add(egui::DragValue::new(&mut p.backups).range(0..=10));},
                        3=>{let pro=self.stage.settings.pro;let p=&mut self.stage.settings.preferences;ui.label(text::STEP());ui.add(egui::DragValue::new(&mut p.grid_step).range(1.0..=200.0));ui.checkbox(&mut p.grid,text::GRID());ui.checkbox(&mut p.metrics,text::METRICS());ui.checkbox(&mut p.guides,text::GUIDES());
                            ui.label(text::get("GUIDE_FONT"));egui::ComboBox::from_id_salt("guide-font").selected_text(&p.guide_font).show_ui(ui,|ui|{for name in guide::installed_fonts(){ui.selectable_value(&mut p.guide_font,name.clone(),name);}});
                            ui.label(text::get("OVERSHOOT_WIDTH"));ui.add(egui::DragValue::new(&mut p.overshoot).range(0.0..=10.0).suffix("%"));if pro{ui.label(text::get("POINT_SIZE"));ui.add(egui::DragValue::new(&mut p.point_size).range(2.0..=10.0));ui.label(text::get("HANDLE_SIZE"));ui.add(egui::DragValue::new(&mut p.handle_size).range(2.0..=8.0));}
                        },
                        4=>{ui.add(egui::TextEdit::singleline(&mut self.stage.shortcut_search).hint_text(text::SEARCH_COMMAND()));if self.stage.shortcut_error{ui.colored_label(ui.visuals().error_fg_color,text::get("SHORTCUT_CONFLICT"));}if self.stage.shortcut_capture.is_some(){ui.label(text::get("SHORTCUT_CAPTURE"));}
                            for c in commands::COMMANDS.iter().filter(|c|commands::available(c,self.stage.settings.pro)&&commands::plain(c.key).to_lowercase().contains(&self.stage.shortcut_search.to_lowercase())){let shortcut=self.shortcut(c);ui.horizontal(|ui|{ui.add_sized([210.,24.],egui::Label::new(commands::plain(c.key)));if ui.add_enabled(self.stage.settings.pro,egui::Button::new(if shortcut.is_empty(){"-"}else{&shortcut})).clicked(){self.stage.shortcut_capture=Some(c.id.into());self.stage.shortcut_error=false;}});}
                            if ui.add_enabled(self.stage.settings.pro,egui::Button::new(text::get("RESET_ALL"))).clicked(){self.stage.settings.preferences.shortcuts.clear();self.stage.shortcut_capture=None;self.stage.shortcut_error=false;}
                        }
                        5=>{self.ai_settings_ui(ui);}
                        _=>{self.update_settings_ui(ui);}
                    }
                    ui.separator();if self.stage.preferences_section < 5 && ui.button(text::get("RESET_SECTION")).clicked(){let d=Preferences::default();let p=&mut self.stage.settings.preferences;match self.stage.preferences_section{0=>{p.startup_mode=d.startup_mode;p.reopen=d.reopen;self.stage.settings.english=Some(stage2::windows_english());text::set_english(self.stage.settings.english.unwrap());},1=>{p.ui_size=d.ui_size;p.coordinates=d.coordinates;self.stage.settings.dark=None;self.stage.settings.layout.rulers=true;},2=>{p.autosave=d.autosave;p.interval=d.interval;p.backups=d.backups;},3=>{p.grid=d.grid;p.metrics=d.metrics;p.guides=d.guides;p.grid_step=d.grid_step;p.guide_font=d.guide_font;p.overshoot=d.overshoot;p.point_size=d.point_size;p.handle_size=d.handle_size;},_=>{if self.stage.settings.pro{p.shortcuts.clear();}}}}
                });});
            });
        });
        if let Some(id)=self.stage.shortcut_capture.clone(){let event=ctx.input(|i|captured_key(&i.events));if let Some((key,m))=event{if key==egui::Key::Escape{self.stage.shortcut_capture=None;}else{let value=chord(key,m);if self.set_shortcut(&id,&value){self.stage.shortcut_capture=None;self.stage.shortcut_error=false;}else{self.stage.shortcut_error=true;}}}}
        else if modal.should_close(){self.stage.preferences_open=false;}
        if before!=serde_json::to_vec(&self.stage.settings).unwrap(){self.apply_preferences(ctx);if old_font!=self.stage.settings.preferences.guide_font{self.system_guide.set_font(&self.stage.settings.preferences.guide_font);}if !self.stage.settings_read_only{if let Some(root)=&self.stage.root{if let Err(e)=write_settings(root,&self.stage.settings){self.stage.settings_error=e.clone();self.fail(e);}}}}
    }
}

#[cfg(test)]mod modifier_capture_tests{use super::*;#[test]fn t129_modifier_press_waits_for_the_actual_key(){let event=|key|egui::Event::Key{key,physical_key:None,pressed:true,repeat:false,modifiers:egui::Modifiers::COMMAND};assert!(captured_key(&[event(egui::Key::ControlLeft)]).is_none());let(key,m)=captured_key(&[event(egui::Key::ControlLeft),event(egui::Key::O)]).unwrap();assert_eq!(chord(key,m),"Ctrl+O");assert!(parse_shortcut("ControlLeft").is_none());}}
