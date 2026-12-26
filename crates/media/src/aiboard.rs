//! The AI video storyboard: before any video model runs, the shots are laid out and each gets a keyframe picture
//! from the image model (cheap), in a storyboard that opens beside the chat. The person edits it there (words,
//! camera, length, order, a new picture) and approves it; only then is each shot made by the video model, starting
//! on its approved picture (so characters and look hold from shot to shot), and the clips go onto the timeline in
//! order.
//!
//! A board is a folder `<data>/boards/<id>/` with `board.json` and its pictures and videos.

use crate::agent::{Cx, Kind, Out, Plugin, ToolDef, View};
use crate::ai::{Config, Generation};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

pub fn root() -> PathBuf {
    crate::settings::data_dir().join("boards")
}

fn dir(id: &str) -> Option<PathBuf> {
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then(|| root().join(id))
}

/// One board is changed by one hand at a time (the panel, the agent, the picture and video makers).
static LOCK: Mutex<()> = Mutex::new(());

pub fn load(id: &str) -> Result<Value, String> {
    let d = dir(id).ok_or("That is not a storyboard.")?;
    let t = std::fs::read_to_string(d.join("board.json")).map_err(|_| "There is no such storyboard.".to_string())?;
    serde_json::from_str(&t).map_err(|_| "The storyboard could not be read.".to_string())
}

pub fn save(b: &Value) -> Result<(), String> {
    let d = dir(b["id"].as_str().unwrap_or("")).ok_or("That is not a storyboard.")?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    std::fs::write(d.join("board.json"), serde_json::to_string_pretty(b).unwrap()).map_err(|e| format!("The storyboard could not be saved ({e})."))
}

/// Change a board under the lock: load, change, save; returns the saved board.
pub fn change(id: &str, f: impl FnOnce(&mut Value)) -> Result<Value, String> {
    let _g = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let mut b = load(id)?;
    f(&mut b);
    save(&b)?;
    Ok(b)
}

fn shot_json(s: &Value, n: usize) -> Value {
    json!({
        "id": s["id"].as_str().map(str::to_string).unwrap_or_else(|| format!("s{}", crate::agent::unique() % 1_000_000 + n as u64)),
        "what": s["what"].as_str().unwrap_or("").trim(),
        "camera": s["camera"].as_str().unwrap_or("").trim(),
        "seconds": s["seconds"].as_f64().unwrap_or(5.0).clamp(1.0, 20.0),
        "voice": s["voice"].as_str().unwrap_or("").trim(),
        "picture": s["picture"].clone(), "video": s["video"].clone(),
        "status": s["status"].as_str().unwrap_or(""), "error": s["error"].as_str().unwrap_or(""),
    })
}

/// A new board from the agent's plan (no pictures yet).
pub fn create(chat: &str, plan: &Value) -> Result<Value, String> {
    let shots: Vec<Value> = plan["shots"].as_array().cloned().unwrap_or_default().iter().enumerate().map(|(n, s)| shot_json(s, n)).collect();
    if shots.is_empty() {
        return Err("A storyboard needs at least one shot: each with what is seen, the camera and its seconds.".into());
    }
    let id = format!("b{}", crate::agent::unique());
    let shape = match plan["shape"].as_str().unwrap_or("16:9") {
        s @ ("16:9" | "9:16" | "1:1" | "4:5" | "21:9") => s,
        _ => "16:9",
    };
    let b = json!({ "id": id, "chat": chat, "title": plan["title"].as_str().unwrap_or("Storyboard"), "shape": shape, "look": plan["look"].as_str().unwrap_or("").trim(), "created": crate::agent::unique() / 1000, "state": "pictures", "shots": shots });
    save(&b)?;
    Ok(b)
}

/// What the picture model is asked for one shot: the board's look first (the same words on every shot keep the
/// film consistent), then what is seen and the framing.
pub fn picture_prompt(b: &Value, s: &Value) -> String {
    let look = b["look"].as_str().unwrap_or("");
    let mut p = String::new();
    if !look.is_empty() {
        p.push_str(&format!("Style: {look}. "));
    }
    p.push_str(s["what"].as_str().unwrap_or(""));
    if let Some(c) = s["camera"].as_str().filter(|c| !c.is_empty()) {
        p.push_str(&format!(". Framing and camera: {c}"));
    }
    p.push_str(". A single film frame, no text, no captions, no borders.");
    p
}

