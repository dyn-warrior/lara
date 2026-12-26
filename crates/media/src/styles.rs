//! The style library: named ways of making a video, each shown by a 10-second example.
//!
//! A style is a folder in `<Lara data>/styles/<slug>/`:
//! - `style.json`: the name (unique), category, tags, kind (`taste`: saved with /taste from a studied video and
//!   the work done in a chat; `comfyui`: a ComfyUI workflow, see `comfy`; `manual`), and the **recipe**: the
//!   prompt, workflow, skills, look, pacing and notes the agent follows. The recipe is never shown in the window.
//! - `preview.mp4`: the 10-second example (no sound needed), `poster.jpg`: its first picture.
//!
//! People choose a style by its example only: the gallery and the chips above the chat show the name and the
//! video. Picking one sends it with the message as a `style` attachment, and the agent gets the recipe.

use crate::agent::{Command, Cx, Kind, Out, Plugin, ToolDef, View};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The categories the gallery offers to filter by (any other word works too).
pub const CATEGORIES: &[&str] = &["Talking head", "Reels & shorts", "Cinematic", "3D & VFX", "Motion graphics", "Explainer", "Documentary", "Music video", "Ads & product", "Animation", "Vlog", "Gaming", "AI generated", "ComfyUI", "Other"];

/// How long a style's example is.
pub const PREVIEW_SECONDS: f64 = 10.0;

