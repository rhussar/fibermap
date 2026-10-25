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

/// Visibility toggle drawn as an eye (open = shown, closed = hidden). Returns true when clicked.
pub fn eye_button(ui: &mut Ui, visible: bool, tooltip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(24.0, 22.0), egui::Sense::click());
    let resp = tip(resp, tooltip);
    let color = if visible { TEXT } else { MUTED };
    let p = ui.painter();
    let c = rect.center();
    let (w, h) = (8.0, 4.5);
    let stroke = Stroke::new(1.4, if resp.hovered() { ACCENT } else { color });
    if visible {
        // Almond outline plus pupil.
        let mut pts = Vec::with_capacity(32);
        for i in 0..=14 {
            let t = i as f32 / 14.0;
            let x = c.x - w + 2.0 * w * t;
            let y = c.y - h * (1.0 - (2.0 * t - 1.0).powi(2));
            pts.push(egui::pos2(x, y));
        }
        for i in (0..=14).rev() {
            let t = i as f32 / 14.0;
            let x = c.x - w + 2.0 * w * t;
            let y = c.y + h * (1.0 - (2.0 * t - 1.0).powi(2));
            pts.push(egui::pos2(x, y));
        }
        p.add(egui::Shape::closed_line(pts, stroke));
        p.circle_filled(c, 2.2, stroke.color);
    } else {
        // Closed lid: a single downward arc.
        let pts: Vec<egui::Pos2> = (0..=14)
            .map(|i| {
                let t = i as f32 / 14.0;
                egui::pos2(c.x - w + 2.0 * w * t, c.y - 1.0 + h * (1.0 - (2.0 * t - 1.0).powi(2)))
            })
            .collect();
        p.add(egui::Shape::line(pts, stroke));
    }
    resp.clicked()
}

/// Panel toggle: a small window outline with a pane on the left or right. `open` fills the pane.
pub fn panel_icon_button(ui: &mut Ui, right: bool, open: bool, tooltip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(30.0, 30.0), egui::Sense::click());
    let resp = tip(resp, tooltip);
    let color = if resp.hovered() { ACCENT } else { TEXT };
    let r = egui::Rect::from_center_size(rect.center(), Vec2::new(17.0, 13.0));
    let p = ui.painter();
    let x = if right { r.right() - 5.5 } else { r.left() + 5.5 };
    if open {
        let pane = if right { egui::Rect::from_min_max(egui::pos2(x, r.top()), r.max) } else { egui::Rect::from_min_max(r.min, egui::pos2(x, r.bottom())) };
        p.rect_filled(pane, 2.0, color.gamma_multiply(0.35));
    }
    p.rect_stroke(r, 2.0, Stroke::new(1.4, color), StrokeKind::Inside);
    p.line_segment([egui::pos2(x, r.top() + 1.0), egui::pos2(x, r.bottom() - 1.0)], Stroke::new(1.4, color));
    resp.clicked()
}

/// Small disclosure chevron (▸ / ▾) painted, since the bundled fonts lack the glyphs.
pub fn chevron(ui: &mut Ui, open: bool, tooltip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(16.0, 22.0), egui::Sense::click());
    let resp = tip(resp, tooltip);
    let c = rect.center();
    let color = if resp.hovered() { ACCENT } else { MUTED };
    let s = 3.5;
    let pts = if open { vec![egui::pos2(c.x - s, c.y - s * 0.5), egui::pos2(c.x + s, c.y - s * 0.5), egui::pos2(c.x, c.y + s * 0.6)] } else { vec![egui::pos2(c.x - s * 0.5, c.y - s), egui::pos2(c.x + s * 0.6, c.y), egui::pos2(c.x - s * 0.5, c.y + s)] };
    ui.painter().add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
    resp.clicked()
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

/// Like `overlay` with minimal padding, for icon-only chrome.
pub fn overlay_tight<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 240))
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(5, 4))
        .shadow(egui::epaint::Shadow { offset: [0, 1], blur: 6, spread: 0, color: Color32::from_black_alpha(20) })
        .show(ui, add)
        .inner
}

/// Overlay box with no padding, for a single button that fills it.
pub fn overlay_bare<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 240))
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(8))
        .shadow(egui::epaint::Shadow { offset: [0, 1], blur: 6, spread: 0, color: Color32::from_black_alpha(20) })
        .show(ui, add)
        .inner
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

