// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

//! FiberMap entry point. Opens one window; files named on the command line (or via
//! "Open with" on Windows) are imported at startup. Nothing else happens here.

use fibermap_lib::app::FiberMapApp;
use std::path::PathBuf;

#[cfg(feature = "devtools")]
mod devtools;

/// The eframe shell: forwards each frame to the UI.
struct Shell {
    app: FiberMapApp,
    #[cfg(feature = "devtools")]
    dev: devtools::Harness,
}

impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        #[cfg(feature = "devtools")]
        self.dev.before_frame(&mut self.app, ui.ctx());
        fibermap_lib::ui::draw(&mut self.app, ui);
    }
}

fn main() -> eframe::Result {
    #[cfg(feature = "devtools")]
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
            let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).filter(|p| p.is_file()).collect();
            if !files.is_empty() {
                app.import(&cc.egui_ctx, files);
            }
            Ok(Box::new(Shell {
                app,
                #[cfg(feature = "devtools")]
                dev: devtools::Harness::from_env(),
            }))
        }),
    )
}
