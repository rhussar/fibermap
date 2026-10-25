use super::components::*;
use super::theme;
use crate::app::FiberMapApp;
use crate::geom::Metrics;
use egui::Margin;

pub fn draw(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    let frame = egui::Frame::new().fill(theme::PANEL).inner_margin(Margin::symmetric(16, 4));
    egui::Panel::bottom("status").frame(frame).show_separator_line(true).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            // Like Excel's Sum: totals for the selection when there is one, else for every visible layer.
            if let Some(sel) = app.selection_summary() {
                let name = if sel.name.is_empty() { "Selection" } else { &sel.name };
                let text = format!("{name}: {}", measures(&sel.metrics));
                let hover = format!("Selected · {} features · {} vertices", group(sel.metrics.features), group(sel.metrics.vertices));
                muted(ui, text).on_hover_text(hover);
            } else if !app.project.layers.is_empty() {
                let (verts, miles, sqmi, n) = app.project.layers.iter().filter(|l| l.visible).filter_map(|l| app.metrics_for(l.id)).fold((0, 0.0, 0.0, 0), |(v, mi, a, n), x| (v + x.vertices, mi + x.total_miles, a + x.footprint_sqmi, n + x.features));
                let m = Metrics { features: n, total_miles: miles, footprint_sqmi: sqmi, ..Default::default() };
                muted(ui, measures(&m)).on_hover_text(format!("Visible layers · {} features · {} vertices", group(n), group(verts)));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                muted(ui, "Offline").on_hover_text("No network access. Nothing leaves this machine.");
                zoom(app, ui);
                if let Some(c) = app.cursor {
                    muted(ui, format!("{:.4}, {:.4}", c[1], c[0]));
                }
            });
        });
    });
}

/// Fit, −, slider, + and the zoom as a percentage of the fit-everything view.
fn zoom(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    let bounds = app.all_bounds();
    let fit_zoom = bounds.map(|b| {
        let mut v = app.viewport;
        v.fit_bounds(b, 48.0);
        v.zoom
    });
    let pct = 100.0 * 2f64.powf(app.viewport.zoom - fit_zoom.unwrap_or(app.viewport.zoom));
    let label = if fit_zoom.is_some() { format!("{}%", group(pct.round() as usize)) } else { String::new() };
    let (cx, cy) = (app.viewport.width / 2.0, app.viewport.height / 2.0);
    let delta = match zoom_bar(ui, app.viewport.zoom, ZOOM_RANGE, &label, bounds.is_some()) {
        Some(ZoomCmd::In) => 1.0,
        Some(ZoomCmd::Out) => -1.0,
        Some(ZoomCmd::Set(z)) => z - app.viewport.zoom,
        Some(ZoomCmd::Fit) => {
            app.zoom_to(bounds);
            return;
        }
        None => return,
    };
    app.viewport.zoom_at(cx, cy, delta);
    app.map_dirty = true;
    app.last_view_change = std::time::Instant::now();
}

const ZOOM_RANGE: std::ops::RangeInclusive<f64> = 1.0..=20.0;

/// "1,999 route mi · 2,640 sq mi", leaving out zeros; feature count when there are no lines or areas.
fn measures(m: &Metrics) -> String {
    let mut parts = Vec::new();
    if m.total_miles > 0.0 {
        parts.push(format!("{} route mi", fmt_miles(m.total_miles)));
    }
    if m.footprint_sqmi > 0.0 {
        parts.push(format!("{} sq mi", group(m.footprint_sqmi.round() as usize)));
    }
    if parts.is_empty() {
        parts.push(format!("{} feature{}", group(m.features), if m.features == 1 { "" } else { "s" }));
    }
    parts.join(" · ")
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
