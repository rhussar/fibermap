//! What the app is doing right now and what it did recently, for the Activity dock.
//! Worker threads report progress through a shared `Progress`; the UI only reads it.

use crate::ui::components::NoticeKind;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Background work (map drawing, indexing) only shows once it has run this long, so quick renders never flicker.
pub const SHOW_AFTER: Duration = Duration::from_millis(300);
pub const LOG_LEN: usize = 100;

/// Shared between a worker and the UI. `total == 0` means "no known size" (indeterminate bar).
#[derive(Default)]
pub struct Progress {
    done: AtomicU64,
    total: AtomicU64,
    stage: Mutex<String>,
}

impl Progress {
    pub fn new() -> Arc<Progress> {
        Arc::new(Progress::default())
    }

    pub fn set(&self, done: u64, total: u64) {
        self.total.store(total, Ordering::Relaxed);
        self.done.store(done.min(total), Ordering::Relaxed);
    }

    /// Progress through part `i` of `n` equal parts, `frac` of the way into it.
    pub fn part(&self, i: usize, n: usize, frac: f64) {
        let n = n.max(1) as f64;
        self.set(((i as f64 + frac.clamp(0.0, 1.0)) / n * 1000.0) as u64, 1000);
    }

    pub fn stage(&self, s: impl Into<String>) {
        if let Ok(mut g) = self.stage.lock() {
            *g = s.into();
        }
    }

    pub fn stage_text(&self) -> String {
        self.stage.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn fraction(&self) -> Option<f32> {
        let t = self.total.load(Ordering::Relaxed);
        (t > 0).then(|| self.done.load(Ordering::Relaxed) as f32 / t as f32)
    }

    pub fn done(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }
}

pub struct Job {
    pub id: u64,
    pub label: String,
    pub started: Instant,
    pub progress: Arc<Progress>,
    /// Map drawing and indexing: shown late, never logged.
    pub background: bool,
}

pub struct Entry {
    pub kind: NoticeKind,
    pub text: String,
    pub at: Instant,
    /// Wall-clock time, for the log ("2:41 PM").
    pub when: chrono::DateTime<chrono::Local>,
    pub took: Option<Duration>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DockView {
    #[default]
    Activity,
    History,
}

#[derive(Default)]
pub struct Activity {
    jobs: Vec<Job>,
    log: VecDeque<Entry>,
    next_id: u64,
    /// How long the job whose result is being handled took; attached to the next log entry.
    pub took: Option<Duration>,
    pub open: bool,
    pub view: DockView,
    /// Errors logged while the dock was closed.
    pub unseen_errors: usize,
}

impl Activity {
    pub fn start(&mut self, label: impl Into<String>, background: bool) -> (u64, Arc<Progress>) {
        self.next_id += 1;
        let progress = Progress::new();
        self.jobs.push(Job { id: self.next_id, label: label.into(), started: Instant::now(), progress: progress.clone(), background });
        (self.next_id, progress)
    }

    /// Remove a job and return how long it ran.
    pub fn finish(&mut self, id: u64) -> Option<Duration> {
        let i = self.jobs.iter().position(|j| j.id == id)?;
        Some(self.jobs.remove(i).started.elapsed())
    }

    pub fn log(&mut self, kind: NoticeKind, text: impl Into<String>) {
        if kind == NoticeKind::Err && !self.open {
            self.unseen_errors += 1;
        }
        self.log.push_front(Entry { kind, text: text.into(), at: Instant::now(), when: chrono::Local::now(), took: self.took.take() });
        self.log.truncate(LOG_LEN);
    }

    /// Jobs worth showing: all foreground jobs, background ones once they pass `SHOW_AFTER`.
    pub fn visible_jobs(&self) -> impl Iterator<Item = &Job> {
        self.jobs.iter().filter(|j| !j.background || j.started.elapsed() >= SHOW_AFTER)
    }

    pub fn is_active(&self) -> bool {
        !self.jobs.is_empty()
    }

    /// Newest first.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.log.iter()
    }

    pub fn set_open(&mut self, open: bool) {
        self.open = open;
        if open {
            self.unseen_errors = 0;
        }
    }
}

/// "0.4s", "12s", "3m 05s".
pub fn fmt_duration(d: Duration) -> String {
    let s = d.as_secs_f64();
    if s < 10.0 {
        format!("{s:.1}s")
    } else if s < 60.0 {
        format!("{}s", s as u64)
    } else {
        format!("{}m {:02}s", s as u64 / 60, s as u64 % 60)
    }
}

/// "2:41 PM".
pub fn fmt_clock(t: &chrono::DateTime<chrono::Local>) -> String {
    t.format("%-I:%M %p").to_string()
}

/// Shown next to the latest event only while it is fresh; after that the time is noise.
pub const FRESH: Duration = Duration::from_secs(60);

/// "just now", "42s ago", "5m ago", "2h ago".
pub fn fmt_age(d: Duration) -> String {
    let s = d.as_secs();
    if s < 5 {
        "just now".into()
    } else if s < 60 {
        format!("{s}s ago")
    } else if s < 3600 {
        format!("{}m ago", s / 60)
    } else {
        format!("{}h ago", s / 3600)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jobs_start_finish_and_log() {
        let mut a = Activity::default();
        let (id, p) = a.start("Importing…", false);
        let (bg, _) = a.start("Drawing map", true);
        assert_eq!(a.visible_jobs().count(), 1, "background job hidden until SHOW_AFTER");
        p.part(1, 2, 0.5);
        assert!((p.fraction().unwrap() - 0.75).abs() < 1e-3);
        a.took = a.finish(id);
        assert!(a.took.is_some());
        a.log(NoticeKind::Ok, "Imported 3 features");
        assert!(a.took.is_none(), "duration is attached to one entry only");
        assert!(a.entries().next().unwrap().took.is_some());
        assert!(a.is_active());
        a.finish(bg);
        assert!(!a.is_active());
        assert_eq!(a.finish(bg), None);
    }

    #[test]
    fn errors_count_while_closed_and_log_is_capped() {
        let mut a = Activity::default();
        a.log(NoticeKind::Err, "boom");
        assert_eq!(a.unseen_errors, 1);
        a.set_open(true);
        assert_eq!(a.unseen_errors, 0);
        for i in 0..LOG_LEN + 10 {
            a.log(NoticeKind::Ok, format!("{i}"));
        }
        assert_eq!(a.entries().count(), LOG_LEN);
        assert_eq!(a.entries().next().unwrap().text, format!("{}", LOG_LEN + 9));
    }

    #[test]
    fn indeterminate_until_total_known() {
        let p = Progress::new();
        assert_eq!(p.fraction(), None);
        p.set(5, 10);
        assert_eq!(p.fraction(), Some(0.5));
        p.set(20, 10);
        assert_eq!(p.fraction(), Some(1.0));
    }

    #[test]
    fn formats() {
        assert_eq!(fmt_duration(Duration::from_millis(420)), "0.4s");
        assert_eq!(fmt_duration(Duration::from_secs(42)), "42s");
        assert_eq!(fmt_duration(Duration::from_secs(185)), "3m 05s");
        assert_eq!(fmt_age(Duration::from_secs(2)), "just now");
        assert_eq!(fmt_age(Duration::from_secs(300)), "5m ago");
        use chrono::TimeZone;
        let t = chrono::Local.with_ymd_and_hms(2026, 10, 25, 14, 41, 9).unwrap();
        assert_eq!(fmt_clock(&t), "2:41 PM");
    }
}
