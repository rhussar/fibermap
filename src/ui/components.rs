//! Reusable widgets. Panels compose these; nothing else draws raw egui buttons or frames.

use super::theme::*;
use egui::{Color32, CornerRadius, Margin, Response, RichText, Stroke, StrokeKind, Ui, Vec2, WidgetText};

/// Attach a tooltip when `tip` is non-empty.
pub fn tip(r: Response, tip: &str) -> Response {
    if tip.is_empty() { r } else { r.on_hover_text(tip) }
}

pub fn primary_button(ui: &mut Ui, label: &str, tooltip: &str) -> Response {
    let b = egui::Button::new(RichText::new(label).color(Color32::WHITE).strong())
        .fill(ACCENT)
        .stroke(Stroke::new(1.0, ACCENT))
        .min_size(Vec2::new(0.0, 30.0));
    tip(ui.add(b), tooltip)
}

pub fn primary_button_wide(ui: &mut Ui, label: &str, tooltip: &str) -> Response {
    let w = ui.available_width();
    let b = egui::Button::new(RichText::new(label).color(Color32::WHITE).strong())
        .fill(ACCENT)
        .stroke(Stroke::new(1.0, ACCENT))
        .min_size(Vec2::new(w, 32.0));
    tip(ui.add(b), tooltip)
}

pub fn button(ui: &mut Ui, label: &str, tooltip: &str) -> Response {
    tip(ui.add(egui::Button::new(label).min_size(Vec2::new(0.0, 30.0))), tooltip)
}

pub fn button_wide(ui: &mut Ui, label: &str, tooltip: &str) -> Response {
    let w = ui.available_width();
    tip(ui.add(egui::Button::new(label).min_size(Vec2::new(w, 30.0))), tooltip)
}

pub fn danger_button(ui: &mut Ui, label: &str, tooltip: &str) -> Response {
    tip(ui.add(egui::Button::new(RichText::new(label).color(DANGER)).min_size(Vec2::new(0.0, 30.0))), tooltip)
}

/// Small borderless button for icons like ⌖ or ×.
pub fn icon_button(ui: &mut Ui, icon: &str, tooltip: &str) -> Response {
    let b = egui::Button::new(RichText::new(icon).size(if icon.chars().count() > 1 { 12.5 } else { 16.0 }).color(TEXT)).frame(false).min_size(Vec2::new(26.0, 26.0));
    tip(ui.add(b), tooltip)
}

/// Section with a small uppercase title and generous spacing above.
pub fn section<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(GAP_LG - GAP);
    ui.label(RichText::new(title.to_uppercase()).size(11.0).color(MUTED).strong());
    ui.add_space(2.0);
    add(ui)
}

/// White card with a border; `selected` draws the accent ring.
pub fn card<R>(ui: &mut Ui, selected: bool, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    let stroke = if selected { Stroke::new(1.5, ACCENT) } else { Stroke::new(1.0, BORDER) };
    egui::Frame::new()
        .fill(Color32::WHITE)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
}

/// Soft grey inset box for secondary info (reports, logs).
pub fn inset<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(BG)
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Key/value rows aligned in two columns.
pub fn kv_table(ui: &mut Ui, id: &str, rows: &[(String, String)]) {
    egui::Grid::new(id).num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        for (k, v) in rows {
            ui.label(RichText::new(k).color(MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(v).monospace());
            });
            ui.end_row();
        }
    });
}

pub fn toggle(ui: &mut Ui, value: &mut bool, label: &str, tooltip: &str) -> Response {
    tip(ui.checkbox(value, label), tooltip)
}

pub fn number(ui: &mut Ui, value: &mut f64, range: std::ops::RangeInclusive<f64>, speed: f64, suffix: &str, tooltip: &str) -> Response {
    tip(ui.add(egui::DragValue::new(value).range(range).speed(speed).suffix(suffix)), tooltip)
}

pub fn slider(ui: &mut Ui, value: &mut f64, range: std::ops::RangeInclusive<f64>, tooltip: &str) -> Response {
    tip(ui.add(egui::Slider::new(value, range).show_value(false)), tooltip)
}

pub fn text_input(ui: &mut Ui, value: &mut String, hint: &str, tooltip: &str) -> Response {
    let w = ui.available_width();
    tip(ui.add(egui::TextEdit::singleline(value).hint_text(hint).desired_width(w)), tooltip)
}

pub fn text_area(ui: &mut Ui, value: &mut String, hint: &str, rows: usize, tooltip: &str) -> Response {
    let w = ui.available_width();
    tip(ui.add(egui::TextEdit::multiline(value).hint_text(hint).desired_width(w).desired_rows(rows)), tooltip)
}

/// Compact label + value pair on one line (status bars, card meta).
pub fn stat(ui: &mut Ui, value: &str, label: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(RichText::new(value).monospace());
        ui.label(RichText::new(label).color(MUTED));
    });
}

