use font_editor_core::{Contour, Glyph, Node, Point};
use norad::{Font, ContourPoint, PointType};
use std::path::{Path, PathBuf};
use std::fs;
mod text;
pub use text::set_english;
mod sketch;
pub use sketch::*;
mod export;
pub use export::*;
pub mod photo;
pub mod handwriting;
pub mod free_photo;
pub mod svg_import;
pub mod font_import;
const ENDPOINTS: &str = "org.font-editor.stage1.endpoints";

#[derive(Clone)]
pub struct Document { disk:Option<(PathBuf,u64)>, pub font: Font, edited: std::collections::BTreeMap<String,Glyph> }
impl Default for Document {
    fn default()->Self {
        let mut font=Font::new();
        font.font_info.units_per_em=Some(1000u32.into());
        font.font_info.ascender=Some(800.0);
        font.font_info.descender=Some((-200).into());
        font.font_info.x_height=Some(500.into());
        font.font_info.cap_height=Some(700.into());
        let mut glyph=norad::Glyph::new("a");glyph.width=600.0;glyph.codepoints.insert('a');
        font.layers.default_layer_mut().insert_glyph(glyph);
        Self {disk:None,font,edited:Default::default()}
    }
}
fn finite(p:Point)->bool {p.x.is_finite() && p.y.is_finite() && p.x.abs()<1e7 && p.y.abs()<1e7}
fn decode(g:&norad::Glyph)->Result<Glyph,String> {
    let mut result=Glyph {
        contours:vec![],
        width:g.width,
        components:g.components.iter().map(|c|font_editor_core::Component{base:c.base.to_string(),transform:[c.transform.x_scale,c.transform.xy_scale,c.transform.yx_scale,c.transform.y_scale,c.transform.x_offset,c.transform.y_offset]}).collect(),
        anchors:g.anchors.iter().map(|a|font_editor_core::Anchor{name:a.name.as_ref().map(|n|n.to_string()).unwrap_or_default(),x:a.x,y:a.y}).collect(),
    };
    for c in &g.contours {
        if c.points.is_empty() {continue;}
        if c.points.iter().any(|p|p.typ==PointType::QCurve) {return Err(text::UNSUPPORTED().into());}
        let ons:Vec<_>=c.points.iter().enumerate().filter(|(_,p)|p.typ!=PointType::OffCurve).collect();
        if ons.is_empty() {return Err(text::INVALID().into());}
        let closed=ons[0].1.typ!=PointType::Move;
        let mut contour=Contour{closed,nodes:ons.iter().map(|(_,p)| {let mut n=Node::corner((p.x,p.y).into());n.smooth=p.smooth;n}).collect()};
        for i in 0..contour.segments() {
            let j=(i+1)%ons.len(); let start=ons[i].0;let end=ons[j].0;
            let mut k=(start+1)%c.points.len();let mut controls=vec![];
            while k!=end {let p=&c.points[k];if p.typ!=PointType::OffCurve {return Err(text::INVALID().into());}controls.push(Point::new(p.x,p.y));k=(k+1)%c.points.len();}
            if controls.len()>2 || (!controls.is_empty() && ons[j].1.typ!=PointType::Curve) {return Err(text::INVALID().into());}
            if controls.len()==1 {let a=contour.nodes[i].p.lerp(controls[0],2.0/3.0);let b=contour.nodes[j].p.lerp(controls[0],2.0/3.0);contour.nodes[i].outgoing=Some(a);contour.nodes[j].incoming=Some(b);}
            if controls.len()==2 {contour.nodes[i].outgoing=Some(controls[0]);contour.nodes[j].incoming=Some(controls[1]);}
        }
        result.contours.push(contour);
    }
    // Retain unused handles on open endpoints in a namespaced UFO glyph lib.
    if let Some(plist::Value::Array(a))=g.lib.get(ENDPOINTS) {
        for row in a {if let Some(r)=row.as_array() {if r.len()==5 {
            let values:Option<Vec<f64>>=r.iter().map(|v|v.as_real()).collect();
            if let Some(v)=values {let ci=v[0] as usize;let ni=v[1] as usize;if let Some(n)=result.contours.get_mut(ci).and_then(|c|c.nodes.get_mut(ni)){match v[2] as u8 {0=>n.incoming=Some((v[3],v[4]).into()),1=>n.outgoing=Some((v[3],v[4]).into()),2=>n.incoming=None,3=>n.outgoing=None,_=>{}}}}
        }}}
    }
    if !result.width.is_finite() || result.contours.iter().flat_map(|c|&c.nodes).any(|n|!finite(n.p)||n.incoming.is_some_and(|p|!finite(p))||n.outgoing.is_some_and(|p|!finite(p))) {return Err(text::INVALID().into());}
    Ok(result)
}
fn encode(model:&Glyph,g:&mut norad::Glyph) {
    g.width=model.width;let originals=g.components.clone();let mut used=vec![false;originals.len()];g.components=model.components.iter().map(|c|{let transform=norad::AffineTransform{x_scale:c.transform[0],xy_scale:c.transform[1],yx_scale:c.transform[2],y_scale:c.transform[3],x_offset:c.transform[4],y_offset:c.transform[5]};let index=originals.iter().enumerate().find(|(i,o)|!used[*i]&&o.base.as_str()==c.base&&o.transform==transform).or_else(||originals.iter().enumerate().find(|(i,o)|!used[*i]&&o.base.as_str()==c.base)).map(|(i,_)|i);if let Some(i)=index{used[i]=true;let mut original=originals[i].clone();original.transform=transform;original}else{norad::Component::new(norad::Name::new(&c.base).unwrap(),transform,None)}}).collect();g.contours.clear();let mut extra=vec![];
    for (ci,c) in model.contours.iter().enumerate() {
        if c.nodes.is_empty() {continue;}
        let mut pts=vec![];
        for (i,n) in c.nodes.iter().enumerate() {
            let prev=if i==0 {c.nodes.len()-1}else{i-1};
            let curved=(i>0||c.closed) && (c.nodes[prev].outgoing.is_some()||n.incoming.is_some());
            if curved {
                let a=c.nodes[prev].outgoing.unwrap_or(c.nodes[prev].p);let b=n.incoming.unwrap_or(n.p);
                for (ni,side,missing) in [(prev,3,c.nodes[prev].outgoing.is_none()),(i,2,n.incoming.is_none())] {if missing {extra.push(plist::Value::Array(vec![ci as f64,ni as f64,side as f64,0.0,0.0].into_iter().map(plist::Value::Real).collect()));}}
                pts.push(ContourPoint::new(a.x,a.y,PointType::OffCurve,false,None,None));
                pts.push(ContourPoint::new(b.x,b.y,PointType::OffCurve,false,None,None));
            }
            let typ=if i==0&&!c.closed {PointType::Move}else if curved {PointType::Curve}else{PointType::Line};
            pts.push(ContourPoint::new(n.p.x,n.p.y,typ,n.smooth,None,None));
            if !c.closed {for (side,handle) in [(0,n.incoming.filter(|_|i==0)),(1,n.outgoing.filter(|_|i+1==c.nodes.len()))] {if let Some(p)=handle {extra.push(plist::Value::Array(vec![ci as f64,i as f64,side as f64,p.x,p.y].into_iter().map(plist::Value::Real).collect()));}}}
        }
        g.contours.push(norad::Contour::new(pts,None));
    }
    g.lib.remove(ENDPOINTS);if !extra.is_empty(){g.lib.insert(ENDPOINTS.into(),plist::Value::Array(extra));}
    let orig_anchors=g.anchors.clone();
    let mut used_a=vec![false;orig_anchors.len()];
    g.anchors=model.anchors.iter().map(|a|{
        let idx=orig_anchors.iter().enumerate().find(|(i,o)|!used_a[*i]&&o.name.as_deref()==Some(a.name.as_str())).map(|(i,_)|i);
        if let Some(i)=idx{used_a[i]=true;let mut o=orig_anchors[i].clone();o.x=a.x;o.y=a.y;o}
        else{let name=if a.name.is_empty(){None}else{norad::Name::new(&a.name).ok()};norad::Anchor::new(a.x,a.y,name,None,None)}
    }).collect();
}
pub fn canonical(g:&Glyph)->Glyph {let mut g=g.clone();for c in &mut g.contours {for n in &mut c.nodes {if n.incoming==Some(n.p){n.incoming=None;}if n.outgoing==Some(n.p){n.outgoing=None;}}}g}
impl Document {
    pub fn open(path:&Path)->Result<(Self,Glyph),String> {
        recover_transaction(path)?;
        if let Some(message)=missing_folder(path){return Err(message);}
        let font=Font::load(path).map_err(|e|format!("{}: {}: {}",text::LOAD(),path.display(),lib_error(&e,&[path],text::is_english())))?;
        let document=Self{disk:Some((path.to_path_buf(),fingerprint(path)?)),font,edited:Default::default()};
        document.validate()?;
        let model=document.model(&document.preferred_name().ok_or(text::MISSING())?)?;
        Ok((document,model))
    }
    pub fn metrics(&self)->Vec<f64> {let f=&self.font.font_info;vec![f.descender.map(f64::from).unwrap_or(-200.0),0.0,f.x_height.map(f64::from).unwrap_or(500.0),f.cap_height.map(f64::from).unwrap_or(700.0),f.ascender.unwrap_or(800.0)]}
    pub fn save(&mut self,path:&Path,glyph:&Glyph)->Result<(),String> {
        self.set_model("a",glyph)?;
        self.save_project(path)
    }
    pub fn names(&self)->Vec<String> {self.font.layers.default_layer().iter().map(|g|g.name().to_string()).collect()}
    pub fn preferred_name(&self)->Option<String> {
        if self.model("a").is_ok(){return Some("a".into());}
        self.names().into_iter().find(|name|self.model(name).is_ok())
    }
    pub fn find_char(&self,ch:char)->Option<String> {self.font.layers.default_layer().iter().find(|g|g.codepoints.contains(ch)).map(|g|g.name().to_string())}
    pub fn char_of(&self,name:&str)->Option<char> {self.font.get_glyph(name)?.codepoints.iter().next()}
    pub fn ensure_char(&mut self,ch:char)->String {
        if let Some(name)=self.find_char(ch){return name;}
        let mut name=if ch.is_ascii_alphabetic(){ch.to_string()}else{format!("uni{:04X}",ch as u32)};
        let base=name.clone();let mut suffix=1;while self.font.get_glyph(&name).is_some(){name=format!("{base}.{suffix}");suffix+=1;}
        let mut g=norad::Glyph::new(&name);g.width=600.0;g.codepoints.insert(ch);
        self.font.layers.default_layer_mut().insert_glyph(g);name
    }
    pub fn create_empty_glyph(&mut self, name: &str, unicode: Option<char>, width: f64) -> Result<(), String> {
        if self.font.get_glyph(name).is_some() {
            return Err(format!("Glyph '{name}' already exists."));
        }
        if let Some(ch) = unicode {
            if let Some(owner) = self.find_char(ch) {
                return Err(format!("Unicode U+{:04X} is already used by glyph '{owner}'.", ch as u32));
            }
        }
        let mut g = norad::Glyph::new(name);
        g.width = width;
        if let Some(ch) = unicode {
            g.codepoints.insert(ch);
        }
        self.font.layers.default_layer_mut().insert_glyph(g);
        self.edited.insert(name.to_string(), Glyph { width, ..Default::default() });
        Ok(())
    }
    pub fn model(&self,name:&str)->Result<Glyph,String> {decode(self.font.get_glyph(name).ok_or(text::MISSING())?) }
    pub fn set_model(&mut self,name:&str,glyph:&Glyph)->Result<(),String> {
        font_editor_core::validate_components(name,glyph,|n|self.model(n))?;
        let original=self.font.get_glyph(name).ok_or(text::MISSING())?;
        if decode(original).is_ok_and(|g|g==*glyph){return Ok(());}
        let mut next=original.clone();encode(glyph,&mut next);decode(&next)?;
        self.font.layers.default_layer_mut().insert_glyph(next);
        self.edited.insert(name.to_string(),glyph.clone());Ok(())
    }
    pub fn save_project(&mut self,path:&Path)->Result<(),String> {
        if path.extension().and_then(|p|p.to_str()).is_none_or(|s|!s.eq_ignore_ascii_case("ufo")) || path.file_name().is_none() {return Err(text::PATH().into());}
        if fs::symlink_metadata(path).is_ok_and(|m|m.file_type().is_symlink()) {return Err(text::SYMLINK().into());}
        recover_transaction(path)?;
        // Only overwrite valid UFO folders. No unrelated folder can be replaced.
        if path.exists() {Font::load(path).map_err(|e|format!("{}: {}",text::LOAD(),lib_error(&e,&[path],text::is_english())))?;}
        self.validate()?;
        if let Some((loaded,hash))=&self.disk{if loaded==path&&path.exists()&&fingerprint(path)?!=*hash{return Err(text::DRIFT().into());}}
        let next=self.font.clone();
        let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let temporary=PathBuf::from(format!("{}.stage-{}-{nonce}",path.display(),std::process::id()));
        let backup=PathBuf::from(format!("{}.backup-{}-{nonce}",path.display(),std::process::id()));
        if let Err(e)=next.save(&temporary) {let _=fs::remove_dir_all(&temporary);return Err(format!("{}: {}",text::SAVE(),lib_error(&e,&[path,&temporary],text::is_english())));}
        let check=Font::load(&temporary);
        let valid=check.as_ref().is_ok_and(|font|self.edited.iter().all(|(name,g)|font.get_glyph(name).and_then(|g|decode(g).ok()).as_ref().map(canonical)==Some(canonical(g))));
        if !valid {let _=fs::remove_dir_all(&temporary);return Err(text::READBACK().into());}
        let existed=path.exists();
        let journal=path.with_extension("ufo.transaction");
        fs::write(&journal,format!("{}\n{}",temporary.display(),backup.display())).map_err(|e|e.to_string())?;
        #[cfg(feature="qa-fault")] fault_pause(path,"before-swap");
        if existed {if let Err(e)=fs::rename(path,&backup){let _=fs::remove_dir_all(&temporary);return Err(format!("{}: {e}",text::SAVE()));}}
        #[cfg(feature="qa-fault")] fault_pause(path,"after-backup");
        if let Err(e)=fs::rename(&temporary,path) {if existed {let _=fs::rename(&backup,path);}let _=fs::remove_dir_all(&temporary);return Err(format!("{}: {e}; {}",text::SAVE(),backup.display()));}
        if existed {let _=fs::remove_dir_all(&backup);}
        let _=fs::remove_file(journal);
        self.disk=Some((path.to_path_buf(),fingerprint(path)?));self.font=next;Ok(())
    }
}

