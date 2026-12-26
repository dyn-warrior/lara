//! The footage log: Lara watches and listens to every clip once and keeps what it found.
//!
//! For each file in the library it records:
//! - what is said (Whisper transcript, grouped into sentences with times), the pace (words per second) and the
//!   pauses,
//! - how loud it is over time (a value per second), as a measure of energy,
//! - the shots (scene changes), and what each shot shows, as described by the vision model from a contact sheet
//!   of frames (subject, framing, quality, whether it works as B-roll),
//! - the tone (mood, energy, kind of video), the best moments and the mistakes (retakes, stumbles), judged by the
//!   model from the words together with the measured energy and pace.
//!
//! The log is saved per file (keyed by path, size and date), so it is made once. `footage_log` gives a short
//! summary of every clip (what a creative director needs to plan) or the full detail of one clip (what a
//! specialist needs to cut it), which keeps each model's context small.

use crate::agent::{Cx, Kind, Out, Plugin, ToolDef, View};
use crate::ffmpeg::tool;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Where a file's log is kept.
fn log_file(path: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let meta = std::fs::metadata(path).ok();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.to_lowercase().hash(&mut h);
    meta.as_ref().map(|m| m.len()).hash(&mut h);
    meta.and_then(|m| m.modified().ok()).map(|t| t.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)).hash(&mut h);
    crate::settings::data_dir().join("footage").join(format!("{:016x}.json", h.finish()))
}

/// The saved log of a file, if it has been analysed.
pub fn saved(path: &str) -> Option<Value> {
    std::fs::read_to_string(log_file(path)).ok().and_then(|t| serde_json::from_str(&t).ok())
}

// ---------------------------------------------------------------------------------------------
// Measurements (no model involved)

/// Loudness per second (RMS dB), for files with sound.
pub fn loudness(path: &str) -> Vec<f64> {
    let out = tool("ffmpeg")
        .args(["-v", "error", "-i", path, "-vn", "-ac", "1", "-af", "aresample=8000,asetnsamples=n=8000,astats=metadata=1:reset=1,ametadata=print:key=lavfi.astats.Overall.RMS_level:file=-", "-f", "null", "-"])
        .stdout(Stdio::piped())
        .output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    text.lines().filter_map(|l| l.split_once("RMS_level=").map(|(_, v)| v.trim().parse::<f64>().unwrap_or(-90.0).max(-90.0))).collect()
}

/// Pauses longer than `min` seconds: (start, end).
pub fn silences(path: &str, min: f64) -> Vec<(f64, f64)> {
    let out = tool("ffmpeg").args(["-v", "info", "-i", path, "-vn", "-af", &format!("silencedetect=n=-35dB:d={min}"), "-f", "null", "-"]).stderr(Stdio::piped()).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stderr).to_string()).unwrap_or_default();
    let mut res = vec![];
    let mut start = None;
    for l in text.lines() {
        if let Some(v) = l.split("silence_start: ").nth(1) {
            start = v.split_whitespace().next().and_then(|x| x.parse::<f64>().ok());
        } else if let (Some(v), Some(s)) = (l.split("silence_end: ").nth(1), start) {
            if let Some(e) = v.split_whitespace().next().and_then(|x| x.parse::<f64>().ok()) {
                res.push((s.max(0.0), e));
                start = None;
            }
        }
    }
    res
}

/// Where the picture changes shot (scene changes), in seconds.
pub fn shot_changes(path: &str) -> Vec<f64> {
    let out = tool("ffmpeg").args(["-v", "info", "-i", path, "-an", "-vf", "scale=320:-2,select='gt(scene,0.32)',showinfo", "-f", "null", "-"]).stderr(Stdio::piped()).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stderr).to_string()).unwrap_or_default();
    text.lines().filter(|l| l.contains("Parsed_showinfo")).filter_map(|l| l.split("pts_time:").nth(1)?.split_whitespace().next()?.parse::<f64>().ok()).collect()
}

