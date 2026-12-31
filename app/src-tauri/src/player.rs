//! Playing sound while the video plays. The sound card's own clock is the master clock:
//! the picture follows it, so sound and picture never drift apart.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use lara_core::model::Project;
use lara_media::sound::{mix, Bank};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Shared {
    playing: bool,
    /// A short bit of sound is playing because the playhead was dragged.
    snippet: bool,
    /// Seconds into the timeline.
    pos: f64,
    project: Arc<Project>,
    bank: Bank,
}

#[derive(Clone)]
pub struct Player {
    shared: Arc<Mutex<Shared>>,
    thread: std::thread::Thread,
}

impl Player {
    pub fn start() -> Player {
        let shared = Arc::new(Mutex::new(Shared { playing: false, snippet: false, pos: 0.0, project: Arc::new(Project::new("")), bank: Bank::new() }));
        let for_thread = shared.clone();
        let thread = std::thread::spawn(move || {
            // Where one device both plays and records, macOS asks for the microphone as soon as sound opens, so on a
            // Mac it opens with the first playback rather than when Lara starts.
            while cfg!(target_os = "macos") && !for_thread.lock().is_ok_and(|s| s.playing) {
                std::thread::park();
            }
            // The stream must stay alive on the thread that made it.
            let _stream = open(for_thread.clone());
            if _stream.is_none() {
                // No usable sound device: keep time with the computer's clock instead.
                let mut last = Instant::now();
                loop {
                    std::thread::sleep(Duration::from_millis(4));
                    let now = Instant::now();
                    if let Ok(mut s) = for_thread.lock() {
                        if s.playing {
                            s.pos += (now - last).as_secs_f64();
                        }
                    }
                    last = now;
                }
            }
            loop {
                std::thread::park();
            }
        });
        Player { shared, thread: thread.thread().clone() }
    }

    pub fn set_project(&self, p: Arc<Project>) {
        if let Ok(mut s) = self.shared.lock() {
            s.project = p;
        }
    }

    pub fn set_bank(&self, b: Bank) {
        if let Ok(mut s) = self.shared.lock() {
            s.bank = b;
        }
    }

    pub fn play(&self, from: f64) {
        if let Ok(mut s) = self.shared.lock() {
            s.pos = from;
            s.playing = true;
            s.snippet = false;
        }
        self.thread.unpark();
    }

    /// Play a fraction of a second of sound from `from`, as when scrubbing. Does nothing during normal playback.
    pub fn snippet(&self, from: f64) {
        {
            let mut s = self.shared.lock().unwrap();
            if s.playing && !s.snippet {
                return;
            }
            s.pos = from;
            s.playing = true;
            s.snippet = true;
        }
        self.thread.unpark();
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(130));
            if let Ok(mut s) = shared.lock() {
                if s.snippet && s.pos >= from {
                    s.playing = false;
                    s.snippet = false;
                }
            }
        });
    }

    pub fn pause(&self) -> f64 {
        let mut s = self.shared.lock().unwrap();
        s.playing = false;
        s.pos
    }

    pub fn seek(&self, to: f64) {
        self.shared.lock().unwrap().pos = to;
    }

    pub fn position(&self) -> f64 {
        self.shared.lock().unwrap().pos
    }

    pub fn playing(&self) -> bool {
        self.shared.lock().unwrap().playing
    }
}

fn open(shared: Arc<Mutex<Shared>>) -> Option<cpal::Stream> {
    let device = cpal::default_host().default_output_device()?;
    let supported = device.default_output_config().ok()?;
    if supported.sample_format() != cpal::SampleFormat::F32 {
        return None;
    }
    let config = supported.config();
    let channels = config.channels as usize;
    let rate = config.sample_rate.0;
    let mut scratch: Vec<f32> = vec![];
    let stream = device
        .build_output_stream(
            &config,
            move |data: &mut [f32], _| {
                let frames = data.len() / channels;
                let Ok(mut guard) = shared.try_lock() else {
                    data.fill(0.0);
                    return;
                };
                let s = &mut *guard;
                if !s.playing {
                    data.fill(0.0);
                    return;
                }
                scratch.resize(frames * 2, 0.0);
                mix(&s.project, &s.bank, s.pos, rate, &mut scratch);
                for i in 0..frames {
                    let (l, r) = (scratch[i * 2], scratch[i * 2 + 1]);
                    for c in 0..channels {
                        data[i * channels + c] = match (channels, c) {
                            (1, _) => (l + r) / 2.0,
                            (_, 0) => l,
                            (_, 1) => r,
                            _ => 0.0,
                        };
                    }
                }
                s.pos += frames as f64 / rate as f64;
            },
            |e| eprintln!("sound error: {e}"),
            None,
        )
        .ok()?;
    stream.play().ok()?;
    Some(stream)
}
