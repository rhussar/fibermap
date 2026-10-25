//! Offline basemap: public-domain vector packs (Census TIGER/Line + Natural Earth) built by
//! `scripts/build_basemap.py`, rendered with tiny-skia into cached 256 px tiles. The same renderer
//! feeds the screen and PNG/PDF export, so exports match what you see.

mod style;

pub use style::{Theme, ThemeStyle};

use crate::viewport::Viewport;
use rstar::{RTree, RTreeObject, AABB};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

pub const EXT: &str = "fmbasemap";

/// Layer ids written by `scripts/build_basemap.py`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Kind {
    Land = 1,
    Lake = 2,
    River = 3,
    Urban = 4,
    State = 5,
    County = 6,
    Rail = 7,
    Interstate = 8,
    Highway = 9,
    Street = 10,
    Ramp = 11,
    Place = 12,
}

impl Kind {
    /// Paint order: areas, boundaries, minor roads, major roads, then rail on top.
    fn draw_order(self) -> u8 {
        use Kind::*;
        match self {
            Land => 0,
            Urban => 1,
            Lake => 2,
            River => 3,
            County => 4,
            State => 5,
            Street => 6,
            Ramp => 7,
            Highway => 8,
            Interstate => 9,
            Rail => 10,
            Place => 11,
        }
    }

    fn from_id(id: i64) -> Option<Kind> {
        use Kind::*;
        Some(match id {
            1 => Land,
            2 => Lake,
            3 => River,
            4 => Urban,
            5 => State,
            6 => County,
            7 => Rail,
            8 => Interstate,
            9 => Highway,
            10 => Street,
            11 => Ramp,
            12 => Place,
            _ => return None,
        })
    }
}

/// What the user can switch on the map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub theme: Theme,
    pub counties: bool,
    pub rails: bool,
    pub streets: bool,
    pub labels: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: Theme::Light, counties: true, rails: true, streets: true, labels: true }
    }
}

impl Settings {
    fn shows(&self, k: Kind) -> bool {
        match k {
            Kind::County => self.counties,
            Kind::Rail => self.rails,
            Kind::Street | Kind::Ramp => self.streets,
            _ => true,
        }
    }
}

pub struct Feature {
    pub kind: Kind,
    pub minz: u8,
    pub maxz: u8,
    pub rank: u8,
    pub name: Option<Box<str>>,
    pub parts: Vec<Vec<[f32; 2]>>,
}

struct Item {
    env: AABB<[f32; 2]>,
    idx: u32,
}

impl RTreeObject for Item {
    type Envelope = AABB<[f32; 2]>;
    fn envelope(&self) -> Self::Envelope {
        self.env
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct TileKey {
    z: u8,
    x: u32,
    y: u32,
    /// Logical-to-device scale ×100 (line widths depend on it).
    scale: u16,
    settings: u32,
}

pub struct Basemap {
    pub features: Vec<Feature>,
    index: RTree<Item>,
    pub sources: Vec<String>,
    cache: Mutex<TileCache>,
}

struct TileCache {
    tiles: HashMap<TileKey, (Arc<Pixmap>, u64)>,
    clock: u64,
}

const CACHE_TILES: usize = 384; // 256×256×4 B each → ~96 MB worst case

impl std::fmt::Debug for Basemap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Basemap").field("features", &self.features.len()).field("sources", &self.sources).finish()
    }
}

impl Basemap {
    pub fn empty() -> Basemap {
        Basemap { features: Vec::new(), index: RTree::new(), sources: Vec::new(), cache: Mutex::new(TileCache { tiles: HashMap::new(), clock: 0 }) }
    }

    pub fn is_empty(&self) -> bool {
        self.features.is_empty()
    }

