use super::components::*;
use super::theme;
use crate::app::FiberMapApp;
use egui::Margin;

pub fn draw(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    let frame = egui::Frame::new().fill(theme::PANEL).inner_margin(Margin::symmetric(16, 4));
    egui::Panel::bottom("status").frame(frame).show_separator_line(true).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            let layers = app.project.layers.len();
            let (verts, miles, sqmi) = app.project.layers.iter().filter_map(|l| app.metrics_for(l.id)).fold((0, 0.0, 0.0), |(v, m, a), x| (v + x.vertices, m + x.total_miles, a + x.footprint_sqmi));
            muted(ui, format!("{layers} layer{}", if layers == 1 { "" } else { "s" }));
            hidden_layers(app, ui);
            muted(ui, format!("{} vertices", group(verts)));
            if miles > 0.0 {
                muted(ui, format!("{} route mi", fmt_miles(miles)));
            }
            if sqmi > 0.0 {
                muted(ui, format!("{} sq mi", group(sqmi.round() as usize)));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                muted(ui, format!("zoom {:.1}", app.viewport.zoom));
                if let Some(c) = app.cursor {
                    muted(ui, format!("{:.4}, {:.4}", c[1], c[0]));
                }
                muted(ui, "Offline").on_hover_text("No network access. Nothing leaves this machine.");
            });
        });
    });
}

/// Chips for hidden layers: click to show again; the small × removes the layer from the project.
fn hidden_layers(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    let hidden: Vec<(u64, String)> = app.project.layers.iter().filter(|l| !l.visible).map(|l| (l.id, l.name.clone())).collect();
    if hidden.is_empty() {
        return;
    }
    let mut show: Option<u64> = None;
    let mut remove: Option<u64> = None;
    ui.spacing_mut().item_spacing.x = 4.0;
    muted(ui, "Hidden:");
    for (id, name) in &hidden {
        egui::Frame::new().fill(theme::BG).stroke(egui::Stroke::new(1.0, theme::BORDER)).corner_radius(egui::CornerRadius::same(12)).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let r = ui.add(egui::Label::new(egui::RichText::new(name).size(12.0)).sense(egui::Sense::click())).on_hover_text("Show this layer");
            if r.clicked() {
                show = Some(*id);
            }
            if ui.add(egui::Button::new(egui::RichText::new("×").size(12.0).color(theme::MUTED)).frame(false)).on_hover_text("Remove from project").clicked() {
                remove = Some(*id);
            }
        });
    }
    ui.spacing_mut().item_spacing.x = 18.0;
    if let Some(id) = show {
        if let Some(l) = app.project.layer_mut(id) {
            l.visible = true;
        }
        app.active_layer = Some(id);
        app.view_changed();
    }
    if let Some(id) = remove {
        app.confirm = Some(crate::app::Confirm::RemoveLayer(id));
    }
}

pub fn group(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn fmt_miles(mi: f64) -> String {
    if mi >= 100.0 { group(mi.round() as usize) } else { format!("{mi:.1}") }
}
