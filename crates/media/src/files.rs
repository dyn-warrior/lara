//! Looking at the disk for the library: which files are there, finding moved ones, making stand-in files
//! (proxies), bringing files in with copies, and moving files to the recycle bin.

use crate::ffmpeg;
use lara_core::model::{Id, Media};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// The first file a library path stands for: the path itself, or the first numbered picture of a sequence.
fn first_file(path: &str) -> String {
    let Some((pattern, _, start)) = ffmpeg::sequence_of(path) else { return path.to_string() };
    // %04d, %d and so on.
    let Some(at) = pattern.find('%') else { return pattern };
    let rest = &pattern[at + 1..];
    let width: usize = rest.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().trim_start_matches('0').parse().unwrap_or(0);
    let after = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    let number = if width > 0 { format!("{start:0width$}") } else { start.to_string() };
    format!("{}{}{}", &pattern[..at], number, after.strip_prefix('d').unwrap_or(after))
}

pub fn stat(path: &str) -> Option<(u64, u64)> {
    let path = &first_file(path);
    let m = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let when = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    Some((m.len(), when))
}

/// A file's details for the library, with its size and time of last change.
pub fn file_info(path: &str) -> Result<Value, String> {
    let mut v = ffmpeg::probe(path)?;
    if let Some((size, when)) = stat(path) {
        v["size"] = json!(size);
        v["modified"] = json!(when);
    }
    Ok(v)
}

/// What is on the disk for each file of the library: `{id: {exists, size, modified}}`.
pub fn present(media: &[Media]) -> Value {
    let mut o = serde_json::Map::new();
    for m in media {
        let s = stat(&m.path);
        o.insert(m.id.to_string(), json!({ "exists": s.is_some(), "size": s.map_or(0, |x| x.0), "modified": s.map_or(0, |x| x.1) }));
    }
    Value::Object(o)
}

pub fn proxies_present(media: &[Media]) -> Value {
    let mut o = serde_json::Map::new();
    for m in media {
        if let Some(p) = &m.proxy {
            o.insert(m.id.to_string(), json!(stat(p).is_some()));
        }
    }
    Value::Object(o)
}

pub fn name_of(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

fn parent_of(path: &str) -> String {
    path.rsplit_once(['/', '\\']).map(|(a, _)| a.to_string()).unwrap_or_default()
}

/// Look for files by name in a folder and the folders inside it (to a sensible depth).
pub fn find_by_name(folder: &str, wanted: &[(Id, String)], exact: bool) -> BTreeMap<Id, Vec<String>> {
    let mut found: BTreeMap<Id, Vec<String>> = BTreeMap::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(PathBuf::from(folder), 0)];
    let mut seen = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            seen += 1;
            if seen > 200_000 {
                return found;
            }
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if depth < 10 {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            for (id, want) in wanted {
                let w = want.to_lowercase();
                let stem = w.rsplit_once('.').map_or(w.as_str(), |(a, _)| a);
                if name == w || (!exact && name.starts_with(stem)) {
                    found.entry(*id).or_default().push(path.to_string_lossy().to_string());
                }
            }
        }
    }
    found
}

/// For the missing files: where they are now, by changing the start of the path or by looking through a folder.
pub fn relink_candidates(media: &[Media], lost: &[Id], from: Option<&str>, to: Option<&str>, folder: Option<&str>) -> Value {
    let mut out = serde_json::Map::new();
    let wanted: Vec<(Id, String)> = media.iter().filter(|m| lost.contains(&m.id)).map(|m| (m.id, name_of(&m.path))).collect();
    let by_folder = folder.map(|f| find_by_name(f, &wanted, true));
    for m in media.iter().filter(|m| lost.contains(&m.id)) {
        let path = match (from, to, &by_folder) {
            (Some(f), Some(t), _) if m.path.to_lowercase().starts_with(&f.to_lowercase()) => Some(format!("{t}{}", &m.path[f.len()..])),
            (_, _, Some(found)) => found.get(&m.id).and_then(|v| v.first().cloned()),
            _ => None,
        };
        let Some(path) = path else { continue };
        if let Ok(info) = file_info(&path) {
            out.insert(m.id.to_string(), json!({ "path": path, "info": info }));
        }
    }
    Value::Object(out)
}