#[cfg(test)] mod tests {
 use super::*;
 #[test] fn inv2_ufo_roundtrip_integer_points_open_closed_and_metadata() {
  let root=std::env::temp_dir().join(format!("ZZTest-font-stage1-{}",std::process::id()));fs::create_dir_all(&root).unwrap();let path=root.join("ZZTest-a.ufo");
  let mut doc=Document::default();doc.font.lib.insert("ZZTest-metadata".into(),"retain".into());let mut other=norad::Glyph::new("ZZTest-other");other.width=555.0;doc.font.layers.default_layer_mut().insert_glyph(other);
  let mut a=Node::corner((100.0,0.0).into());a.smooth=true;a.incoming=Some((50.0,-60.0).into());a.outgoing=Some((150.0,60.0).into());let mut b=Node::corner((350.0,450.0).into());b.incoming=Some((400.0,400.0).into());
  let mut g=Glyph{contours:vec![Contour{nodes:vec![a.clone(),b.clone(),Node::corner((500.0,20.0).into())],closed:true},Contour{nodes:vec![a,b],closed:false}],width:601.0,components:vec![],anchors:vec![] };
  doc.save(&path,&g).unwrap();let (mut reopened,actual)=Document::open(&path).unwrap();assert_eq!(actual,g);assert_eq!(reopened.font.get_glyph("ZZTest-other").unwrap().width,555.0);assert_eq!(reopened.font.lib.get("ZZTest-metadata").unwrap().as_string(),Some("retain"));g.width=720.0;reopened.save(&path,&g).unwrap();assert_eq!(Document::open(&path).unwrap().1,g);fs::remove_dir_all(&root).unwrap();assert!(!root.exists());
 }
 #[test] fn bad_path_and_missing_glyph_are_rejected_without_mutation() {let mut d=Document::default();assert!(d.save(Path::new("ZZTest.txt"),&Glyph::default()).is_err());let mut g=norad::Glyph::new("a");g.contours.push(norad::Contour::new(vec![ContourPoint::new(0.0,0.0,PointType::QCurve,false,None,None)],None));assert!(decode(&g).is_err());}
 #[test] fn t17_t19_multiple_glyphs_spacing_reference_roundtrip() {
  let root=std::env::temp_dir().join(format!("ZZTest-font-stage1b-{}",std::process::id()));fs::create_dir_all(&root).unwrap();let path=root.join("ZZTest-many.ufo");
  let mut d=Document::default();let b=d.ensure_char('B');let n=d.ensure_char('n');
  let mut g=Glyph{contours:vec![font_editor_core::rectangle((80.0,0.0).into(),(420.0,500.0).into())],width:620.0,components:vec![],anchors:vec![] };
  d.set_model(&n,&g).unwrap();g.set_left(100.0);g.set_right(150.0);g.center();
  g.contours.extend(d.model(&n).unwrap().contours);d.set_model(&b,&g).unwrap();d.set_model("a",&g).unwrap();d.save_project(&path).unwrap();
  let (actual,_)=Document::open(&path).unwrap();assert_eq!(actual.model(&b).unwrap(),g);assert_eq!(actual.model("a").unwrap(),g);assert_eq!(actual.model(&n).unwrap().width,620.0);assert_eq!(actual.find_char('B'),Some(b));assert_eq!(actual.char_of(&n),Some('n'));
  fs::remove_dir_all(&root).unwrap();assert!(!root.exists());
 }
}

