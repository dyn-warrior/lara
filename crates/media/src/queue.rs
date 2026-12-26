//! Doing the exports of the queue, one after another.

use crate::export::{export, Job};
use lara_core::commands::exporting::{job_finish, job_progress, next_job};
use lara_core::Session;

/// Work through the queue until it is empty or stopped. `with` gives access to the session (the app keeps it
/// behind a lock; the command-line tool keeps it in a cell). `changed` is told whenever something moved.
pub fn run_queue(with: &dyn Fn(&mut dyn FnMut(&mut Session)), changed: &dyn Fn()) {
    loop {
        let mut next = None;
        with(&mut |s| next = next_job(s));
        let Some(item) = next else { break };
        changed();
        if let Some(dir) = std::path::Path::new(&item.path).parent().filter(|d| !d.as_os_str().is_empty()) {
            let _ = std::fs::create_dir_all(dir);
        }
        let job = Job { path: item.path.clone(), settings: item.settings.clone(), from: item.from, to: item.to };
        let outcome = export(&item.project, &job, &mut |p| {
            let mut keep = true;
            with(&mut |s| keep = job_progress(s, item.id, p));
            keep
        });
        with(&mut |s| job_finish(s, item.id, outcome.clone()));
        changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffmpeg;
    use serde_json::json;
    use std::cell::RefCell;

    fn film(dir: &std::path::Path) -> Option<String> {
        let f = dir.join("src.mp4");
        let ok = ffmpeg::tool("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=3", "-f", "lavfi", "-i", "sine=frequency=440:d=3", "-shortest", "-pix_fmt", "yuv420p"]).arg(&f).status().map(|s| s.success()).unwrap_or(false);
        ok.then(|| f.to_string_lossy().to_string())
    }

    #[test]
    fn the_queue_writes_its_files_in_order_and_reports_failures_and_cancels() {
        let dir = std::env::temp_dir().join("lara_queue_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let Some(src) = film(&dir) else { return };
        let mut s = Session::new("Queue");
        let m = s.run("media.add", &ffmpeg::probe(&src).unwrap()).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m, "at": 0.0, "mode": "insert"})).unwrap();
        let out = |n: &str| dir.join(n).to_string_lossy().to_string();
        s.run("queue.add", &json!({"preset": "tiny", "path": out("one.mp4")})).unwrap();
        s.run("queue.add", &json!({"preset": "wav", "path": out("two.wav")})).unwrap();
        // A folder that cannot be made: this one fails and the next still runs.
        s.run("queue.add", &json!({"preset": "tiny", "path": "Z:/no/such/drive/three.mp4"})).unwrap();
        s.run("queue.add", &json!({"preset": "png", "path": out("frames/four"), "range": "custom", "startSeconds": 0, "endSeconds": 0.2})).unwrap();
        s.run("queue.start", &json!({})).unwrap();
        let cell = RefCell::new(s);
        let changes = std::cell::Cell::new(0);
        run_queue(&|f| f(&mut cell.borrow_mut()), &|| changes.set(changes.get() + 1));
        let s = cell.into_inner();
        let states: Vec<&str> = s.queue.iter().map(|q| q.state.as_str()).collect();
        assert_eq!(states, vec!["done", "done", "failed", "done"], "{:?}", s.queue.iter().map(|q| q.error.clone()).collect::<Vec<_>>());
        assert!(changes.get() >= 8);
        assert!(!s.queue_active);
        assert_eq!(ffmpeg::probe(&out("one.mp4")).unwrap()["width"], 640);
        assert!(std::path::Path::new(&out("two.wav")).exists());
        assert!(std::fs::read_dir(dir.join("frames")).unwrap().count() >= 5, "pictures for a fifth of a second at 30 a second");
        assert!(!s.queue[2].error.is_empty());
        assert!(s.diag.jobs.iter().filter(|j| j.kind == "export").count() == 4 && s.diag.jobs.iter().any(|j| j.state == "failed"));
        // A cancel during the work leaves a cancelled item and no half file.
        let mut t = Session::new("Cancel");
        let m = t.run("media.add", &ffmpeg::probe(&src).unwrap()).unwrap()["media"].as_u64().unwrap();
        t.run("clip.add", &json!({"media": m, "at": 0.0, "mode": "insert"})).unwrap();
        t.run("queue.add", &json!({"preset": "youtube", "path": out("cancelled.mp4"), "start": true})).unwrap();
        let cell = RefCell::new(t);
        let first = std::cell::Cell::new(true);
        run_queue(&|f| {
            f(&mut cell.borrow_mut());
            // After the first progress report, ask to cancel the running export.
            if first.replace(false) {
                return;
            }
            let _ = cell.borrow_mut().run("queue.cancel", &json!({}));
        }, &|| {});
        let t = cell.into_inner();
        assert_eq!(t.queue[0].state, "cancelled");
        assert!(!std::path::Path::new(&out("cancelled.mp4")).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
