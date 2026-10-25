// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use fibermap_lib::app::FiberMapApp;
use std::path::PathBuf;

struct Shell {
    app: FiberMapApp,
    /// Dev/CI aid: `FIBERMAP_SCREENSHOT=out.png FIBERMAP_OPEN=file.kmz fibermap` imports the file,
    /// optionally runs a scripted step (`FIBERMAP_SCENE=clean|style|export|select`), saves a window
    /// screenshot and exits. `FIBERMAP_BASEMAP=light|dark|row|off` picks the basemap theme and
    /// `FIBERMAP_VIEW=lon,lat,zoom` overrides the zoom-to-data view.
    screenshot: Option<PathBuf>,
    frame: u32,
    shot_requested: bool,
    scene_done: bool,
    scene_frame: u32,
}

impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame += 1;
        let ctx = ui.ctx().clone();
        if self.screenshot.is_some() {
            if self.frame == 2 {
                if let Ok(p) = std::env::var("FIBERMAP_OPEN") {
                    self.app.import(&ctx, vec![PathBuf::from(p)]);
                }
            }
            let imported = !self.app.project.layers.is_empty() && self.app.tasks.busy.is_none() && self.app.basemap_loading.is_none();
            if imported && self.frame > 10 && !self.scene_done {
                self.scene_done = true;
                self.scene_frame = self.frame;
                match std::env::var("FIBERMAP_SCENE").as_deref() {
                    Ok("clean") => self.app.tab = fibermap_lib::app::InspectorTab::Clean,
                    Ok("style") => self.app.tab = fibermap_lib::app::InspectorTab::Style,
                    Ok("export") => self.app.tab = fibermap_lib::app::InspectorTab::Export,
                    Ok("select") => {
                        let (lid, fid) = self.app.project.layers.last().and_then(|l| l.features.first().map(|f| (l.id, f.id))).unwrap_or((0, 0));
                        self.app.selected = Some((lid, fid));
                        self.app.map_dirty = true;
                    }
                    Ok("cleaned") => self.app.run_cleanup(&ctx),
                    Ok("market") => self.app.tab = fibermap_lib::app::InspectorTab::Market,
                    Ok("folder") => {
                        let pick = self.app.project.layers.last().and_then(|l| l.features.iter().find(|f| f.folder.contains("OSP")).map(|f| (l.id, f.folder.clone())));
                        if let Some((lid, folder)) = pick {
                            self.app.expanded_folders.insert((lid, folder.clone()));
                            self.app.select_folder(Some((lid, folder)));
                        }
                    }
                    _ => {}
                }
                use fibermap_lib::basemap::Theme;
                if let Ok(t) = std::env::var("FIBERMAP_BASEMAP") {
                    self.app.basemap_settings.theme = match t.as_str() {
                        "dark" => Theme::Dark,
                        "row" => Theme::RightOfWay,
                        "off" => Theme::Off,
                        _ => Theme::Light,
                    };
                }
                if let Some(v) = std::env::var("FIBERMAP_VIEW").ok().map(|v| v.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).collect::<Vec<_>>()).filter(|v| v.len() == 3) {
                    self.app.viewport.center = [v[0], v[1]];
                    self.app.viewport.zoom = v[2];
                }
                self.app.map_dirty = true;
            }
            if self.scene_done && self.frame > self.scene_frame + 6 && !self.shot_requested && !self.app.tasks.render_in_flight && self.app.tasks.busy.is_none() && !self.app.map_dirty {
                self.shot_requested = true;
                let out = self.screenshot.clone().unwrap();
                let ctx2 = ctx.clone();
                ctx.request_screenshot(move |img| {
                    let _ = image::save_buffer(&out, img.as_raw(), img.size[0] as u32, img.size[1] as u32, image::ColorType::Rgba8);
                    ctx2.send_viewport_cmd(egui::ViewportCommand::Close);
                });
            }
            ctx.request_repaint();
        }
        fibermap_lib::ui::draw(&mut self.app, ui);
    }
}

fn main() -> eframe::Result {
    env_logger::init();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("FiberMap").with_inner_size([1440.0, 900.0]).with_min_inner_size([1100.0, 680.0]).with_app_id("com.fibermap.desktop"),
        ..Default::default()
    };
    eframe::run_native(
        "FiberMap",
        options,
        Box::new(|cc| {
            fibermap_lib::ui::theme::apply(&cc.egui_ctx);
            let mut app = FiberMapApp::default();
            app.start_basemap_load(&cc.egui_ctx);
            // `fibermap a.kmz b.kml` (and Windows "Open with") imports the files at startup.
            let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).filter(|p| p.is_file()).collect();
            if !files.is_empty() {
                app.import(&cc.egui_ctx, files);
            }
            Ok(Box::new(Shell { app, screenshot: std::env::var_os("FIBERMAP_SCREENSHOT").map(PathBuf::from), frame: 0, shot_requested: false, scene_done: false, scene_frame: 0 }))
        }),
    )
}