/// Small filled circle (the bundled fonts have no bullet glyphs).
pub fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(8.0, 14.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 3.5, color);
}

pub fn notice_color(kind: NoticeKind) -> Color32 {
    match kind {
        NoticeKind::Ok => OK,
        NoticeKind::Warn => WARN,
        NoticeKind::Err => DANGER,
    }
}

/// Thin progress bar. `None` draws an indeterminate sliding segment.
pub fn progress_bar(ui: &mut Ui, fraction: Option<f32>, tooltip: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 5.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 2.5, BORDER);
    let fill = match fraction {
        Some(f) => egui::Rect::from_min_size(rect.min, Vec2::new(rect.width() * f.clamp(0.0, 1.0), rect.height())),
        None => {
            let t = ui.input(|i| i.time) as f32;
            let seg = rect.width() * 0.3;
            let x = rect.left() - seg + ((t * 0.8).fract()) * (rect.width() + seg);
            egui::Rect::from_min_max(egui::pos2(x.max(rect.left()), rect.top()), egui::pos2((x + seg).min(rect.right()), rect.bottom()))
        }
    };
    if fill.width() > 0.0 {
        p.rect_filled(fill, 2.5, ACCENT);
    }
    tip(r, tooltip)
}

/// Borderless chevron that points up when `open` is false (click to expand) and down when true.
pub fn chevron_button(ui: &mut Ui, open: bool, tooltip: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), egui::Sense::click());
    if r.hovered() {
        ui.painter().rect_filled(rect, RADIUS, BG);
    }
    let c = rect.center();
    let (dx, dy) = (4.5, if open { 2.5 } else { -2.5 });
    let pts = [egui::pos2(c.x - dx, c.y - dy), egui::pos2(c.x, c.y + dy), egui::pos2(c.x + dx, c.y - dy)];
    ui.painter().line(pts.to_vec(), Stroke::new(1.6, TEXT));
    tip(r, tooltip)
}

/// Rounded count chip, e.g. unseen errors.
pub fn badge(ui: &mut Ui, n: usize, color: Color32, tooltip: &str) -> Response {
    let r = egui::Frame::new()
        .fill(color)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(6, 1))
        .show(ui, |ui| ui.label(RichText::new(n.to_string()).size(11.0).color(Color32::WHITE).strong()))
        .response;
    tip(r, tooltip)
}

/// A running job: label and elapsed time, the current stage, and a progress bar.
pub fn job_row(ui: &mut Ui, label: &str, stage: &str, fraction: Option<f32>, elapsed: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        dot(ui, ACCENT);
        ui.label(RichText::new(label).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let pct = fraction.map(|f| format!("{:.0}%  ", f * 100.0)).unwrap_or_default();
            ui.label(RichText::new(format!("{pct}{elapsed}")).monospace().color(MUTED));
        });
    });
    if !stage.is_empty() {
        ui.add(egui::Label::new(RichText::new(stage).color(MUTED).small()).truncate());
    }
    progress_bar(ui, fraction, if fraction.is_some() { "" } else { "Working; size not known yet" });
}

/// One finished event in the activity log.
pub fn log_row(ui: &mut Ui, kind: NoticeKind, text: &str, meta: &str, meta_tip: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        dot(ui, notice_color(kind));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.add(egui::Label::new(RichText::new(text).color(if kind == NoticeKind::Err { DANGER } else { TEXT })).wrap());
            tip(ui.label(RichText::new(meta).small().color(MUTED)), meta_tip);
        });
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HistoryState {
    /// Undone edits that redo would bring back.
    Undone,
    Current,
    Done,
}

