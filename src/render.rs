//! CPU renderer (tiny-skia). Used both for the interactive map texture and for PNG/PDF export so
//! what you see is exactly what you export.
//!
//! Speed comes from work done once per `Scene` rather than per frame:
//! * every feature's Mercator bounds, so a frame projects bounds with a multiply-add;
//! * a uniform grid over small features plus an R-tree for the few large ones, so a frame only
//!   touches what is in view;
//! * a Douglas-Peucker *importance* per vertex, so any zoom thins a line by one comparison per
//!   vertex instead of simplifying it again (no per-zoom cache, no locks, no first-frame stall).
//!
//! Per frame, features under two pixels are plotted as dots, lines that share a style are stroked
//! as one path, and each render band only strokes the part of a line that crosses it.

use crate::basemap::{self, Basemap};
use crate::model::{Coord, Geometry, Layer};
use crate::viewport::{merc, Projector, Viewport};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};

/// Vertices that move the line by less than this many logical pixels are not drawn.
const THIN_PX: f64 = 0.75;
/// Features whose whole extent is under this many logical pixels are plotted as dots.
const DOT_PX: f64 = 1.5;
/// Device zooms at which a coarse list of surviving vertices is kept per line, so a frame at any
/// zoom scans a list only a few times longer than what it draws. Finer than the last: full scan.
const LEVEL_ZOOMS: [f64; 5] = [3.0, 6.0, 9.0, 12.0, 15.0];
/// Lines shorter than this are scanned in full; the lists are not worth their offsets.
const LEVEL_MIN_VERTICES: usize = 24;
/// Flush a batched stroke path once it holds this many vertices.
const BATCH_VERTICES: usize = 200_000;
/// Flush a batch of point markers once it holds this many circles.
const BATCH_POINTS: usize = 20_000;

/// One large feature in the R-tree: Mercator bounds and position in `Spatial::order`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item {
    pub b: [f64; 4],
    pub pos: u32,
}

impl rstar::RTreeObject for Item {
    type Envelope = rstar::AABB<[f64; 2]>;
    fn envelope(&self) -> Self::Envelope {
        rstar::AABB::from_corners([self.b[0], self.b[1]], [self.b[2], self.b[3]])
    }
}

/// Uniform grid over the data's Mercator bounds. Small features (no wider or taller than a cell)
/// live in the cell holding their bounds' center; a query widens by one cell to catch them.
struct Grid {
    x0: f64,
    y0: f64,
    cw: f64,
    ch: f64,
    nx: u32,
    ny: u32,
    /// CSR layout: cell `c` holds positions `start[c]..start[c + 1]` of `Spatial::order`.
    start: Vec<u32>,
}

impl Grid {
    fn cell_of(&self, x: f64, y: f64) -> (u32, u32) {
        let cx = ((x - self.x0) / self.cw).floor().clamp(0.0, (self.nx - 1) as f64) as u32;
        let cy = ((y - self.y0) / self.ch).floor().clamp(0.0, (self.ny - 1) as f64) as u32;
        (cx, cy)
    }
}

/// Everything derived from geometry alone. Style and visibility changes rebuild the `Scene` but
/// reuse this, so recoloring a 700k-feature layer does not re-index it.
pub struct Spatial {
    /// Features in scan order: cell by cell for small ones, then the large ones. A frame walks
    /// `order`, `obbox` and the scene's `ostyles` side by side, so the hot loop streams memory.
    order: Vec<u32>,
    /// Mercator bounds per position of `order`; empty geometry gets an inverted box.
    obbox: Vec<[f64; 4]>,
    /// Douglas-Peucker importance of every vertex (Mercator units), rings back to back.
    imp: Vec<f32>,
    /// `imp[imp_off[i]..imp_off[i + 1]]` belongs to feature `i`.
    imp_off: Vec<u32>,
    /// Per level, per long feature: feature-local indices of the vertices surviving that level's
    /// tolerance, ascending. `levels[level_off[big * (L + 1) + k]..level_off[.. + k + 1]]`.
    levels: Vec<u32>,
    level_off: Vec<u32>,
    /// Index into `level_off` blocks per feature, or `u32::MAX` for short ones.
    big: Vec<u32>,
    grid: Grid,
    large: rstar::RTree<Item>,
    fingerprint: Vec<u64>,
}

fn level_tol(k: usize) -> f32 {
    (THIN_PX / (256.0 * 2f64.powf(LEVEL_ZOOMS[k]))) as f32
}

/// Per-feature style, resolved once so a frame never parses a color string.
#[derive(Clone, Copy)]
struct FeatStyle {
    stroke: [u8; 4],
    fill: [u8; 4],
    width: f32,
    visible: bool,
    point: bool,
    layer: u32,
}

/// Everything a render needs, shareable with a worker thread.
pub struct Scene {
    pub layers: Vec<Layer>,
    spatial: Arc<Spatial>,
    styles: Vec<FeatStyle>,
    /// `styles` in `Spatial::order`.
    ostyles: Vec<FeatStyle>,
    /// Flat index of each layer's first feature, plus the total at the end.
    layer_start: Vec<u32>,
    layer_visible: Vec<bool>,
}

fn fingerprint(layers: &[Layer]) -> Vec<u64> {
    let mut out = Vec::with_capacity(layers.iter().map(|l| l.features.len() + 1).sum());
    for l in layers {
        out.push(l.id ^ 0x9e37_79b9_7f4a_7c15 ^ ((l.features.len() as u64) << 32));
        for f in &l.features {
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            let mut mix = |v: u64| {
                h ^= v;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            };
            mix(f.id);
            match &*f.geometry {
                Geometry::Point(c) => {
                    mix(1);
                    mix(c[0].to_bits());
                    mix(c[1].to_bits());
                }
                Geometry::Line(c) => {
                    mix(2);
                    mix(c.len() as u64);
                    for p in [c.first(), c.last(), c.get(c.len() / 2)].into_iter().flatten() {
                        mix(p[0].to_bits());
                        mix(p[1].to_bits());
                    }
                }
                Geometry::Polygon(rings) => {
                    mix(3);
                    mix(rings.len() as u64);
                    for r in rings {
                        mix(r.len() as u64);
                        for p in [r.first(), r.last(), r.get(r.len() / 2)].into_iter().flatten() {
                            mix(p[0].to_bits());
                            mix(p[1].to_bits());
                        }
                    }
                }
            }
            out.push(h);
        }
    }
    out
}

