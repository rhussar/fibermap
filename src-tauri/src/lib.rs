//! FiberMap Tauri backend: all parsing, geometry and file I/O runs here, off the UI thread.

pub mod error;
pub mod export;
pub mod geom;
pub mod kml;
pub mod model;
pub mod model_iter;
pub mod store;

use error::{FmError, Result};
use geom::{CleanupOptions, CleanupReport, Metrics};
use model::{Geometry, Layer, Project, RouteClass};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::State;

pub struct AppState {
    pub project: Mutex<Project>,
    pub path: Mutex<Option<PathBuf>>,
}

#[derive(Serialize)]
pub struct LayerSummary {
    pub id: u64,
    pub name: String,
    pub source: String,
    pub visible: bool,
    pub features: usize,
    pub bounds: Option<[f64; 4]>,
}

#[derive(Serialize)]
pub struct ProjectSummary {
    pub name: String,
    pub path: Option<String>,
    pub layers: Vec<LayerSummary>,
    pub audit: Vec<String>,
}

#[derive(Serialize)]
pub struct ImportResult {
    pub layer: LayerSummary,
    pub report: model::ImportReport,
}

fn summarize(p: &Project, path: &Option<PathBuf>) -> ProjectSummary {
    ProjectSummary {
        name: p.name.clone(),
        path: path.as_ref().map(|p| p.to_string_lossy().to_string()),
        layers: p.layers.iter().map(layer_summary).collect(),
        audit: p.audit.iter().rev().take(200).cloned().collect(),
    }
}

fn layer_summary(l: &Layer) -> LayerSummary {
    LayerSummary { id: l.id, name: l.name.clone(), source: l.source.clone(), visible: l.visible, features: l.features.len(), bounds: model_iter::bounds(l.features.iter().map(|f| &f.geometry)) }
}

fn file_stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Layer".into())
}

#[tauri::command]
fn project_summary(state: State<AppState>) -> ProjectSummary {
    summarize(&state.project.lock().unwrap(), &state.path.lock().unwrap())
}

#[tauri::command]
fn new_project(state: State<AppState>, name: String) -> ProjectSummary {
    let mut p = state.project.lock().unwrap();
    *p = Project { name, ..Default::default() };
    p.log("project created");
    *state.path.lock().unwrap() = None;
    summarize(&p, &None)
}

/// Import one or more KML/KMZ files. Parsing runs on a blocking thread.
#[tauri::command]
async fn import_kml(state: State<'_, AppState>, paths: Vec<String>) -> Result<Vec<ImportResult>> {
    let mut results = Vec::new();
    for path in paths {
        let pb = PathBuf::from(&path);
        let imported = tauri::async_runtime::spawn_blocking({
            let pb = pb.clone();
            move || kml::import_path(&pb)
        })
        .await
        .map_err(|e| FmError::Other(e.to_string()))??;
        let mut p = state.project.lock().unwrap();
        let lid = p.alloc_id();
        let mut features = imported.features;
        for f in features.iter_mut() {
            f.id = p.alloc_id();
        }
        // Store only the file name, never the full path, so paths cannot leak into exports.
        let fname = pb.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let layer = Layer { id: lid, name: file_stem(&pb), source: fname.clone(), visible: true, features };
        p.log(format!("imported {} ({} features, {} dropped)", fname, layer.features.len(), imported.report.dropped));
        let summary = layer_summary(&layer);
        p.layers.push(layer);
        results.push(ImportResult { layer: summary, report: imported.report });
    }
    Ok(results)
}

#[tauri::command]
fn layer_geojson(state: State<AppState>, layer_id: u64) -> Result<serde_json::Value> {
    let p = state.project.lock().unwrap();
    let l = p.layer(layer_id).ok_or_else(|| FmError::NotFound(format!("layer {layer_id}")))?;
    Ok(export::geojson::layer_to_geojson(l))
}

#[tauri::command]
fn layer_metrics(state: State<AppState>, layer_id: u64) -> Result<Metrics> {
    let p = state.project.lock().unwrap();
    let l = p.layer(layer_id).ok_or_else(|| FmError::NotFound(format!("layer {layer_id}")))?;
    Ok(geom::metrics(&l.features))
}