/// Shots as (start, end), from the changes, merging ones shorter than a second and splitting long ones into
/// pieces of at most `max_len` seconds so that each gets looked at.
pub fn shots(changes: &[f64], duration: f64, max_len: f64) -> Vec<(f64, f64)> {
    let mut bounds = vec![0.0];
    for &c in changes {
        if c - bounds.last().copied().unwrap_or(0.0) >= 1.0 && duration - c >= 0.5 {
            bounds.push(c);
        }
    }
    bounds.push(duration.max(0.1));
    let mut out = vec![];
    for w in bounds.windows(2) {
        let (a, b) = (w[0], w[1]);
        let n = ((b - a) / max_len).ceil().max(1.0) as usize;
        for i in 0..n {
            out.push((a + (b - a) * i as f64 / n as f64, a + (b - a) * (i + 1) as f64 / n as f64));
        }
    }
    out
}

/// Sentences from the words: a new one after a full stop or a pause of 0.7 s, at most ~30 words each.
pub fn sentences(words: &[crate::speech::Heard]) -> Vec<Value> {
    let mut out = vec![];
    let mut cur: Vec<&crate::speech::Heard> = vec![];
    let flush = |cur: &mut Vec<&crate::speech::Heard>, out: &mut Vec<Value>| {
        if let (Some(a), Some(b)) = (cur.first(), cur.last()) {
            let text = crate::speech::words_to_text(&cur.iter().map(|w| crate::speech::Heard { text: w.text.clone(), start: w.start, end: w.end }).collect::<Vec<_>>());
            let secs = (b.end - a.start).max(0.1);
            out.push(json!({ "start": round(a.start), "end": round(b.end), "text": text, "pace": round(cur.len() as f64 / secs) }));
        }
        cur.clear();
    };
    for w in words {
        if let Some(prev) = cur.last() {
            if w.start - prev.end > 0.7 || cur.len() >= 30 {
                flush(&mut cur, &mut out);
            }
        }
        cur.push(w);
        if w.text.ends_with(['.', '?', '!']) {
            flush(&mut cur, &mut out);
        }
    }
    flush(&mut cur, &mut out);
    out
}

