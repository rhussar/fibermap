use super::components::*;
use super::{dialogs, theme};
use crate::app::{class_spec, Confirm, FiberMapApp, InspectorTab, Page, Tool, CLASSES};
use crate::ui::statusbar::group;
use crate::model::{Geometry, RouteClass};
use egui::RichText;

pub fn draw(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    let area = ui.available_rect_before_wrap();
    let dock_h = super::activity_dock::draw(app, ui, area);
    let top = egui::Rect::from_min_max(area.min, egui::pos2(area.max.x, area.max.y - dock_h));
    ui.scope_builder(egui::UiBuilder::new().max_rect(top), |ui| tabs(app, ui));
}

fn tabs(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    segmented(
        ui,
        &mut app.tab,
        &[
            (InspectorTab::Clean, "Clean", "Fix geometry and classify routes"),
            (InspectorTab::Market, "Market", "Footprint outline and clip to a market area"),
            (InspectorTab::Style, "Style", "Colors and line weights by route class"),
            (InspectorTab::Export, "Export", "Presentation and data exports"),
        ],
    );
    ui.add_space(theme::GAP);
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        folder_card(app, ui);
        selected_card(app, ui);
        match app.tab {
            InspectorTab::Clean => clean_tab(app, ui),
            InspectorTab::Market => market_tab(app, ui),
            InspectorTab::Style => style_tab(app, ui),
            InspectorTab::Export => export_tab(app, ui),
        }
    });
}

/// Acts on a whole KML folder chosen in the layers panel.
fn folder_card(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    let Some((lid, folder)) = app.selected_folder.clone() else { return };
    let Some(m) = app.folder_metrics(lid, &folder) else { return };
    let short = folder.rsplit('/').next().unwrap_or(&folder).to_string();
    let display = if short.is_empty() { "(no folder)".to_string() } else { short };
    let shown = app.project.layer(lid).map(|l| l.features.iter().any(|f| crate::app::folder_matches(&f.folder, &folder) && f.visible)).unwrap_or(false);
    let dominant = {
        let mut counts: std::collections::HashMap<RouteClass, usize> = std::collections::HashMap::new();
        if let Some(l) = app.project.layer(lid) {
            for f in l.features.iter().filter(|f| crate::app::folder_matches(&f.folder, &folder)) {
                *counts.entry(f.class).or_default() += 1;
            }
        }
        counts.into_iter().max_by_key(|(_, n)| *n).map(|(c, _)| c).unwrap_or(RouteClass::Unclassified)
    };
    let mut new_class = dominant;
    let (mut zoom, mut hide, mut delete, mut clear) = (false, false, false, false);
    card(ui, true, |ui| {
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(&display).strong()).truncate()).on_hover_text(format!("Folder: {folder}"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, "×", "Clear selection  (Esc)").clicked() {
                    clear = true;
                }
            });
        });
        let mut meta = format!("Folder · {} features", group(m.features));
        if m.total_miles > 0.0 {
            meta.push_str(&format!(" · {} mi", super::statusbar::fmt_miles(m.total_miles)));
        }
        if m.points > 0 {
            meta.push_str(&format!(" · {} points", group(m.points)));
        }
        muted(ui, meta);
        ui.add_space(4.0);
        let opts: Vec<(RouteClass, &str)> = CLASSES.iter().map(|c| (c.id, c.label)).collect();
        dropdown(ui, "folderclass", &mut new_class, &opts, "Set the route class of every feature in this folder");
        ui.horizontal(|ui| {
            if button(ui, "Zoom", "Zoom the map to this folder").clicked() {
                zoom = true;
            }
            if button(ui, if shown { "Hide" } else { "Show" }, "Toggle this folder on the map").clicked() {
                hide = true;
            }
            if danger_button(ui, "Delete folder", "Delete every feature in this folder. Undo with ⌘Z.").clicked() {
                delete = true;
            }
        });
    });
    ui.add_space(theme::GAP);
    if new_class != dominant {
        app.folder_set_class(lid, &folder, new_class);
    }
    if zoom {
        app.zoom_to(app.folder_bounds(lid, &folder));
    }
    if hide {
        app.folder_set_visible(lid, &folder, !shown);
    }
    if delete {
        app.confirm = Some(Confirm::DeleteFolder(lid, folder.clone()));
    }
    if clear {
        app.select_folder(None);
    }
}

