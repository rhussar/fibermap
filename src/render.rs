//! CPU renderer (tiny-skia). Used both for the interactive map texture and for PNG/PDF export so
//! what you see is exactly what you export.

use crate::basemap::{self, Basemap};
use crate::model::{Coord, Geometry, Layer};
use crate::viewport::Viewport;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};

/// Pre-simplified copies of every line/ring per zoom bucket, built lazily on first use. At far
/// zooms a 3,000-vertex backbone collapses to a few dozen points, so panning a 50 MB file stays
/// cheap. Keyed by (feature id, ring index, bucket). Dropped whenever the project changes.
type LodKey = (u64, u16, u8);

#[derive(Default)]
pub struct LodCache {
    map: Mutex<HashMap<LodKey, Arc<Vec<Coord>>>>,
}

impl LodCache {
    /// Zoom bucket: every 2 zoom levels up to 16, above which the original vertices are used.
    pub fn bucket(zoom: f64) -> u8 {
        ((zoom.max(0.0) / 2.0).floor() as u8 * 2).min(16)
    }

    pub fn get(&self, fid: u64, ring: u16, bucket: u8, coords: &[Coord]) -> Arc<Vec<Coord>> {
        if bucket >= 16 || coords.len() < 16 {
            return Arc::new(coords.to_vec());
        }
        let key = (fid, ring, bucket);
        if let Some(v) = self.map.lock().unwrap().get(&key) {
            return v.clone();
        }
        // 0.75 px at this bucket's zoom, in meters at the equator-ish scale (good enough for thinning).
        let tol_m = 0.75 * 40_075_016.686 / (256.0 * 2f64.powi(bucket as i32));
        let v = Arc::new(crate::geom::simplify_line(coords, tol_m));
        self.map.lock().unwrap().insert(key, v.clone());
        v
    }

