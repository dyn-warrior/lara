//! Relighting a clip of a person, on this computer and free (`engines/relight/relight.py`, run by Lara's own
//! Python toolbox): the person is cut out on every frame, given a rounded shape, and lit again with a key light
//! from a chosen direction and colour, a rim light on the far edge, and a dimmed, tinted background.

use crate::agent::{Cx, Kind, Out, Plugin, ToolDef, View};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

const SCRIPT: &str = include_str!("../../../engines/relight/relight.py");

/// Lara's toolbox Python (it has MediaPipe, OpenCV and NumPy); None when the toolbox is not installed.
pub fn toolbox_python() -> Option<PathBuf> {
    let p = crate::settings::data_dir().join("tools").join("py").join(if cfg!(windows) { "Scripts/python.exe" } else { "bin/python" });
    p.is_file().then_some(p)
}

fn colour(s: &str, fallback: &str) -> String {
    let t = s.trim().trim_start_matches('#');
    if t.len() == 6 && t.chars().all(|c| c.is_ascii_hexdigit()) { format!("#{t}") } else { fallback.to_string() }
}

pub struct Relight;

impl Plugin for Relight {
    fn name(&self) -> &str {
        "relight"
    }
    fn tools(&self, _v: &View) -> Vec<ToolDef> {
        vec![ToolDef::new(
            "relight_clip",
            "Relight a video of a person (free, on this computer): cut the person out, put a key light on them from `angle` (degrees: 0 from the right, 90 from above, 180 from the left) in `color`, a rim light in `rim_color` on the far edge, and dim and tint the background. Strengths 0 to 100. Use `start`/`end` (seconds in the file) to relight only the part used. Writes a new file, adds it to the library (and the timeline at `at`), and a before/after picture to look at with see_image.",
            json!({ "type": "object", "properties": {
                "file": { "type": "string", "description": "The video file (a library item's path)." },
                "angle": { "type": "number" }, "color": { "type": "string" }, "strength": { "type": "number" },
                "rim": { "type": "number" }, "rim_color": { "type": "string" },
                "background": { "type": "number" }, "bg_color": { "type": "string" },
                "start": { "type": "number" }, "end": { "type": "number" }, "at": { "type": "number" }, "track": { "type": "integer" } }, "required": ["file"] }),
            Kind::Edit,
        ).limit(Duration::from_secs(1800))]
    }
    fn call(&self, name: &str, args: &Value, cx: &Cx) -> Option<Out> {
        if name != "relight_clip" {
            return None;
        }
        let file = PathBuf::from(args["file"].as_str().unwrap_or("").trim());
        if !file.is_file() {
            return Some(Out::fail(format!("No video at {}. Give a library item's file path.", file.display())));
        }
        let Some(py) = toolbox_python() else {
            return Some(Out::fail("Lara's Python toolbox is not installed (it holds the person cut-out model)."));
        };
        let dir = crate::settings::cache_dir().join("engines").join("relight");
        let script = dir.join("relight.py");
        if std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&script, SCRIPT)).is_err() {
            return Some(Out::fail("Lara could not write the relight engine."));
        }
        let out_dir = match cx.project_dir {
            Some(p) => p.join("Lara renders"),
            None => crate::settings::data_dir().join("renders"),
        };
        let _ = std::fs::create_dir_all(&out_dir);
        let stem: String = file.file_stem().map(|s| s.to_string_lossy().chars().filter(|c| c.is_alphanumeric() || *c == '-').take(40).collect()).unwrap_or_default();
        let out = out_dir.join(format!("{stem}-relit-{}.mp4", crate::agent::unique() % 100_000));
        let num = |k: &str, d: f64, lo: f64, hi: f64| format!("{}", args[k].as_f64().unwrap_or(d).clamp(lo, hi));
        let s = |k: &str| args[k].as_str().unwrap_or("").to_string();
        let mut c = std::process::Command::new(py);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        c.arg("-I").arg(&script).arg(&file).arg(&out)
            .args(["--angle", &num("angle", 135.0, -360.0, 360.0), "--strength", &num("strength", 60.0, 0.0, 100.0), "--rim", &num("rim", 40.0, 0.0, 100.0), "--background", &num("background", 45.0, 0.0, 100.0)])
            .args(["--color", &colour(&s("color"), "#ffb070"), "--rim-color", &colour(&s("rim_color"), "#70a0ff"), "--bg-color", &colour(&s("bg_color"), "#101828")]);
        if let Some(v) = args["start"].as_f64() {
            c.args(["--start", &format!("{v}")]);
        }
        if let Some(v) = args["end"].as_f64() {
            c.args(["--end", &format!("{v}")]);
        }
        c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        let o = match c.output() {
            Ok(o) => o,
            Err(e) => return Some(Out::fail(format!("The relight engine did not start ({e})."))),
        };
        let said = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
        if !o.status.success() || !out.is_file() {
            let why: String = said.lines().filter(|l| l.contains("STOPPED") || l.contains("Error") || l.contains("error")).take(4).collect::<Vec<_>>().join(" ");
            return Some(Out::fail(format!("Relighting did not work. {}", if why.is_empty() { said.chars().rev().take(300).collect::<String>().chars().rev().collect() } else { why })));
        }
        let check = out.with_file_name(format!("{}-check.jpg", out.file_stem().unwrap().to_string_lossy()));
        Some(match crate::motion::add_and_place(&cx.rt.host, &out, &format!("{stem} relit"), args["at"].as_f64(), args["track"].as_u64(), Some(false)) {
            Ok(mut v) => {
                v["file"] = json!(out.display().to_string());
                v["before_after"] = json!(check.display().to_string());
                Out::ok(v)
            }
            Err(e) => Out::fail(e),
        })
    }
}
