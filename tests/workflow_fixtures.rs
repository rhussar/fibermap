//! Workflow fixtures from `scripts/gen_workflow_fixtures.py`. Skips any file that hasn't been generated.
use fibermap_lib::app::{short_folder_names, FiberMapApp};
use fibermap_lib::{geom, kml, model::*};
use std::path::PathBuf;

fn fixture(name: &str) -> Option<PathBuf> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/workflow").join(name);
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

fn app_with(name: &str) -> Option<FiberMapApp> {
    let p = fixture(name)?;
    let mut app = FiberMapApp::default();
    let features = kml::import_path(&p).expect("import").features;
    app.project.layers.push(Layer { id: 1, name: name.into(), source: name.into(), visible: true, features });
    Some(app)
}

#[test]
fn legend_rows_match_drawn_styles() {
    // One competitive KMZ with an incumbent and six provider folders: one row per provider.
    if let Some(app) = app_with("03_competitive_fcc_jun2026.kmz") {
        let labels: Vec<String> = app.legend().into_iter().map(|e| e.label).collect();
        eprintln!("{labels:?}");
        assert_eq!(labels.len(), 7, "{labels:?}");
        for p in ["Bluebonnet Fiber", "Brazos Valley Broadband", "Hill Country Telecom", "Piney Woods Fiber", "Gulf Coast Lightwave", "Red River Connect", "Meridian Telecom"] {
            assert!(labels.iter().any(|l| l.starts_with(p)), "{p} missing from {labels:?}");
        }
    }
    // Provider KMZ: the purple IRU is long haul but drawn differently, so it gets its own row.
    if let Some(app) = app_with("01_bluebonnet_provider_raw.kmz") {
        let legend = app.legend();
        let labels: Vec<&str> = legend.iter().map(|e| e.label.as_str()).collect();
        eprintln!("{labels:?}");
        assert!(labels.contains(&"Long haul (BACKBONE / Long Haul)"), "{labels:?}");
        assert!(labels.contains(&"Long haul (Intercity)"), "{labels:?}");
        assert!(legend.iter().any(|e| e.label == "Long haul (Intercity)" && e.color.eq_ignore_ascii_case("#7c3aed")));
        assert!(labels.contains(&"Planned"), "{labels:?}");
    }
}

#[test]
fn duplicate_folder_names_get_their_parent() {
    let paths: Vec<String> = ["Doc/Metro Rings/DFW", "Doc/Copy of Metro Rings/DFW", "Doc/BACKBONE / Long Haul", "Doc/Metro Rings/Austin", ""].iter().map(|s| s.to_string()).collect();
    assert_eq!(short_folder_names(&paths), ["Metro Rings › DFW", "Copy of Metro Rings › DFW", "BACKBONE / Long Haul", "Austin", ""]);
}
