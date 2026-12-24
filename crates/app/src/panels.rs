use super::*;


impl EditorApp {
    pub(super) fn backdrop(&self)->Color32 {
        if self.dark {Color32::from_rgb(28,30,34)}else{Color32::from_rgb(239,240,242)}
    }
    pub(super) fn theme(ctx: &egui::Context, dark: bool) {
        let mut visuals = if dark {egui::Visuals::dark()} else {egui::Visuals::light()};
        visuals.selection.bg_fill = Color32::from_rgb(40,103,160);
        visuals.selection.stroke = Stroke::new(1.0,Color32::WHITE);
        visuals.panel_fill = if dark {Color32::from_rgb(31,33,37)} else {Color32::from_rgb(246,247,248)};
        visuals.widgets.inactive.corner_radius=egui::CornerRadius::same(4);
        visuals.widgets.hovered.corner_radius=egui::CornerRadius::same(4);
        visuals.widgets.active.corner_radius=egui::CornerRadius::same(4);
        let fg=if dark{Color32::from_rgb(224,226,230)}else{Color32::from_rgb(47,50,56)};
        visuals.widgets.noninteractive.fg_stroke.color=fg;visuals.widgets.inactive.fg_stroke.color=fg;visuals.widgets.hovered.fg_stroke.color=fg;visuals.widgets.active.fg_stroke.color=fg;
        visuals.widgets.noninteractive.bg_stroke.color=if dark{Color32::from_rgb(62,65,72)}else{Color32::from_rgb(205,208,214)};
        visuals.widgets.inactive.bg_stroke=Stroke::new(1.0,if dark{Color32::from_rgb(84,88,96)}else{Color32::from_rgb(170,175,183)});
        visuals.weak_text_color=Some(if dark{Color32::from_rgb(174,178,186)}else{Color32::from_rgb(92,97,106)});
        ctx.set_visuals(visuals);
        ctx.global_style_mut(|s| {
            s.spacing.item_spacing=Vec2::new(8.0,4.0);
            s.spacing.button_padding=Vec2::new(8.0,4.0);
            s.spacing.interact_size.y=28.0;
            s.text_styles.insert(egui::TextStyle::Body,egui::FontId::proportional(13.));s.text_styles.insert(egui::TextStyle::Button,egui::FontId::proportional(13.));s.text_styles.insert(egui::TextStyle::Small,egui::FontId::proportional(12.));s.text_styles.insert(egui::TextStyle::Heading,egui::FontId::proportional(15.));
        });
    }

    pub(super) fn card(&self, ui: &egui::Ui) -> egui::Frame {
        egui::Frame::new().inner_margin(8).corner_radius(4)
            .fill(if self.dark {Color32::from_rgb(39,41,45)} else {Color32::from_rgb(255,255,255)})
            .stroke(Stroke::new(1.0,ui.visuals().widgets.noninteractive.bg_stroke.color))
    }

