// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use fibermap_lib::app::FiberMapApp;
use std::path::PathBuf;

struct Shell {
    app: FiberMapApp,
    /// Dev/CI aid: `FIBERMAP_SCREENSHOT=out.png FIBERMAP_OPEN=file.kmz fibermap` imports the file,
    /// optionally runs a scripted step (`FIBERMAP_SCENE=clean|style|export|select`), saves a window
    /// screenshot and exits.
    screenshot: Option<PathBuf>,
    frame: u32,
    shot_requested: bool,
    scene_done: bool,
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
            let imported = !self.app.project.layers.is_empty() && self.app.tasks.busy.is_none();
            if imported && self.frame > 10 && !self.scene_done {
                self.scene_done = true;
                match std::env::var("FIBERMAP_SCENE").as_deref() {
                    Ok("clean") => self.app.tab = fibermap_lib::app::InspectorTab::Clean,
                    Ok("style") => self.app.tab = fibermap_lib::app::InspectorTab::Style,
                    Ok("export") => self.app.tab = fibermap_lib::app::InspectorTab::Export,
                    Ok("select") => {
                        let (lid, fid) = self.app.project.layers.last().and_then(|l| l.features.first().map(|f| (l.id, f.id))).unwrap_or((0, 0));
                        self.app.selected = Some((lid, fid));
                        self.app.map_dirty = true;
                    }
                    Ok("cleaned") => self.app.run_cleanup(),
                    _ => {}
                }
            }
            if imported && self.frame > 14 && !self.shot_requested {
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
            Ok(Box::new(Shell { app: FiberMapApp::default(), screenshot: std::env::var_os("FIBERMAP_SCREENSHOT").map(PathBuf::from), frame: 0, shot_requested: false, scene_done: false }))
        }),
    )
}
