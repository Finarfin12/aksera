use kurbo::{CubicBez, ParamCurve, ParamCurveArclen};
pub use kurbo::Point;

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub p: Point,
    pub incoming: Option<Point>,
    pub outgoing: Option<Point>,
    pub smooth: bool,
}
impl Node {
    pub fn corner(p: Point) -> Self { Self { p, incoming: None, outgoing: None, smooth: false } }
    pub fn move_to(&mut self, p: Point) {
        let d = p - self.p;
        self.p = p;
        self.incoming = self.incoming.map(|p| p + d);
        self.outgoing = self.outgoing.map(|p| p + d);
    }
    pub fn handle(&mut self, incoming: bool, p: Point) {
        let old_other = if incoming { self.outgoing } else { self.incoming };
        if incoming { self.incoming = Some(p); } else { self.outgoing = Some(p); }
        let d = p - self.p;
        if self.smooth && d.hypot() > 1e-9 {
            let length = old_other.map_or(d.hypot(), |p| p.distance(self.p));
            let opposite = self.p - d * (length / d.hypot());
            if incoming { self.outgoing = Some(opposite); } else { self.incoming = Some(opposite); }
        }
    }
    pub fn set_smooth(&mut self, smooth: bool) {
        self.smooth = smooth;
        if smooth {
            let p = self.outgoing.unwrap_or(self.p + (55.0, 0.0));
            self.handle(false, p);
        }
    }
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Contour { pub nodes: Vec<Node>, pub closed: bool }
impl Contour {
    pub fn segments(&self) -> usize { if self.closed { self.nodes.len() } else { self.nodes.len().saturating_sub(1) } }
    pub fn curve(&self, i: usize) -> Option<CubicBez> {
        if i >= self.segments() { return None; }
        let a = &self.nodes[i];
        let b = &self.nodes[(i + 1) % self.nodes.len()];
        // A line is represented as a cubic with collinear, equally spaced controls.
        let (p1,p2) = if a.outgoing.is_none() && b.incoming.is_none() {
            (a.p.lerp(b.p, 1.0/3.0), a.p.lerp(b.p, 2.0/3.0))
        } else { (a.outgoing.unwrap_or(a.p), b.incoming.unwrap_or(b.p)) };
        Some(CubicBez::new(a.p,p1,p2,b.p))
    }
    pub fn curve_length(&self, i: usize) -> f64 {
        self.curve(i).map_or(0.0, |c| c.arclen(0.5))
    }
    pub fn split(&mut self, i: usize, t: f64) -> Option<usize> {
        if !(0.001..0.999).contains(&t) { return None; }
        let c = self.curve(i)?;
        let next = (i+1) % self.nodes.len();
        let is_line = self.nodes[i].outgoing.is_none() && self.nodes[next].incoming.is_none();
        let l = c.subsegment(0.0..t);
        let r = c.subsegment(t..1.0);
        self.nodes[i].outgoing = (!is_line).then_some(l.p1);
        self.nodes[next].incoming = (!is_line).then_some(r.p2);
        let mut node = Node::corner(l.p3);
        if !is_line { node.incoming=Some(l.p2); node.outgoing=Some(r.p1); node.smooth=true; }
        self.nodes.insert(i+1,node);
        Some(i+1)
    }
    pub fn nearest(&self, p: Point) -> Option<(usize,f64,f64)> {
        let mut best = None;
        for i in 0..self.segments() {
            let c = self.curve(i)?;
            let mut bt=0.0; let mut bd=f64::INFINITY;
            for k in 0..=64 { let t=k as f64/64.0; let d=c.eval(t).distance(p); if d<bd {bt=t;bd=d;} }
            let mut lo=(bt-1.0/64.0).max(0.0); let mut hi=(bt+1.0/64.0).min(1.0);
            for _ in 0..24 { let a=lo+(hi-lo)/3.0; let b=hi-(hi-lo)/3.0; if c.eval(a).distance(p)<c.eval(b).distance(p) {hi=b;} else {lo=a;} }
            let t=(lo+hi)*0.5; let d=c.eval(t).distance(p);
            if best.is_none_or(|(_,_,old)| d<old) {best=Some((i,t,d));}
        }
        best
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Anchor { pub name: String, pub x: f64, pub y: f64 }
#[derive(Clone, Debug, PartialEq)]
pub struct Glyph { pub contours: Vec<Contour>, pub width: f64, pub components: Vec<Component>, pub anchors: Vec<Anchor> }
#[derive(Clone, Debug, PartialEq)]
pub struct Component { pub base: String, pub transform: [f64;6] }
impl Default for Glyph { fn default() -> Self { Self { contours: vec![], width: 600.0, components: vec![], anchors: vec![] } } }
impl Glyph {
    pub fn delete(&mut self, ci: usize, ni: usize) {
        if let Some(c)=self.contours.get_mut(ci) { if ni<c.nodes.len() { c.nodes.remove(ni); } if c.nodes.len()<3 {c.closed=false;} }
        self.contours.retain(|c| !c.nodes.is_empty());
    }
    pub fn node_count(&self) -> usize { self.contours.iter().map(|c|c.nodes.len()).sum() }
}
#[derive(Clone, Debug)]
pub struct History { past: Vec<Glyph>, future: Vec<Glyph> }
impl Default for History { fn default() -> Self {Self {past:vec![],future:vec![]}} }
impl History {
    pub fn record(&mut self, before: Glyph, after: &Glyph) {
        if &before==after {return;}
        self.past.push(before); if self.past.len()>256 {self.past.remove(0);}
        self.future.clear();
    }
    pub fn undo(&mut self, g: &mut Glyph) -> bool { if let Some(prev)=self.past.pop(){self.future.push(std::mem::replace(g,prev)); true} else {false} }
    pub fn redo(&mut self, g: &mut Glyph) -> bool { if let Some(next)=self.future.pop(){self.past.push(std::mem::replace(g,next));true} else {false} }
    pub fn counts(&self)->(usize,usize) {(self.past.len(),self.future.len())}
}
#[derive(Clone, Debug)]
pub struct Snap { pub grid: bool, pub metrics: bool, pub guides: bool, pub step: f64, pub guide_x: f64, pub guide_y: f64, pub metric_y: Vec<f64> }
impl Default for Snap { fn default()->Self { Self {grid:true,metrics:true,guides:true,step:25.0,guide_x:300.0,guide_y:400.0,metric_y:vec![-200.0,0.0,500.0,700.0,800.0]} } }
impl Snap {
    pub fn apply(&self,p:Point,tolerance:f64)->Point {
        let mut x=p.x;let mut y=p.y;let mut dx=tolerance;let mut dy=tolerance;
        let mut try_x=|v:f64| {let d=(p.x-v).abs();if d<=dx {x=v;dx=d;}};
        let mut try_y=|v:f64| {let d=(p.y-v).abs();if d<=dy {y=v;dy=d;}};
        if self.grid && self.step>0.0 {try_x((p.x/self.step).round()*self.step);try_y((p.y/self.step).round()*self.step);}
        if self.metrics {for &v in &self.metric_y {try_y(v);}}
        if self.guides {try_x(self.guide_x);try_y(self.guide_y);}
        Point::new(x,y)
    }
}

#[cfg(test)] mod tests {
 use super::*;
 #[test] fn t11_smooth_handles_stay_collinear_and_preserve_opposite_length() {
  let mut n=Node::corner((10.0,20.0).into());n.smooth=true;n.incoming=Some((-30.0,20.0).into());
  for p in [(50.0,60.0),(10.0,-90.0),(-50.0,80.0)] {n.handle(false,p.into()); let a=n.incoming.unwrap()-n.p; let b=n.outgoing.unwrap()-n.p;assert!(a.cross(b).abs()<1e-8);assert!(a.dot(b)<0.0);assert!((a.hypot()-40.0).abs()<1e-8);}
  n.smooth=false;let old=n.incoming;n.handle(false,(90.0,90.0).into());assert_eq!(old,n.incoming);
 }
 #[test] fn t12_subdivision_preserves_shape_below_one_unit() {
  for closed in [false,true] {for t in [0.17,0.5,0.83] {
   let mut a=Node::corner((0.0,0.0).into());a.outgoing=Some((300.0,700.0).into());
   let mut b=Node::corner((500.0,0.0).into());b.incoming=Some((-100.0,-200.0).into());
   let mut c=Contour {nodes:vec![a,b],closed};let original=c.curve(0).unwrap();c.split(0,t).unwrap();
   for k in 0..=1000 {let u=k as f64/1000.0;let actual=if u<=t {c.curve(0).unwrap().eval(u/t)} else {c.curve(1).unwrap().eval((u-t)/(1.0-t))};assert!(actual.distance(original.eval(u))<1e-8);}
  }}
 }
 #[test] fn t13_fifty_random_operations_full_undo_redo_inv1() {
  let initial=Glyph::default();let mut g=initial.clone();let mut h=History::default();let mut seed=65177u64;
  g.contours.push(Contour::default());h.record(initial.clone(),&g);
  for i in 0..50 {let before=g.clone();seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);let p=Point::new((seed%900) as f64,((seed>>16)%800) as f64);if i%3==0 || g.contours[0].nodes.is_empty(){g.contours[0].nodes.push(Node::corner(p));}else {let n=&mut g.contours[0].nodes[0];if i%3==1 {n.move_to(p);}else {n.set_smooth(true);n.handle(false,p);}} h.record(before,&g);}
  let final_g=g.clone();let count=h.counts().0;assert_eq!(count,51);for _ in 0..count {assert!(h.undo(&mut g));}assert_eq!(g,initial);for _ in 0..count {assert!(h.redo(&mut g));}assert_eq!(g,final_g);
 }
 #[test] fn history_retains_at_least_200_and_new_edit_discards_redo() {let mut g=Glyph::default();let mut h=History::default();for _ in 0..256 {let old=g.clone();g.width+=1.0;h.record(old,&g);}for _ in 0..256 {assert!(h.undo(&mut g));}assert_eq!(g.width,600.0);let old=g.clone();g.width=750.0;h.record(old,&g);assert!(!h.redo(&mut g));}
 #[test] fn snap_respects_tolerance_and_off() {let mut s=Snap::default();assert_eq!(s.apply((297.0,498.0).into(),5.0),Point::new(300.0,500.0));s.grid=false;s.metrics=false;assert_eq!(s.apply((298.0,397.0).into(),5.0),Point::new(300.0,400.0));s.guides=false;assert_eq!(s.apply((298.0,397.0).into(),5.0),Point::new(298.0,397.0));}
 #[test] fn split_closing_segment_and_delete_safe() {let mut c=Contour{nodes:vec![Node::corner((0.0,0.0).into()),Node::corner((200.0,0.0).into()),Node::corner((100.0,200.0).into())],closed:true};assert_eq!(c.split(2,0.5),Some(3));assert_eq!(c.nodes[3].p,Point::new(50.0,100.0));let mut g=Glyph{contours:vec![c],width:600.0,components:vec![],anchors:vec![] };g.delete(0,3);g.delete(0,0);assert!(!g.contours[0].closed);}
}
