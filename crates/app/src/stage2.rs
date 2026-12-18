use super::*;
use serde::{Serialize,Deserialize};
use std::time::{Instant,Duration};
#[derive(Clone,Default,Serialize,Deserialize)]
#[serde(default)]
pub struct Settings{pub preferences:preferences::Preferences,pub english:Option<bool>,pub pro:bool,pub dark:Option<bool>,pub last_path:Option<String>,pub tour_status:String,pub tour_step:usize,pub layout:layout::Layout,pub open_tabs:BTreeMap<String,Vec<String>>,pub active_tabs:BTreeMap<String,String>}
pub struct Stage{pub save_requested:bool,pub save_error:String,pub settings_read_only:bool,pub preference_save_at:Instant,pub preferences_open:bool,pub preferences_section:usize,pub preferences_search:String,pub shortcut_search:String,pub shortcut_capture:Option<String>,pub shortcut_error:bool,pub settings_error:String,pub zoom_start:Option<Pos2>,
 pub title_english:Option<bool>,pub held_info:Option<Info>,pub held_history:Option<(Vec<(Project,Project)>,Vec<(Project,Project)>)>,pub last_key:String,pub project_past:Vec<(Project,Project)>,pub project_future:Vec<(Project,Project)>,
 pub settings:Settings,pub root:Option<PathBuf>,pub metadata_dirty:bool,pub tab:usize,pub search:String,pub palette:bool,pub query:String,pub help:Option<&'static str>,pub hovered:Option<&'static str>,
 pub popup:Option<&'static str>,pub name:String,pub character:String,pub base:String,pub accent:String,pub rename:String,pub error:String,pub next_path:Option<String>,pub info:Info,
 pub autosave:Instant,pub recovery:bool,pub welcome:bool,pub tour_active:bool,pub held:Option<Project>,pub ai_undo_depth:usize,pub mode_chosen:bool,pub centered:bool,pub lesson:bool,
 pub overview:bool,pub tabs:Vec<String>,pub dock_gen:u32,pub sections:BTreeMap<&'static str,Rect>,pub cursor:Option<(f64,f64)>,pub status_at:Instant,pub tour_satisfied:bool,pub tour_scroll:bool,
 pub measure_line:Option<(Point,Point)>,pub live_mirror:bool,pub overshoot_visible:bool,pub mirror_partner:Option<(usize,usize)>,
 pub compare_source:u8,pub compare_glyph:String,pub compare_visible:bool,
}
impl Default for Stage{fn default()->Self{Self{save_requested:false,save_error:String::new(),settings_read_only:false,preference_save_at:Instant::now(),preferences_open:false,preferences_section:0,preferences_search:String::new(),shortcut_search:String::new(),shortcut_capture:None,shortcut_error:false,settings_error:String::new(),zoom_start:None,title_english:None,held_info:None,held_history:None,last_key:String::new(),project_past:vec![],project_future:vec![],settings:Settings::default(),root:None,metadata_dirty:false,tab:0,search:String::new(),palette:false,query:String::new(),help:None,hovered:None,popup:None,name:String::new(),character:String::new(),base:String::new(),accent:String::new(),rename:String::new(),error:String::new(),next_path:None,info:Info::default(),autosave:Instant::now(),recovery:false,welcome:false,tour_active:false,held:None,ai_undo_depth:0,mode_chosen:false,centered:false,lesson:false,overview:false,tabs:vec![],dock_gen:0,sections:BTreeMap::new(),cursor:None,status_at:Instant::now(),tour_satisfied:false,tour_scroll:false,measure_line:None,live_mirror:false,overshoot_visible:false,mirror_partner:None,compare_source:0,compare_glyph:String::new(),compare_visible:true,}}}
#[derive(Clone)]
pub struct Project{pub doc:Document,pub glyph:Glyph,pub saved:Glyph,pub history:History,pub buffers:BTreeMap<String,GlyphBuffer>,pub name:String,pub path:String,pub metadata_dirty:bool}
#[derive(Clone,Default,PartialEq,Serialize,Deserialize)]
pub struct Info{pub full_name:String,pub family:String,pub style:String,pub copyright:String,pub major:i32,pub minor:u32,pub upm:u32,pub metrics:[f64;4],pub weight:u32,pub hhea:[i32;3],pub gasp:u32,pub gasp_grid:bool,pub gasp_gray:bool}
impl Info{
 pub fn load(d:&Document)->Self{let f=&d.font.font_info;Self{full_name:f.postscript_full_name.clone().unwrap_or_default(),family:f.family_name.clone().unwrap_or_default(),style:f.style_name.clone().unwrap_or_else(||"Regular".into()),copyright:f.copyright.clone().unwrap_or_default(),major:f.version_major.unwrap_or(1)as i32,minor:f.version_minor.unwrap_or(0)as u32,upm:f.units_per_em.map(|v|v.as_f64()).unwrap_or(1000.)as u32,metrics:[f.ascender.unwrap_or(800.),f.cap_height.unwrap_or(700.),f.x_height.unwrap_or(500.),f.descender.map(f64::from).unwrap_or(-200.)],weight:f.open_type_os2_weight_class.unwrap_or(400)as u32,hhea:[f.open_type_hhea_ascender.unwrap_or(800)as i32,f.open_type_hhea_descender.unwrap_or(-200)as i32,f.open_type_hhea_line_gap.unwrap_or(0)as i32],gasp:d.gasp().0,gasp_grid:d.gasp().1,gasp_gray:d.gasp().2}}
 pub fn apply(&self,d:&mut Document,pro:bool)->Result<(),String>{if self.family.trim().is_empty()||self.style.trim().is_empty(){return Err(text::REQUIRED_ERROR().into());}let[a,c,x,de]=self.metrics;if !(de<0.&&0.<x&&x<=c&&c<=a)||!(16..=16384).contains(&self.upm){return Err(text::METRIC_ERROR().into());}let mut next=d.clone();if pro{next.set_gasp(self.gasp,self.gasp_grid,self.gasp_gray)?;}let f=&mut next.font.font_info;f.postscript_full_name=Some(if self.full_name.trim().is_empty(){format!("{} {}",self.family.trim(),self.style.trim())}else{self.full_name.trim().into()});f.family_name=Some(self.family.trim().into());f.style_name=Some(self.style.trim().into());f.copyright=Some(self.copyright.clone());f.version_major=Some(self.major as i32);f.version_minor=Some(self.minor as u32);f.units_per_em=Some(self.upm.into());f.ascender=Some(a);f.cap_height=Some(c);f.x_height=Some(x);f.descender=Some(de);if pro{f.open_type_os2_weight_class=Some(self.weight as u32);f.open_type_hhea_ascender=Some(self.hhea[0]as i32);f.open_type_hhea_descender=Some(self.hhea[1]as i32);f.open_type_hhea_line_gap=Some(self.hhea[2]as i32);}*d=next;Ok(())}
}
impl EditorApp{
 pub fn stage_init(&mut self){
  let test=std::env::args_os().collect::<Vec<_>>().windows(2).find(|a|a[0]=="--zztest-data").map(|a|PathBuf::from(&a[1]));
  let root=data_root(test.as_deref(),std::env::var_os("APPDATA").map(PathBuf::from),std::env::var_os("LOCALAPPDATA").map(PathBuf::from));
  let migration=preferences::migrate_data(root.as_deref(),test.as_deref());
  let (settings,settings_warning)=preferences::load_settings(root.as_deref());
  self.stage.settings_read_only=settings_warning.as_deref()==Some(text::get("SETTINGS_BACKUP_ERROR"));self.stage.settings=settings;self.stage.settings.preferences.normalize();if self.stage.settings.preferences.startup_mode<2{self.stage.settings.pro=self.stage.settings.preferences.startup_mode==1;}let mut recover_error=None;if let Some(path)=&self.stage.settings.last_path{if let Err(e)=font_editor_io::recover_transaction(std::path::Path::new(path)){recover_error=Some(e);}}self.stage.root=root.clone();
  if self.stage.settings.english.is_none(){self.stage.settings.english=Some(windows_english());}text::set_english(self.stage.settings.english.unwrap());self.notify(text::READY());if let Some(dark)=self.stage.settings.dark{self.dark=dark;}
  self.stage.welcome=self.stage.settings.tour_status.is_empty();self.stage.recovery=root.as_ref().is_some_and(|r|r.join("recovery.ufo").exists());self.stage.info=Info::load(&self.document);self.stage.settings.layout.normalize();self.restore_tabs(false);self.ai_init();if self.stage.settings.preferences.reopen{if let Some(path)=self.stage.settings.last_path.clone(){if PathBuf::from(&path).is_dir(){self.stage.next_path=Some(path);self.perform(Pending::Open);}}}if test.is_some(){let args:Vec<String>=std::env::args().collect();if let Some(ws)=args.windows(2).find(|a|a[0]=="--zztest-workspace").map(|a|a[1].as_str()){if ws=="spacing"{self.sync_kerning_from_doc();self.stage.tab=2;self.stage.welcome=false;}}if let Some(dock)=args.windows(2).find(|a|a[0]=="--zztest-dock").map(|a|a[1].as_str()){self.stage.welcome=false;self.stage.settings.layout.dock=true;self.check.panel_visible=true;match dock{"check"=>{self.check.dock_tab=0;self.run_check_now();},"cleanup"=>{self.check.dock_tab=1;},"style"=>{self.check.dock_tab=2;},"thickness"=>{self.stage.settings.pro=true;self.check.thickness_map=true;self.check.dock_tab=0;self.run_check_now();},_=>{}}}if let Some(txt)=args.windows(2).find(|a|a[0]=="--zztest-spacing-text").map(|a|a[1].clone()){self.spacing.text=txt;}if let Some(lang)=args.windows(2).find(|a|a[0]=="--zztest-lang").map(|a|a[1].as_str()){let en=lang=="en";self.stage.settings.english=Some(en);self.status=text::translated(&self.status,en);self.stage.error=text::translated(&self.stage.error,en);text::set_english(en);}if let Some(th)=args.windows(2).find(|a|a[0]=="--zztest-theme").map(|a|a[1].as_str()){let dk=th=="dark";self.stage.settings.dark=Some(dk);self.dark=dk;}if args.iter().any(|a|a=="--zztest-settings-ai"){self.stage.welcome=false;self.stage.preferences_open=true;self.stage.preferences_section=5;}
if args.iter().any(|a|a=="--zztest-settings-updates"){self.stage.welcome=false;self.stage.preferences_open=true;self.stage.preferences_section=6;}
if let Some(st)=args.windows(2).find(|a|a[0]=="--zztest-update-state").map(|a|a[1].as_str()){
    self.stage.welcome=false;
    let fake_info = |has_update: bool| super::updater::UpdateInfo {
        current_version: "0.6.4".into(),
        latest_version: if has_update { "0.6.5".into() } else { "0.6.4".into() },
        tag_name: if has_update { "v0.6.5".into() } else { "v0.6.4".into() },
        has_update,
        release_notes: if text::english() {
            "Add automatic update checker and SHA-256 verified downloads for installed and portable builds.".into()
        } else {
            "Menambahkan pemeriksa pembaruan otomatis dan verifikasi SHA-256 untuk versi terpasang dan portabel.".into()
        },
        release_url: super::updater::GITHUB_RELEASES_WEB.into(),
        installed_mode: true,
        asset: Some(super::updater::ReleaseAsset {
            name: "Aksera_0.6.5_x64-setup.exe".into(),
            browser_download_url: "https://github.com/Finarfin12/aksera/releases/download/v0.6.5/Aksera_0.6.5_x64-setup.exe".into(),
            size: 15_000_000,
        }),
        sha256_url: Some("https://github.com/Finarfin12/aksera/releases/download/v0.6.5/SHA256SUMS.txt".into()),
    };
    match st {
        "uptodate" => { self.stage.preferences_open=true; self.stage.preferences_section=6; self.update.info = Some(fake_info(false)); }
        "available" => { self.stage.preferences_open=true; self.stage.preferences_section=6; self.update.info = Some(fake_info(true)); }
        "downloading" => { self.stage.preferences_open=true; self.stage.preferences_section=6; self.update.info = Some(fake_info(true)); self.update.downloading = true; self.update.progress = (6_400_000, 15_000_000); }
        "error" => { self.stage.preferences_open=true; self.stage.preferences_section=6; self.update.error = Some(super::updater::UpdateError::new(super::updater::UpdateErrorKind::Network, "offline").user_message(text::english()).into()); }
        "banner" => { self.update.banner_version = Some("0.6.5".into()); }
        _ => {}
    }
}if args.iter().any(|a|a=="--zztest-export-dialog"){self.stage.welcome=false;self.stage.info.family="ZZTest Sans".into();self.stage.info.style="Regular".into();self.open_export_dialog();}if let Some(p)=args.windows(2).find(|a|a[0]=="--zztest-svg-dialog").map(|a|PathBuf::from(&a[1])){self.stage.welcome=false;self.stage.recovery=false;self.load_svg_from_path(p);}if let Some(p)=args.windows(2).find(|a|a[0]=="--zztest-open-font").map(|a|PathBuf::from(&a[1])){self.stage.welcome=false;self.stage.recovery=false;self.load_font_source(p);}if args.iter().any(|a|a=="--zztest-export-preflight"){self.stage.welcome=false;let report=self.run_preflight_on_current();self.export.preflight=Some(report);self.export.preflight_open=true;}if args.iter().any(|a|a=="--zztest-ai-activity"){self.stage.welcome=false;self.ai.activity_panel_open=true;let en=text::english();let sum1=if en{"Read glyph A"}else{"Baca glyph A"};let sum2=if en{"Set kerning (26 pairs, A/V -40)"}else{"Atur kerning (26 pasang, A/V -40)"};self.ai_log_activity("get_glyph",sum1,"OK",0);self.ai_log_activity("set_kerning",sum2,text::get("AI_ALLOW"),140);}if args.iter().any(|a|a=="--zztest-ai-permission"){self.stage.welcome=false;let (tx,_)=std::sync::mpsc::channel();let en=text::english();let pairs_vec:Vec<serde_json::Value>=(0..26).map(|i|serde_json::json!({"left":((b'A'+(i as u8)) as char).to_string(),"right":"V","value":-40})).collect();let args=serde_json::json!({"pairs":pairs_vec});let sum=super::ai_ui::localized_tool_action_summary("set_kerning",&args,en);self.ai.pending_permission=Some(super::ai_ui::PendingPermission{tool:"set_kerning".into(),arguments:args,summary:sum,before_preview:"A/V: 0\nT/o: 0\nL/T: 0".into(),after_preview:"A/V: -40\nT/o: -25\nL/T: -30".into(),origin:super::ai_ui::PendingOrigin::Mcp(tx)});}if let Some(perm)=args.windows(2).find(|a|a[0]=="--zztest-ai-perm").map(|a|a[1].as_str()){self.ai_permission=match perm{"read"=>font_editor_agent::PermissionLevel::ReadOnly,"ask"=>font_editor_agent::PermissionLevel::Ask,"auto"=>font_editor_agent::PermissionLevel::AutoPro,_=>font_editor_agent::PermissionLevel::Off};if self.ai_permission!=font_editor_agent::PermissionLevel::Off{if let Some(tp)=super::mcp_bridge::token_file_path(root.as_deref()){if let Ok(bridge)=super::mcp_bridge::McpBridge::start(super::mcp_bridge::default_pipe_name(),tp){self.mcp_bridge=Some(bridge);}}}}}if self.stage.root.is_some(){if !self.stage.settings_read_only{self.persist_settings();}}
  if let Some(e)=settings_warning{self.fail(text::translated(&e,text::english()));}else if let Some(message)=migration{self.notify(text::translated(&message,text::english()));}
  if let Some(e)=recover_error{self.fail(e);}if root.is_none(){self.fail(text::DATA_ROOT_ERROR());}
 }
 /// One status slot: a result message lives 5 seconds, an error until the next action.
 pub fn notify(&mut self,message:impl Into<String>){self.status=message.into();self.file_error=false;self.stage.status_at=Instant::now();}
 pub fn fail(&mut self,message:impl Into<String>){self.status=message.into();self.file_error=true;self.stage.status_at=Instant::now();}
 pub fn clear_status(&mut self){self.status.clear();self.file_error=false;}
 pub fn status_tick(&mut self,ctx:&egui::Context){
  if ctx.input(|i|i.events.iter().any(|e|matches!(e,egui::Event::PointerButton{pressed:true,..}|egui::Event::Key{pressed:true,repeat:false,..}))){self.clear_status();}
  if self.status.is_empty()||self.file_error{return;}
  match MESSAGE_TIME.checked_sub(self.stage.status_at.elapsed()){Some(rest) if !rest.is_zero()=>ctx.request_repaint_after(rest),_=>self.clear_status()}
 }
 pub fn persist_settings(&self){if self.stage.settings_read_only{return;}if let Some(root)=&self.stage.root{let _=preferences::write_settings(root,&self.stage.settings);}}
 pub fn set_language(&mut self,en:bool){self.stage.settings.english=Some(en);self.status=text::translated(&self.status,en);self.stage.error=text::translated(&self.stage.error,en);text::set_english(en);self.persist_settings();}
 pub fn set_mode(&mut self,pro:bool){self.stage.settings.pro=pro;self.stage.mode_chosen=true;self.persist_settings();}
 pub fn snapshot(&self)->Project{Project{doc:self.document.clone(),glyph:self.glyph.clone(),saved:self.saved.clone(),history:self.history.clone(),buffers:self.buffers.clone(),name:self.active_name.clone(),path:self.path.clone(),metadata_dirty:self.stage.metadata_dirty}}
 pub fn restore_project(&mut self,p:Project){self.document=p.doc;self.glyph=p.glyph;self.saved=p.saved;self.history=p.history;self.buffers=p.buffers;self.active_name=p.name;self.path=p.path;self.stage.metadata_dirty=p.metadata_dirty;self.stage.info=Info::load(&self.document);self.snap.metric_y=self.document.metrics();self.reset_selection();self.fit=true;}
 pub fn flushed(&self)->Result<Document,String>{let mut d=self.document.clone();for(n,b)in &self.buffers{d.set_model(n,&b.glyph)?;}d.set_model(&self.active_name,&self.glyph)?;Ok(d)}
 pub fn save_recovery_snapshot(&self)->Result<(),String>{if let Some(root)=&self.stage.root{std::fs::create_dir_all(root).map_err(|e|e.to_string())?;let mut doc=self.flushed()?;doc.detach_disk_provenance();doc.save_project(&root.join("recovery.ufo"))?;std::fs::write(root.join("recovery-info.json"),serde_json::to_vec(&self.stage.info).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;}Ok(())}
 pub fn autosave_tick(&mut self){self.preferences_autosave();if self.stage.recovery{return;}if self.stage.autosave.elapsed()<Duration::from_secs(60){return;}self.stage.autosave=Instant::now();if !self.dirty(){return;}let result=if self.stage.tour_active{if let Some(root)=self.stage.root.clone(){let destination=root.join("latihan").join("practice.ufo");let _=std::fs::create_dir_all(destination.parent().unwrap());self.flushed().and_then(|mut d|{d.detach_disk_provenance();d.save_project(&destination)})}else{Ok(())}}else{self.save_recovery_snapshot()};match result{Ok(())=>self.notify(text::AUTOSAVED()),Err(e)=>self.fail(e)}}
 pub fn record_project(&mut self,before:Project){let after=self.snapshot();self.stage.project_past.push((before,after));if self.stage.project_past.len()>200{self.stage.project_past.remove(0);}self.stage.project_future.clear();}
 pub fn project_matches(&self,p:&Project)->bool{let names=self.document.names();if Info::load(&self.document)!=Info::load(&p.doc)||names!=p.doc.names(){return false;}names.iter().all(|name|{let original=if name==&p.name{Some(p.glyph.clone())}else{p.buffers.get(name).map(|b|b.glyph.clone()).or_else(||p.doc.model(name).ok())};self.model(name)==original})}
 pub fn clear_recovery(&self){if let Some(root)=&self.stage.root{let p=root.join("recovery.ufo");if p.exists(){let _=std::fs::remove_dir_all(p);}let _=std::fs::remove_file(root.join("recovery-info.json"));}}
 pub fn native_dialog(&mut self,save:bool)->bool{let mut dialog=rfd::FileDialog::new().set_title(if save{text::DIALOG_SAVE()}else{text::DIALOG_OPEN()});if !self.path.is_empty(){if let Some(parent)=PathBuf::from(&self.path).parent(){dialog=dialog.set_directory(parent);}}let p=if save{dialog.add_filter(text::FILTER_PROJECT(),&["ufo"]).save_file()}else{dialog.pick_folder()};if let Some(mut p)=p{if save{p.set_extension("ufo");}self.stage.next_path=Some(p.to_string_lossy().into());true}else{false}}
 pub fn project_action(&mut self,action:&str){
  let before=self.snapshot();self.stage.error.clear();let result=(||->Result<(),String>{self.document=self.flushed()?;match action{
   "add"=>{let ch=single_character(&self.stage.character)?;self.document.add_glyph(&self.stage.name,ch)?;let name=self.stage.name.clone();self.switch_glyph(name);},
   "remove"=>{let name=self.active_name.clone();self.document.remove(&name)?;self.buffers.remove(&name);let next=self.document.preferred_name().ok_or(text::ERROR())?;self.switch_glyph(next);self.buffers.remove(&name);},
   "accent"=>{let ch=single_character(&self.stage.character)?.ok_or(text::TARGET())?;self.document=self.flushed()?;let name=self.document.accent(ch,&self.stage.base,&self.stage.accent)?;self.switch_glyph(name);},
   "rename"=>{let pairs:Result<Vec<(String,String)>,String>=self.stage.rename.lines().filter(|l|!l.trim().is_empty()).map(|l|l.split_once('=').map(|(a,b)|(a.trim().into(),b.trim().into())).ok_or_else(||text::RENAME_HINT().to_string())).collect();let pairs=pairs?;if pairs.is_empty(){return Err(text::RENAME_HINT().into());}let mut d=self.flushed()?;d.rename_many(&pairs)?;let next=pairs.iter().find(|(a,_)|a==&self.active_name).map(|(_,b)|b.clone()).unwrap_or(self.active_name.clone());self.document=d;self.buffers.clear();self.active_name=next;self.glyph=self.document.model(&self.active_name)?;self.saved=self.glyph.clone();self.history=History::default();},_=>{}}
   Ok(())})();match result{Ok(())=>{self.stage.metadata_dirty=true;self.stage.popup=None;self.reset_selection();self.record_project(before);},Err(e)=>self.stage.error=e}
 }
 pub fn resolved_model(&self,name:&str)->Option<Glyph>{let own=self.model(name)?;font_editor_core::resolve_components(name,&own,|n|self.model(n).ok_or_else(||format!("{}: {n}",text::ERROR()))).ok()}
}
const MESSAGE_TIME:Duration=Duration::from_secs(5);
/// Folder for settings, practice and recovery. Never relative to the working folder.
fn data_root(test:Option<&std::path::Path>,appdata:Option<PathBuf>,local:Option<PathBuf>)->Option<PathBuf>{
 let base=[appdata,local].into_iter().flatten().find(|p|p.is_absolute());
 match test.filter(|p|p.file_name().is_some_and(|n|n.to_string_lossy().starts_with("ZZTest"))){
  Some(p) if p.is_absolute()=>{let name=p.file_name().unwrap().to_string_lossy();Some(if name.ends_with("FontEditor"){p.with_file_name(name.replace("FontEditor","Aksera"))}else{p.to_path_buf()})},
  Some(p)=>{let below:PathBuf=p.components().filter(|c|matches!(c,std::path::Component::Normal(_))).collect();base.map(|b|{let p=b.join(below);if p.file_name().is_some_and(|n|n.to_string_lossy().ends_with("FontEditor")){let name=p.file_name().unwrap().to_string_lossy().replace("FontEditor","Aksera");p.with_file_name(name)}else{p}})}
  None=>base.map(|b|b.join("Aksera")),
 }
}
fn single_character(s:&str)->Result<Option<char>,String>{if s.is_empty(){return Ok(None);}let mut chars=s.chars();let c=chars.next();if chars.next().is_some(){Err(text::TARGET().into())}else{Ok(c)}}
#[cfg(windows)]pub(super) fn windows_english()->bool{unsafe extern "system"{fn GetUserDefaultUILanguage()->u16;}unsafe{GetUserDefaultUILanguage()&0x3ff!=0x21}}
#[cfg(not(windows))]fn windows_english()->bool{true}
#[cfg(test)]mod stage2_tests{
 use super::*;
 #[test]fn t32_mode_preserves_edit_and_undo(){let mut app=EditorApp::default();app.edit(|g|g.contours.push(font_editor_core::rectangle((0.,0.).into(),(300.,500.).into())));let end=app.glyph.clone();app.set_mode(true);assert_eq!(app.glyph,end);app.undo();assert_eq!(app.glyph.node_count(),0);app.set_mode(false);app.redo();assert_eq!(app.glyph,end);}
 #[test]fn project_add_delete_batch_undo(){let mut app=EditorApp::default();let names=app.document.names();app.stage.name="ZZTestNew".into();app.stage.character="".into();app.project_action("add");assert!(app.document.names().contains(&"ZZTestNew".into()));app.undo();assert_eq!(app.document.names(),names);app.redo();assert_eq!(app.active_name,"ZZTestNew");app.stage.rename="ZZTestNew=ZZTestRenamed".into();app.project_action("rename");assert_eq!(app.active_name,"ZZTestRenamed");app.undo();assert_eq!(app.active_name,"ZZTestNew");}
 #[test]fn font_info_validation_and_advanced_roundtrip(){let mut d=Document::default();let mut info=Info::load(&d);assert!(info.apply(&mut d,true).is_err());info.family="ZZTest Family".into();info.style="Regular".into();info.metrics[2]=9999.;assert!(info.apply(&mut d,true).is_err());info.metrics[2]=500.;info.hhea=[850,-250,30];info.weight=650;info.apply(&mut d,true).unwrap();assert_eq!(d.font.font_info.family_name.as_deref(),Some("ZZTest Family"));assert_eq!(d.font.font_info.open_type_os2_weight_class,Some(650));assert_eq!(d.font.font_info.open_type_hhea_line_gap,Some(30));}
}
impl EditorApp{
 pub(super) fn active_bounds(&self)->Option<kurbo::Rect>{self.resolved_model(&self.active_name)?.bounds()}
 pub(super) fn active_bearings(&self)->(f64,f64){self.active_bounds().map(|b|(b.x0,self.glyph.width-b.x1)).unwrap_or((0.,self.glyph.width))}
 pub(super) fn set_left_active(&mut self,left:f64){if let Some(b)=self.active_bounds(){let delta=left-b.x0;self.glyph.translate(delta,0.);self.glyph.width+=delta;}}
 pub(super) fn set_right_active(&mut self,right:f64){if let Some(b)=self.active_bounds(){self.glyph.width=b.x1+right;}}
 pub(super) fn center_active(&mut self){if let Some(b)=self.active_bounds(){let delta=(self.glyph.width-b.width())*0.5-b.x0;self.edit(|g|g.translate(delta,0.));}}
 pub(super) fn transform_active(&mut self,scale:f64,rotate:f64,slant:f64,flip_x:bool,flip_y:bool){if let Some(b)=self.active_bounds(){let center=b.center();let matrix=kurbo::Affine::translate(center.to_vec2())*kurbo::Affine::rotate(rotate.to_radians())*kurbo::Affine::new([1.,0.,slant.to_radians().tan(),1.,0.,0.])*kurbo::Affine::scale_non_uniform(scale*if flip_x{-1.}else{1.},scale*if flip_y{-1.}else{1.})*kurbo::Affine::translate(-center.to_vec2());self.edit(|g|{g.transform(matrix);round_units(g);});}}
}
fn round_units(g:&mut Glyph){
 for c in &mut g.components{c.transform[4]=c.transform[4].round();c.transform[5]=c.transform[5].round();}
 for n in g.contours.iter_mut().flat_map(|c|c.nodes.iter_mut()){n.p=n.p.round();n.incoming=n.incoming.map(|p|p.round());n.outgoing=n.outgoing.map(|p|p.round());}
}
#[cfg(test)]mod stage213_tests{
 use super::*;
 use std::path::Path;
 #[test]fn t88_data_root_never_uses_working_folder(){
  let(app,local)=(std::env::temp_dir().join("ZZTest-appdata"),std::env::temp_dir().join("ZZTest-local"));let rel=Path::new("ZZTest-x");
  assert_eq!(data_root(Some(rel),Some(app.clone()),Some(local.clone())),Some(app.join("ZZTest-x")));
  assert_eq!(data_root(Some(rel),Some(PathBuf::new()),Some(local.clone())),Some(local.join("ZZTest-x")));
  assert_eq!(data_root(None,None,Some(local.clone())),Some(local.join("Aksera")));
  assert_eq!(data_root(Some(rel),Some(PathBuf::new()),None),None);assert_eq!(data_root(None,None,None),None);
  assert_eq!(data_root(Some(Path::new("../ZZTest-up")),Some(app.clone()),None),Some(app.join("ZZTest-up")));
  let full=std::env::temp_dir().join("ZZTest-abs");assert_eq!(data_root(Some(&full),None,None),Some(full.clone()));
 }
 #[test]fn t87_transform_gives_whole_units_and_one_undo(){
  let mut app=EditorApp::default();app.edit(|g|g.contours.push(font_editor_core::ellipse((1.,3.).into(),(334.,568.).into())));let before=app.glyph.clone();let steps=app.history.counts().0;
  let center=app.active_bounds().unwrap().center();app.transform_active(0.5,15.,10.,true,false);
  assert_eq!(app.history.counts().0,steps+1);
  let exact=kurbo::Affine::translate(center.to_vec2())*kurbo::Affine::rotate(15f64.to_radians())*kurbo::Affine::new([1.,0.,10f64.to_radians().tan(),1.,0.,0.])*kurbo::Affine::scale_non_uniform(-0.5,0.5)*kurbo::Affine::translate(-center.to_vec2());
  for(a,b)in app.glyph.contours.iter().flat_map(|c|&c.nodes).zip(before.contours.iter().flat_map(|c|&c.nodes)){
   for(got,src)in[(Some(a.p),Some(b.p)),(a.incoming,b.incoming),(a.outgoing,b.outgoing)]{if let(Some(got),Some(src))=(got,src){assert_eq!(got,got.round());assert!((got-exact*src).hypot()<1.);}}
  }
  app.undo();assert_eq!(app.glyph,before);
 }
 #[test]fn t85_status_expires_but_errors_stay(){
  let ctx=egui::Context::default();let mut app=EditorApp::default();
  app.notify("ZZTest saved");app.status_tick(&ctx);assert_eq!(app.status,"ZZTest saved");
  app.stage.status_at=Instant::now()-MESSAGE_TIME;app.status_tick(&ctx);assert!(app.status.is_empty());
  app.fail("ZZTest broken");app.stage.status_at=Instant::now()-MESSAGE_TIME;app.status_tick(&ctx);assert_eq!(app.status,"ZZTest broken");
  app.clear_status();assert!(!app.file_error);
 }
 #[test]fn t88_missing_glyph_tab_is_dropped_and_reported(){
  let mut app=EditorApp::default();let name=app.active_name.clone();app.stage.settings.open_tabs.insert(String::new(),vec![name.clone(),"ZZTestGone".into()]);app.stage.settings.active_tabs.insert(String::new(),"ZZTestGone".into());
  app.restore_tabs(false);assert_eq!(app.stage.tabs,vec![name.clone()]);assert_eq!(app.active_name,name);assert_eq!(app.status,text::TABS_CLOSED().replace("{n}","1"));
 }
}
#[cfg(test)]mod draft_tests{use super::*;#[test]fn info_draft_is_dirty_and_survives_tour(){let mut app=EditorApp::default();assert!(!app.dirty());app.stage.info.family="ZZTest Draft".into();assert!(app.dirty());app.start_tour(true);app.pause_tour(false);assert_eq!(app.stage.info.family,"ZZTest Draft");assert!(app.dirty());}}
#[cfg(test)]mod save_boundary_tests{
 use super::*;
 #[test]fn undo_after_save_as_keeps_destination_and_own_recovery_can_refresh(){
  let root=std::env::temp_dir().join(format!("ZZTest-font-stage2-save-boundaries-{}",std::process::id()));std::fs::create_dir_all(&root).unwrap();let a=root.join("ZZTest-a.ufo");let b=root.join("ZZTest-b.ufo");
  let mut app=EditorApp::default();app.stage.root=Some(root.clone());app.stage.info.family="ZZTest Save".into();app.path=a.to_string_lossy().into();app.save_all().unwrap();
  let before=app.snapshot();app.stage.info.copyright="ZZTest revision".into();app.stage.info.apply(&mut app.document,false).unwrap();app.stage.info=Info::load(&app.document);app.stage.metadata_dirty=true;app.record_project(before);app.save_all().unwrap();app.path=b.to_string_lossy().into();app.save_all().unwrap();app.undo();assert_eq!(app.path,b.to_string_lossy());app.save_all().unwrap();assert_eq!(Document::open(&a).unwrap().0.font.font_info.copyright.as_deref(),Some("ZZTest revision"));assert_eq!(Document::open(&b).unwrap().0.font.font_info.copyright.as_deref(),Some(""));
  app.edit(|g|g.width=640.);app.save_recovery_snapshot().unwrap();let(d,g)=Document::open(&root.join("recovery.ufo")).unwrap();app.document=d;app.glyph=g;app.path.clear();app.edit(|g|g.width=660.);app.save_recovery_snapshot().unwrap();app.edit(|g|g.width=680.);app.save_recovery_snapshot().unwrap();assert_eq!(Document::open(&root.join("recovery.ufo")).unwrap().1.width,680.);assert_eq!(Document::open(&b).unwrap().1.width,600.);std::fs::remove_dir_all(&root).unwrap();
 }
}
#[cfg(test)]mod selection_undo_tests{use super::*;
 #[test]fn project_undo_works_after_selection_and_does_not_discard_other_glyph_edits(){let mut app=EditorApp::default();app.stage.name="ZZTestExtra".into();app.stage.character.clear();app.project_action("add");app.switch_char('B');app.undo();assert!(app.document.font.get_glyph("ZZTestExtra").is_none());app.redo();assert!(app.document.font.get_glyph("ZZTestExtra").is_some());app.switch_char('a');app.edit(|g|g.contours.push(font_editor_core::rectangle((0.,0.).into(),(100.,300.).into())));app.stage.name="ZZTestDelete".into();app.project_action("add");app.project_action("remove");app.switch_char('a');assert_eq!(app.history.counts().0,1);let shape=app.glyph.clone();app.switch_char('B');app.edit(|g|g.width=650.);app.switch_char('a');app.undo();assert_eq!(app.glyph.node_count(),0);app.switch_char('B');assert_eq!(app.glyph.width,650.);app.undo();app.switch_char('a');app.redo();assert_eq!(app.glyph,shape);}
}

