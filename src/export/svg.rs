//! SVG export of route layers in a fitted equirectangular frame (for InDesign/Illustrator edits).

use crate::model::{Geometry, Layer};
use crate::model_iter::bounds;

pub fn write_svg(layers: &[&Layer], width: f64, height: f64) -> String {
    let geoms = layers.iter().flat_map(|l| l.features.iter().filter(|f| f.visible).map(|f| &*f.geometry));
    let b = bounds(geoms).unwrap_or([-125.0, 24.0, -66.0, 50.0]);
    let lat_scale = ((b[1] + b[3]) / 2.0).to_radians().cos().max(0.01);
    let w_deg = ((b[2] - b[0]) * lat_scale).max(1e-6);
    let h_deg = (b[3] - b[1]).max(1e-6);
    let pad = 0.04;
    let scale = ((width * (1.0 - 2.0 * pad)) / w_deg).min((height * (1.0 - 2.0 * pad)) / h_deg);
    let ox = (width - w_deg * scale) / 2.0;
    let oy = (height - h_deg * scale) / 2.0;
    let px = |c: [f64; 2]| -> (f64, f64) { (ox + (c[0] - b[0]) * lat_scale * scale, oy + (b[3] - c[1]) * scale) };
    let path = |c: &[[f64; 2]], close: bool| -> String {
        let mut s = String::new();
        for (i, p) in c.iter().enumerate() {
            let (x, y) = px(*p);
            s.push_str(&format!("{}{:.2} {:.2} ", if i == 0 { "M" } else { "L" }, x, y));
        }
        if close {
            s.push('Z');
        }
        s
    };
    let mut out = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">\n");
    for l in layers {
        out.push_str(&format!("<g id=\"layer-{}\" data-name=\"{}\">\n", l.id, esc(&l.name)));
        for f in l.features.iter().filter(|f| f.visible) {
            match &*f.geometry {
                Geometry::Point(c) => {
                    let (x, y) = px(*c);
                    out.push_str(&format!("<circle cx=\"{x:.2}\" cy=\"{y:.2}\" r=\"3\" fill=\"{}\"/>\n", f.style.stroke));
                }
                Geometry::Line(c) => out.push_str(&format!(
                    "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\n",
                    path(c, false),
                    f.style.stroke,
                    f.style.width
                )),
                Geometry::Polygon(rings) => {
                    let d: String = rings.iter().map(|r| path(r, true)).collect::<Vec<_>>().join(" ");
                    out.push_str(&format!(
                        "<path d=\"{d}\" fill-rule=\"evenodd\" fill=\"{}\" fill-opacity=\"{}\" stroke=\"{}\" stroke-width=\"{}\"/>\n",
                        f.style.fill, f.style.fill_opacity, f.style.stroke, f.style.width
                    ));
                }
            }
        }
        out.push_str("</g>\n");
    }
    out.push_str("</svg>\n");
    out
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}
