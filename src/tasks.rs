//! Long-running work runs on worker threads so the UI never freezes. Results come back over a channel.

use crate::basemap::{self, Basemap};
use crate::error::Result;
use crate::export::pdf::PdfLayout;
use crate::model::{ImportReport, Layer, Project};
use crate::render::RenderOptions;
use crate::viewport::Viewport;
use crate::{export, kml, render, store};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

pub enum TaskResult {
    Imported(Vec<Result<(String, Vec<crate::model::Feature>, ImportReport)>>),
    Saved(Result<PathBuf>),
    Opened(Result<(Project, PathBuf)>),
    Exported(Result<(String, PathBuf)>),
}

pub struct Tasks {
    tx: Sender<TaskResult>,
    rx: Receiver<TaskResult>,
    pub busy: Option<String>,
}

impl Default for Tasks {
    fn default() -> Self {
        let (tx, rx) = channel();
        Tasks { tx, rx, busy: None }
    }
}

impl Tasks {
    pub fn poll(&mut self) -> Vec<TaskResult> {
        let out: Vec<_> = self.rx.try_iter().collect();
        if !out.is_empty() {
            self.busy = None;
        }
        out
    }

    fn spawn(&mut self, label: &str, ctx: egui::Context, f: impl FnOnce() -> TaskResult + Send + 'static) {
        self.busy = Some(label.to_string());
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = f();
            let _ = tx.send(r);
            ctx.request_repaint();
        });
    }

    pub fn import(&mut self, ctx: egui::Context, paths: Vec<PathBuf>) {
        self.spawn("Importing…", ctx, move || {
            TaskResult::Imported(
                paths
                    .into_iter()
                    .map(|p| {
                        let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                        kml::import_path(&p).map(|i| (name, i.features, i.report))
                    })
                    .collect(),
            )
        });
    }

    pub fn save(&mut self, ctx: egui::Context, project: Project, path: PathBuf) {
        self.spawn("Saving…", ctx, move || TaskResult::Saved(store::save(&project, &path).map(|_| path)));
    }

    pub fn open(&mut self, ctx: egui::Context, path: PathBuf) {
        self.spawn("Opening…", ctx, move || TaskResult::Opened(store::load(&path).map(|p| (p, path))));
    }

    pub fn export_kmz(&mut self, ctx: egui::Context, layers: Vec<Layer>, name: String, path: PathBuf) {
        self.spawn("Exporting KMZ…", ctx, move || {
            let refs: Vec<&Layer> = layers.iter().collect();
            TaskResult::Exported(export::kml::write_kmz(&refs, &name, &path).map(|_| ("KMZ".into(), path)))
        });
    }

    pub fn export_geojson(&mut self, ctx: egui::Context, layers: Vec<Layer>, path: PathBuf) {
        self.spawn("Exporting GeoJSON…", ctx, move || {
            let refs: Vec<&Layer> = layers.iter().collect();
            let v = export::geojson::layers_to_geojson(&refs);
            let r = serde_json::to_vec(&v).map_err(|e| crate::error::FmError::Other(e.to_string())).and_then(|b| std::fs::write(&path, b).map_err(Into::into));
            TaskResult::Exported(r.map(|_| ("GeoJSON".into(), path)))
        });
    }

    pub fn export_svg(&mut self, ctx: egui::Context, layers: Vec<Layer>, w: f64, h: f64, path: PathBuf) {
        self.spawn("Exporting SVG…", ctx, move || {
            let refs: Vec<&Layer> = layers.iter().collect();
            TaskResult::Exported(std::fs::write(&path, export::svg::write_svg(&refs, w, h)).map(|_| ("SVG".into(), path)).map_err(Into::into))
        });
    }

    /// Render the current view at `scale`x and write a PNG, or a PDF when `layout` is given.
    #[allow(clippy::too_many_arguments)]
    pub fn export_image(&mut self, ctx: egui::Context, layers: Vec<Layer>, vp: Viewport, scale: f32, basemap: Option<(Arc<Basemap>, basemap::Settings)>, layout: Option<PdfLayout>, path: PathBuf) {
        let label = if layout.is_some() { "Exporting PDF…" } else { "Exporting PNG…" };
        self.spawn(label, ctx, move || {
            let r = (|| -> Result<(String, PathBuf)> {
                let mut v = vp;
                v.width *= scale as f64;
                v.height *= scale as f64;
                v.zoom += (scale as f64).log2();
                let refs: Vec<&Layer> = layers.iter().collect();
                let opts = RenderOptions { scale, basemap, ..Default::default() };
                let pm = render::render(&refs, &v, v.width as u32, v.height as u32, &opts);
                let png = pm.encode_png().map_err(|e| crate::error::FmError::Other(e.to_string()))?;
                match layout {
                    None => {
                        std::fs::write(&path, png)?;
                        Ok(("PNG".into(), path))
                    }
                    Some(mut l) => {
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
