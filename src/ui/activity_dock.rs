//! Activity dock at the bottom of the inspector: what is running, what just happened, and undo history.

use super::components::*;
use super::theme;
use crate::activity::{fmt_age, fmt_clock, fmt_duration, DockView, FRESH};
use crate::app::{FiberMapApp, UNDO_DEPTH};
use egui::RichText;

const BODY_H: f32 = 210.0;

/// Draw the dock pinned to the bottom of `area` and return the height it takes, so the
/// inspector can fill the rest. Uses last frame's height to place itself (one frame of lag on toggle).
pub fn draw(app: &mut FiberMapApp, ui: &mut egui::Ui, area: egui::Rect) -> f32 {
    let id = egui::Id::unique("activity_dock_height");
    let last: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(30.0);
    let rect = egui::Rect::from_min_max(egui::pos2(area.min.x, area.max.y - last), area.max);
    ui.painter().rect_stroke(rect.shrink(0.5), 8.0, egui::Stroke::new(1.0, theme::BORDER), egui::StrokeKind::Inside);
    let used = ui
        .scope_builder(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(DOCK_PAD, 0.0))), |ui| {
            ui.add_space(DOCK_PAD);
            header(app, ui);
            if app.tasks.activity.open {
                ui.add_space(4.0);
                let mut view = app.tasks.activity.view;
                let history = format!("History ({})", app.undo.len() + app.redo.len());
                segmented(
                    ui,
                    &mut view,
                    &[
                        (DockView::Activity, "Activity", "Running work and recent results"),
                        (DockView::History, history.as_str(), "Edits you can undo; click one to go back to it"),
                    ],
                );
                app.tasks.activity.view = view;
                egui::ScrollArea::vertical().id_salt("activity_body").max_height(BODY_H).min_scrolled_height(BODY_H).auto_shrink([false, false]).show(ui, |ui| match view {
                    DockView::Activity => activity_list(app, ui),
                    DockView::History => history_list(app, ui),
                });
            }
        })
        .response
        .rect
        .height();
    if (used - last).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(id, used));
        ui.ctx().request_repaint();
    }
    last + theme::GAP
}

const DOCK_PAD: f32 = 10.0;

/// One line that summarises the dock, always visible; click to expand.
fn header(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    let a = &app.tasks.activity;
    let mut toggle = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let job = a.visible_jobs().last();
        let latest = a.entries().next();
        let (color, text, meta) = if let Some(j) = job {
            let pct = j.progress.fraction().map(|f| format!(" {:.0}%", f * 100.0)).unwrap_or_default();
            (theme::ACCENT, format!("{}{pct}", j.label.trim_end_matches('…')), fmt_duration(j.started.elapsed()))
        } else if let Some(e) = latest {
            let age = e.at.elapsed();
            (notice_color(e.kind), e.text.clone(), if age < FRESH { fmt_age(age) } else { String::new() })
        } else {
            (theme::BORDER, "Idle".to_string(), String::new())
        };
        dot(ui, color);
        let errors = a.unseen_errors;
        let open = a.open;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if chevron_button(ui, open, if open { "Hide activity" } else { "Show activity and history" }).clicked() {
                toggle = true;
            }
            if errors > 0 {
                badge(ui, errors, theme::DANGER, "Errors since you last looked");
            }
            if !meta.is_empty() {
                ui.label(RichText::new(meta).small().color(theme::MUTED));
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let r = ui.add(egui::Label::new(RichText::new(text).strong()).truncate().sense(egui::Sense::click()));
                if r.on_hover_text(if open { "Hide activity" } else { "Show activity and history" }).clicked() {
                    toggle = true;
                }
            });
        });
    });
    if job_running(app) {
        let f = app.tasks.activity.visible_jobs().last().and_then(|j| j.progress.fraction());
        if !app.tasks.activity.open {
            progress_bar(ui, f, "");
        }
    }
    if toggle {
        let open = !app.tasks.activity.open;
        app.tasks.activity.set_open(open);
    }
}

fn job_running(app: &FiberMapApp) -> bool {
    app.tasks.activity.visible_jobs().next().is_some()
}

fn activity_list(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    ui.add_space(6.0);
    let a = &app.tasks.activity;
    let mut any = false;
    for j in a.visible_jobs() {
        any = true;
        job_row(ui, j.label.trim_end_matches('…'), &j.progress.stage_text(), j.progress.fraction(), &fmt_duration(j.started.elapsed()));
        ui.add_space(4.0);
    }
    if any {
        ui.separator();
    }
    let mut entries = a.entries().peekable();
    if entries.peek().is_none() && !any {
        muted(ui, "Nothing yet. Imports, cleanups and exports show up here.");
    }
    for e in entries {
        let hover = match e.took {
            Some(d) => format!("{} · took {}", fmt_age(e.at.elapsed()), fmt_duration(d)),
            None => fmt_age(e.at.elapsed()),
        };
        log_row(ui, e.kind, &e.text, &fmt_clock(&e.when), &hover);
    }
}

fn history_list(app: &mut FiberMapApp, ui: &mut egui::Ui) {
    ui.add_space(6.0);
    if app.undo.is_empty() && app.redo.is_empty() {
        muted(ui, "No edits yet.");
        return;
    }
    let mut jump: Option<isize> = None;
    ui.spacing_mut().item_spacing.y = 2.0;
    let (u, r) = (app.undo.len(), app.redo.len());
    // Newest first: undone edits (furthest future at the top), then done edits, then the starting state.
    for (j, s) in app.redo.iter().enumerate() {
        let tip = format!("Redo up to here · {}", fmt_age(s.at.elapsed()));
        if history_row(ui, &capitalize(&s.label), &fmt_clock(&s.when), HistoryState::Undone, &tip).clicked() {
            jump = Some((r - j) as isize);
        }
    }
    for (i, s) in app.undo.iter().enumerate().rev() {
        let current = i + 1 == u;
        let (state, tip) = if current { (HistoryState::Current, "The map as it is now") } else { (HistoryState::Done, "Undo back to here") };
        let tip = format!("{tip} · {}", fmt_age(s.at.elapsed()));
        if history_row(ui, &capitalize(&s.label), &fmt_clock(&s.when), state, &tip).clicked() && !current {
            jump = Some(-((u - 1 - i) as isize));
        }
    }
    let base = if u == 0 { HistoryState::Current } else { HistoryState::Done };
    let base_label = if u == UNDO_DEPTH { "Oldest kept state" } else { "Before these edits" };
    if history_row(ui, base_label, "", base, &format!("Undo everything listed (last {UNDO_DEPTH} edits are kept)")).clicked() && u > 0 {
        jump = Some(-(u as isize));
    }
    if let Some(d) = jump {
        app.history_jump(d);
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
