//! "Rename file" in the Save menu renames the saved project in place.

use fibermap_lib::app::FiberMapApp;

#[test]
fn renames_in_place_and_refuses_clashes() {
    let dir = std::env::temp_dir().join(format!("fibermap-rename-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let old = dir.join("deal.gpkg");
    std::fs::write(&old, b"x").unwrap();
    std::fs::write(dir.join("taken.gpkg"), b"y").unwrap();

    let mut app = FiberMapApp::default();
    app.path = Some(old.clone());
    app.rename_project_file("taken");
    assert_eq!(app.path.as_ref(), Some(&old), "existing file is never overwritten");
    app.rename_project_file("../escape");
    assert_eq!(app.path.as_ref(), Some(&old));

    app.rename_project_file("  Project Bluebonnet ");
    let new = dir.join("Project Bluebonnet.gpkg");
    assert_eq!(app.path.as_ref(), Some(&new));
    assert!(new.exists() && !old.exists());
    assert_eq!(std::fs::read(dir.join("taken.gpkg")).unwrap(), b"y");
    std::fs::remove_dir_all(&dir).unwrap();
}
