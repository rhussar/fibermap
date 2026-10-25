//! Native file dialogs (rfd) wired to app actions.

use crate::app::{Confirm, FiberMapApp, Page};
use crate::ui::components::NoticeKind;
use std::path::PathBuf;

fn safe_name(s: &str) -> String {
    let n: String = s.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).collect();
    if n.is_empty() { "map".into() } else { n }
}

pub fn import(app: &mut FiberMapApp, ctx: &egui::Context) {
    if let Some(paths) = rfd::FileDialog::new().set_title("Import KMZ / KML").add_filter("KML / KMZ", &["kmz", "kml"]).pick_files() {
        app.import(ctx, paths);
    }
}

pub fn open_project(app: &mut FiberMapApp, ctx: &egui::Context) {
    if app.dirty {
        app.confirm = Some(Confirm::OpenProject);
        return;
    }
    if let Some(p) = rfd::FileDialog::new().set_title("Open project").add_filter("FiberMap project", &["gpkg"]).pick_file() {
        app.tasks.open(ctx.clone(), p);
    }
}

pub fn save_project(app: &mut FiberMapApp, ctx: &egui::Context, save_as: bool) {
    let path = if save_as || app.path.is_none() {
        let Some(p) = rfd::FileDialog::new().set_title("Save project").set_file_name(format!("{}.gpkg", safe_name(&app.project.name))).add_filter("FiberMap project", &["gpkg"]).save_file() else { return };
        p
    } else {
        app.path.clone().unwrap()
    };
    if let Some(stem) = path.file_stem() {
        if app.project.name == "Untitled deal" {
            app.project.name = stem.to_string_lossy().to_string();
            app.export.title = app.project.name.clone();
        }
    }
    app.project.log(format!("saved {}", path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()));
    app.tasks.save(ctx.clone(), app.project.clone(), path);
}

fn save_path(app: &FiberMapApp, suffix: &str, ext: &str, label: &str) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(format!("Export {label}")).set_file_name(format!("{}{suffix}.{ext}", safe_name(&app.project.name))).add_filter(label, &[ext]).save_file()
}

pub fn export_png(app: &mut FiberMapApp, ctx: &egui::Context) {
    let Some(p) = save_path(app, "", "png", "PNG image") else { return };
    app.tasks.export_image(ctx.clone(), app.visible_layers(), app.viewport, app.export.scale, app.basemap_render(), None, p);
}

pub fn export_pdf(app: &mut FiberMapApp, ctx: &egui::Context) {
    let Some(p) = save_path(app, "", "pdf", "PDF") else { return };
    let layout = app.pdf_layout();
    app.tasks.export_image(ctx.clone(), app.visible_layers(), app.viewport, app.export.scale, app.basemap_render(), Some(layout), p);
}

pub fn export_svg(app: &mut FiberMapApp, ctx: &egui::Context) {
    let Some(p) = save_path(app, "", "svg", "SVG") else { return };
    let (w, h) = match app.export.page {
        Page::Slide => (1920.0, 1080.0),
        Page::Letter => (1650.0, 1275.0),
    };
    app.tasks.export_svg(ctx.clone(), app.visible_layers(), w, h, p);
}

pub fn export_kmz(app: &mut FiberMapApp, ctx: &egui::Context) {
    let Some(p) = save_path(app, "_clean", "kmz", "KMZ") else { return };
    app.tasks.export_kmz(ctx.clone(), app.visible_layers(), app.project.name.clone(), p);
}

pub fn export_geojson(app: &mut FiberMapApp, ctx: &egui::Context) {
    let Some(p) = save_path(app, "", "geojson", "GeoJSON") else { return };
    app.tasks.export_geojson(ctx.clone(), app.visible_layers(), p);
}

pub fn warn_no_layers(app: &mut FiberMapApp) -> bool {
    if app.project.layers.iter().any(|l| l.visible) {
        false
    } else {
        app.notify(NoticeKind::Warn, "Nothing to export yet. Import a KMZ first.");
        true
    }
}
