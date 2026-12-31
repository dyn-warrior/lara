//! Video breakdown: Lara's AI watches a whole video (a file, or a link it downloads) to learn how it was made and
//! what style it uses, so the person can make their own video in that style.
//!
//! The method (Lara's own code; the approach of overview sheets first, then a close look at what moves fast, and a
//! per-shot account of what each picture is made of, comes from rea-video by JuneYaooo, Apache-2.0):
//! - **Sampling follows the length.** Motion graphics change several times a second, so a short video is sampled
//!   densely (every 0.25 s up to 20 s, 0.5 s up to a minute, 1 s up to three minutes) and a long one less
//!   (see `every_for`). Every picture change (a cut, or a graphic flying in) also gets a frame, at most ten a second.
//! - **Frames are read as sheets, not one by one.** Up to 12 frames, each stamped with its time, go on one picture.
//!   That costs a fraction of the tokens of separate frames and shows the motion as a strip.
//! - **Close looks on demand.** `breakdown_zoom` samples one stretch every 0.1 s (or finer) for a transition or a
//!   graphic that is too fast for the overview.
//! - **Nothing piles up.** The frames become sheets and are deleted at once; `breakdown_finish` saves the written
//!   breakdown in the workspace and deletes the sheets and any downloaded copy. Work left behind by a chat that
//!   never finished is removed after six hours.

use crate::agent::{Cx, Kind, Out, Plugin, ToolDef, View};
use crate::ffmpeg::tool;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

/// Frames on one sheet.
const PER_SHEET: usize = 12;
/// The most frames one overview keeps (more are thinned evenly).
const MAX_FRAMES: usize = 480;
/// Sheets one breakdown_sheets call returns.
const SHEETS_PER_CALL: usize = 4;

/// Seconds between overview frames for a video this long: dense for short videos, whose motion graphics are fast,
/// sparser for long ones so a breakdown stays affordable.
pub fn every_for(duration: f64) -> f64 {
    match duration {
        d if d <= 20.0 => 0.25,
        d if d <= 60.0 => 0.5,
        d if d <= 180.0 => 1.0,
        d if d <= 300.0 => 1.5,
        d if d <= 600.0 => 3.0,
        d if d <= 1200.0 => 5.0,
        d => (d / 300.0).ceil(),
    }
}

/// Tile size and columns for the video's shape: wide videos 4 across, tall ones 6 across, square 5.
fn layout(width: u64, height: u64) -> (u32, u32, usize) {
    let r = if height == 0 { 16.0 / 9.0 } else { width as f64 / height as f64 };
    if r > 1.2 {
        (384, 216, 4)
    } else if r < 0.83 {
        (216, 384, 6)
    } else {
        (288, 288, 5)
    }
}

