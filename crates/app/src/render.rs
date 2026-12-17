use super::*;
use kurbo::ParamCurve;

pub fn thumbnail(painter:&egui::Painter,g:&Glyph,rect:Rect,color:Color32) {
    let Some(bounds)=g.bounds() else {return;};
    let scale=(rect.width()/bounds.width().max(1.0) as f32).min(rect.height()/bounds.height().max(1.0) as f32);
    let center=bounds.center();
    let screen=|p:Point|Pos2::new(rect.center().x+(p.x-center.x) as f32*scale,rect.center().y-(p.y-center.y) as f32*scale);
    outline(painter,g,screen,color,1.5);
}

pub fn outline(painter:&egui::Painter,g:&Glyph,screen:impl Fn(Point)->Pos2,color:Color32,width:f32) {
    for c in &g.contours {
        for i in 0..c.segments() {
            let b=c.curve(i).unwrap();
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [screen(b.p0),screen(b.p1),screen(b.p2),screen(b.p3)],false,Color32::TRANSPARENT,Stroke::new(width,color)));
        }
    }
}

// Even-odd scan conversion supports holes and concave outlines. Curves are flattened
// only for display; the editable model and UFO keep their exact cubic controls.
pub fn filled(painter:&egui::Painter,g:&Glyph,screen:impl Fn(Point)->Pos2,color:Color32) {
    let mut edges=vec![];let mut ys=vec![];
    for c in &g.contours {
        if !c.closed {continue;}
        for i in 0..c.segments() {
            let curve=c.curve(i).unwrap();
            let curved=c.nodes[i].outgoing.is_some() || c.nodes[(i+1)%c.nodes.len()].incoming.is_some();
            let steps=if curved {24}else{1};
            let mut a=curve.p0;
            for k in 1..=steps {
                let b=curve.eval(k as f64/steps as f64);
                ys.push(a.y);ys.push(b.y);
                if (a.y-b.y).abs()>1e-8 {edges.push((a,b));}
                a=b;
            }
        }
    }
    ys.sort_by(f64::total_cmp);ys.dedup_by(|a,b|(*a-*b).abs()<1e-7);
    let mut mesh=egui::Mesh::default();
    for band in ys.windows(2) {
        let (y0,y1)=(band[0],band[1]);let ym=(y0+y1)*0.5;
        let x_at=|(a,b):(Point,Point),y:f64|a.x+(b.x-a.x)*(y-a.y)/(b.y-a.y);
        let mut active:Vec<_>=edges.iter().copied().filter(|(a,b)|ym>a.y.min(b.y)&&ym<a.y.max(b.y)).collect();
        active.sort_by(|&a,&b|x_at(a,ym).total_cmp(&x_at(b,ym)));
        for pair in active.chunks_exact(2) {
            let points=[Point::new(x_at(pair[0],y0),y0),Point::new(x_at(pair[1],y0),y0),Point::new(x_at(pair[1],y1),y1),Point::new(x_at(pair[0],y1),y1)];
            let base=mesh.vertices.len() as u32;
            for p in points {mesh.colored_vertex(screen(p),color);}
            mesh.add_triangle(base,base+1,base+2);mesh.add_triangle(base,base+2,base+3);
        }
    }
    painter.add(mesh);
}
