//! CIM-ready PDF: the rendered map plus title, legend, scale bar, north arrow and source note.
//!
//! This is a small, self-contained PDF 1.4 writer (no PDF library): one page, one Flate-compressed
//! RGB image, the standard Helvetica fonts (no font embedding), a few vector shapes. Everything it
//! emits is listed in this file, which keeps the export auditable: no metadata beyond the title and
//! the producer string, no author, no timestamps, no embedded files.

use crate::error::{FmError, Result};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::io::Write as _;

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
    /// Ground meters per pixel of the PNG at its native size.
    pub meters_per_pixel: f64,
    pub png_width_px: u32,
    pub png_height_px: u32,
}

const PT_PER_MM: f64 = 72.0 / 25.4;

fn rgb(hex: &str) -> (f64, f64, f64) {
    let h = hex.trim_start_matches('#');
    let p = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0) as f64 / 255.0;
    (p(0), p(2), p(4))
}

/// Escape text for a PDF literal string. Non-Latin-1 characters become '?' (standard fonts only).
fn pdf_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('(');
    for ch in s.chars() {
        match ch {
            '(' | ')' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            '\n' | '\r' => out.push(' '),
            c if (c as u32) < 128 => out.push(c),
            c if (c as u32) < 256 => {
                let _ = write!(out, "\\{:03o}", c as u32);
            }
            _ => out.push('?'),
        }
    }
    out.push(')');
    out
}

/// Approximate Helvetica text width in points (average glyph 0.52 em). Used only for layout.
fn text_width(s: &str, size: f64) -> f64 {
    s.chars().count() as f64 * size * 0.52
}

struct Content {
    s: String,
}

impl Content {
    fn new() -> Self {
        Content { s: String::with_capacity(4096) }
    }
    fn text(&mut self, font: &str, size: f64, x: f64, y: f64, gray: f64, s: &str) {
        let _ = writeln!(self.s, "BT /{font} {size} Tf {gray} g {x:.2} {y:.2} Td {} Tj ET", pdf_text(s));
    }
    fn line(&mut self, pts: &[(f64, f64)], width: f64, (r, g, b): (f64, f64, f64)) {
        if pts.len() < 2 {
            return;
        }
        let _ = write!(self.s, "{r:.3} {g:.3} {b:.3} RG {width:.2} w 1 J 1 j {:.2} {:.2} m", pts[0].0, pts[0].1);
        for p in &pts[1..] {
            let _ = write!(self.s, " {:.2} {:.2} l", p.0, p.1);
        }
        self.s.push_str(" S\n");
    }
    fn fill_poly(&mut self, pts: &[(f64, f64)], (r, g, b): (f64, f64, f64)) {
        if pts.len() < 3 {
            return;
        }
        let _ = write!(self.s, "{r:.3} {g:.3} {b:.3} rg {:.2} {:.2} m", pts[0].0, pts[0].1);
        for p in &pts[1..] {
            let _ = write!(self.s, " {:.2} {:.2} l", p.0, p.1);
        }
        self.s.push_str(" h f\n");
    }
    fn image(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let _ = writeln!(self.s, "q {w:.2} 0 0 {h:.2} {x:.2} {y:.2} cm /Im1 Do Q");
    }
}

