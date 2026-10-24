//! End-to-end: import the fixture KMZ, clean it, compute metrics, save/load GeoPackage, export KMZ/SVG/PDF.
use fibermap_lib::{export, geom, kml, model::*, store};
use std::path::PathBuf;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/sample_fiber.kmz")
}

#[test]
fn fixture_end_to_end() {
    let t0 = std::time::Instant::now();
    let imported = kml::import_path(&fixture()).expect("import");
    let parse_ms = t0.elapsed().as_millis();
    let rep = &imported.report;
    assert_eq!(rep.network_links_ignored, vec!["https://example.com/live.kml"]);
    assert!(rep.extended_data_stripped > 0);
    assert!(rep.dropped >= 2, "dropped={}", rep.dropped);
    let n0 = imported.features.len();
    assert_eq!(n0, 30 + 12 + 400 + 1, "features={n0}"); // ZeroLen survives parse, Broken dropped

    let mut features = imported.features;
    let m0 = geom::metrics(&features);
    let cr = geom::cleanup(&mut features, &geom::CleanupOptions::default());
    let m1 = geom::metrics(&features);
    assert_eq!(cr.removed_duplicates, 6);
    assert_eq!(cr.removed_empty, 1);
    assert_eq!(cr.merged_segments, 27, "{cr:?}"); // 3 backbones × 9 joins
    assert!(features.iter().filter(|f| f.name.starts_with("Backbone")).count() == 3);
    // Merging and dedupe preserve length except for the removed duplicate rings.
    let dup_miles: f64 = m0.miles_by_folder["Sample Fiber Co/Metro"] / 2.0;
    assert!((m0.total_miles - dup_miles - m1.total_miles).abs() < 0.01, "{} vs {}", m0.total_miles, m1.total_miles);
    assert_eq!(features.iter().filter(|f| f.class == RouteClass::LongHaul).count(), 3);
    assert_eq!(features.iter().filter(|f| f.class == RouteClass::Metro).count(), 6);
    assert_eq!(features.iter().filter(|f| f.class == RouteClass::Lateral).count(), 400);
    assert_eq!(features[0].style.stroke, "#d62828");

    // Project round trip.
    let mut p = Project { name: "Fixture".into(), ..Default::default() };
    let lid = p.alloc_id();
    for f in features.iter_mut() { f.id = p.alloc_id(); }
    p.layers.push(Layer { id: lid, name: "Sample".into(), source: "sample_fiber.kmz".into(), visible: true, features });
    let fp = geom::footprint(&p.layers[0].features, 2.0).expect("footprint");
    assert!(geom::feature_area_sqmi(&Feature { id: 0, name: "".into(), folder: "".into(), class: RouteClass::Footprint, geometry: fp, style: Style::default(), visible: true }) > 100.0);

    let dir = std::env::temp_dir().join(format!("fm-e2e-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let gp = dir.join("fixture.gpkg");
    store::save(&p, &gp).unwrap();
    let q = store::load(&gp).unwrap();
    assert_eq!(q.layers[0].features.len(), p.layers[0].features.len());
    assert_eq!(q.layers[0].features[5], p.layers[0].features[5]);

    // Exports contain no ExtendedData / paths.
    let kmz = dir.join("out.kmz");
    export::kml::write_kmz(&[&p.layers[0]], "Fixture", &kmz).unwrap();
    let back = kml::import_path(&kmz).unwrap();
    assert_eq!(back.features.len(), p.layers[0].features.len());
    assert_eq!(back.report.extended_data_stripped, 0);
    let svg = export::svg::write_svg(&[&p.layers[0]], 1920.0, 1080.0);
    assert!(svg.contains("<path") && !svg.contains("ACME"));

    // PDF with a tiny PNG.
    let mut png = Vec::new();
    ::image::DynamicImage::new_rgb8(64, 36).write_to(&mut std::io::Cursor::new(&mut png), ::image::ImageFormat::Png).unwrap();
    let layout = export::pdf::PdfLayout { title: "Fixture".into(), subtitle: "sub".into(), source_note: "src".into(), page: "slide".into(),
        legend: vec![export::pdf::LegendEntry { label: "Long haul".into(), color: "#d62828".into(), width: 3.0, is_fill: false }],
        meters_per_pixel: 100.0, png_width_px: 64, png_height_px: 36 };
    let pdf = dir.join("out.pdf");
    export::pdf::write_pdf(&png, &layout, &pdf).unwrap();
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF"));
    assert!(!String::from_utf8_lossy(&bytes).contains("ACME"));
    eprintln!("fixture parse: {parse_ms} ms, {} vertices", m0.vertices);
    std::fs::remove_dir_all(dir).ok();
}
