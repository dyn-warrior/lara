//! The files Lara keeps for projects: automatic copies, templates, and made-up footage. Finds the folders
//! and lists what is in them for the commands in the engine.

use crate::files::stat;
use lara_core::Session;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn slashes(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

pub fn autosave_dir(s: &Session) -> String {
    s.project.scratch.get("autoSave").cloned().unwrap_or_else(|| slashes(&crate::settings::data_dir().join("autosave")))
}

pub fn templates_dir() -> String {
    slashes(&crate::settings::data_dir().join("templates"))
}

pub fn demo_dir() -> String {
    slashes(&crate::settings::data_dir().join("demo"))
}

/// Where footage Lara makes is put: the project's chosen folder, a folder beside the saved project, or Lara's own.
pub fn generated_dir(s: &Session) -> String {
    if let Some(d) = s.project.scratch.get("captured") {
        return d.clone();
    }
    match s.path.as_deref().and_then(|p| Path::new(p).parent().map(PathBuf::from)).filter(|d| !d.as_os_str().is_empty()) {
        Some(d) => slashes(&d.join("Generated Media")),
        None => slashes(&crate::settings::data_dir().join("generated")),
    }
}

fn safe(name: &str) -> String {
    let t: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    if t.trim().is_empty() { "Untitled".into() } else { t.trim().to_string() }
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The path an automatic copy of this project goes to now.
pub fn autosave_path(s: &Session) -> String {
    format!("{}/{}-{}.lara", autosave_dir(s), safe(&s.project.name), now())
}

fn lara_files(dir: &str) -> Vec<PathBuf> {
    std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().map_or(false, |e| e == "lara")).collect()).unwrap_or_default()
}

/// Automatic copies in a folder: id (file name), path, size, time, project name, where it was saved, and whether
/// it holds work newer than that saved file.
pub fn list_autosaves(dir: &str) -> Vec<Value> {
    let week = 7 * 24 * 3600;
    let mut out = vec![];
    for p in lara_files(dir) {
        let path = slashes(&p);
        let Some((size, modified)) = stat(&path) else { continue };
        let head: Value = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let origin = head["origin"].as_str().map(str::to_string);
        let newer = match &origin {
            Some(o) => stat(o).map_or(true, |(_, saved)| modified > saved),
            None => now().saturating_sub(modified) < week,
        };
        out.push(json!({
            "id": p.file_name().map(|n| n.to_string_lossy().to_string()), "path": path, "size": size, "modified": modified,
            "name": head["name"], "origin": origin, "newer": newer,
        }));
    }
    out
}

/// Keep only the newest `keep` automatic copies of a project.
pub fn prune_autosaves(dir: &str, project: &str, keep: usize) {
    let mut mine: Vec<(u64, String)> = list_autosaves(dir).into_iter().filter(|f| f["name"] == json!(project)).map(|f| (f["modified"].as_u64().unwrap_or(0), f["path"].as_str().unwrap_or("").to_string())).collect();
    mine.sort_by_key(|(m, _)| std::cmp::Reverse(*m));
    for (_, p) in mine.into_iter().skip(keep.max(1)) {
        let _ = std::fs::remove_file(p);
    }
}

pub fn list_templates() -> Vec<Value> {
    lara_files(&templates_dir())
        .into_iter()
        .map(|p| json!({ "name": p.file_stem().map(|n| n.to_string_lossy().to_string()), "path": slashes(&p), "modified": stat(&slashes(&p)).map_or(0, |x| x.1) }))
        .collect()
}

/// What an ffprobe says about a file, in plain terms.
pub fn detail(path: &str) -> Result<Value, String> {
    if !Path::new(path).is_file() {
        return Err(format!("Lara could not find the file {path}."));
    }
    let out = crate::ffmpeg::tool("ffprobe").args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams", path]).output().map_err(|e| format!("Lara could not start FFmpeg's reader ({e})."))?;
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| format!("Lara could not read {path}."))?;
    let rate = |x: &Value| -> Option<f64> {
        let t = x.as_str()?;
        let (a, b) = t.split_once('/')?;
        let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
        (b > 0.0).then(|| a / b)
    };
    let streams: Vec<Value> = v["streams"].as_array().cloned().unwrap_or_default().iter().map(|s| {
        json!({
            "kind": s["codec_type"], "codec": s["codec_name"], "profile": s["profile"], "width": s["width"], "height": s["height"], "fps": rate(&s["avg_frame_rate"]),
            "pixelFormat": s["pix_fmt"], "channels": s["channels"], "sampleRate": s["sample_rate"].as_str().and_then(|x| x.parse::<u64>().ok()), "bitRate": s["bit_rate"].as_str().and_then(|x| x.parse::<u64>().ok()),
            "language": s["tags"]["language"],
        })
    }).collect();
    Ok(json!({
        "container": v["format"]["format_long_name"], "seconds": v["format"]["duration"].as_str().and_then(|x| x.parse::<f64>().ok()),
        "bytes": v["format"]["size"].as_str().and_then(|x| x.parse::<u64>().ok()), "bitRate": v["format"]["bit_rate"].as_str().and_then(|x| x.parse::<u64>().ok()), "streams": streams,
    }))
}

/// Show a file in the system's file manager.
pub fn reveal(path: &str) -> Result<(), String> {
    if crate::files::stat(path).is_none() {
        return Err(format!("{} is not there to show.", crate::files::name_of(path)));
    }
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("explorer");
        c.arg(format!("/select,{}", path.replace('/', "\\")));
        c
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.args(["-R", path]);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(Path::new(path).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| ".".into()));
        c
    };
    // The file manager reports failure even when it opened, so only starting it matters.
    cmd.spawn().map(|_| ()).map_err(|e| format!("Lara could not open the file manager ({e})."))
}
