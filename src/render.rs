//! CPU renderer (tiny-skia). Used both for the interactive map texture and for PNG/PDF export so
//! what you see is exactly what you export.

use crate::basemap::{self, Basemap};
use crate::model::{Coord, Geometry, Layer};
use crate::viewport::Viewport;
use std::sync::Arc;
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};

#[derive(Clone, Debug)]
pub struct RenderOptions {
    pub background: [u8; 3],
    pub selected: Option<(u64, u64)>, // (layer, feature)
    pub draw_ring: Vec<Coord>,
    /// Multiply stroke widths (e.g. 3.0 when exporting at 3x).
    pub scale: f32,
    /// Drawn under the layers instead of the flat background.
    pub basemap: Option<(Arc<Basemap>, basemap::Settings)>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions { background: [0xee, 0xf1, 0xf5], selected: None, draw_ring: Vec::new(), scale: 1.0, basemap: None }
    }
}

pub fn hex_color(hex: &str, alpha: f32) -> Color {
    let h = hex.trim_start_matches('#');
    let p = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
    if h.len() >= 6 {
        Color::from_rgba8(p(0), p(2), p(4), (alpha.clamp(0.0, 1.0) * 255.0) as u8)
    } else {
        Color::from_rgba8(0x66, 0x66, 0x66, (alpha.clamp(0.0, 1.0) * 255.0) as u8)
    }
}

/// Project a ring/line to screen, dropping points that move less than ~0.6 px (on-the-fly simplification).
fn project(vp: &Viewport, c: &[Coord], scale: f32) -> Vec<(f32, f32)> {
    let min_d2 = (0.6 * scale) * (0.6 * scale);
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(c.len().min(4096));
    for p in c {
        let (x, y) = vp.to_screen(*p);
        let (x, y) = (x as f32, y as f32);
        if let Some(&(lx, ly)) = out.last() {
            let (dx, dy) = (x - lx, y - ly);
            if dx * dx + dy * dy < min_d2 {
                continue;
            }
        }
        out.push((x, y));
    }
    if let (Some(&first), Some(&(lx, ly))) = (c.first(), out.last()) {
        // Always keep the true last vertex.
        let (x, y) = vp.to_screen(*c.last().unwrap_or(&first));
        if (x as f32, y as f32) != (lx, ly) {
            out.push((x as f32, y as f32));
        }
    }
    out
}