fn vertex_count(g: &Geometry) -> usize {
    match g {
        Geometry::Point(_) => 1,
        Geometry::Line(c) => c.len(),
        Geometry::Polygon(r) => r.iter().map(|x| x.len()).sum(),
    }
}

/// Douglas-Peucker importance: the tolerance at which each vertex first survives. Endpoints are
/// infinite; a child is never more important than the split that exposed it, so keeping every
/// vertex with `imp >= tol` is exactly a Douglas-Peucker pass at `tol`.
fn importance(pts: &[[f64; 2]], out: &mut [f32]) {
    let n = pts.len();
    if n == 0 {
        return;
    }
    out[0] = f32::INFINITY;
    out[n - 1] = f32::INFINITY;
    if n <= 2 {
        return;
    }
    let mut stack: Vec<(usize, usize, f64)> = vec![(0, n - 1, f64::INFINITY)];
    while let Some((s, e, parent)) = stack.pop() {
        if e <= s + 1 {
            continue;
        }
        let (a, b) = (pts[s], pts[e]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        let (mut best, mut bd) = (s, -1.0);
        for (i, p) in pts.iter().enumerate().take(e).skip(s + 1) {
            let d2 = if l2 == 0.0 {
                (p[0] - a[0]).powi(2) + (p[1] - a[1]).powi(2)
            } else {
                let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
                (p[0] - (a[0] + t * dx)).powi(2) + (p[1] - (a[1] + t * dy)).powi(2)
            };
            if d2 > bd {
                bd = d2;
                best = i;
            }
        }
        if bd <= 0.0 {
            // Everything collinear (or repeated): none of it matters at any tolerance.
            for v in &mut out[s + 1..e] {
                *v = 0.0;
            }
            continue;
        }
        let d = bd.sqrt().min(parent);
        out[best] = d as f32;
        stack.push((s, best, d));
        stack.push((best, e, d));
    }
}

/// Fill `bbox` and `imp` for features `range` of `feats` (flat order), writing into the slice of
/// `imp` that starts at feature `range.start`.
fn analyze(feats: &[&Geometry], bbox: &mut [Option<[f64; 4]>], imp: &mut [f32]) {
    let mut m: Vec<[f64; 2]> = Vec::new();
    let mut off = 0usize;
    for (k, g) in feats.iter().enumerate() {
        let mut b: Option<[f64; 4]> = None;
        let mut grow = |p: [f64; 2]| {
            b = Some(match b {
                None => [p[0], p[1], p[0], p[1]],
                Some(x) => [x[0].min(p[0]), x[1].min(p[1]), x[2].max(p[0]), x[3].max(p[1])],
            });
        };
        let mut ring = |c: &[Coord], imp: &mut [f32]| {
            m.clear();
            m.extend(c.iter().map(|p| merc(*p)));
            for p in &m {
                grow(*p);
            }
            importance(&m, imp);
        };
        match g {
            Geometry::Point(c) => {
                grow(merc(*c));
                imp[off] = f32::INFINITY;
                off += 1;
            }
            Geometry::Line(c) => {
                ring(c, &mut imp[off..off + c.len()]);
                off += c.len();
            }
            Geometry::Polygon(rings) => {
                for r in rings {
                    ring(r, &mut imp[off..off + r.len()]);
                    off += r.len();
                }
            }
        }
        bbox[k] = b;
    }
}

impl Spatial {
    fn build(layers: &[Layer]) -> Spatial {
        let feats: Vec<&Geometry> = layers.iter().flat_map(|l| l.features.iter().map(|f| &*f.geometry)).collect();
        let n = feats.len();
        let mut imp_off: Vec<u32> = Vec::with_capacity(n + 1);
        let mut total = 0usize;
        for g in &feats {
            imp_off.push(total as u32);
            total += vertex_count(g);
        }
        imp_off.push(total as u32);
        let mut bbox: Vec<Option<[f64; 4]>> = vec![None; n];
        let mut imp: Vec<f32> = vec![0.0; total];

        // Analyze in parallel: contiguous feature ranges with about the same vertex count each.
        let threads = std::thread::available_parallelism().map(|t| t.get()).unwrap_or(4).clamp(1, 16);
        let per = total.div_ceil(threads).max(1);
        let mut cuts = vec![0usize];
        let mut acc = 0usize;
        for (i, g) in feats.iter().enumerate() {
            acc += vertex_count(g);
            if acc >= per * cuts.len() && i + 1 < n {
                cuts.push(i + 1);
            }
        }
        cuts.push(n);
        std::thread::scope(|s| {
            let mut bbox_rest: &mut [Option<[f64; 4]>] = &mut bbox;
            let mut imp_rest: &mut [f32] = &mut imp;
            let mut done_f = 0usize;
            let mut done_v = 0usize;
            for w in cuts.windows(2) {
                let (f0, f1) = (w[0], w[1]);
                if f1 <= f0 {
                    continue;
                }
                let v1 = imp_off[f1] as usize;
                let (b, br) = std::mem::take(&mut bbox_rest).split_at_mut(f1 - done_f);
                let (v, vr) = std::mem::take(&mut imp_rest).split_at_mut(v1 - done_v);
                bbox_rest = br;
                imp_rest = vr;
                done_f = f1;
                done_v = v1;
                let chunk = &feats[f0..f1];
                s.spawn(move || analyze(chunk, b, v));
            }
        });

        // Coarse vertex lists for long features.
        let nl = LEVEL_ZOOMS.len();
        let tols: Vec<f32> = (0..nl).map(level_tol).collect();
        let mut big = vec![u32::MAX; n];
        let mut level_off: Vec<u32> = Vec::new();
        let mut levels: Vec<u32> = Vec::new();
        let mut nbig = 0u32;
        for i in 0..n {
            let (a, b) = (imp_off[i] as usize, imp_off[i + 1] as usize);
            if b - a < LEVEL_MIN_VERTICES {
                continue;
            }
            big[i] = nbig;
            nbig += 1;
            let slice = &imp[a..b];
            for &t in &tols {
                level_off.push(levels.len() as u32);
                levels.extend(slice.iter().enumerate().filter(|(_, w)| **w >= t).map(|(j, _)| j as u32));
            }
            level_off.push(levels.len() as u32);
        }
        levels.shrink_to_fit();

        // Grid over the bulk of the data: the 1st..99th percentile of feature centers, padded,
        // so one stray placemark at 0,0 cannot stretch the cells over the whole world. Anything
        // wider or taller than a cell, or outside the grid, goes to the R-tree.
        let db = {
            let mut xs: Vec<f64> = bbox.iter().flatten().map(|b| (b[0] + b[2]) / 2.0).collect();
            let mut ys: Vec<f64> = bbox.iter().flatten().map(|b| (b[1] + b[3]) / 2.0).collect();
            let m = xs.len();
            if m == 0 {
                [0.0, 0.0, 1.0, 1.0]
            } else {
                let k = (m / 100).max(usize::from(m >= 10));
                let (lo, hi) = (k, m - 1 - k);
                let pick = |v: &mut Vec<f64>, k: usize| *v.select_nth_unstable_by(k, |a, b| a.total_cmp(b)).1;
                let (x0, x1) = (pick(&mut xs, lo), pick(&mut xs, hi));
                let (y0, y1) = (pick(&mut ys, lo), pick(&mut ys, hi));
                let (px, py) = (((x1 - x0) * 0.1).max(1e-9), ((y1 - y0) * 0.1).max(1e-9));
                [x0 - px, y0 - py, x1 + px, y1 + py]
            }
        };
        let side = ((n as f64 / 6.0).sqrt().ceil() as u32).clamp(1, 512);
        let (nx, ny) = (side, side);
        let cw = ((db[2] - db[0]) / nx as f64).max(1e-12);
        let ch = ((db[3] - db[1]) / ny as f64).max(1e-12);
        let mut cell_of_feat: Vec<u32> = vec![u32::MAX; n];
        let mut counts = vec![0u32; (nx * ny) as usize + 1];
        let mut large_feats = Vec::new();
        for (i, b) in bbox.iter().enumerate() {
            let Some(b) = b else { continue };
            if b[2] - b[0] > cw || b[3] - b[1] > ch || b[0] < db[0] || b[1] < db[1] || b[2] > db[2] || b[3] > db[3] {
                large_feats.push(i as u32);
                continue;
            }
            let cx = (((b[0] + b[2]) / 2.0 - db[0]) / cw).floor().clamp(0.0, (nx - 1) as f64) as u32;
            let cy = (((b[1] + b[3]) / 2.0 - db[1]) / ch).floor().clamp(0.0, (ny - 1) as f64) as u32;
            let c = cy * nx + cx;
            cell_of_feat[i] = c;
            counts[c as usize + 1] += 1;
        }
        for c in 1..counts.len() {
            counts[c] += counts[c - 1];
        }
        let start = counts.clone();
        let small = start[start.len() - 1] as usize;
        let mut order = vec![0u32; small];
        let mut fill = counts;
        for (i, &c) in cell_of_feat.iter().enumerate() {
            if c != u32::MAX {
                order[fill[c as usize] as usize] = i as u32;
                fill[c as usize] += 1;
            }
        }
        let large: Vec<Item> = large_feats.iter().enumerate().map(|(k, &i)| Item { b: bbox[i as usize].unwrap_or([1.0, 1.0, 0.0, 0.0]), pos: (small + k) as u32 }).collect();
        order.extend(large_feats);
        let obbox: Vec<[f64; 4]> = order.iter().map(|&i| bbox[i as usize].unwrap_or([1.0, 1.0, 0.0, 0.0])).collect();
        let grid = Grid { x0: db[0], y0: db[1], cw, ch, nx, ny, start };
        Spatial { order, obbox, imp, imp_off, levels, level_off, big, grid, large: rstar::RTree::bulk_load(large), fingerprint: fingerprint(layers) }
    }

    /// Call `f` with the position in `order` of every feature whose bounds touch `r` (Mercator);
    /// each at most once, in scan order.
    #[inline]
    fn for_each_in(&self, r: [f64; 4], mut f: impl FnMut(usize)) {
        let g = &self.grid;
        let (cx0, cy0) = g.cell_of(r[0] - g.cw, r[1] - g.ch);
        let (cx1, cy1) = g.cell_of(r[2] + g.cw, r[3] + g.ch);
        for cy in cy0..=cy1 {
            let row = (cy * g.nx) as usize;
            let (a, b) = (g.start[row + cx0 as usize] as usize, g.start[row + cx1 as usize + 1] as usize);
            for (k, bb) in self.obbox[a..b].iter().enumerate() {
                if intersects(bb, &r) {
                    f(a + k);
                }
            }
        }
        if self.large.size() > 0 {
            let env = rstar::AABB::from_corners([r[0], r[1]], [r[2], r[3]]);
            for it in self.large.locate_in_envelope_intersecting(&env) {
                f(it.pos as usize);
            }
        }
    }
}

#[inline]
fn intersects(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[2] >= b[0] && a[0] <= b[2] && a[3] >= b[1] && a[1] <= b[3]
}

fn rgba(hex: &str, alpha: f32) -> [u8; 4] {
    let c = hex_color(hex, alpha).to_color_u8();
    [c.red(), c.green(), c.blue(), c.alpha()]
}

impl Scene {
    pub fn new(layers: Vec<Layer>) -> Arc<Scene> {
        Scene::rebuild(layers, None)
    }

    /// Build a scene, reusing `prev`'s geometry analysis when only styles or visibility changed.
    pub fn rebuild(layers: Vec<Layer>, prev: Option<&Scene>) -> Arc<Scene> {
        let spatial = match prev {
            Some(p) if p.spatial.fingerprint == fingerprint(&layers) => p.spatial.clone(),
            _ => Arc::new(Spatial::build(&layers)),
        };
        let mut layer_start = Vec::with_capacity(layers.len() + 1);
        let mut styles = Vec::with_capacity(spatial.order.len());
        for (li, l) in layers.iter().enumerate() {
            layer_start.push(styles.len() as u32);
            for f in &l.features {
                styles.push(FeatStyle { stroke: rgba(&f.style.stroke, 1.0), fill: rgba(&f.style.fill, f.style.fill_opacity), width: f.style.width, visible: f.visible, point: matches!(*f.geometry, Geometry::Point(_)), layer: li as u32 });
            }
        }
        layer_start.push(styles.len() as u32);
        let layer_visible = layers.iter().map(|l| l.visible).collect();
        let ostyles = spatial.order.iter().map(|&i| styles[i as usize]).collect();
        Arc::new(Scene { layers, spatial, styles, ostyles, layer_start, layer_visible })
    }

    /// Number of features in the scene.
    pub fn len(&self) -> usize {
        self.styles.len()
    }
    pub fn is_empty(&self) -> bool {
        self.styles.is_empty()
    }

    #[inline]
    fn locate(&self, idx: u32) -> (usize, usize) {
        let li = self.styles[idx as usize].layer as usize;
        (li, (idx - self.layer_start[li]) as usize)
    }

    /// Flat index of feature `fid` in layer `lid`.
    fn flat_index(&self, lid: u64, fid: u64) -> Option<u32> {
        let li = self.layers.iter().position(|l| l.id == lid)?;
        let fi = self.layers[li].features.iter().position(|f| f.id == fid)?;
        Some(self.layer_start[li] + fi as u32)
    }

    #[inline]
    fn feature(&self, idx: u32) -> &crate::model::Feature {
        let (li, fi) = self.locate(idx);
        &self.layers[li].features[fi]
    }

    /// Copy into `out` the vertices of `ring` (feature `idx`, starting at feature-local vertex
    /// `start`) that survive Douglas-Peucker at `tol` Mercator units. Endpoints always survive.
    fn thin(&self, idx: u32, start: usize, ring: &[Coord], tol: f32, out: &mut Vec<Coord>) {
        out.clear();
        let sp = &self.spatial;
        let base = sp.imp_off[idx as usize] as usize + start;
        let imp = &sp.imp[base..base + ring.len()];
        let b = sp.big[idx as usize];
        // Coarsest level whose tolerance is at most `tol`: its list holds every survivor.
        let level = (0..LEVEL_ZOOMS.len()).rev().find(|&k| level_tol(k) <= tol);
        match (b, level) {
            (b, Some(k)) if b != u32::MAX => {
                let o = b as usize * (LEVEL_ZOOMS.len() + 1);
                let list = &sp.levels[sp.level_off[o + k] as usize..sp.level_off[o + k + 1] as usize];
                let lo = list.partition_point(|&j| (j as usize) < start);
                let hi = list.partition_point(|&j| (j as usize) < start + ring.len());
                for &j in &list[lo..hi] {
                    let j = j as usize - start;
                    if imp[j] >= tol {
                        out.push(ring[j]);
                    }
                }
            }
            _ => {
                for (j, &w) in imp.iter().enumerate() {
                    if w >= tol {
                        out.push(ring[j]);
                    }
                }
            }
        }
        if out.is_empty() {
            out.extend(ring.first());
            out.extend(ring.last());
        }
    }

    /// (layer index, feature index) of every feature whose bounds touch the lon/lat box `vb`, in
    /// draw order.
    pub fn query(&self, vb: [f64; 4]) -> Vec<(usize, usize)> {
        let nw = merc([vb[0], vb[3]]);
        let se = merc([vb[2], vb[1]]);
        let r = [nw[0].min(se[0]), nw[1].min(se[1]), nw[0].max(se[0]), nw[1].max(se[1])];
        let mut v: Vec<u32> = Vec::new();
        self.spatial.for_each_in(r, |k| v.push(self.spatial.order[k]));
        v.sort_unstable();
        v.into_iter().map(|i| self.locate(i)).collect()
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
    /// Halo every feature of this (layer, folder).
    pub highlight_folder: Option<(u64, String)>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions { background: [0xee, 0xf1, 0xf5], selected: None, draw_ring: Vec::new(), scale: 1.0, basemap: None, highlight_folder: None }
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

fn color_of(c: [u8; 4]) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], c[3])
}

