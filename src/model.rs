//! Core data model shared by parser, geometry, store, and export.

use serde::{Deserialize, Serialize};
use std::sync::Arc;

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
    /// Shared like `geometry`: layer clones copy pointers. Replace with `.into()` to change.
    pub name: Arc<str>,
    pub folder: Arc<str>,
    pub class: RouteClass,
    /// Shared, not copied: cloning a layer (undo snapshots, render scene) copies pointers, not
    /// vertices. Edit through [`Feature::geometry_mut`].
    pub geometry: Arc<Geometry>,
    /// Shared too; edit through [`Feature::style_mut`].
    pub style: Arc<Style>,
    pub visible: bool,
}

impl Feature {
    /// Mutable access to the geometry, copying it first if a snapshot or scene still shares it.
    pub fn geometry_mut(&mut self) -> &mut Geometry {
        Arc::make_mut(&mut self.geometry)
    }
    /// Mutable access to the style, copying it first if a snapshot or scene still shares it.
    pub fn style_mut(&mut self) -> &mut Style {
        Arc::make_mut(&mut self.style)
    }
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
        let now = jiff::Timestamp::now();
        let ts = now.strftime("%Y-%m-%dT%H:%M:%SZ");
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

#[cfg(test)]
mod tests {
    use super::*;

    fn feature() -> Feature {
        Feature { id: 1, name: "r".into(), folder: "".into(), class: RouteClass::Metro, geometry: Geometry::Line(vec![[0.0, 0.0], [1.0, 1.0]]).into(), style: Style::default().into(), visible: true }
    }

    #[test]
    fn clone_shares_geometry_until_edited() {
        let a = feature();
        let mut b = a.clone();
        assert!(Arc::ptr_eq(&a.geometry, &b.geometry));
        b.visible = false;
        assert!(Arc::ptr_eq(&a.style, &b.style) && Arc::ptr_eq(&a.name, &b.name) && Arc::ptr_eq(&a.folder, &b.folder));
        b.style_mut().stroke = "#000000".into();
        assert!(!Arc::ptr_eq(&a.style, &b.style) && a.style.stroke != b.style.stroke);
        assert!(Arc::ptr_eq(&a.geometry, &b.geometry));
        if let Geometry::Line(c) = b.geometry_mut() {
            c.push([2.0, 2.0]);
        }
        assert!(!Arc::ptr_eq(&a.geometry, &b.geometry));
        assert!(matches!(&*a.geometry, Geometry::Line(c) if c.len() == 2));
        assert!(matches!(&*b.geometry, Geometry::Line(c) if c.len() == 3));
    }

    #[test]
    fn geometry_serializes_through_the_arc() {
        let f = feature();
        let json = serde_json::to_string(&f).unwrap();
        assert!(json.contains(r#""geometry":{"type":"Line","coords":[[0.0,0.0],[1.0,1.0]]}"#), "{json}");
        let back: Feature = serde_json::from_str(&json).unwrap();
        assert_eq!(back, f);
    }
}