#[tauri::command]
fn set_layer_visible(state: State<AppState>, layer_id: u64, visible: bool) -> Result<()> {
    let mut p = state.project.lock().unwrap();
    let l = p.layer_mut(layer_id).ok_or_else(|| FmError::NotFound(format!("layer {layer_id}")))?;
    l.visible = visible;
    Ok(())
}

#[tauri::command]
fn rename_layer(state: State<AppState>, layer_id: u64, name: String) -> Result<()> {
    let mut p = state.project.lock().unwrap();
    let l = p.layer_mut(layer_id).ok_or_else(|| FmError::NotFound(format!("layer {layer_id}")))?;
    let old = std::mem::replace(&mut l.name, name.clone());
    p.log(format!("renamed layer '{old}' to '{name}'"));
    Ok(())
}

#[tauri::command]
fn remove_layer(state: State<AppState>, layer_id: u64) -> Result<()> {
    let mut p = state.project.lock().unwrap();
    let n = p.layers.len();
    p.layers.retain(|l| l.id != layer_id);
    if p.layers.len() == n {
        return Err(FmError::NotFound(format!("layer {layer_id}")));
    }
    p.log(format!("removed layer {layer_id}"));
    Ok(())
}

#[tauri::command]
fn cleanup_layer(state: State<AppState>, layer_id: u64, options: CleanupOptions) -> Result<CleanupReport> {
    let mut p = state.project.lock().unwrap();
    let l = p.layer_mut(layer_id).ok_or_else(|| FmError::NotFound(format!("layer {layer_id}")))?;
    let rep = geom::cleanup(&mut l.features, &options);
    let name = l.name.clone();
    p.log(format!("cleanup '{name}': {} -> {} features, {} merged, {} duplicates removed", rep.before, rep.after, rep.merged_segments, rep.removed_duplicates));
    Ok(rep)
}

#[derive(Deserialize)]
pub struct ReclassifyRule {
    /// Case-insensitive substring matched against "folder name".
    pub contains: String,
    pub class: RouteClass,
}

#[tauri::command]
fn reclassify(state: State<AppState>, layer_id: u64, rules: Vec<ReclassifyRule>, feature_ids: Option<Vec<u64>>, class: Option<RouteClass>) -> Result<usize> {
    let mut p = state.project.lock().unwrap();
    let l = p.layer_mut(layer_id).ok_or_else(|| FmError::NotFound(format!("layer {layer_id}")))?;
    let mut changed = 0;
    if let (Some(ids), Some(c)) = (&feature_ids, class) {
        for f in l.features.iter_mut().filter(|f| ids.contains(&f.id)) {
            if f.class != c {
                f.class = c;
                changed += 1;
            }
        }
    }
    for f in l.features.iter_mut() {
        let hay = format!("{} {}", f.folder, f.name).to_ascii_lowercase();
        if let Some(r) = rules.iter().find(|r| !r.contains.is_empty() && hay.contains(&r.contains.to_ascii_lowercase())) {
            if f.class != r.class {
                f.class = r.class;
                changed += 1;
            }
        }
    }
    p.log(format!("reclassified {changed} features in layer {layer_id}"));
    Ok(changed)
}

#[tauri::command]
fn auto_classify(state: State<AppState>, layer_id: u64) -> Result<usize> {
    let mut p = state.project.lock().unwrap();
    let l = p.layer_mut(layer_id).ok_or_else(|| FmError::NotFound(format!("layer {layer_id}")))?;
    let mut changed = 0;
    for f in l.features.iter_mut() {
        let c = kml::parser::classify(&f.name, &f.folder);
        if c != f.class {
            f.class = c;
            changed += 1;
        }
    }
    Ok(changed)
}

#[tauri::command]
fn delete_features(state: State<AppState>, layer_id: u64, feature_ids: Vec<u64>) -> Result<usize> {
    let mut p = state.project.lock().unwrap();
    let l = p.layer_mut(layer_id).ok_or_else(|| FmError::NotFound(format!("layer {layer_id}")))?;
    let n = l.features.len();
    l.features.retain(|f| !feature_ids.contains(&f.id));
    let removed = n - l.features.len();
    p.log(format!("deleted {removed} features from layer {layer_id}"));
    Ok(removed)
}

