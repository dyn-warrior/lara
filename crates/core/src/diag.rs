//! What Lara has been doing: a log of problems, background jobs, and how long commands take.

use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize)]
pub struct Event {
    pub id: u64,
    /// info, warning or error.
    pub level: String,
    pub text: String,
    /// Seconds since the computer's epoch.
    pub at: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Job {
    pub id: u64,
    /// export, proxies, ...
    pub kind: String,
    pub title: String,
    /// running, done, failed or cancelled.
    pub state: String,
    pub progress: f64,
    pub message: String,
    pub started: u64,
    pub cancel: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Perf {
    pub runs: u64,
    pub total_us: u64,
    /// (command, calls, total microseconds, slowest microseconds)
    pub per: BTreeMap<String, (u64, u64, u64)>,
}

#[derive(Clone, Debug, Default)]
pub struct Diag {
    pub events: Vec<Event>,
    pub next_event: u64,
    pub jobs: Vec<Job>,
    pub next_job: u64,
    pub perf: Perf,
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

const MAX_EVENTS: usize = 500;
const MAX_JOBS: usize = 60;

impl Diag {
    pub fn log(&mut self, level: &str, text: String) {
        self.next_event += 1;
        self.events.push(Event { id: self.next_event, level: level.to_string(), text, at: now() });
        if self.events.len() > MAX_EVENTS {
            self.events.remove(0);
        }
    }

    pub fn timed(&mut self, command: &str, micros: u64) {
        self.perf.runs += 1;
        self.perf.total_us += micros;
        let e = self.perf.per.entry(command.to_string()).or_insert((0, 0, 0));
        e.0 += 1;
        e.1 += micros;
        e.2 = e.2.max(micros);
    }

    pub fn job_start(&mut self, kind: &str, title: &str) -> u64 {
        self.next_job += 1;
        self.jobs.push(Job { id: self.next_job, kind: kind.into(), title: title.into(), state: "running".into(), progress: 0.0, message: String::new(), started: now(), cancel: false });
        // Old finished jobs are forgotten.
        while self.jobs.len() > MAX_JOBS {
            match self.jobs.iter().position(|j| j.state != "running") {
                Some(i) => { self.jobs.remove(i); }
                None => break,
            }
        }
        self.next_job
    }

    pub fn job_progress(&mut self, id: u64, progress: f64, message: &str) {
        if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
            j.progress = progress.clamp(0.0, 1.0);
            if !message.is_empty() {
                j.message = message.to_string();
            }
        }
    }

    pub fn job_finish(&mut self, id: u64, state: &str, message: &str) {
        let mut note = None;
        if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
            j.state = if j.cancel && state == "failed" { "cancelled".into() } else { state.to_string() };
            if state == "done" {
                j.progress = 1.0;
            }
            j.message = message.to_string();
            note = Some((j.state.clone(), j.title.clone()));
        }
        if let Some((st, title)) = note {
            match st.as_str() {
                "failed" => self.log("error", format!("{title} failed: {message}")),
                "cancelled" => self.log("info", format!("{title} was stopped.")),
                _ => {}
            }
        }
    }

    pub fn cancelled(&self, id: u64) -> bool {
        self.jobs.iter().find(|j| j.id == id).map_or(true, |j| j.cancel)
    }
}
