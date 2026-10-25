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
            let (verts, miles, sqmi) = app.project.layers.iter().filter(|l| l.visible).filter_map(|l| app.metrics_for(l.id)).fold((0, 0.0, 0.0), |(v, m, a), x| (v + x.vertices, m + x.total_miles, a + x.footprint_sqmi));
            let hidden = app.project.layers.iter().filter(|l| !l.visible).count();
            muted(ui, if hidden > 0 { format!("{layers} layer{}, {hidden} hidden", if layers == 1 { "" } else { "s" }) } else { format!("{layers} layer{}", if layers == 1 { "" } else { "s" }) });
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
