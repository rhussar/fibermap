//! All drawing. `draw` is called once per frame from the eframe `update`.

pub mod activity_dock;
pub mod components;
pub mod dialogs;
pub mod inspector;
pub mod layers_panel;
pub mod map_view;
pub mod statusbar;
pub mod theme;
pub mod toolbar;

use crate::app::{Confirm, FiberMapApp};
use components::*;
use std::path::PathBuf;

pub fn draw(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    let ctx = &ui.ctx().clone();
    app.handle_results();
    handle_shortcuts(app, ctx);
    handle_drops(app, ctx);

    toolbar::draw(app, ui);
    statusbar::draw(app, ui);
    if !app.sidebar_collapsed {
        egui::Panel::left("layers").exact_size(theme::SIDEBAR_W).resizable(false).frame(theme::panel_frame()).show(ui, |ui| layers_panel::draw(app, ui));
    }
    if !app.inspector_collapsed {
        egui::Panel::right("inspector").exact_size(theme::INSPECTOR_W).resizable(false).frame(theme::panel_frame()).show(ui, |ui| inspector::draw(app, ui));
    }
    egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BG)).show(ui, |ui| map_view::draw(app, ui));

    confirm_dialog(app, ctx);
    rename_file_dialog(app, ctx);
    if app.tasks.busy.is_some() || app.tasks.activity.is_active() {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    } else if app.tasks.activity.open {
        ctx.request_repaint_after(std::time::Duration::from_secs(1)); // keep "2m ago" fresh
    }
}

fn handle_shortcuts(app: &mut FiberMapApp, ctx: &egui::Context) {
    let (open, save, save_as, import, esc, del, undo, redo) = ctx.input_mut(|i| {
        let m = egui::Modifiers::COMMAND;
        (
            i.consume_shortcut(&egui::KeyboardShortcut::new(m, egui::Key::O)),
            i.consume_shortcut(&egui::KeyboardShortcut::new(m, egui::Key::S)),
            i.consume_shortcut(&egui::KeyboardShortcut::new(m | egui::Modifiers::SHIFT, egui::Key::S)),
            i.consume_shortcut(&egui::KeyboardShortcut::new(m, egui::Key::I)),
            i.key_pressed(egui::Key::Escape),
            i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace),
            i.consume_shortcut(&egui::KeyboardShortcut::new(m, egui::Key::Z)),
            i.consume_shortcut(&egui::KeyboardShortcut::new(m | egui::Modifiers::SHIFT, egui::Key::Z)) || i.consume_shortcut(&egui::KeyboardShortcut::new(m, egui::Key::Y)),
        )
    });
    if !ctx.egui_wants_keyboard_input() {
        if redo {
            app.redo();
        } else if undo {
            app.undo();
        }
    }
    if open {
        dialogs::open_project(app, ctx);
    }
    if save_as {
        dialogs::save_project(app, ctx, true);
    } else if save {
        dialogs::save_project(app, ctx, false);
    }
    if import {
        dialogs::import(app, ctx);
    }
    if esc {
        if app.tool == crate::app::Tool::DrawClip {
            app.draw_ring.clear();
            app.tool = crate::app::Tool::Pan;
            app.map_dirty = true;
        } else if app.selected.is_some() || app.selected_folder.is_some() {
            app.selected = None;
            app.selected_folder = None;
            app.map_dirty = true;
        }
    }
    if del && app.selected.is_some() && !ctx.egui_wants_keyboard_input() {
        app.delete_selected();
    }
}

fn handle_drops(app: &mut FiberMapApp, ctx: &egui::Context) {
    let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
    if !dropped.is_empty() {
        app.import(ctx, dropped);
    }
}

fn confirm_dialog(app: &mut FiberMapApp, ctx: &egui::Context) {
    let Some(confirm) = app.confirm.take() else { return };
    let (title, body, action) = match &confirm {
        Confirm::RemoveLayer(id) => {
            let name = app.project.layer(*id).map(|l| l.name.clone()).unwrap_or_default();
            ("Remove layer".to_string(), format!("Remove \"{name}\" from the project?"), "Remove")
        }
        Confirm::NewProject => ("New project".into(), "Unsaved changes will be lost.".into(), "Start new"),
        Confirm::OpenProject => ("Open project".into(), "Unsaved changes will be lost.".into(), "Open"),
        Confirm::DeleteSameName(_, name, n) => ("Delete features".into(), format!("Delete {n} features named \"{name}\"?"), "Delete"),
        Confirm::DeleteFolder(lid, folder) => {
            let n = app.project.layer(*lid).map(|l| l.features.iter().filter(|f| crate::app::folder_matches(&f.folder, folder)).count()).unwrap_or(0);
            let short = folder.rsplit('/').next().unwrap_or(folder);
            ("Delete folder".into(), format!("Delete all {n} features in \"{short}\"? You can undo this."), "Delete")
        }
    };
    let mut decision: Option<bool> = None;
    egui::Window::new(&title).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.set_width(300.0);
        ui.label(&body);
        ui.add_space(theme::GAP);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if danger_button(ui, action, "").clicked() {
                decision = Some(true);
            }
            if button(ui, "Cancel", "").clicked() {
                decision = Some(false);
            }
        });
    });
    match decision {
        Some(true) => match confirm {
            Confirm::RemoveLayer(id) => app.remove_layer(id),
            Confirm::NewProject => app.new_project(),
            Confirm::OpenProject => {
                app.dirty = false;
                dialogs::open_project(app, ctx);
            }
            Confirm::DeleteSameName(lid, name, _) => app.delete_same_name(lid, &name),
            Confirm::DeleteFolder(lid, folder) => app.folder_delete(lid, &folder),
        },
        Some(false) => {}
        None => app.confirm = Some(confirm),
    }
}

fn rename_file_dialog(app: &mut FiberMapApp, ctx: &egui::Context) {
    let Some(mut stem) = app.renaming_file.take() else { return };
    let mut decision: Option<bool> = None;
    egui::Window::new("Rename file").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.set_width(300.0);
        let r = text_input(ui, &mut stem, "File name", "New name for the .gpkg file, in the same folder");
        r.request_focus();
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            decision = Some(true);
        }
        ui.add_space(theme::GAP);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 30.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if primary_button(ui, "Rename", "").clicked() {
                decision = Some(true);
            }
            if button(ui, "Cancel", "").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                decision = Some(false);
            }
        });
    });
    match decision {
        Some(true) => app.rename_project_file(&stem),
        Some(false) => {}
        None => app.renaming_file = Some(stem),
    }
}