/// Clickable row in the undo history.
pub fn history_row(ui: &mut Ui, label: &str, meta: &str, state: HistoryState, tooltip: &str) -> Response {
    let w = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(Vec2::new(w, 28.0), egui::Sense::click());
    let p = ui.painter();
    if state == HistoryState::Current {
        p.rect_filled(rect, RADIUS, ACCENT_SOFT);
    } else if r.hovered() {
        p.rect_filled(rect, RADIUS, BG);
    }
    let (text_c, dot_c) = match state {
        HistoryState::Undone => (MUTED, BORDER),
        HistoryState::Current => (TEXT, ACCENT),
        HistoryState::Done => (TEXT, MUTED),
    };
    p.circle_filled(egui::pos2(rect.left() + 10.0, rect.center().y), 3.5, dot_c);
    let body = egui::TextStyle::Body.resolve(ui.style());
    let small = egui::TextStyle::Small.resolve(ui.style());
    let meta_g = p.layout_no_wrap(meta.to_string(), small, MUTED);
    let max_label = (rect.width() - 30.0 - meta_g.size().x - 10.0).max(20.0);
    let mut job = egui::text::LayoutJob::simple_singleline(label.to_string(), body, text_c);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_label);
    let label_g = p.layout_job(job);
    p.galley(egui::pos2(rect.left() + 22.0, rect.center().y - label_g.size().y / 2.0), label_g, text_c);
    p.galley(egui::pos2(rect.right() - 8.0 - meta_g.size().x, rect.center().y - meta_g.size().y / 2.0), meta_g, MUTED);
    let r = if state == HistoryState::Current { r } else { r.on_hover_cursor(egui::CursorIcon::PointingHand) };
    tip(r, tooltip)
}

/// Button with a separate ▾ part that opens a menu. Returns (main part, arrow part) responses;
/// attach the menu to the arrow part with `egui::Popup::menu`.
pub fn split_button(ui: &mut Ui, label: &str, tooltip: &str, menu_tooltip: &str) -> (Response, Response) {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, TEXT);
    let main_w = galley.size().x + 24.0;
    let arrow_w = 24.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(main_w + arrow_w, 30.0), egui::Sense::hover());
    let main_rect = egui::Rect::from_min_size(rect.min, Vec2::new(main_w, rect.height()));
    let arrow_rect = egui::Rect::from_min_max(egui::pos2(main_rect.right(), rect.top()), rect.max);
    let main = ui.interact(main_rect, egui::Id::unique(("split", label, "main")), egui::Sense::click());
    let arrow = ui.interact(arrow_rect, split_menu_button_id(label), egui::Sense::click());
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&arrow));
    let p = ui.painter();
    let w = &ui.visuals().widgets;
    let r = RADIUS;
    p.rect_filled(rect, r, w.inactive.weak_bg_fill);
    if main.hovered() {
        p.rect_filled(main_rect, CornerRadius { nw: r, sw: r, ne: 0, se: 0 }, w.hovered.weak_bg_fill);
    }
    if arrow.hovered() || open {
        p.rect_filled(arrow_rect, CornerRadius { nw: 0, sw: 0, ne: r, se: r }, w.hovered.weak_bg_fill);
    }
    p.rect_stroke(rect, r, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    p.line_segment([egui::pos2(arrow_rect.left(), rect.top() + 6.0), egui::pos2(arrow_rect.left(), rect.bottom() - 6.0)], Stroke::new(1.0, BORDER));
    p.galley(main_rect.center() - galley.size() / 2.0, galley, TEXT);
    let c = arrow_rect.center();
    p.line(vec![egui::pos2(c.x - 3.5, c.y - 1.5), egui::pos2(c.x, c.y + 2.0), egui::pos2(c.x + 3.5, c.y - 1.5)], Stroke::new(1.5, TEXT));
    (tip(main, tooltip), tip(arrow, menu_tooltip))
}

/// Stable id of a split button's ▾ part; its menu is `egui::Popup::default_response_id` of this.
pub fn split_menu_button_id(label: &str) -> egui::Id {
    egui::Id::unique(("split", label, "menu"))
}

/// Undo (`back`) or redo arrow: a hooked arrow painted, since the fonts lack ↶ ↷.
pub fn undo_arrow_button(ui: &mut Ui, back: bool, enabled: bool, tooltip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(30.0, 30.0), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    let resp = tip(resp, tooltip);
    let color = if !enabled { BORDER } else if resp.hovered() { ACCENT } else { TEXT };
    if enabled && resp.hovered() {
        ui.painter().rect_filled(rect, RADIUS, BG);
    }
    let c = rect.center();
    let s = if back { 1.0 } else { -1.0 };
    // Arrowhead at the top pointing away from the hook; hook on the far side curving back down.
    let top = c.y - 3.5;
    let bottom = c.y + 5.0;
    let tip_x = c.x - 6.5 * s;
    let hook_x = c.x + 2.5 * s;
    let rad = (bottom - top) / 2.0;
    let mut pts = vec![egui::pos2(tip_x, top)];
    for i in 0..=12 {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 12.0;
        pts.push(egui::pos2(hook_x + s * rad * a.cos(), top + rad + rad * a.sin()));
    }
    pts.push(egui::pos2(c.x - 3.0 * s, bottom));
    let p = ui.painter();
    p.line(pts, Stroke::new(1.6, color));
    p.line(vec![egui::pos2(tip_x + 3.5 * s, top - 3.5), egui::pos2(tip_x, top), egui::pos2(tip_x + 3.5 * s, top + 3.5)], Stroke::new(1.6, color));
    resp
}

