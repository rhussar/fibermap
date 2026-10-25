//! Basemap themes. Muted so fiber layers stay the loudest thing on the map; rail and interstate
//! rights-of-way (where most long-haul fiber runs) are always legible.

use super::{Feature, Kind};
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Theme {
    /// Light, print-friendly. The CIM default.
    #[default]
    Light,
    /// Dark "network operations" look.
    Dark,
    /// Muted land, strong rail and interstate corridors.
    RightOfWay,
    /// No basemap (flat background).
    Off,
}

impl Theme {
    pub const ALL: [Theme; 4] = [Theme::Light, Theme::Dark, Theme::RightOfWay, Theme::Off];

    pub fn label(self) -> &'static str {
        match self {
            Theme::Light => "Light",
            Theme::Dark => "Network ops (dark)",
            Theme::RightOfWay => "Rights-of-way",
            Theme::Off => "None",
        }
    }

    pub fn style(self) -> ThemeStyle {
        let c = |hex: u32| Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255);
        match self {
            Theme::Light | Theme::Off => ThemeStyle {
                background: c(0xeef1f5),
                water: c(0xcadced),
                land: c(0xf5f4f0),
                urban: c(0xece8e0),
                river: c(0xb3cde3),
                state: c(0x9b978f),
                county: c(0xcfcbc3),
                street: c(0xffffff),
                street_casing: Some(c(0xdcd7cd)),
                highway: c(0xfbf1d3),
                highway_casing: Some(c(0xdcc58f)),
                interstate: c(0xf7d7a3),
                interstate_casing: Some(c(0xcf9d55)),
                rail: c(0x7d7872),
                rail_weight: 1.0,
                corridor_weight: 1.0,
                label: c(0x3d4148),
                label_halo: c(0xf5f4f0),
            },
            Theme::Dark => ThemeStyle {
                background: c(0x10141a),
                water: c(0x08121c),
                land: c(0x18202a),
                urban: c(0x1b2330),
                river: c(0x0f2234),
                state: c(0x3f4958),
                county: c(0x262e39),
                street: c(0x252e3a),
                street_casing: None,
                highway: c(0x334052),
                highway_casing: None,
                interstate: c(0x46596f),
                interstate_casing: None,
                rail: c(0x8a7aa3),
                rail_weight: 1.1,
                corridor_weight: 1.0,
                label: c(0xa7b1bf),
                label_halo: c(0x0d1117),
            },
            Theme::RightOfWay => ThemeStyle {
                background: c(0xf3f3f1),
                water: c(0xdbe6ee),
                land: c(0xf7f7f5),
                urban: c(0xefefec),
                river: c(0xcadbe7),
                state: c(0x8f8f8f),
                county: c(0xe0e0dc),
                street: c(0xe9e9e6),
                street_casing: None,
                highway: c(0xe7c48a),
                highway_casing: None,
                interstate: c(0xe0892e),
                interstate_casing: None,
                rail: c(0x2f2f35),
                rail_weight: 1.6,
                corridor_weight: 1.35,
                label: c(0x4b4b50),
                label_halo: c(0xf7f7f5),
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemeStyle {
    pub background: Color,
    pub water: Color,
    pub land: Color,
    pub urban: Color,
    pub river: Color,
    pub state: Color,
    pub county: Color,
    pub street: Color,
    pub street_casing: Option<Color>,
    pub highway: Color,
    pub highway_casing: Option<Color>,
    pub interstate: Color,
    pub interstate_casing: Option<Color>,
    pub rail: Color,
    pub rail_weight: f32,
    pub corridor_weight: f32,
    pub label: Color,
    pub label_halo: Color,
}

/// Piecewise-linear width (logical px) by zoom.
fn zw(z: f64, stops: &[(f64, f32)]) -> f32 {
    let z = z as f32;
    if z <= stops[0].0 as f32 {
        return stops[0].1;
    }
    for w in stops.windows(2) {
        let ((z0, w0), (z1, w1)) = ((w[0].0 as f32, w[0].1), (w[1].0 as f32, w[1].1));
        if z <= z1 {
            return w0 + (w1 - w0) * (z - z0) / (z1 - z0);
        }
    }
    stops[stops.len() - 1].1
}

fn stroke(w: f32) -> Stroke {
    Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }
}

fn build(feats: &[&Feature], close: bool, to_px: &impl Fn([f32; 2]) -> (f32, f32)) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    for f in feats {
        for part in &f.parts {
            let mut last: Option<(f32, f32)> = None;
            let mut n = 0;
            for (i, p) in part.iter().enumerate() {
                let q = to_px(*p);
                if let Some(l) = last {
                    // Drop sub-pixel steps (keep the final vertex).
                    if (q.0 - l.0).abs() < 0.4 && (q.1 - l.1).abs() < 0.4 && i + 1 != part.len() {
                        continue;
                    }
                    pb.line_to(q.0, q.1);
                } else {
                    pb.move_to(q.0, q.1);
                }
                last = Some(q);
                n += 1;
            }
            if close && n > 2 {
                pb.close();
            }
        }
    }
    pb.finish()
}

