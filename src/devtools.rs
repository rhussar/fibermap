//! Developer-only harness, compiled in with `--features devtools` and absent from release builds.
//! `FIBERMAP_SCREENSHOT=out.png FIBERMAP_OPEN=file.kmz [FIBERMAP_SCENE=…, incl. activity|running|history|savemenu|mapmenu|rename] [FIBERMAP_BASEMAP=…]
//! [FIBERMAP_VIEW=lon,lat,zoom]` imports a file, plays a scripted scene, saves a window screenshot
//! and exits. Used for visual checks and CI.

use fibermap_lib::app::FiberMapApp;
use std::path::PathBuf;

pub struct Harness {
    screenshot: Option<PathBuf>,
    frame: u32,
    shot_requested: bool,
    scene_done: bool,
    scene_frame: u32,
}

impl Harness {
    pub fn from_env() -> Self {
        Harness { screenshot: std::env::var_os("FIBERMAP_SCREENSHOT").map(PathBuf::from), frame: 0, shot_requested: false, scene_done: false, scene_frame: 0 }
    }

    pub fn before_frame(&mut self, app: &mut FiberMapApp, ctx: &egui::Context) {
        self.frame += 1;
        let ctx = ctx.clone();
        if self.screenshot.is_some() {
            if self.frame == 2 {
                if let Ok(p) = std::env::var("FIBERMAP_OPEN") {
                    // Several files may be given, separated by ';'.
                    app.import(&ctx, p.split(';').filter(|s| !s.is_empty()).map(PathBuf::from).collect());
                }
            }
            let imported = !app.project.layers.is_empty() && app.tasks.busy.is_none() && app.basemap_loading.is_none();
            if imported && self.frame > 10 && !self.scene_done {
                self.scene_done = true;
                self.scene_frame = self.frame;
                match std::env::var("FIBERMAP_SCENE").as_deref() {
                    Ok("clean") => app.tab = fibermap_lib::app::InspectorTab::Clean,
                    Ok("style") => app.tab = fibermap_lib::app::InspectorTab::Style,
                    Ok("select") => {
                        let (lid, fid) = app.project.layers.last().and_then(|l| l.features.first().map(|f| (l.id, f.id))).unwrap_or((0, 0));
                        app.selected = Some((lid, fid));
                        app.map_dirty = true;
                    }
                    Ok("cleaned") => app.run_cleanup(&ctx),
                    Ok("market") => app.tab = fibermap_lib::app::InspectorTab::Market,
                    Ok("hidden") => {
                        // Hide the first layer, collapse the key.
                        if let Some(l) = app.project.layers.first_mut() {
                            l.visible = false;
                        }
                        app.legend_hidden = true;
                        app.view_changed();
                    }
                    Ok("activity") => app.tasks.activity.set_open(true),
                    Ok("mapmenu") => egui::Popup::open_id(&ctx, fibermap_lib::ui::map_view::map_menu_id().with("popup")),
                    Ok("rename") => {
                        app.path = Some(std::env::temp_dir().join("Project Bluebonnet.gpkg"));
                        app.renaming_file = Some("Project Bluebonnet".into());
                    }
                    Ok("savemenu") => egui::Popup::open_id(&ctx, fibermap_lib::ui::components::split_menu_button_id("Save").with("popup")),
                    Ok("running") => {
                        app.tasks.activity.set_open(true);
                        app.run_cleanup(&ctx);
                    }
                    Ok("history") => {
                        app.auto_classify();
                        app.apply_palette();
                        let (lid, fid) = app.project.layers.last().and_then(|l| l.features.first().map(|f| (l.id, f.id))).unwrap_or((0, 0));
                        app.selected = Some((lid, fid));
                        app.delete_selected();
                        app.undo();
                        app.tasks.activity.set_open(true);
                        app.tasks.activity.view = fibermap_lib::activity::DockView::History;
                    }
                    Ok("folder") => {
                        let pick = app.project.layers.last().and_then(|l| l.features.iter().find(|f| f.folder.contains("OSP")).map(|f| (l.id, f.folder.to_string())));
                        if let Some((lid, folder)) = pick {
                            app.expanded_folders.insert((lid, folder.clone()));
                            app.select_folder(Some((lid, folder)));
                        }
                    }
                    _ => {}
                }
                use fibermap_lib::basemap::Theme;
                if let Ok(t) = std::env::var("FIBERMAP_BASEMAP") {
                    app.basemap_settings.theme = match t.as_str() {
                        "dark" => Theme::Dark,
                        "row" => Theme::RightOfWay,
                        "off" => Theme::Off,
                        _ => Theme::Light,
                    };
                }
                if let Some(v) = std::env::var("FIBERMAP_VIEW").ok().map(|v| v.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).collect::<Vec<_>>()).filter(|v| v.len() == 3) {
                    app.viewport.center = [v[0], v[1]];
                    app.viewport.zoom = v[2];
                }
                app.map_dirty = true;
            }
            // "running" captures the dock mid-job; every other scene waits for work to finish.
            let running = std::env::var("FIBERMAP_SCENE").as_deref() == Ok("running");
            let settled = if running { app.tasks.busy.is_some() && self.frame > self.scene_frame + 20 } else { !app.tasks.render_in_flight && app.tasks.busy.is_none() && !app.map_dirty };
            if self.scene_done && self.frame > self.scene_frame + 6 && !self.shot_requested && settled {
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
    }
}