/// Project a ring/line to screen, dropping points that move less than ~0.6 px. The true last
/// vertex is always kept.
fn project(proj: &Projector, c: &[Coord], scale: f32) -> Vec<(f32, f32)> {
    let min_d2 = (0.6 * scale) * (0.6 * scale);
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(c.len().min(4096));
    for p in c {
        let (x, y) = proj.project(*p);
        let (x, y) = (x as f32, y as f32);
        if let Some(&(lx, ly)) = out.last() {
            let (dx, dy) = (x - lx, y - ly);
            if dx * dx + dy * dy < min_d2 {
                continue;
            }
        }
        out.push((x, y));
    }
    if let (Some(last), Some(&(lx, ly))) = (c.last(), out.last()) {
        let (x, y) = proj.project(*last);
        if (x as f32, y as f32) != (lx, ly) {
            out.push((x as f32, y as f32));
        }
    }
    out
}

/// Append `pts` as an open polyline, skipping segments that lie entirely outside `clip`
/// (`[x0, y0, x1, y1]`, already widened by the stroke). A render band only strokes its own slice
/// of a long line this way. Returns the number of vertices appended.
fn append_polyline(pb: &mut PathBuilder, pts: &[(f32, f32)], clip: [f32; 4]) -> usize {
    if pts.len() < 2 {
        return 0;
    }
    let mut n = 0;
    let mut in_run = false;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let out = (a.0 < clip[0] && b.0 < clip[0]) || (a.0 > clip[2] && b.0 > clip[2]) || (a.1 < clip[1] && b.1 < clip[1]) || (a.1 > clip[3] && b.1 > clip[3]);
        if out {
            in_run = false;
            continue;
        }
        if !in_run {
            pb.move_to(a.0, a.1);
            n += 1;
            in_run = true;
        }
        pb.line_to(b.0, b.1);
        n += 1;
    }
    n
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
    // Round joins are invisible under ~2.5 px; round caps stay so split routes meet cleanly.
    let join = if width < 2.5 { LineJoin::Bevel } else { LineJoin::Round };
    Stroke { width, line_cap: LineCap::Round, line_join: join, ..Default::default() }
}

