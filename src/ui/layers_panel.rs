use super::components::*;
use super::statusbar::{fmt_miles, group};
use super::theme;
use crate::app::{Confirm, FiberMapApp, CLASSES};
use crate::model::RouteClass;
use egui::RichText;

pub fn draw(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    ui.label(RichText::new("Layers").strong().size(15.0));
    ui.add_space(theme::GAP);

    if app.project.layers.is_empty() {
        empty_state(ui, "No layers yet", "Import a KMZ or drop files onto the map.");
        return;
    }
    if app.project.layers.iter().all(|l| !l.visible) {
        empty_state(ui, "All layers hidden", "Click a layer name in the bar below to bring it back.");
        return;
    }

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        // Hidden layers live in the status bar until they are shown again.
        let ids: Vec<u64> = app.project.layers.iter().rev().filter(|l| l.visible).map(|l| l.id).collect();
        for id in ids {
            layer_card(app, ui, id);
        }
    });
}

fn layer_card(app: &mut FiberMapApp, ui: &mut egui::Ui, id: u64) {
    let active = app.active_layer == Some(id);
    let (name, source, count) = {
        let l = app.project.layer(id).unwrap();
        (l.name.clone(), l.source.clone(), l.features.len())
    };
    let metrics = app.metrics_for(id).cloned();
    let mut hide = false;
    let mut remove = false;
    let mut zoom = false;
    let mut finish_rename: Option<Option<String>> = None;
    let mut activate = false;

    card(ui, active, |ui| {
        // Header: buttons are laid out first (right to left) so the name truncates into the space left.
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, "−", "Hide this layer. It moves to the bar at the bottom; click it there to show it again.").clicked() {
                    hide = true;
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if let Some((_, text)) = app.renaming_layer.as_mut().filter(|(rid, _)| *rid == id) {
                        let r = ui.add(egui::TextEdit::singleline(text).desired_width(ui.available_width()));
                        r.request_focus();
                        if r.lost_focus() {
                            finish_rename = Some(if ui.input(|i| i.key_pressed(egui::Key::Enter)) { Some(text.clone()) } else { None });
                        }
                    } else {
                        let label = ui.add(egui::Label::new(RichText::new(&name).strong()).truncate().sense(egui::Sense::click()));
                        if label.double_clicked() {
                            app.renaming_layer = Some((id, name.clone()));
                        } else if label.clicked() {
                            activate = true;
                        }
                        label.context_menu(|ui| {
                            ui.set_min_width(160.0);
                            if ui.button("Zoom to layer").clicked() {
                                zoom = true;
                                ui.close();
                            }
                            if ui.button("Rename").clicked() {
                                app.renaming_layer = Some((id, name.clone()));
                                ui.close();
                            }
                            if ui.button("Hide").clicked() {
                                hide = true;
                                ui.close();
                            }
                            ui.separator();
                            if ui.button(RichText::new("Remove from project").color(theme::DANGER)).clicked() {
                                remove = true;
                                ui.close();
                            }
                        });
                        label.on_hover_text("Click to work on this layer. Double-click to rename. Right-click for more.");
                    }
                });
            });
        });
        let stats_top = ui.cursor().top();
        let mut meta = format!("{} features", group(count));
        if let Some(m) = &metrics {
            meta.push_str(&format!(" · {} vertices", group(m.vertices)));
        }
        muted(ui, meta).on_hover_text(format!("From {source}"));
        if let Some(m) = &metrics {
            let mut rows: Vec<(String, String)> = Vec::new();
            if m.total_miles > 0.0 {
                rows.push(("Route miles".into(), fmt_miles(m.total_miles)));
            }
            if m.footprint_sqmi > 0.0 {
                rows.push(("Area".into(), format!("{} sq mi", group(m.footprint_sqmi.round() as usize))));
            }
            if !rows.is_empty() {
                ui.add_space(4.0);
                kv_table(ui, &format!("kv{id}"), &rows);
            }
            let by_class: Vec<_> = CLASSES.iter().filter_map(|c| m.miles_by_class.get(c.id.as_str()).map(|mi| (c, *mi))).collect();
            if by_class.len() > 1 {
                egui::Grid::new(format!("cls{id}")).num_columns(2).spacing([12.0, 2.0]).show(ui, |ui| {
                    for (c, mi) in by_class {
                        ui.horizontal(|ui| {
                            swatch(ui, color_from_hex(c.color), c.id == RouteClass::Footprint, c.width);
                            muted(ui, c.label);
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(fmt_miles(mi)).monospace());
                        });
                        ui.end_row();
                    }
                });
            }
        }
        // The stats block has no widgets of its own, so a click there selects the layer.
        let stats_rect = egui::Rect::from_min_max(egui::pos2(ui.min_rect().left(), stats_top), egui::pos2(ui.min_rect().right(), ui.cursor().top()));
        if ui.interact(stats_rect, ui.scope_id().with(("stats", id)), egui::Sense::click()).clicked() {
            activate = true;
        }
        if active {
            folders(app, ui, id);
        }
    });
    if activate {
        app.active_layer = Some(id);
    }
    if hide {
        if let Some(l) = app.project.layer_mut(id) {
            l.visible = false;
        }
        if app.active_layer == Some(id) {
            app.active_layer = app.project.layers.iter().rev().find(|l| l.visible).map(|l| l.id);
        }
        app.view_changed();
    }
    if let Some(done) = finish_rename {
        app.renaming_layer = None;
        if let Some(n) = done.map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && *s != name) {
            app.checkpoint("rename layer");
            if let Some(l) = app.project.layer_mut(id) {
                l.name = n.clone();
            }
            app.project.log(format!("renamed layer '{name}' to '{n}'"));
            app.dirty = true;
        }
    }
    if zoom {
        app.zoom_to(app.layer_bounds(id));
    }
    if remove {
        app.confirm = Some(Confirm::RemoveLayer(id));
    }
}