/// What the video model is asked for one shot, which starts on its picture: the motion and the camera.
pub fn video_idea(b: &Value, s: &Value) -> String {
    let mut p = format!("{}", s["what"].as_str().unwrap_or(""));
    if let Some(c) = s["camera"].as_str().filter(|c| !c.is_empty()) {
        p.push_str(&format!(". Camera: {c}"));
    }
    if let Some(v) = s["voice"].as_str().filter(|v| !v.is_empty()) {
        p.push_str(&format!(". Spoken: \"{v}\""));
    }
    if let Some(l) = b["look"].as_str().filter(|l| !l.is_empty()) {
        p.push_str(&format!(". Look: {l}"));
    }
    p
}

fn key() -> Result<(crate::genai::Keys, Generation), String> {
    let cfg = Config::load();
    let k = crate::genai::Keys::from(&cfg);
    if !k.any() {
        return Err("No API key for image and video generation.".into());
    }
    Ok((k, cfg.generation))
}

fn shape_size(shape: &str) -> (u32, u32) {
    match shape {
        "9:16" => (1080, 1920),
        "1:1" => (1080, 1080),
        "4:5" => (1080, 1350),
        "21:9" => (2560, 1080),
        _ => (1920, 1080),
    }
}

/// Make (or make again) the picture of one shot. Later shots are drawn with the first shot's picture as a
/// reference, so the same people and places come back.
pub fn make_picture(id: &str, shot: &str) -> Result<Value, String> {
    let (k, g) = key()?;
    let b = load(id)?;
    let shots = b["shots"].as_array().cloned().unwrap_or_default();
    let Some(s) = shots.iter().find(|s| s["id"] == shot).cloned() else { return Err("That shot is not on the storyboard.".into()) };
    change(id, |b| set_shot(b, shot, |s| { s["status"] = json!("drawing"); s["error"] = json!(""); }))?;
    let reference = shots.iter().find(|x| x["id"] != shot && x["picture"].as_str().map_or(false, |p| Path::new(p).is_file())).and_then(|x| x["picture"].as_str()).map(str::to_string);
    let mut args = json!({ "prompt": picture_prompt(&b, &s), "aspect_ratio": b["shape"], "name": format!("{}-{}", id, shot) });
    if let Some(r) = reference {
        args["references"] = json!([r]);
    }
    let d = dir(id).unwrap();
    let made = crate::genai::make_image(&k, &g, &args, shape_size(b["shape"].as_str().unwrap_or("16:9")), &d);
    change(id, |b| set_shot(b, shot, |s| match &made {
        Ok((path, cost, _)) => {
            s["picture"] = json!(path.display().to_string());
            s["picture_cost"] = json!(cost);
            s["status"] = json!("");
            s["video"] = Value::Null;
        }
        Err(e) => {
            s["status"] = json!("failed");
            s["error"] = json!(e);
        }
    }))
}

/// Pictures for every shot that has none, four at a time.
pub fn make_missing_pictures(id: &str) -> Result<Value, String> {
    let b = load(id)?;
    let need: Vec<String> = b["shots"].as_array().into_iter().flatten().filter(|s| !s["picture"].as_str().map_or(false, |p| Path::new(p).is_file())).filter_map(|s| s["id"].as_str().map(str::to_string)).collect();
    // The first one alone, so the others can use it as their reference.
    let mut rest = need.clone();
    if !b["shots"].as_array().into_iter().flatten().any(|s| s["picture"].as_str().map_or(false, |p| Path::new(p).is_file())) && !rest.is_empty() {
        let first = rest.remove(0);
        let _ = make_picture(id, &first);
    }
    for chunk in rest.chunks(4) {
        std::thread::scope(|sc| {
            for s in chunk {
                sc.spawn(|| {
                    let _ = make_picture(id, s);
                });
            }
        });
    }
    change(id, |b| b["state"] = json!("ready"))
}

fn set_shot(b: &mut Value, shot: &str, f: impl FnOnce(&mut Value)) {
    if let Some(s) = b["shots"].as_array_mut().and_then(|a| a.iter_mut().find(|s| s["id"] == shot)) {
        f(s);
    }
}

