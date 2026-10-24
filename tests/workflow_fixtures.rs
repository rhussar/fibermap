//! Workflow fixtures from `scripts/gen_workflow_fixtures.py`. Skips any file that hasn't been generated.
use fibermap_lib::{geom, kml, model::*};
use std::path::PathBuf;

fn fixture(name: &str) -> Option<PathBuf> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures/workflow").join(name);
    p.exists().then_some(p)
}

fn count(fs: &[Feature], c: RouteClass) -> usize {
    fs.iter().filter(|f| f.class == c).count()
}

#[test]
fn provider_raw_cleanup() {
    let Some(p) = fixture("01_bluebonnet_provider_raw.kmz") else { return };
    let imp = kml::import_path(&p).expect("import");
    let rep = &imp.report;
    eprintln!("{rep:?}");
    assert_eq!(rep.network_links_ignored, vec!["https://gis.bluebonnet-fiber.example/live/osp_status.kml"]);
    assert!(rep.remote_hrefs_ignored.iter().any(|h| h.contains("maps.google.com")));
    assert!(rep.extended_data_stripped > 800);
    assert!(rep.dropped >= 2, "dropped={}", rep.dropped);

    let mut fs = imp.features;
    let m0 = geom::metrics(&fs);
    let cr = geom::cleanup(&mut fs, &geom::CleanupOptions::default());
    let m1 = geom::metrics(&fs);
    eprintln!("{cr:?}\nmiles {:.1} -> {:.1}", m0.total_miles, m1.total_miles);
    assert_eq!(cr.removed_duplicates, 15, "Copy of Metro Rings/DFW (7 rings, some in arcs)");
    assert!(cr.removed_empty >= 8, "zero-length laterals");
    // 37 backbone segments -> 6 routes (I-45 keeps one 4 m gap at the 1 m default snap).
    let lh = fs.iter().filter(|f| f.folder.contains("BACKBONE")).count();
    assert_eq!(lh, 6, "backbone pieces after merge");
    assert!(count(&fs, RouteClass::Lateral) >= 850);
    assert!(count(&fs, RouteClass::Planned) == 3);
    assert!(count(&fs, RouteClass::Footprint) == 4);

    let mut fs2 = kml::import_path(&p).unwrap().features;
    let wide = geom::CleanupOptions { snap_tolerance_m: 5.0, ..Default::default() };
    geom::cleanup(&mut fs2, &wide);
    assert_eq!(fs2.iter().filter(|f| f.folder.contains("BACKBONE")).count(), 5, "5 m snap closes the I-45 gap");
}

#[test]
fn competitive_and_ma() {
    let Some(p) = fixture("03_competitive_fcc_jun2026.kmz") else { return };
    let imp = kml::import_path(&p).expect("import");
    let fs = imp.features;
    eprintln!("competitive: {} features, footprint {}", fs.len(), count(&fs, RouteClass::Footprint));
    assert_eq!(fs.len(), 5 + 1659 + 966 + 950 + 468 + 1054 + 862);
    assert_eq!(count(&fs, RouteClass::Footprint), fs.len());

    let Some(p) = fixture("04_ma_update_2026q3.kmz") else { return };
    let fs = kml::import_path(&p).expect("import").features;
    let m = geom::metrics(&fs);
    eprintln!("m&a: {} features, {:.1} route mi", fs.len(), m.total_miles);
    assert_eq!(fs.len(), 5 + 5 + 6 + 2);
}

#[test]
#[ignore = "44 MB; run with --release --ignored"]
fn stress_import() {
    let Some(p) = fixture("02_stress_national_network.kmz") else { return };
    let t = std::time::Instant::now();
    let imp = kml::import_path(&p).expect("import");
    let parse = t.elapsed();
    let mut fs = imp.features;
    let v = geom::vertex_count(&fs);
    let t = std::time::Instant::now();
    geom::cleanup(&mut fs, &geom::CleanupOptions::default());
    eprintln!("stress: {} features, {v} vertices, parse {:?}, cleanup {:?}", fs.len(), parse, t.elapsed());
}