    /// Folders searched for `*.fmbasemap`, in order. All are read-only lookups:
    /// 1. `basemap/` next to the executable, or `Resources/basemap` inside a macOS .app bundle
    ///    (what the installer ships).
    /// 2. A per-machine or per-user deployment folder, where IT can drop packs without
    ///    reinstalling: `%ProgramData%\FiberMap\basemap`, `%LOCALAPPDATA%\FiberMap\basemap`,
    ///    `~/Library/Application Support/FiberMap/basemap`, `~/.local/share/fibermap/basemap`.
    /// 3. Only when the executable lives under a Cargo `target/` directory (a source checkout,
    ///    never an installed copy): `assets/basemap` at the checkout root.
    pub fn search_dirs() -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        #[cfg(feature = "devtools")]
        if let Some(d) = std::env::var_os("FIBERMAP_BASEMAP_DIR") {
            dirs.push(PathBuf::from(d));
        }
        if let Some(exe_dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
            dirs.push(exe_dir.join("basemap"));
            dirs.push(exe_dir.join("../Resources/basemap"));
            dirs.push(exe_dir.join("../Resources/assets/basemap")); // cargo-bundle keeps the relative path
            let in_cargo_target = exe_dir.parent().and_then(|p| p.file_name()).is_some_and(|n| n == "target");
            if in_cargo_target {
                dirs.push(exe_dir.join("../../assets/basemap"));
            }
        }
        for var in ["ProgramData", "LOCALAPPDATA"] {
            if let Some(d) = std::env::var_os(var) {
                dirs.push(PathBuf::from(d).join("FiberMap").join("basemap"));
            }
        }
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            dirs.push(home.join("Library/Application Support/FiberMap/basemap"));
            dirs.push(home.join(".local/share/fibermap/basemap"));
        }
        dirs
    }

    /// Load every pack found in `search_dirs()`. Missing folders are fine; bad packs are skipped with a warning.
    pub fn discover() -> Basemap {
        Self::discover_in(&Self::search_dirs())
    }

    /// Load every `*.fmbasemap` in the given folders (first folder wins on duplicate names).
    pub fn discover_in(dirs: &[PathBuf]) -> Basemap {
        Self::discover_in_with(dirs, &|_, _, _| {}).0
    }

    /// `discover_in` that reports each pack as it starts loading (name, index, count) and returns how many loaded.
    pub fn discover_in_with(dirs: &[PathBuf], on_pack: &dyn Fn(&str, usize, usize)) -> (Basemap, usize) {
        let mut b = Basemap::empty();
        let mut seen = std::collections::HashSet::new();
        let mut packs = Vec::new();
        for dir in dirs {
            let Ok(rd) = std::fs::read_dir(dir) else { continue };
            let mut files: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|e| e == EXT)).collect();
            files.sort();
            for f in files {
                let Some(name) = f.file_name().map(|n| n.to_owned()) else { continue };
                if seen.insert(name) {
                    packs.push(f);
                }
            }
        }
        let mut loaded = 0;
        for (i, f) in packs.iter().enumerate() {
            on_pack(&f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), i, packs.len());
            match b.load(f) {
                Ok(()) => loaded += 1,
                Err(e) => log::warn!("basemap pack {}: {e}", f.display()),
            }
        }
        on_pack("Indexing", packs.len(), packs.len());
        b.build_index();
        (b, loaded)
    }

    /// Append one pack. Call `build_index` afterwards.
    pub fn load(&mut self, path: &Path) -> crate::error::Result<()> {
        let conn = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let format: String = conn.query_row("SELECT value FROM meta WHERE key='format'", [], |r| r.get(0))?;
        if format != "fibermap-basemap/1" {
            return Err(crate::error::FmError::Other(format!("unsupported basemap format {format}")));
        }
        if let Ok(s) = conn.query_row("SELECT value FROM meta WHERE key='sources'", [], |r| r.get::<_, String>(0)) {
            self.sources.push(s);
        }
        let mut stmt = conn.prepare("SELECT layer, minz, maxz, rank, name, geom FROM feat")?;
        let mut rows = stmt.query([])?;
        let mut buf = Vec::new();
        while let Some(r) = rows.next()? {
            let Some(kind) = Kind::from_id(r.get(0)?) else { continue };
            let blob: Vec<u8> = r.get(5)?;
            buf.clear();
            flate2::read::ZlibDecoder::new(&blob[..]).read_to_end(&mut buf)?;
            let Some(parts) = decode(&buf) else { continue };
            let name: Option<String> = r.get(4)?;
            self.features.push(Feature {
                kind,
                minz: r.get::<_, i64>(1)?.clamp(0, 30) as u8,
                maxz: r.get::<_, i64>(2)?.clamp(0, 30) as u8,
                rank: r.get::<_, i64>(3)?.clamp(0, 255) as u8,
                name: name.map(String::into_boxed_str),
                parts,
            });
        }
        Ok(())
    }

    pub fn build_index(&mut self) {
        let items = self
            .features
            .iter()
            .enumerate()
            .filter_map(|(i, f)| {
                let mut it = f.parts.iter().flatten();
                let first = *it.next()?;
                let (mut lo, mut hi) = (first, first);
                for p in it {
                    lo = [lo[0].min(p[0]), lo[1].min(p[1])];
                    hi = [hi[0].max(p[0]), hi[1].max(p[1])];
                }
                Some(Item { env: AABB::from_corners(lo, hi), idx: i as u32 })
            })
            .collect();
        self.index = RTree::bulk_load(items);
        if let Ok(mut c) = self.cache.lock() {
            c.tiles.clear();
        }
    }

    /// Paint the basemap for `vp` (device pixels; `scale` = device pixels per logical pixel).
    pub fn draw(&self, pm: &mut Pixmap, vp: &Viewport, scale: f32, settings: &Settings) {
        let st = settings.theme.style();
        pm.fill(st.water);
        if self.is_empty() || settings.theme == Theme::Off {
            pm.fill(st.background);
            return;
        }
        // Tiles at the next integer zoom up, drawn scaled down (≤ 2×) so they stay crisp.
        let z = vp.zoom.ceil().clamp(0.0, 22.0);
        let k = 2f64.powf(vp.zoom - z);
        let (cx, cy) = world(vp.center, z);
        let ox = cx - vp.width / 2.0 / k; // tile-space origin of the screen's top-left
        let oy = cy - vp.height / 2.0 / k;
        let n = 2f64.powf(z) as i64;
        let (tx0, ty0) = ((ox / 256.0).floor() as i64, (oy / 256.0).floor() as i64);
        let (tx1, ty1) = (((ox + vp.width / k) / 256.0).floor() as i64, ((oy + vp.height / k) / 256.0).floor() as i64);
        let skey = settings_key(settings);
        let scale_key = (scale * 100.0).round() as u16;

        let mut wanted = Vec::new();
        for ty in ty0.max(0)..=ty1.min(n - 1) {
            for tx in tx0..=tx1 {
                let wx = tx.rem_euclid(n) as u32;
                wanted.push((tx, ty, TileKey { z: z as u8, x: wx, y: ty as u32, scale: scale_key, settings: skey }));
            }
        }
        let missing: Vec<TileKey> = {
            let c = self.cache.lock().unwrap();
            let mut seen = std::collections::HashSet::new();
            wanted.iter().map(|w| w.2).filter(|k| !c.tiles.contains_key(k) && seen.insert(*k)).collect()
        };
        if !missing.is_empty() {
            let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(missing.len());
            let chunk = missing.len().div_ceil(threads);
            let rendered: Vec<(TileKey, Pixmap)> = std::thread::scope(|s| {
                let handles: Vec<_> = missing.chunks(chunk).map(|ks| s.spawn(move || ks.iter().map(|k| (*k, self.render_tile(k, scale, settings, &st))).collect::<Vec<_>>())).collect();
                handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
            });
            let mut c = self.cache.lock().unwrap();
            for (k, p) in rendered {
                c.clock += 1;
                let t = c.clock;
                c.tiles.insert(k, (Arc::new(p), t));
            }
        }
        let mut c = self.cache.lock().unwrap();
        c.clock += 1;
        let now = c.clock;
        let paint = PixmapPaint { quality: if (k - 1.0).abs() < 1e-6 { FilterQuality::Nearest } else { FilterQuality::Bilinear }, ..Default::default() };
        for (tx, ty, key) in &wanted {
            if let Some((tile, used)) = c.tiles.get_mut(key) {
                *used = now;
                let sx = ((*tx as f64 * 256.0 - ox) * k) as f32;
                let sy = ((*ty as f64 * 256.0 - oy) * k) as f32;
                pm.draw_pixmap(0, 0, tile.as_ref().as_ref(), &paint, Transform::from_row(k as f32, 0.0, 0.0, k as f32, sx, sy), None);
            }
        }
        if c.tiles.len() > CACHE_TILES {
            let mut ages: Vec<(u64, TileKey)> = c.tiles.iter().map(|(k, v)| (v.1, *k)).collect();
            ages.sort_unstable_by_key(|a| a.0);
            for (_, k) in ages.into_iter().take(c.tiles.len() - CACHE_TILES * 3 / 4) {
                c.tiles.remove(&k);
            }
        }
    }

    fn render_tile(&self, key: &TileKey, scale: f32, settings: &Settings, st: &ThemeStyle) -> Pixmap {
        let mut pm = Pixmap::new(256, 256).expect("tile");
        pm.fill(st.water);
        let z = key.z as f64;
        // Style zoom is the logical zoom: device zoom minus log2(device pixel ratio). Tiles are shown
        // at 0.5–1× (see `draw`), so style for the middle of that range.
        let lz = (z - (scale as f64).log2() - 0.5).max(0.0);
        let lzi = lz.round() as u8;
        let (x0, y0) = (key.x as f64 * 256.0, key.y as f64 * 256.0);
        let margin = 12.0 * scale as f64;
        let a = unworld(x0 - margin, y0 + 256.0 + margin, z);
        let b = unworld(x0 + 256.0 + margin, y0 - margin, z);
        let env = AABB::from_corners([a[0] as f32, a[1] as f32], [b[0] as f32, b[1] as f32]);
        let mut hits: Vec<&Feature> = self
            .index
            .locate_in_envelope_intersecting(&env)
            .map(|it| &self.features[it.idx as usize])
            .filter(|f| f.kind != Kind::Place && f.minz <= lzi && lzi <= f.maxz && settings.shows(f.kind))
            .collect();
        hits.sort_by_key(|f| f.kind.draw_order());
        let to_px = |p: [f32; 2]| -> (f32, f32) {
            let (x, y) = world([p[0] as f64, p[1] as f64], z);
            ((x - x0) as f32, (y - y0) as f32)
        };
        style::paint_tile(&mut pm, &hits, lz, scale * 1.3, st, to_px);
        pm
    }

    /// Place labels for the screen overlay, highest priority first, with simple collision avoidance.
    /// Returns (logical screen x, y, text, rank).
    pub fn labels(&self, vp: &Viewport, settings: &Settings, char_w: f32, line_h: f32) -> Vec<(f32, f32, String, u8)> {
        if !settings.labels || settings.theme == Theme::Off || self.is_empty() {
            return Vec::new();
        }
        let b = vp.bounds();
        let env = AABB::from_corners([b[0] as f32, b[1] as f32], [b[2] as f32, b[3] as f32]);
        let max_rank = (vp.zoom * 1.25 - 3.0).clamp(0.0, 10.0) as u8;
        let mut cand: Vec<&Feature> = self.index.locate_in_envelope_intersecting(&env).map(|it| &self.features[it.idx as usize]).filter(|f| f.kind == Kind::Place && f.rank <= max_rank && f.name.is_some()).collect();
        cand.sort_by_key(|f| f.rank);
        let mut placed: Vec<[f32; 4]> = Vec::new();
        let mut out = Vec::new();
        for f in cand.into_iter().take(400) {
            let p = f.parts[0][0];
            let (x, y) = vp.to_screen([p[0] as f64, p[1] as f64]);
            let name = f.name.as_deref().unwrap_or_default();
            let w = name.chars().count() as f32 * char_w;
            let r = [x as f32 - w / 2.0 - 4.0, y as f32 - line_h - 6.0, x as f32 + w / 2.0 + 4.0, y as f32 + 4.0];
            if placed.iter().any(|q| r[0] < q[2] && r[2] > q[0] && r[1] < q[3] && r[3] > q[1]) {
                continue;
            }
            placed.push(r);
            out.push((x as f32, y as f32, name.to_string(), f.rank));
        }
        out
    }
}

