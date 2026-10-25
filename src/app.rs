//! Application state and the per-frame update. UI drawing lives in `ui/`.

use crate::basemap::{self, Basemap};
use crate::export::pdf::{LegendEntry, PdfLayout};
use crate::geom::{self, CleanupOptions, CleanupReport, Metrics};
use crate::model::{Coord, Geometry, ImportReport, Layer, Project, RouteClass, Style};
use crate::tasks::{TaskResult, Tasks};
use crate::ui::components::NoticeKind;
use crate::viewport::Viewport;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Pan,
    DrawClip,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InspectorTab {
    Clean,
    Market,
    Style,
    Export,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Slide,
    Letter,
}

pub struct ClassSpec {
    pub id: RouteClass,
    pub label: &'static str,
    pub color: &'static str,
    pub width: f32,
}

pub const CLASSES: [ClassSpec; 6] = [
    ClassSpec { id: RouteClass::LongHaul, label: "Long haul", color: "#d62828", width: 3.0 },
    ClassSpec { id: RouteClass::Metro, label: "Metro", color: "#1d4ed8", width: 2.0 },
    ClassSpec { id: RouteClass::Lateral, label: "Lateral", color: "#059669", width: 1.5 },
    ClassSpec { id: RouteClass::Planned, label: "Planned", color: "#9333ea", width: 2.0 },
    ClassSpec { id: RouteClass::Footprint, label: "Footprint", color: "#f59e0b", width: 1.5 },
    ClassSpec { id: RouteClass::Unclassified, label: "Other", color: "#6b7280", width: 1.5 },
];

pub fn class_spec(c: RouteClass) -> &'static ClassSpec {
    CLASSES.iter().find(|s| s.id == c).unwrap_or(&CLASSES[5])
}

pub struct Notice {
    pub kind: NoticeKind,
    pub text: String,
    pub at: Instant,
}

pub struct ExportSettings {
    pub title: String,
    pub subtitle: String,
    pub source: String,
    pub page: Page,
    pub scale: f32,
}

pub struct FiberMapApp {
    pub project: Project,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub active_layer: Option<u64>,
    pub selected: Option<(u64, u64)>,
    pub viewport: Viewport,
    pub map_dirty: bool,
    pub tool: Tool,
    pub draw_ring: Vec<Coord>,
    pub tab: InspectorTab,
    pub notice: Option<Notice>,
    pub tasks: Tasks,
    pub cleanup: CleanupOptions,
    pub last_cleanup: Option<CleanupReport>,
    pub last_import: Vec<(String, ImportReport)>,
    pub export: ExportSettings,
    pub footprint_concavity: f64,
    pub footprint_color: String,
    pub rule_text: String,
    pub rule_class: RouteClass,
    pub rename_text: String,
    pub metrics: HashMap<u64, Metrics>,
    pub cursor: Option<Coord>,
    pub confirm: Option<Confirm>,
    pub renaming_layer: Option<(u64, String)>,
    pub basemap: Arc<Basemap>,
    pub basemap_settings: basemap::Settings,
    /// Set while basemap packs load on a worker thread.
    pub basemap_loading: Option<Receiver<Basemap>>,
    /// Immutable copy of the layers for the render thread, rebuilt when `scene_stale`.
    pub scene: Arc<crate::render::Scene>,
    pub scene_stale: bool,
    pub undo: Vec<(String, Project)>,
    pub redo: Vec<(String, Project)>,
    pub folders_open: bool,
}

pub const UNDO_DEPTH: usize = 30;

pub enum Confirm {
    RemoveLayer(u64),
    NewProject,
    OpenProject,
    DeleteSameName(u64, String, usize),
    DeleteFolder(u64, String),
}

impl Default for FiberMapApp {
    fn default() -> Self {
        FiberMapApp {
            project: Project::default(),
            path: None,
            dirty: false,
            active_layer: None,
            selected: None,
            viewport: Viewport::default(),
            map_dirty: true,
            tool: Tool::Pan,
            draw_ring: Vec::new(),
            tab: InspectorTab::Clean,
            notice: None,
            tasks: Tasks::default(),
            cleanup: CleanupOptions::default(),
            last_cleanup: None,
            last_import: Vec::new(),
            export: ExportSettings {
                title: String::new(),
                subtitle: String::new(),
                source: "Source: company KMZ files. Prepared with FiberMap.".into(),
                page: Page::Slide,
                scale: 3.0,
            },
            footprint_concavity: 2.0,
            footprint_color: "#f59e0b".into(),
            rule_text: String::new(),
            rule_class: RouteClass::Metro,
            rename_text: String::new(),
            metrics: HashMap::new(),
            cursor: None,
            confirm: None,
            renaming_layer: None,
            basemap: Arc::new(Basemap::empty()),
            basemap_settings: basemap::Settings::default(),
            basemap_loading: None,
            scene: crate::render::Scene::new(Vec::new()),
            scene_stale: true,
            undo: Vec::new(),
            redo: Vec::new(),
            folders_open: true,
        }
    }
}