/// Strokes queued by (color, width): consecutive features that share a style become one path.
struct StrokeBatch {
    key: ([u8; 4], u32),
    pb: PathBuilder,
    n: usize,
}

impl StrokeBatch {
    fn flush(&mut self, pm: &mut Pixmap, paint: &mut Paint) {
        if self.n == 0 {
            return;
        }
        let pb = std::mem::replace(&mut self.pb, PathBuilder::new());
        if let Some(path) = pb.finish() {
            paint.set_color(color_of(self.key.0));
            pm.stroke_path(&path, paint, &stroke(self.key.1 as f32 / 100.0), Transform::identity(), None);
        }
        self.n = 0;
    }
    fn begin(&mut self, pm: &mut Pixmap, paint: &mut Paint, key: ([u8; 4], u32)) {
        if key != self.key || self.n > BATCH_VERTICES {
            self.flush(pm, paint);
            self.key = key;
        }
    }
}

pub fn render(scene: &Scene, vp: &Viewport, width: u32, height: u32, opts: &RenderOptions) -> Pixmap {
    let mut pm = Pixmap::new(width.max(1), height.max(1)).expect("pixmap");
    match &opts.basemap {
        Some((bm, settings)) if !bm.is_empty() && settings.theme != basemap::Theme::Off => bm.draw(&mut pm, vp, opts.scale, settings),
        _ => pm.fill(Color::from_rgba8(opts.background[0], opts.background[1], opts.background[2], 255)),
    }
    let id = Transform::identity();
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    let proj = vp.projector();
    let (w, h) = (width as f64, height as f64);
    let scale = opts.scale;
    let tol = (THIN_PX * scale as f64 / proj.s) as f32;
    let dot_px = DOT_PX * scale as f64;
    // Strokes up to 20 px wide can reach in from just outside the frame.
    let pad = 24.0 * scale as f64;
    let view = proj.merc_rect(-pad, -pad, w + pad, h + pad);
    let sp = &scene.spatial;

    // Pass 0: sort what is in view into dots (sub-pixel features) and features to draw.
    let mut dots: Vec<(f32, f32, u16, [u8; 4])> = Vec::new();
    let mut drawn: Vec<u32> = Vec::new();
    sp.for_each_in(view, |k| {
        let st = &scene.ostyles[k];
        if !st.visible || !scene.layer_visible[st.layer as usize] {
            return;
        }
        let b = &sp.obbox[k];
        let ext = (b[2] - b[0]).max(b[3] - b[1]) * proj.s;
        if ext < dot_px && !st.point {
            let (x, y) = proj.px([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
            if x >= -2.0 && y >= -2.0 && x <= w + 2.0 && y <= h + 2.0 {
                // No bigger than the line is wide, and no bigger than the feature itself.
                let size = (st.width.max(1.0) * scale).min(ext.max(1.0) as f32);
                dots.push((x as f32, y as f32, (size * 10.0) as u16, st.stroke));
            }
        } else {
            drawn.push(sp.order[k]);
        }
    });
    drawn.sort_unstable();

    let mut buf: Vec<Coord> = Vec::new();
    let mut thinned = |idx: u32, start: usize, c: &[Coord]| -> Vec<(f32, f32)> {
        scene.thin(idx, start, c, tol, &mut buf);
        project(&proj, &buf, scale)
    };
    let clip_for = |width_px: f32| -> [f32; 4] {
        let m = width_px / 2.0 + 2.0;
        [-m, -m, w as f32 + m, h as f32 + m]
    };

    // Folder halo: a soft accent band under every drawn feature in the selected folder.
    if let Some((lid, folder)) = &opts.highlight_folder {
        if let Some(li) = scene.layers.iter().position(|l| l.id == *lid) {
            paint.set_color(Color::from_rgba8(0x0f, 0x5f, 0xd7, 70));
            let mut pb = PathBuilder::new();
            let mut wsum = 0.0f32;
            let mut n = 0usize;
            for &i in &drawn {
                if scene.styles[i as usize].layer as usize != li {
                    continue;
                }
                let f = scene.feature(i);
                if !crate::app::folder_matches(&f.folder, folder) {
                    continue;
                }
                let width_px = (f.style.width + 6.0) * scale;
                match &*f.geometry {
                    Geometry::Point(c) => {
                        let (x, y) = proj.project(*c);
                        if let Some(p) = PathBuilder::from_circle(x as f32, y as f32, 8.0 * scale) {
                            pm.fill_path(&p, &paint, FillRule::Winding, id, None);
                        }
                    }
                    Geometry::Line(c) => {
                        append_polyline(&mut pb, &thinned(i, 0, c), clip_for(width_px));
                        wsum += width_px;
                        n += 1;
                    }
                    Geometry::Polygon(r) => {
                        if let Some(ring) = r.first() {
                            let mut pts = thinned(i, 0, ring);
                            if let Some(&first) = pts.first() {
                                pts.push(first);
                            }
                            append_polyline(&mut pb, &pts, clip_for(width_px));
                            wsum += width_px;
                            n += 1;
                        }
                    }
                }
            }
            if let Some(p) = pb.finish() {
                pm.stroke_path(&p, &paint, &stroke(wsum / n.max(1) as f32), id, None);
            }
        }
    }

    // Selection halo, under everything else.
    if let Some((lid, fid)) = opts.selected {
        if let Some(i) = scene.flat_index(lid, fid) {
            let f = scene.feature(i);
            paint.set_color(Color::from_rgba8(0x11, 0x18, 0x27, 90));
            let width_px = (f.style.width + 7.0) * scale;
            match &*f.geometry {
                Geometry::Point(c) => {
                    let (x, y) = proj.project(*c);
                    if let Some(p) = PathBuilder::from_circle(x as f32, y as f32, 10.0 * scale) {
                        pm.fill_path(&p, &paint, FillRule::Winding, id, None);
                    }
                }
                Geometry::Line(c) => {
                    let mut pb = PathBuilder::new();
                    if append_polyline(&mut pb, &thinned(i, 0, c), clip_for(width_px)) > 0 {
                        if let Some(p) = pb.finish() {
                            pm.stroke_path(&p, &paint, &stroke(width_px), id, None);
                        }
                    }
                }
                Geometry::Polygon(r) => {
                    if let Some(ring) = r.first() {
                        let mut pts = thinned(i, 0, ring);
                        if let Some(&first) = pts.first() {
                            pts.push(first);
                        }
                        let mut pb = PathBuilder::new();
                        if append_polyline(&mut pb, &pts, clip_for(width_px)) > 0 {
                            if let Some(p) = pb.finish() {
                                pm.stroke_path(&p, &paint, &stroke(width_px), id, None);
                            }
                        }
                    }
                }
            }
        }
    }

    // Pass 1: polygons. Fills are per feature (holes need even-odd); outlines are batched.
    let mut batch = StrokeBatch { key: ([0; 4], 0), pb: PathBuilder::new(), n: 0 };
    for &i in &drawn {
        let f = scene.feature(i);
        let Geometry::Polygon(rings) = &*f.geometry else { continue };
        let st = scene.styles[i as usize];
        let width_px = st.width * scale;
        let mut pb = PathBuilder::new();
        let mut outline: Vec<Vec<(f32, f32)>> = Vec::with_capacity(rings.len());
        let mut start = 0usize;
        for ring in rings {
            let pts = thinned(i, start, ring);
            start += ring.len();
            if pts.len() < 3 {
                continue;
            }
            pb.move_to(pts[0].0, pts[0].1);
            for p in &pts[1..] {
                pb.line_to(p.0, p.1);
            }
            pb.close();
            outline.push(pts);
        }
        if st.fill[3] > 0 {
            if let Some(path) = pb.finish() {
                paint.set_color(color_of(st.fill));
                pm.fill_path(&path, &paint, FillRule::EvenOdd, id, None);
            }
        }
        batch.begin(&mut pm, &mut paint, (st.stroke, (width_px * 100.0) as u32));
        for mut pts in outline {
            pts.push(pts[0]);
            batch.n += append_polyline(&mut batch.pb, &pts, clip_for(width_px));
        }
    }
    batch.flush(&mut pm, &mut paint);

    // Pass 2: lines, batched by style.
    for &i in &drawn {
        let f = scene.feature(i);
        let Geometry::Line(c) = &*f.geometry else { continue };
        let st = scene.styles[i as usize];
        let width_px = st.width * scale;
        batch.begin(&mut pm, &mut paint, (st.stroke, (width_px * 100.0) as u32));
        batch.n += append_polyline(&mut batch.pb, &thinned(i, 0, c), clip_for(width_px));
    }
    batch.flush(&mut pm, &mut paint);

    plot_dots(&mut pm, &dots);

    // Pass 3: point markers, batched by color. Dense clouds keep one marker per pixel.
    let r = if vp.zoom - (scale as f64).log2() >= 12.0 { 3.5 } else { 2.5 } * scale;
    let mut point_batches: HashMap<[u8; 4], (PathBuilder, usize)> = HashMap::new();
    let mut taken: HashSet<(i32, i32, [u8; 4])> = HashSet::new();
    let many = drawn.len() > 5_000;
    let flush_points = |pm: &mut Pixmap, paint: &mut Paint, color: [u8; 4], pb: PathBuilder| {
        if let Some(path) = pb.finish() {
            paint.set_color(color_of(color));
            pm.fill_path(&path, paint, FillRule::Winding, id, None);
            paint.set_color(Color::WHITE);
            pm.stroke_path(&path, paint, &stroke(1.0 * scale), id, None);
        }
    };
    for &i in &drawn {
        let f = scene.feature(i);
        let Geometry::Point(c) = &*f.geometry else { continue };
        let st = scene.styles[i as usize];
        let (x, y) = proj.project(*c);
        if x < -10.0 || y < -10.0 || x > w + 10.0 || y > h + 10.0 {
            continue;
        }
        if many && !taken.insert((x as i32, y as i32, st.stroke)) {
            continue;
        }
        let e = point_batches.entry(st.stroke).or_insert_with(|| (PathBuilder::new(), 0));
        e.0.push_circle(x as f32, y as f32, r);
        e.1 += 1;
        if e.1 >= BATCH_POINTS {
            let (pb, _) = std::mem::replace(e, (PathBuilder::new(), 0));
            flush_points(&mut pm, &mut paint, st.stroke, pb);
        }
    }
    for (color, (pb, _)) in point_batches.drain() {
        flush_points(&mut pm, &mut paint, color, pb);
    }

    // In-progress clip polygon.
    if !opts.draw_ring.is_empty() {
        let pts = project(&proj, &opts.draw_ring, scale);
        if pts.len() >= 3 {
            if let Some(p) = path_of(&pts, true) {
                paint.set_color(Color::from_rgba8(0x0f, 0x5f, 0xd7, 30));
                pm.fill_path(&p, &paint, FillRule::Winding, id, None);
            }
        }
        if let Some(p) = path_of(&pts, false) {
            let mut s = stroke(2.0 * scale);
            s.dash = StrokeDash::new(vec![6.0 * scale, 4.0 * scale], 0.0);
            paint.set_color(Color::from_rgba8(0x0f, 0x5f, 0xd7, 255));
            pm.stroke_path(&p, &paint, &s, id, None);
        }
        for (x, y) in &pts {
            if let Some(c) = PathBuilder::from_circle(*x, *y, 4.0 * scale) {
                paint.set_color(Color::WHITE);
                pm.fill_path(&c, &paint, FillRule::Winding, id, None);
                paint.set_color(Color::from_rgba8(0x0f, 0x5f, 0xd7, 255));
                pm.stroke_path(&c, &paint, &stroke(2.0 * scale), id, None);
            }
        }
    }
    pm
}

/// Blend small squares directly into a premultiplied RGBA pixmap. `w10` is the dot size in tenths
/// of a pixel; anything under a pixel is drawn as one pixel at proportional opacity.
fn plot_dots(pm: &mut Pixmap, dots: &[(f32, f32, u16, [u8; 4])]) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let data = pm.data_mut();
    for &(x, y, w10, rgba) in dots {
        let size = (w10 as f32 / 10.0).max(0.6);
        let px = size.ceil().clamp(1.0, 4.0) as i32;
        let alpha = (size / px as f32).clamp(0.25, 1.0);
        let a = (rgba[3] as f32 / 255.0 * alpha).min(1.0);
        let (sr, sg, sb) = (rgba[0] as f32 * a, rgba[1] as f32 * a, rgba[2] as f32 * a);
        let x0 = (x - size / 2.0).round() as i32;
        let y0 = (y - size / 2.0).round() as i32;
        for yy in y0..y0 + px {
            if yy < 0 || yy >= h {
                continue;
            }
            for xx in x0..x0 + px {
                if xx < 0 || xx >= w {
                    continue;
                }
                let i = ((yy * w + xx) * 4) as usize;
                let inv = 1.0 - a;
                data[i] = (sr + data[i] as f32 * inv) as u8;
                data[i + 1] = (sg + data[i + 1] as f32 * inv) as u8;
                data[i + 2] = (sb + data[i + 2] as f32 * inv) as u8;
                data[i + 3] = (a * 255.0 + data[i + 3] as f32 * inv) as u8;
            }
        }
    }
}

/// Render using all cores: the canvas is cut into horizontal bands, each rendered by a thread with
/// a viewport shifted so the band starts at y = 0, then stitched. Band edges are exact because
/// every band sees the full geometry; each only strokes the segments that cross it.
pub fn render_parallel(scene: &Scene, vp: &Viewport, width: u32, height: u32, opts: &RenderOptions) -> Pixmap {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16);
    // Small scenes are not worth splitting: the fixed cost per band outweighs the work.
    let bands = if scene.len() < 2_000 { threads.min(4) } else { threads * 2 }.min((height / 48).max(1) as usize);
    if bands <= 1 || height < 96 {
        return render(scene, vp, width, height, opts);
    }
    let band_h = height.div_ceil(bands as u32);
    let (_, cy) = vp.to_screen(vp.center); // == h/2
    let results: Vec<(u32, Pixmap)> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..bands)
            .map(|i| {
                let y0 = i as u32 * band_h;
                let h = band_h.min(height.saturating_sub(y0));
                s.spawn(move || {
                    let mut v = *vp;
                    v.height = h as f64;
                    // Shift the center so that screen row y0 of the full frame lands on row 0 here.
                    let want_y = cy - y0 as f64;
                    let (_, now_y) = v.to_screen(vp.center);
                    v.pan_px(0.0, want_y - now_y);
                    (y0, render(scene, &v, width, h.max(1), opts))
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

fn bbox_visible(vp: &Viewport, c: &[Coord]) -> bool {
    let vb = vp.bounds();
    let mut any = false;
    let (mut minx, mut miny, mut maxx, mut maxy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in c {
        minx = minx.min(p[0]);
        miny = miny.min(p[1]);
        maxx = maxx.max(p[0]);
        maxy = maxy.max(p[1]);
        any = true;
    }
    any && maxx >= vb[0] && minx <= vb[2] && maxy >= vb[1] && miny <= vb[3]
}

/// Distance in pixels from a screen point to the nearest part of a feature, if within `max_px`.
pub fn hit_distance(vp: &Viewport, g: &Geometry, sx: f64, sy: f64, max_px: f64) -> Option<f64> {
    let proj = vp.projector();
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
            let s = proj.project(*p);
            if let Some(q) = prev {
                best = best.min(seg_d(q, s));
            }
            prev = Some(s);
        }
        best
    };
    let d = match g {
        Geometry::Point(c) => {
            let (x, y) = proj.project(*c);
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

    fn line(id: u64, c: Vec<Coord>) -> Feature {
        Feature { id, name: "r".into(), folder: "".into(), class: RouteClass::Metro, geometry: Geometry::Line(c).into(), style: Style::default().into(), visible: true }
    }

    fn big_layer() -> Layer {
        let mut features = Vec::new();
        for i in 0..40u64 {
            let t = i as f64 * 0.05;
            features.push(line(i + 1, vec![[-97.0 + t, 32.0], [-96.5 + t, 33.0 - t], [-96.0, 32.5 + t]]));
        }
        // A long wiggly route, so thinning and band clipping are exercised.
        let wiggle: Vec<Coord> = (0..2000).map(|i| [-97.5 + i as f64 * 0.001, 32.2 + 0.0004 * (i as f64 * 0.3).sin()]).collect();
        features.push(line(50, wiggle));
        features.push(Feature { id: 99, name: "p".into(), folder: "".into(), class: RouteClass::Footprint, geometry: Geometry::Polygon(vec![vec![[-97.5, 31.5], [-95.5, 31.5], [-95.5, 33.5], [-97.5, 31.5]]]).into(), style: Style::default().into(), visible: true });
        features.push(Feature { id: 100, name: "pt".into(), folder: "".into(), class: RouteClass::Metro, geometry: Geometry::Point([-96.6, 32.6]).into(), style: Style::default().into(), visible: true });
        Layer { id: 1, name: "l".into(), source: "".into(), visible: true, features }
    }

    #[test]
    fn parallel_matches_single_thread() {
        let l = big_layer();
        let mut vp = Viewport { width: 300.0, height: 400.0, ..Default::default() };
        vp.fit_bounds([-97.5, 31.5, -95.5, 33.5], 10.0);
        let scene = Scene::new(vec![l]);
        let opts = RenderOptions { selected: Some((1, 3)), ..Default::default() };
        let a = render(&scene, &vp, 300, 400, &opts);
        let b = render_parallel(&scene, &vp, 300, 400, &opts);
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
                line(2, vec![[-97.0, 32.0], [-96.0, 33.0]]),
                Feature { id: 3, name: "b".into(), folder: "".into(), class: RouteClass::Footprint, geometry: Geometry::Polygon(vec![vec![[-97.5, 31.5], [-95.5, 31.5], [-95.5, 33.5], [-97.5, 31.5]]]).into(), style: Style::default().into(), visible: true },
            ],
        };
        let mut vp = Viewport { width: 400.0, height: 300.0, ..Default::default() };
        vp.fit_bounds([-97.5, 31.5, -95.5, 33.5], 10.0);
        let scene = Scene::new(vec![l.clone()]);
        let pm = render(&scene, &vp, 400, 300, &RenderOptions { selected: Some((1, 2)), ..Default::default() });
        assert_eq!(pm.width(), 400);
        let (x, y) = vp.to_screen([-96.5, 32.5]);
        assert!(hit_distance(&vp, &l.features[0].geometry, x, y, 6.0).is_some());
        assert!(hit_distance(&vp, &l.features[0].geometry, x + 50.0, y, 6.0).is_none());
        assert_eq!(scene.query([-96.6, 32.4, -96.4, 32.6]).len(), 2);
    }

    #[test]
    fn subpixel_features_are_plotted() {
        // 2,000 ten-meter laterals seen from a state-wide view must leave a mark.
        let mut features = Vec::new();
        for i in 0..2000u64 {
            let x = -97.0 + (i % 50) as f64 * 0.0002;
            let y = 32.0 + (i / 50) as f64 * 0.0002;
            features.push(line(i + 1, vec![[x, y], [x + 0.0001, y + 0.0001]]));
        }
        let l = Layer { id: 1, name: "l".into(), source: "".into(), visible: true, features };
        let mut vp = Viewport { width: 400.0, height: 300.0, ..Default::default() };
        vp.fit_bounds([-99.0, 30.0, -95.0, 34.0], 10.0);
        let scene = Scene::new(vec![l]);
        let bg = RenderOptions::default().background;
        let pm = render(&scene, &vp, 400, 300, &RenderOptions::default());
        let marked = pm.data().chunks(4).filter(|p| p[0] != bg[0] || p[1] != bg[1] || p[2] != bg[2]).count();
        assert!(marked > 0, "sub-pixel features vanished");
    }

    #[test]
    fn importance_is_a_douglas_peucker() {
        let pts: Vec<[f64; 2]> = (0..200).map(|i| [i as f64, (i as f64 * 0.1).sin() * 10.0 + if i == 100 { 40.0 } else { 0.0 }]).collect();
        let mut imp = vec![0.0f32; pts.len()];
        importance(&pts, &mut imp);
        assert!(imp[0].is_infinite() && imp[199].is_infinite());
        // The spike is the most important interior vertex; children never outrank parents.
        let top = imp[1..199].iter().cloned().fold(0.0f32, f32::max);
        assert_eq!(imp[100], top);
        assert!(imp[1..199].iter().all(|v| *v <= top));
        for tol in [0.5f32, 2.0, 5.0, 30.0] {
            let kept: Vec<usize> = (0..pts.len()).filter(|&i| imp[i] >= tol).collect();
            let lonlat: Vec<Coord> = pts.iter().map(|p| [p[0] * 1e-3, p[1] * 1e-3]).collect();
            let kept_dp = crate::geom::simplify_line(&lonlat, tol as f64 * 1e-3 * 111_320.0);
            // Same order of magnitude as a direct pass (lat scaling differs slightly).
            assert!((kept.len() as f64 / kept_dp.len() as f64 - 1.0).abs() < 0.5, "tol {tol}: {} vs {}", kept.len(), kept_dp.len());
        }
        // Collinear input: interior vertices are worthless.
        let flat: Vec<[f64; 2]> = (0..50).map(|i| [i as f64, 0.0]).collect();
        let mut imp = vec![1.0f32; 50];
        importance(&flat, &mut imp);
        assert!(imp[1..49].iter().all(|v| *v < 1e-9), "{imp:?}");
    }

    #[test]
    fn polyline_clip_keeps_crossing_segments() {
        let mut pb = PathBuilder::new();
        let pts = [(-50.0, -50.0), (-40.0, -40.0), (10.0, 10.0), (20.0, 20.0), (200.0, 200.0), (300.0, 300.0)];
        let n = append_polyline(&mut pb, &pts, [0.0, 0.0, 100.0, 100.0]);
        // Dropped: (-50,-50)-(-40,-40) and (200,200)-(300,300). Kept as one run: 4 vertices.
        assert_eq!(n, 4);
        let b = pb.finish().unwrap().bounds();
        assert!(b.left() == -40.0 && b.right() == 200.0);
    }

    #[test]
    fn rebuild_reuses_geometry_when_only_style_changes() {
        let mut l = big_layer();
        let a = Scene::new(vec![l.clone()]);
        l.features[0].style_mut().stroke = "#00ff00".into();
        l.features[1].visible = false;
        let b = Scene::rebuild(vec![l.clone()], Some(&a));
        assert!(Arc::ptr_eq(&a.spatial, &b.spatial));
        assert_eq!(b.styles[0].stroke, [0, 255, 0, 255]);
        assert!(!b.styles[1].visible);
        if let Geometry::Line(c) = l.features[2].geometry_mut() {
            c.push([-90.0, 30.0]);
        }
        let c = Scene::rebuild(vec![l], Some(&b));
        assert!(!Arc::ptr_eq(&b.spatial, &c.spatial));
    }

    #[test]
    fn stray_point_does_not_flatten_the_grid() {
        let mut l = big_layer();
        l.features.push(Feature { id: 500, name: "null island".into(), folder: "".into(), class: RouteClass::Metro, geometry: Geometry::Point([0.0, 0.0]).into(), style: Style::default().into(), visible: true });
        let scene = Scene::new(vec![l]);
        let g = &scene.spatial.grid;
        // Cells stay the size of the Texas data, not a quarter of the planet.
        let span = g.cw * g.nx as f64;
        assert!(span < 0.02, "grid width {span}");
        assert_eq!(scene.query([-0.1, -0.1, 0.1, 0.1]).len(), 1);
        assert!(scene.query([-97.6, 31.4, -95.4, 33.6]).len() >= 40);
    }

    #[test]
    fn degenerate_geometry_renders() {
        let l = Layer {
            id: 1,
            name: "l".into(),
            source: "".into(),
            visible: true,
            features: vec![
                line(1, vec![]),
                line(2, vec![[-97.0, 32.0]]),
                line(3, vec![[-97.0, 32.0], [-97.0, 32.0]]),
                Feature { id: 4, name: "e".into(), folder: "".into(), class: RouteClass::Footprint, geometry: Geometry::Polygon(vec![]).into(), style: Style::default().into(), visible: true },
                Feature { id: 5, name: "e".into(), folder: "".into(), class: RouteClass::Footprint, geometry: Geometry::Polygon(vec![vec![[-97.0, 32.0], [-96.0, 32.0]]]).into(), style: Style::default().into(), visible: true },
                Feature { id: 6, name: "pole".into(), folder: "".into(), class: RouteClass::Metro, geometry: Geometry::Point([180.0, 90.0]).into(), style: Style::default().into(), visible: true },
            ],
        };
        let scene = Scene::new(vec![l]);
        let vp = Viewport { width: 200.0, height: 200.0, zoom: 12.0, center: [-97.0, 32.0] };
        let pm = render_parallel(&scene, &vp, 200, 200, &RenderOptions { highlight_folder: Some((1, String::new())), selected: Some((1, 5)), ..Default::default() });
        assert_eq!(pm.height(), 200);
        assert!(scene.query([-98.0, 31.0, -96.0, 33.0]).len() >= 2);
    }
}
