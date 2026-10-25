//! Long-running work runs on worker threads so the UI never freezes. Results come back over a channel.

use crate::basemap::{self, Basemap};
use crate::error::Result;
use crate::export::pdf::PdfLayout;
use crate::model::{ImportReport, Layer, Project};
use crate::render::RenderOptions;
use crate::viewport::Viewport;
use crate::activity::{Activity, Progress};
use crate::{export, kml, render, store};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

pub enum TaskResult {
    Imported(Vec<Result<(String, Vec<crate::model::Feature>, ImportReport)>>),
    Saved(Result<PathBuf>),
    Opened(Result<(Project, PathBuf)>),
    Exported(Result<(String, PathBuf)>),
    Cleaned { layer_id: u64, features: Vec<crate::model::Feature>, report: crate::geom::CleanupReport },
}

/// A finished map render for the UI to upload as a texture.
pub struct Frame {
    pub vp: Viewport,
    pub width: u32,
    pub height: u32,
    /// Converted on the worker so the UI thread only uploads it.
    pub image: egui::ColorImage,
    pub generation: u64,
    /// How long the render took; the map view lowers resolution while panning when this is high.
    pub took: Duration,
}

pub struct Tasks {
    tx: Sender<(u64, TaskResult)>,
    rx: Receiver<(u64, TaskResult)>,
    /// Label of the newest running job (imports, cleanup, saves, exports).
    pub busy: Option<String>,
    /// Running jobs and the recent log, shown in the Activity dock.
    pub activity: Activity,
    /// Jobs started by `spawn`, oldest first. Basemap loading and map drawing are not "busy".
    running: Vec<(u64, String)>,
    frame_tx: Sender<Frame>,
    frame_rx: Receiver<Frame>,
    pub render_in_flight: bool,
    pub render_generation: u64,
    /// Duration and pixel count of the last finished map render.
    pub last_render: Duration,
    pub last_render_px: u64,
    render_job: Option<u64>,
    scene_tx: Sender<(u64, Arc<render::Scene>)>,
    scene_rx: Receiver<(u64, Arc<render::Scene>)>,
    pub scene_building: Option<u64>,
    pub scene_generation: u64,
    scene_job: Option<u64>,
}

impl Default for Tasks {
    fn default() -> Self {
        let (tx, rx) = channel();
        let (frame_tx, frame_rx) = channel();
        let (scene_tx, scene_rx) = channel();
        Tasks {
            tx,
            rx,
            busy: None,
            activity: Activity::default(),
            running: Vec::new(),
            frame_tx,
            frame_rx,
            render_in_flight: false,
            render_generation: 0,
            last_render: Duration::ZERO,
            last_render_px: 0,
            render_job: None,
            scene_tx,
            scene_rx,
            scene_building: None,
            scene_generation: 0,
            scene_job: None,
        }
    }
}

impl Tasks {
    /// Finished results, each with how long its job ran.
    pub fn poll(&mut self) -> Vec<(TaskResult, Duration)> {
        let mut out = Vec::new();
        for (id, r) in self.rx.try_iter().collect::<Vec<_>>() {
            let took = self.activity.finish(id).unwrap_or_default();
            self.running.retain(|(j, _)| *j != id);
            out.push((r, took));
        }
        if !out.is_empty() {
            self.busy = self.running.last().map(|(_, l)| l.clone());
        }
        out
    }