/// The panel's edits: title, look, shape, and the shots (words, camera, seconds, voice, order, removed ones).
/// A shot whose words or camera changed keeps its picture until the person asks for a new one.
pub fn update(id: &str, patch: &Value) -> Result<Value, String> {
    change(id, |b| {
        for k in ["title", "look", "shape"] {
            if let Some(v) = patch[k].as_str() {
                b[k] = json!(v);
            }
        }
        if let Some(list) = patch["shots"].as_array() {
            let old = b["shots"].as_array().cloned().unwrap_or_default();
            let shots: Vec<Value> = list
                .iter()
                .enumerate()
                .map(|(n, s)| {
                    let mut merged = old.iter().find(|o| o["id"] == s["id"]).cloned().unwrap_or(json!({}));
                    if let (Some(m), Some(o)) = (merged.as_object_mut(), s.as_object()) {
                        for (k, v) in o {
                            if !["picture", "video", "status", "error"].contains(&k.as_str()) {
                                m.insert(k.clone(), v.clone());
                            }
                        }
                    }
                    shot_json(&merged, n).as_object().cloned().map(|mut o| {
                        for k in ["picture", "video", "picture_cost", "video_cost", "status", "error"] {
                            if let Some(v) = merged.get(k) {
                                o.insert(k.into(), v.clone());
                            }
                        }
                        Value::Object(o)
                    }).unwrap()
                })
                .collect();
            b["shots"] = json!(shots);
        }
    })
}