/// KML folders inside the active layer. Click a folder to select it (the inspector then acts on
/// the whole folder); expand it to reach individual features.
fn folders(app: &mut FiberMapApp, ui: &mut egui::Ui, id: u64) {
    let list = app.folders(id);
    if list.len() < 2 && list.first().map(|f| f.0.is_empty()).unwrap_or(true) {
        return;
    }
    let paths: Vec<String> = list.iter().map(|f| f.0.clone()).collect();
    let names = crate::app::short_folder_names(&paths);
    ui.add_space(6.0);
    let header = format!("{} folder{}", list.len(), if list.len() == 1 { "" } else { "s" });
    let open = egui::CollapsingHeader::new(RichText::new(header).color(theme::MUTED)).default_open(app.folders_open).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        let mut set_visible: Option<(String, bool)> = None;
        let mut select: Option<String> = None;
        let mut toggle_expand: Option<String> = None;
        let mut select_feature: Option<u64> = None;
        for ((folder, count, vis, shown), short) in list.iter().zip(&names) {
            let display = if short.is_empty() { "(no folder)" } else { short.as_str() };
            let selected = app.selected_folder.as_ref().map(|(l, f)| *l == id && f == folder).unwrap_or(false);
            let expanded = app.expanded_folders.contains(&(id, folder.clone()));
            let row_h = 24.0;
            let (row_rect, _) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), row_h), egui::Sense::hover());
            if selected {
                ui.painter().rect_filled(row_rect, 4.0, theme::ACCENT_SOFT);
            }
            let mut row = ui.new_child(egui::UiBuilder::new().max_rect(row_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
            row.spacing_mut().item_spacing.x = 4.0;
            // Expand arrow.
            let (arrow_rect, arrow_resp) = row.allocate_exact_size(egui::Vec2::new(14.0, 14.0), egui::Sense::click());
            let openness = if expanded { 1.0 } else { 0.0 };
            egui::collapsing_header::paint_default_icon(&mut row, openness, &arrow_resp);
            let _ = arrow_rect;
            if arrow_resp.on_hover_text("Show the features in this folder").clicked() {
                toggle_expand = Some(folder.clone());
            }
            let mut v = *shown;
            if row.checkbox(&mut v, "").on_hover_text("Show this folder on the map").changed() {
                set_visible = Some((folder.clone(), v));
            }
            row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |row| {
                muted(row, if vis == count { group(*count) } else { format!("{}/{}", group(*vis), group(*count)) });
                row.with_layout(egui::Layout::left_to_right(egui::Align::Center), |row| {
                    let text = if selected { RichText::new(display).strong() } else { RichText::new(display) };
                    let r = row.add(egui::Label::new(text).truncate().sense(egui::Sense::click()));
                    if r.clicked() {
                        select = Some(folder.clone());
                    }
                    if r.double_clicked() {
                        toggle_expand = Some(folder.clone());
                    }
                    r.on_hover_text(if folder.is_empty() { "Features outside any folder. Click to select, double-click to expand.".to_string() } else { format!("{folder}\nClick to select, double-click to expand.") });
                });
            });
            if expanded {
                let feats: Vec<(u64, String, bool)> = app
                    .project
                    .layer(id)
                    .map(|l| l.features.iter().filter(|f| &f.folder == folder).take(300).map(|f| (f.id, f.name.clone(), f.visible)).collect())
                    .unwrap_or_default();
                let more = count.saturating_sub(feats.len());
                for (fid, name, _vis) in feats {
                    let is_sel = app.selected == Some((id, fid));
                    let (frow, _) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 22.0), egui::Sense::hover());
                    if is_sel {
                        ui.painter().rect_filled(frow, 4.0, theme::ACCENT_SOFT);
                    }
                    let mut fr = ui.new_child(egui::UiBuilder::new().max_rect(frow.shrink2(egui::Vec2::new(0.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
                    fr.add_space(44.0);
                    let label = if name.is_empty() { "(unnamed)".to_string() } else { name };
                    let r = fr.add(egui::Label::new(RichText::new(label).size(12.5)).truncate().sense(egui::Sense::click()));
                    if r.clicked() {
                        select_feature = Some(fid);
                    }
                    r.on_hover_text("Click to select and zoom to this feature");
                }
                if more > 0 {
                    ui.horizontal(|ui| {
                        ui.add_space(44.0);
                        muted(ui, format!("… and {} more", group(more)));
                    });
                }
            }
        }
        if let Some((f, v)) = set_visible {
            app.folder_set_visible(id, &f, v);
        }
        if let Some(f) = toggle_expand {
            let key = (id, f);
            if !app.expanded_folders.remove(&key) {
                app.expanded_folders.insert(key);
            }
        }
        if let Some(f) = select {
            let already = app.selected_folder.as_ref().map(|(l, x)| *l == id && *x == f).unwrap_or(false);
            if already {
                app.select_folder(None);
            } else {
                let b = app.folder_bounds(id, &f);
                app.select_folder(Some((id, f)));
                app.zoom_to(b);
            }
        }
        if let Some(fid) = select_feature {
            let b = app.feature_bounds(id, fid);
            app.select_feature(Some((id, fid)));
            app.zoom_to(b);
        }
    });
    app.folders_open = open.fully_open();
}