#[cfg(test)]
thread_local! {
    /// Tests keep their styles in a folder of their own.
    static TEST_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

pub fn root() -> PathBuf {
    #[cfg(test)]
    if let Some(r) = TEST_ROOT.with(|r| r.borrow().clone()) {
        return r;
    }
    crate::settings::data_dir().join("styles")
}

pub fn slug(t: &str) -> String {
    let s: String = t.trim().to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    s.chars().take(60).collect::<String>().trim_end_matches('-').to_string()
}

fn dir_of(slug: &str) -> Option<PathBuf> {
    (!slug.is_empty() && slug.chars().all(|c| c.is_alphanumeric() || c == '-')).then(|| root().join(slug))
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Every style's `style.json`, with the slug filled in.
pub fn all() -> Vec<Value> {
    let mut out = vec![];
    for e in std::fs::read_dir(root()).into_iter().flatten().flatten() {
        let p = e.path();
        if let Some(mut v) = std::fs::read_to_string(p.join("style.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            v["slug"] = json!(p.file_name().and_then(|n| n.to_str()).unwrap_or(""));
            out.push(v);
        }
    }
    out
}

/// What the window may see of a style: never the recipe.
pub fn public(v: &Value) -> Value {
    let slug = v["slug"].as_str().unwrap_or("");
    let d = root().join(slug);
    json!({
        "slug": slug, "name": v["name"], "category": v["category"], "tags": v["tags"], "kind": v["kind"],
        "created": v["created"], "uses": v["uses"], "lastUsed": v["lastUsed"], "pinned": v["pinned"].as_bool().unwrap_or(false),
        "preview": d.join("preview.mp4").is_file(), "poster": d.join("poster.jpg").is_file(), "inputs": v["inputs"], "makes": v["makes"],
    })
}

/// How well a style matches the words searched (0: not at all).
fn score(v: &Value, words: &[String]) -> f64 {
    if words.is_empty() {
        return 1.0;
    }
    let name = v["name"].as_str().unwrap_or("").to_lowercase();
    let cat = v["category"].as_str().unwrap_or("").to_lowercase();
    let tags: Vec<String> = v["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_lowercase).collect();
    let about = v["recipe"]["summary"].as_str().unwrap_or("").to_lowercase();
    let mut total = 0.0;
    for w in words {
        let s = if name == *w { 6.0 } else if name.split(|c: char| !c.is_alphanumeric()).any(|p| p == w) { 4.0 } else if name.contains(w.as_str()) { 3.0 } else if tags.iter().any(|t| t == w) { 3.0 } else if tags.iter().any(|t| t.contains(w.as_str())) || cat.contains(w.as_str()) { 2.0 } else if about.contains(w.as_str()) { 1.0 } else { 0.0 };
        if s == 0.0 {
            return 0.0;
        }
        total += s;
    }
    total
}

/// The styles that match `query` (words in the name, tags, category or summary) and `category`, best first;
/// with no words, pinned first, then the most recently used and made.
pub fn search(query: &str, category: &str) -> Vec<Value> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
    let mut found: Vec<(f64, Value)> = all()
        .into_iter()
        .filter(|v| category.is_empty() || v["category"].as_str().map_or(false, |c| c.eq_ignore_ascii_case(category)))
        .map(|v| (score(&v, &words), v))
        .filter(|(s, _)| *s > 0.0)
        .collect();
    let recent = |v: &Value| v["lastUsed"].as_u64().unwrap_or(0).max(v["created"].as_u64().unwrap_or(0));
    found.sort_by(|(a, x), (b, y)| {
        b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal).then(y["pinned"].as_bool().unwrap_or(false).cmp(&x["pinned"].as_bool().unwrap_or(false))).then(recent(y).cmp(&recent(x)))
    });
    found.into_iter().map(|(_, v)| v).collect()
}

pub fn get(slug: &str) -> Option<Value> {
    let d = dir_of(slug)?;
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(d.join("style.json")).ok()?).ok()?;
    v["slug"] = json!(slug);
    Some(v)
}

/// Find a style by its slug or its name.
pub fn find(name_or_slug: &str) -> Option<Value> {
    get(&slug(name_or_slug)).or_else(|| all().into_iter().find(|v| v["name"].as_str().map_or(false, |n| n.eq_ignore_ascii_case(name_or_slug.trim()))))
}

fn write(slug: &str, v: &Value) -> Result<(), String> {
    let d = dir_of(slug).ok_or("That is not a style's name.")?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let mut v = v.clone();
    if let Some(o) = v.as_object_mut() {
        o.remove("slug");
    }
    std::fs::write(d.join("style.json"), serde_json::to_string_pretty(&v).unwrap()).map_err(|e| format!("The style could not be saved ({e})."))
}

/// A new style. Names are unique (ignoring case); `replace` overwrites one with the same name.
/// `recipe` is what the agent follows; `preview` (a video) and `from` (seconds into it) make the example.
pub fn create(name: &str, category: &str, tags: &[String], kind: &str, recipe: Value, preview: Option<(&Path, f64)>, replace: bool) -> Result<Value, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the style a name.".into());
    }
    if name.chars().count() > 60 {
        return Err("Keep the style's name under 60 characters.".into());
    }
    let s = slug(name);
    if s.is_empty() {
        return Err("Give the style a name with letters or numbers in it.".into());
    }
    if let Some(old) = find(name).or_else(|| get(&s)) {
        if !replace {
            return Err(format!("There is already a style called \"{}\". Every style needs its own name: pick another, or replace that one.", old["name"].as_str().unwrap_or(name)));
        }
    }
    let d = dir_of(&s).ok_or("That is not a style's name.")?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let tags: Vec<String> = tags.iter().map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()).take(20).collect();
    let v = json!({ "name": name, "category": if category.trim().is_empty() { "Other" } else { category.trim() }, "tags": tags, "kind": if kind.is_empty() { "manual" } else { kind }, "created": now(), "uses": 0, "recipe": recipe });
    write(&s, &v)?;
    if let Some((file, from)) = preview {
        if let Err(e) = make_preview(&s, file, from) {
            return Err(format!("The style was saved, but its 10-second example could not be made: {e}"));
        }
    }
    Ok(get(&s).unwrap_or(v))
}

