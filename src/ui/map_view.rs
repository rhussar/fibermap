//! The map: a texture rendered by `render.rs`, plus input handling and overlay chrome.

use super::components::*;
use super::theme;
use crate::app::{FiberMapApp, Tool};
use crate::basemap::Theme;
use crate::render::RenderOptions;
use egui::{Color32, Pos2, Rect, RichText, Sense, TextureHandle, TextureOptions, Vec2};
use std::time::Duration;

pub struct MapTexture {
    pub handle: TextureHandle,
    pub size: [usize; 2],
    /// Viewport (logical pixels) the texture was rendered for.
    pub vp: crate::viewport::Viewport,
}

thread_local! {
    static TEXTURE: std::cell::RefCell<Option<MapTexture>> = const { std::cell::RefCell::new(None) };
    static REQUESTED: std::cell::Cell<Option<(crate::viewport::Viewport, [usize; 2], u32)>> = const { std::cell::Cell::new(None) };
}

pub fn draw(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    let rect = ui.available_rect_before_wrap();
    let ppp = ui.ctx().pixels_per_point();

    // Keep the viewport in *logical* pixels; render at device resolution.
    if (app.viewport.width - rect.width() as f64).abs() > 0.5 || (app.viewport.height - rect.height() as f64).abs() > 0.5 {
        app.viewport.width = rect.width() as f64;
        app.viewport.height = rect.height() as f64;
        app.map_dirty = true;
    }

    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    handle_input(app, ui, &response, rect);

    // 1. Upload any finished frame.
    if let Some(frame) = app.tasks.take_frame() {
        let size = [frame.width as usize, frame.height as usize];
        let img = egui::ColorImage::from_rgba_premultiplied(size, &frame.rgba_premul);
        let mut vp = frame.vp;
        let fppp = frame.width as f64 / rect.width().max(1.0) as f64;
        vp.width /= fppp;
        vp.height /= fppp;
        vp.zoom -= fppp.log2();
        TEXTURE.with(|t| {
            let mut t = t.borrow_mut();
            match t.as_mut() {
                Some(tex) if tex.size == size => {
                    tex.handle.set(img, TextureOptions::LINEAR);
                    tex.vp = vp;
                }
                _ => *t = Some(MapTexture { handle: ui.ctx().load_texture("map", img, TextureOptions::LINEAR), size, vp }),
            }
        });
    }

    // 2. Request a render when the view or data changed and no render is running. Renders are
    //    coalesced: while one runs, the latest viewport wins when it finishes.
    // While the user is still panning or zooming, render at 1 logical px per pixel (a quarter of
    // the work on Retina); the full-resolution frame follows once the view settles.
    let interacting = app.last_view_change.elapsed() < Duration::from_millis(220);
    let render_ppp = if interacting && ppp > 1.0 { 1.0 } else { ppp };
    let (rw, rh) = ((rect.width() * render_ppp).round().max(1.0) as usize, (rect.height() * render_ppp).round().max(1.0) as usize);
    let want = (app.viewport, [rw, rh], (render_ppp * 100.0) as u32);
    let requested = REQUESTED.with(|r| r.get());
    let view_moved = requested.map(|w| w != want).unwrap_or(true);
    app.refresh_scene(ui.ctx());
    let has_scene = !app.scene.layers.is_empty() || app.project.layers.is_empty();
    if (app.map_dirty || view_moved) && !app.tasks.render_in_flight && has_scene {
        let mut vp = app.viewport;
        vp.width *= render_ppp as f64;
        vp.height *= render_ppp as f64;
        vp.zoom += (render_ppp as f64).log2();
        let opts = RenderOptions { background: theme::MAP_BG, selected: app.selected, draw_ring: app.draw_ring.clone(), scale: render_ppp, basemap: app.basemap_render(), lod: Some(app.scene.clone()), highlight_folder: app.selected_folder.clone() };
        app.tasks.render(ui.ctx().clone(), app.scene.clone(), vp, rw as u32, rh as u32, opts);
        REQUESTED.with(|r| r.set(Some(want)));
        app.map_dirty = false;
    }
    if app.tasks.render_in_flight || app.scene_pending() {
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    } else if interacting {
        ui.ctx().request_repaint_after(Duration::from_millis(230));
    }

    // 3. Draw the last texture, reprojected to the current view so panning and zooming feel
    //    instant even while the next frame renders.
    TEXTURE.with(|t| {
        if let Some(tex) = t.borrow().as_ref() {
            let scale = 2f64.powf(app.viewport.zoom - tex.vp.zoom) as f32;
            let (cx, cy) = app.viewport.to_screen(tex.vp.center);
            let size = Vec2::new(tex.vp.width as f32 * scale, tex.vp.height as f32 * scale);
            let center = Pos2::new(rect.left() + cx as f32, rect.top() + cy as f32);
            let img_rect = Rect::from_center_size(center, size);
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(rect, 0.0, Color32::from_rgb(theme::MAP_BG[0], theme::MAP_BG[1], theme::MAP_BG[2]));
            painter.image(tex.handle.id(), img_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
    });

    overlays(app, ui, rect);
}

fn handle_input(app: &mut FiberMapApp, ui: &mut egui::Ui, response: &egui::Response, rect: Rect) {
    let lx = |p: Pos2| (p.x - rect.left()) as f64;
    let ly = |p: Pos2| (p.y - rect.top()) as f64;
    if let Some(p) = response.hover_pos() {
        app.cursor = Some(app.viewport.from_screen(lx(p), ly(p)));
        ui.ctx().set_cursor_icon(if app.tool == Tool::DrawClip { egui::CursorIcon::Crosshair } else if response.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
    } else {
        app.cursor = None;
    }
    if response.dragged_by(egui::PointerButton::Primary) {
        let d = response.drag_delta();
        if d != Vec2::ZERO {
            app.viewport.pan_px(d.x as f64, d.y as f64);
            app.map_dirty = true;
            app.last_view_change = std::time::Instant::now();
        }
    }
    if response.hovered() {
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
        if let Some(p) = response.hover_pos() {
            if zoom != 1.0 {
                app.viewport.zoom_at(lx(p), ly(p), zoom.log2() as f64);
                app.map_dirty = true;
                app.last_view_change = std::time::Instant::now();
            } else if scroll.y != 0.0 {
                app.viewport.zoom_at(lx(p), ly(p), (scroll.y / 120.0) as f64);
                app.map_dirty = true;
                app.last_view_change = std::time::Instant::now();
            }
        }
    }
    if response.double_clicked() {
        if app.tool == Tool::DrawClip {
            app.finish_clip();
        } else if let Some(p) = response.interact_pointer_pos() {
            app.viewport.zoom_at(lx(p), ly(p), 1.0);
            app.map_dirty = true;
        }
    } else if response.clicked() {
        if let Some(p) = response.interact_pointer_pos() {
            if app.tool == Tool::DrawClip {
                app.draw_ring.push(app.viewport.from_screen(lx(p), ly(p)));
                app.map_dirty = true;
            } else {
                app.pick(lx(p), ly(p));
            }
        }
    }
}

fn overlays(app: &mut FiberMapApp, ui: &mut egui::Ui, rect: Rect) {
    let ctx = ui.ctx().clone();
    place_labels(app, ui, rect);
    basemap_switcher(app, ui, rect);
    // Zoom controls (top-left): a narrow, centered column.
    if app.show_zoom_controls {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(rect.min + Vec2::splat(12.0), Vec2::new(40.0, 110.0))));
        overlay_tight(&mut child, |ui| {
            ui.set_width(28.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.vertical_centered(|ui| {
                if icon_button(ui, "+", "Zoom in  (scroll or pinch also works)").clicked() {
                    app.viewport.zoom_at(app.viewport.width / 2.0, app.viewport.height / 2.0, 1.0);
                    app.map_dirty = true;
                }
                if icon_button(ui, "−", "Zoom out").clicked() {
                    app.viewport.zoom_at(app.viewport.width / 2.0, app.viewport.height / 2.0, -1.0);
                    app.map_dirty = true;
                }
                ui.separator();
                if icon_button(ui, "Fit", "Fit every visible layer in the window").clicked() {
                    app.zoom_to(app.all_bounds());
                }
            });
        });
    }

    // Key: built from the styles actually drawn. Drag to move; − collapses it to a small pill in
    // the bottom-left corner, which expands it again.
    let legend = app.legend();
    if !legend.is_empty() {
        if app.legend_hidden {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(Pos2::new(rect.left() + 12.0, rect.bottom() - 12.0 - 30.0), Vec2::new(90.0, 30.0))));
            overlay(&mut child, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if ui.add(egui::Label::new(RichText::new("Key").strong()).sense(egui::Sense::click())).on_hover_text("Show the key").clicked() {
                        app.legend_hidden = false;
                    }
                    if chevron(ui, false, "Show the key") {
                        app.legend_hidden = false;
                    }
                });
            });
        } else {
            let titled = !app.project.name.trim().is_empty();
            let mut collapse = false;
            egui::Area::new(egui::Id::unique("legend"))
                .movable(true)
                .constrain_to(rect.shrink(8.0))
                .pivot(egui::Align2::LEFT_BOTTOM)
                .default_pos(Pos2::new(rect.left() + 12.0, rect.bottom() - 12.0))
                .show(&ctx, |ui| {
                    ui.set_max_width(280.0);
                    overlay(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.horizontal(|ui| {
                            let title = if titled { app.project.name.clone() } else { "Key".to_string() };
                            ui.add(egui::Label::new(RichText::new(title).strong()).truncate());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if icon_button(ui, "−", "Collapse the key into the corner").clicked() {
                                    collapse = true;
                                }
                            });
                        });
                        for e in legend {
                            ui.horizontal(|ui| {
                                swatch(ui, color_from_hex(&e.color), e.is_fill, e.width);
                                ui.add(egui::Label::new(&e.label).truncate());
                            });
                        }
                    })
                })
                .response
                .on_hover_text("Drag to move");
            if collapse {
                app.legend_hidden = true;
            }
        }
    }

    // Scale bar (bottom-right).
    if app.show_scale_bar {
    let mpp = app.viewport.meters_per_pixel();
    let target_px = 110.0;
    let miles = [0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0];
    let pick = miles.iter().copied().rev().find(|m| m * 1609.344 / mpp <= target_px).unwrap_or(0.1);
    let bar = (pick * 1609.344 / mpp) as f32;
    let p = ui.painter();
    let x1 = rect.right() - 16.0;
    let x0 = x1 - bar;
    let y = rect.bottom() - 18.0;
    p.rect_filled(Rect::from_min_max(Pos2::new(x0 - 6.0, y - 18.0), Pos2::new(x1 + 6.0, y + 6.0)), 4.0, Color32::from_rgba_unmultiplied(255, 255, 255, 200));
    let stroke = egui::Stroke::new(2.0, theme::TEXT);
    p.line_segment([Pos2::new(x0, y), Pos2::new(x1, y)], stroke);
    p.line_segment([Pos2::new(x0, y - 5.0), Pos2::new(x0, y + 3.0)], stroke);
    p.line_segment([Pos2::new(x1, y - 5.0), Pos2::new(x1, y + 3.0)], stroke);
    let label = if pick < 1.0 { format!("{pick} mi") } else { format!("{} mi", pick as u32) };
    p.text(Pos2::new((x0 + x1) / 2.0, y - 8.0), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(11.0), theme::TEXT);
    }

    // Drawing hint.
    if app.tool == Tool::DrawClip {
        let text = if app.draw_ring.len() < 3 { "Click to outline the market" } else { "Double-click to finish · Esc to cancel" };
        toast(&ctx, rect, NoticeKind::Ok, text);
    } else if let Some(n) = &app.notice {
        if n.at.elapsed() < Duration::from_secs(5) {
            toast(&ctx, rect, n.kind, &n.text);
            ctx.request_repaint_after(Duration::from_millis(250));
        } else {
            app.notice = None;
        }
    }

    // Empty state / drop hint.
    let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
    if hovering_files {
        ui.painter().rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(15, 95, 215, 24));
        ui.painter().rect_stroke(rect.shrink(6.0), 8.0, egui::Stroke::new(3.0, theme::ACCENT), egui::StrokeKind::Inside);
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Drop KMZ / KML files to import", egui::FontId::proportional(20.0), theme::ACCENT);
    } else if app.project.layers.is_empty() {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(rect.center(), Vec2::new(320.0, 120.0))));
        overlay(&mut child, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(8.0);
                ui.label(RichText::new("Drop KMZ or KML files here").strong().size(15.0));
                ui.add_space(4.0);
                muted(ui, "or use Import KMZ in the toolbar");
                ui.add_space(8.0);
            });
        });
    }
}

