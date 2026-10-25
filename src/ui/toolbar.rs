use super::components::*;
use super::{dialogs, theme};
use crate::app::{Confirm, FiberMapApp};
use egui::Margin;

pub fn draw(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    let ctx = &ui.ctx().clone();
    let frame = egui::Frame::new().fill(theme::PANEL).inner_margin(Margin::symmetric(16, 8)).stroke(egui::Stroke::NONE);
    egui::Panel::top("toolbar").frame(frame).show_separator_line(true).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if primary_button(ui, "Import KMZ", "Add provider KML/KMZ files as layers  (⌘I)").clicked() {
                dialogs::import(app, ctx);
            }
            ui.add_space(8.0);
            if button(ui, "New", "Start an empty project").clicked() {
                if app.dirty { app.confirm = Some(Confirm::NewProject) } else { app.new_project() }
            }
            if button(ui, "Open", "Open a saved .gpkg project  (⌘O)").clicked() {
                dialogs::open_project(app, ctx);
            }
            if panel_icon_button(ui, false, !app.sidebar_collapsed, if app.sidebar_collapsed { "Show the layers panel" } else { "Hide the layers panel" }) {
                app.sidebar_collapsed = !app.sidebar_collapsed;
            }
            if let Some(b) = &app.tasks.busy {
                ui.add_space(8.0);
                ui.add(egui::Spinner::new().size(14.0));
                muted(ui, b);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, "Save As", "Save a copy under a new name  (⇧⌘S)").clicked() {
                    dialogs::save_project(app, ctx, true);
                }
                if button(ui, "Save", "Save the project  (⌘S)").clicked() {
                    dialogs::save_project(app, ctx, false);
                }
                ui.add_space(4.0);
                let mut name = app.project.name.clone();
                let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(220.0).font(egui::TextStyle::Body).hint_text("Deal name"));
                if r.changed() {
                    app.project.name = name;
                    app.export.title = app.project.name.clone();
                    app.dirty = true;
                }
                r.on_hover_text("Deal name. Printed as the map title and used for file names.");
                ui.add_space(4.0);
                if panel_icon_button(ui, true, !app.inspector_collapsed, if app.inspector_collapsed { "Show the tools panel" } else { "Hide the tools panel" }) {
                    app.inspector_collapsed = !app.inspector_collapsed;
                }
                ui.add_space(4.0);
                let redo_tip = app.redo.last().map(|s| format!("Redo {}  (⇧⌘Z)", s.label)).unwrap_or_else(|| "Nothing to redo".into());
                if ui.add_enabled(!app.redo.is_empty(), egui::Button::new("Redo").min_size(egui::vec2(0.0, 30.0))).on_hover_text(redo_tip).clicked() {
                    app.redo();
                }
                let undo_tip = app.undo.last().map(|s| format!("Undo {}  (⌘Z)", s.label)).unwrap_or_else(|| "Nothing to undo".into());
                if ui.add_enabled(!app.undo.is_empty(), egui::Button::new("Undo").min_size(egui::vec2(0.0, 30.0))).on_hover_text(undo_tip).clicked() {
                    app.undo();
                }
            });
        });
    });
}