fn round(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// One frame as a small JPEG.
fn frame_at(path: &str, t: f64, width: u32) -> Option<Vec<u8>> {
    let o = tool("ffmpeg")
        .args(["-v", "error", "-ss", &format!("{t:.3}"), "-i", path, "-frames:v", "1", "-vf", &format!("scale={width}:-2"), "-q:v", "4", "-f", "image2pipe", "-vcodec", "mjpeg", "-"])
        .stdout(Stdio::piped())
        .output()
        .ok()?;
    (o.status.success() && o.stdout.len() > 100).then_some(o.stdout)
}

/// A contact sheet of up to 6 frames (3 across), numbered left to right, top to bottom.
fn contact_sheet(frames: &[Vec<u8>]) -> Option<Vec<u8>> {
    let dir = crate::settings::cache_dir().join(format!("sheet-{}", crate::agent::unique()));
    std::fs::create_dir_all(&dir).ok()?;
    for (i, f) in frames.iter().enumerate() {
        std::fs::write(dir.join(format!("f{:02}.jpg", i + 1)), f).ok()?;
    }
    let cols = frames.len().min(3);
    let rows = frames.len().div_ceil(3);
    let o = tool("ffmpeg")
        .args(["-v", "error", "-framerate", "1", "-i"])
        .arg(dir.join("f%02d.jpg"))
        .args(["-vf", &format!("scale=480:270:force_original_aspect_ratio=decrease,pad=480:270:(ow-iw)/2:(oh-ih)/2,tile={cols}x{rows}:padding=6:color=white"), "-frames:v", "1", "-q:v", "3", "-f", "image2pipe", "-vcodec", "mjpeg", "-"])
        .stdout(Stdio::piped())
        .output()
        .ok();
    let _ = std::fs::remove_dir_all(&dir);
    o.filter(|o| o.status.success() && o.stdout.len() > 100).map(|o| o.stdout)
}

fn json_in(text: &str) -> Option<Value> {
    let t = text.trim();
    let (a, b) = match (t.find(['[', '{']), t.rfind([']', '}'])) {
        (Some(a), Some(b)) if b > a => (a, b),
        _ => return None,
    };
    serde_json::from_str(&t[a..=b]).ok()
}

// ---------------------------------------------------------------------------------------------
// Analysis

const SHEET_QUESTION: &str = "This is a contact sheet of {n} frames from one video clip, numbered 1 to {n} left to right, top to bottom (times: {times}). For each frame give: what it shows (subject, action, setting, any readable text), the shot (wide, medium, close-up, extreme close-up, screen recording, graphic or text), the quality (good, blurry, shaky, too dark, too bright, out of focus) and whether it would work as B-roll (a cutaway without someone talking to camera). Answer with a JSON array only: [{\"n\": 1, \"what\": \"…\", \"shot\": \"…\", \"quality\": \"…\", \"broll\": true}]";

const TONE: &str = "You are the creative director's assistant in a video editor. From a clip's transcript (with times), its measured energy (loudness and speaking pace) and what its shots show, judge the clip. Answer with JSON only: {\"kind\": \"talking to camera | interview | voice-over | B-roll | event | tutorial | music | other\", \"mood\": [\"one to three words, for example upbeat, playful, calm, sad, serious, inspiring, tense\"], \"energy\": \"low | medium | high\", \"summary\": \"two sentences: what the clip is about and how it feels\", \"highlights\": [{\"start\": s, \"end\": s, \"why\": \"the strongest lines or moments, best for a hook\"}], \"problems\": [{\"start\": s, \"end\": s, \"issue\": \"a retake, stumble, false start, long pause, off-topic part or technical problem\"}]}. Use times from the transcript. Judge the tone from both the words and the energy: fast pace and high, varied loudness feel excited; slow pace and low loudness feel calm or sad.";

/// Analyse one file and save its log. `notify` hears progress.
pub fn analyse(cx: &Cx, media: &Value, notify: &dyn Fn(String)) -> Result<Value, String> {
    let path = media["path"].as_str().ok_or("no path")?.to_string();
    if !Path::new(&path).is_file() {
        return Err(format!("{} is missing (offline).", media["name"].as_str().unwrap_or("The file")));
    }
    let name = media["name"].as_str().unwrap_or("").to_string();
    let duration = media["seconds"].as_f64().unwrap_or(0.0);
    let has_audio = media["hasAudio"].as_bool().unwrap_or(false);
    let has_video = media["hasVideo"].as_bool().unwrap_or(true) && media["kind"] != "sound";
    let cancel: &AtomicBool = &cx.rt.cancel;
    let mut log = json!({ "media": media["id"], "name": name, "path": path, "seconds": round(duration), "analysed": crate::agent::unique() / 1000 });

    // Sound: words, pauses, loudness.
    if has_audio {
        notify(format!("Listening to {name}"));
        let words = match crate::speech::dictation_model() {
            Some(model) => crate::speech::transcribe(&path, &model, "auto").unwrap_or_default(),
            None => vec![],
        };
        let said = sentences(&words);
        let total_words = words.len();
        let talk_secs: f64 = said.iter().map(|s| s["end"].as_f64().unwrap_or(0.0) - s["start"].as_f64().unwrap_or(0.0)).sum();
        let loud = loudness(&path);
        let speaking: Vec<f64> = loud.iter().copied().filter(|v| *v > -50.0).collect();
        let mean = if speaking.is_empty() { -90.0 } else { speaking.iter().sum::<f64>() / speaking.len() as f64 };
        let spread = if speaking.len() < 2 { 0.0 } else { (speaking.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / speaking.len() as f64).sqrt() };
        log["speech"] = json!({ "words": total_words, "pace": if talk_secs > 0.0 { round(total_words as f64 / talk_secs) } else { 0.0 }, "sentences": said });
        log["loudness"] = json!({ "mean_db": round(mean), "spread_db": round(spread), "per_second": loud.iter().map(|v| round(*v)).collect::<Vec<_>>() });
        log["pauses"] = json!(silences(&path, 0.8).iter().map(|(a, b)| json!([round(*a), round(*b)])).collect::<Vec<_>>());
        // Seconds loud enough to be a voice or other real sound, whether or not anything could be written down.
        log["sound_seconds"] = json!(loud.iter().filter(|v| **v > -45.0).count());
        if crate::speech::dictation_model().is_none() {
            log["note"] = json!("No speech model is installed, so nothing was transcribed.");
        }
    }
    if cancel.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("Stopped.".into());
    }
    // A listening add-on, when one is installed: what is heard (events), sections, beat grid.
    if has_audio && crate::addons::provides("listen") {
        notify(format!("Listening closely to {name}"));
        if let Some(t) = crate::addons::listen(&path) {
            log["listening"] = trim_listening(&t);
        }
    }

    // Picture: shots and what they show.
    if has_video && duration > 0.0 {
        notify(format!("Watching {name}"));
        let cuts = shot_changes(&path);
        let mut parts = shots(&cuts, duration, 8.0);
        // At most 36 looks per clip: merge the shortest neighbours on very long clips.
        while parts.len() > 36 {
            let i = (0..parts.len() - 1).min_by(|&a, &b| (parts[a].1 - parts[a].0 + parts[a + 1].1 - parts[a + 1].0).partial_cmp(&(parts[b].1 - parts[b].0 + parts[b + 1].1 - parts[b + 1].0)).unwrap()).unwrap();
            parts[i].1 = parts[i + 1].1;
            parts.remove(i + 1);
        }
        let mut described = vec![];
        for chunk in parts.chunks(6) {
            if cancel.load(std::sync::atomic::Ordering::SeqCst) {
                return Err("Stopped.".into());
            }
            let mids: Vec<f64> = chunk.iter().map(|(a, b)| (a + b) / 2.0).collect();
            let frames: Vec<Vec<u8>> = mids.iter().filter_map(|t| frame_at(&path, *t, 480)).collect();
            let seen = if frames.len() == chunk.len() {
                contact_sheet(&frames).and_then(|sheet| {
                    let q = SHEET_QUESTION.replace("{n}", &chunk.len().to_string()).replace("{times}", &mids.iter().map(|t| format!("{t:.1}s")).collect::<Vec<_>>().join(", "));
                    cx.rt.brain.describe(&sheet, &q, cancel).ok()
                })
            } else {
                None
            };
            let parsed = seen.as_deref().and_then(json_in).and_then(|v| v.as_array().cloned()).unwrap_or_default();
            for (i, (a, b)) in chunk.iter().enumerate() {
                let d = parsed.iter().find(|x| x["n"].as_u64() == Some(i as u64 + 1)).cloned().unwrap_or_else(|| json!({ "what": seen.as_deref().unwrap_or("(not described)").chars().take(200).collect::<String>() }));
                described.push(json!({ "start": round(*a), "end": round(*b), "what": d["what"], "shot": d["shot"], "quality": d["quality"], "broll": d["broll"] }));
            }
        }
        log["shots"] = json!(described);
    }

    // Tone and moments, from the words, the energy and the pictures together.
    notify(format!("Judging the tone of {name}"));
    let transcript: String = log["speech"]["sentences"].as_array().map(|a| a.iter().map(|s| format!("[{}-{}] {}", s["start"], s["end"], s["text"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n")).unwrap_or_default();
    let pictures: String = log["shots"].as_array().map(|a| a.iter().map(|s| format!("[{}-{}] {}", s["start"], s["end"], s["what"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n")).unwrap_or_default();
    let measured = format!("Speaking pace: {} words per second. Loudness: average {} dB, variation {} dB. Seconds with real sound: {}.", log["speech"]["pace"], log["loudness"]["mean_db"], log["loudness"]["spread_db"], log["sound_seconds"]);
    // Sound without a transcript (quiet speech, an unsupported language) is reported as sound, not as silence.
    let heard = log["sound_seconds"].as_u64().unwrap_or(0);
    let no_words = if !has_audio {
        "(the file has no sound)".to_string()
    } else if heard as f64 >= (duration * 0.25).max(1.0) {
        format!("(nothing could be written down, but {heard} s of the clip have sound at voice level: someone may be speaking a language the speech model does not know, or quietly. Do not call the clip silent or the speech unusable; say the speech could not be transcribed.)")
    } else {
        "(no speech)".to_string()
    };
    let req = crate::ai::Request {
        system: TONE.into(),
        messages: vec![json!({ "role": "user", "content": format!("Clip: {name} ({duration:.1} s)\n{measured}\n\nTranscript:\n{}\n\nShots:\n{}", if transcript.is_empty() { no_words.clone() } else { transcript.chars().take(9000).collect::<String>() }, if pictures.is_empty() { "(no picture)".into() } else { pictures.chars().take(4000).collect::<String>() }) })],
        tools: vec![],
    };
    match cx.rt.brain.chat(&req, &mut |_| {}, cancel) {
        Ok(r) => match json_in(&r.content) {
            Some(v) => log["judgement"] = v,
            None => log["judgement"] = json!({ "summary": r.content.chars().take(600).collect::<String>() }),
        },
        Err(e) => log["judgement"] = json!({ "error": e }),
    }
    let file = log_file(&path);
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&file, serde_json::to_string(&log).unwrap_or_default());
    Ok(log)
}

/// The listening timeline, kept to what matters for editing (and to a size a model can read).
pub(crate) fn trim_listening(t: &Value) -> Value {
    let mut out = serde_json::Map::new();
    if let Some(o) = t.as_object() {
        for (k, v) in o {
            let keep = match v {
                Value::Array(a) => Value::Array(a.iter().take(60).cloned().collect()),
                Value::String(s) if s.len() > 2000 => Value::String(s.chars().take(2000).collect()),
                other => other.clone(),
            };
            out.insert(k.clone(), keep);
        }
    }
    Value::Object(out)
}

/// A few lines about one clip: what a director needs to plan with.
pub fn summary(log: &Value) -> Value {
    let j = &log["judgement"];
    let shots = log["shots"].as_array().cloned().unwrap_or_default();
    let broll = shots.iter().filter(|s| s["broll"] == true).count();
    let bad = shots.iter().filter(|s| s["quality"].as_str().map(|q| !q.eq_ignore_ascii_case("good")).unwrap_or(false)).count();
    json!({
        "media": log["media"], "name": log["name"], "seconds": log["seconds"],
        "kind": j["kind"], "mood": j["mood"], "energy": j["energy"], "summary": j["summary"],
        "words": log["speech"]["words"], "pace": log["speech"]["pace"],
        "shots": shots.len(), "broll_shots": broll, "weak_shots": bad,
        "highlights": j["highlights"], "problems": j["problems"],
        // What the listening add-on heard, when it listened: tempo (trusted only when it is confident), events and moods.
        "heard": log.get("listening").filter(|l| l.is_object()).map(|l| json!({
            "tempo": l["music"]["tempo"], "beat_confidence": l["music"]["confidence"],
            "events": l["events"].as_array().map(|a| a.len()),
            "moods": l["sections"].as_array().map(|a| a.iter().flat_map(|s| s["music_mood"].as_array().cloned().unwrap_or_default()).filter_map(|m| m["tag"].as_str().map(str::to_string)).take(4).collect::<Vec<_>>()),
        })),
    })
}

/// Analyse several files, three at a time (each is mostly waiting for FFmpeg, Whisper and the models).
fn analyse_all(cx: &Cx, todo: &[Value]) -> (Vec<Value>, Vec<String>) {
    let emit = cx.rt.emit.clone();
    let results: Vec<Result<Value, String>> = std::thread::scope(|s| {
        let mut out = vec![];
        for group in todo.chunks(3) {
            let hs: Vec<_> = group
                .iter()
                .map(|m| {
                    let e = emit.clone();
                    s.spawn(move || analyse(cx, m, &|msg| e(crate::ai::Event::Notice(msg))))
                })
                .collect();
            out.extend(hs.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("crashed".into()))));
        }
        out
    });
    let mut done = vec![];
    let mut failed = vec![];
    for (m, r) in todo.iter().zip(results) {
        match r {
            Ok(log) => done.push(summary(&log)),
            Err(e) => failed.push(format!("{}: {e}", m["name"].as_str().unwrap_or(""))),
        }
    }
    (done, failed)
}

// ---------------------------------------------------------------------------------------------
// The plugin

pub struct Footage;

impl Plugin for Footage {
    fn name(&self) -> &str {
        "footage"
    }
    fn tools(&self, _v: &View) -> Vec<ToolDef> {
        vec![
            ToolDef::new(
                "analyze_footage",
                "Watch and listen to the library's clips once (transcript, pace and pauses, loudness, shots and what they show, tone, best moments and mistakes) and save the footage log. Clips already analysed are skipped. Run it before planning an edit from raw footage. It takes a while for long clips; ask for a few clips at a time when there are many.",
                json!({ "type": "object", "properties": {
                    "media": { "type": "array", "items": { "type": "integer" }, "description": "Which files (media ids); all video and sound files when left out." },
                    "again": { "type": "boolean", "description": "Analyse again even if a log exists." }
                } }),
                Kind::Read,
            )
            .limit(Duration::from_secs(7200)),
            ToolDef::new(
                "footage_log",
                "Read the footage log. Without media: a short summary of every clip (kind, mood, energy, what it is about, highlights, problems): use it to plan. With media: the full detail of one clip (every sentence with times, every shot with what it shows); `from`/`to` limit it to a stretch of seconds.",
                json!({ "type": "object", "properties": { "media": { "type": "integer" }, "from": { "type": "number" }, "to": { "type": "number" } } }),
                Kind::Read,
            ),
        ]
    }
    fn prompt(&self, v: &View) -> Option<String> {
        (v.agent.depth == 0).then(|| "# Raw footage\nWhen the person gives you raw footage to turn into a video, analyse it first (analyze_footage), then plan from footage_log summaries and read a clip's full detail only when you cut it. Never guess what a clip contains.".to_string())
    }
    fn call(&self, name: &str, args: &Value, cx: &Cx) -> Option<Out> {
        let library = crate::agent::lock_host(&cx.rt.host).library();
        Some(match name {
            "analyze_footage" => {
                let want: Vec<u64> = args["media"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
                let again = args["again"].as_bool().unwrap_or(false);
                let todo: Vec<Value> = library
                    .into_iter()
                    .filter(|m| m["kind"] != "picture")
                    .filter(|m| want.is_empty() || m["id"].as_u64().map(|i| want.contains(&i)).unwrap_or(false))
                    .filter(|m| again || m["path"].as_str().and_then(saved).is_none())
                    .collect();
                if todo.is_empty() {
                    return Some(Out::ok(json!({ "ok": true, "note": "Everything is analysed already; read footage_log." })));
                }
                let (done, failed) = analyse_all(cx, &todo);
                Out { ok: failed.is_empty(), value: json!({ "ok": failed.is_empty(), "analysed": done, "failed": failed }), stop: None }
            }
            "footage_log" => {
                if let Some(id) = args["media"].as_u64() {
                    let Some(m) = library.iter().find(|m| m["id"].as_u64() == Some(id)) else { return Some(Out::fail(format!("There is no media id={id}."))) };
                    let Some(mut log) = m["path"].as_str().and_then(saved) else { return Some(Out::fail(format!("{} has not been analysed yet; run analyze_footage.", m["name"].as_str().unwrap_or("")))) };
                    let (from, to) = (args["from"].as_f64().unwrap_or(0.0), args["to"].as_f64().unwrap_or(f64::MAX));
                    let within = |v: &Value| v["end"].as_f64().unwrap_or(0.0) >= from && v["start"].as_f64().unwrap_or(0.0) <= to;
                    if let Some(a) = log["speech"]["sentences"].as_array() {
                        log["speech"]["sentences"] = json!(a.iter().filter(|s| within(s)).cloned().collect::<Vec<_>>());
                    }
                    if let Some(a) = log["shots"].as_array() {
                        log["shots"] = json!(a.iter().filter(|s| within(s)).cloned().collect::<Vec<_>>());
                    }
                    if let Some(o) = log.as_object_mut() {
                        if let Some(l) = o.get_mut("loudness") {
                            l["per_second"] = Value::Null; // the summary numbers are enough for the model
                        }
                    }
                    return Some(Out::ok(log));
                }
                let mut clips = vec![];
                let mut missing = vec![];
                for m in library.iter().filter(|m| m["kind"] != "picture") {
                    match m["path"].as_str().and_then(saved) {
                        Some(log) => clips.push(summary(&log)),
                        None => missing.push(json!({ "media": m["id"], "name": m["name"] })),
                    }
                }
                Out::ok(json!({ "ok": true, "clips": clips, "not_analysed": missing }))
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shots_are_split_merged_and_capped() {
        let s = shots(&[0.4, 3.0, 3.5, 20.0], 25.0, 8.0);
        assert_eq!(s.first().unwrap().0, 0.0);
        assert_eq!(s.last().unwrap().1, 25.0);
        assert!(s.iter().all(|(a, b)| b - a <= 8.0 + 1e-9), "{s:?}");
        assert!(!s.iter().any(|(a, _)| (*a - 0.4).abs() < 1e-9 || (*a - 3.5).abs() < 1e-9), "too-close cuts are merged: {s:?}");
    }

    #[test]
    fn words_become_timed_sentences_with_pace() {
        use crate::speech::Heard;
        let w = |t: &str, a: f64, b: f64| Heard { text: t.into(), start: a, end: b };
        let s = sentences(&[w("Hello", 0.0, 0.4), w("everyone.", 0.4, 1.0), w("Today", 2.5, 2.9), w("we", 2.9, 3.0), w("cook", 3.0, 3.4)]);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0]["text"], "Hello everyone.");
        assert_eq!(s[1]["start"], 2.5);
        assert!(s[1]["pace"].as_f64().unwrap() > 2.0);
    }

    #[test]
    fn energy_pauses_and_shot_changes_are_measured() {
        let dir = std::env::temp_dir().join(format!("lara-insight-{}", crate::agent::unique()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("clip.mp4");
        // Two shots (red then blue, 2 s each); a tone for 1 s, then 2 s of silence, then a tone again.
        let ok = tool("ffmpeg")
            .args(["-y", "-v", "error", "-f", "lavfi", "-i", "color=c=red:s=160x90:r=25:d=2", "-f", "lavfi", "-i", "color=c=blue:s=160x90:r=25:d=2", "-f", "lavfi", "-i", "sine=f=440:d=1", "-f", "lavfi", "-i", "anullsrc=r=44100:cl=mono:d=2", "-f", "lavfi", "-i", "sine=f=440:d=1",
                "-filter_complex", "[0:v][1:v]concat=n=2:v=1:a=0[v];[2:a][3:a][4:a]concat=n=3:v=0:a=1[a]", "-map", "[v]", "-map", "[a]", "-pix_fmt", "yuv420p"])
            .arg(&f)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            eprintln!("ffmpeg could not make the test clip; skipping");
            return;
        }
        let p = f.to_string_lossy();
        let loud = loudness(&p);
        assert!(loud.len() >= 3, "{loud:?}");
        assert!(loud[0] > -40.0 && loud[1] < -60.0, "loud, then quiet: {loud:?}");
        let quiet = silences(&p, 0.8);
        assert!(quiet.iter().any(|(a, b)| *a > 0.8 && *a < 1.3 && *b > 2.7), "{quiet:?}");
        let cuts = shot_changes(&p);
        assert!(cuts.iter().any(|t| (*t - 2.0).abs() < 0.2), "the cut from red to blue: {cuts:?}");
        let sheet = contact_sheet(&[frame_at(&p, 0.5, 160).unwrap(), frame_at(&p, 3.0, 160).unwrap()]).unwrap();
        assert_eq!(&sheet[..2], &[0xFF, 0xD8]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