    pub fn len(&self) -> usize {
        self.map.lock().unwrap().len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Everything a render needs, shareable with a worker thread.
pub struct Scene {
    pub layers: Vec<Layer>,
    pub lod: LodCache,
    /// Per-feature lon/lat bounds, computed once.
    pub bbox: HashMap<u64, [f64; 4]>,
}

impl Scene {
    pub fn new(layers: Vec<Layer>) -> Arc<Scene> {
        let mut bbox = HashMap::with_capacity(layers.iter().map(|l| l.features.len()).sum());
        for l in &layers {
            for f in &l.features {
                if let Some(b) = crate::model_iter::bounds(std::iter::once(&f.geometry)) {
                    bbox.insert(f.id, b);
                }
            }
        }
        Arc::new(Scene { layers, lod: LodCache::default(), bbox })
    }
}

#[derive(Clone)]
pub struct RenderOptions {
    pub background: [u8; 3],
    pub selected: Option<(u64, u64)>, // (layer, feature)
    pub draw_ring: Vec<Coord>,
    /// Multiply stroke widths (e.g. 3.0 when exporting at 3x).
    pub scale: f32,
    /// Drawn under the layers instead of the flat background.
    pub basemap: Option<(Arc<Basemap>, basemap::Settings)>,
    /// Level-of-detail cache; `None` renders every vertex (exports).
    pub lod: Option<Arc<Scene>>,
    /// Halo every feature of this (layer, folder).
    pub highlight_folder: Option<(u64, String)>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions { background: [0xee, 0xf1, 0xf5], selected: None, draw_ring: Vec::new(), scale: 1.0, basemap: None, lod: None, highlight_folder: None }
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
    // Logical zoom (independent of the device pixel ratio folded into `vp.zoom`).
    let bucket = LodCache::bucket(vp.zoom - (opts.scale as f64).log2());
    let lod = |fid: u64, ring: u16, c: &[Coord]| -> Arc<Vec<Coord>> {
        match &opts.lod {
            Some(scene) => scene.lod.get(fid, ring, bucket, c),
            None => Arc::new(c.to_vec()),
        }
    };
    let vb = vp.bounds();
    let visible = |fid: u64, c: &[Coord]| -> bool {
        match opts.lod.as_ref().and_then(|s| s.bbox.get(&fid)) {
            Some(b) => b[2] >= vb[0] && b[0] <= vb[2] && b[3] >= vb[1] && b[1] <= vb[3],
            None => bbox_visible(vp, c),
        }
    };

    // Folder halo: a soft accent band under every feature in the selected folder.
    if let Some((lid, folder)) = &opts.highlight_folder {
        if let Some(l) = layers.iter().find(|l| l.id == *lid) {
            paint.set_color(Color::from_rgba8(0x0f, 0x5f, 0xd7, 70));
            for f in l.features.iter().filter(|f| &f.folder == folder && f.visible) {
                match &f.geometry {
                    Geometry::Point(c) => {
                        let (x, y) = vp.to_screen(*c);
                        if let Some(p) = PathBuilder::from_circle(x as f32, y as f32, 8.0 * opts.scale) {
                            pm.fill_path(&p, &paint, FillRule::Winding, id, None);
                        }
                    }
                    Geometry::Line(c) => {
                        if !visible(f.id, c) {
                            continue;
                        }
                        let c = lod(f.id, 0, c);
                        if let Some(p) = path_of(&project(vp, &c, opts.scale), false) {
                            pm.stroke_path(&p, &paint, &stroke((f.style.width + 6.0) * opts.scale), id, None);
                        }
                    }
                    Geometry::Polygon(r) => {
                        if let Some(p) = r.first().and_then(|ring| path_of(&project(vp, &lod(f.id, 0, ring), opts.scale), true)) {
                            pm.stroke_path(&p, &paint, &stroke((f.style.width + 6.0) * opts.scale), id, None);
                        }
                    }
                }
            }
        }
    }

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
                if !rings.first().map(|r| visible(f.id, r)).unwrap_or(false) {
                    continue;
                }
                let mut pb = PathBuilder::new();
                for (ri, ring) in rings.iter().enumerate() {
                    let ring = lod(f.id, ri as u16, ring);
                    let pts = project(vp, &ring, opts.scale);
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
                if !visible(f.id, c) {
                    continue;
                }
                let c = lod(f.id, 0, c);
                if let Some(path) = path_of(&project(vp, &c, opts.scale), false) {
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
                let r = if bucket >= 12 { 3.5 } else { 2.5 } * opts.scale;
                if let Some(p) = PathBuilder::from_circle(x as f32, y as f32, r) {
                    paint.set_color(hex_color(&f.style.stroke, 1.0));
                    pm.fill_path(&p, &paint, FillRule::Winding, id, None);
                    paint.set_color(Color::WHITE);
                    pm.stroke_path(&p, &paint, &stroke(1.0 * opts.scale), id, None);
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

/// Render using all cores: the canvas is cut into horizontal bands, each rendered by a thread with
/// a viewport shifted so the band starts at y = 0, then stitched. Band edges are exact because
/// every band sees the full geometry; only features whose bounds touch the band are drawn.
pub fn render_parallel(layers: &[&Layer], vp: &Viewport, width: u32, height: u32, opts: &RenderOptions) -> Pixmap {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16);
    let bands = (threads * 2).min((height / 48).max(1) as usize);
    if bands <= 1 || height < 96 {
        return render(layers, vp, width, height, opts);
    }
    let band_h = height.div_ceil(bands as u32);
    let (cx, cy) = vp.to_screen(vp.center); // == (w/2, h/2)
    let results: Vec<(u32, Pixmap)> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..bands)
            .map(|i| {
                let y0 = i as u32 * band_h;
                let h = band_h.min(height.saturating_sub(y0));
                s.spawn(move || {
                    let mut v = *vp;
                    v.height = h as f64;
                    // Shift the center so that screen row y0 of the full frame lands on row 0 here.
                    // The old center sits at row cy in the full frame, so at cy - y0 in this band.
                    let want_y = cy - y0 as f64;
                    let (_, now_y) = v.to_screen(vp.center);
                    v.pan_px(0.0, want_y - now_y);
                    let _ = cx;
                    (y0, render(layers, &v, width, h.max(1), opts))
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("render band")).collect()
    });
    let mut out = Pixmap::new(width.max(1), height.max(1)).expect("pixmap");
    let row = width as usize * 4;
    let data = out.data_mut();
    for (y0, pm) in results {
        let src = pm.data();
        let h = pm.height() as usize;
        let dst0 = y0 as usize * row;
        let n = (h * row).min(data.len().saturating_sub(dst0));
        data[dst0..dst0 + n].copy_from_slice(&src[..n]);
    }
    out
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
    fn parallel_matches_single_thread() {
        let mut features = Vec::new();
        for i in 0..40u64 {
            let t = i as f64 * 0.05;
            features.push(Feature { id: i + 1, name: "r".into(), folder: "".into(), class: RouteClass::Metro, geometry: Geometry::Line(vec![[-97.0 + t, 32.0], [-96.5 + t, 33.0 - t], [-96.0, 32.5 + t]]), style: Style::default(), visible: true });
        }
        features.push(Feature { id: 99, name: "p".into(), folder: "".into(), class: RouteClass::Footprint, geometry: Geometry::Polygon(vec![vec![[-97.5, 31.5], [-95.5, 31.5], [-95.5, 33.5], [-97.5, 31.5]]]), style: Style::default(), visible: true });
        let l = Layer { id: 1, name: "l".into(), source: "".into(), visible: true, features };
        let mut vp = Viewport { width: 300.0, height: 400.0, ..Default::default() };
        vp.fit_bounds([-97.5, 31.5, -95.5, 33.5], 10.0);
        let opts = RenderOptions { selected: Some((1, 3)), lod: Some(Scene::new(vec![l.clone()])), ..Default::default() };
        let a = render(&[&l], &vp, 300, 400, &opts);
        let b = render_parallel(&[&l], &vp, 300, 400, &opts);
        let big = a.data().iter().zip(b.data()).filter(|(x, y)| (**x as i32 - **y as i32).abs() > 48).count();
        let small = a.data().iter().zip(b.data()).filter(|(x, y)| (**x as i32 - **y as i32).abs() > 2).count();
        // Only anti-aliasing noise is allowed: no pixel may be strongly different.
        assert!(big <= 8 && small < 2000, "{big} strong / {small} weak byte differences");
    }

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
