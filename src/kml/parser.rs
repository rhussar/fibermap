//! Streaming KML parser built on quick-xml. No DTD, no entity expansion, no network.

use crate::error::{FmError, Result};
use crate::model::{Coord, Feature, Geometry, ImportReport, RouteClass, Style};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default, Clone)]
struct RawStyle {
    line_color: Option<String>,
    line_width: Option<f32>,
    poly_color: Option<String>,
    poly_fill: Option<bool>,
}

impl RawStyle {
    fn merge_over(&self, base: &Style) -> Style {
        let mut s = base.clone();
        if let Some(c) = &self.line_color {
            if let Some((hex, _)) = kml_color(c) {
                s.stroke = hex;
            }
        }
        if let Some(w) = self.line_width {
            s.width = w.clamp(0.5, 20.0);
        }
        if let Some(c) = &self.poly_color {
            if let Some((hex, a)) = kml_color(c) {
                s.fill = hex;
                s.fill_opacity = a;
            }
        }
        if self.poly_fill == Some(false) {
            s.fill_opacity = 0.0;
        }
        s
    }
}

/// KML colors are `aabbggrr`. Returns (`#rrggbb`, alpha 0..1).
pub fn kml_color(s: &str) -> Option<(String, f32)> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    let a = ((v >> 24) & 0xff) as f32 / 255.0;
    let b = (v >> 16) & 0xff;
    let g = (v >> 8) & 0xff;
    let r = v & 0xff;
    Some((format!("#{r:02x}{g:02x}{b:02x}"), a))
}

#[derive(Default)]
struct Placemark {
    name: String,
    style_url: Option<String>,
    inline: Option<RawStyle>,
    geoms: Vec<Geometry>,
    rings: Vec<Vec<Coord>>, // polygon under construction: outer first
    has_extended: bool,
}

#[derive(Default)]
struct State {
    stack: Vec<String>,
    folders: Vec<String>,
    styles: HashMap<String, RawStyle>,
    style_maps: HashMap<String, String>,
    cur_style: Option<(String, RawStyle)>,
    cur_style_in_placemark: bool,
    pair_key: String,
    pair_style_url: String,
    cur_map_id: String,
    placemark: Option<Placemark>,
    track: Option<Vec<Coord>>,
    in_network_link: bool,
    report: ImportReport,
    pending: Vec<(Placemark, String)>, // (placemark, folder path)
    /// One shared string per distinct folder path, so features in a folder point at one copy.
    folder_names: HashMap<String, Arc<str>>,
    vertices: usize,
    /// Text of the element being read. quick-xml splits text around entity references, so the
    /// pieces are joined here and handled once, when the element closes.
    text: String,
}

impl State {
    fn parent(&self) -> &str {
        self.stack.iter().rev().nth(1).map(|s| s.as_str()).unwrap_or("")
    }
    fn has_ancestor(&self, name: &str) -> bool {
        self.stack.iter().any(|s| s == name)
    }
}

fn local(name: &[u8]) -> String {
    let s = String::from_utf8_lossy(name);
    s.rsplit(':').next().unwrap_or(&s).to_string()
}

fn attr_id(e: &BytesStart) -> Option<String> {
    for a in e.attributes().flatten() {
        if a.key.local_name().as_ref() == b"id" {
            return a.normalized_value(quick_xml::XmlVersion::default()).ok().map(|v| v.to_string());
        }
    }
    None
}

/// Parse `lon,lat[,alt]` tuples separated by whitespace. Returns coords and number dropped.
pub fn parse_coords(text: &str) -> (Vec<Coord>, usize) {
    let mut out = Vec::new();
    let mut dropped = 0;
    for tok in text.split_whitespace() {
        let mut it = tok.split(',');
        let lon = it.next().and_then(|v| v.trim().parse::<f64>().ok());
        let lat = it.next().and_then(|v| v.trim().parse::<f64>().ok());
        match (lon, lat) {
            (Some(x), Some(y)) if x.is_finite() && y.is_finite() && (-180.0..=180.0).contains(&x) && (-90.0..=90.0).contains(&y) => {
                out.push([x, y])
            }
            _ => dropped += 1,
        }
    }
    (out, dropped)
}

