//! Core data model shared by parser, geometry, store, and export.

use serde::{Deserialize, Serialize};

pub type Coord = [f64; 2]; // [lon, lat] in WGS84 degrees

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "coords")]
pub enum Geometry {
    Point(Coord),
    Line(Vec<Coord>),
    /// First ring is the outer boundary; the rest are holes.
    Polygon(Vec<Vec<Coord>>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteClass {
    LongHaul,
    Metro,
    Lateral,
    Planned,
    Footprint,
    Unclassified,
}

impl RouteClass {
    pub fn as_str(self) -> &'static str {
        match self {
            RouteClass::LongHaul => "long_haul",
            RouteClass::Metro => "metro",
            RouteClass::Lateral => "lateral",
            RouteClass::Planned => "planned",
            RouteClass::Footprint => "footprint",
            RouteClass::Unclassified => "unclassified",
        }
    }
    pub fn parse(s: &str) -> RouteClass {
        match s {
            "long_haul" => RouteClass::LongHaul,
            "metro" => RouteClass::Metro,
            "lateral" => RouteClass::Lateral,
            "planned" => RouteClass::Planned,
            "footprint" => RouteClass::Footprint,
            _ => RouteClass::Unclassified,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Style {
    /// CSS hex color, e.g. "#ff6600".
    pub stroke: String,
    pub width: f32,
    pub fill: String,
    pub fill_opacity: f32,
}

impl Default for Style {
    fn default() -> Self {
        Style { stroke: "#e8590c".into(), width: 2.0, fill: "#e8590c".into(), fill_opacity: 0.25 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Feature {
    pub id: u64,
    pub name: String,
    pub folder: String,
    pub class: RouteClass,
    pub geometry: Geometry,
    pub style: Style,
    pub visible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Layer {
    pub id: u64,
    pub name: String,
    pub source: String,
    pub visible: bool,
    pub features: Vec<Feature>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub layers: Vec<Layer>,
    pub next_id: u64,
    /// Append-only log of edits for auditability.
    pub audit: Vec<String>,
}

impl Project {
    pub fn alloc_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }
    pub fn layer(&self, id: u64) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }
    pub fn layer_mut(&mut self, id: u64) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|l| l.id == id)
    }
    pub fn log(&mut self, msg: impl Into<String>) {
        let ts = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
        self.audit.push(format!("{ts} {}", msg.into()));
    }
}

/// What the importer found and what it refused.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ImportReport {
    pub features: usize,
    pub dropped: usize,
    pub extended_data_stripped: usize,
    pub network_links_ignored: Vec<String>,
    pub remote_hrefs_ignored: Vec<String>,
    pub warnings: Vec<String>,
}
