use crate::{Contour, Glyph, Node, Point};
use kurbo::{Affine, ParamCurveExtrema, Rect};

impl Glyph {
    pub fn bounds(&self) -> Option<Rect> {
        let mut bounds: Option<Rect> = None;
        for contour in &self.contours {
            for node in &contour.nodes {
                let r = Rect::from_points(node.p, node.p);
                bounds = Some(bounds.map_or(r, |old| old.union(r)));
            }
            for i in 0..contour.segments() {
                let r = contour.curve(i).unwrap().bounding_box();
                bounds = Some(bounds.map_or(r, |old| old.union(r)));
            }
        }
        bounds
    }

    pub fn transform(&mut self, transform: Affine) {
        for component in &mut self.components { component.transform = (transform * Affine::new(component.transform)).as_coeffs(); }
        for anchor in &mut self.anchors { let p = transform * Point::new(anchor.x, anchor.y); anchor.x = p.x; anchor.y = p.y; }
        for contour in &mut self.contours {
            for node in &mut contour.nodes {
                node.p = transform * node.p;
                node.incoming = node.incoming.map(|p| transform * p);
                node.outgoing = node.outgoing.map(|p| transform * p);
            }
        }
    }

    pub fn translate(&mut self, x: f64, y: f64) {
        self.transform(Affine::translate((x, y)));
    }

    pub fn bearings(&self) -> (f64, f64) {
        self.bounds().map_or((0.0, self.width), |r| (r.x0, self.width - r.x1))
    }

    pub fn set_left(&mut self, left: f64) {
        if let Some(r) = self.bounds() {
            // Keep the right sidebearing; move outline, components, anchors and advance edge together (whole units).
            let target = left.round();
            let delta = (target - r.x0).round();
            self.translate(delta, 0.0);
            self.width = (self.width + delta).round();
        }
    }

    pub fn set_right(&mut self, right: f64) {
        let target = right.round();
        self.width = self.bounds().map_or(target, |r| (r.x1 + target).round());
    }

    pub fn center(&mut self) {
        if let Some(r) = self.bounds() {
            self.translate((self.width - r.width()) * 0.5 - r.x0, 0.0);
        }
    }

    pub fn apply_transform(&mut self, scale: f64, rotation: f64, slant: f64, flip_x: bool, flip_y: bool) {
        let Some(bounds) = self.bounds() else { return };
        let center = bounds.center();
        let scale = Affine::scale_non_uniform(
            scale * if flip_x { -1.0 } else { 1.0 },
            scale * if flip_y { -1.0 } else { 1.0 },
        );
        let shear = Affine::new([1.0, 0.0, slant.to_radians().tan(), 1.0, 0.0, 0.0]);
        let matrix = Affine::translate(center.to_vec2())
            * Affine::rotate(rotation.to_radians()) * shear * scale
            * Affine::translate(-center.to_vec2());
        self.transform(matrix);
    }
}

pub fn rectangle(a: Point, b: Point) -> Contour {
    let r = Rect::from_points(a, b);
    Contour { closed: true, nodes: [(r.x0,r.y0),(r.x1,r.y0),(r.x1,r.y1),(r.x0,r.y1)]
        .into_iter().map(|p| Node::corner(p.into())).collect() }
}

pub fn ellipse(a: Point, b: Point) -> Contour {
    let r = Rect::from_points(a, b);
    let c = r.center();
    let rx = r.width() * 0.5;
    let ry = r.height() * 0.5;
    let k = 0.5522847498307936;
    let mut nodes = vec![];
    for (p, incoming, outgoing) in [
        ((c.x+rx,c.y),(c.x+rx,c.y-ry*k),(c.x+rx,c.y+ry*k)),
        ((c.x,c.y+ry),(c.x+rx*k,c.y+ry),(c.x-rx*k,c.y+ry)),
        ((c.x-rx,c.y),(c.x-rx,c.y+ry*k),(c.x-rx,c.y-ry*k)),
        ((c.x,c.y-ry),(c.x-rx*k,c.y-ry),(c.x+rx*k,c.y-ry)),
    ] {
        let mut node = Node::corner(p.into());
        node.incoming = Some(incoming.into());
        node.outgoing = Some(outgoing.into());
        node.smooth = true;
        nodes.push(node);
    }
    Contour { nodes, closed: true }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::History;
    #[test]
    fn t18_shapes_and_transform_formula_are_exact_and_one_undo() {
        let r = rectangle((100.0,50.0).into(), (500.0,650.0).into());
        let e = ellipse((100.0,50.0).into(), (500.0,650.0).into());
        assert_eq!(r.nodes.len(),4);
        assert!(r.closed && e.closed && e.nodes.iter().all(|n|n.smooth));
        for contour in [r,e] {
            let initial = Glyph { contours: vec![contour], width: 600.0, components: vec![], anchors: vec![] };
            let mut g = initial.clone();
            let c = g.bounds().unwrap().center();
            let before = g.clone();
            g.apply_transform(0.5,15.0,10.0,true,true);
            let angle = 15.0_f64.to_radians();
            for (old,actual) in initial.contours[0].nodes.iter().zip(&g.contours[0].nodes) {
                let dx = -(old.p.x-c.x)*0.5;
                let dy = -(old.p.y-c.y)*0.5;
                let sx = dx+dy*10.0_f64.to_radians().tan();
                let expected = Point::new(c.x+sx*angle.cos()-dy*angle.sin(),c.y+sx*angle.sin()+dy*angle.cos());
                assert!(expected.distance(actual.p)<1e-9);
            }
            let mut h=History::default();h.record(before,&g);
            assert_eq!(h.counts(),(1,0));h.undo(&mut g);assert_eq!(g,initial);
            g.apply_transform(1.0,0.0,0.0,true,false);
            assert_eq!(g.contours[0].nodes[0].p.x,2.0*c.x-initial.contours[0].nodes[0].p.x);
        }
    }
    #[test]
    fn t19_bearings_center_and_reference_copy() {
        let mut g=Glyph {contours:vec![rectangle((100.0,0.0).into(),(400.0,500.0).into())],width:600.0,components:vec![],anchors:vec![] };
        assert_eq!(g.bearings(),(100.0,200.0));
        g.set_left(80.0);assert_eq!(g.bearings(),(80.0,200.0));assert_eq!(g.width,580.0);
        g.set_right(150.0);assert_eq!(g.width,530.0);
        g.center();assert_eq!(g.bearings(),(115.0,115.0));
        let before=g.clone();let mut h=History::default();
        g.contours.extend(before.contours.clone());h.record(before.clone(),&g);
        h.undo(&mut g);assert_eq!(g,before);
    }
}