impl FiberMapApp {
    /// Load basemap packs in the background; the map shows a flat background until they arrive.
    pub fn start_basemap_load(&mut self, ctx: &egui::Context) {
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Basemap::discover());
            ctx.request_repaint();
        });
        self.basemap_loading = Some(rx);
    }

    pub fn basemap_render(&self) -> Option<(Arc<Basemap>, basemap::Settings)> {
        Some((self.basemap.clone(), self.basemap_settings))
    }

    pub fn notify(&mut self, kind: NoticeKind, text: impl Into<String>) {
        self.notice = Some(Notice { kind, text: text.into(), at: Instant::now() });
    }

    /// Snapshot the project so the next edit can be undone. Call before every destructive action.
    pub fn checkpoint(&mut self, label: impl Into<String>) {
        self.undo.push((label.into(), self.project.clone()));
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self) {
        if let Some((label, p)) = self.undo.pop() {
            self.redo.push((label.clone(), std::mem::replace(&mut self.project, p)));
            self.changed();
            self.notify(NoticeKind::Ok, format!("Undid: {label}"));
        }
    }

    pub fn redo(&mut self) {
        if let Some((label, p)) = self.redo.pop() {
            self.undo.push((label.clone(), std::mem::replace(&mut self.project, p)));
            self.changed();
            self.notify(NoticeKind::Ok, format!("Redid: {label}"));
        }
    }

    /// Visibility or style changed but geometry did not: re-render without recomputing metrics.
    pub fn view_changed(&mut self) {
        self.dirty = true;
        self.map_dirty = true;
        self.scene_stale = true;
    }

    /// Rebuild the render snapshot if needed (cheap: one clone of the layers).
    pub fn refresh_scene(&mut self) {
        if self.scene_stale {
            self.scene = crate::render::Scene::new(self.project.layers.clone());
            self.scene_stale = false;
        }
    }

    /// Call after any edit to features: refreshes metrics and the map.
    pub fn changed(&mut self) {
        self.dirty = true;
        self.map_dirty = true;
        self.scene_stale = true;
        self.metrics.clear();
        for l in &self.project.layers {
            self.metrics.insert(l.id, geom::metrics(&l.features));
        }
        if let Some(a) = self.active_layer {
            if self.project.layer(a).is_none() {
                self.active_layer = self.project.layers.first().map(|l| l.id);
            }
        }
        if let Some((lid, fid)) = self.selected {
            if !self.project.layer(lid).map(|l| l.features.iter().any(|f| f.id == fid)).unwrap_or(false) {
                self.selected = None;
            }
        }
    }

    pub fn metrics_for(&self, layer: u64) -> Option<&Metrics> {
        self.metrics.get(&layer)
    }

    pub fn active(&self) -> Option<&Layer> {
        self.active_layer.and_then(|id| self.project.layer(id))
    }

    pub fn layer_bounds(&self, id: u64) -> Option<[f64; 4]> {
        self.project.layer(id).and_then(|l| crate::model_iter::bounds(l.features.iter().map(|f| &f.geometry)))
    }

    pub fn all_bounds(&self) -> Option<[f64; 4]> {
        crate::model_iter::bounds(self.project.layers.iter().flat_map(|l| l.features.iter().map(|f| &f.geometry)))
    }

    pub fn zoom_to(&mut self, b: Option<[f64; 4]>) {
        if let Some(b) = b {
            self.viewport.fit_bounds(b, 48.0);
            self.map_dirty = true;
        }
    }

    pub fn selected_feature(&self) -> Option<&crate::model::Feature> {
        let (lid, fid) = self.selected?;
        self.project.layer(lid)?.features.iter().find(|f| f.id == fid)
    }

    pub fn used_classes(&self) -> Vec<RouteClass> {
        let mut v: Vec<RouteClass> = Vec::new();
        for l in self.project.layers.iter().filter(|l| l.visible) {
            for f in &l.features {
                if !v.contains(&f.class) {
                    v.push(f.class);
                }
            }
        }
        v.sort_by_key(|c| CLASSES.iter().position(|s| s.id == *c));
        v
    }

    /// Legend that matches what is drawn. One visible layer: one row per route class, using the
    /// most common stroke color of that class. Several visible layers (competitive maps): one row
    /// per layer in its dominant color.
    pub fn legend(&self) -> Vec<LegendEntry> {
        fn dominant<'a>(fs: impl Iterator<Item = &'a crate::model::Feature>) -> Option<(String, f32, bool)> {
            let mut counts: HashMap<(String, bool), (usize, f32)> = HashMap::new();
            for f in fs {
                let fill = matches!(f.geometry, Geometry::Polygon(_));
                let e = counts.entry((f.style.stroke.clone(), fill)).or_insert((0, f.style.width));
                e.0 += 1;
            }
            counts.into_iter().max_by_key(|(_, (n, _))| *n).map(|((c, fill), (_, w))| (c, w, fill))
        }
        let visible: Vec<&Layer> = self.project.layers.iter().filter(|l| l.visible && !l.features.is_empty()).collect();
        if visible.len() > 1 {
            return visible
                .iter()
                .filter_map(|l| dominant(l.features.iter().filter(|f| f.visible)).map(|(color, width, is_fill)| LegendEntry { label: l.name.clone(), color, width, is_fill }))
                .collect();
        }
        let mut out = Vec::new();
        for c in self.used_classes() {
            if let Some((color, width, is_fill)) = dominant(visible.iter().flat_map(|l| l.features.iter()).filter(|f| f.visible && f.class == c)) {
                out.push(LegendEntry { label: class_spec(c).label.into(), color, width, is_fill: is_fill || c == RouteClass::Footprint });
            }
        }
        out
    }

    /// Folders inside a layer with feature counts, in first-seen order.
    pub fn folders(&self, layer_id: u64) -> Vec<(String, usize, usize, bool)> {
        let Some(l) = self.project.layer(layer_id) else { return Vec::new() };
        let mut order: Vec<String> = Vec::new();
        let mut info: HashMap<String, (usize, usize, bool)> = HashMap::new(); // (count, visible count, any_line)
        for f in &l.features {
            if !info.contains_key(&f.folder) {
                order.push(f.folder.clone());
            }
            let e = info.entry(f.folder.clone()).or_default();
            e.0 += 1;
            if f.visible {
                e.1 += 1;
            }
        }
        order.into_iter().map(|k| { let (n, v, _) = info[&k]; (k, n, v, v > 0) }).collect()
    }

    pub fn folder_set_visible(&mut self, layer_id: u64, folder: &str, visible: bool) {
        if let Some(l) = self.project.layer_mut(layer_id) {
            for f in l.features.iter_mut().filter(|f| f.folder == folder) {
                f.visible = visible;
            }
        }
        self.view_changed();
    }

    pub fn folder_set_class(&mut self, layer_id: u64, folder: &str, class: RouteClass) {
        self.checkpoint(format!("set folder '{folder}' to {}", class_spec(class).label));
        let mut n = 0;
        if let Some(l) = self.project.layer_mut(layer_id) {
            for f in l.features.iter_mut().filter(|f| f.folder == folder) {
                f.class = class;
                n += 1;
            }
        }
        self.project.log(format!("folder '{folder}' → {} ({n} features)", class.as_str()));
        self.changed();
    }

    pub fn folder_delete(&mut self, layer_id: u64, folder: &str) {
        self.checkpoint(format!("delete folder '{folder}'"));
        let mut n = 0;
        if let Some(l) = self.project.layer_mut(layer_id) {
            let before = l.features.len();
            l.features.retain(|f| f.folder != folder);
            n = before - l.features.len();
        }
        self.project.log(format!("deleted folder '{folder}' ({n} features)"));
        self.changed();
        self.notify(NoticeKind::Ok, format!("Deleted {n} features"));
    }

    pub fn pdf_layout(&self) -> PdfLayout {
        PdfLayout {
            title: if self.export.title.trim().is_empty() { "Fiber network".into() } else { self.export.title.clone() },
            subtitle: self.export.subtitle.clone(),
            source_note: self.export.source.clone(),
            page: match self.export.page {
                Page::Slide => "slide".into(),
                Page::Letter => "letter".into(),
            },
            legend: self.legend(),
            meters_per_pixel: 0.0,
            png_width_px: 0,
            png_height_px: 0,
        }
    }

    pub fn visible_layers(&self) -> Vec<Layer> {
        self.project.layers.iter().filter(|l| l.visible).cloned().collect()
    }

    // ---- actions --------------------------------------------------------

    pub fn import(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        let paths: Vec<PathBuf> = paths.into_iter().filter(|p| p.extension().map(|e| matches!(e.to_string_lossy().to_ascii_lowercase().as_str(), "kml" | "kmz")).unwrap_or(false)).collect();
        if paths.is_empty() {
            self.notify(NoticeKind::Warn, "Only .kmz and .kml files can be imported");
            return;
        }
        self.tasks.import(ctx.clone(), paths);
    }

    pub fn run_cleanup(&mut self, ctx: &egui::Context) {
        let Some(id) = self.active_layer else { return };
        if self.tasks.busy.is_some() {
            return;
        }
        let Some(features) = self.project.layer(id).map(|l| l.features.clone()) else { return };
        self.tasks.cleanup(ctx.clone(), id, features, self.cleanup.clone());
    }

    pub fn auto_classify(&mut self) {
        let Some(id) = self.active_layer else { return };
        self.checkpoint("auto-classify");
        let mut n = 0;
        if let Some(l) = self.project.layer_mut(id) {
            for f in l.features.iter_mut() {
                let c = crate::kml::parser::classify(&f.name, &f.folder);
                if c != f.class {
                    f.class = c;
                    n += 1;
                }
            }
        }
        self.project.log(format!("auto-classified {n} features in layer {id}"));
        self.changed();
        self.notify(NoticeKind::Ok, format!("{n} features classified from folder and name keywords"));
    }

    pub fn apply_rule(&mut self) {
        let Some(id) = self.active_layer else { return };
        let needle = self.rule_text.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return;
        }
        let cls = self.rule_class;
        self.checkpoint(format!("rule '{needle}'"));
        let mut n = 0;
        if let Some(l) = self.project.layer_mut(id) {
            for f in l.features.iter_mut() {
                if format!("{} {}", f.folder, f.name).to_ascii_lowercase().contains(&needle) && f.class != cls {
                    f.class = cls;
                    n += 1;
                }
            }
        }
        self.project.log(format!("rule '{needle}' → {} on {n} features", cls.as_str()));
        self.rule_text.clear();
        self.changed();
        self.notify(NoticeKind::Ok, format!("{n} features set to {}", class_spec(cls).label));
    }

    pub fn apply_palette(&mut self) {
        let Some(id) = self.active_layer else { return };
        self.checkpoint("apply palette");
        if let Some(l) = self.project.layer_mut(id) {
            for f in l.features.iter_mut() {
                let s = class_spec(f.class);
                f.style = Style { stroke: s.color.into(), width: s.width, fill: s.color.into(), fill_opacity: if f.class == RouteClass::Footprint { 0.3 } else { 0.25 } };
            }
        }
        self.project.log(format!("applied class palette to layer {id}"));
        self.changed();
        self.notify(NoticeKind::Ok, "Palette applied by class");
    }

    pub fn style_class(&mut self, cls: RouteClass, stroke: Option<String>, width: Option<f32>) {
        let Some(id) = self.active_layer else { return };
        if let Some(l) = self.project.layer_mut(id) {
            for f in l.features.iter_mut().filter(|f| f.class == cls) {
                if let Some(s) = &stroke {
                    f.style.stroke = s.clone();
                    f.style.fill = s.clone();
                }
                if let Some(w) = width {
                    f.style.width = w;
                }
            }
        }
        self.changed();
    }

    pub fn build_footprint(&mut self) {
        let Some(id) = self.active_layer else { return };
        let (src, fp) = match self.project.layer(id) {
            Some(l) => (l.name.clone(), geom::footprint(&l.features, self.footprint_concavity)),
            None => return,
        };
        let Some(geometry) = fp else {
            self.notify(NoticeKind::Err, "Not enough vertices to build a footprint");
            return;
        };
        self.checkpoint("build footprint");
        let lid = self.project.alloc_id();
        let fid = self.project.alloc_id();
        let color = self.footprint_color.clone();
        self.project.layers.push(Layer {
            id: lid,
            name: format!("{src} footprint"),
            source: src.clone(),
            visible: true,
            features: vec![crate::model::Feature {
                id: fid,
                name: format!("{src} footprint"),
                folder: String::new(),
                class: RouteClass::Footprint,
                geometry,
                style: Style { stroke: color.clone(), width: 1.5, fill: color, fill_opacity: 0.3 },
                visible: true,
            }],
        });
        // Keep footprints under route layers.
        let n = self.project.layers.len();
        self.project.layers.swap(0, n - 1);
        self.project.log(format!("footprint built from '{src}'"));
        self.changed();
        self.notify(NoticeKind::Ok, "Footprint layer added");
    }

    pub fn finish_clip(&mut self) {
        let ring: Vec<Coord> = std::mem::take(&mut self.draw_ring);
        self.tool = Tool::Pan;
        if ring.len() < 3 {
            self.map_dirty = true;
            return;
        }
        let Some(id) = self.active_layer else { return };
        self.checkpoint("clip to market");
        let mut closed = ring.clone();
        closed.push(ring[0]);
        let removed = self.project.layer_mut(id).map(|l| geom::clip_to_polygon(&mut l.features, &[closed])).unwrap_or(0);
        self.project.log(format!("clipped layer {id}: {removed} features removed"));
        self.changed();
        self.notify(NoticeKind::Ok, format!("Clipped to market: {removed} features removed"));
    }

    pub fn delete_selected(&mut self) {
        let Some((lid, fid)) = self.selected else { return };
        self.checkpoint("delete feature");
        if let Some(l) = self.project.layer_mut(lid) {
            l.features.retain(|f| f.id != fid);
        }
        self.project.log(format!("deleted feature {fid}"));
        self.selected = None;
        self.changed();
    }

    pub fn delete_same_name(&mut self, lid: u64, name: &str) {
        self.checkpoint(format!("delete '{name}'"));
        let mut n = 0;
        if let Some(l) = self.project.layer_mut(lid) {
            let before = l.features.len();
            l.features.retain(|f| f.name != name);
            n = before - l.features.len();
        }
        self.project.log(format!("deleted {n} features named '{name}'"));
        self.selected = None;
        self.changed();
        self.notify(NoticeKind::Ok, format!("Deleted {n} features"));
    }

    pub fn set_selected_class(&mut self, cls: RouteClass) {
        let Some((lid, fid)) = self.selected else { return };
        self.checkpoint("change class");
        if let Some(f) = self.project.layer_mut(lid).and_then(|l| l.features.iter_mut().find(|f| f.id == fid)) {
            f.class = cls;
        }
        self.changed();
    }

    pub fn rename_selected(&mut self) {
        let Some((lid, fid)) = self.selected else { return };
        let name = self.rename_text.trim().to_string();
        if name.is_empty() {
            return;
        }
        self.checkpoint("rename feature");
        if let Some(f) = self.project.layer_mut(lid).and_then(|l| l.features.iter_mut().find(|f| f.id == fid)) {
            f.name = name;
        }
        self.rename_text.clear();
        self.changed();
    }

    pub fn remove_layer(&mut self, id: u64) {
        let name = self.project.layer(id).map(|l| l.name.clone()).unwrap_or_default();
        self.checkpoint(format!("remove layer '{name}'"));
        self.project.layers.retain(|l| l.id != id);
        self.project.log(format!("removed layer {id}"));
        self.changed();
    }

    pub fn new_project(&mut self) {
        self.project = Project::default();
        self.project.log("project created");
        self.path = None;
        self.active_layer = None;
        self.selected = None;
        self.last_cleanup = None;
        self.last_import.clear();
        self.undo.clear();
        self.redo.clear();
        self.export.title = self.project.name.clone();
        self.changed();
        self.dirty = false;
    }

    /// Click on the map: select the nearest feature (lines and points win over polygons).
    pub fn pick(&mut self, sx: f64, sy: f64) {
        let mut best: Option<(f64, u64, u64, bool)> = None;
        for l in self.project.layers.iter().filter(|l| l.visible) {
            for f in l.features.iter().filter(|f| f.visible) {
                if let Some(d) = crate::render::hit_distance(&self.viewport, &f.geometry, sx, sy, 7.0) {
                    let poly = matches!(f.geometry, Geometry::Polygon(_));
                    let better = match best {
                        None => true,
                        Some((bd, _, _, bpoly)) => (bpoly && !poly) || (bpoly == poly && d < bd),
                    };
                    if better {
                        best = Some((d, l.id, f.id, poly));
                    }
                }
            }
        }
        self.selected = best.map(|(_, l, f, _)| (l, f));
        if let Some((l, _)) = self.selected {
            self.active_layer = Some(l);
        }
        self.map_dirty = true;
    }

    // ---- task results ---------------------------------------------------

    pub fn handle_results(&mut self) {
        if let Some(b) = self.basemap_loading.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.basemap = Arc::new(b);
            self.basemap_loading = None;
            self.map_dirty = true;
        }
        for r in self.tasks.poll() {
            match r {
                TaskResult::Imported(results) => {
                    let mut total = 0;
                    let mut links = 0;
                    let mut hrefs = 0;
                    let mut errors = Vec::new();
                    let mut new_ids = Vec::new();
                    self.last_import.clear();
                    if results.iter().any(|r| r.is_ok()) {
                        self.checkpoint("import");
                    }
                    for res in results {
                        match res {
                            Ok((name, mut features, report)) => {
                                let lid = self.project.alloc_id();
                                for f in features.iter_mut() {
                                    f.id = self.project.alloc_id();
                                }
                                total += features.len();
                                links += report.network_links_ignored.len();
                                hrefs += report.remote_hrefs_ignored.len();
                                let stem = name.rsplit_once('.').map(|(s, _)| s.to_string()).unwrap_or_else(|| name.clone());
                                self.project.log(format!("imported {name} ({} features, {} dropped)", features.len(), report.dropped));
                                self.project.layers.push(Layer { id: lid, name: stem, source: name.clone(), visible: true, features });
                                self.last_import.push((name, report));
                                new_ids.push(lid);
                            }
                            Err(e) => errors.push(e.to_string()),
                        }
                    }
                    if let Some(&last) = new_ids.last() {
                        self.active_layer = Some(last);
                        self.changed();
                        let b = crate::model_iter::bounds(self.project.layers.iter().filter(|l| new_ids.contains(&l.id)).flat_map(|l| l.features.iter().map(|f| &f.geometry)));
                        self.zoom_to(b);
                    }
                    if !errors.is_empty() {
                        self.notify(NoticeKind::Err, format!("Import failed: {}", errors.join("; ")));
                    } else if links + hrefs > 0 {
                        let mut parts = Vec::new();
                        if links > 0 {
                            parts.push(format!("{links} network link{}", if links == 1 { "" } else { "s" }));
                        }
                        if hrefs > 0 {
                            parts.push(format!("{hrefs} remote reference{}", if hrefs == 1 { "" } else { "s" }));
                        }
                        self.notify(NoticeKind::Ok, format!("Imported {total} features · {} blocked", parts.join(" and ")));
                    } else {
                        self.notify(NoticeKind::Ok, format!("Imported {total} features"));
                    }
                }
                TaskResult::Saved(Ok(path)) => {
                    let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    self.path = Some(path);
                    self.dirty = false;
                    self.notify(NoticeKind::Ok, format!("Saved {name}"));
                }
                TaskResult::Saved(Err(e)) => self.notify(NoticeKind::Err, format!("Save failed: {e}")),
                TaskResult::Opened(Ok((project, path))) => {
                    self.project = project;
                    self.path = Some(path);
                    self.active_layer = self.project.layers.first().map(|l| l.id);
                    self.selected = None;
                    self.last_cleanup = None;
                    self.last_import.clear();
                    self.undo.clear();
                    self.redo.clear();
                    self.export.title = self.project.name.clone();
                    self.changed();
                    self.dirty = false;
                    self.zoom_to(self.all_bounds());
                    self.notify(NoticeKind::Ok, "Project opened");
                }
                TaskResult::Opened(Err(e)) => self.notify(NoticeKind::Err, format!("Open failed: {e}")),
                TaskResult::Exported(Ok((kind, path))) => {
                    let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    self.notify(NoticeKind::Ok, format!("{kind} exported: {name}"));
                }
                TaskResult::Exported(Err(e)) => self.notify(NoticeKind::Err, format!("Export failed: {e}")),
                TaskResult::Cleaned { layer_id, features, report } => {
                    if self.project.layer(layer_id).is_some() {
                        self.checkpoint("cleanup");
                        let l = self.project.layer_mut(layer_id).unwrap();
                        l.features = features;
                        let name = l.name.clone();
                        self.project.log(format!("cleanup '{name}': {} → {} features, {} merged, {} duplicates removed", report.before, report.after, report.merged_segments, report.removed_duplicates));
                        self.notify(NoticeKind::Ok, format!("Cleanup done: {} features (was {})", report.after, report.before));
                        self.last_cleanup = Some(report);
                        self.changed();
                    }
                }
            }
        }
    }
}
