//! Clean KML/KMZ writer.

use crate::error::Result;
use crate::model::{Geometry, Layer, Style};
use std::collections::BTreeMap;
use std::io::Write;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// `#rrggbb` + alpha → KML `aabbggrr`.
fn kml_color(hex: &str, alpha: f32) -> String {
    let h = hex.trim_start_matches('#');
    if h.len() != 6 {
        return "ff000000".into();
    }
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("{a:02x}{}{}{}", &h[4..6], &h[2..4], &h[0..2])
}

fn style_key(s: &Style) -> String {
    format!("s_{}_{}_{}_{}", s.stroke.trim_start_matches('#'), (s.width * 10.0) as u32, s.fill.trim_start_matches('#'), (s.fill_opacity * 100.0) as u32)
}

fn coords(c: &[[f64; 2]]) -> String {
    c.iter().map(|p| format!("{:.7},{:.7},0", p[0], p[1])).collect::<Vec<_>>().join(" ")
}

pub fn write_kml(layers: &[&Layer], doc_name: &str) -> String {
    let mut styles: BTreeMap<String, Style> = BTreeMap::new();
    for l in layers {
        for f in &l.features {
            styles.entry(style_key(&f.style)).or_insert_with(|| (*f.style).clone());
        }
    }
    let mut out = String::with_capacity(1 << 16);
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<kml xmlns=\"http://www.opengis.net/kml/2.2\">\n<Document>\n");
    out.push_str(&format!("<name>{}</name>\n", esc(doc_name)));
    for (k, s) in &styles {
        out.push_str(&format!(
            "<Style id=\"{k}\"><LineStyle><color>{}</color><width>{}</width></LineStyle><PolyStyle><color>{}</color><fill>{}</fill></PolyStyle></Style>\n",
            kml_color(&s.stroke, 1.0),
            s.width,
            kml_color(&s.fill, s.fill_opacity),
            if s.fill_opacity > 0.0 { 1 } else { 0 }
        ));
    }
    for l in layers {
        out.push_str(&format!("<Folder><name>{}</name>\n", esc(&l.name)));
        // Group by folder path to preserve structure.
        let mut by_folder: BTreeMap<&str, Vec<&crate::model::Feature>> = BTreeMap::new();
        for f in l.features.iter().filter(|f| f.visible) {
            by_folder.entry(&*f.folder).or_default().push(f);
        }
        for (folder, fs) in by_folder {
            let nested = !folder.is_empty();
            if nested {
                out.push_str(&format!("<Folder><name>{}</name>\n", esc(folder)));
            }
            for f in fs {
                out.push_str(&format!("<Placemark><name>{}</name><styleUrl>#{}</styleUrl>", esc(&f.name), style_key(&f.style)));
                match &*f.geometry {
                    Geometry::Point(c) => out.push_str(&format!("<Point><coordinates>{}</coordinates></Point>", coords(&[*c]))),
                    Geometry::Line(c) => out.push_str(&format!("<LineString><tessellate>1</tessellate><coordinates>{}</coordinates></LineString>", coords(c))),
                    Geometry::Polygon(rings) => {
                        out.push_str("<Polygon>");
                        for (i, r) in rings.iter().enumerate() {
                            let tag = if i == 0 { "outerBoundaryIs" } else { "innerBoundaryIs" };
                            out.push_str(&format!("<{tag}><LinearRing><coordinates>{}</coordinates></LinearRing></{tag}>", coords(r)));
                        }
                        out.push_str("</Polygon>");
                    }
                }
                out.push_str("</Placemark>\n");
            }
            if nested {
                out.push_str("</Folder>\n");
            }
        }
        out.push_str("</Folder>\n");
    }
    out.push_str("</Document>\n</kml>\n");
    out
}

pub fn write_kmz(layers: &[&Layer], doc_name: &str, path: &std::path::Path) -> Result<()> {
    let kml = write_kml(layers, doc_name);
    let file = std::fs::File::create(path)?;
    let mut w = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    w.start_file("doc.kml", opts)?;
    w.write_all(kml.as_bytes())?;
    w.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Feature, RouteClass};

    #[test]
    fn roundtrip_through_parser_strips_nothing_needed() {
        let l = Layer {
            id: 1,
            name: "L".into(),
            source: "/secret/path/file.kmz".into(),
            visible: true,
            features: vec![Feature { id: 2, name: "A & B".into(), folder: "Long Haul".into(), class: RouteClass::LongHaul, geometry: Geometry::Line(vec![[-97.0, 32.0], [-96.0, 33.0]]).into(), style: Style::default().into(), visible: true }],
        };
        let kml = write_kml(&[&l], "Deal");
        assert!(!kml.contains("/secret/path"));
        assert!(!kml.contains("ExtendedData"));
        let (fs, _) = crate::kml::parse_kml(kml.as_bytes()).unwrap();
        assert_eq!(fs.len(), 1);
        assert_eq!(&*fs[0].name, "A & B");
        assert_eq!(fs[0].style.stroke, Style::default().stroke);
    }

    #[test]
    fn color_roundtrip() {
        assert_eq!(kml_color("#ff6600", 1.0), "ff0066ff");
    }
}
