use crate::model::{Feature, Geometry, Layer};
use serde_json::{json, Value};

pub fn feature_to_geojson(f: &Feature, layer_id: u64) -> Value {
    let geometry = match &*f.geometry {
        Geometry::Point(c) => json!({"type": "Point", "coordinates": c}),
        Geometry::Line(c) => json!({"type": "LineString", "coordinates": c}),
        Geometry::Polygon(r) => json!({"type": "Polygon", "coordinates": r}),
    };
    json!({
        "type": "Feature",
        "id": f.id,
        "geometry": geometry,
        "properties": {
            "id": f.id,
            "layer_id": layer_id,
            "name": f.name,
            "folder": f.folder,
            "class": f.class.as_str(),
            "stroke": f.style.stroke,
            "width": f.style.width,
            "fill": f.style.fill,
            "fill_opacity": f.style.fill_opacity,
            "visible": f.visible,
        }
    })
}

pub fn layer_to_geojson(l: &Layer) -> Value {
    json!({
        "type": "FeatureCollection",
        "features": l.features.iter().map(|f| feature_to_geojson(f, l.id)).collect::<Vec<_>>()
    })
}

pub fn layers_to_geojson(layers: &[&Layer]) -> Value {
    json!({
        "type": "FeatureCollection",
        "features": layers.iter().flat_map(|l| l.features.iter().filter(|f| f.visible).map(|f| feature_to_geojson(f, l.id))).collect::<Vec<_>>()
    })
}
