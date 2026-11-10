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

/// Split a KML folder path ("Doc/Metro Rings/DFW") into folder names. Paths are joined with "/",
/// so a "/" with a space on both sides ("BACKBONE / Long Haul") is part of a name, not a separator.
pub fn folder_segments(path: &str) -> Vec<&str> {
    let b = path.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    for (i, &c) in b.iter().enumerate() {
        let spaced = i > 0 && i + 1 < b.len() && b[i - 1] == b' ' && b[i + 1] == b' ';
        if c == b'/' && !spaced {
            out.push(&path[start..i]);
            start = i + 1;
        }
    }
    out.push(&path[start..]);
    out.into_iter().filter(|s| !s.trim().is_empty()).collect()
}

/// Shortest readable name for each folder path: the last folder name, plus as many parent names
/// as it takes to tell apart paths that end the same ("Metro Rings › DFW" vs "Copy of Metro Rings › DFW").
pub fn short_folder_names(paths: &[String]) -> Vec<String> {
    let segs: Vec<Vec<&str>> = paths.iter().map(|p| folder_segments(p)).collect();
    let mut depth = vec![1usize; paths.len()];
    let name = |i: usize, d: usize| -> String {
        let s = &segs[i];
        if s.is_empty() {
            return String::new();
        }
        s[s.len().saturating_sub(d)..].join(" › ")
    };
    loop {
        let names: Vec<String> = (0..paths.len()).map(|i| name(i, depth[i])).collect();
        let mut grew = false;
        for i in 0..paths.len() {
            let clash = (0..paths.len()).any(|j| j != i && names[j] == names[i] && paths[j] != paths[i]);
            if clash && depth[i] < segs[i].len() {
                depth[i] += 1;
                grew = true;
            }
        }
        if !grew {
            return names;
        }
    }
}

/// True when a feature's folder path is `folder` itself or lies beneath it.
pub fn folder_matches(feature_folder: &str, folder: &str) -> bool {
    feature_folder == folder || (!folder.is_empty() && feature_folder.len() > folder.len() && feature_folder.starts_with(folder) && feature_folder.as_bytes()[folder.len()] == b'/')
}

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
    /// Folder counts per layer for the layers panel, rebuilt lazily after `changed` / `view_changed`
    /// so a frame never walks every feature of a big layer.
    folder_cache: HashMap<u64, Vec<FolderInfo>>,
    pub cursor: Option<Coord>,
    pub confirm: Option<Confirm>,
    pub renaming_layer: Option<(u64, String)>,
    /// New file name (without extension) while the "Rename file" dialog is open.
    pub renaming_file: Option<String>,
    pub basemap: Arc<Basemap>,
    pub basemap_settings: basemap::Settings,
    /// Set while basemap packs load on a worker thread.
    pub basemap_loading: Option<Receiver<(Basemap, usize)>>,
    basemap_job: Option<u64>,
    /// Immutable copy of the layers for the render thread, rebuilt when `scene_stale`.
    pub scene: Arc<crate::render::Scene>,
    pub scene_stale: bool,
    /// Footer totals for the current folder or feature selection, keyed by what is selected.
    pub selection_metrics: Option<SelectionSummary>,
    pub undo: Vec<Step>,
    pub redo: Vec<Step>,
    pub folders_open: bool,
    /// A whole KML folder selected in the layers panel: (layer, folder path).
    pub selected_folder: Option<(u64, String)>,
    pub expanded_folders: std::collections::HashSet<(u64, String)>,
    pub legend_hidden: bool,
    /// When the view last moved; renders are cheaper while the user is still panning or zooming.
    pub last_view_change: Instant,
    pub sidebar_collapsed: bool,
    pub inspector_collapsed: bool,
    pub show_scale_bar: bool,
}

pub const UNDO_DEPTH: usize = 30;

/// One KML folder in a layer: (path, feature count, visible count, any visible).
pub type FolderInfo = (String, usize, usize, bool);