    fn spawn(&mut self, label: &str, ctx: egui::Context, f: impl FnOnce(&Progress) -> TaskResult + Send + 'static) {
        self.busy = Some(label.to_string());
        let (id, progress) = self.activity.start(label, false);
        self.running.push((id, label.to_string()));
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            // A panic in a worker must never take the app down: surface it as an export error.
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&progress)))
                .unwrap_or_else(|_| TaskResult::Exported(Err(crate::error::FmError::Other("internal error while processing the file".into()))));
            let _ = tx.send((id, r));
            ctx.request_repaint();
        });
    }

    /// Build the spatial index for a snapshot of the layers on a worker thread.
    pub fn build_scene(&mut self, ctx: egui::Context, layers: Vec<Layer>, prev: Arc<render::Scene>) {
        self.scene_generation += 1;
        let generation = self.scene_generation;
        self.scene_building = Some(generation);
        // A newer snapshot supersedes one still being indexed.
        if let Some(old) = self.scene_job.take() {
            self.activity.finish(old);
        }
        self.scene_job = Some(self.activity.start("Indexing layers", true).0);
        let tx = self.scene_tx.clone();
        std::thread::spawn(move || {
            let scene = render::Scene::rebuild(layers, Some(&prev));
            let _ = tx.send((generation, scene));
            ctx.request_repaint();
        });
    }

    /// The newest finished scene, if it is still the one we want.
    pub fn take_scene(&mut self) -> Option<Arc<render::Scene>> {
        let mut out = None;
        for (generation, scene) in self.scene_rx.try_iter() {
            if Some(generation) == self.scene_building {
                self.scene_building = None;
                if let Some(j) = self.scene_job.take() {
                    self.activity.finish(j);
                }
                out = Some(scene);
            }
        }
        out
    }

    /// Latest finished frame, if any (older queued frames are dropped).
    pub fn take_frame(&mut self) -> Option<Frame> {
        let mut last = None;
        for f in self.frame_rx.try_iter() {
            last = Some(f);
        }
        if let Some(f) = &last {
            self.render_in_flight = false;
            self.last_render = f.took;
            self.last_render_px = f.width as u64 * f.height as u64;
            if let Some(j) = self.render_job.take() {
                self.activity.finish(j);
            }
        }
        last
    }

    /// Render the scene on a worker thread. Only one render runs at a time; callers re-request when the view changes.
    pub fn render(&mut self, ctx: egui::Context, scene: Arc<render::Scene>, vp: Viewport, width: u32, height: u32, opts: RenderOptions) {
        self.render_in_flight = true;
        self.render_generation += 1;
        if self.render_job.is_none() {
            self.render_job = Some(self.activity.start("Drawing map", true).0);
        }
        let generation = self.render_generation;
        let tx = self.frame_tx.clone();
        std::thread::spawn(move || {
            let t = std::time::Instant::now();
            let pm = render::render_parallel(&scene, &vp, width, height, &opts);
            let (w, h) = (pm.width(), pm.height());
            let image = egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], pm.data());
            let _ = tx.send(Frame { vp, width: w, height: h, image, generation, took: t.elapsed() });
            ctx.request_repaint();
        });
    }

    pub fn cleanup(&mut self, ctx: egui::Context, layer_id: u64, mut features: Vec<crate::model::Feature>, opts: crate::geom::CleanupOptions) {
        self.spawn("Cleaning…", ctx, move |p| {
            let report = crate::geom::cleanup_with(&mut features, &opts, &|stage, frac| {
                p.stage(stage);
                p.set((frac * 1000.0) as u64, 1000);
            });
            TaskResult::Cleaned { layer_id, features, report }
        });
    }

    pub fn import(&mut self, ctx: egui::Context, paths: Vec<PathBuf>) {
        self.spawn("Importing…", ctx, move |progress| {
            let n = paths.len();
            TaskResult::Imported(
                paths
                    .into_iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                        progress.stage(if n > 1 { format!("{name} ({}/{n})", i + 1) } else { name.clone() });
                        progress.part(i, n, 0.0);
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| kml::import_path_with(&p, &|f| progress.part(i, n, f))))
                            .unwrap_or_else(|_| Err(crate::error::FmError::Rejected("the file triggered an internal error and was not imported".into())))
                            .map(|i| (name, i.features, i.report))
                    })
                    .collect(),
            )
        });
    }

    pub fn save(&mut self, ctx: egui::Context, project: Project, path: PathBuf) {
        self.spawn("Saving…", ctx, move |_| TaskResult::Saved(store::save(&project, &path).map(|_| path)));
    }

    pub fn open(&mut self, ctx: egui::Context, path: PathBuf) {
        self.spawn("Opening…", ctx, move |_| TaskResult::Opened(store::load(&path).map(|p| (p, path))));
    }

    pub fn export_kmz(&mut self, ctx: egui::Context, layers: Vec<Layer>, name: String, path: PathBuf) {
        self.spawn("Exporting KMZ…", ctx, move |_| {
            let refs: Vec<&Layer> = layers.iter().collect();
            TaskResult::Exported(export::kml::write_kmz(&refs, &name, &path).map(|_| ("KMZ".into(), path)))
        });
    }

    pub fn export_geojson(&mut self, ctx: egui::Context, layers: Vec<Layer>, path: PathBuf) {
        self.spawn("Exporting GeoJSON…", ctx, move |_| {
            let refs: Vec<&Layer> = layers.iter().collect();
            let v = export::geojson::layers_to_geojson(&refs);
            let r = serde_json::to_vec(&v).map_err(|e| crate::error::FmError::Other(e.to_string())).and_then(|b| std::fs::write(&path, b).map_err(Into::into));
            TaskResult::Exported(r.map(|_| ("GeoJSON".into(), path)))
        });
    }

    pub fn export_svg(&mut self, ctx: egui::Context, layers: Vec<Layer>, w: f64, h: f64, path: PathBuf) {
        self.spawn("Exporting SVG…", ctx, move |_| {
            let refs: Vec<&Layer> = layers.iter().collect();
            TaskResult::Exported(std::fs::write(&path, export::svg::write_svg(&refs, w, h)).map(|_| ("SVG".into(), path)).map_err(Into::into))
        });
    }

    /// Render the current view at `scale`x and write a PNG, or a PDF when `layout` is given.
    #[allow(clippy::too_many_arguments)]
    pub fn export_image(&mut self, ctx: egui::Context, layers: Vec<Layer>, vp: Viewport, scale: f32, basemap: Option<(Arc<Basemap>, basemap::Settings)>, layout: Option<PdfLayout>, path: PathBuf) {
        let label = if layout.is_some() { "Exporting PDF…" } else { "Exporting PNG…" };
        self.spawn(label, ctx, move |p| {
            let steps = if layout.is_some() { 3 } else { 2 };
            let r = (|| -> Result<(String, PathBuf)> {
                p.stage("Drawing map");
                p.set(0, steps);
                let mut v = vp;
                v.width *= scale as f64;
                v.height *= scale as f64;
                v.zoom += (scale as f64).log2();
                let scene = render::Scene::new(layers);
                let opts = RenderOptions { scale, basemap, ..Default::default() };
                let pm = render::render_parallel(&scene, &v, v.width as u32, v.height as u32, &opts);
                p.stage("Encoding PNG");
                p.set(1, steps);
                let png = pm.encode_png().map_err(|e| crate::error::FmError::Other(e.to_string()))?;
                match layout {
                    None => {
                        p.stage("Writing file");
                        std::fs::write(&path, png)?;
                        Ok(("PNG".into(), path))
                    }
                    Some(mut l) => {
                        p.stage("Writing PDF");
                        p.set(2, steps);
                        l.meters_per_pixel = v.meters_per_pixel();
                        l.png_width_px = v.width as u32;
                        l.png_height_px = v.height as u32;
                        export::pdf::write_pdf(&png, &l, &path)?;
                        Ok(("PDF".into(), path))
                    }
                }
            })();
            TaskResult::Exported(r)
        });
    }
}