/// Change a style's name, category, tags, pin or recipe fields (`patch` holds only what changes).
pub fn update(slug_: &str, patch: &Value) -> Result<Value, String> {
    let mut v = get(slug_).ok_or("There is no such style.")?;
    if let Some(n) = patch["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) {
        if let Some(other) = find(n) {
            if other["slug"] != json!(slug_) {
                return Err(format!("There is already a style called \"{n}\"."));
            }
        }
        v["name"] = json!(n);
    }
    for k in ["category", "pinned", "inputs", "makes"] {
        if !patch[k].is_null() {
            v[k] = patch[k].clone();
        }
    }
    if let Some(t) = patch["tags"].as_array() {
        v["tags"] = json!(t.iter().filter_map(Value::as_str).map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()).collect::<Vec<_>>());
    }
    if let Some(r) = patch["recipe"].as_object() {
        for (k, x) in r {
            v["recipe"][k] = x.clone();
        }
    }
    write(slug_, &v)?;
    Ok(v)
}

pub fn remove(slug_: &str) -> Result<(), String> {
    let d = dir_of(slug_).filter(|d| d.join("style.json").is_file()).ok_or("There is no such style.")?;
    std::fs::remove_dir_all(&d).map_err(|e| format!("The style could not be deleted ({e})."))
}

/// Count a use (the chips above the chat show the most used first).
pub fn used(slug_: &str) {
    if let Some(mut v) = get(slug_) {
        v["uses"] = json!(v["uses"].as_u64().unwrap_or(0) + 1);
        v["lastUsed"] = json!(now());
        let _ = write(slug_, &v);
    }
}

/// Cut the 10-second example from a video (from `from` seconds) and take its first picture as the poster.
/// Kept small: at most 720 pixels tall, H.264, sound kept when there is some.
pub fn make_preview(slug_: &str, file: &Path, from: f64) -> Result<(), String> {
    let d = dir_of(slug_).ok_or("That is not a style's name.")?;
    if !file.is_file() {
        return Err(format!("{} does not exist.", file.display()));
    }
    let tmp = d.join("preview-new.mp4");
    let mut c = crate::ffmpeg::tool("ffmpeg");
    c.args(["-y", "-v", "error", "-ss", &format!("{:.3}", from.max(0.0)), "-i"]).arg(file).args(["-t", &format!("{PREVIEW_SECONDS}"), "-map", "0:v:0", "-map", "0:a:0?", "-vf", "scale='if(gt(ih,720),-2,iw)':'if(gt(ih,720),720,ih)',format=yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-c:a", "aac", "-b:a", "128k", "-movflags", "+faststart"]).arg(&tmp);
    let o = c.output().map_err(|e| format!("FFmpeg could not start ({e})."))?;
    if !o.status.success() || std::fs::metadata(&tmp).map(|m| m.len() < 1000).unwrap_or(true) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("FFmpeg could not cut the example: {}", String::from_utf8_lossy(&o.stderr).chars().take(300).collect::<String>()));
    }
    std::fs::rename(&tmp, d.join("preview.mp4")).map_err(|e| e.to_string())?;
    let mut p = crate::ffmpeg::tool("ffmpeg");
    p.args(["-y", "-v", "error", "-ss", "0.5", "-i"]).arg(d.join("preview.mp4")).args(["-frames:v", "1", "-q:v", "3"]).arg(d.join("poster.jpg"));
    let _ = p.output();
    Ok(())
}

/// Use a picture as the poster (a style without a video example).
pub fn set_poster(slug_: &str, picture: &Path) -> Result<(), String> {
    let d = dir_of(slug_).ok_or("That is not a style's name.")?;
    let mut p = crate::ffmpeg::tool("ffmpeg");
    p.args(["-y", "-v", "error", "-i"]).arg(picture).args(["-vf", "scale='if(gt(ih,720),-2,iw)':'if(gt(ih,720),720,ih)'", "-frames:v", "1", "-q:v", "3"]).arg(d.join("poster.jpg"));
    let o = p.output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err("That picture could not be read.".into());
    }
    Ok(())
}

