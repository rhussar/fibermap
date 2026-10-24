//! CIM-ready PDF: rendered map PNG plus title, legend, scale bar, north arrow, and source note.

use crate::error::{FmError, Result};
use printpdf::path::{PaintMode, WindingOrder};
use printpdf::*;

fn mm(v: f64) -> Mm {
    Mm(v as f32)
}
use serde::{Deserialize, Serialize};
use std::io::BufWriter;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegendEntry {
    pub label: String,
    pub color: String,
    pub width: f32,
    pub is_fill: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfLayout {
    pub title: String,
    pub subtitle: String,
    pub source_note: String,
    /// "slide" (16:9, 13.333x7.5 in) or "letter" (11x8.5 in landscape).
    pub page: String,
    pub legend: Vec<LegendEntry>,
    /// Meters represented by `scale_bar_px` pixels of the PNG at its native size.
    pub meters_per_pixel: f64,
    pub png_width_px: u32,
    pub png_height_px: u32,
}

fn hex_rgb(hex: &str) -> Color {
    let h = hex.trim_start_matches('#');
    let p = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0) as f32 / 255.0;
    Color::Rgb(Rgb::new(p(0), p(2), p(4), None))
}

pub fn write_pdf(png: &[u8], layout: &PdfLayout, path: &std::path::Path) -> Result<()> {
    let (pw, ph) = if layout.page == "letter" { (279.4, 215.9) } else { (338.667, 190.5) };
    let (doc, page, layer) = PdfDocument::new(&layout.title, mm(pw), mm(ph), "Map");
    // Strip identifying metadata: producer/creator are the app, no author.
    let doc = doc.with_creator("FiberMap").with_producer("FiberMap").with_author("");
    let l = doc.get_page(page).get_layer(layer);
    let font = doc.add_builtin_font(BuiltinFont::Helvetica).map_err(|e| FmError::Other(e.to_string()))?;
    let bold = doc.add_builtin_font(BuiltinFont::HelveticaBold).map_err(|e| FmError::Other(e.to_string()))?;

    let margin = 10.0;
    let legend_w = if layout.legend.is_empty() { 0.0 } else { 55.0 };
    let title_h = 18.0;
    let map_x = margin;
    let map_y = margin + 8.0;
    let map_w = pw - 2.0 * margin - legend_w - if legend_w > 0.0 { 5.0 } else { 0.0 };
    let map_h = ph - map_y - title_h - margin;

    // Title.
    l.use_text(&layout.title, 18.0, mm(margin), mm(ph - margin - 6.0), &bold);
    if !layout.subtitle.is_empty() {
        l.use_text(&layout.subtitle, 10.0, mm(margin), mm(ph - margin - 12.0), &font);
    }

    // Map image, fitted inside the map box.
    let img = ::image::load_from_memory_with_format(png, ::image::ImageFormat::Png).map_err(|e| FmError::Other(e.to_string()))?;
    let (iw, ih) = (img.width() as f64, img.height() as f64);
    let fit = (map_w / iw).min(map_h / ih); // mm per px
    let draw_w = iw * fit;
    let draw_h = ih * fit;
    let dpi = 25.4 / fit;
    let pdf_img = Image::from_dynamic_image(&img);
    pdf_img.add_to_layer(
        l.clone(),
        ImageTransform { translate_x: Some(mm(map_x)), translate_y: Some(mm(map_y + (map_h - draw_h))), dpi: Some(dpi as f32), ..Default::default() },
    );

    // Scale bar: pick a round distance that fits ~20% of map width.
    if layout.meters_per_pixel > 0.0 {
        let mm_per_m = fit / layout.meters_per_pixel;
        let target_mm = draw_w * 0.2;
        let miles = [0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0];
        let pick = miles.iter().copied().filter(|m| m * 1609.344 * mm_per_m <= target_mm).last().unwrap_or(0.5);
        let bar_mm = pick * 1609.344 * mm_per_m;
        let (bx, by) = (map_x + 4.0, map_y + 4.0);
        l.set_outline_color(Color::Rgb(Rgb::new(0.1, 0.1, 0.1, None)));
        l.set_outline_thickness(1.5);
        l.add_line(Line { points: vec![(Point::new(mm(bx), mm(by)), false), (Point::new(mm(bx + bar_mm), mm(by)), false)], is_closed: false });
        l.add_line(Line { points: vec![(Point::new(mm(bx), mm(by - 1.0)), false), (Point::new(mm(bx), mm(by + 1.0)), false)], is_closed: false });
        l.add_line(Line { points: vec![(Point::new(mm(bx + bar_mm), mm(by - 1.0)), false), (Point::new(mm(bx + bar_mm), mm(by + 1.0)), false)], is_closed: false });
        l.set_fill_color(Color::Rgb(Rgb::new(0.1, 0.1, 0.1, None)));
        l.use_text(format!("{} mi", if pick < 1.0 { format!("{pick}") } else { format!("{}", pick as u32) }), 8.0, mm(bx), mm(by + 2.0), &font);
    }

    // North arrow (top-right of map).
    let (nx, ny) = (map_x + draw_w - 8.0, map_y + map_h - 14.0);
    l.set_fill_color(Color::Rgb(Rgb::new(0.1, 0.1, 0.1, None)));
    l.add_polygon(Polygon {
        rings: vec![vec![(Point::new(mm(nx), mm(ny + 8.0)), false), (Point::new(mm(nx - 2.5), mm(ny)), false), (Point::new(mm(nx), mm(ny + 2.0)), false), (Point::new(mm(nx + 2.5), mm(ny)), false)]],
        mode: PaintMode::Fill,
        winding_order: WindingOrder::NonZero,
    });
    l.use_text("N", 8.0, mm(nx - 1.4), mm(ny + 9.5), &bold);

    // Legend.
    if legend_w > 0.0 {
        let lx = map_x + map_w + 5.0;
        let mut ly = map_y + map_h - 6.0;
        l.use_text("Legend", 10.0, mm(lx), mm(ly), &bold);
        ly -= 7.0;
        for e in &layout.legend {
            if e.is_fill {
                l.set_fill_color(hex_rgb(&e.color));
                l.add_polygon(Polygon {
                    rings: vec![vec![(Point::new(mm(lx), mm(ly - 1.0)), false), (Point::new(mm(lx + 8.0), mm(ly - 1.0)), false), (Point::new(mm(lx + 8.0), mm(ly + 3.0)), false), (Point::new(mm(lx), mm(ly + 3.0)), false)]],
                    mode: PaintMode::Fill,
                    winding_order: WindingOrder::NonZero,
                });
            } else {
                l.set_outline_color(hex_rgb(&e.color));
                l.set_outline_thickness(e.width.max(0.5));
                l.add_line(Line { points: vec![(Point::new(mm(lx), mm(ly + 1.0)), false), (Point::new(mm(lx + 8.0), mm(ly + 1.0)), false)], is_closed: false });
            }
            l.set_fill_color(Color::Rgb(Rgb::new(0.1, 0.1, 0.1, None)));
            l.use_text(&e.label, 8.0, mm(lx + 10.0), mm(ly), &font);
            ly -= 6.0;
        }
    }

    // Source note.
    l.set_fill_color(Color::Rgb(Rgb::new(0.35, 0.35, 0.35, None)));
    l.use_text(&layout.source_note, 7.0, mm(margin), mm(margin), &font);

    let file = std::fs::File::create(path)?;
    doc.save(&mut BufWriter::new(file)).map_err(|e| FmError::Other(e.to_string()))?;
    Ok(())
}