pub fn write_pdf(png: &[u8], layout: &PdfLayout, path: &std::path::Path) -> Result<()> {
    let (pw_mm, ph_mm) = if layout.page == "letter" { (279.4, 215.9) } else { (338.667, 190.5) };
    let (pw, ph) = (pw_mm * PT_PER_MM, ph_mm * PT_PER_MM);
    let mm = |v: f64| v * PT_PER_MM;

    // Decode the PNG to raw RGB and Flate-compress it for the image XObject.
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png).map_err(|e| FmError::Other(e.to_string()))?.to_rgb8();
    let (iw, ih) = (img.width(), img.height());
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(img.as_raw())?;
    let image_data = enc.finish()?;

    // Layout in points, origin bottom-left (PDF convention).
    let margin = mm(10.0);
    let legend_w = if layout.legend.is_empty() { 0.0 } else { mm(55.0) };
    let title_h = mm(18.0);
    let map_x = margin;
    let map_y = margin + mm(8.0);
    let map_w = pw - 2.0 * margin - legend_w - if legend_w > 0.0 { mm(5.0) } else { 0.0 };
    let map_h = ph - map_y - title_h - margin;
    let fit = (map_w / iw as f64).min(map_h / ih as f64); // points per image pixel
    let draw_w = iw as f64 * fit;
    let draw_h = ih as f64 * fit;
    let dark = 0.1;

    let mut c = Content::new();
    c.text("F2", 18.0, margin, ph - margin - mm(6.0), dark, &layout.title);
    if !layout.subtitle.is_empty() {
        c.text("F1", 10.0, margin, ph - margin - mm(12.0), 0.35, &layout.subtitle);
    }
    let img_y = map_y + (map_h - draw_h);
    c.image(map_x, img_y, draw_w, draw_h);

    // Scale bar: a round number of miles that fits about 20% of the map width.
    if layout.meters_per_pixel > 0.0 {
        let pt_per_m = fit / layout.meters_per_pixel;
        let target = draw_w * 0.2;
        let miles = [0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0];
        let pick = miles.iter().copied().rev().find(|m| m * 1609.344 * pt_per_m <= target).unwrap_or(0.5);
        let bar = pick * 1609.344 * pt_per_m;
        let (bx, by) = (map_x + mm(4.0), img_y + mm(4.0));
        c.fill_poly(&[(bx - 3.0, by - 6.0), (bx + bar + 3.0, by - 6.0), (bx + bar + 3.0, by + 14.0), (bx - 3.0, by + 14.0)], (1.0, 1.0, 1.0));
        c.line(&[(bx, by), (bx + bar, by)], 1.5, (dark, dark, dark));
        c.line(&[(bx, by - 3.0), (bx, by + 3.0)], 1.5, (dark, dark, dark));
        c.line(&[(bx + bar, by - 3.0), (bx + bar, by + 3.0)], 1.5, (dark, dark, dark));
        let label = if pick < 1.0 { format!("{pick} mi") } else { format!("{} mi", pick as u32) };
        c.text("F1", 8.0, bx, by + mm(2.0), dark, &label);
    }

    // North arrow, top-right of the map.
    let (nx, ny) = (map_x + draw_w - mm(8.0), img_y + draw_h - mm(14.0));
    c.fill_poly(&[(nx, ny + mm(8.0)), (nx - mm(2.5), ny), (nx, ny + mm(2.0)), (nx + mm(2.5), ny)], (dark, dark, dark));
    c.text("F2", 8.0, nx - 2.8, ny + mm(9.5), dark, "N");

    // Legend.
    if legend_w > 0.0 {
        let lx = map_x + map_w + mm(5.0);
        let mut ly = map_y + map_h - mm(6.0);
        c.text("F2", 10.0, lx, ly, dark, "Legend");
        ly -= mm(7.0);
        for e in &layout.legend {
            let col = rgb(&e.color);
            if e.is_fill {
                c.fill_poly(&[(lx, ly - 3.0), (lx + mm(8.0), ly - 3.0), (lx + mm(8.0), ly + 8.0), (lx, ly + 8.0)], col);
            } else {
                c.line(&[(lx, ly + 3.0), (lx + mm(8.0), ly + 3.0)], (e.width as f64).max(0.5), col);
            }
            c.text("F1", 8.0, lx + mm(10.0), ly, dark, &e.label);
            ly -= mm(6.0);
        }
    }

    // Source note.
    c.text("F1", 7.0, margin, margin, 0.35, &layout.source_note);
    let _ = text_width; // reserved for right-aligned text in later layouts

    // ---- Assemble the file. Objects: 1 catalog, 2 pages, 3 page, 4 content, 5 image, 6 F1, 7 F2, 8 info.
    let mut out: Vec<u8> = Vec::with_capacity(image_data.len() + 4096);
    let mut offsets: Vec<usize> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let obj = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &[u8]| {
        offsets.push(out.len());
        let n = offsets.len();
        let _ = writeln!(out, "{n} 0 obj");
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    obj(&mut out, &mut offsets, b"<< /Type /Catalog /Pages 2 0 R >>");
    obj(&mut out, &mut offsets, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    obj(
        &mut out,
        &mut offsets,
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Contents 4 0 R /Resources << /Font << /F1 6 0 R /F2 7 0 R >> /XObject << /Im1 5 0 R >> >> >>").as_bytes(),
    );
    let mut content = format!("<< /Length {} >>\nstream\n", c.s.len()).into_bytes();
    content.extend_from_slice(c.s.as_bytes());
    content.extend_from_slice(b"\nendstream");
    obj(&mut out, &mut offsets, &content);
    let mut image_obj = format!("<< /Type /XObject /Subtype /Image /Width {iw} /Height {ih} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n", image_data.len()).into_bytes();
    image_obj.extend_from_slice(&image_data);
    image_obj.extend_from_slice(b"\nendstream");
    obj(&mut out, &mut offsets, &image_obj);
    obj(&mut out, &mut offsets, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>");
    obj(&mut out, &mut offsets, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>");
    obj(&mut out, &mut offsets, format!("<< /Title {} /Producer (FiberMap) >>", pdf_text(&layout.title)).as_bytes());

    let xref = out.len();
    let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1);
    for o in &offsets {
        let _ = writeln!(out, "{o:010} 00000 n ");
    }
    let _ = write!(out, "trailer\n<< /Size {} /Root 1 0 R /Info 8 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1);
    std::fs::write(path, out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_valid_single_page_pdf() {
        let mut png = Vec::new();
        image::DynamicImage::new_rgb8(32, 18).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let layout = PdfLayout { title: "Deal (test)".into(), subtitle: "sub".into(), source_note: "src".into(), page: "slide".into(), legend: vec![LegendEntry { label: "Long haul".into(), color: "#d62828".into(), width: 3.0, is_fill: false }], meters_per_pixel: 100.0, png_width_px: 32, png_height_px: 18 };
        let p = std::env::temp_dir().join(format!("fm-pdf-{}.pdf", std::process::id()));
        write_pdf(&png, &layout, &p).unwrap();
        let bytes = std::fs::read(&p).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(text.contains("/Type /Catalog") && text.contains("/Im1 Do") && text.contains("Deal \\(test\\)"));
        assert!(text.trim_end().ends_with("%%EOF"));
        // Cross-reference offsets must point at "N 0 obj".
        let xref_at: usize = text.rsplit("startxref\n").next().unwrap().trim().split('\n').next().unwrap().parse().unwrap();
        assert!(bytes[xref_at..].starts_with(b"xref"));
        assert!(!text.contains("/Author") && !text.contains("CreationDate"));
        std::fs::remove_file(p).ok();
    }
}