mod project;
#[cfg(test)] mod t231;
// Recover only sibling paths recorded by this writer, never arbitrary paths.
pub fn recover_transaction(path:&Path)->Result<(),String>{
 let journal=path.with_extension("ufo.transaction");if !journal.exists(){return Ok(());}
 let content=fs::read_to_string(&journal).map_err(|e|e.to_string())?;let paths:Vec<_>=content.lines().map(PathBuf::from).collect();
 if paths.len()!=2||paths.iter().any(|p|p.parent()!=path.parent())||!paths[0].to_string_lossy().starts_with(&format!("{}.stage-",path.display()))||!paths[1].to_string_lossy().starts_with(&format!("{}.backup-",path.display())){return Err(text::JOURNAL().into());}
 if !path.exists()&&paths[1].exists(){fs::rename(&paths[1],path).map_err(|e|e.to_string())?;}
 if !path.exists()&&paths[0].exists(){Font::load(&paths[0]).map_err(|e|lib_error(&e,&[path,&paths[0],&paths[1]],text::is_english()))?;fs::rename(&paths[0],path).map_err(|e|e.to_string())?;}
 if path.exists(){Font::load(path).map_err(|e|lib_error(&e,&[path,&paths[0],&paths[1]],text::is_english()))?;for p in &paths{if p.exists(){fs::remove_dir_all(p).map_err(|e|e.to_string())?;}}fs::remove_file(journal).map_err(|e|e.to_string())?;}Ok(())
}
#[cfg(feature="qa-fault")]
fn fault_pause(path:&Path,phase:&str){
 if !path.file_name().is_some_and(|n|n.to_string_lossy().starts_with("ZZTest")){return;}
 if std::env::var("ZZTEST_SAVE_PAUSE").is_ok_and(|v|v==phase){let _=fs::write(path.with_extension("ufo.pause"),phase);std::thread::sleep(std::time::Duration::from_secs(90));}
}
pub fn lib_error(error:&dyn std::error::Error,protect:&[&Path],english:bool)->String{scrub_term(&error_chain(error),protect,english)}
// Library messages name the on-disk format; we say "project" instead. Our own paths stay as they are.
pub fn scrub_term(message:&str,protect:&[&Path],english:bool)->String{
 let mut out=message.to_string();let mut keep:Vec<(String,String)>=Vec::new();
 let mut sorted:Vec<String>=protect.iter().map(|p|p.display().to_string()).filter(|p|!p.is_empty()).collect();sorted.sort_by_key(|p|std::cmp::Reverse(p.len()));sorted.dedup();
 for (i,p) in sorted.into_iter().enumerate(){let token=format!("\u{1}{i}\u{1}");if out.contains(&p){out=out.replace(&p,&token);}keep.push((token,p));}
 let word=text::project_word(english);let lower=out.to_ascii_lowercase();let mut result=String::with_capacity(out.len());let mut at=0;
 while let Some(found)=lower[at..].find("ufo"){let start=at+found;result.push_str(&out[at..start]);let mut end=start+3;if lower[end..].starts_with("lib2"){end+=4;}result.push_str(word);at=end;}
 result.push_str(&out[at..]);
 for (token,p) in keep{result=result.replace(&token,&p);}result
}
// A missing project folder gets its own message before any library is asked.
pub fn missing_folder(path:&Path)->Option<String>{(!path.exists()&&fs::symlink_metadata(path).is_err()).then(||format!("{} {}",text::FOLDER_NOT_FOUND(),path.display()))}
fn error_chain(error:&dyn std::error::Error)->String{let mut message=error.to_string();let mut source=error.source();while let Some(e)=source{message.push_str(": ");message.push_str(&e.to_string());source=e.source();}message}
fn fingerprint(path:&Path)->Result<u64,String>{fn visit(p:&Path,h:&mut u64)->Result<(),String>{let metadata=fs::symlink_metadata(p).map_err(|e|e.to_string())?;if metadata.file_type().is_symlink(){return Err(text::PROJECT_LINK().into());}if metadata.is_dir(){let mut files:Vec<_>=fs::read_dir(p).map_err(|e|e.to_string())?.filter_map(Result::ok).map(|e|e.path()).collect();files.sort();for f in files{for b in f.file_name().unwrap().to_string_lossy().bytes(){*h=(*h^b as u64).wrapping_mul(1099511628211);}visit(&f,h)?;}}else{for b in fs::read(p).map_err(|e|e.to_string())?{*h=(*h^b as u64).wrapping_mul(1099511628211);}}Ok(())}let mut h=14695981039346656037;visit(path,&mut h)?;Ok(h)}
pub fn compile_probe(path:&std::path::Path)->Result<Vec<u8>,String>{let en=text::is_english();let input=fontc::Input::new(path).map_err(|e|lib_error(&e,&[path],en))?;let source=input.create_source(&fontc::SourceOptions::default()).map_err(|e|lib_error(&e,&[path],en))?;fontc::generate_font(source,fontc::Options::default()).map_err(|e|lib_error(&e,&[path],en))}

