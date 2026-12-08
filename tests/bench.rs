//! Timing on a large KMZ. Run: `FIBERMAP_BENCH=path.kmz cargo test --release --test bench -- --nocapture --ignored`
use fibermap_lib::{geom, kml, model::*, render, viewport::Viewport};
use std::time::Instant;

/// Matches the first-frame workload in `scripts/bench_qgis.py`.
#[test]
#[ignore]
fn bench_first_frame() {
    let path = std::env::var("FIBERMAP_BENCH").expect("FIBERMAP_BENCH");
    let path = std::path::Path::new(&path);
    let mut elapsed = Vec::with_capacity(3);

    for trial in 1..=4 {
        let start = Instant::now();
        let mut features = kml::import_path(path).unwrap().features;
        for (index, feature) in features.iter_mut().enumerate() {
            feature.id = index as u64 + 1;
        }
        let count = features.len();
        let bounds = fibermap_lib::model_iter::bounds(features.iter().map(|f| &*f.geometry)).unwrap();
        let scene = render::Scene::new(vec![Layer {
            id: 1,
            name: "Benchmark".into(),
            source: String::new(),
            visible: true,
            features,
        }]);
        let mut viewport = Viewport { width: 1440.0, height: 900.0, ..Default::default() };
        viewport.fit_bounds(bounds, 40.0);
        let options = render::RenderOptions { scale: 2.0, ..Default::default() };
        std::hint::black_box(render::render_parallel(&scene, &viewport, 2880, 1800, &options));
        let seconds = start.elapsed().as_secs_f64();

        println!("Trial {trial}: {seconds:.3} s ({count} features)");
        if trial > 1 {
            elapsed.push(seconds);
        }
    }

    elapsed.sort_by(f64::total_cmp);
    println!("Median: {:.3} s", elapsed[1]);
}

#[test]
#[ignore]
fn bench_big_kmz() {
    let path = std::env::var("FIBERMAP_BENCH").expect("FIBERMAP_BENCH");
    let t = Instant::now();
    let imp = kml::import_path(std::path::Path::new(&path)).unwrap();
    let parse = t.elapsed();
    let mut features = imp.features;
    for (i, f) in features.iter_mut().enumerate() { f.id = i as u64 + 1; }
    let m = geom::metrics(&features);
    println!("parse {:?}  features {}  vertices {}", parse, m.features, m.vertices);
    let t = Instant::now();
    let m = geom::metrics(&features);
    println!("metrics {:?} ({:.0} mi)", t.elapsed(), m.total_miles);
    let layer = Layer { id: 1, name: "big".into(), source: "big.kmz".into(), visible: true, features: features.clone() };
    let mut vp = Viewport { width: 1440.0, height: 900.0, ..Default::default() };
    vp.fit_bounds(fibermap_lib::model_iter::bounds(layer.features.iter().map(|f| &*f.geometry)).unwrap(), 40.0);
    let t = Instant::now();
    let scene = render::Scene::new(vec![layer.clone()]);
    println!("scene build {:?}", t.elapsed());
    let t = Instant::now();
    let scene = render::Scene::rebuild(vec![layer.clone()], Some(&scene));
    println!("scene rebuild (style only) {:?}", t.elapsed());
    // The UI thread's style/visibility path (`FiberMapApp::refresh_scene`): snapshot the layers,
    // then rebuild on a worker. Geometry is behind `Arc`, so the snapshot copies pointers only.
    let t = Instant::now();
    let snapshot = vec![layer.clone()];
    let clone = t.elapsed();
    let shared = snapshot[0].features.iter().zip(&layer.features).all(|(a, b)| std::sync::Arc::ptr_eq(&a.geometry, &b.geometry));
    let t = Instant::now();
    let scene = render::Scene::rebuild(snapshot, Some(&scene));
    println!("style-only refresh: layers clone {:?} (geometry shared: {shared}) + scene rebuild {:?}", clone, t.elapsed());
    let t = Instant::now();
    let undo_snapshot = layer.clone();
    println!("undo checkpoint clone {:?}", t.elapsed());
    drop(undo_snapshot);
    let dense = [-96.8, 32.8];
    for z in [0.0, 2.0, 4.0, 6.0, 8.0, 10.0] {
        let mut v = vp; v.zoom += z;
        if z >= 4.0 { v.center = dense; }
        let opts = render::RenderOptions { scale: 2.0, ..Default::default() };
        let t = Instant::now();
        let pm = render::render(&scene, &v, 2880, 1800, &opts);
        let single = t.elapsed();
        let t = Instant::now();
        let pm2 = render::render_parallel(&scene, &v, 2880, 1800, &opts);
        println!("render @ fit+{z} (2880x1800): single {:?}  parallel {:?}", single, t.elapsed());
        if z == 0.0 { std::fs::write(std::env::temp_dir().join("fm-bench-parallel.png"), pm2.encode_png().unwrap()).unwrap(); std::fs::write(std::env::temp_dir().join("fm-bench-single.png"), pm.encode_png().unwrap()).unwrap(); }
        if z == 8.0 { std::fs::write(std::env::temp_dir().join("fm-bench-dallas.png"), pm2.encode_png().unwrap()).unwrap(); }
    }
    let t = Instant::now();
    let mut hits = 0;
    for f in &layer.features { if render::hit_distance(&vp, &f.geometry, 700.0, 450.0, 7.0).is_some() { hits += 1; } }
    println!("hit test all features: {:?} ({hits} hits)", t.elapsed());
    let t = Instant::now();
    let rep = geom::cleanup(&mut features, &geom::CleanupOptions::default());
    println!("cleanup {:?}  {rep:?}", t.elapsed());
    let t = Instant::now();
    let fp = geom::footprint(&features, 2.0);
    println!("footprint {:?} ok={}", t.elapsed(), fp.is_some());
    let t = Instant::now();
    let p = Project { name: "b".into(), layers: vec![Layer { id: 1, name: "big".into(), source: "".into(), visible: true, features: features.clone() }], next_id: 10_000_000, audit: vec![] };
    let gp = std::env::temp_dir().join("fm-bench.gpkg");
    fibermap_lib::store::save(&p, &gp).unwrap();
    println!("save gpkg {:?} ({} MB)", t.elapsed(), std::fs::metadata(&gp).unwrap().len() / 1_000_000);
    let t = Instant::now();
    let q = fibermap_lib::store::load(&gp).unwrap();
    println!("load gpkg {:?} ({} features)", t.elapsed(), q.layers[0].features.len());
    let t = Instant::now();
    let refs: Vec<&Layer> = p.layers.iter().collect();
    fibermap_lib::export::kml::write_kmz(&refs, "b", &std::env::temp_dir().join("fm-bench.kmz")).unwrap();
    println!("export kmz {:?}", t.elapsed());
}