pub(super) fn paint_tile(pm: &mut Pixmap, hits: &[&Feature], z: f64, scale: f32, st: &ThemeStyle, to_px: impl Fn([f32; 2]) -> (f32, f32)) {
    let id = Transform::identity();
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    let mut i = 0;
    while i < hits.len() {
        let kind = hits[i].kind;
        let j = hits[i..].iter().position(|f| f.kind != kind).map_or(hits.len(), |n| i + n);
        let group = &hits[i..j];
        i = j;
        let mut fill = |pm: &mut Pixmap, color: Color| {
            if let Some(p) = build(group, true, &to_px) {
                paint.set_color(color);
                pm.fill_path(&p, &paint, FillRule::EvenOdd, id, None);
            }
        };
        match kind {
            Kind::Land => fill(pm, st.land),
            Kind::Urban => fill(pm, st.urban),
            Kind::Lake => fill(pm, st.water),
            _ => {
                let Some(path) = build(group, false, &to_px) else { continue };
                let mut line = |pm: &mut Pixmap, color: Color, w: f32, dash: Option<(f32, f32)>| {
                    let mut s = stroke(w * scale);
                    if let Some((on, off)) = dash {
                        s.dash = StrokeDash::new(vec![on * scale, off * scale], 0.0);
                        s.line_cap = LineCap::Butt;
                    }
                    paint.set_color(color);
                    pm.stroke_path(&path, &paint, &s, id, None);
                };
                let cw = st.corridor_weight;
                match kind {
                    Kind::River => line(pm, st.river, zw(z, &[(4.0, 0.5), (10.0, 1.2), (14.0, 2.5)]), None),
                    Kind::County => line(pm, st.county, zw(z, &[(7.0, 0.5), (12.0, 1.0)]), Some((4.0, 2.5))),
                    Kind::State => line(pm, st.state, zw(z, &[(3.0, 0.6), (8.0, 1.3), (12.0, 2.0)]), None),
                    Kind::Street | Kind::Ramp => {
                        let w = zw(z, &[(12.0, 0.5), (14.0, 1.6), (16.0, 4.5), (18.0, 12.0)]);
                        if let (Some(c), true) = (st.street_casing, z >= 13.5) {
                            line(pm, c, w + 1.0, None);
                        }
                        line(pm, st.street, w, None);
                    }
                    Kind::Highway => {
                        let w = zw(z, &[(7.0, 0.5), (10.0, 1.2), (13.0, 2.6), (16.0, 6.0), (18.0, 14.0)]) * cw;
                        if let (Some(c), true) = (st.highway_casing, z >= 10.0) {
                            line(pm, c, w + 1.2, None);
                        }
                        line(pm, st.highway, w, None);
                    }
                    Kind::Interstate => {
                        let w = zw(z, &[(3.0, 0.6), (7.0, 1.2), (10.0, 2.0), (13.0, 3.6), (16.0, 8.0), (18.0, 18.0)]) * cw;
                        if let (Some(c), true) = (st.interstate_casing, z >= 7.0) {
                            line(pm, c, w + 1.4, None);
                        }
                        line(pm, st.interstate, w, None);
                    }
                    Kind::Rail => {
                        let w = zw(z, &[(5.0, 0.5), (9.0, 0.8), (13.0, 1.2), (16.0, 1.8)]) * st.rail_weight;
                        line(pm, st.rail, w, None);
                        if z >= 10.0 {
                            // Cross-ties: a short dash on a wider stroke.
                            line(pm, st.rail, w * 3.2 + 1.0, Some((0.9, 5.0)));
                        }
                    }
                    Kind::Land | Kind::Urban | Kind::Lake | Kind::Place => {}
                }
            }
        }
    }
}
