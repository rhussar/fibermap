use super::components::*;
use super::statusbar::{fmt_miles, group};
use super::theme;
use crate::app::{class_spec, Confirm, FiberMapApp, CLASSES};
use egui::RichText;

pub fn draw(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Layers").strong().size(15.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !app.project.layers.is_empty() && icon_button(ui, "Fit", "Zoom to all layers").clicked() {
                app.zoom_to(app.all_bounds());
            }
        });
    });
    ui.add_space(theme::GAP);

    if app.project.layers.is_empty() {
        empty_state(ui, "No layers yet", "Import a KMZ or drop files onto the map.");
        return;
    }

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let ids: Vec<u64> = app.project.layers.iter().rev().map(|l| l.id).collect();
        for id in ids {
            layer_card(app, ui, id);
        }
        if !app.last_import.is_empty() {
            import_summary(app, ui);
        }
    });
}

fn layer_card(app: &mut FiberMapApp, ui: &mut egui::Ui, id: u64) {
    let active = app.active_layer == Some(id);
    let (name, source, visible, count) = {
        let l = app.project.layer(id).unwrap();
        (l.name.clone(), l.source.clone(), l.visible, l.features.len())
    };
    let metrics = app.metrics_for(id).cloned();
    let mut toggled: Option<bool> = None;
    let mut remove = false;
    let mut zoom = false;
    let mut finish_rename: Option<Option<String>> = None;

    let r = card(ui, active, |ui| {
        ui.horizontal(|ui| {
            let mut v = visible;
            if toggle(ui, &mut v, "", "Show on map").changed() {
                toggled = Some(v);
            }
            if let Some((rid, text)) = app.renaming_layer.as_mut().filter(|(rid, _)| *rid == id) {
                let _ = rid;
                let r = ui.add(egui::TextEdit::singleline(text).desired_width(ui.available_width() - 60.0));
                r.request_focus();
                if r.lost_focus() {
                    finish_rename = Some(if ui.input(|i| i.key_pressed(egui::Key::Enter)) { Some(text.clone()) } else { None });
                }
            } else {
                let label = ui.add(egui::Label::new(RichText::new(&name).strong()).truncate().sense(egui::Sense::click()));
                if label.double_clicked() {
                    app.renaming_layer = Some((id, name.clone()));
                }
                label.on_hover_text("Double-click to rename");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, "×", "Remove layer").clicked() {
                    remove = true;
                }
                if icon_button(ui, "Fit", "Zoom to layer").clicked() {
                    zoom = true;
                }
            });
        });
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
                            swatch(ui, color_from_hex(c.color), c.id == crate::model::RouteClass::Footprint, c.width);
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
    });
    if r.response.interact(egui::Sense::click()).clicked() {
        app.active_layer = Some(id);
    }
    if let Some(v) = toggled {
        if let Some(l) = app.project.layer_mut(id) {
            l.visible = v;
        }
        app.dirty = true;
        app.map_dirty = true;
    }
    if let Some(done) = finish_rename {
        app.renaming_layer = None;
        if let Some(n) = done.map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && *s != name) {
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
    let _ = class_spec;
}

fn import_summary(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    let interesting = app.last_import.iter().any(|(_, r)| r.dropped > 0 || r.extended_data_stripped > 0 || !r.network_links_ignored.is_empty() || !r.remote_hrefs_ignored.is_empty());
    if !interesting {
        return;
    }
    section(ui, "Last import", |ui| {
        for (name, r) in &app.last_import {
            inset(ui, |ui| {
                ui.label(RichText::new(name).strong());
                let mut rows = vec![("Features".to_string(), group(r.features))];
                if r.dropped > 0 {
                    rows.push(("Invalid, dropped".into(), group(r.dropped)));
                }
                if r.extended_data_stripped > 0 {
                    rows.push(("Metadata stripped".into(), group(r.extended_data_stripped)));
                }
                let links = r.network_links_ignored.len() + r.remote_hrefs_ignored.len();
                if links > 0 {
                    rows.push(("Network links blocked".into(), group(links)));
                }
                kv_table(ui, &format!("imp{name}"), &rows);
                for u in r.network_links_ignored.iter().chain(r.remote_hrefs_ignored.iter()) {
                    ui.add(egui::Label::new(RichText::new(u).small().color(theme::MUTED)).truncate()).on_hover_text(format!("Blocked: {u}\nFiberMap never fetches remote content."));
                }
            });
        }
    });
}
