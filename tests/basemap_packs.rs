//! The real basemap packs in `assets/basemap/` (built by `scripts/build_basemap.py`). Skips when absent.
use fibermap_lib::basemap::{Basemap, Settings, Theme, EXT};
use fibermap_lib::viewport::Viewport;
use std::path::PathBuf;

#[test]
fn packs_load_and_render() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/basemap");
    let Ok(rd) = std::fs::read_dir(&dir) else { return };
    let packs: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|e| e == EXT)).collect();
    if packs.is_empty() {
        return;
    }
    let mut b = Basemap::empty();
    for p in &packs {
        b.load(p).expect("load pack");
    }
    b.build_index();
    assert!(!b.is_empty());
    assert!(b.sources.iter().any(|s| s.contains("TIGER")));

    // Dallas at metro zoom: something other than water must be painted, and labels found.
    let vp = Viewport { center: [-96.8, 32.78], zoom: 10.0, width: 512.0, height: 384.0 };
    for theme in [Theme::Light, Theme::Dark, Theme::RightOfWay] {
        let s = Settings { theme, ..Default::default() };
        let mut pm = tiny_skia::Pixmap::new(512, 384).unwrap();
        b.draw(&mut pm, &vp, 1.0, &s);
        let water = theme.style().water.to_color_u8();
        let land = pm.pixels().iter().filter(|p| (p.red(), p.green(), p.blue()) != (water.red(), water.green(), water.blue())).count();
        assert!(land > pm.pixels().len() / 2, "{theme:?}: mostly water?");
    }
    let labels = b.labels(&vp, &Settings::default(), 6.6, 13.0);
    assert!(labels.iter().any(|l| l.2 == "Dallas"), "{labels:?}");
}
