use super::*;
use std::collections::BTreeMap;
impl Document {
 pub fn validate(&self)->Result<(),String>{
  let mut codes=BTreeMap::new();for g in self.font.layers.default_layer().iter(){for ch in g.codepoints.iter(){if let Some(previous)=codes.insert(ch,g.name().to_string()){return Err(format!("Unicode U+{:04X}: {} / {}",ch as u32,previous,g.name()));}}let own=self.model(g.name())?;font_editor_core::validate_components(g.name(),&own,|n|self.model(n))?;}Ok(())
 }
 pub fn resolved(&self,name:&str)->Result<Glyph,String>{let own=self.model(name)?;font_editor_core::resolve_components(name,&own,|n|self.model(n))}
 pub fn add_glyph(&mut self,name:&str,ch:Option<char>)->Result<(),String>{
  if name.is_empty()||name.len()>63||!name.chars().all(|c|c.is_ascii_alphanumeric()||"._-".contains(c)){return Err(text::NAME_INVALID().into());}
  if self.font.get_glyph(name).is_some(){return Err(format!("{}: {name}",text::EXISTS()));}
  if let Some(ch)=ch{if let Some(other)=self.find_char(ch){return Err(format!("Unicode U+{:04X}: {other} / {name}",ch as u32));}}
  let mut g=norad::Glyph::new(name);g.width=600.;if let Some(ch)=ch{g.codepoints.insert(ch);}self.font.layers.default_layer_mut().insert_glyph(g);Ok(())
 }
 pub fn remove(&mut self,name:&str)->Result<(),String>{
  if let Some(user)=self.font.layers.default_layer().iter().find(|g|g.components.iter().any(|c|c.base.as_str()==name)){return Err(format!("{name}: {} {}",text::IN_USE(),user.name()));}
  if self.names().len()<=1{return Err(text::KEEP_ONE().into());}
  self.font.layers.default_layer_mut().remove_glyph(name);self.edited.remove(name);Ok(())
 }
 pub fn rename_many(&mut self,pairs:&[(String,String)])->Result<(),String>{
  if !self.font.features.trim().is_empty(){return Err(text::RENAME_FEATURES().into());}
  let mut next=self.clone();let old:std::collections::BTreeSet<_>=pairs.iter().map(|(a,_)|a).collect();let mut used=std::collections::BTreeSet::new();
  for (a,b)in pairs{if next.font.get_glyph(a).is_none()||(!old.contains(b)&&next.font.get_glyph(b).is_some())||!used.insert(b)||b.is_empty()||!b.chars().all(|c|c.is_ascii_alphanumeric()||"._-".contains(c)){return Err(format!("{}: {a} / {b}",text::COLLISION()));}}
  for (index,(a,_))in pairs.iter().enumerate(){next.font.layers.default_layer_mut().rename_glyph(a,&format!("ZZTestRenameTemporary{index}"),false).map_err(|e|e.to_string())?;}
  for (index,(_,b))in pairs.iter().enumerate(){next.font.layers.default_layer_mut().rename_glyph(&format!("ZZTestRenameTemporary{index}"),b,false).map_err(|e|e.to_string())?;}
  for g in next.font.layers.default_layer_mut().iter_mut(){for c in &mut g.components{if let Some((_,b))=pairs.iter().find(|(a,_)|a==c.base.as_str()){c.base=norad::Name::new(b).map_err(|e|e.to_string())?;}}}
  for members in next.font.groups.values_mut(){for name in members{if let Some((_,new))=pairs.iter().find(|(old,_)|old==name.as_str()){*name=norad::Name::new(new).map_err(|e|e.to_string())?;}}}
  let rename=|name:norad::Name|pairs.iter().find(|(old,_)|old==name.as_str()).map(|(_,new)|norad::Name::new(new).unwrap()).unwrap_or(name);
  next.font.kerning=std::mem::take(&mut next.font.kerning).into_iter().map(|(left,rights)|(rename(left),rights.into_iter().map(|(right,value)|(rename(right),value)).collect())).collect();
  if let Some(plist::Value::Array(order))=next.font.lib.get_mut("public.glyphOrder"){for value in order{if let Some(name)=value.as_string(){if let Some((_,new))=pairs.iter().find(|(old,_)|old==name){*value=plist::Value::String(new.clone());}}}}
  next.edited.clear();next.validate()?;for name in next.names(){next.edited.insert(name.clone(),next.model(&name)?);}*self=next;Ok(())
 }
 pub fn accent(&mut self,ch:char,base:&str,accent:&str)->Result<String,String>{
  let b=self.resolved(base)?;let a=self.resolved(accent)?;let Some(bb)=b.bounds()else{return Err(format!("{}: {base}",text::EMPTY()));};let Some(ab)=a.bounds()else{return Err(format!("{}: {accent}",text::EMPTY()));};
  if self.find_char(ch).is_some(){return Err(text::CHAR_EXISTS().into());}
  let mut next=self.clone();let name=next.ensure_char(ch);let mut model=Glyph::default();model.width=b.width;model.components=vec![font_editor_core::Component{base:base.into(),transform:[1.,0.,0.,1.,0.,0.]},font_editor_core::Component{base:accent.into(),transform:[1.,0.,0.,1.,bb.center().x-ab.center().x,bb.y1+40.-ab.y0]}];next.set_model(&name,&model)?;*self=next;Ok(name)
 }
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn t01_t02_t04_t05_t30_t31_project(){
  let root=std::env::temp_dir().join(format!("ZZTest-font-stage2-{}",std::process::id()));fs::create_dir_all(&root).unwrap();let path=root.join("ZZTest-project.ufo");let mut d=Document::default();
  for ch in ['A','B','C','e','´']{let name=d.ensure_char(ch);let mut g=Glyph::default();g.contours.push(font_editor_core::rectangle((100.,0.).into(),(400.,500.).into()));d.set_model(&name,&g).unwrap();}
  d.font.lib.insert("ZZTest-extra".into(),plist::Value::String("retained".into()));let base=d.find_char('e').unwrap();let accent=d.find_char('´').unwrap();let accented=d.accent('é',&base,&accent).unwrap();let old=d.resolved(&accented).unwrap();let mut e=d.model(&base).unwrap();e.translate(70.,0.);d.set_model(&base,&e).unwrap();assert_ne!(old,d.resolved(&accented).unwrap());
  let mut circular=e.clone();circular.components.push(font_editor_core::Component{base:accented.clone(),transform:[1.,0.,0.,1.,0.,0.]});assert!(d.set_model(&base,&circular).is_err());assert!(d.add_glyph("ZZTestDuplicate",Some('A')).unwrap_err().contains("A / ZZTestDuplicate"));
  d.save_project(&path).unwrap();let(mut actual,_)=Document::open(&path).unwrap();for ch in ['A','B','C']{let name=d.find_char(ch).unwrap();assert_eq!(d.model(&name).unwrap(),actual.model(&name).unwrap());}assert_eq!(actual.resolved(&accented).unwrap(),d.resolved(&accented).unwrap());assert_eq!(actual.font.lib.get("ZZTest-extra"),d.font.lib.get("ZZTest-extra"));
  actual.rename_many(&[(base.clone(),"ZZTestBase".into())]).unwrap();assert!(actual.resolved(&accented).is_ok());assert!(actual.remove("ZZTestBase").is_err());
  let glif=fs::read_dir(path.join("glyphs")).unwrap().filter_map(Result::ok).find(|e|e.path().extension().is_some_and(|x|x=="glif")).unwrap().path();let before=fs::read(&glif).unwrap();fs::write(&glif,b"invalid glif").unwrap();let err=Document::open(&path).err().unwrap();assert!(err.contains("glif"));assert_eq!(fs::read(&glif).unwrap(),b"invalid glif");fs::write(glif,before).unwrap();fs::remove_dir_all(root).unwrap();
 }
}
impl Document{
 pub fn gasp(&self)->(u32,bool,bool){use norad::fontinfo::GaspBehavior;self.font.font_info.open_type_gasp_range_records.as_ref().and_then(|v|v.last()).map(|r|(r.range_max_ppem,r.range_gasp_behavior.contains(&GaspBehavior::Gridfit),r.range_gasp_behavior.contains(&GaspBehavior::DoGray))).unwrap_or((65535,true,true))}
 pub fn set_gasp(&mut self,max:u32,grid:bool,gray:bool)->Result<(),String>{use norad::fontinfo::{GaspRangeRecord,GaspBehavior};let mut records=self.font.font_info.open_type_gasp_range_records.clone().unwrap_or_default();if records.len()>1&&records[records.len()-2].range_max_ppem>=max{return Err(text::GASP_ORDER().into());}let mut behavior=records.last().map(|r|r.range_gasp_behavior.iter().copied().filter(|b|matches!(b,GaspBehavior::SymmetricGridfit|GaspBehavior::SymmetricSmoothing)).collect::<Vec<_>>()).unwrap_or_default();if grid{behavior.push(GaspBehavior::Gridfit);}if gray{behavior.push(GaspBehavior::DoGray);}let record=GaspRangeRecord{range_max_ppem:max,range_gasp_behavior:behavior};if let Some(last)=records.last_mut(){*last=record;}else{records.push(record);}self.font.font_info.open_type_gasp_range_records=Some(records);Ok(())}
 pub fn upm(&self)->i32{self.font.font_info.units_per_em.as_ref().map(|v|v.as_f64().round() as i32).unwrap_or(1000).max(1)}
 pub fn kerning_model(&self)->font_editor_core::KerningModel{
  use font_editor_core::KerningModel;
  let mut km=KerningModel::default();
  for (name,members) in &self.font.groups {
   let k=name.as_str();
   if KerningModel::is_kern_group(k) {
    km.groups.insert(k.to_string(),members.iter().map(|m|m.as_str().to_string()).collect());
   }
  }
  for (left,rights) in &self.font.kerning {
   for (right,val) in rights {
    km.pairs.insert((left.as_str().to_string(),right.as_str().to_string()),val.round() as i32);
   }
  }
  km
 }
 pub fn apply_kerning_model(&mut self,km:&font_editor_core::KerningModel)->Result<(),String>{
  use font_editor_core::KerningModel;
  let upm=self.upm();
  for &val in km.pairs.values(){KerningModel::validate_value(val,upm)?;}
  // Preserve all non-kerning groups untouched.
  self.font.groups.retain(|k,_|!KerningModel::is_kern_group(k.as_str()));
  for (k,members) in &km.groups {
   if KerningModel::is_kern_group(k) {
    let name=norad::Name::new(k).map_err(|e|e.to_string())?;
    let list:Result<Vec<_>,_>=members.iter().map(|m|norad::Name::new(m).map_err(|e|e.to_string())).collect();
    self.font.groups.insert(name,list?);
   }
  }
  let mut next_kern:norad::Kerning=Default::default();
  for ((l,r),&val) in &km.pairs {
   let ln=norad::Name::new(l).map_err(|e|e.to_string())?;
   let rn=norad::Name::new(r).map_err(|e|e.to_string())?;
   next_kern.entry(ln).or_default().insert(rn,val as f64);
  }
  self.font.kerning=next_kern;
  Ok(())
 }
}
#[cfg(test)]mod stage3_io_tests{
 use super::*;
 #[test]fn t47_kerning_groups_and_non_kern_groups_roundtrip(){
  let root=std::env::temp_dir().join(format!("ZZTest-font-stage3-io-{}",std::process::id()));
  fs::create_dir_all(&root).unwrap();
  let path=root.join("ZZTest-stage3.ufo");
  let mut d=Document::default();
  let a=d.ensure_char('A');let v=d.ensure_char('V');
  let mut g_a=Glyph::default();g_a.contours.push(font_editor_core::rectangle((50.,0.).into(),(450.,700.).into()));
  g_a.anchors.push(font_editor_core::Anchor{name:"top".into(),x:250.,y:720.});
  d.set_model(&a,&g_a).unwrap();
  d.font.groups.insert(norad::Name::new("custom.mygroup").unwrap(),vec![norad::Name::new(&a).unwrap()]);
  let mut km=d.kerning_model();
  km.add_to_group("public.kern1.A",&a,false).unwrap();
  km.add_to_group("public.kern2.V",&v,false).unwrap();
  assert!(km.add_to_group("public.kern1.Other",&a,false).is_err());
  km.set_effective(&a,&v,-60,1000).unwrap();
  assert!(km.set_effective(&a,&v,-1200,1000).is_err());
  d.apply_kerning_model(&km).unwrap();
  d.save_project(&path).unwrap();
  let (reopened,_)=Document::open(&path).unwrap();
  assert!(reopened.font.groups.contains_key("custom.mygroup"));
  let rkm=reopened.kerning_model();
  assert_eq!(rkm.resolve(&a,&v).value,-60);
  assert_eq!(reopened.model(&a).unwrap().anchors[0].x,250.);
  fs::remove_dir_all(root).unwrap();
 }
}
#[cfg(test)]mod extended_project_tests{
 use super::*;
 #[test]fn t05_t31_bad_project_files_rejected_and_component_identifiers_retained(){
  let root=std::env::temp_dir().join(format!("ZZTest-font-stage2-invalid-{}",std::process::id()));fs::create_dir_all(&root).unwrap();let path=root.join("ZZTest-invalid.ufo");let mut d=Document::default();let b=d.ensure_char('B');d.font.layers.default_layer_mut().get_glyph_mut(&b).unwrap().codepoints.insert('a');d.font.save(&path).unwrap();let err=Document::open(&path).err().unwrap();assert!(err.contains("a / B")||err.contains("B / a"));
  let mut d=Document::default();let b=d.ensure_char('B');d.font.layers.default_layer_mut().get_glyph_mut("a").unwrap().components.push(norad::Component::new(norad::Name::new(&b).unwrap(),norad::AffineTransform::default(),None));d.font.layers.default_layer_mut().get_glyph_mut(&b).unwrap().components.push(norad::Component::new(norad::Name::new("a").unwrap(),norad::AffineTransform::default(),None));d.font.save(&path).unwrap();assert!(Document::open(&path).is_err());
  let mut d=Document::default();let b=d.ensure_char('B');let id=norad::Identifier::new("ZZTest-component").unwrap();d.font.layers.default_layer_mut().get_glyph_mut(&b).unwrap().components.push(norad::Component::new(norad::Name::new("a").unwrap(),norad::AffineTransform::default(),Some(id.clone())));let mut model=d.model(&b).unwrap();model.width=710.;d.set_model(&b,&model).unwrap();assert_eq!(d.font.get_glyph(&b).unwrap().components[0].identifier(),Some(&id));d.save_project(&path).unwrap();assert_eq!(Document::open(&path).unwrap().0.font.get_glyph(&b).unwrap().components[0].identifier(),Some(&id));fs::remove_dir_all(root).unwrap();
 }
 #[test]fn rename_updates_components_groups_kerning_order_and_protects_feature_code(){
  let mut d=Document::default();d.font.groups.insert(norad::Name::new("public.kern1.ZZTest").unwrap(),vec![norad::Name::new("a").unwrap()]);d.font.kerning.insert(norad::Name::new("a").unwrap(),[(norad::Name::new("a").unwrap(),-25.)].into_iter().collect());d.font.lib.insert("public.glyphOrder".into(),plist::Value::Array(vec![plist::Value::String("a".into())]));d.rename_many(&[("a".into(),"ZZTestRenamed".into())]).unwrap();assert_eq!(d.font.groups.values().next().unwrap()[0].as_str(),"ZZTestRenamed");assert!(d.font.kerning.contains_key("ZZTestRenamed"));assert_eq!(d.font.lib["public.glyphOrder"].as_array().unwrap()[0].as_string(),Some("ZZTestRenamed"));d.font.features="feature liga { } liga;".into();assert!(d.rename_many(&[("ZZTestRenamed".into(),"ZZTestBlocked".into())]).is_err());assert!(d.font.get_glyph("ZZTestRenamed").is_some());
 }
}
