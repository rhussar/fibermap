use super::components::*;
use super::{dialogs, theme};
use crate::app::{Confirm, FiberMapApp, Page};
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
                save_button(app, ui, ctx);
                ui.add_space(4.0);
                if panel_icon_button(ui, true, !app.inspector_collapsed, if app.inspector_collapsed { "Show the tools panel" } else { "Hide the tools panel" }) {
                    app.inspector_collapsed = !app.inspector_collapsed;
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
                let redo_tip = app.redo.last().map(|s| format!("Redo {}  (⇧⌘Z)", s.label)).unwrap_or_else(|| "Nothing to redo".into());
                if undo_arrow_button(ui, false, !app.redo.is_empty(), &redo_tip).clicked() {
                    app.redo();
                }
                let undo_tip = app.undo.last().map(|s| format!("Undo {}  (⌘Z)", s.label)).unwrap_or_else(|| "Nothing to undo".into());
                if undo_arrow_button(ui, true, !app.undo.is_empty(), &undo_tip).clicked() {
                    app.undo();
                }
            });
        });
    });
}

type ExportFn = fn(&mut FiberMapApp, &egui::Context);

/// Save, with a menu for Save As, renaming the file, and every export.
fn save_button(app: &mut FiberMapApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let (main, arrow) = split_button(ui, "Save", "Save the project  (⌘S)", "Save As, rename and export");
    if main.clicked() {
        dialogs::save_project(app, ctx, false);
    }
    egui::Popup::menu(&arrow).show(|ui| {
        ui.set_min_width(220.0);
        if ui.button("Save As…").on_hover_text("Save a copy under a new name  (⇧⌘S)").clicked() {
            dialogs::save_project(app, ctx, true);
        }
        let saved = app.path.is_some();
        let tip = if saved { "Rename the saved .gpkg file" } else { "Not saved yet: pick a name and folder" };
        if ui.button("Rename file…").on_hover_text(tip).clicked() {
            match app.path.as_ref().and_then(|p| p.file_stem()) {
                Some(stem) => app.renaming_file = Some(stem.to_string_lossy().to_string()),
                None => dialogs::save_project(app, ctx, true),
            }
        }
        ui.separator();
        menu_heading(ui, "Export");
        let exports: [(&str, &str, ExportFn); 5] = [
            ("PDF with title and key…", "One page: map, title, key, scale bar, north arrow, source note", dialogs::export_pdf),
            ("PNG image…", "Map image only, for PowerPoint", dialogs::export_png),
            ("SVG…", "Vector routes for Illustrator / InDesign", dialogs::export_svg),
            ("Cleaned KMZ…", "Visible layers with styles; original metadata removed", dialogs::export_kmz),
            ("GeoJSON…", "Visible layers as GeoJSON; original metadata removed", dialogs::export_geojson),
        ];
        for (label, tip, f) in exports {
            if ui.button(label).on_hover_text(tip).clicked() && !dialogs::warn_no_layers(app) {
                f(app, ctx);
            }
        }
        ui.menu_button("Export options", |ui| export_options(app, ui)).response.on_hover_text("Subtitle, source note, page size and quality. Exports use the current map view.");
    });
}

fn export_options(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    ui.set_width(260.0);
    text_input(ui, &mut app.export.subtitle, "Subtitle (optional)", "Printed under the title on the PDF");
    text_area(ui, &mut app.export.source, "Source note", 2, "Small print at the bottom of the PDF");
    ui.separator();
    menu_heading(ui, "Page");
    ui.radio_value(&mut app.export.page, Page::Slide, "16:9 slide").on_hover_text("PDF and SVG page size");
    ui.radio_value(&mut app.export.page, Page::Letter, "Letter landscape").on_hover_text("PDF and SVG page size");
    ui.separator();
    menu_heading(ui, "Quality");
    for (q, label, tip) in [(1.0, "Screen", "Same detail as on screen"), (2.0, "2×", "Twice the screen resolution"), (3.0, "Print", "3× the screen resolution")] {
        if ui.radio(app.export.scale == q, label).on_hover_text(tip).clicked() {
            app.export.scale = q;
        }
    }
}