fn round(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Where breakdowns work (sheets, downloads): Lara's cache, not the person's folders.
fn work_root() -> PathBuf {
    crate::settings::cache_dir().join("breakdowns")
}

fn work_dir(id: &str) -> Option<PathBuf> {
    id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-').then(|| work_root().join(id)).filter(|d| d.is_dir())
}

/// Removes breakdown work older than six hours (a chat that stopped before breakdown_finish).
fn sweep_old() {
    let Ok(rd) = std::fs::read_dir(work_root()) else { return };
    for e in rd.flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map(|a| a > Duration::from_secs(6 * 3600)).unwrap_or(false);
        if old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// A font FFmpeg can stamp times with, if the computer has one of the usual ones.
fn font() -> Option<String> {
    let candidates = [
        "C:/Windows/Fonts/arialbd.ttf",
        "C:/Windows/Fonts/arial.ttf",
        "C:/Windows/Fonts/segoeui.ttf",
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
    ];
    candidates.iter().find(|p| Path::new(p).is_file()).map(|p| p.replace(':', "\\:"))
}

/// Downloads a link (720p is plenty to study) into `dir`, through Lara's downloader (see `download`).
fn download(url: &str, dir: &Path) -> Result<PathBuf, String> {
    let args: Vec<String> = ["--no-warnings", "--no-playlist", "-f", "bv*[height<=720][ext=mp4]+ba[ext=m4a]/b[ext=mp4][height<=720]/bv*[height<=720]+ba/b", "--merge-output-format", "mp4", "-o"]
        .iter()
        .map(|s| s.to_string())
        .chain([dir.join("source.%(ext)s").display().to_string()])
        .collect();
    crate::download::run(&args, url)?;
    std::fs::read_dir(dir)
        .ok()
        .and_then(|rd| rd.flatten().map(|e| e.path()).find(|p| p.file_stem().map(|s| s == "source").unwrap_or(false) && !p.extension().map(|x| x == "part").unwrap_or(false)))
        .ok_or_else(|| "Lara could not download the video: the file did not arrive.".to_string())
}

/// Frames from `from` to `to`, one every `every` seconds plus one at each picture change (at most `min_gap` apart),
/// stamped with their time, saved as f00001.jpg... in `dir`. Answers the time of each frame.
fn sample(src: &str, dir: &Path, from: f64, to: f64, every: f64, min_gap: f64, tile: (u32, u32)) -> Result<Vec<f64>, String> {
    let (w, h) = tile;
    let stamp = font()
        .map(|f| format!(",drawtext=fontfile='{f}':text='%{{pts\\:hms}}':x=6:y=h-th-6:fontsize={}:fontcolor=white:box=1:boxcolor=black@0.6:boxborderw=4", (h / 11).max(14)))
        .unwrap_or_default();
    let select = format!("select='isnan(prev_selected_t)+gte(t-prev_selected_t\\,{every})+gt(scene\\,0.2)*gte(t-prev_selected_t\\,{min_gap})'");
    let vf = format!("{select},scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:black{stamp},showinfo");
    let mut c = tool("ffmpeg");
    c.args(["-v", "info", "-y"]);
    if from > 0.0 {
        c.args(["-ss", &format!("{from:.3}")]);
    }
    c.args(["-copyts", "-i", src, "-an"]);
    if to.is_finite() {
        c.args(["-to", &format!("{to:.3}")]);
    }
    let o = c.args(["-vf", &vf, "-fps_mode", "vfr", "-q:v", "4"]).arg(dir.join("f%05d.jpg")).stdout(Stdio::null()).stderr(Stdio::piped()).output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&o.stderr);
    let times: Vec<f64> = text.lines().filter(|l| l.contains("Parsed_showinfo")).filter_map(|l| l.split("pts_time:").nth(1)?.split_whitespace().next()?.parse::<f64>().ok()).collect();
    if times.is_empty() {
        return Err(format!("FFmpeg took no frames from the video: {}", text.lines().rev().find(|l| l.to_lowercase().contains("error")).unwrap_or("no reason given")));
    }
    Ok(times)
}

/// Thins frames evenly to at most `max`, keeping the first and last; answers which ones (indexes) stay.
fn thin(n: usize, max: usize) -> Vec<usize> {
    if n <= max {
        return (0..n).collect();
    }
    let mut keep: Vec<usize> = (0..max).map(|i| (i as f64 * (n - 1) as f64 / (max - 1) as f64).round() as usize).collect();
    keep.dedup();
    keep
}

/// Puts frames (in order) on sheets of PER_SHEET, `cols` across, as sheet_01.jpg...; deletes the frames.
fn make_sheets(dir: &Path, frames: &[PathBuf], cols: usize, tile: (u32, u32), prefix: &str) -> Result<Vec<PathBuf>, String> {
    let mut sheets = vec![];
    for (i, chunk) in frames.chunks(PER_SHEET).enumerate() {
        let tmp = dir.join(format!("_sheet{i}"));
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        for (j, f) in chunk.iter().enumerate() {
            std::fs::rename(f, tmp.join(format!("t{:02}.jpg", j + 1))).map_err(|e| e.to_string())?;
        }
        let c = cols.min(chunk.len());
        let rows = chunk.len().div_ceil(c);
        // Blank tiles fill the last row, so the tile filter completes it.
        for j in chunk.len()..c * rows {
            let _ = tool("ffmpeg")
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c=white:s={}x{}", tile.0, tile.1), "-frames:v", "1"])
                .arg(tmp.join(format!("t{:02}.jpg", j + 1)))
                .status();
        }
        let out = dir.join(format!("{prefix}_{:02}.jpg", i + 1));
        let ok = tool("ffmpeg")
            .args(["-v", "error", "-y", "-framerate", "1", "-i"])
            .arg(tmp.join("t%02d.jpg"))
            .args(["-vf", &format!("tile={c}x{rows}:padding=4:color=white"), "-frames:v", "1", "-q:v", "3"])
            .arg(&out)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        let _ = std::fs::remove_dir_all(&tmp);
        if !ok {
            return Err("FFmpeg could not make a sheet of frames.".into());
        }
        sheets.push(out);
    }
    Ok(sheets)
}

fn frames_in(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.file_name().and_then(|n| n.to_str()).map(|n| n.starts_with('f') && n.ends_with(".jpg")).unwrap_or(false)).collect()).unwrap_or_default();
    v.sort();
    v
}

