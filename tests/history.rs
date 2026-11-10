//! Undo history jumps used by the Activity dock's History view.

use fibermap_lib::app::FiberMapApp;
use fibermap_lib::model::{Feature, Geometry, Layer, RouteClass, Style};

fn app_with_names(names: &[&str]) -> FiberMapApp {
    let mut app = FiberMapApp::default();
    let id = app.project.alloc_id();
    let features = names
        .iter()
        .map(|n| Feature {
            id: app.project.alloc_id(),
            name: (*n).into(),
            folder: "".into(),
            class: RouteClass::Unclassified,
            geometry: Geometry::Line(vec![[0.0, 0.0], [1.0, 1.0]]).into(),
            style: Style::default().into(),
            visible: true,
        })
        .collect();
    app.project.layers.push(Layer { id, name: "t".into(), source: "t.kml".into(), visible: true, features });
    app.active_layer = Some(id);
    app.changed();
    app
}

fn names(app: &FiberMapApp) -> Vec<String> {
    app.project.layers[0].features.iter().map(|f| f.name.to_string()).collect()
}

fn delete_first(app: &mut FiberMapApp) {
    let l = &app.project.layers[0];
    app.selected = Some((l.id, l.features[0].id));
    app.delete_selected();
}

#[test]
fn jump_back_and_forward_across_several_edits() {
    let mut app = app_with_names(&["a", "b", "c", "d"]);
    for _ in 0..3 {
        delete_first(&mut app);
    }
    assert_eq!(names(&app), ["d"]);
    assert_eq!(app.undo.len(), 3);

    app.history_jump(-2);
    assert_eq!(names(&app), ["b", "c", "d"]);
    assert_eq!((app.undo.len(), app.redo.len()), (1, 2));
    assert!(app.undo.iter().chain(&app.redo).all(|s| s.label == "delete feature"));

    app.history_jump(1);
    assert_eq!(names(&app), ["c", "d"]);

    // Asking for more steps than exist stops at the ends.
    app.history_jump(-10);
    assert_eq!(names(&app), ["a", "b", "c", "d"]);
    assert_eq!((app.undo.len(), app.redo.len()), (0, 3));
    app.history_jump(10);
    assert_eq!(names(&app), ["d"]);
    assert!(app.tasks.activity.entries().next().unwrap().text.starts_with("Redid through"));
}

#[test]
fn new_edit_after_jump_drops_redo() {
    let mut app = app_with_names(&["a", "b", "c"]);
    delete_first(&mut app);
    delete_first(&mut app);
    app.history_jump(-2);
    delete_first(&mut app);
    assert!(app.redo.is_empty());
    assert_eq!(names(&app), ["b", "c"]);
}

#[test]
fn notices_are_logged() {
    let mut app = app_with_names(&["a"]);
    delete_first(&mut app);
    app.undo();
    let e = app.tasks.activity.entries().next().unwrap();
    assert_eq!(e.text, "Undid: delete feature");
}