/// Folder counts of a layer in first-seen order. Borrows the folder names, so the only
/// allocations are one `String` per distinct folder.
fn folder_counts(l: &Layer) -> Vec<FolderInfo> {
    let mut order: Vec<&str> = Vec::new();
    let mut info: HashMap<&str, (usize, usize)> = HashMap::new(); // (count, visible count)
    for f in &l.features {
        let e = info.entry(&*f.folder).or_insert_with(|| {
            order.push(&*f.folder);
            (0, 0)
        });
        e.0 += 1;
        if f.visible {
            e.1 += 1;
        }
    }
    order.into_iter().map(|k| { let (n, v) = info[k]; (k.to_string(), n, v, v > 0) }).collect()
}

pub struct SelectionSummary {
    key: String,
    pub name: String,
    pub metrics: Metrics,
}

/// One undoable edit: what it was called, when, and the project as it was before it.
pub struct Step {
    pub label: String,
    pub at: Instant,
    pub when: chrono::DateTime<chrono::Local>,
    pub project: Project,
}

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
            folder_cache: HashMap::new(),
            cursor: None,
            confirm: None,
            renaming_layer: None,
            renaming_file: None,
            basemap: Arc::new(Basemap::empty()),
            basemap_settings: basemap::Settings::default(),
            basemap_loading: None,
            basemap_job: None,
            scene: crate::render::Scene::new(Vec::new()),
            scene_stale: true,
            selection_metrics: None,
            undo: Vec::new(),
            redo: Vec::new(),
            folders_open: true,
            selected_folder: None,
            expanded_folders: std::collections::HashSet::new(),
            legend_hidden: false,
            last_view_change: Instant::now(),
            sidebar_collapsed: false,
            inspector_collapsed: false,
            show_scale_bar: true,
        }
    }
}

impl FiberMapApp {
    /// Load basemap packs in the background; the map shows a flat background until they arrive.
    pub fn start_basemap_load(&mut self, ctx: &egui::Context) {
        self.load_basemap_from(ctx, Basemap::search_dirs());
    }

