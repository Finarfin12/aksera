use font_editor_core::{Contour, Glyph, Node, Point};
use skrifa::{FontRef,MetadataProvider,instance::{Size,LocationRef},outline::{DrawSettings,OutlinePen}};
use std::{cell::RefCell,collections::BTreeMap};

pub struct SystemGuide {
    bytes: Option<Vec<u8>>,
    cache: RefCell<BTreeMap<char,Glyph>>,
}
impl Default for SystemGuide {
    fn default()->Self {
        // Read the Windows font in place. Never copy or bundle it with the application.
        let bytes=[r"C:\Windows\Fonts\segoeui.ttf",r"C:\Windows\Fonts\arial.ttf"]
            .into_iter().find_map(|p|std::fs::read(p).ok().filter(|b|FontRef::new(b).is_ok()));
        Self {bytes,cache:RefCell::new(BTreeMap::new())}
    }
}
pub fn installed_fonts()->Vec<String>{let mut v=std::fs::read_dir(r"C:\Windows\Fonts").into_iter().flatten().filter_map(Result::ok).filter_map(|e|{let n=e.file_name().to_string_lossy().into_owned();n.to_lowercase().ends_with(".ttf").then_some(n)}).collect::<Vec<_>>();v.sort();v}
impl SystemGuide {
    pub fn set_font(&mut self,name:&str){if std::path::Path::new(name).file_name().and_then(|n|n.to_str())!=Some(name){return;}if let Ok(bytes)=std::fs::read(std::path::Path::new(r"C:\Windows\Fonts").join(name)){if FontRef::new(&bytes).is_ok(){self.bytes=Some(bytes);self.cache.borrow_mut().clear();}}}
    pub fn available(&self)->bool {self.bytes.is_some()}
    pub fn font_bytes(&self)->Option<&[u8]> {self.bytes.as_deref()}
    pub fn model(&self,ch:char)->Option<Glyph> {
        if let Some(g)=self.cache.borrow().get(&ch){return Some(g.clone());}
        let font=FontRef::new(self.bytes.as_ref()?).ok()?;
        let id=font.charmap().map(ch)?;
        let outlines=font.outline_glyphs();let outline=outlines.get(id)?;
        let mut pen=Pen::default();
        outline.draw(DrawSettings::unhinted(Size::unscaled(),LocationRef::default()),&mut pen).ok()?;
        pen.finish();let model=Glyph{contours:pen.contours,width:600.0,components:vec![],anchors:vec![] };
        self.cache.borrow_mut().insert(ch,model.clone());Some(model)
    }
    pub fn fitted(&self,ch:char,width:f64,metrics:&[f64])->Option<Glyph> {
        let mut g=self.model(ch)?;let b=g.bounds()?;
        let xheight=*metrics.get(2).unwrap_or(&500.0);
        let cap=*metrics.get(3).unwrap_or(&700.0);
        let ascender=*metrics.get(4).unwrap_or(&800.0);
        let descender=*metrics.first().unwrap_or(&-200.0);
        let top=if ch.is_uppercase()||ch.is_numeric(){cap}
            else if "bdfhkltij".contains(ch){ascender}else{xheight};
        let bottom=if "gjpqy".contains(ch){descender}else{0.0};
        let scale=(top-bottom)/b.height().max(1.0);
        g.transform(kurbo::Affine::scale(scale));
        let scaled=g.bounds()?;
        g.translate((width-scaled.width())*0.5-scaled.x0,bottom-scaled.y0);
        g.width=width;Some(g)
    }
}

#[derive(Default)]
struct Pen {contours:Vec<Contour>, current:Contour}
impl Pen {
    fn finish(&mut self) {if !self.current.nodes.is_empty(){self.contours.push(std::mem::take(&mut self.current));}}
    fn cubic(&mut self,c1:Point,c2:Point,end:Point) {
        if let Some(last)=self.current.nodes.last_mut(){last.outgoing=Some(c1);}
        let mut n=Node::corner(end);n.incoming=Some(c2);self.current.nodes.push(n);
    }
}
impl OutlinePen for Pen {
    fn move_to(&mut self,x:f32,y:f32) {self.finish();self.current.nodes.push(Node::corner((x as f64,y as f64).into()));}
    fn line_to(&mut self,x:f32,y:f32) {self.current.nodes.push(Node::corner((x as f64,y as f64).into()));}
    fn quad_to(&mut self,cx:f32,cy:f32,x:f32,y:f32) {
        let Some(last)=self.current.nodes.last() else {return;};
        let end=Point::new(x as f64,y as f64);let q=Point::new(cx as f64,cy as f64);
        self.cubic(last.p.lerp(q,2.0/3.0),end.lerp(q,2.0/3.0),end);
    }
    fn curve_to(&mut self,x1:f32,y1:f32,x2:f32,y2:f32,x:f32,y:f32) {self.cubic((x1 as f64,y1 as f64).into(),(x2 as f64,y2 as f64).into(),(x as f64,y as f64).into());}
    fn close(&mut self) {
        if self.current.nodes.len()>1 && self.current.nodes.first().unwrap().p==self.current.nodes.last().unwrap().p {
            let last=self.current.nodes.pop().unwrap();self.current.nodes[0].incoming=last.incoming;
        }
        self.current.closed=true;self.finish();
    }
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn t20_runtime_font_guides_fit_metrics_without_editing_model() {
        let guides=SystemGuide::default();assert!(guides.available());
        for (ch,y0,y1) in [('A',0.0,700.0),('a',0.0,500.0),('g',-200.0,500.0),('5',0.0,700.0)] {
            let empty=Glyph::default();let g=guides.fitted(ch,600.0,&[-200.0,0.0,500.0,700.0,800.0]).unwrap();
            let r=g.bounds().unwrap();assert!((r.y0-y0).abs()<1e-8);assert!((r.y1-y1).abs()<1e-8);assert!((r.center().x-300.0).abs()<1e-8);assert!(g.node_count()>0);assert_eq!(empty.node_count(),0);
        }
    }
}