fn bbox_visible(vp: &Viewport, c: &[Coord]) -> bool {
    let vb = vp.bounds();
    let mut any_x = false;
    let (mut minx, mut miny, mut maxx, mut maxy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in c {
        minx = minx.min(p[0]);
        miny = miny.min(p[1]);
        maxx = maxx.max(p[0]);
        maxy = maxy.max(p[1]);
        any_x = true;
    }
    any_x && maxx >= vb[0] && minx <= vb[2] && maxy >= vb[1] && miny <= vb[3]
}

fn path_of(pts: &[(f32, f32)], close: bool) -> Option<tiny_skia::Path> {
    if pts.len() < 2 {
        return None;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(pts[0].0, pts[0].1);
    for p in &pts[1..] {
        pb.line_to(p.0, p.1);
    }
    if close {
        pb.close();
    }
    pb.finish()
}

fn stroke(width: f32) -> Stroke {
    Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }
}

pub fn render(layers: &[&Layer], vp: &Viewport, width: u32, height: u32, opts: &RenderOptions) -> Pixmap {
    let mut pm = Pixmap::new(width.max(1), height.max(1)).expect("pixmap");
    match &opts.basemap {
        Some((bm, settings)) if !bm.is_empty() && settings.theme != basemap::Theme::Off => bm.draw(&mut pm, vp, opts.scale, settings),
        _ => pm.fill(Color::from_rgba8(opts.background[0], opts.background[1], opts.background[2], 255)),
    }
    let id = Transform::identity();
    let mut paint = Paint { anti_alias: true, ..Default::default() };

    // Pass 1: polygons (fills then outlines), pass 2: lines, pass 3: points. Selection drawn first as a halo.
    if let Some((lid, fid)) = opts.selected {
        if let Some(f) = layers.iter().find(|l| l.id == lid).and_then(|l| l.features.iter().find(|f| f.id == fid)) {
            paint.set_color(Color::from_rgba8(0x11, 0x18, 0x27, 90));
            match &f.geometry {
                Geometry::Point(c) => {
                    let (x, y) = vp.to_screen(*c);
                    if let Some(p) = PathBuilder::from_circle(x as f32, y as f32, 10.0 * opts.scale) {
                        pm.fill_path(&p, &paint, FillRule::Winding, id, None);
                    }
                }
                Geometry::Line(c) => {
                    if let Some(p) = path_of(&project(vp, c, opts.scale), false) {
                        pm.stroke_path(&p, &paint, &stroke((f.style.width + 7.0) * opts.scale), id, None);
                    }
                }
                Geometry::Polygon(r) => {
                    if let Some(p) = r.first().and_then(|ring| path_of(&project(vp, ring, opts.scale), true)) {
                        pm.stroke_path(&p, &paint, &stroke((f.style.width + 7.0) * opts.scale), id, None);
                    }
                }
            }
        }
    }

    for l in layers.iter().filter(|l| l.visible) {
        for f in l.features.iter().filter(|f| f.visible) {
            if let Geometry::Polygon(rings) = &f.geometry {
                if !rings.first().map(|r| bbox_visible(vp, r)).unwrap_or(false) {
                    continue;
                }
                let mut pb = PathBuilder::new();
                for ring in rings {
                    let pts = project(vp, ring, opts.scale);
                    if pts.len() < 3 {
                        continue;
                    }
                    pb.move_to(pts[0].0, pts[0].1);
                    for p in &pts[1..] {
                        pb.line_to(p.0, p.1);
                    }
                    pb.close();
                }
                if let Some(path) = pb.finish() {
                    if f.style.fill_opacity > 0.0 {
                        paint.set_color(hex_color(&f.style.fill, f.style.fill_opacity));
                        pm.fill_path(&path, &paint, FillRule::EvenOdd, id, None);
                    }
                    paint.set_color(hex_color(&f.style.stroke, 1.0));
                    pm.stroke_path(&path, &paint, &stroke(f.style.width * opts.scale), id, None);
                }
            }
        }
    }
    for l in layers.iter().filter(|l| l.visible) {
        for f in l.features.iter().filter(|f| f.visible) {
            if let Geometry::Line(c) = &f.geometry {
                if !bbox_visible(vp, c) {
                    continue;
                }
                if let Some(path) = path_of(&project(vp, c, opts.scale), false) {
                    paint.set_color(hex_color(&f.style.stroke, 1.0));
                    pm.stroke_path(&path, &paint, &stroke(f.style.width * opts.scale), id, None);
                }
            }
        }
    }
    for l in layers.iter().filter(|l| l.visible) {
        for f in l.features.iter().filter(|f| f.visible) {
            if let Geometry::Point(c) = &f.geometry {
                let (x, y) = vp.to_screen(*c);
                if x < -10.0 || y < -10.0 || x > width as f64 + 10.0 || y > height as f64 + 10.0 {
                    continue;
                }
                if let Some(p) = PathBuilder::from_circle(x as f32, y as f32, 4.0 * opts.scale) {
                    paint.set_color(hex_color(&f.style.stroke, 1.0));
                    pm.fill_path(&p, &paint, FillRule::Winding, id, None);
                    paint.set_color(Color::WHITE);
                    pm.stroke_path(&p, &paint, &stroke(1.2 * opts.scale), id, None);
                }
            }
        }
    }

    // In-progress clip polygon.
    if !opts.draw_ring.is_empty() {
        let pts = project(vp, &opts.draw_ring, opts.scale);
        if pts.len() >= 3 {
            if let Some(p) = path_of(&pts, true) {
                paint.set_color(Color::from_rgba8(0x0f, 0x5f, 0xd7, 30));
                pm.fill_path(&p, &paint, FillRule::Winding, id, None);
            }
        }
        if let Some(p) = path_of(&pts, false) {
            let mut s = stroke(2.0 * opts.scale);
            s.dash = StrokeDash::new(vec![6.0 * opts.scale, 4.0 * opts.scale], 0.0);
            paint.set_color(Color::from_rgba8(0x0f, 0x5f, 0xd7, 255));
            pm.stroke_path(&p, &paint, &s, id, None);
        }
        for (x, y) in &pts {
            if let Some(c) = PathBuilder::from_circle(*x, *y, 4.0 * opts.scale) {
                paint.set_color(Color::WHITE);
                pm.fill_path(&c, &paint, FillRule::Winding, id, None);
                paint.set_color(Color::from_rgba8(0x0f, 0x5f, 0xd7, 255));
                pm.stroke_path(&c, &paint, &stroke(2.0 * opts.scale), id, None);
            }
        }
    }
    pm
}

/// Distance in pixels from a screen point to the nearest part of a feature, if within `max_px`.
pub fn hit_distance(vp: &Viewport, g: &Geometry, sx: f64, sy: f64, max_px: f64) -> Option<f64> {
    let seg_d = |a: (f64, f64), b: (f64, f64)| -> f64 {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l2 = dx * dx + dy * dy;
        let t = if l2 == 0.0 { 0.0 } else { (((sx - a.0) * dx + (sy - a.1) * dy) / l2).clamp(0.0, 1.0) };
        let (x, y) = (a.0 + t * dx, a.1 + t * dy);
        ((sx - x).powi(2) + (sy - y).powi(2)).sqrt()
    };
    let line_d = |c: &[Coord]| -> f64 {
        let mut best = f64::MAX;
        let mut prev: Option<(f64, f64)> = None;
        for p in c {
            let s = vp.to_screen(*p);
            if let Some(q) = prev {
                best = best.min(seg_d(q, s));
            }
            prev = Some(s);
        }
        best
    };
    let d = match g {
        Geometry::Point(c) => {
            let (x, y) = vp.to_screen(*c);
            ((sx - x).powi(2) + (sy - y).powi(2)).sqrt()
        }
        Geometry::Line(c) => {
            if !bbox_visible(vp, c) {
                return None;
            }
            line_d(c)
        }
        Geometry::Polygon(r) => {
            let outer = r.first()?;
            if crate::geom::point_in_polygon(vp.from_screen(sx, sy), r) {
                return Some(max_px); // inside counts, but any line/point hit wins
            }
            line_d(outer)
        }
    };
    (d <= max_px).then_some(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    #[test]
    fn renders_without_panic_and_hits() {
        let l = Layer {
            id: 1,
            name: "l".into(),
            source: "".into(),
            visible: true,
            features: vec![
                Feature { id: 2, name: "a".into(), folder: "".into(), class: RouteClass::Metro, geometry: Geometry::Line(vec![[-97.0, 32.0], [-96.0, 33.0]]), style: Style::default(), visible: true },
                Feature { id: 3, name: "b".into(), folder: "".into(), class: RouteClass::Footprint, geometry: Geometry::Polygon(vec![vec![[-97.5, 31.5], [-95.5, 31.5], [-95.5, 33.5], [-97.5, 31.5]]]), style: Style::default(), visible: true },
            ],
        };
        let mut vp = Viewport { width: 400.0, height: 300.0, ..Default::default() };
        vp.fit_bounds([-97.5, 31.5, -95.5, 33.5], 10.0);
        let pm = render(&[&l], &vp, 400, 300, &RenderOptions { selected: Some((1, 2)), ..Default::default() });
        assert_eq!(pm.width(), 400);
        let (x, y) = vp.to_screen([-96.5, 32.5]);
        assert!(hit_distance(&vp, &l.features[0].geometry, x, y, 6.0).is_some());
        assert!(hit_distance(&vp, &l.features[0].geometry, x + 50.0, y, 6.0).is_none());
    }
}