    /// Load packs from these folders on a worker thread (used at startup and by "Load new map…").
    pub fn load_basemap_from(&mut self, ctx: &egui::Context, dirs: Vec<PathBuf>) {
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        if let Some(old) = self.basemap_job.take() {
            self.tasks.activity.finish(old);
        }
        let (job, progress) = self.tasks.activity.start("Loading basemap");
        self.basemap_job = Some(job);
        std::thread::spawn(move || {
            let r = Basemap::discover_in_with(&dirs, &|name, i, n| {
                progress.stage(name);
                progress.set(i as u64, n as u64);
            });
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.basemap_loading = Some(rx);
    }

    pub fn basemap_render(&self) -> Option<(Arc<Basemap>, basemap::Settings)> {
        Some((self.basemap.clone(), self.basemap_settings))
    }

    /// Show a toast and keep it in the Activity log.
    pub fn notify(&mut self, kind: NoticeKind, text: impl Into<String>) {
        let text = text.into();
        self.tasks.activity.log(kind, text.clone());
        self.notice = Some(Notice { kind, text, at: Instant::now() });
    }

    /// Snapshot the project so the next edit can be undone. Call before every destructive action.
    pub fn checkpoint(&mut self, label: impl Into<String>) {
        self.undo.push(Step { label: label.into(), at: Instant::now(), when: chrono::Local::now(), project: self.project.clone() });
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self) {
        if let Some(label) = self.step_back() {
            self.changed();
            self.notify(NoticeKind::Ok, format!("Undid: {label}"));
        }
    }

    pub fn redo(&mut self) {
        if let Some(label) = self.step_forward() {
            self.changed();
            self.notify(NoticeKind::Ok, format!("Redid: {label}"));
        }
    }

    fn step_back(&mut self) -> Option<String> {
        let s = self.undo.pop()?;
        let label = s.label.clone();
        let after = std::mem::replace(&mut self.project, s.project);
        self.redo.push(Step { label: s.label, at: s.at, when: s.when, project: after });
        Some(label)
    }

    fn step_forward(&mut self) -> Option<String> {
        let s = self.redo.pop()?;
        let label = s.label.clone();
        let before = std::mem::replace(&mut self.project, s.project);
        self.undo.push(Step { label: s.label, at: s.at, when: s.when, project: before });
        Some(label)
    }

    /// Jump through history: `-n` undoes n edits, `+n` redoes n, with one refresh at the end.
    pub fn history_jump(&mut self, delta: isize) {
        let mut last = None;
        for _ in 0..delta.unsigned_abs() {
            match if delta < 0 { self.step_back() } else { self.step_forward() } {
                Some(l) => last = Some(l),
                None => break,
            }
        }
        if let Some(label) = last {
            self.changed();
            let n = delta.unsigned_abs();
            let what = if n == 1 { String::new() } else { format!(" ({n} steps)") };
            self.notify(NoticeKind::Ok, if delta < 0 { format!("Undid back to before: {label}{what}") } else { format!("Redid through: {label}{what}") });
        }
    }

    /// Visibility or style changed but geometry did not: re-render without recomputing metrics.
    pub fn view_changed(&mut self) {
        self.folder_cache.clear();
        self.dirty = true;
        self.map_dirty = true;
        self.scene_stale = true;
    }

    /// Kick off a background rebuild of the render snapshot when the data changed. The old scene
    /// keeps rendering until the new one (with its spatial index) is ready.
    pub fn refresh_scene(&mut self, ctx: &egui::Context) {
        if let Some(s) = self.tasks.take_scene() {
            self.scene = s;
            self.map_dirty = true;
        }
        if self.scene_stale {
            self.scene_stale = false;
            self.tasks.build_scene(ctx.clone(), self.project.layers.clone(), self.scene.clone());
        }
    }

    /// True when the scene no longer matches the project (a rebuild is pending).
    pub fn scene_pending(&self) -> bool {
        self.scene_stale || self.tasks.scene_building.is_some()
    }

    /// Call after any edit to features: refreshes metrics and the map.
    pub fn changed(&mut self) {
        self.selection_metrics = None;
        self.folder_cache.clear();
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
        if let Some((lid, folder)) = &self.selected_folder {
            if !self.project.layer(*lid).map(|l| l.features.iter().any(|f| folder_matches(&f.folder, folder))).unwrap_or(false) {
                self.selected_folder = None;
            }
        }
    }

    pub fn select_feature(&mut self, sel: Option<(u64, u64)>) {
        self.selected = sel;
        if sel.is_some() {
            self.selected_folder = None;
        }
        self.map_dirty = true;
    }

    pub fn select_folder(&mut self, sel: Option<(u64, String)>) {
        if sel.is_some() {
            self.selected = None;
        }
        self.selected_folder = sel;
        self.map_dirty = true;
    }

    pub fn folder_bounds(&self, layer_id: u64, folder: &str) -> Option<[f64; 4]> {
        let l = self.project.layer(layer_id)?;
        crate::model_iter::bounds(l.features.iter().filter(|f| folder_matches(&f.folder, folder)).map(|f| &*f.geometry))
    }

    pub fn folder_metrics(&self, layer_id: u64, folder: &str) -> Option<Metrics> {
        let l = self.project.layer(layer_id)?;
        let fs: Vec<crate::model::Feature> = l.features.iter().filter(|f| folder_matches(&f.folder, folder)).cloned().collect();
        Some(geom::metrics(&fs))
    }

    pub fn feature_bounds(&self, layer_id: u64, fid: u64) -> Option<[f64; 4]> {
        let l = self.project.layer(layer_id)?;
        crate::model_iter::bounds(l.features.iter().filter(|f| f.id == fid).map(|f| &*f.geometry))
    }

    /// Name and metrics of the selected feature or folder (a feature wins), cached until the
    /// selection or the data changes. `None` when nothing is selected.
    pub fn selection_summary(&mut self) -> Option<&SelectionSummary> {
        let key = match (&self.selected, &self.selected_folder) {
            (Some((l, f)), _) => format!("f{l}/{f}"),
            (None, Some((l, folder))) => format!("d{l}/{folder}"),
            (None, None) => return None,
        };
        if self.selection_metrics.as_ref().map(|s| &s.key) != Some(&key) {
            let (name, metrics) = if let Some(f) = self.selected_feature() {
                (f.name.to_string(), geom::metrics(std::slice::from_ref(f)))
            } else {
                let (lid, folder) = self.selected_folder.clone()?;
                let name = folder_segments(&folder).last().map(|s| s.to_string()).unwrap_or_default();
                (name, self.folder_metrics(lid, &folder)?)
            };
            self.selection_metrics = Some(SelectionSummary { key, name, metrics });
        }
        self.selection_metrics.as_ref()
    }

    pub fn metrics_for(&self, layer: u64) -> Option<&Metrics> {
        self.metrics.get(&layer)
    }

    pub fn active(&self) -> Option<&Layer> {
        self.active_layer.and_then(|id| self.project.layer(id))
    }

    pub fn layer_bounds(&self, id: u64) -> Option<[f64; 4]> {
        self.project.layer(id).and_then(|l| crate::model_iter::bounds(l.features.iter().map(|f| &*f.geometry)))
    }

    pub fn all_bounds(&self) -> Option<[f64; 4]> {
        crate::model_iter::bounds(self.project.layers.iter().flat_map(|l| l.features.iter().map(|f| &*f.geometry)))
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

    /// Legend that matches what is drawn: one row per distinct drawn style. A row is named after
    /// its route class when that class has a single style on the map; otherwise after what tells
    /// the styles apart (layer or folder), e.g. "Long haul (Intercity)" or, for provider
    /// footprints in one competitive KMZ, the provider folder name.
    pub fn legend(&self) -> Vec<LegendEntry> {
        struct Group {
            color: String,
            is_fill: bool,
            count: usize,
            widths: HashMap<u32, usize>,
            classes: HashMap<RouteClass, usize>,
            layers: Vec<u64>,
            folders: Vec<String>,
        }
        let visible: Vec<&Layer> = self.project.layers.iter().filter(|l| l.visible && !l.features.is_empty()).collect();
        let mut groups: Vec<Group> = Vec::new();
        let mut index: HashMap<(String, bool), usize> = HashMap::new();
        for l in &visible {
            for f in l.features.iter().filter(|f| f.visible) {
                let is_fill = matches!(*f.geometry, Geometry::Polygon(_));
                let color = if is_fill { f.style.fill.clone() } else { f.style.stroke.clone() };
                let i = *index.entry((color.to_ascii_lowercase(), is_fill)).or_insert_with(|| {
                    groups.push(Group { color, is_fill, count: 0, widths: HashMap::new(), classes: HashMap::new(), layers: Vec::new(), folders: Vec::new() });
                    groups.len() - 1
                });
                let g = &mut groups[i];
                g.count += 1;
                *g.widths.entry((f.style.width * 10.0).round() as u32).or_default() += 1;
                *g.classes.entry(f.class).or_default() += 1;
                if !g.layers.contains(&l.id) {
                    g.layers.push(l.id);
                }
                if !g.folders.iter().any(|x| **x == *f.folder) {
                    g.folders.push(f.folder.to_string());
                }
            }
        }
        let class_of = |g: &Group| g.classes.iter().max_by_key(|(c, n)| (**n, std::cmp::Reverse(CLASSES.iter().position(|s| s.id == **c)))).map(|(c, _)| *c).unwrap_or(RouteClass::Unclassified);
        let all_folders: Vec<String> = {
            let mut v: Vec<String> = groups.iter().flat_map(|g| g.folders.iter().cloned()).collect();
            v.sort();
            v.dedup();
            v
        };
        let short: HashMap<&String, String> = all_folders.iter().zip(short_folder_names(&all_folders)).collect();
        let layer_name = |id: u64| self.project.layer(id).map(|l| l.name.clone()).unwrap_or_default();

        let mut rows: Vec<(usize, usize, LegendEntry)> = Vec::new(); // (class order, -count, entry)
        for g in &groups {
            let c = class_of(g);
            let siblings = groups.iter().filter(|h| class_of(h) == c).count();
            let label = if siblings == 1 {
                class_spec(c).label.to_string()
            } else {
                let by_layer = visible.len() > 1 && g.layers.len() == 1 && groups.iter().filter(|h| class_of(h) == c && h.layers == g.layers).count() == 1;
                let what = if by_layer {
                    layer_name(g.layers[0])
                } else {
                    let names: Vec<&str> = g.folders.iter().map(|f| short.get(f).map(String::as_str).unwrap_or("(no folder)")).collect();
                    match names.len() {
                        1 => names[0].to_string(),
                        2 => format!("{}, {}", names[0], names[1]),
                        n => format!("{}, {} +{}", names[0], names[1], n - 2),
                    }
                };
                // Polygon footprints (provider areas) and unclassified features read best by name alone.
                if matches!(c, RouteClass::Footprint | RouteClass::Unclassified) { what } else { format!("{} ({what})", class_spec(c).label) }
            };
            let width = g.widths.iter().max_by_key(|(_, n)| **n).map(|(w, _)| *w as f32 / 10.0).unwrap_or(1.5);
            let order = CLASSES.iter().position(|s| s.id == c).unwrap_or(CLASSES.len());
            rows.push((order, usize::MAX - g.count, LegendEntry { label, color: g.color.clone(), width, is_fill: g.is_fill }));
        }
        rows.sort_by_key(|r| (r.0, r.1));
        rows.into_iter().map(|r| r.2).collect()
    }

    /// Folders inside a layer with feature counts, in first-seen order. Cached until the next
    /// `changed` or `view_changed`.
    pub fn folders(&mut self, layer_id: u64) -> Vec<FolderInfo> {
        if let Some(cached) = self.folder_cache.get(&layer_id) {
            return cached.clone();
        }
        let list = self.project.layer(layer_id).map(folder_counts).unwrap_or_default();
        self.folder_cache.insert(layer_id, list.clone());
        list
    }

    pub fn folder_set_visible(&mut self, layer_id: u64, folder: &str, visible: bool) {
        if let Some(l) = self.project.layer_mut(layer_id) {
            for f in l.features.iter_mut().filter(|f| folder_matches(&f.folder, folder)) {
                f.visible = visible;
            }
        }
        self.view_changed();
    }

    pub fn folder_set_class(&mut self, layer_id: u64, folder: &str, class: RouteClass) {
        self.checkpoint(format!("set folder '{folder}' to {}", class_spec(class).label));
        let mut n = 0;
        if let Some(l) = self.project.layer_mut(layer_id) {
            for f in l.features.iter_mut().filter(|f| folder_matches(&f.folder, folder)) {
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
            l.features.retain(|f| !folder_matches(&f.folder, folder));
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
                f.style = Style { stroke: s.color.into(), width: s.width, fill: s.color.into(), fill_opacity: if f.class == RouteClass::Footprint { 0.3 } else { 0.25 } }.into();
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
                if stroke.is_none() && width.is_none() {
                    continue;
                }
                let st = f.style_mut();
                if let Some(s) = &stroke {
                    st.stroke = s.clone();
                    st.fill = s.clone();
                }
                if let Some(w) = width {
                    st.width = w;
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
                name: format!("{src} footprint").into(),
                folder: "".into(),
                class: RouteClass::Footprint,
                geometry: geometry.into(),
                style: Style { stroke: color.clone(), width: 1.5, fill: color, fill_opacity: 0.3 }.into(),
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
            l.features.retain(|f| &*f.name != name);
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
            f.name = name.into();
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

    /// Rename the saved project file in place, keeping its folder and extension.
    pub fn rename_project_file(&mut self, stem: &str) {
        let Some(old) = self.path.clone() else { return };
        let stem = stem.trim();
        if stem.is_empty() || stem.contains(['/', '\\', ':']) {
            self.notify(NoticeKind::Warn, "Use a file name without slashes or colons");
            return;
        }
        let new = old.with_file_name(format!("{stem}.gpkg"));
        if new == old {
            return;
        }
        if new.exists() {
            self.notify(NoticeKind::Err, format!("{stem}.gpkg already exists"));
            return;
        }
        match std::fs::rename(&old, &new) {
            Ok(()) => {
                self.path = Some(new);
                self.notify(NoticeKind::Ok, format!("Renamed to {stem}.gpkg"));
            }
            Err(e) => self.notify(NoticeKind::Err, format!("Rename failed: {e}")),
        }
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
        // Only features whose bounds come within 8 px of the click are tested.
        let a = self.viewport.from_screen(sx - 8.0, sy + 8.0);
        let b = self.viewport.from_screen(sx + 8.0, sy - 8.0);
        let near = [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])];
        let use_index = !self.scene_pending();
        let candidates: Vec<(usize, usize)> = if use_index { self.scene.query(near) } else { Vec::new() };
        let layers = &self.project.layers;
        let iter: Box<dyn Iterator<Item = (&Layer, &crate::model::Feature)>> = if use_index {
            Box::new(candidates.into_iter().filter_map(move |(li, fi)| layers.get(li).and_then(|l| l.features.get(fi).map(|f| (l, f)))))
        } else {
            Box::new(layers.iter().flat_map(|l| l.features.iter().map(move |f| (l, f))))
        };
        for (l, f) in iter {
            if l.visible && f.visible {
                if let Some(d) = crate::render::hit_distance(&self.viewport, &f.geometry, sx, sy, 7.0) {
                    let poly = matches!(*f.geometry, Geometry::Polygon(_));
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
        let sel = best.map(|(_, l, f, _)| (l, f));
        if let Some((l, _)) = sel {
            self.active_layer = Some(l);
        }
        // Clicking empty map keeps a folder selection; clicking a feature replaces it.
        if sel.is_some() {
            self.select_feature(sel);
        } else {
            self.selected = None;
            self.map_dirty = true;
        }
    }

    // ---- task results ---------------------------------------------------

    pub fn handle_results(&mut self) {
        if let Some((b, packs)) = self.basemap_loading.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.basemap = Arc::new(b);
            self.basemap_loading = None;
            self.map_dirty = true;
            self.tasks.activity.took = self.basemap_job.take().and_then(|j| self.tasks.activity.finish(j));
            if packs == 0 {
                self.tasks.activity.log(NoticeKind::Warn, "No basemap packs found");
            } else {
                self.tasks.activity.log(NoticeKind::Ok, format!("Basemap ready ({packs} pack{})", if packs == 1 { "" } else { "s" }));
            }
        }
        for (r, took) in self.tasks.poll() {
            self.tasks.activity.took = Some(took);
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
                        let b = crate::model_iter::bounds(self.project.layers.iter().filter(|l| new_ids.contains(&l.id)).flat_map(|l| l.features.iter().map(|f| &*f.geometry)));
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
                        self.notify(NoticeKind::Ok, format!("Imported {total} features, {} blocked", parts.join(" and ")));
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
            self.tasks.activity.took = None;
        }
    }
}