impl Document{pub fn inherit_disk_provenance(&mut self,other:&Self){self.disk=other.disk.clone();}pub fn detach_disk_provenance(&mut self){self.disk=None;}}

pub const CHECK_IGNORE_LIB_KEY: &str = "com.aksera.check.ignore";

impl Document {
    pub fn check_ignore(&self, name: &str) -> Vec<String> {
        let Some(g) = self.font.layers.default_layer().get_glyph(name) else {
            return Vec::new();
        };
        let Some(plist::Value::Array(arr)) = g.lib.get(CHECK_IGNORE_LIB_KEY) else {
            return Vec::new();
        };
        arr.iter()
            .filter_map(|v| v.as_string().map(|s| s.to_string()))
            .collect()
    }

    pub fn set_check_ignore(&mut self, name: &str, codes: &[String]) {
        let Some(g) = self.font.layers.default_layer_mut().get_glyph_mut(name) else {
            return;
        };
        if codes.is_empty() {
            g.lib.remove(CHECK_IGNORE_LIB_KEY);
        } else {
            let mut uniq: Vec<String> = Vec::new();
            for c in codes {
                if !uniq.contains(c) {
                    uniq.push(c.clone());
                }
            }
            let vals = uniq.into_iter().map(plist::Value::String).collect();
            g.lib.insert(CHECK_IGNORE_LIB_KEY.into(), plist::Value::Array(vals));
        }
    }

    pub fn all_check_ignores(&self) -> std::collections::BTreeMap<String, Vec<String>> {
        let mut map = std::collections::BTreeMap::new();
        for g in self.font.layers.default_layer().iter() {
            let codes = self.check_ignore(g.name().as_str());
            if !codes.is_empty() {
                map.insert(g.name().to_string(), codes);
            }
        }
        map
    }
}

#[cfg(test)]
mod check_ignore_tests {
    use super::*;

    #[test]
    fn t151_check_ignore_persists_in_ufo_lib() {
        let dir = std::env::temp_dir().join(format!("ZZTest-Aksera-t151-{}.ufo", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut doc = Document::default();
        doc.ensure_char('o');
        doc.set_check_ignore("o", &["C3".into()]);
        assert_eq!(doc.check_ignore("o"), vec!["C3".to_string()]);
        doc.save_project(&dir).unwrap();
        let (reloaded, _) = Document::open(&dir).unwrap();
        assert_eq!(reloaded.check_ignore("o"), vec!["C3".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
pub(crate) fn text_is_english()->bool{text::is_english()}
