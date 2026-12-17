use crate::Glyph;
use kurbo::{Affine, ParamCurve};

// Bounded graph expansion, shared by loading, editing and display.
pub fn resolve_components(name:&str,glyph:&Glyph,lookup:impl Fn(&str)->Result<Glyph,String>)->Result<Glyph,String> {
 fn visit(name:&str,g:&Glyph,lookup:&impl Fn(&str)->Result<Glyph,String>,stack:&mut Vec<String>,budget:&mut usize)->Result<Glyph,String>{
  if stack.iter().any(|n|n==name)||stack.len()>=32{return Err(format!("{}: {} -> {name}",message("CYCLE"),stack.join(" -> ")));}
  stack.push(name.into());let mut out=g.clone();out.components.clear();
  for c in &g.components {if c.transform.iter().any(|n|!n.is_finite()){return Err(format!("{}: {name}",message("TRANSFORM")));}let base=lookup(&c.base)?;let mut expanded=visit(&c.base,&base,lookup,stack,budget)?;expanded.transform(Affine::new(c.transform));*budget+=expanded.node_count();if *budget>200_000{return Err(message("POINT_LIMIT").into());}out.contours.extend(expanded.contours);}
  stack.pop();Ok(out)
 }
 visit(name,glyph,&lookup,&mut vec![],&mut 0)
}
pub fn validate_components(name:&str,glyph:&Glyph,lookup:impl Fn(&str)->Result<Glyph,String>)->Result<(),String>{resolve_components(name,glyph,lookup).map(|_|())}
pub fn signed_area(g:&Glyph,index:usize)->f64 {
 let Some(c)=g.contours.get(index)else{return 0.0};let mut area=0.0;
 for i in 0..c.segments(){let b=c.curve(i).unwrap();let mut prev=b.eval(0.0);for j in 1..=32{let p=b.eval(j as f64/32.0);area+=prev.x*p.y-p.x*prev.y;prev=p;}}
 area*0.5
}
pub fn tour_o_complete(g:&Glyph)->bool{g.contours.len()==2&&g.contours.iter().all(|c|c.closed&&c.nodes.len()>=3)&&signed_area(g,0)*signed_area(g,1)< -1.0}
pub fn tour_v_complete(g:&Glyph)->bool{g.contours.len()==1&&g.contours[0].closed&&g.node_count()>=3&&signed_area(g,0).abs()>1.0}
pub fn western_latin(category:usize)->Vec<char>{match category{0=>('A'..='Z').collect(),1=>('a'..='z').collect(),2=>('0'..='9').collect(),3=>(0x20..=0x7e).filter_map(char::from_u32).filter(|c|!c.is_alphanumeric()).collect(),_=>(0xa0..=0xff).chain([0x152,0x153,0x160,0x161,0x178,0x17d,0x17e,0x20ac]).filter_map(char::from_u32).collect()}}
#[cfg(test)]mod tests{
 use super::*;use crate::{Point,Component,ellipse,rectangle};
 #[test]fn t31_cycle_missing_and_depth_rejected(){let mut a=Glyph::default();a.components.push(Component{base:"a".into(),transform:Affine::IDENTITY.as_coeffs()});assert!(validate_components("a",&a,|_|Ok(a.clone())).is_err());a.components[0].base="missing".into();assert!(validate_components("a",&a,|_|Err("missing".into())).is_err());}
 #[test]fn t72_tour_model_checks_geometry(){let mut g=Glyph::default();g.contours.push(ellipse(Point::new(0.,0.),Point::new(400.,500.)));assert!(!tour_o_complete(&g));g.contours.push(ellipse(Point::new(100.,100.),Point::new(300.,400.)));assert!(!tour_o_complete(&g));g.contours[1].nodes.reverse();for n in &mut g.contours[1].nodes{std::mem::swap(&mut n.incoming,&mut n.outgoing);}assert!(tour_o_complete(&g));g.contours[1].closed=false;assert!(!tour_o_complete(&g));g.contours=vec![rectangle((0.,0.).into(),(100.,300.).into())];assert!(tour_v_complete(&g));g.contours[0].closed=false;assert!(!tour_v_complete(&g));}
}


mod id{include!("../../../strings/id/core.rs");}
mod en{include!("../../../strings/en/core.rs");}
use std::sync::atomic::{AtomicBool,Ordering};
static EN:AtomicBool=AtomicBool::new(false);
pub fn set_english(en:bool){EN.store(en,Ordering::Relaxed);}
fn message(key:&str)->&'static str{let english=EN.load(Ordering::Relaxed);match(key,english){("CYCLE",false)=>id::CYCLE,("CYCLE",true)=>en::CYCLE,("TRANSFORM",false)=>id::TRANSFORM,("TRANSFORM",true)=>en::TRANSFORM,(_,false)=>id::POINT_LIMIT,(_,true)=>en::POINT_LIMIT}}