fn selected_card(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    let Some(f) = app.selected_feature() else { return };
    let (lid, fid) = app.selected.unwrap();
    let (name, folder, class, kind) = (f.name.clone(), f.folder.clone(), f.class, match f.geometry {
        Geometry::Point(_) => "Point",
        Geometry::Line(_) => "Route",
        Geometry::Polygon(_) => "Polygon",
    });
    let miles = crate::geom::feature_length_m(f) / crate::geom::METERS_PER_MILE;
    let mut new_class = class;
    let mut delete = false;
    let mut delete_same = false;
    let mut rename = false;
    card(ui, true, |ui| {
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(if name.is_empty() { "(unnamed)" } else { &name }).strong()).truncate());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, "×", "Clear selection  (Esc)").clicked() {
                    app.select_feature(None);
                }
            });
        });
        let mut meta = kind.to_string();
        if miles > 0.0 {
            meta.push_str(&format!(" · {:.1} mi", miles));
        }
        if !folder.is_empty() {
            meta.push_str(&format!(" · {}", folder.rsplit('/').next().unwrap_or(&folder)));
        }
        ui.add(egui::Label::new(RichText::new(meta).color(theme::MUTED)).truncate()).on_hover_text(if folder.is_empty() { String::new() } else { format!("Folder: {folder}") });
        ui.add_space(4.0);
        let opts: Vec<(RouteClass, &str)> = CLASSES.iter().map(|c| (c.id, c.label)).collect();
        dropdown(ui, "selclass", &mut new_class, &opts, "Route class of this feature");
        ui.horizontal(|ui| {
            let r = text_input(ui, &mut app.rename_text, "New name…", "Rename this feature");
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                rename = true;
            }
        });
        ui.horizontal(|ui| {
            if danger_button(ui, "Delete", "Delete this feature  (⌫)").clicked() {
                delete = true;
            }
            if danger_button(ui, "Delete all with this name", "Delete every feature in the layer that shares this name").clicked() {
                delete_same = true;
            }
        });
    });
    ui.add_space(theme::GAP);
    if new_class != class {
        app.set_selected_class(new_class);
    }
    if rename {
        app.rename_selected();
    }
    if delete {
        app.delete_selected();
    }
    if delete_same {
        let n = app.project.layer(lid).map(|l| l.features.iter().filter(|f| f.name == name).count()).unwrap_or(0);
        app.confirm = Some(Confirm::DeleteSameName(lid, name, n));
        let _ = fid;
    }
}

fn need_layer(app: &FiberMapApp, ui: &mut egui::Ui) -> bool {
    if app.active().is_none() {
        empty_state(ui, "No layer selected", "Import a KMZ, then pick a layer on the left.");
        true
    } else {
        false
    }
}