#[cfg(test)]mod new_project_boundary_tests{use super::*;#[test]fn new_project_cannot_undo_previous_project(){let mut a=EditorApp::default();a.stage.name="ZZTestOld".into();a.project_action("add");a.perform(Pending::New);assert!(a.stage.project_past.is_empty());a.undo();assert_eq!(a.document.names(),vec!["a".to_string()]);}}

#[cfg(test)]mod stage215_tests{
 use super::*;
 #[test]fn t133_measure_clears_on_tool_switch_and_never_enters_ufo(){
  let mut app=EditorApp::default();
  app.dispatch("measure");
  app.stage.measure_line=Some(((100.,300.).into(),(500.,300.).into()));
  let root=std::env::temp_dir().join(format!("ZZTest-aksera-t133-{}",std::process::id()));
  std::fs::create_dir_all(&root).unwrap();
  let ufo=root.join("ZZTest-m.ufo");
  app.path=ufo.to_string_lossy().into();
  app.stage.info.family="ZZTest Measure".into();
  app.stage.info.style="Regular".into();
  app.save_all().unwrap();
  let glif=std::fs::read_to_string(ufo.join("glyphs").join("a.glif")).unwrap_or_default();
  assert!(!glif.to_lowercase().contains("measure"));
  app.dispatch("select");
  assert!(app.stage.measure_line.is_none());
  let _=std::fs::remove_dir_all(&root);
 }
 #[test]fn t135_live_mirror_turns_off_on_glyph_switch(){
  let mut app=EditorApp::default();
  app.stage.live_mirror=true;
  app.switch_char('b');
  assert!(!app.stage.live_mirror);
 }
 #[test]fn t137_compare_glyph_is_not_saved_into_active_glyph(){
  let mut app=EditorApp::default();
  app.switch_char('n');
  app.edit(|g|g.contours.push(font_editor_core::rectangle((50.,0.).into(),(150.,500.).into())));
  app.switch_char('h');
  app.stage.compare_source=1;
  app.stage.compare_glyph="n".into();
  app.stage.compare_visible=true;
  assert_eq!(app.glyph.node_count(),0);
 }
}