    pub(super) fn reference_model(&self)->Option<Glyph> {
        let name=self.document.find_char(self.reference.chars().next()?)?;
        if name==self.active_name {return None;}
        self.resolved_model(&name)
    }
    pub(super) fn spacing_ui(&mut self,ui:&mut egui::Ui){
        let before=self.glyph.clone();
        let (mut left,mut right)=self.active_bearings();let mut width=self.glyph.width;
        ui.columns(3,|cols| {
            cols[0].label(text::LEFT());
            if cols[0].add(egui::DragValue::new(&mut left).range(-10000.0..=10000.0).speed(1.0)).changed(){self.set_left_active(left);}
            cols[1].label(text::WIDTH());
            if cols[1].add(egui::DragValue::new(&mut width).range(1.0..=10000.0).speed(1.0)).changed(){self.glyph.width=width;}
            cols[2].label(text::RIGHT());
            if cols[2].add(egui::DragValue::new(&mut right).range(-10000.0..=10000.0).speed(1.0)).changed(){self.set_right_active(right);}
        });
        self.record_edit(before);
        if self.command_ui(ui,"center",self.active_bounds().is_some(),false,true).clicked(){self.dispatch("center");}
        
    }
    pub(super) fn point_ui(&mut self,ui:&mut egui::Ui){
        if let Some(t)=self.selection {
            if let Some(p)=self.point(t) {
                let mut x=p.x;let mut y=p.y;let before=self.glyph.clone();let mut changed=false;
                if self.stage.settings.pro{ui.columns(2,|cols| {
                    cols[0].label("X");changed|=cols[0].add(egui::DragValue::new(&mut x).speed(1.0).range(-10000.0..=10000.0)).changed();
                    cols[1].label("Y");changed|=cols[1].add(egui::DragValue::new(&mut y).speed(1.0).range(-10000.0..=10000.0)).changed();
                });
                }
                if changed {if let Some(n)=self.glyph.contours.get_mut(t.c).and_then(|c|c.nodes.get_mut(t.n)){match t.part {Part::Anchor=>n.move_to((x,y).into()),Part::In=>n.handle(true,(x,y).into()),Part::Out=>n.handle(false,(x,y).into())}}self.record_edit(before);}
                ui.horizontal_wrapped(|ui| {
                    if self.command_ui(ui,"smooth",true,false,true).clicked(){self.dispatch("smooth");}
                    if self.command_ui(ui,"corner",true,false,true).clicked(){self.dispatch("corner");}
                    if self.command_ui(ui,"straighten",true,false,true).clicked(){self.dispatch("straighten");}
                });
            }
        } else {ui.small(text::NO_POINT());}
        
    }
    pub(super) fn transform_ui(&mut self,ui:&mut egui::Ui){
        let has_shape=self.active_bounds().is_some();
        ui.columns(3,|cols| {
            cols[0].label(text::SCALE());cols[0].add(egui::DragValue::new(&mut self.transform_scale).range(1.0..=1000.0));
            cols[1].label(text::ROTATE());cols[1].add(egui::DragValue::new(&mut self.transform_rotation).range(-360.0..=360.0));
            cols[2].label(text::SLANT());cols[2].add(egui::DragValue::new(&mut self.transform_slant).range(-75.0..=75.0));
        });
        ui.horizontal_wrapped(|ui| {
            if self.command_ui(ui,"mirror_h",has_shape,false,true).clicked(){self.dispatch("mirror_h");}
            if self.command_ui(ui,"mirror_v",has_shape,false,true).clicked(){self.dispatch("mirror_v");}
            if self.command_ui(ui,"transform",has_shape,false,true).clicked(){self.dispatch("transform");}
        });
        
    }
    pub(super) fn outline_ui(&mut self,ui:&mut egui::Ui){
        ui.horizontal_wrapped(|ui| {
            for id in ["delete_point","clear","close","reverse"] {
                let enabled=self.command_enabled(id);
                if self.command_ui(ui,id,enabled,false,true).clicked(){self.dispatch(id);}
            }
        });
        let closed=self.glyph.contours.iter().filter(|c|c.closed).count();
        ui.small(format!("{} / {} {}",self.glyph.contours.len(),self.glyph.node_count(),text::COUNTS()));
        ui.small(format!("{closed} {} · {} {}",text::CLOSED(),self.glyph.contours.len()-closed,text::OPENED()));
        
    }
    pub(super) fn reference_ui(&mut self,ui:&mut egui::Ui){
        ui.horizontal(|ui|{
            ui.selectable_value(&mut self.stage.compare_source,0,text::get("REF_SOURCE_CHAR"));
            ui.selectable_value(&mut self.stage.compare_source,1,text::get("REF_SOURCE_OWN"));
        });
        if self.stage.compare_source==0 {
            ui.label(text::CHARACTER());
            ui.add(egui::TextEdit::singleline(&mut self.reference).desired_width(ui.available_width()).hint_text(text::REFERENCE_PLACEHOLDER()));
            ui.checkbox(&mut self.reference_visible,text::SHOW_BEHIND());
            let ref_enabled=self.reference_model().as_ref().is_some_and(|g|g.node_count()>0);
            if self.command_ui(ui,"reference_copy",ref_enabled,false,true).clicked(){self.dispatch("reference_copy");}
        } else {
            let names=self.document.names();
            ui.label(text::get("COMPARE_GLYPH"));
            egui::ComboBox::from_id_salt("compare-glyph-select")
                .selected_text(if self.stage.compare_glyph.is_empty(){text::get("COMPARE_GLYPH")}else{&self.stage.compare_glyph})
                .width(ui.available_width()-10.0)
                .show_ui(ui,|ui|{
                    for n in names.iter().filter(|n|**n!=self.active_name){
                        ui.selectable_value(&mut self.stage.compare_glyph,n.clone(),n);
                    }
                });
            ui.checkbox(&mut self.stage.compare_visible,text::SHOW_BEHIND());
        }
    }
    pub(super) fn glyph_map_ui(&mut self,ui:&mut egui::Ui,overview:bool){
        let cat_names=[text::CAPITAL(),text::LOWER(),text::DIGITS(),text::PUNCT(),text::EXTRA()];
        let cat_tips=[text::get("CAT_TIP_0"),text::get("CAT_TIP_1"),text::get("CAT_TIP_2"),text::get("CAT_TIP_3"),text::get("CAT_TIP_4")];
        ui.horizontal(|ui|{
            ui.spacing_mut().item_spacing.x=4.0;
            for index in 0..5 {
                let all_chars=font_editor_core::western_latin(index);
                let cat_filled=all_chars.iter().filter(|&&ch|self.document.find_char(ch).and_then(|name|self.resolved_model(&name)).is_some_and(|g|g.node_count()>0)).count();
                let selected=self.category==index;
                let r=ui.add(egui::Button::selectable(selected," ").min_size(Vec2::new(30.0,28.0)));
                let col=if selected{ui.visuals().selection.stroke.color}else{ui.visuals().text_color()};
                let p=ui.painter();
                let c=r.rect.center();
                match index {
                    0=>{p.text(c,egui::Align2::CENTER_CENTER,"A",egui::FontId::proportional(13.5),col);}
                    1=>{p.text(c,egui::Align2::CENTER_CENTER,"a",egui::FontId::proportional(13.5),col);}
                    2=>{p.text(c,egui::Align2::CENTER_CENTER,"12",egui::FontId::proportional(12.5),col);}
                    3=>{p.text(c,egui::Align2::CENTER_CENTER,"?!",egui::FontId::proportional(13.0),col);}
                    _=>{
                        p.rect_stroke(Rect::from_center_size(c,Vec2::new(15.0,15.0)),2.0,Stroke::new(1.2,col),egui::StrokeKind::Middle);
                        for dx in [-3.5_f32,0.0,3.5] { p.circle_filled(c+Vec2::new(dx,0.0),1.15,col); }
                    }
                }
                r.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,true,cat_names[index]));
                let tip=format!("{} · {cat_filled}/{} {}",cat_tips[index],all_chars.len(),text::COUNTER());
                if r.on_hover_text(tip).clicked(){self.category=index;}
            }
        });
        ui.add(egui::TextEdit::singleline(&mut self.stage.search).desired_width(if overview{240.0}else{ui.available_width()}).hint_text(text::SEARCH()));
        ui.horizontal_wrapped(|ui|{for id in ["add_glyph","delete_glyph","accent","rename"]{if commands::available(commands::command(id),self.stage.settings.pro)&&self.command_ui(ui,id,true,false,true).clicked(){self.dispatch(id);}}});
        let chars=self.category_chars();
        let filled=chars.iter().filter(|&&ch|self.document.find_char(ch).and_then(|name|self.resolved_model(&name)).is_some_and(|g|g.node_count()>0)).count();
        let label=format!("{filled}/{} {}",chars.len(),text::COUNTER());
        if overview{ui.label(label);ui.add(egui::ProgressBar::new(if chars.is_empty(){0.0}else{filled as f32/chars.len() as f32}).desired_width(240.0).desired_height(6.0));ui.weak(text::OVERVIEW_HINT());}else{ui.small(label);}
        ui.add_space(4.0);
        let mut scroll=egui::ScrollArea::vertical().id_salt(if overview{"overview-scroll"}else{"glyph-scroll"}).auto_shrink([false,false]);
        if !overview{scroll=scroll.max_height(250.0);}
        scroll.show(ui,|ui|{
            let gap=6.0;let available=ui.available_width();
            let (columns,tile)=if overview{let c=((available+gap)/(80.0+gap)).floor().max(1.0) as usize;(c,((available-gap*(c-1) as f32)/c as f32).min(120.0))}else{let c=if available>220.0{5}else{4};(c,(available-gap*(c-1) as f32)/c as f32)};
            egui::Grid::new(if overview{"overview-grid"}else{"glyph-grid"}).spacing([gap,gap]).show(ui,|ui|{
                for (i,ch) in chars.iter().enumerate() {
                    let name=self.document.find_char(*ch);
                    let model=name.as_ref().and_then(|n|self.resolved_model(n));
                    let selected=name.as_ref()==Some(&self.active_name);
                    let (rect,response)=ui.allocate_exact_size(Vec2::new(tile,tile*1.22),Sense::click());
                    response.widget_info(||egui::WidgetInfo::labeled(egui::Role::Button,true,format!("{} {ch}",text::GLYPH_NAME())));
                    let bg=if selected {if self.dark {Color32::from_rgb(42,61,77)}else{Color32::from_rgb(222,235,248)}} else {ui.visuals().extreme_bg_color};
                    ui.painter().rect_filled(rect,4.0,bg);
                    ui.painter().rect_stroke(rect,4.0,Stroke::new(if selected {2.0}else{0.7},if selected {Color32::from_rgb(40,103,160)}else{ui.visuals().widgets.noninteractive.bg_stroke.color}),egui::StrokeKind::Inside);
                    if name.as_ref().is_some_and(|n|self.agent.highlight.contains(n)) {ui.painter().rect_stroke(rect.shrink(2.0),4.0,Stroke::new(2.0,Color32::from_rgb(226,140,30)),egui::StrokeKind::Inside);}
                    let preview_glyph=name.as_ref().and_then(|n|self.agent.live.shapes.get(n));
                    if let Some(pg)=preview_glyph {
                        let p_col=crate::agent_live::preview_color(self.dark);
                        render::thumbnail(ui.painter(),pg,rect.shrink(5.0),p_col,self.fill);
                        ui.painter().rect_stroke(rect.shrink(2.0),4.0,Stroke::new(1.5,p_col),egui::StrokeKind::Inside);
                        ui.painter().circle_filled(Pos2::new(rect.left()+6.0,rect.top()+6.0),3.0,p_col);
                    }
                    else if let Some(g)=model.filter(|g|g.node_count()>0) {render::thumbnail(ui.painter(),&g,rect.shrink(5.0),ui.visuals().text_color(),self.fill);}
                    else if self.system_guide.available() {ui.painter().text(rect.center(),egui::Align2::CENTER_CENTER,ch.to_string(),egui::FontId::new(tile*0.95,egui::FontFamily::Name("guide-system".into())),if self.dark{Color32::from_rgb(78,80,85)}else{Color32::from_rgb(197,199,203)});}
                    else {ui.painter().text(rect.center(),egui::Align2::CENTER_CENTER,ch.to_string(),egui::FontId::proportional(tile*0.72),ui.visuals().weak_text_color());}
                    let err_tip = name.as_deref().and_then(|n| self.glyph_error_tooltip(n));
                    if err_tip.is_some() {
                        ui.painter().circle_filled(Pos2::new(rect.right() - 6.0, rect.top() + 6.0), 3.0, Color32::from_rgb(220, 56, 56));
                    }
                    let base_tip = format!("{ch}  ·  U+{:04X}", *ch as u32);
                    let full_tip = match err_tip { Some(t) => format!("{base_tip}\n{t}"), None => base_tip };
                    let response=response.on_hover_text(full_tip);
                    if overview{if response.double_clicked(){self.open_char(*ch);}else if response.clicked(){self.switch_char(*ch);}}
                    else if response.clicked(){self.open_char(*ch);}
                    if (i+1)%columns==0 {ui.end_row();}
                }
            });
        });
        if !overview{egui::ComboBox::from_id_salt("all-glyphs").selected_text(text::ALL_GLYPHS()).width(ui.available_width()-10.0).show_ui(ui,|ui| {
            for name in self.document.names() {if ui.selectable_label(name==self.active_name,&name).clicked(){self.open_glyph(name);}}
        });}
    }
}