fn settings_key(s: &Settings) -> u32 {
    (s.theme as u32) << 4 | (s.counties as u32) | (s.rails as u32) << 1 | (s.streets as u32) << 2
}

fn decode(b: &[u8]) -> Option<Vec<Vec<[f32; 2]>>> {
    let u32_at = |o: usize| b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]));
    let f32_at = |o: usize| b.get(o..o + 4).map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]]));
    let nparts = u32_at(0)? as usize;
    let mut o = 4;
    let mut parts = Vec::with_capacity(nparts.min(4096));
    for _ in 0..nparts {
        let n = u32_at(o)? as usize;
        o += 4;
        if b.len() < o + n * 8 {
            return None;
        }
        let mut part = Vec::with_capacity(n);
        for i in 0..n {
            part.push([f32_at(o + i * 8)?, f32_at(o + i * 8 + 4)?]);
        }
        o += n * 8;
        parts.push(part);
    }
    Some(parts)
}

// Web Mercator in 256 px tile space, matching `viewport.rs`.
fn world(c: [f64; 2], zoom: f64) -> (f64, f64) {
    let s = 256.0 * 2f64.powf(zoom);
    let lat = c[1].clamp(-85.0511, 85.0511).to_radians();
    ((c[0] + 180.0) / 360.0 * s, (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * s)
}

fn unworld(x: f64, y: f64, zoom: f64) -> [f64; 2] {
    let s = 256.0 * 2f64.powf(zoom);
    let n = std::f64::consts::PI - 2.0 * std::f64::consts::PI * y / s;
    [x / s * 360.0 - 180.0, (0.5 * (n.exp() - (-n).exp())).atan().to_degrees()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_roundtrip_and_truncation() {
        let mut b = Vec::new();
        b.extend(1u32.to_le_bytes());
        b.extend(2u32.to_le_bytes());
        for v in [-97.0f32, 32.0, -96.0, 33.0] {
            b.extend(v.to_le_bytes());
        }
        assert_eq!(decode(&b).unwrap(), vec![vec![[-97.0, 32.0], [-96.0, 33.0]]]);
        assert!(decode(&b[..b.len() - 1]).is_none());
    }

    #[test]
    fn draws_tiles_from_a_tiny_basemap() {
        let mut bm = Basemap::empty();
        bm.features.push(Feature { kind: Kind::Interstate, minz: 0, maxz: 22, rank: 0, name: None, parts: vec![vec![[-97.5, 32.0], [-96.0, 33.5]]] });
        bm.features.push(Feature { kind: Kind::Land, minz: 0, maxz: 22, rank: 0, name: None, parts: vec![vec![[-99.0, 31.0], [-94.0, 31.0], [-94.0, 34.0], [-99.0, 34.0], [-99.0, 31.0]]] });
        bm.build_index();
        let vp = Viewport { center: [-96.8, 32.8], zoom: 8.4, width: 300.0, height: 200.0 };
        let mut pm = Pixmap::new(300, 200).unwrap();
        let s = Settings::default();
        bm.draw(&mut pm, &vp, 1.0, &s);
        let st = s.theme.style();
        // Center is on land, not water.
        let px = pm.pixel(150, 100).unwrap();
        assert_ne!((px.red(), px.green(), px.blue()), (st.water.to_color_u8().red(), st.water.to_color_u8().green(), st.water.to_color_u8().blue()));
        // Second draw hits the cache.
        let n = bm.cache.lock().unwrap().tiles.len();
        bm.draw(&mut pm, &vp, 1.0, &s);
        assert_eq!(bm.cache.lock().unwrap().tiles.len(), n);
    }
}