#[tauri::command]
fn rename_features(state: State<AppState>, layer_id: u64, feature_ids: Vec<u64>, name: String) -> Result<usize> {
    let mut p = state.project.lock().unwrap();
    let l = p.layer_mut(layer_id).ok_or_else(|| FmError::NotFound(format!("layer {layer_id}")))?;
    let mut n = 0;
    for f in l.features.iter_mut().filter(|f| feature_ids.contains(&f.id)) {
        f.name = name.clone();
        n += 1;
    }
    Ok(n)
}

#[derive(Deserialize)]
pub struct StylePatch {
    pub stroke: Option<String>,
    pub width: Option<f32>,
    pub fill: Option<String>,
    pub fill_opacity: Option<f32>,
}

/// Restyle a whole layer or just one class within it.
#[tauri::command]
fn style_layer(state: State<AppState>, layer_id: u64, class: Option<RouteClass>, patch: StylePatch) -> Result<usize> {
    let mut p = state.project.lock().unwrap();
    let l = p.layer_mut(layer_id).ok_or_else(|| FmError::NotFound(format!("layer {layer_id}")))?;
    let mut n = 0;
    for f in l.features.iter_mut().filter(|f| class.map_or(true, |c| f.class == c)) {
        if let Some(s) = &patch.stroke {
            f.style.stroke = s.clone();
        }
        if let Some(w) = patch.width {
            f.style.width = w;
        }
        if let Some(fl) = &patch.fill {
            f.style.fill = fl.clone();
        }
        if let Some(o) = patch.fill_opacity {
            f.style.fill_opacity = o;
        }
        n += 1;
    }
    Ok(n)
}

/// Build a footprint polygon layer from a route layer.
#[tauri::command]
fn footprint_layer(state: State<AppState>, layer_id: u64, concavity: f64, fill: String) -> Result<LayerSummary> {
    let mut p = state.project.lock().unwrap();
    let (src_name, fp) = {
        let l = p.layer(layer_id).ok_or_else(|| FmError::NotFound(format!("layer {layer_id}")))?;
        (l.name.clone(), geom::footprint(&l.features, concavity))
    };
    let geometry = fp.ok_or_else(|| FmError::Other("not enough vertices to build a footprint".into()))?;
    let lid = p.alloc_id();
    let fid = p.alloc_id();
    let layer = Layer {
        id: lid,
        name: format!("{src_name} footprint"),
        source: src_name.clone(),
        visible: true,
        features: vec![model::Feature {
            id: fid,
            name: format!("{src_name} footprint"),
            folder: String::new(),
            class: RouteClass::Footprint,
            geometry,
            style: model::Style { stroke: fill.clone(), width: 1.5, fill, fill_opacity: 0.3 },
            visible: true,
        }],
    };
    let s = layer_summary(&layer);
    p.layers.push(layer);
    p.log(format!("footprint built from '{src_name}' (concavity {concavity})"));
    Ok(s)
}

/// Clip a layer to a polygon drawn or chosen in the UI (lon/lat ring).
#[tauri::command]
fn clip_layer(state: State<AppState>, layer_id: u64, ring: Vec<[f64; 2]>) -> Result<usize> {
    if ring.len() < 3 {
        return Err(FmError::Other("clip polygon needs at least 3 vertices".into()));
    }
    let mut p = state.project.lock().unwrap();
    let l = p.layer_mut(layer_id).ok_or_else(|| FmError::NotFound(format!("layer {layer_id}")))?;
    let removed = geom::clip_to_polygon(&mut l.features, &[ring]);
    p.log(format!("clipped layer {layer_id}: {removed} features removed"));
    Ok(removed)
}

#[tauri::command]
async fn save_project(state: State<'_, AppState>, path: Option<String>) -> Result<String> {
    let target = match path {
        Some(p) => PathBuf::from(p),
        None => state.path.lock().unwrap().clone().ok_or_else(|| FmError::Other("no project path; use Save As".into()))?,
    };
    let snapshot = {
        let mut p = state.project.lock().unwrap();
        if p.name.is_empty() {
            p.name = file_stem(&target);
        }
        p.log(format!("saved {}", target.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()));
        p.clone()
    };
    let t = target.clone();
    tauri::async_runtime::spawn_blocking(move || store::save(&snapshot, &t)).await.map_err(|e| FmError::Other(e.to_string()))??;
    *state.path.lock().unwrap() = Some(target.clone());
    Ok(target.to_string_lossy().to_string())
}