/// Segmented control (used for tabs and small enums).
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str, &str)]) -> bool {
    let mut changed = false;
    egui::Frame::new().fill(BG).corner_radius(CornerRadius::same(RADIUS)).inner_margin(Margin::same(3)).show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::new(2.0, 0.0);
        let n = options.len() as f32;
        let w = (ui.available_width() - 2.0 * (n - 1.0)) / n;
        ui.horizontal(|ui| {
            for (opt, label, tooltip) in options {
                let selected = *value == *opt;
                let text = if selected { RichText::new(*label).strong() } else { RichText::new(*label).color(MUTED) };
                let b = egui::Button::new(text)
                    .fill(if selected { Color32::WHITE } else { Color32::TRANSPARENT })
                    .stroke(if selected { Stroke::new(1.0, BORDER) } else { Stroke::NONE })
                    .min_size(Vec2::new(w, 26.0));
                if tip(ui.add(b), tooltip).clicked() && !selected {
                    *value = *opt;
                    changed = true;
                }
            }
        });
    });
    changed
}

pub fn dropdown<T: PartialEq + Copy>(ui: &mut Ui, id: &str, value: &mut T, options: &[(T, &str)], tooltip: &str) -> bool {
    let current = options.iter().find(|(v, _)| v == value).map(|(_, l)| *l).unwrap_or("—");
    let mut changed = false;
    let r = egui::ComboBox::from_id_salt(id).selected_text(current).width(ui.available_width()).show_ui(ui, |ui| {
        for (v, l) in options {
            if ui.selectable_value(value, *v, *l).changed() {
                changed = true;
            }
        }
    });
    tip(r.response, tooltip);
    changed
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Ok,
    Warn,
    Err,
}

pub fn notice(ui: &mut Ui, kind: NoticeKind, text: &str) {
    let (fill, fg) = match kind {
        NoticeKind::Ok => (OK_SOFT, OK),
        NoticeKind::Warn => (WARN_SOFT, WARN),
        NoticeKind::Err => (ERR_SOFT, DANGER),
    };
    egui::Frame::new().fill(fill).corner_radius(CornerRadius::same(RADIUS)).inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(text).color(fg));
    });
}

/// Color swatch: a short line for strokes, a square for fills.
pub fn swatch(ui: &mut Ui, color: Color32, is_fill: bool, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(16.0, 12.0), egui::Sense::hover());
    let p = ui.painter();
    if is_fill {
        p.rect_filled(rect.shrink2(Vec2::new(0.0, 1.0)), 2.0, color.gamma_multiply(0.55));
        p.rect_stroke(rect.shrink2(Vec2::new(0.0, 1.0)), 2.0, Stroke::new(1.0, color), StrokeKind::Inside);
    } else {
        let y = rect.center().y;
        p.line_segment([egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)], Stroke::new(width.clamp(1.5, 5.0), color));
    }
}

/// Hex "#rrggbb" <-> Color32 helpers shared with the model.
pub fn color_from_hex(hex: &str) -> Color32 {
    let h = hex.trim_start_matches('#');
    let p = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
    if h.len() >= 6 { Color32::from_rgb(p(0), p(2), p(4)) } else { Color32::GRAY }
}
pub fn color_to_hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// Color picker bound to a hex string.
pub fn color_picker(ui: &mut Ui, hex: &mut String, tooltip: &str) -> bool {
    let mut rgb = color_from_hex(hex);
    let r = tip(ui.color_edit_button_srgba(&mut rgb), tooltip);
    if r.changed() {
        *hex = color_to_hex(rgb);
        true
    } else {
        false
    }
}

pub fn empty_state(ui: &mut Ui, title: &str, hint: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(24.0);
        ui.label(RichText::new(title).strong().size(15.0));
        ui.add_space(4.0);
        ui.label(RichText::new(hint).color(MUTED));
        ui.add_space(24.0);
    });
}

pub fn muted(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.label(RichText::new(text.into()).color(MUTED))
}

pub fn heading(ui: &mut Ui, text: impl Into<WidgetText>) -> Response {
    ui.label(text.into())
}

/// Small "?" that explains something on hover. Use sparingly.
pub fn help(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new("?").color(MUTED).size(12.0)).sense(egui::Sense::hover())).on_hover_text(text);
}

/// Floating toast drawn over the map area.
pub fn toast(ctx: &egui::Context, anchor: egui::Rect, kind: NoticeKind, text: &str) {
    let (fill, fg) = match kind {
        NoticeKind::Ok => (Color32::from_rgb(0x11, 0x18, 0x27), Color32::WHITE),
        NoticeKind::Warn => (Color32::from_rgb(0xb4, 0x53, 0x09), Color32::WHITE),
        NoticeKind::Err => (DANGER, Color32::WHITE),
    };
    egui::Area::new(egui::Id::unique("toast"))
        .fixed_pos(egui::pos2(anchor.center().x, anchor.top() + 14.0))
        .pivot(egui::Align2::CENTER_TOP)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::new().fill(fill).corner_radius(CornerRadius::same(18)).inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
                ui.label(RichText::new(text).color(fg));
            });
        });
}

/// Rounded white overlay box for map chrome (legend, zoom buttons, scale bar).
pub fn overlay<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 240))
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .shadow(egui::epaint::Shadow { offset: [0, 1], blur: 6, spread: 0, color: Color32::from_black_alpha(20) })
        .show(ui, add)
        .inner
}