/// Other missing files that sit beside a file just linked.
pub fn neighbours(media: &[Media], lost: &[Id], except: Id, new_path: &str) -> Value {
    let dir = parent_of(new_path);
    let mut out = serde_json::Map::new();
    for m in media.iter().filter(|m| lost.contains(&m.id) && m.id != except) {
        let candidate = format!("{dir}/{}", name_of(&m.path));
        if let Ok(info) = file_info(&candidate) {
            out.insert(m.id.to_string(), json!({ "path": candidate, "info": info }));
        }
    }
    Value::Object(out)
}

// ---- proxies -----------------------------------------------------------------------------------

fn codec_args(preset: &str) -> (Vec<&'static str>, &'static str) {
    match preset {
        p if p.starts_with("prores_lt") => (vec!["-c:v", "prores_ks", "-profile:v", "1", "-pix_fmt", "yuv422p10le", "-c:a", "pcm_s16le"], "mov"),
        p if p.starts_with("prores") => (vec!["-c:v", "prores_ks", "-profile:v", "0", "-pix_fmt", "yuv422p10le", "-c:a", "pcm_s16le"], "mov"),
        _ => (vec!["-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "128k"], "mp4"),
    }
}

/// Make the stand-in files of a plan (as returned by `media.create-proxies`). `progress` gets (file number, files, 0 to 1
/// in that file) and returns false to stop. Returns what was made: file number to path.
pub fn run_plan(plan: &Value, preset: &str, scale: f64, dest: &str, progress: &mut dyn FnMut(usize, usize, f64) -> bool) -> Result<BTreeMap<Id, String>, String> {
    std::fs::create_dir_all(dest).map_err(|e| format!("Lara could not make the folder {dest} ({e})."))?;
    let items = plan.as_array().ok_or("There is nothing to make.")?;
    let mut made = BTreeMap::new();
    let (args, ext) = codec_args(preset);
    for (n, item) in items.iter().enumerate() {
        let (Some(id), Some(src)) = (item["item"].as_u64(), item["source"].as_str()) else { continue };
        let out = format!("{}/{}_{}_{}.{ext}", dest.trim_end_matches(['/', '\\']), item["stem"].as_str().unwrap_or("file"), id, preset);
        let total = ffmpeg::probe(src).ok().and_then(|v| v["duration"].as_f64()).unwrap_or(0.0).max(0.001);
        let vf = format!("scale=trunc(iw*{scale}/2)*2:trunc(ih*{scale}/2)*2");
        let mut child = ffmpeg::tool("ffmpeg")
            .args(["-y", "-v", "error", "-nostats", "-progress", "pipe:1", "-i", src, "-vf", &vf])
            .args(&args)
            .arg(&out)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Lara could not start FFmpeg to make a proxy ({e})."))?;
        let mut stopped = false;
        if let Some(stdout) = child.stdout.take() {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
                    if !progress(n, items.len(), (us / 1e6 / total).clamp(0.0, 1.0)) {
                        stopped = true;
                        let _ = child.kill();
                        break;
                    }
                }
            }
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        if stopped {
            let _ = std::fs::remove_file(&out);
            return Err("Stopped.".into());
        }
        if !status.success() || stat(&out).is_none() {
            let _ = std::fs::remove_file(&out);
            return Err(format!("FFmpeg could not make a proxy of {}.", name_of(src)));
        }
        progress(n, items.len(), 1.0);
        made.insert(id, out);
    }
    Ok(made)
}

/// The size of a proxy picture compared with the original, for a preset.
pub fn scale_of(preset: &str) -> f64 {
    lara_core::commands::media::PRESETS.iter().find(|p| p.0 == preset).map_or(0.5, |p| p.3)
}

// ---- bringing files in ------------------------------------------------------------------------

/// Apply the "what happens to files brought in" setting to one file. Returns the file to put in the library.
pub fn ingest_copy(src: &str, ingest: &lara_core::model::Ingest) -> Result<String, String> {
    if !ingest.enabled || !matches!(ingest.action.as_str(), "copy" | "copyAndCreateProxies" | "transcode") {
        return Ok(src.to_string());
    }
    let dest = ingest.destination.trim_end_matches(['/', '\\']);
    std::fs::create_dir_all(dest).map_err(|e| format!("Lara could not make the folder {dest} ({e})."))?;
    let name = name_of(src);
    let unique = |name: &str| -> String {
        let mut candidate = format!("{dest}/{name}");
        let (stem, ext) = name.rsplit_once('.').map_or((name, ""), |(a, b)| (a, b));
        let mut n = 1;
        while Path::new(&candidate).exists() {
            candidate = format!("{dest}/{stem} ({n}){}", if ext.is_empty() { String::new() } else { format!(".{ext}") });
            n += 1;
        }
        candidate
    };
    if ingest.action == "transcode" {
        let stem = name.rsplit_once('.').map_or(name.as_str(), |(a, _)| a);
        let out = unique(&format!("{stem}.mov"));
        let status = ffmpeg::tool("ffmpeg")
            .args(["-y", "-v", "error", "-i", src, "-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le", "-c:a", "pcm_s16le", &out])
            .status()
            .map_err(|e| format!("Lara could not start FFmpeg to convert {name} ({e})."))?;
        if !status.success() {
            let _ = std::fs::remove_file(&out);
            return Err(format!("FFmpeg could not convert {name}."));
        }
        return Ok(out);
    }
    let out = unique(&name);
    std::fs::copy(src, &out).map_err(|e| format!("Lara could not copy {name} to {dest} ({e})."))?;
    Ok(out)
}

// ---- the recycle bin --------------------------------------------------------------------------

/// Open a file in the program the system uses for it.
pub fn launch(path: &str) -> Result<(), String> {
    if stat(path).is_none() {
        return Err(format!("{} is not there to open.", name_of(path)));
    }
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", path]);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg(path);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(path);
        c
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let status = cmd.status().map_err(|e| format!("Lara could not open {} ({e}).", name_of(path)))?;
    if status.success() { Ok(()) } else { Err(format!("Lara could not open {}.", name_of(path))) }
}

/// Move one file to the Mac's Trash. The Finder does it for files on another disk, which have a Trash of their own.
fn to_trash(path: &str) -> Result<(), String> {
    let from = Path::new(path);
    let bin = PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".Trash");
    let (stem, ext) = (from.file_stem().unwrap_or_default().to_string_lossy().to_string(), from.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default());
    let to = (1..).map(|n| bin.join(if n == 1 { format!("{stem}{ext}") } else { format!("{stem} {n}{ext}") })).find(|p| std::fs::symlink_metadata(p).is_err());
    if to.is_some_and(|to| std::fs::rename(from, to).is_ok()) {
        return Ok(());
    }
    let script = "on run argv\ntell application \"Finder\" to delete (POSIX file (item 1 of argv) as alias)\nend run";
    let ok = std::process::Command::new("osascript").args(["-e", script, path]).output().is_ok_and(|o| o.status.success());
    if ok && stat(path).is_none() { Ok(()) } else { Err(format!("Lara could not move {} to the Trash.", name_of(path))) }
}

/// Move files to the recycle bin, so they can be got back.
pub fn recycle(paths: &[String]) -> Result<(), String> {
    if cfg!(target_os = "macos") {
        return paths.iter().filter(|p| stat(p).is_some()).try_for_each(|p| to_trash(p));
    }
    if !cfg!(windows) {
        return Err("Lara cannot move files to the trash on this system.".into());
    }
    for p in paths {
        if stat(p).is_none() {
            continue;
        }
        let quoted = p.replace('\'', "''");
        let script = format!("Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile('{quoted}', 'OnlyErrorDialogs', 'SendToRecycleBin')");
        let out = std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script]).output().map_err(|e| format!("Lara could not move {p} to the recycle bin ({e})."))?;
        if !out.status.success() || stat(p).is_some() {
            return Err(format!("Lara could not move {} to the recycle bin.", name_of(p)));
        }
    }
    Ok(())
}