/// The bytes of a style's example or poster, for the window.
pub fn media(slug_: &str, which: &str) -> Result<Vec<u8>, String> {
    let d = dir_of(slug_).ok_or("There is no such style.")?;
    let f = if which == "poster" { "poster.jpg" } else { "preview.mp4" };
    std::fs::read(d.join(f)).map_err(|_| "This style has no example yet.".to_string())
}

/// Pack a style into a .zip to share; `install` brings one (a .zip or a style folder) in.
pub fn pack(slug_: &str, to: &Path) -> Result<(), String> {
    let d = dir_of(slug_).filter(|d| d.is_dir()).ok_or("There is no such style.")?;
    let _ = std::fs::remove_file(to);
    let mut tar = std::process::Command::new(if cfg!(windows) { "tar.exe" } else { "tar" });
    let o = tar.args(["-a", "-c", "-f"]).arg(to).arg("-C").arg(root()).arg(slug_).output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        let _ = d;
        return Err(format!("The style could not be packed: {}", String::from_utf8_lossy(&o.stderr).trim()));
    }
    Ok(())
}

pub fn install(from: &Path) -> Result<Vec<Value>, String> {
    let src = if from.is_dir() {
        from.to_path_buf()
    } else {
        let tmp = std::env::temp_dir().join(format!("lara-style-{}", crate::agent::unique()));
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let mut tar = std::process::Command::new(if cfg!(windows) { "tar.exe" } else { "tar" });
        let o = tar.arg("-x").arg("-f").arg(from).arg("-C").arg(&tmp).output().map_err(|e| e.to_string())?;
        if !o.status.success() {
            return Err("That file is not a style pack (.zip).".into());
        }
        tmp
    };
    // A pack holds one style folder or several (a whole library).
    let mut folders = vec![];
    if src.join("style.json").is_file() {
        folders.push(src.clone());
    }
    for e in std::fs::read_dir(&src).into_iter().flatten().flatten() {
        if e.path().join("style.json").is_file() {
            folders.push(e.path());
        }
    }
    if folders.is_empty() {
        return Err("No style was found in it (a style folder holds style.json).".into());
    }
    let mut added = vec![];
    for f in folders {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(f.join("style.json")).map_err(|e| e.to_string())?).map_err(|_| "A style.json in it could not be read.".to_string())?;
        let name = v["name"].as_str().unwrap_or("").to_string();
        let mut s = slug(&name);
        if s.is_empty() {
            continue;
        }
        // Same name as one already here: the new one gets a number, so nothing is overwritten.
        let mut n = 2;
        let mut final_name = name.clone();
        while find(&final_name).is_some() {
            final_name = format!("{name} {n}");
            s = slug(&final_name);
            n += 1;
        }
        let d = root().join(&s);
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        for e in std::fs::read_dir(&f).into_iter().flatten().flatten() {
            if e.path().is_file() {
                let _ = std::fs::copy(e.path(), d.join(e.file_name()));
            }
        }
        let mut v = v.clone();
        v["name"] = json!(final_name);
        write(&s, &v)?;
        added.push(get(&s).unwrap_or(v));
    }
    Ok(added)
}