/// What making every shot's video would cost, with the person's video settings (None when the model gives no
/// price), and the words describing the settings.
pub fn estimate(id: &str) -> Result<Value, String> {
    let (k, g) = key()?;
    let b = load(id)?;
    let size = shape_size(b["shape"].as_str().unwrap_or("16:9"));
    let mut total = 0.0;
    let mut known = true;
    let mut words = String::new();
    for s in b["shots"].as_array().into_iter().flatten() {
        let args = json!({ "prompt": video_idea(&b, s), "seconds": s["seconds"].as_f64().unwrap_or(5.0).round() as u64, "aspect_ratio": b["shape"] });
        match crate::genai::video_request(&k, &g, &args, size) {
            Ok((_, cost, w)) => {
                words = w;
                match cost {
                    Some(c) => total += c,
                    None => known = false,
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(json!({ "cost": if known { json!((total * 100.0).round() / 100.0) } else { Value::Null }, "settings": words, "shots": b["shots"].as_array().map(|a| a.len()).unwrap_or(0) }))
}

/// Make every shot's video that is not made yet, three at a time, each starting on its picture. `progress` is
/// told after every change. Returns the board with the videos.
pub fn render(id: &str, stop: &(dyn Fn() -> bool + Sync), progress: &(dyn Fn(&Value) + Sync)) -> Result<Value, String> {
    let (k, g) = key()?;
    let b = change(id, |b| b["state"] = json!("rendering"))?;
    progress(&b);
    let size = shape_size(b["shape"].as_str().unwrap_or("16:9"));
    let brain = crate::claude::brain(&Config::load());
    let todo: Vec<Value> = b["shots"].as_array().cloned().unwrap_or_default().into_iter().filter(|s| !s["video"].as_str().map_or(false, |p| Path::new(p).is_file())).collect();
    if let Some(s) = todo.iter().find(|s| !s["picture"].as_str().map_or(false, |p| Path::new(p).is_file())) {
        change(id, |b| b["state"] = json!("ready"))?;
        return Err(format!("Shot {} has no picture yet: make its picture first.", s["id"].as_str().unwrap_or("")));
    }
    let d = dir(id).unwrap();
    for chunk in todo.chunks(3) {
        std::thread::scope(|sc| {
            for s in chunk {
                let (k, g, brain, d) = (&k, &g, brain.as_ref(), &d);
                sc.spawn(move || {
                    let shot = s["id"].as_str().unwrap_or("").to_string();
                    if stop() {
                        return;
                    }
                    if let Ok(b) = change(id, |b| set_shot(b, &shot, |s| { s["status"] = json!("filming"); s["error"] = json!(""); })) {
                        progress(&b);
                    }
                    let cancel = std::sync::atomic::AtomicBool::new(false);
                    let b0 = load(id).unwrap_or(Value::Null);
                    let model = g.video_model.clone();
                    let prompt = crate::genai::enhance(brain, &video_idea(&b0, s), &model, "video", true, &cancel).map(|e| e.prompt).unwrap_or_else(|_| video_idea(&b0, s));
                    let args = json!({ "prompt": prompt, "seconds": s["seconds"].as_f64().unwrap_or(5.0).round() as u64, "aspect_ratio": b0["shape"], "first_frame": s["picture"] });
                    let result = crate::genai::video_request(k, g, &args, size).and_then(|(body, cost, _)| {
                        let path = d.join(format!("{shot}-{}.mp4", crate::agent::unique() % 100_000));
                        crate::genai::make_video(k, &body, &path, stop, &|_| {}).map(|paid| (path, paid.or(cost), body))
                    });
                    if let Ok(b) = change(id, |b| set_shot(b, &shot, |s| match &result {
                        Ok((path, cost, body)) => {
                            s["video"] = json!(path.display().to_string());
                            s["video_cost"] = json!(cost);
                            s["video_prompt"] = body["prompt"].clone();
                            s["status"] = json!("done");
                        }
                        Err(e) => {
                            s["status"] = json!("failed");
                            s["error"] = json!(e);
                        }
                    })) {
                        progress(&b);
                    }
                });
            }
        });
    }
    let b = change(id, |b| {
        let all = b["shots"].as_array().map_or(false, |a| a.iter().all(|s| s["video"].as_str().map_or(false, |p| Path::new(p).is_file())));
        b["state"] = json!(if all { "done" } else { "ready" });
    })?;
    progress(&b);
    Ok(b)
}

/// The panel's list: every board of a chat, newest first.
pub fn of_chat(chat: &str) -> Vec<Value> {
    let mut out: Vec<Value> = std::fs::read_dir(root()).into_iter().flatten().flatten().filter_map(|e| load(&e.file_name().to_string_lossy()).ok()).filter(|b| chat.is_empty() || b["chat"] == chat).collect();
    out.sort_by_key(|b| std::cmp::Reverse(b["created"].as_u64().unwrap_or(0)));
    out
}

/// A board's own file (a picture or a video), read for the window. Only files inside the board's folder.
pub fn file(id: &str, path: &str) -> Result<Vec<u8>, String> {
    let d = dir(id).ok_or("That is not a storyboard.")?;
    let p = Path::new(path);
    let inside = p.canonicalize().ok().zip(d.canonicalize().ok()).map_or(false, |(p, d)| p.starts_with(d));
    if !inside {
        return Err("That file is not part of the storyboard.".into());
    }
    std::fs::read(p).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------------------------
// The agent's tool

pub struct AiBoard;

impl Plugin for AiBoard {
    fn name(&self) -> &str {
        "ai-storyboard"
    }
    fn tools(&self, v: &View) -> Vec<ToolDef> {
        if v.agent.depth > 0 {
            return vec![];
        }
        let str = json!({ "type": "string" });
        vec![ToolDef::new(
            "ai_storyboard",
            "For a video made with an AI video model (not from footage, not motion graphics): lay out every shot first. Each shot gets a keyframe picture from the picture model (cheap); the storyboard opens beside the chat, where the person edits shots, makes new pictures and approves. Only their approval there makes the videos (each starting on its picture, so people and places stay the same) and puts them on the timeline in order. Use this instead of generate_video for any AI video of more than one shot. `look`: the style words every picture shares (medium, palette, light, era, lens). Each shot: `what` (who and what is seen, the place, the action, as a picture prompt), `camera` (framing and move: wide / medium / close-up, push in, pan, handheld), `seconds`, `voice` (a line spoken or narrated, if any). `id`: an existing storyboard to plan again (its shots are replaced; unchanged shots keep their pictures).",
            json!({ "type": "object", "properties": {
                "title": str, "shape": { "type": "string", "enum": ["16:9", "9:16", "1:1", "4:5", "21:9"] }, "look": str, "id": str,
                "shots": { "type": "array", "items": { "type": "object", "properties": { "what": str, "camera": str, "seconds": { "type": "number" }, "voice": str }, "required": ["what"] } }
            }, "required": ["title", "shots"] }),
            Kind::Edit,
        )
        .limit(Duration::from_secs(900))]
    }
    fn call(&self, name: &str, args: &Value, cx: &Cx) -> Option<Out> {
        if name != "ai_storyboard" {
            return None;
        }
        let chat = cx.agent.id.split('/').next().unwrap_or("").to_string();
        let board = match args["id"].as_str().filter(|i| !i.is_empty()) {
            Some(id) => {
                // Planned again: shots whose words did not change keep their pictures.
                let old = load(id).ok();
                let shots: Vec<Value> = args["shots"].as_array().cloned().unwrap_or_default().into_iter().map(|mut s| {
                    if let Some(prev) = old.as_ref().and_then(|o| o["shots"].as_array().cloned()).and_then(|a| a.into_iter().find(|p| p["what"] == s["what"] && p["camera"] == s["camera"])) {
                        s["id"] = prev["id"].clone();
                    }
                    s
                }).collect();
                update(id, &json!({ "title": args["title"], "look": args["look"], "shape": args["shape"], "shots": shots }))
            }
            None => create(&chat, args),
        };
        let board = match board {
            Ok(b) => b,
            Err(e) => return Some(Out::fail(e)),
        };
        let id = board["id"].as_str().unwrap_or("").to_string();
        crate::agent::lock_log(&cx.agent.log).push(json!({ "t": "aiboard", "id": id, "title": board["title"] }));
        (cx.rt.emit)(crate::ai::Event::Board(json!({ "id": id, "title": board["title"] })));
        (cx.rt.emit)(crate::ai::Event::Notice(format!("Drawing a picture for each of the {} shots…", board["shots"].as_array().map(|a| a.len()).unwrap_or(0))));
        let b = match make_missing_pictures(&id) {
            Ok(b) => b,
            Err(e) => return Some(Out::fail(e)),
        };
        (cx.rt.emit)(crate::ai::Event::Board(json!({ "id": id, "title": b["title"] })));
        let failed: Vec<String> = b["shots"].as_array().into_iter().flatten().filter(|s| s["status"] == "failed").map(|s| format!("{}: {}", s["id"].as_str().unwrap_or(""), s["error"].as_str().unwrap_or(""))).collect();
        let cost = estimate(&id).ok();
        Some(Out::ok(json!({
            "ok": true, "storyboard": id, "shots": b["shots"].as_array().map(|a| a.len()), "pictures_failed": failed,
            "video_estimate": cost,
            "next": "The storyboard is open beside the chat. Tell the person in a sentence or two what it shows and what making the videos will cost; they edit and approve it there (their approval makes the videos and places them on the timeline). Do not call generate_video for these shots. If they ask for changes in the chat, call ai_storyboard again with this id."
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_board_is_planned_edited_and_kept_in_order() {
        let _turn = crate::settings::TEST_DIRS.lock().unwrap_or_else(|p| p.into_inner());
        let tmp = std::env::temp_dir().join(format!("lara-boards-{}", std::process::id()));
        std::env::set_var("LARA_DATA_DIR", &tmp);
        let b = create("chat-1", &json!({ "title": "Paper boat", "shape": "9:16", "look": "watercolour, soft morning light", "shots": [
            { "what": "A child folds a red paper boat at a kitchen table", "camera": "close-up, slow push in", "seconds": 4 },
            { "what": "The boat floats on a puddle in the street", "camera": "low wide shot", "seconds": 5, "voice": "It sailed anyway." },
        ] })).unwrap();
        let id = b["id"].as_str().unwrap().to_string();
        assert_eq!(b["shape"], "9:16");
        let p = picture_prompt(&b, &b["shots"][0]);
        assert!(p.starts_with("Style: watercolour") && p.contains("red paper boat") && p.contains("close-up"), "{p}");
        assert!(video_idea(&b, &b["shots"][1]).contains("It sailed anyway."));
        // The panel moves the second shot first, changes its words and removes nothing.
        let s0 = b["shots"][0].clone();
        let mut s1 = b["shots"][1].clone();
        s1["what"] = json!("The boat floats on a big puddle");
        let after = update(&id, &json!({ "title": "Paper boat 2", "shots": [s1, s0] })).unwrap();
        assert_eq!(after["title"], "Paper boat 2");
        assert_eq!(after["shots"][0]["what"], "The boat floats on a big puddle");
        assert_eq!(after["shots"].as_array().unwrap().len(), 2);
        assert_eq!(of_chat("chat-1").len(), 1);
        assert!(file(&id, "C:/Windows/win.ini").is_err(), "only the board's own files are served");
        std::env::remove_var("LARA_DATA_DIR");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