#[tauri::command]
async fn open_project(state: State<'_, AppState>, path: String) -> Result<ProjectSummary> {
    let pb = PathBuf::from(&path);
    let p2 = pb.clone();
    let project = tauri::async_runtime::spawn_blocking(move || store::load(&p2)).await.map_err(|e| FmError::Other(e.to_string()))??;
    *state.project.lock().unwrap() = project;
    *state.path.lock().unwrap() = Some(pb.clone());
    Ok(summarize(&state.project.lock().unwrap(), &Some(pb)))
}

fn visible_layers<'a>(p: &'a Project, ids: &Option<Vec<u64>>) -> Vec<&'a Layer> {
    p.layers.iter().filter(|l| l.visible && ids.as_ref().map_or(true, |v| v.contains(&l.id))).collect()
}

#[tauri::command]
fn export_kmz(state: State<AppState>, path: String, layer_ids: Option<Vec<u64>>) -> Result<()> {
    let p = state.project.lock().unwrap();
    let layers = visible_layers(&p, &layer_ids);
    export::kml::write_kmz(&layers, &p.name, Path::new(&path))
}

#[tauri::command]
fn export_geojson(state: State<AppState>, path: String, layer_ids: Option<Vec<u64>>) -> Result<()> {
    let p = state.project.lock().unwrap();
    let layers = visible_layers(&p, &layer_ids);
    let v = export::geojson::layers_to_geojson(&layers);
    std::fs::write(path, serde_json::to_vec(&v).map_err(|e| FmError::Other(e.to_string()))?)?;
    Ok(())
}

#[tauri::command]
fn export_svg(state: State<AppState>, path: String, width: f64, height: f64, layer_ids: Option<Vec<u64>>) -> Result<()> {
    let p = state.project.lock().unwrap();
    let layers = visible_layers(&p, &layer_ids);
    std::fs::write(path, export::svg::write_svg(&layers, width, height))?;
    Ok(())
}

/// `png_base64` is the map canvas captured in the UI at export resolution.
#[tauri::command]
async fn export_pdf(path: String, png_base64: String, layout: export::pdf::PdfLayout) -> Result<()> {
    use base64::Engine;
    let data = png_base64.split(',').last().unwrap_or("").to_string();
    let png = base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| FmError::Other(format!("bad PNG data: {e}")))?;
    tauri::async_runtime::spawn_blocking(move || export::pdf::write_pdf(&png, &layout, Path::new(&path))).await.map_err(|e| FmError::Other(e.to_string()))?
}

#[tauri::command]
fn export_png(path: String, png_base64: String) -> Result<()> {
    use base64::Engine;
    let data = png_base64.split(',').last().unwrap_or("");
    let png = base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| FmError::Other(format!("bad PNG data: {e}")))?;
    // Re-encode through `image` so no browser-added metadata chunks survive.
    let img = image::load_from_memory_with_format(&png, image::ImageFormat::Png).map_err(|e| FmError::Other(e.to_string()))?;
    img.save_with_format(&path, image::ImageFormat::Png).map_err(|e| FmError::Other(e.to_string()))?;
    Ok(())
}

#[tauri::command]
fn feature_geometry(state: State<AppState>, layer_id: u64, feature_id: u64) -> Result<Geometry> {
    let p = state.project.lock().unwrap();
    let l = p.layer(layer_id).ok_or_else(|| FmError::NotFound(format!("layer {layer_id}")))?;
    l.features.iter().find(|f| f.id == feature_id).map(|f| f.geometry.clone()).ok_or_else(|| FmError::NotFound(format!("feature {feature_id}")))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_log::Builder::default().level(log::LevelFilter::Info).build())
        .manage(AppState { project: Mutex::new(Project { name: "Untitled deal".into(), ..Default::default() }), path: Mutex::new(None) })
        .invoke_handler(tauri::generate_handler![
            project_summary,
            new_project,
            import_kml,
            layer_geojson,
            layer_metrics,
            set_layer_visible,
            rename_layer,
            remove_layer,
            cleanup_layer,
            reclassify,
            auto_classify,
            delete_features,
            rename_features,
            style_layer,
            footprint_layer,
            clip_layer,
            save_project,
            open_project,
            export_kmz,
            export_geojson,
            export_svg,
            export_pdf,
            export_png,
            feature_geometry,
        ])
        .run(tauri::generate_context!())
        .expect("error while running FiberMap");
}