fn clean_tab(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    if need_layer(app, ui) {
        return;
    }
    let layer_name = app.active().map(|l| l.name.clone()).unwrap_or_default();
    ui.add(egui::Label::new(RichText::new(&layer_name).strong().size(14.0)).truncate());

    section(ui, "Fix geometry", |ui| {
        toggle(ui, &mut app.cleanup.repair, "Repair", "Close open rings, drop zero-length and degenerate shapes, remove repeated vertices");
        toggle(ui, &mut app.cleanup.dedupe, "Remove duplicates", "Drop features whose geometry is identical to another (direction-insensitive)");
        toggle(ui, &mut app.cleanup.merge_touching, "Merge touching segments", "Join routes whose ends meet, when they share a name, folder and class");
        if app.cleanup.merge_touching {
            ui.horizontal(|ui| {
                ui.add_space(22.0);
                muted(ui, "Snap within");
                number(ui, &mut app.cleanup.snap_tolerance_m, 0.0..=500.0, 0.5, " m", "How close two route ends must be to count as touching");
            });
        }
        toggle(ui, &mut app.cleanup.drop_stray_points, "Drop points", "Remove point placemarks (pins, labels) that are not part of the network");
        ui.horizontal(|ui| {
            muted(ui, "Simplify");
            number(ui, &mut app.cleanup.simplify_m, 0.0..=1000.0, 1.0, " m", "Douglas-Peucker tolerance. 0 keeps every vertex.");
        });
        ui.add_space(4.0);
        let ctx = ui.ctx().clone();
        let busy = app.tasks.busy.is_some();
        if ui.add_enabled(!busy, egui::Button::new(RichText::new("Run cleanup").color(egui::Color32::WHITE).strong()).fill(theme::ACCENT).min_size(egui::vec2(ui.available_width(), 32.0))).on_hover_text("Apply the checked fixes to this layer. Undo with ⌘Z.").clicked() {
            app.run_cleanup(&ctx);
        }
        if let Some(r) = &app.last_cleanup {
            let mut rows = vec![("Features".to_string(), format!("{} → {}", group(r.before), group(r.after))), ("Vertices".into(), format!("{} → {}", group(r.vertices_before), group(r.vertices_after)))];
            for (k, v) in [("Repaired", r.invalid_fixed), ("Duplicates removed", r.removed_duplicates), ("Segments merged", r.merged_segments), ("Empty removed", r.removed_empty + r.stray_points_removed)] {
                if v > 0 {
                    rows.push((k.into(), group(v)));
                }
            }
            inset(ui, |ui| kv_table(ui, "cleanrep", &rows));
        }
    });

    section(ui, "Classify", |ui| {
        if button_wide(ui, "Auto-classify", "Set route class from folder and name keywords (long haul, metro, lateral, planned, footprint)").clicked() {
            app.auto_classify();
        }
        ui.horizontal(|ui| {
            let w = ui.available_width();
            ui.add(egui::TextEdit::singleline(&mut app.rule_text).hint_text("name contains…").desired_width(w * 0.45)).on_hover_text("Features whose folder or name contains this text get the class on the right");
            let opts: Vec<(RouteClass, &str)> = CLASSES.iter().map(|c| (c.id, c.label)).collect();
            ui.scope(|ui| {
                ui.set_width(w * 0.55 - 8.0);
                dropdown(ui, "ruleclass", &mut app.rule_class, &opts, "");
            });
        });
        if button_wide(ui, "Apply rule", "").clicked() {
            app.apply_rule();
        }
    });

}

fn market_tab(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    if need_layer(app, ui) {
        return;
    }
    let layer_name = app.active().map(|l| l.name.clone()).unwrap_or_default();
    ui.add(egui::Label::new(RichText::new(&layer_name).strong().size(14.0)).truncate());
    section(ui, "Footprint", |ui| {
        ui.horizontal(|ui| {
            muted(ui, "Tightness");
            slider(ui, &mut app.footprint_concavity, 0.5..=6.0, "How closely the outline hugs the routes. Lower is tighter.");
            color_picker(ui, &mut app.footprint_color, "Footprint color");
        });
        if button_wide(ui, "Build footprint layer", "Create a polygon layer covering this layer's routes, for large-provider overview maps").clicked() {
            app.build_footprint();
        }
    });

    section(ui, "Clip to market", |ui| {
        if app.tool == Tool::DrawClip {
            ui.horizontal(|ui| {
                if primary_button(ui, "Finish", "Clip using the drawn polygon  (double-click on the map also finishes)").clicked() {
                    app.finish_clip();
                }
                if button(ui, "Cancel", "Esc").clicked() {
                    app.draw_ring.clear();
                    app.tool = Tool::Pan;
                    app.map_dirty = true;
                }
                muted(ui, format!("{} points", app.draw_ring.len()));
            });
        } else if button_wide(ui, "Draw market polygon", "Click on the map to outline a market. Everything outside is removed; routes are cut at the edge.").clicked() {
            app.tool = Tool::DrawClip;
            app.draw_ring.clear();
            app.selected = None;
        }
    });
}