fn is_remote(href: &str) -> bool {
    let h = href.trim().to_ascii_lowercase();
    h.starts_with("http://") || h.starts_with("https://") || h.starts_with("ftp://") || h.starts_with("//")
}

/// Hard caps so a hostile file cannot exhaust memory: parsing stops with `Rejected`.
pub const MAX_FEATURES: usize = 2_000_000;
pub const MAX_VERTICES: usize = 60_000_000;
pub const MAX_DEPTH: usize = 512;

pub fn parse_kml(bytes: &[u8]) -> Result<(Vec<Feature>, ImportReport)> {
    parse_kml_with(bytes, &|_| {})
}

/// `parse_kml` that reports the fraction of the document read.
pub fn parse_kml_with(bytes: &[u8], on_progress: &dyn Fn(f64)) -> Result<(Vec<Feature>, ImportReport)> {
    let len = bytes.len().max(1) as f64;
    let mut events = 0u32;
    let mut reader = Reader::from_reader(bytes);
    // Text is not trimmed per chunk (that would eat spaces around entity references); consumers trim.
    reader.config_mut().trim_text(false);
    reader.config_mut().expand_empty_elements = true;
    let mut buf = Vec::new();
    let mut st = State::default();

    loop {
        events = events.wrapping_add(1);
        if events.is_multiple_of(8192) {
            on_progress(reader.buffer_position() as f64 / len);
        }
        let ev = reader.read_event_into(&mut buf).map_err(FmError::Xml)?;
        match ev {
            Event::DocType(_) => {
                return Err(FmError::Rejected("KML contains a DOCTYPE; DTDs and entities are not allowed".into()));
            }
            Event::Start(e) => {
                st.text.clear();
                let name = local(e.name().as_ref());
                if st.stack.len() >= MAX_DEPTH {
                    return Err(FmError::Rejected(format!("XML nested deeper than {MAX_DEPTH} levels")));
                }
                st.stack.push(name.clone());
                match name.as_str() {
                    "Folder" | "Document" => st.folders.push(String::new()),
                    "Placemark" => st.placemark = Some(Placemark::default()),
                    "Style" => {
                        let id = attr_id(&e).unwrap_or_default();
                        st.cur_style_in_placemark = st.placemark.is_some();
                        st.cur_style = Some((id, RawStyle::default()));
                    }
                    "StyleMap" => {
                        st.cur_map_id = attr_id(&e).unwrap_or_default();
                    }
                    "Pair" => {
                        st.pair_key.clear();
                        st.pair_style_url.clear();
                    }
                    "Polygon" => {
                        if let Some(p) = st.placemark.as_mut() {
                            p.rings.clear();
                        }
                    }
                    "Track" | "MultiTrack" if st.track.is_none() => st.track = Some(Vec::new()),
                    "NetworkLink" => st.in_network_link = true,
                    "ExtendedData" | "Metadata" => {
                        if let Some(p) = st.placemark.as_mut() {
                            p.has_extended = true;
                        }
                    }
                    _ => {}
                }
            }
            Event::End(e) => {
                if !st.text.trim().is_empty() {
                    let text = std::mem::take(&mut st.text);
                    handle_text(&mut st, &text);
                } else {
                    st.text.clear();
                }
                let name = local(e.name().as_ref());
                match name.as_str() {
                    "Folder" | "Document" => {
                        st.folders.pop();
                    }
                    "Placemark" => {
                        if let Some(p) = st.placemark.take() {
                            let folder = st.folders.iter().filter(|f| !f.is_empty()).cloned().collect::<Vec<_>>().join("/");
                            st.vertices += p.geoms.iter().map(|g| crate::model_iter::coords(g).count()).sum::<usize>() + p.rings.iter().map(|r| r.len()).sum::<usize>();
                            st.pending.push((p, folder));
                            if st.pending.len() > MAX_FEATURES {
                                return Err(FmError::Rejected(format!("more than {MAX_FEATURES} placemarks")));
                            }
                            if st.vertices > MAX_VERTICES {
                                return Err(FmError::Rejected(format!("more than {MAX_VERTICES} vertices")));
                            }
                        }
                    }
                    "Style" => {
                        if let Some((id, raw)) = st.cur_style.take() {
                            if st.cur_style_in_placemark {
                                if let Some(p) = st.placemark.as_mut() {
                                    p.inline = Some(raw);
                                }
                            } else if !id.is_empty() {
                                st.styles.insert(id, raw);
                            }
                        }
                    }
                    "Pair" => {
                        if st.pair_key == "normal" || st.pair_key.is_empty() {
                            let url = st.pair_style_url.trim_start_matches('#').to_string();
                            if !st.cur_map_id.is_empty() && !url.is_empty() {
                                st.style_maps.entry(st.cur_map_id.clone()).or_insert(url);
                            }
                        }
                    }
                    "StyleMap" => st.cur_map_id.clear(),
                    "Polygon" => {
                        if let Some(p) = st.placemark.as_mut() {
                            if !p.rings.is_empty() {
                                let rings = std::mem::take(&mut p.rings);
                                p.geoms.push(Geometry::Polygon(rings));
                            }
                        }
                    }
                    "Track" | "MultiTrack" => {
                        if let Some(t) = st.track.take() {
                            if let Some(p) = st.placemark.as_mut() {
                                if t.len() >= 2 {
                                    p.geoms.push(Geometry::Line(t));
                                } else if t.len() == 1 {
                                    p.geoms.push(Geometry::Point(t[0]));
                                }
                            }
                        }
                    }
                    "NetworkLink" => st.in_network_link = false,
                    _ => {}
                }
                st.stack.pop();
            }
            Event::Text(t) => {
                let raw = t.xml_content(quick_xml::XmlVersion::default()).map_err(|e| FmError::Other(e.to_string()))?;
                st.text.push_str(&raw);
            }
            Event::CData(c) => {
                st.text.push_str(&String::from_utf8_lossy(&c));
            }
            Event::GeneralRef(r) => {
                // Only numeric references and the five predefined entities can occur: DOCTYPE
                // (and therefore any custom entity) was rejected above. Anything else is an error.
                if let Some(ch) = r.resolve_char_ref().map_err(FmError::Xml)? {
                    st.text.push(ch);
                } else {
                    let name = r.decode().map_err(|e| FmError::Other(e.to_string()))?;
                    match name.as_ref() {
                        "amp" => st.text.push('&'),
                        "lt" => st.text.push('<'),
                        "gt" => st.text.push('>'),
                        "quot" => st.text.push('"'),
                        "apos" => st.text.push('\''),
                        other => return Err(FmError::Rejected(format!("undeclared entity reference &{other};"))),
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }

    // Resolve styles and build features. Ids are placeholders (0); the caller assigns real ids.
    let mut features = Vec::new();
    let mut report = std::mem::take(&mut st.report);
    for (p, folder) in st.pending {
        if p.has_extended {
            report.extended_data_stripped += 1;
        }
        let base = Style::default();
        let mut style = base.clone();
        if let Some(url) = &p.style_url {
            let id = url.trim().trim_start_matches('#');
            if is_remote(id) {
                report.remote_hrefs_ignored.push(url.clone());
            } else {
                let id = st.style_maps.get(id).map(|s| s.as_str()).unwrap_or(id);
                if let Some(raw) = st.styles.get(id) {
                    style = raw.merge_over(&base);
                }
            }
        }
        if let Some(raw) = &p.inline {
            style = raw.merge_over(&style);
        }
        if p.geoms.is_empty() {
            report.dropped += 1;
            continue;
        }
        let class = classify(&p.name, &folder);
        let name: Arc<str> = p.name.into();
        let folder: Arc<str> = st.folder_names.entry(folder).or_insert_with_key(|k| k.as_str().into()).clone();
        let style = Arc::new(style);
        for g in p.geoms {
            features.push(Feature {
                id: 0,
                name: name.clone(),
                folder: folder.clone(),
                class,
                geometry: g.into(),
                style: style.clone(),
                visible: true,
            });
        }
    }
    report.features = features.len();
    Ok((features, report))
}

fn handle_text(st: &mut State, text: &str) {
    let cur = st.stack.last().cloned().unwrap_or_default();
    let parent = st.parent().to_string();
    match cur.as_str() {
        "name" => {
            if parent == "Placemark" {
                if let Some(p) = st.placemark.as_mut() {
                    p.name = text.trim().to_string();
                }
            } else if parent == "Folder" && st.placemark.is_none() {
                // Document names are the file's own title (often an export file name); they are not folders.
                if let Some(f) = st.folders.last_mut() {
                    *f = text.trim().to_string();
                }
            }
        }
        "styleUrl" => {
            if parent == "Placemark" {
                if let Some(p) = st.placemark.as_mut() {
                    p.style_url = Some(text.trim().to_string());
                }
            } else if parent == "Pair" {
                st.pair_style_url = text.trim().to_string();
            }
        }
        "key" if parent == "Pair" => st.pair_key = text.trim().to_string(),
        "color" => {
            if let Some((_, raw)) = st.cur_style.as_mut() {
                match parent.as_str() {
                    "LineStyle" => raw.line_color = Some(text.trim().to_string()),
                    "PolyStyle" => raw.poly_color = Some(text.trim().to_string()),
                    _ => {}
                }
            }
        }
        "width" if parent == "LineStyle" => {
            if let Some((_, raw)) = st.cur_style.as_mut() {
                raw.line_width = text.trim().parse().ok();
            }
        }
        "fill" if parent == "PolyStyle" => {
            if let Some((_, raw)) = st.cur_style.as_mut() {
                raw.poly_fill = Some(text.trim() != "0" && text.trim() != "false");
            }
        }
        "href" => {
            if st.in_network_link {
                st.report.network_links_ignored.push(text.trim().to_string());
            } else if is_remote(text) {
                st.report.remote_hrefs_ignored.push(text.trim().to_string());
            }
        }
        "coord" => {
            // gx:coord inside gx:Track: "lon lat alt"
            if let Some(t) = st.track.as_mut() {
                let (c, d) = parse_coords(&text.split_whitespace().collect::<Vec<_>>().join(","));
                if d > 0 {
                    st.report.dropped += d;
                }
                t.extend(c);
            }
        }
        "coordinates" => {
            let (coords, dropped) = parse_coords(text);
            st.report.dropped += dropped;
            let in_polygon = st.has_ancestor("Polygon");
            let is_outer = st.has_ancestor("outerBoundaryIs") || !st.has_ancestor("innerBoundaryIs");
            let Some(p) = st.placemark.as_mut() else { return };
            match parent.as_str() {
                "Point" => {
                    if let Some(c) = coords.first() {
                        p.geoms.push(Geometry::Point(*c));
                    }
                }
                "LineString" => {
                    if coords.len() >= 2 {
                        p.geoms.push(Geometry::Line(coords));
                    } else {
                        st.report.dropped += 1;
                    }
                }
                "LinearRing" if in_polygon => {
                    if coords.len() >= 3 {
                        if is_outer {
                            p.rings.insert(0, coords);
                        } else {
                            p.rings.push(coords);
                        }
                    } else {
                        st.report.dropped += 1;
                    }
                }
                "LinearRing" if coords.len() >= 3 => p.geoms.push(Geometry::Polygon(vec![coords])),
                _ => {}
            }
        }
        _ => {}
    }
}

/// Heuristic route classification from folder and name keywords. No AI: rules only.
pub fn classify(name: &str, folder: &str) -> RouteClass {
    let hay = format!("{} {}", folder, name).to_ascii_lowercase();
    let has = |ks: &[&str]| ks.iter().any(|k| hay.contains(k));
    if has(&["planned", "proposed", "future", "under construction", "in progress"]) {
        RouteClass::Planned
    } else if has(&["footprint", "service area", "coverage", "boundary"]) {
        RouteClass::Footprint
    } else if has(&["long haul", "long-haul", "longhaul", "backbone", "intercity", "inter-city"]) {
        RouteClass::LongHaul
    } else if has(&["lateral", "building", "drop", "spur", "last mile", "last-mile"]) {
        RouteClass::Lateral
    } else if has(&["metro", "ring", "city", "urban", "distribution"]) {
        RouteClass::Metro
    } else {
        RouteClass::Unclassified
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<kml xmlns="http://www.opengis.net/kml/2.2" xmlns:gx="http://www.google.com/kml/ext/2.2">
<Document><name>Provider X</name>
 <Style id="red"><LineStyle><color>ff0000ff</color><width>3</width></LineStyle><PolyStyle><color>7f00ff00</color></PolyStyle></Style>
 <StyleMap id="redmap"><Pair><key>normal</key><styleUrl>#red</styleUrl></Pair><Pair><key>highlight</key><styleUrl>#red</styleUrl></Pair></StyleMap>
 <Folder><name>Long Haul</name>
  <Placemark><name>Route A</name><styleUrl>#redmap</styleUrl>
   <ExtendedData><Data name="customer"><value>Secret Corp</value></Data></ExtendedData>
   <LineString><coordinates>-97.1,32.7,0 -97.2,32.8,0 -97.3,32.9</coordinates></LineString></Placemark>
  <Placemark><name>Hub</name><Point><coordinates>-97.1,32.7</coordinates></Point></Placemark>
 </Folder>
 <Folder><name>Coverage</name>
  <Placemark><name>Footprint</name><Polygon><outerBoundaryIs><LinearRing><coordinates>-97,32 -96,32 -96,33 -97,33 -97,32</coordinates></LinearRing></outerBoundaryIs>
   <innerBoundaryIs><LinearRing><coordinates>-96.6,32.4 -96.4,32.4 -96.4,32.6 -96.6,32.6 -96.6,32.4</coordinates></LinearRing></innerBoundaryIs></Polygon></Placemark>
 </Folder>
 <Placemark><name>Multi</name><MultiGeometry><LineString><coordinates>0,0 1,1</coordinates></LineString><LineString><coordinates>2,2 3,3</coordinates></LineString></MultiGeometry></Placemark>
 <Placemark><name>Track</name><gx:Track><gx:coord>-100 40 0</gx:coord><gx:coord>-100.1 40.1 0</gx:coord></gx:Track></Placemark>
 <Placemark><name>Bad</name><LineString><coordinates>999,999 abc</coordinates></LineString></Placemark>
 <NetworkLink><name>remote</name><Link><href>http://evil.example/x.kml</href></Link></NetworkLink>
</Document></kml>"#;

    #[test]
    fn parses_sample() {
        let (f, r) = parse_kml(SAMPLE.as_bytes()).unwrap();
        assert_eq!(f.len(), 6, "{:?}", f.iter().map(|x| &x.name).collect::<Vec<_>>());
        let a = &f[0];
        assert_eq!(&*a.name, "Route A");
        assert_eq!(&*a.folder, "Long Haul");
        assert_eq!(a.class, RouteClass::LongHaul);
        assert_eq!(a.style.stroke, "#ff0000");
        assert_eq!(a.style.width, 3.0);
        assert!(matches!(&*a.geometry, Geometry::Line(c) if c.len() == 3));
        assert!(matches!(&*f[2].geometry, Geometry::Polygon(r) if r.len() == 2 && r[0].len() == 5));
        assert_eq!(f[2].class, RouteClass::Footprint);
        assert!(matches!(&*f[5].geometry, Geometry::Line(c) if c.len() == 2));
        assert_eq!(r.extended_data_stripped, 1);
        assert_eq!(r.network_links_ignored, vec!["http://evil.example/x.kml"]);
        assert!(r.dropped >= 1);
        assert_eq!(r.features, 6);
    }

    #[test]
    fn rejects_doctype() {
        let xxe = r#"<?xml version="1.0"?><!DOCTYPE kml [<!ENTITY x SYSTEM "file:///etc/passwd">]><kml><Placemark><name>&x;</name></Placemark></kml>"#;
        assert!(matches!(parse_kml(xxe.as_bytes()), Err(FmError::Rejected(_))));
    }

    #[test]
    fn color_conversion() {
        assert_eq!(kml_color("ff0000ff"), Some(("#ff0000".into(), 1.0)));
        assert_eq!(kml_color("7f00ff00").unwrap().0, "#00ff00");
        assert_eq!(kml_color("zz"), None);
    }

    #[test]
    fn coords_validation() {
        let (c, d) = parse_coords("1,2 3,4,5 x,y 200,0");
        assert_eq!(c.len(), 2);
        assert_eq!(d, 2);
    }
}
