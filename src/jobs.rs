//! Job centre: every progress bar shown by any tab (`widgets::progress`) and the library scan is registered here,
//! so that all running and recently finished tasks can be seen in one window.
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct JobView {
    pub label: String,
    pub done: usize,
    pub total: usize,
    pub started: Instant,
    pub ended: Option<Instant>,
}

impl JobView {
    pub fn running(&self) -> bool {
        self.ended.is_none()
    }
    pub fn eta(&self) -> Option<Duration> {
        if self.done == 0 || self.total <= self.done || !self.running() {
            return None;
        }
        let el = self.started.elapsed().as_secs_f64();
        Some(Duration::from_secs_f64(el / self.done as f64 * (self.total - self.done) as f64))
    }
}

struct Entry {
    v: JobView,
    last_seen: Instant,
}

static JOBS: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

/// Called every frame while a job is shown.
pub fn seen(label: &str, done: usize, total: usize) {
    let mut g = JOBS.lock().unwrap();
    let now = Instant::now();
    match g.iter_mut().find(|e| e.v.ended.is_none() && e.v.label == label) {
        Some(e) => {
            e.v.done = done;
            e.v.total = total;
            e.last_seen = now;
            if total > 0 && done >= total {
                e.v.ended = Some(now);
            }
        }
        None => g.push(Entry { v: JobView { label: label.to_string(), done, total, started: now, ended: None }, last_seen: now }),
    }
}

/// A job that is no longer drawn has finished (or was stopped).
fn sweep(g: &mut Vec<Entry>) {
    let now = Instant::now();
    for e in g.iter_mut() {
        if e.v.ended.is_none() && e.last_seen.elapsed() > Duration::from_millis(1800) {
            e.v.ended = Some(e.last_seen);
        }
    }
    if g.len() > 40 {
        let cut = g.len() - 40;
        g.drain(..cut);
    }
    let _ = now;
}

pub fn snapshot() -> Vec<JobView> {
    let mut g = JOBS.lock().unwrap();
    sweep(&mut g);
    g.iter().map(|e| e.v.clone()).collect()
}

pub fn active() -> usize {
    let mut g = JOBS.lock().unwrap();
    sweep(&mut g);
    g.iter().filter(|e| e.v.ended.is_none()).count()
}

pub fn clear_finished() {
    JOBS.lock().unwrap().retain(|e| e.v.ended.is_none());
}