/// What the agent is told when the person picks a style: its recipe, to follow.
pub fn instructions(v: &Value) -> String {
    let r = &v["recipe"];
    let name = v["name"].as_str().unwrap_or("");
    let mut t = format!("[The person picked the style \"{name}\" from their style library ({}). Make what they ask in this style: follow its recipe below closely (pacing, look, structure, sound, captions, the skills and tools it names). The person only sees the style's name and its example, never this recipe, so do not quote it back to them.", v["category"].as_str().unwrap_or("Other"));
    if v["kind"] == "comfyui" {
        t.push_str(&format!(" It runs an open AI model on the GPU services: call run_workflow with style \"{}\" and what the person wants in plain words (prompt, and image / video / shape / seconds when it takes them). Never show them the workflow or its settings.", v["slug"].as_str().unwrap_or("")));
    }
    t.push('\n');
    match r {
        Value::Object(o) => {
            for (k, x) in o {
                let body = match x {
                    Value::String(s) => s.clone(),
                    other => serde_json::to_string_pretty(other).unwrap_or_default(),
                };
                if !body.trim().is_empty() && k != "workflow_api" {
                    t.push_str(&format!("\n## {k}\n{}\n", body.chars().take(20_000).collect::<String>()));
                }
            }
        }
        Value::String(s) => t.push_str(s),
        _ => {}
    }
    let d = root().join(v["slug"].as_str().unwrap_or(""));
    if d.join("preview.mp4").is_file() {
        t.push_str(&format!("\nIts 10-second example: {} (look at frames of it with see_video or ffmpeg when the look matters).", d.join("preview.mp4").display()));
    }
    t.push(']');
    t
}

// ---------------------------------------------------------------------------------------------
// The plugin: the agent lists, uses and saves styles; /taste saves the chat's work as one.

pub struct StyleLibrary;

const TASTE: &str = "Save what we made in this chat as a style in my style library, called \"{name}\", so I can make more videos like it by picking it.\n\
Write its recipe from this conversation and the work you did: the reference studied (its style bible, pacing and structure) and how you made the video (the steps in order, the prompts you used for any generated pictures or video, the skills and tools, the look and colour, the cut rhythm, captions, sound and music, aspect ratio and length), so another chat can repeat it on new material without seeing this one. Keep anything the person asked for that defines the style. \
Then call save_style with that recipe, a category, a few search tags, and its 10-second example: the finished timeline (preview: \"timeline\", from the best 10 seconds), or else the reference video studied in this chat (preview: \"file\").{name_note}";