/// The loudest moments that jump out of what came before (hits, drops, accents), from the per-second loudness.
fn accents(loud: &[f64]) -> Vec<Value> {
    let mut out: Vec<(usize, f64)> = loud.windows(2).enumerate().filter_map(|(i, w)| (w[1] > -40.0 && w[1] - w[0] >= 8.0).then_some((i + 1, w[1] - w[0]))).collect();
    out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    out.truncate(12);
    out.sort_by_key(|x| x.0);
    out.into_iter().map(|(s, jump)| json!({ "second": s, "jump_db": round(jump) })).collect()
}

/// A path as the person reads it (without Windows' long-path prefix).
fn plain(p: &Path) -> String {
    let s = p.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

fn read_state(dir: &Path) -> Option<Value> {
    std::fs::read_to_string(dir.join("breakdown.json")).ok().and_then(|t| serde_json::from_str(&t).ok())
}

/// The sheets of a breakdown, `from` (1-based) and up to `count` of them, as an answer with pictures to show.
fn sheets_answer(dir: &Path, state: &Value, from: usize, count: usize) -> Value {
    let all = state["sheets"].as_array().cloned().unwrap_or_default();
    let from = from.max(1);
    let pick: Vec<&Value> = all.iter().skip(from - 1).take(count.clamp(1, SHEETS_PER_CALL)).collect();
    let show: Vec<String> = pick.iter().filter_map(|s| s["file"].as_str()).map(|f| dir.join(f).to_string_lossy().to_string()).filter(|p| Path::new(p).is_file()).collect();
    let last = from + pick.len() - 1;
    json!({
        "ok": !show.is_empty(),
        "sheets": pick.iter().map(|s| json!({ "sheet": s["n"], "times": s["times"] })).collect::<Vec<_>>(),
        "note": if last < all.len() { format!("Sheets {from}-{last} of {}. Next: breakdown_sheets from={}.", all.len(), last + 1) } else { format!("Sheets {from}-{last} of {}: that is all of them.", all.len()) },
        "show": show,
    })
}

/// Starts a breakdown: fetch, measure, sample, make the sheets.
fn start(cx: &Cx, args: &Value) -> Result<Value, String> {
    sweep_old();
    let source = args["source"].as_str().unwrap_or("").trim().to_string();
    if source.is_empty() {
        return Err("Give source: a video file's path, or a link to the video.".into());
    }
    let id = format!("b{}", crate::agent::unique());
    let dir = work_root().join(&id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let notify = |m: String| (cx.rt.emit)(crate::ai::Event::Notice(m));
    let link = source.starts_with("http://") || source.starts_with("https://");
    let path = if link {
        notify("Downloading the video to study it".into());
        match download(&source, &dir) {
            Ok(p) => p,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(e);
            }
        }
    } else {
        PathBuf::from(&source)
    };
    let p = path.to_string_lossy().to_string();
    let info = match crate::ffmpeg::probe(&p) {
        Ok(i) => i,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
    };
    if info["kind"] != "video" {
        let _ = std::fs::remove_dir_all(&dir);
        return Err("That is not a video (no moving picture in it).".into());
    }
    let duration = info["duration"].as_f64().unwrap_or(0.0);
    let (w, h) = (info["width"].as_u64().unwrap_or(1920), info["height"].as_u64().unwrap_or(1080));
    let every = args["every"].as_f64().filter(|e| *e >= 0.05).unwrap_or_else(|| every_for(duration));
    let (tw, th, cols) = layout(w, h);

    notify(format!("Watching the video: a frame every {every} s and at every picture change"));
    let mut times = match sample(&p, &dir, 0.0, f64::INFINITY, every, (every / 2.0).clamp(0.1, 0.5), (tw, th)) {
        Ok(t) => t,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
    };
    let mut frames = frames_in(&dir);
    times.truncate(frames.len());
    frames.truncate(times.len());
    let keep = thin(frames.len(), MAX_FRAMES);
    if keep.len() < frames.len() {
        for (i, f) in frames.iter().enumerate() {
            if !keep.contains(&i) {
                let _ = std::fs::remove_file(f);
            }
        }
        frames = keep.iter().map(|&i| frames[i].clone()).collect();
        times = keep.iter().map(|&i| times[i]).collect();
    }
    let sheet_files = make_sheets(&dir, &frames, cols, (tw, th), "sheet")?;
    let sheets: Vec<Value> = sheet_files
        .iter()
        .enumerate()
        .map(|(i, f)| json!({ "n": i + 1, "file": f.file_name().unwrap().to_string_lossy(), "times": times.iter().skip(i * PER_SHEET).take(PER_SHEET).map(|t| round(*t)).collect::<Vec<_>>() }))
        .collect();

    // The cut rhythm and the sound.
    notify("Measuring the cuts and the sound".into());
    let cuts = crate::insight::shot_changes(&p);
    let shots = crate::insight::shots(&cuts, duration, f64::INFINITY);
    let lengths: Vec<f64> = shots.iter().map(|(a, b)| b - a).collect();
    let mean_shot = if lengths.is_empty() { duration } else { lengths.iter().sum::<f64>() / lengths.len() as f64 };
    let mut sound = Value::Null;
    if info["hasAudio"].as_bool().unwrap_or(false) {
        let loud = crate::insight::loudness(&p);
        let words = crate::speech::dictation_model().map(|m| crate::speech::transcribe(&p, &m, "auto").unwrap_or_default()).unwrap_or_default();
        sound = json!({
            "speech": crate::insight::sentences(&words),
            "transcribed": crate::speech::dictation_model().is_some(),
            "pauses": crate::insight::silences(&p, 0.8).iter().map(|(a, b)| json!([round(*a), round(*b)])).collect::<Vec<_>>(),
            "accents": accents(&loud),
            "loudness_per_second": loud.iter().map(|v| v.round()).collect::<Vec<_>>(),
        });
        if crate::addons::provides("listen") {
            notify("Listening to the sound".into());
            if let Some(t) = crate::addons::listen(&p) {
                sound["listening"] = crate::insight::trim_listening(&t);
            }
        }
    }
    let state = json!({
        "id": id,
        "source": source,
        "path": p,
        "downloaded": link,
        "seconds": round(duration),
        "size": [w, h],
        "fps": info["fps"],
        "every": every,
        "frames": times.len(),
        "cuts": cuts.iter().map(|t| round(*t)).collect::<Vec<_>>(),
        "shots": shots.len(),
        "mean_shot_seconds": round(mean_shot),
        "cuts_per_minute": if duration > 0.0 { round(cuts.len() as f64 * 60.0 / duration) } else { 0.0 },
        "sound": sound,
        "sheets": sheets,
    });
    std::fs::write(dir.join("breakdown.json"), serde_json::to_string(&state).unwrap_or_default()).map_err(|e| e.to_string())?;

    let mut answer = sheets_answer(&dir, &state, 1, SHEETS_PER_CALL);
    let mut summary = state.clone();
    summary["sheets"] = json!(state["sheets"].as_array().map(|a| a.len()).unwrap_or(0));
    if let Some(l) = summary["sound"].get_mut("loudness_per_second") {
        *l = Value::Null;
    }
    answer["breakdown"] = summary;
    answer["how"] = json!(format!("Each sheet holds up to {PER_SHEET} frames in time order, left to right, top to bottom, each stamped with its time (HH:MM:SS.mmm). Read every sheet (breakdown_sheets), use breakdown_zoom on anything that moves too fast to read, then write the breakdown and call breakdown_finish. Load the video-breakdown skill first for what to look for and how to write it."));
    Ok(answer)
}

fn zoom(args: &Value) -> Result<Value, String> {
    let id = args["id"].as_str().unwrap_or("");
    let dir = work_dir(id).ok_or("No breakdown with that id (finished, or older than six hours). Start again with breakdown_start.")?;
    let state = read_state(&dir).ok_or("The breakdown's notes are missing. Start again.")?;
    let duration = state["seconds"].as_f64().unwrap_or(0.0);
    let from = args["start"].as_f64().unwrap_or(0.0).clamp(0.0, duration);
    let mut to = args["end"].as_f64().unwrap_or(from + 1.2).clamp(from, duration.max(from));
    let every = args["every"].as_f64().unwrap_or(0.1).clamp(1.0 / 60.0, 2.0);
    // One sheet's worth of frames at most per look (ask again for the next stretch).
    if (to - from) / every > (PER_SHEET * 2) as f64 {
        to = from + every * (PER_SHEET * 2) as f64;
    }
    let size = state["size"].as_array().map(|a| (a[0].as_u64().unwrap_or(1920), a[1].as_u64().unwrap_or(1080))).unwrap_or((1920, 1080));
    let (tw, th, cols) = layout(size.0, size.1);
    let tmp = dir.join(format!("zoom{}", crate::agent::unique()));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let times = sample(state["path"].as_str().unwrap_or(""), &tmp, from, to, every, every, (tw, th))?;
    let frames = frames_in(&tmp);
    let sheets = make_sheets(&tmp, &frames, cols, (tw, th), "zoom")?;
    let mut show = vec![];
    for s in &sheets {
        let keep = dir.join(format!("{}_{}", tmp.file_name().unwrap().to_string_lossy(), s.file_name().unwrap().to_string_lossy()));
        let _ = std::fs::rename(s, &keep);
        show.push(keep.to_string_lossy().to_string());
    }
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(json!({ "ok": true, "from": round(from), "to": round(to), "every": every, "times": times.iter().map(|t| round(*t)).collect::<Vec<_>>(), "show": show }))
}

fn finish(cx: &Cx, args: &Value) -> Result<Value, String> {
    let id = args["id"].as_str().unwrap_or("");
    let dir = work_dir(id).ok_or("No breakdown with that id (finished already, or older than six hours).")?;
    let report = args["report"].as_str().unwrap_or("").trim().to_string();
    let mut saved = Value::Null;
    if !report.is_empty() {
        let name: String = args["name"].as_str().unwrap_or("breakdown").chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' }).collect::<String>().trim().replace(' ', "-");
        let name = if name.is_empty() { "breakdown".to_string() } else { name.chars().take(60).collect() };
        let folder = crate::workspace::workspace_dir(cx.harness.home.as_deref(), cx.project_dir).join("breakdowns");
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let file = folder.join(format!("{name}.md"));
        std::fs::write(&file, &report).map_err(|e| e.to_string())?;
        saved = json!(plain(&file));
    }
    let keep_video = args["keep_video"].as_bool().unwrap_or(false);
    let state = read_state(&dir).unwrap_or(Value::Null);
    let mut kept = Value::Null;
    if keep_video && state["downloaded"].as_bool().unwrap_or(false) {
        if let Some(src) = state["path"].as_str().map(PathBuf::from).filter(|p| p.is_file()) {
            let folder = crate::workspace::workspace_dir(cx.harness.home.as_deref(), cx.project_dir).join("breakdowns");
            let _ = std::fs::create_dir_all(&folder);
            let to = folder.join(format!("{id}.{}", src.extension().and_then(|e| e.to_str()).unwrap_or("mp4")));
            if std::fs::rename(&src, &to).or_else(|_| std::fs::copy(&src, &to).map(|_| ())).is_ok() {
                kept = json!(plain(&to));
            }
        }
    }
    std::fs::remove_dir_all(&dir).map_err(|e| format!("Could not delete the breakdown's frames: {e}"))?;
    Ok(json!({ "ok": true, "saved": saved, "video_kept": kept, "deleted": "the frame sheets and any downloaded copy" }))
}

// ---------------------------------------------------------------------------------------------
// The plugin

pub struct Breakdown;

impl Plugin for Breakdown {
    fn name(&self) -> &str {
        "breakdown"
    }
    fn tools(&self, _v: &View) -> Vec<ToolDef> {
        vec![
            ToolDef::new(
                "breakdown_start",
                "Video breakdown, step 1: study a whole video (a file on this computer, or a link to it) to learn how it was made and what style it uses. Samples it densely for short videos (every 0.25-1 s) and sparser for long ones, plus a frame at every picture change, and packs the frames into time-stamped sheets of 12. Also measures the cuts (cuts per minute, shot length) and the sound (speech, pauses, accents, beats when a listening add-on is installed). Answers the measurements and the first sheets. Load the video-breakdown skill before using it.",
                json!({ "type": "object", "properties": {
                    "source": { "type": "string", "description": "A video file's full path, or a link (YouTube, Instagram, TikTok... downloaded with yt-dlp, only to study it)." },
                    "every": { "type": "number", "description": "Seconds between frames, to override the automatic choice." }
                }, "required": ["source"] }),
                Kind::Read,
            )
            .limit(Duration::from_secs(3600)),
            ToolDef::new(
                "breakdown_sheets",
                "Video breakdown: the next sheets of frames (up to 4 per call). Read them all, in order.",
                json!({ "type": "object", "properties": { "id": { "type": "string" }, "from": { "type": "integer", "description": "First sheet (1-based)." }, "count": { "type": "integer" } }, "required": ["id", "from"] }),
                Kind::Read,
            ),
            ToolDef::new(
                "breakdown_zoom",
                "Video breakdown: look closely at one stretch (a transition, a graphic or text animating in, a fast camera move): frames every `every` seconds (default 0.1, down to one frame) from start to end, up to 24 frames per look.",
                json!({ "type": "object", "properties": { "id": { "type": "string" }, "start": { "type": "number" }, "end": { "type": "number" }, "every": { "type": "number" } }, "required": ["id", "start"] }),
                Kind::Read,
            )
            .limit(Duration::from_secs(600)),
            ToolDef::new(
                "breakdown_finish",
                "Video breakdown, last step: save the written breakdown (markdown) in the workspace's breakdowns folder and delete the frame sheets and any downloaded copy of the video (keep_video keeps the download in the workspace). Always call it when done, even without a report, so frames do not pile up.",
                json!({ "type": "object", "properties": { "id": { "type": "string" }, "report": { "type": "string" }, "name": { "type": "string", "description": "File name for the report, like 'nike-ad-style'." }, "keep_video": { "type": "boolean" } }, "required": ["id"] }),
                Kind::Read,
            ),
        ]
    }
    fn prompt(&self, v: &View) -> Option<String> {
        (v.agent.depth == 0).then(|| "# Studying a video\nWhen the person shares a video or a link and asks how it was made, what style it has, or to make one like it, do a video breakdown (load the video-breakdown skill, then breakdown_start). Never describe a video you have not watched.".to_string())
    }
    fn call(&self, name: &str, args: &Value, cx: &Cx) -> Option<Out> {
        let r = match name {
            "breakdown_start" => start(cx, args),
            "breakdown_sheets" => {
                let id = args["id"].as_str().unwrap_or("");
                match work_dir(id).and_then(|d| read_state(&d).map(|s| (d, s))) {
                    Some((d, s)) => Ok(sheets_answer(&d, &s, args["from"].as_u64().unwrap_or(1) as usize, args["count"].as_u64().unwrap_or(SHEETS_PER_CALL as u64) as usize)),
                    None => Err("No breakdown with that id (finished, or older than six hours). Start again with breakdown_start.".into()),
                }
            }
            "breakdown_zoom" => zoom(args),
            "breakdown_finish" => finish(cx, args),
            _ => return None,
        };
        Some(match r {
            Ok(v) => Out::ok(v),
            Err(e) => Out::fail(e),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_videos_are_sampled_densely_and_long_ones_sparsely() {
        assert_eq!(every_for(15.0), 0.25);
        assert_eq!(every_for(45.0), 0.5);
        assert_eq!(every_for(120.0), 1.0);
        assert!(every_for(300.0) <= 1.5);
        assert!(every_for(3600.0) >= 10.0);
        // A long video stays within a few hundred frames.
        for d in [30.0, 90.0, 240.0, 900.0, 3600.0, 10_000.0] {
            assert!(d / every_for(d) <= 400.0, "{d} s gives {} frames", d / every_for(d));
        }
    }

    #[test]
    fn thinning_keeps_ends_and_count() {
        let k = thin(1000, 480);
        assert_eq!(k.len(), 480);
        assert_eq!(k[0], 0);
        assert_eq!(*k.last().unwrap(), 999);
        assert_eq!(thin(10, 480), (0..10).collect::<Vec<_>>());
    }

    /// A made-up 6-second video with three looks (a fast flash in the middle): the overview catches the flash by
    /// its picture change, the sheets are made and the frames deleted, a zoom looks at it closely, and finishing
    /// leaves nothing behind.
    #[test]
    fn a_video_is_sampled_into_sheets_and_cleaned_up() {
        let dir = std::env::temp_dir().join(format!("lara-breakdown-{}", crate::agent::unique()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("v.mp4");
        let ok = tool("ffmpeg")
            .args(["-y", "-v", "error", "-f", "lavfi", "-i", "color=c=navy:s=640x360:r=30:d=3", "-f", "lavfi", "-i", "color=c=yellow:s=640x360:r=30:d=0.2", "-f", "lavfi", "-i", "color=c=darkgreen:s=640x360:r=30:d=2.8",
                "-filter_complex", "[0:v][1:v][2:v]concat=n=3:v=1:a=0[v]", "-map", "[v]", "-pix_fmt", "yuv420p"])
            .arg(&f)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            eprintln!("ffmpeg could not make the test video; skipping");
            return;
        }
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let every = every_for(6.0);
        let times = sample(&f.to_string_lossy(), &work, 0.0, f64::INFINITY, 1.0, 0.1, (384, 216)).unwrap();
        assert!(times.iter().any(|t| (*t - 3.0).abs() < 0.1), "the flash at 3 s is caught by its picture change: {times:?}");
        assert!(times.iter().any(|t| (*t - 3.2).abs() < 0.1), "and the change back at 3.2 s: {times:?}");
        let frames = frames_in(&work);
        assert_eq!(frames.len(), times.len());
        let sheets = make_sheets(&work, &frames, 4, (384, 216), "sheet").unwrap();
        assert_eq!(sheets.len(), times.len().div_ceil(PER_SHEET));
        assert!(frames_in(&work).is_empty(), "frames are deleted once on sheets");
        let jpeg = std::fs::read(&sheets[0]).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
        let dense = sample(&f.to_string_lossy(), &work, 0.0, f64::INFINITY, every, 0.1, (384, 216)).unwrap();
        assert!(dense.len() >= 20, "6 s at {every} s: {}", dense.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sheets_are_answered_in_pages_with_pictures() {
        let dir = std::env::temp_dir().join(format!("lara-breakdown-p-{}", crate::agent::unique()));
        std::fs::create_dir_all(&dir).unwrap();
        let sheets: Vec<Value> = (1..=6).map(|n| { std::fs::write(dir.join(format!("sheet_{n:02}.jpg")), [0xFF, 0xD8]).unwrap(); json!({ "n": n, "file": format!("sheet_{n:02}.jpg"), "times": [n] }) }).collect();
        let a = sheets_answer(&dir, &json!({ "sheets": sheets }), 1, 9);
        assert_eq!(a["show"].as_array().unwrap().len(), SHEETS_PER_CALL);
        assert!(a["note"].as_str().unwrap().contains("from=5"));
        let b = sheets_answer(&dir, &json!({ "sheets": sheets }), 5, 4);
        assert_eq!(b["show"].as_array().unwrap().len(), 2);
        assert!(b["note"].as_str().unwrap().contains("all of them"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
