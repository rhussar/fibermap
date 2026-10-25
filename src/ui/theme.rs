//! Visual theme: one place for colors, spacing and type. Every component reads from here.

use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, TextStyle, Visuals};

pub const BG: Color32 = Color32::from_rgb(0xf4, 0xf5, 0xf7);
pub const PANEL: Color32 = Color32::WHITE;
pub const BORDER: Color32 = Color32::from_rgb(0xe3, 0xe6, 0xea);
pub const TEXT: Color32 = Color32::from_rgb(0x1c, 0x20, 0x26);
pub const MUTED: Color32 = Color32::from_rgb(0x6b, 0x72, 0x80);
pub const ACCENT: Color32 = Color32::from_rgb(0x0f, 0x5f, 0xd7);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0x0b, 0x4f, 0xb5);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0xe8, 0xf0, 0xfe);
pub const DANGER: Color32 = Color32::from_rgb(0xc0, 0x39, 0x2b);
pub const OK: Color32 = Color32::from_rgb(0x15, 0x80, 0x3d);
pub const OK_SOFT: Color32 = Color32::from_rgb(0xdc, 0xfc, 0xe7);
pub const WARN: Color32 = Color32::from_rgb(0x9a, 0x34, 0x12);
pub const WARN_SOFT: Color32 = Color32::from_rgb(0xff, 0xf7, 0xed);
pub const ERR_SOFT: Color32 = Color32::from_rgb(0xfe, 0xf2, 0xf2);
pub const MAP_BG: [u8; 3] = [0xee, 0xf1, 0xf5];

pub const PAD: f32 = 16.0; // panel padding
pub const GAP: f32 = 8.0; // between widgets
pub const GAP_LG: f32 = 20.0; // between sections
pub const RADIUS: u8 = 6;
pub const SIDEBAR_W: f32 = 292.0;
pub const INSPECTOR_W: f32 = 312.0;

pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Light);
    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = egui::vec2(GAP, GAP);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.window_margin = Margin::same(PAD as i8);
    style.spacing.menu_margin = Margin::same(8);
    style.spacing.interact_size = egui::vec2(40.0, 26.0);
    style.spacing.slider_width = 140.0;
    style.spacing.text_edit_width = 220.0;
    style.spacing.indent = 18.0;
    style.spacing.combo_width = 140.0;
    style.text_styles = [
        (TextStyle::Heading, FontId::new(17.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(13.5, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(11.5, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
    ]
    .into();

    let mut v = Visuals::light();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::WHITE;
    v.faint_bg_color = BG;
    v.override_text_color = Some(TEXT);
    v.window_corner_radius = CornerRadius::same(10);
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.window_shadow = egui::epaint::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(28) };
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 2], blur: 10, spread: 0, color: Color32::from_black_alpha(24) };
    v.selection.bg_fill = ACCENT_SOFT;
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;

    let w = &mut v.widgets;
    for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        s.corner_radius = CornerRadius::same(RADIUS);
        s.fg_stroke = Stroke::new(1.0, TEXT);
    }
    w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    w.noninteractive.fg_stroke = Stroke::new(1.0, MUTED);
    w.inactive.bg_fill = Color32::from_rgb(0xe3, 0xe6, 0xea); // slider rails, checkbox boxes
    w.inactive.weak_bg_fill = Color32::WHITE;
    w.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    w.hovered.bg_fill = Color32::from_rgb(0xd5, 0xda, 0xe0);
    w.hovered.weak_bg_fill = Color32::from_rgb(0xf3, 0xf5, 0xf8);
    w.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0xc9, 0xcf, 0xd6));
    w.active.bg_fill = ACCENT_SOFT;
    w.active.weak_bg_fill = ACCENT_SOFT;
    w.active.bg_stroke = Stroke::new(1.0, ACCENT);
    w.open.bg_fill = Color32::WHITE;
    w.open.weak_bg_fill = Color32::WHITE;
    w.open.bg_stroke = Stroke::new(1.0, BORDER);
    style.visuals = v;
    ctx.set_style_of(egui::Theme::Light, style);
}

pub fn panel_frame_tight() -> egui::Frame {
    egui::Frame::new().fill(PANEL).inner_margin(Margin::symmetric(6, 12)).stroke(Stroke::NONE)
}

pub fn panel_frame() -> egui::Frame {
    egui::Frame::new().fill(PANEL).inner_margin(Margin::same(PAD as i8)).stroke(Stroke::NONE)
}