impl Plugin for StyleLibrary {
    fn name(&self) -> &str {
        "styles"
    }
    fn tools(&self, _v: &View) -> Vec<ToolDef> {
        let str = json!({ "type": "string" });
        vec![
            ToolDef::new("list_styles", "Search the person's style library (styles saved with /taste, ComfyUI workflows and added packs): names, categories and tags. With no words, every style.", json!({ "type": "object", "properties": { "query": str, "category": str } }), Kind::Read),
            ToolDef::new("use_style", "Load a style's recipe (by name or slug) to follow it, when the person names a saved style in words. (A style picked in the window arrives with its recipe already.)", json!({ "type": "object", "properties": { "style": str }, "required": ["style"] }), Kind::Read),
            ToolDef::new(
                "save_style",
                "Save a style to the person's style library (after /taste, or when they ask to keep a way of making videos). `name` must be new (unique). `recipe`: what another chat needs to make a video like this from new material: summary (one line), prompt (the request to start from), steps (the workflow in order), skills, look (colour, grade, framing), pacing (cut rhythm, shot lengths), text (titles, captions), sound (music, effects, voice), format (shape, length), generation (prompts and models for AI pictures or video), references, notes. `preview`: \"timeline\" (the current timeline from `start` seconds), \"file\" (a video file from `start`) or \"none\"; the example is 10 seconds.",
                json!({ "type": "object", "properties": {
                    "name": str, "category": { "type": "string", "description": format!("One of: {}", CATEGORIES.join(", ")) }, "tags": { "type": "array", "items": str },
                    "recipe": { "type": "object" }, "preview": { "type": "string", "enum": ["timeline", "file", "none"] }, "file": str, "start": { "type": "number" }, "replace": { "type": "boolean" } }, "required": ["name", "recipe"] }),
                Kind::Edit,
            )
            .limit(Duration::from_secs(900)),
        ]
    }
    fn call(&self, name: &str, args: &Value, cx: &Cx) -> Option<Out> {
        let s = |k: &str| args[k].as_str().unwrap_or("").trim().to_string();
        Some(match name {
            "list_styles" => {
                let found: Vec<Value> = search(&s("query"), &s("category")).iter().take(60).map(|v| json!({ "name": v["name"], "slug": v["slug"], "category": v["category"], "tags": v["tags"], "kind": v["kind"], "summary": v["recipe"]["summary"] })).collect();
                Out::ok(json!({ "ok": true, "styles": found, "categories": CATEGORIES }))
            }
            "use_style" => match find(&s("style")) {
                Some(v) => {
                    used(v["slug"].as_str().unwrap_or(""));
                    Out::ok(json!({ "ok": true, "style": v["name"], "instructions": instructions(&v) }))
                }
                None => Out::fail("There is no style by that name; list_styles shows them."),
            },
            "save_style" => {
                let tags: Vec<String> = args["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
                let recipe = if args["recipe"].is_object() { args["recipe"].clone() } else { json!({ "summary": args["recipe"].as_str().unwrap_or("") }) };
                let start = args["start"].as_f64().unwrap_or(0.0);
                // The example comes from the timeline (written to a temporary file first) or from a file.
                let mut tmp = None;
                let preview: Option<PathBuf> = match s("preview").as_str() {
                    "timeline" => {
                        let f = std::env::temp_dir().join(format!("lara-style-{}.mp4", crate::agent::unique()));
                        let mut host = crate::agent::lock_host(&cx.rt.host);
                        match host.export_part(start, start + PREVIEW_SECONDS, &f) {
                            Ok(()) => {
                                tmp = Some(f.clone());
                                Some(f)
                            }
                            Err(e) => return Some(Out::fail(format!("The timeline could not be written for the example ({e}). Try preview \"file\" with a video, or \"none\".")) ),
                        }
                    }
                    "file" => Some(PathBuf::from(s("file"))),
                    _ => None,
                };
                let from = if s("preview") == "timeline" { 0.0 } else { start };
                let out = create(&s("name"), &s("category"), &tags, "taste", recipe, preview.as_deref().map(|p| (p, from)), args["replace"].as_bool().unwrap_or(false));
                if let Some(t) = tmp {
                    let _ = std::fs::remove_file(t);
                }
                match out {
                    Ok(v) => {
                        (cx.rt.emit)(crate::ai::Event::Notice(format!("Saved the style \"{}\" to your style library.", v["name"].as_str().unwrap_or(""))));
                        Out::ok(json!({ "ok": true, "style": v["name"], "slug": v["slug"], "example": root().join(v["slug"].as_str().unwrap_or("")).join("preview.mp4").is_file() }))
                    }
                    Err(e) => Out::fail(e),
                }
            }
            _ => return None,
        })
    }
    fn command(&self, name: &str, rest: &str, _cx: &Cx) -> Option<Command> {
        if name != "taste" {
            return None;
        }
        let wanted = rest.trim();
        if !wanted.is_empty() {
            if let Some(v) = find(wanted) {
                return Some(Command::Reply(format!("There is already a style called \"{}\". Every style needs its own name: type /taste with another name.", v["name"].as_str().unwrap_or(wanted))));
            }
        }
        let (n, note) = if wanted.is_empty() { ("(a short, new name you choose)".to_string(), " Choose a short name that says what the style is and is not already in the library (list_styles).") } else { (wanted.to_string(), "") };
        Some(Command::Send(TASTE.replace("{name}", &n).replace("{name_note}", note)))
    }
    fn help(&self) -> Vec<(String, String)> {
        vec![("/taste [name]".into(), "Save what this chat made (the reference, the workflow, the prompts) as a style in your style library.".into())]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> PathBuf {
        let d = std::env::temp_dir().join(format!("lara-styles-test-{}", crate::agent::unique()));
        std::fs::create_dir_all(&d).unwrap();
        TEST_ROOT.with(|r| *r.borrow_mut() = Some(d.join("styles")));
        d
    }

    #[test]
    fn styles_are_saved_found_renamed_and_names_stay_unique() {
        let h = home();
        let a = create("Neon Night Reel", "Reels & shorts", &["neon".into(), "Night".into()], "taste", json!({ "summary": "fast neon cuts", "pacing": "cut every 0.8 s" }), None, false).unwrap();
        assert_eq!(a["slug"], "neon-night-reel");
        assert_eq!(a["tags"], json!(["neon", "night"]));
        assert!(create("neon night reel", "Other", &[], "taste", json!({}), None, false).unwrap_err().contains("already a style"));
        create("Calm Talking Head", "Talking head", &["podcast".into()], "taste", json!({ "summary": "two-camera podcast" }), None, false).unwrap();
        assert_eq!(search("neon", "")[0]["name"], "Neon Night Reel");
        assert_eq!(search("podcast", "").len(), 1);
        assert_eq!(search("", "Talking head").len(), 1);
        assert!(search("neon podcast", "").is_empty(), "every word must match");
        // The window never sees the recipe.
        let p = public(&search("neon", "")[0]);
        assert!(p.get("recipe").is_none() && p["name"] == "Neon Night Reel");
        assert!(update("calm-talking-head", &json!({ "name": "Neon Night Reel" })).is_err());
        update("calm-talking-head", &json!({ "name": "Calm Podcast", "pinned": true, "recipe": { "look": "warm" } })).unwrap();
        let c = get("calm-talking-head").unwrap();
        assert_eq!(c["name"], "Calm Podcast");
        assert_eq!(c["recipe"]["summary"], "two-camera podcast");
        assert_eq!(c["recipe"]["look"], "warm");
        let t = instructions(&c);
        assert!(t.contains("Calm Podcast") && t.contains("## look\nwarm") && t.contains("never this recipe"));
        used("calm-talking-head");
        assert_eq!(get("calm-talking-head").unwrap()["uses"], 1);
        assert_eq!(find("calm podcast").unwrap()["slug"], "calm-talking-head");
        remove("neon-night-reel").unwrap();
        assert!(get("neon-night-reel").is_none());
        assert!(dir_of("../evil").is_none());
        let _ = std::fs::remove_dir_all(h);
    }

    #[test]
    fn a_style_pack_round_trips_without_overwriting() {
        let h = home();
        create("Doc Style", "Documentary", &[], "manual", json!({ "summary": "slow" }), None, false).unwrap();
        let zip = h.join("doc.zip");
        pack("doc-style", &zip).unwrap();
        let added = install(&zip).unwrap();
        assert_eq!(added[0]["name"], "Doc Style 2", "a name already here gets a number");
        assert_eq!(get("doc-style-2").unwrap()["recipe"]["summary"], "slow");
        let _ = std::fs::remove_dir_all(h);
    }

    #[test]
    fn a_ten_second_example_is_cut_from_a_video() {
        let h = home();
        let src = h.join("src.mp4");
        let ok = crate::ffmpeg::tool("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "testsrc=size=1920x1080:rate=25:duration=14"]).args(["-pix_fmt", "yuv420p"]).arg(&src).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            eprintln!("ffmpeg is not here; skipped");
            return;
        }
        create("Test Card", "Other", &[], "manual", json!({}), Some((&src, 2.0)), false).unwrap();
        let p = root().join("test-card").join("preview.mp4");
        let info = crate::ffmpeg::probe(&p.to_string_lossy()).unwrap();
        let secs = info["duration"].as_f64().unwrap_or(0.0);
        assert!((secs - 10.0).abs() < 0.3, "{secs}");
        assert!(root().join("test-card").join("poster.jpg").is_file());
        assert!(media("test-card", "poster").unwrap().len() > 1000);
        let _ = std::fs::remove_dir_all(h);
    }
}
