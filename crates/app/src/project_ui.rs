use super::*;
impl EditorApp{
 pub fn info_ui(&mut self,ui:&mut egui::Ui){
  let before=self.snapshot();let mut applied=false;let required_error=self.stage.error==text::REQUIRED_ERROR();let metric_error=self.stage.error==text::METRIC_ERROR();ui.heading(text::FONTINFO());ui.add_space(8.);let i=&mut self.stage.info;
  egui::ScrollArea::vertical().show(ui,|ui|{egui::Grid::new("font-info-grid").num_columns(2).spacing([16.,8.]).show(ui,|ui|{
   for(label,value)in[(text::FULLNAME(),&mut i.full_name),(text::FAMILY(),&mut i.family),(text::STYLE(),&mut i.style),(text::COPYRIGHT(),&mut i.copyright)]{ui.label(label);ui.vertical(|ui|{ui.add(egui::TextEdit::singleline(value).desired_width(250.));if required_error&&value.trim().is_empty()&&(label==text::FAMILY()||label==text::STYLE()){ui.colored_label(ui.visuals().error_fg_color,text::REQUIRED_ERROR());}});ui.end_row();}
   ui.label(text::VERSION_MAJOR());ui.add(egui::DragValue::new(&mut i.major).range(0..=65535));ui.end_row();ui.label(text::VERSION_MINOR());ui.add(egui::DragValue::new(&mut i.minor).range(0..=999));ui.end_row();ui.label(text::UPM());ui.add(egui::DragValue::new(&mut i.upm).range(16..=16384));ui.end_row();
   for(label,v)in[text::ASCENDER(),text::CAPHEIGHT(),text::XHEIGHT(),text::DESCENDER()].into_iter().zip(&mut i.metrics){ui.label(label);ui.add(egui::DragValue::new(v).range(-16384.0..=16384.0));ui.end_row();}
   if metric_error{ui.label("");ui.colored_label(ui.visuals().error_fg_color,text::METRIC_ERROR());ui.end_row();}
  });if self.stage.settings.pro{ui.separator();egui::CollapsingHeader::new(text::ADVANCED()).default_open(true).show(ui,|ui|{egui::Grid::new("font-info-pro").num_columns(2).spacing([16.,8.]).show(ui,|ui|{ui.label(text::OS2_WEIGHT());ui.add(egui::DragValue::new(&mut i.weight).range(1..=1000));ui.end_row();for(label,v)in[text::HHEA_ASC(),text::HHEA_DESC(),text::HHEA_GAP()].into_iter().zip(&mut i.hhea){ui.label(label);ui.add(egui::DragValue::new(v).range(-32768..=32767));ui.end_row();}ui.label(text::GASP());ui.add(egui::DragValue::new(&mut i.gasp).range(0..=65535));ui.end_row();ui.label(text::GASP_BEHAVIOR());ui.horizontal(|ui|{ui.checkbox(&mut i.gasp_grid,text::GRIDFIT());ui.checkbox(&mut i.gasp_gray,text::GRAYSCALE());});ui.end_row();});});}
   ui.add_space(8.);if ui.button(text::VALIDATE_INFO()).clicked(){match i.apply(&mut self.document,self.stage.settings.pro){Ok(())=>{applied=true;self.stage.metadata_dirty=true;self.snap.metric_y=self.document.metrics();self.stage.error.clear();self.status=text::INFO_SAVED().into();self.file_error=false;self.stage.status_at=std::time::Instant::now();},Err(e)=>self.stage.error=e}}if !self.stage.error.is_empty()&&!required_error&&!metric_error{ui.colored_label(ui.visuals().error_fg_color,&self.stage.error);}
  });if applied{self.stage.info=stage2::Info::load(&self.document);self.record_project(before);}
 }
 pub fn project_popups(&mut self,ctx:&egui::Context){
  if let Some(kind)=self.stage.popup{let title=match kind{"add"=>text::ADD_GLYPH(),"remove"=>text::REMOVE_GLYPH(),"accent"=>text::ACCENT(),_=>text::RENAME()};let mut open=true;
   egui::Window::new(title).title_bar(false).collapsible(false).resizable(false).default_width(360.).anchor(egui::Align2::CENTER_CENTER,Vec2::ZERO).show(ctx,|ui|{
    if preferences::dialog_header(ui,title){open=false;}
    match kind{"add"=>{ui.label(text::NAME());ui.text_edit_singleline(&mut self.stage.name);ui.label(text::CHARACTER());ui.text_edit_singleline(&mut self.stage.character);},"remove"=>{ui.label(text::REMOVE_CONFIRM());ui.monospace(&self.active_name);},"accent"=>{ui.label(text::BASE());ui.text_edit_singleline(&mut self.stage.base);ui.label(text::ACCENT_MARK());ui.text_edit_singleline(&mut self.stage.accent);ui.label(text::TARGET());ui.text_edit_singleline(&mut self.stage.character);},_=>{ui.label(text::RENAME_HINT());ui.add(egui::TextEdit::multiline(&mut self.stage.rename).desired_rows(6).desired_width(340.));}}
    if ui.button(if kind=="remove"{text::REMOVE_GLYPH()}else{text::APPLY()}).clicked(){self.project_action(kind);}if !self.stage.error.is_empty(){ui.colored_label(ui.visuals().error_fg_color,&self.stage.error);}
   });if !open{self.stage.popup=None;}
  }
 }
 pub fn components_ui(&mut self,ui:&mut egui::Ui){
  let names=self.document.names();egui::ComboBox::from_id_salt("component-base").selected_text(if self.stage.base.is_empty(){text::BASE()}else{&self.stage.base}).width(ui.available_width()-12.).show_ui(ui,|ui|{for n in names.iter().filter(|n|**n!=self.active_name){ui.selectable_value(&mut self.stage.base,n.clone(),n);}});
  if self.panel_icon_button(ui,"insert_component",text::INSERT_COMPONENT(),!self.stage.base.is_empty(),text::get("NO_COMPONENT_BASE")).clicked(){let c=font_editor_core::Component{base:self.stage.base.clone(),transform:[1.,0.,0.,1.,0.,0.]};let mut next=self.glyph.clone();next.components.push(c);match font_editor_core::validate_components(&self.active_name,&next,|n|self.model(n).ok_or_else(||text::ERROR().into())){Ok(())=>self.edit(|g|*g=next),Err(e)=>self.fail(e)}}
  let mut remove=None;let mut changed=None;for(index,c)in self.glyph.components.iter().enumerate(){ui.horizontal(|ui|{ui.label(&c.base);if preferences::close_icon_button(ui,text::REMOVE_COMPONENT()).clicked(){remove=Some(index);}});if self.stage.settings.pro{let mut x=c.transform[4];let mut y=c.transform[5];ui.horizontal(|ui|{ui.monospace("X");let a=ui.add(egui::DragValue::new(&mut x));ui.monospace("Y");let b=ui.add(egui::DragValue::new(&mut y));if a.changed()||b.changed(){changed=Some((index,x,y));}});}}
  if let Some(index)=remove{self.edit(|g|{g.components.remove(index);});}if let Some((i,x,y))=changed{self.edit(|g|{g.components[i].transform[4]=x;g.components[i].transform[5]=y;});}
 }
}