fn style_tab(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    if need_layer(app, ui) {
        return;
    }
    let layer_name = app.active().map(|l| l.name.clone()).unwrap_or_default();
    ui.add(egui::Label::new(RichText::new(&layer_name).strong().size(14.0)).truncate());
    section(ui, "By class", |ui| {
        if button_wide(ui, "Apply standard palette", "Reset every class in this layer to the FiberMap palette shown below").clicked() {
            app.apply_palette();
        }
        ui.add_space(4.0);
        // Current per-class style = style of the first feature of that class.
        let present: Vec<(RouteClass, String, f32, usize)> = {
            let l = app.active().unwrap();
            CLASSES
                .iter()
                .filter_map(|c| {
                    let fs: Vec<_> = l.features.iter().filter(|f| f.class == c.id).collect();
                    fs.first().map(|f| (c.id, f.style.stroke.clone(), f.style.width, fs.len()))
                })
                .collect()
        };
        if present.is_empty() {
            muted(ui, "No features in this layer.");
        }
        egui::Grid::new("styles").num_columns(4).spacing([10.0, 8.0]).show(ui, |ui| {
            for (cls, stroke, width, n) in present {
                let spec = class_spec(cls);
                let mut hex = stroke.clone();
                if color_picker(ui, &mut hex, &format!("{} color", spec.label)) {
                    app.style_class(cls, Some(hex), None);
                }
                ui.label(spec.label);
                let mut w = width as f64;
                if number(ui, &mut w, 0.5..=12.0, 0.25, " px", "Line weight").changed() {
                    app.style_class(cls, None, Some(w as f32));
                }
                muted(ui, format!("{n}"));
                ui.end_row();
            }
        });
    });
}

fn export_tab(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    section(ui, "Layout", |ui| {
        text_input(ui, &mut app.export.title, "Title", "Printed at the top of the PDF");
        text_input(ui, &mut app.export.subtitle, "Subtitle (optional)", "");
        text_area(ui, &mut app.export.source, "Source note", 2, "Small print at the bottom of the PDF");
        ui.horizontal(|ui| {
            let w = (ui.available_width() - theme::GAP) / 2.0;
            ui.scope(|ui| {
                ui.set_width(w);
                dropdown(ui, "page", &mut app.export.page, &[(Page::Slide, "16:9 slide"), (Page::Letter, "Letter landscape")], "Page size for PDF and SVG");
            });
            let mut q = if app.export.scale >= 3.0 { 3 } else if app.export.scale >= 2.0 { 2 } else { 1 };
            ui.scope(|ui| {
                ui.set_width(w);
                if dropdown(ui, "quality", &mut q, &[(1, "Screen quality"), (2, "2× quality"), (3, "Print quality")], "Rendering detail. Print quality is 3× the screen resolution.") {
                    app.export.scale = q as f32;
                }
            });
        });
        muted(ui, "Exports use the current map view. Frame it first.");
    });
    section(ui, "Presentation", |ui| {
        if primary_button_wide(ui, "PDF with title and legend", "One-page PDF: map, title, legend, scale bar, north arrow, source note").clicked() && !dialogs::warn_no_layers(app) {
            dialogs::export_pdf(app, &ctx);
        }
        ui.horizontal(|ui| {
            let w = (ui.available_width() - theme::GAP) / 2.0;
            if ui.add(egui::Button::new("PNG").min_size(egui::vec2(w, 30.0))).on_hover_text("Map image only, for PowerPoint").clicked() && !dialogs::warn_no_layers(app) {
                dialogs::export_png(app, &ctx);
            }
            if ui.add(egui::Button::new("SVG").min_size(egui::vec2(w, 30.0))).on_hover_text("Vector routes for Illustrator / InDesign").clicked() && !dialogs::warn_no_layers(app) {
                dialogs::export_svg(app, &ctx);
            }
        });
    });
    section(ui, "Data", |ui| {
        ui.horizontal(|ui| {
            let w = (ui.available_width() - theme::GAP) / 2.0;
            if ui.add(egui::Button::new("Cleaned KMZ").min_size(egui::vec2(w, 30.0))).on_hover_text("Visible layers as a KMZ with styles, without any original metadata").clicked() && !dialogs::warn_no_layers(app) {
                dialogs::export_kmz(app, &ctx);
            }
            if ui.add(egui::Button::new("GeoJSON").min_size(egui::vec2(w, 30.0))).on_hover_text("Visible layers as GeoJSON").clicked() && !dialogs::warn_no_layers(app) {
                dialogs::export_geojson(app, &ctx);
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            muted(ui, "Metadata is stripped from every export.");
            help(ui, "Exports contain only names, folders, classes, styles and geometry. ExtendedData, file paths, author and document metadata are removed.");
        });
    });
    let legend = app.legend();
    if !legend.is_empty() {
        section(ui, "Legend", |ui| {
            for e in legend {
                ui.horizontal(|ui| {
                    swatch(ui, color_from_hex(&e.color), e.is_fill, e.width);
                    ui.label(&e.label);
                });
            }
        });
    }
}
