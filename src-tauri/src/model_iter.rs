use crate::model::{Coord, Geometry};

pub fn coords(g: &Geometry) -> Box<dyn Iterator<Item = Coord> + '_> {
    match g {
        Geometry::Point(c) => Box::new(std::iter::once(*c)),
        Geometry::Line(c) => Box::new(c.iter().copied()),
        Geometry::Polygon(r) => Box::new(r.iter().flat_map(|ring| ring.iter().copied())),
    }
}

pub fn bounds<'a>(gs: impl Iterator<Item = &'a Geometry>) -> Option<[f64; 4]> {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut any = false;
    for g in gs {
        for c in coords(g) {
            any = true;
            b[0] = b[0].min(c[0]);
            b[1] = b[1].min(c[1]);
            b[2] = b[2].max(c[0]);
            b[3] = b[3].max(c[1]);
        }
    }
    any.then_some(b)
}