/// Small circled "i" that shows `text` on hover.
pub fn info_icon(ui: &mut Ui, text: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(20.0, 20.0), egui::Sense::hover());
    let color = if resp.hovered() { ACCENT } else { MUTED };
    let c = rect.center();
    let p = ui.painter();
    p.circle_stroke(c, 7.0, Stroke::new(1.3, color));
    p.circle_filled(egui::pos2(c.x, c.y - 3.3), 1.1, color);
    p.line_segment([egui::pos2(c.x, c.y - 1.0), egui::pos2(c.x, c.y + 3.8)], Stroke::new(1.5, color));
    resp.on_hover_text(text)
}

/// Bold label heading a group of items inside a menu.
pub fn menu_heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(11.5).color(MUTED).strong());
}

/// "•••" menu button with the dots painted at its exact center; the whole box is clickable.
pub fn dots_button(ui: &mut Ui, id: egui::Id, size: Vec2, tooltip: &str) -> Response {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let resp = ui.interact(rect, id, egui::Sense::click());
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let color = if resp.hovered() || open { ACCENT } else { TEXT };
    if resp.hovered() || open {
        ui.painter().rect_filled(rect.shrink(2.0), RADIUS, BG);
    }
    let c = rect.center();
    for dx in [-5.0, 0.0, 5.0] {
        ui.painter().circle_filled(egui::pos2(c.x + dx, c.y), 1.6, color);
    }
    tip(resp, tooltip)
}

/// What the status-bar zoom control asked for.
pub enum ZoomCmd {
    In,
    Out,
    Fit,
    /// Drag on the slider: the new zoom level.
    Set(f64),
}

/// Excel-style zoom control for the status bar: Fit, −, slider, +, and the zoom as a percentage.
pub fn zoom_bar(ui: &mut Ui, zoom: f64, range: std::ops::RangeInclusive<f64>, label: &str, can_fit: bool) -> Option<ZoomCmd> {
    let mut cmd = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.spacing_mut().interact_size.y = 18.0;
        ui.spacing_mut().slider_width = 110.0;
        // Right-to-left: the percentage sits at the end, as in Excel.
        ui.add_sized(Vec2::new(52.0, 18.0), egui::Label::new(RichText::new(label).color(MUTED)))
            .on_hover_text("Zoom, relative to the view that fits every layer (100%)");
        if small_icon_button(ui, "+", "Zoom in  (scroll or pinch also works)").clicked() {
            cmd = Some(ZoomCmd::In);
        }
        let mut z = zoom;
        if tip(ui.add(egui::Slider::new(&mut z, range).show_value(false)), "Drag to zoom").changed() {
            cmd = Some(ZoomCmd::Set(z));
        }
        if small_icon_button(ui, "−", "Zoom out").clicked() {
            cmd = Some(ZoomCmd::Out);
        }
        ui.add_space(4.0);
        let fit = ui.add_enabled(can_fit, egui::Button::new(RichText::new("Fit").size(12.0)).frame(false).min_size(Vec2::new(28.0, 18.0)));
        if fit.on_hover_text("Fit every layer in the window").clicked() {
            cmd = Some(ZoomCmd::Fit);
        }
    });
    cmd
}

/// Compact frameless button for dense rows like the status bar.
pub fn small_icon_button(ui: &mut Ui, icon: &str, tooltip: &str) -> Response {
    let b = egui::Button::new(RichText::new(icon).size(14.0).color(TEXT)).frame(false).min_size(Vec2::new(18.0, 18.0));
    tip(ui.add(b), tooltip)
}
