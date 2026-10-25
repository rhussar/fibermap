use super::components::*;
use super::statusbar::{fmt_miles, group};
use super::theme;
use crate::app::{Confirm, FiberMapApp, CLASSES};
use crate::model::RouteClass;
use egui::RichText;

pub fn draw(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Layers").strong().size(15.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icon_button(ui, "«", "Hide the layers panel").clicked() {
                app.sidebar_collapsed = true;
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
    });
}

fn layer_card(app: &mut FiberMapApp, ui: &mut egui::Ui, id: u64) {
    let active = app.active_layer == Some(id);
    let (name, source, visible, count) = {
        let l = app.project.layer(id).unwrap();
        (l.name.clone(), l.source.clone(), l.visible, l.features.len())
    };
    let metrics = app.metrics_for(id).cloned();
    let mut toggle_visible = false;
    let mut remove = false;
    let mut zoom = false;
    let mut finish_rename: Option<Option<String>> = None;
    let mut activate = false;

    card(ui, active && visible, |ui| {
        // Header: name (truncating) with the eye on the right; actions are in the right-click menu.
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if eye_button(ui, visible, if visible { "Hide this layer" } else { "Show this layer" }) {
                    toggle_visible = true;
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            if let Some((_, text)) = app.renaming_layer.as_mut().filter(|(rid, _)| *rid == id) {
                let r = ui.add(egui::TextEdit::singleline(text).desired_width(ui.available_width()));
                r.request_focus();
                if r.lost_focus() {
                    finish_rename = Some(if ui.input(|i| i.key_pressed(egui::Key::Enter)) { Some(text.clone()) } else { None });
                }
            } else {
                let text = if visible { RichText::new(&name).strong() } else { RichText::new(&name).color(theme::MUTED) };
                let label = ui.add(egui::Label::new(text).truncate().sense(egui::Sense::click()));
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
                    if ui.button(if visible { "Hide" } else { "Show" }).clicked() {
                        toggle_visible = true;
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
        if !visible {
            return; // hidden layers collapse to their title row
        }
        let stats_top = ui.cursor().top();
        ui.spacing_mut().item_spacing.y = 2.0;
        muted(ui, format!("{} features", group(count))).on_hover_text(format!("From {source}"));
        if let Some(m) = &metrics {
            muted(ui, format!("{} vertices", group(m.vertices)));
        }
        ui.spacing_mut().item_spacing.y = theme::GAP;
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
    if toggle_visible {
        if let Some(l) = app.project.layer_mut(id) {
            l.visible = !visible;
        }
        if visible && app.active_layer == Some(id) {
            app.active_layer = app.project.layers.iter().rev().find(|l| l.visible).map(|l| l.id);
        } else if !visible {
            app.active_layer = Some(id);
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

/// One node of the folder tree built from the layer's folder paths.
struct Node {
    path: String,
    name: String,
    count: usize,
    visible: usize,
    children: Vec<Node>,
}

fn build_tree(list: &[(String, usize, usize, bool)]) -> Vec<Node> {
    let mut roots: Vec<Node> = Vec::new();
    for (path, count, vis, _) in list {
        let segs: Vec<&str> = if path.is_empty() { vec![""] } else { path.split('/').collect() };
        let mut level = &mut roots;
        let mut acc = String::new();
        for (i, seg) in segs.iter().enumerate() {
            if i > 0 {
                acc.push('/');
            }
            acc.push_str(seg);
            let pos = match level.iter().position(|n| n.path == acc) {
                Some(p) => p,
                None => {
                    level.push(Node { path: acc.clone(), name: if seg.is_empty() { "(no folder)".into() } else { seg.to_string() }, count: 0, visible: 0, children: Vec::new() });
                    level.len() - 1
                }
            };
            level[pos].count += count;
            level[pos].visible += vis;
            level = &mut level[pos].children;
        }
    }
    roots
}

/// KML folders inside the active layer as a tree: chevron (expand), checkbox (show/hide), name,
/// count. A parent's checkbox applies to everything beneath it. Click a name to select the folder.
fn folders(app: &mut FiberMapApp, ui: &mut egui::Ui, id: u64) {
    let list = app.folders(id);
    if list.len() < 2 && list.first().map(|f| f.0.is_empty()).unwrap_or(true) {
        return;
    }
    let tree = build_tree(&list);
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if chevron(ui, app.folders_open, if app.folders_open { "Collapse folders" } else { "Expand folders" }) {
            app.folders_open = !app.folders_open;
        }
        let r = ui.add(egui::Label::new(RichText::new(format!("{} folders", list.len())).size(11.0).color(theme::MUTED).strong()).sense(egui::Sense::click()));
        if r.clicked() {
            app.folders_open = !app.folders_open;
        }
    });
    if !app.folders_open {
        return;
    }
    let mut acts = Acts::default();
    ui.spacing_mut().item_spacing.y = 0.0;
    for n in &tree {
        folder_rows(app, ui, id, n, 0, &mut acts);
    }
    ui.spacing_mut().item_spacing.y = theme::GAP;
    if let Some((f, v)) = acts.set_visible {
        app.folder_set_visible(id, &f, v);
    }
    if let Some(f) = acts.toggle_expand {
        let key = (id, f);
        if !app.expanded_folders.remove(&key) {
            app.expanded_folders.insert(key);
        }
    }
    if let Some(f) = acts.select {
        let already = app.selected_folder.as_ref().map(|(l, x)| *l == id && *x == f).unwrap_or(false);
        if already {
            app.select_folder(None);
        } else {
            let b = app.folder_bounds(id, &f);
            app.select_folder(Some((id, f)));
            app.zoom_to(b);
        }
    }
    if let Some(fid) = acts.select_feature {
        let b = app.feature_bounds(id, fid);
        app.select_feature(Some((id, fid)));
        app.zoom_to(b);
    }
}

#[derive(Default)]
struct Acts {
    set_visible: Option<(String, bool)>,
    select: Option<String>,
    toggle_expand: Option<String>,
    select_feature: Option<u64>,
}

fn folder_rows(app: &FiberMapApp, ui: &mut egui::Ui, id: u64, n: &Node, depth: usize, acts: &mut Acts) {
    let indent = 18.0 * depth as f32;
    let selected = app.selected_folder.as_ref().map(|(l, f)| *l == id && *f == n.path).unwrap_or(false);
    let expanded = app.expanded_folders.contains(&(id, n.path.clone()));
    let shown = n.visible > 0;
    let row_h = 24.0;
    let (row_rect, _) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), row_h), egui::Sense::hover());
    if selected {
        ui.painter().rect_filled(row_rect, 4.0, theme::ACCENT_SOFT);
    }
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(row_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    row.spacing_mut().item_spacing.x = 2.0;
    row.add_space(indent);
    let has_children = !n.children.is_empty();
    if chevron(&mut row, expanded, if has_children { "Show subfolders" } else { "Show the features in this folder" }) {
        acts.toggle_expand = Some(n.path.clone());
    }
    let mut v = shown;
    if row.checkbox(&mut v, "").on_hover_text(if shown { "Hide this folder" } else { "Show this folder" }).changed() {
        acts.set_visible = Some((n.path.clone(), v));
    }
    row.add_space(4.0);
    row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |row| {
        muted(row, if n.visible == n.count { group(n.count) } else { format!("{}/{}", group(n.visible), group(n.count)) });
        row.add_space(4.0);
        row.with_layout(egui::Layout::left_to_right(egui::Align::Center), |row| {
            let text = if selected { RichText::new(&n.name).strong() } else if shown { RichText::new(&n.name) } else { RichText::new(&n.name).color(theme::MUTED) };
            let r = row.add(egui::Label::new(text).truncate().sense(egui::Sense::click()));
            if r.clicked() {
                acts.select = Some(n.path.clone());
            }
            if r.double_clicked() {
                acts.toggle_expand = Some(n.path.clone());
            }
            r.on_hover_text(if n.path.is_empty() { "Features outside any folder. Click to select, double-click to expand.".to_string() } else { format!("{}\nClick to select, double-click to expand.", n.path) });
        });
    });
    if !expanded {
        return;
    }
    for c in &n.children {
        folder_rows(app, ui, id, c, depth + 1, acts);
    }
    // Features that sit directly in this folder (not in a subfolder).
    let feats: Vec<(u64, String)> = app.project.layer(id).map(|l| l.features.iter().filter(|f| f.folder == n.path).take(300).map(|f| (f.id, f.name.clone())).collect()).unwrap_or_default();
    let direct = app.project.layer(id).map(|l| l.features.iter().filter(|f| f.folder == n.path).count()).unwrap_or(0);
    for (fid, name) in feats {
        let is_sel = app.selected == Some((id, fid));
        let (frow, _) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 22.0), egui::Sense::hover());
        if is_sel {
            ui.painter().rect_filled(frow, 4.0, theme::ACCENT_SOFT);
        }
        let mut fr = ui.new_child(egui::UiBuilder::new().max_rect(frow).layout(egui::Layout::left_to_right(egui::Align::Center)));
        fr.add_space(indent + 46.0);
        let label = if name.is_empty() { "(unnamed)".to_string() } else { name };
        let r = fr.add(egui::Label::new(RichText::new(label).size(12.5)).truncate().sense(egui::Sense::click()));
        if r.clicked() {
            acts.select_feature = Some(fid);
        }
        r.on_hover_text("Click to select and zoom to this feature");
    }
    if direct > 300 {
        ui.horizontal(|ui| {
            ui.add_space(indent + 46.0);
            muted(ui, format!("… and {} more", group(direct - 300)));
        });
    }
}