fn color32(c: tiny_skia::Color) -> Color32 {
    let c = c.to_color_u8();
    Color32::from_rgb(c.red(), c.green(), c.blue())
}

/// City names from the basemap, drawn by egui so they stay crisp at any zoom.
fn place_labels(app: &FiberMapApp, ui: &egui::Ui, rect: Rect) {
    let st = app.basemap_settings.theme.style();
    let (text, halo) = (color32(st.label), color32(st.label_halo));
    let p = ui.painter().with_clip_rect(rect);
    for (x, y, name, rank) in app.basemap.labels(&app.viewport, &app.basemap_settings, 6.6, 13.0) {
        let size = match rank {
            0..=2 => 13.5,
            3..=5 => 12.5,
            _ => 11.5,
        };
        let font = egui::FontId::proportional(size);
        let pos = Pos2::new(rect.left() + x, rect.top() + y - 4.0);
        p.circle_filled(Pos2::new(rect.left() + x, rect.top() + y), 2.2, text);
        for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0)] {
            p.text(pos + Vec2::new(dx, dy), egui::Align2::CENTER_BOTTOM, &name, font.clone(), halo);
        }
        p.text(pos, egui::Align2::CENTER_BOTTOM, &name, font, text);
    }
}

/// Basemap theme and layer toggles (top-right).
/// The map's own menu (top-right "•••"): basemap, what it shows, and which overlays are visible.
fn basemap_switcher(app: &mut FiberMapApp, ui: &mut egui::Ui, rect: Rect) {
    let w = 44.0;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(Pos2::new(rect.right() - 12.0 - w, rect.top() + 12.0), Vec2::new(w, 34.0))).layout(egui::Layout::right_to_left(egui::Align::Min)));
    let before = app.basemap_settings;
    overlay_tight(&mut child, |ui| {
        ui.menu_button(RichText::new("•••").size(13.0).color(theme::TEXT), |ui| {
            ui.set_min_width(230.0);
            ui.label(RichText::new("Basemap").strong());
            for t in Theme::ALL {
                ui.radio_value(&mut app.basemap_settings.theme, t, t.label());
            }
            ui.separator();
            let on = app.basemap_settings.theme != Theme::Off;
            ui.add_enabled_ui(on, |ui| {
                toggle(ui, &mut app.basemap_settings.labels, "City names", "Place labels from Natural Earth");
                toggle(ui, &mut app.basemap_settings.counties, "County lines", "Census county boundaries (zoom 7+)");
                toggle(ui, &mut app.basemap_settings.rails, "Railroads", "Main-line railroads: common long-haul fiber rights-of-way");
                toggle(ui, &mut app.basemap_settings.streets, "Streets", "Local streets where a street pack is installed (zoom 12+)");
            });
            ui.separator();
            ui.label(RichText::new("On the map").strong());
            toggle(ui, &mut app.show_zoom_controls, "Zoom controls", "The + − Fit buttons");
            let mut show_key = !app.legend_hidden;
            if toggle(ui, &mut show_key, "Key", "Expand or collapse the key").changed() {
                app.legend_hidden = !show_key;
            }
            toggle(ui, &mut app.show_scale_bar, "Scale bar", "The mile marker in the corner");
            ui.separator();
            if app.basemap_loading.is_some() {
                muted(ui, "Loading basemap…");
            } else if app.basemap.is_empty() {
                muted(ui, "No basemap packs found.");
                ui.label(RichText::new("Expected in a 'basemap' folder next to the app or in the FiberMap application-data folder.").small().color(theme::MUTED));
            } else {
                muted(ui, "Public domain: US Census TIGER/Line, Natural Earth.");
            }
            if button(ui, "Choose folder…", "Load .fmbasemap packs from another folder for this session").clicked() {
                if let Some(dir) = rfd::FileDialog::new().set_title("Choose a folder with .fmbasemap packs").pick_folder() {
                    app.load_basemap_from(ui.ctx(), vec![dir]);
                }
                ui.close();
            }
        });
    });
    if app.basemap_settings != before {
        app.map_dirty = true;
    }
}
