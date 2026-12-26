//! Stock music, B-roll and sound effects for the creative director.
//!
//! - **Music and sound effects from Openverse** (no key needed). Only licences that allow putting the music to
//!   picture in any video, including commercial ones, are used: public domain (CC0, PDM) and CC BY (credit the
//!   artist). "No derivatives" licences forbid syncing music to video, "ShareAlike" would force the whole video
//!   under the same licence, and "non-commercial" ones rule out monetised videos, so those are left out. The
//!   credit for every track used is written to `CREDITS.txt` next to the downloads.
//! - **B-roll from Pexels and Pixabay**, with the person's free API keys (Settings).
//! - **Free clips with no key** (`find_clips` / `get_clip`, see `clips`): YouTube Creative Commons, Internet Archive,
//!   Wikimedia Commons and NASA, for reactions, meme-style moments, archive film and more.
//! - **Designed sound effects** from an installed add-on that does the "sound-list" and "sound-make" jobs
//!   (see `addons`); an add-on's own tools come in through its MCP server.

use crate::agent::{Cx, Kind, Out, Plugin, ToolDef, View};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const OPENVERSE: &str = "https://api.openverse.org/v1";
/// Licences that allow music in any video, commercial included: public domain and attribution only.
const MUSIC_LICENCES: &str = "cc0,pdm,by";

fn quiet(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// GET a JSON document (curl; a key, if any, goes through standard input as a header).
pub(crate) fn get_json(url: &str, header: Option<String>) -> Result<Value, String> {
    let mut c = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    quiet(&mut c).args(["-sS", "-L", "--max-time", "40", "-A", "Lara video editor", "-K", "-", url]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| format!("Lara could not start curl ({e})."))?;
    {
        use std::io::Write;
        let mut i = child.stdin.take().ok_or("curl did not start")?;
        if let Some(h) = header {
            let _ = writeln!(i, "header = \"{}\"", h.replace(['"', '\r', '\n'], ""));
        }
    }
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(format!("The stock service could not be reached ({}).", String::from_utf8_lossy(&o.stderr).trim()));
    }
    serde_json::from_slice(&o.stdout).map_err(|_| format!("The stock service answered with something unexpected: {}", String::from_utf8_lossy(&o.stdout).chars().take(200).collect::<String>()))
}

/// Download a file (never over an existing one).
pub(crate) fn download(url: &str, to: &Path) -> Result<(), String> {
    if to.exists() {
        return Err(format!("{} already exists.", to.display()));
    }
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let mut c = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    let o = quiet(&mut c).args(["-sS", "-L", "--fail", "--max-time", "600", "-A", "LaraVideoEditor/0.1 (desktop video editor)", "-w", "%{http_code}", "-o"]).arg(to).arg(url).stdout(Stdio::piped()).stderr(Stdio::null()).output();
    let (ok, code) = match &o {
        Ok(o) => (o.status.success(), String::from_utf8_lossy(&o.stdout).trim().to_string()),
        Err(_) => (false, String::new()),
    };
    if !ok || std::fs::metadata(to).map(|m| m.len() < 1000).unwrap_or(true) {
        let _ = std::fs::remove_file(to);
        return Err(match code.as_str() {
            "429" => "The site is refusing downloads for a while (too many requests). Try again in a few minutes.".into(),
            "403" | "401" => format!("The site refused the download (HTTP {code})."),
            "404" | "410" => "That file is no longer there.".into(),
            "" | "000" => "The download did not work (the site could not be reached).".into(),
            c => format!("The download did not work (HTTP {c})."),
        });
    }
    Ok(())
}

fn stock_dir(cx: &Cx) -> PathBuf {
    match cx.project_dir {
        Some(p) => p.join("Lara stock"),
        None => crate::settings::data_dir().join("stock"),
    }
}

pub(crate) fn safe(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '-' }).take(50).collect::<String>().trim_matches('-').to_string()
}

fn credit(cx: &Cx, line: &str) {
    let f = stock_dir(cx).join("CREDITS.txt");
    let old = std::fs::read_to_string(&f).unwrap_or_default();
    if !old.contains(line) {
        let _ = std::fs::create_dir_all(stock_dir(cx));
        let _ = std::fs::write(&f, format!("{old}{line}\n"));
    }
}

/// Openverse audio search: music or sound effects that may be used in any video. Openverse matches titles
/// and tags strictly, so a phrase that finds little is also tried word by word; length is filtered here.
pub fn openverse_search(query: &str, category: &str, min_seconds: Option<f64>, max_seconds: Option<f64>) -> Result<Vec<Value>, String> {
    let enc = |q: &str| -> String { q.chars().map(|c| if c.is_alphanumeric() { c.to_string() } else if c == ' ' { "%20".into() } else { String::new() }).collect() };
    let one = |q: &str| -> Result<Vec<Value>, String> {
        // Openverse files sound effects under no category; most come from Freesound, so that source is asked for.
        let filter = if category == "sound_effect" { "source=freesound".to_string() } else { format!("category={category}") };
        let v = get_json(&format!("{OPENVERSE}/audio/?q={}&{filter}&license={MUSIC_LICENCES}&page_size=20&mature=false", enc(q)), None)?;
        Ok(v["results"].as_array().cloned().unwrap_or_default())
    };
    let mut found = one(query)?;
    let words: Vec<&str> = query.split_whitespace().filter(|w| w.len() > 2).collect();
    if found.len() < 6 && words.len() > 1 {
        for w in &words {
            for r in one(w).unwrap_or_default() {
                if !found.iter().any(|x| x["id"] == r["id"]) {
                    found.push(r);
                }
            }
        }
    }
    let secs = |r: &Value| r["duration"].as_f64().map(|d| d / 1000.0);
    Ok(found
        .into_iter()
        .filter(|r| secs(r).map(|s| min_seconds.map_or(true, |m| s >= m) && max_seconds.map_or(true, |m| s <= m)).unwrap_or(true))
        .take(15)
        .map(|r| {
            json!({ "id": r["id"], "title": r["title"], "by": r["creator"], "preview": r["url"], "seconds": secs(&r).map(|d| (d * 10.0).round() / 10.0), "genres": r["genres"], "tags": r["tags"].as_array().map(|t| t.iter().take(8).filter_map(|x| x["name"].as_str()).collect::<Vec<_>>()), "licence": format!("{} {}", r["license"].as_str().unwrap_or("").to_uppercase(), r["license_version"].as_str().unwrap_or("")) })
        })
        .collect())
}


pub struct Stock;

impl Plugin for Stock {
    fn name(&self) -> &str {
        "stock"
    }
    fn tools(&self, _v: &View) -> Vec<ToolDef> {
        let obj = |p: Value, r: &[&str]| json!({ "type": "object", "properties": p, "required": r });
        let mut t = vec![
            ToolDef::new("find_music", "Search free music (Openverse) that may be used in any video, including monetised ones. Use one to three plain words (mood, genre or instrument, like \"upbeat\", \"piano\", \"lofi\"). Results show length and licence; use get_music to add one. `min_seconds`: long enough to cover the video.", obj(json!({ "query": { "type": "string" }, "min_seconds": { "type": "number" } }), &["query"]), Kind::Read).limit(Duration::from_secs(60)),
            ToolDef::new("find_sound", "Search free sound effects (Openverse): whooshes, hits, risers, ambience, foley.", obj(json!({ "query": { "type": "string" } }), &["query"]), Kind::Read).limit(Duration::from_secs(60)),
            ToolDef::new("get_music", "Download a track or sound found with find_music / find_sound into the project, add it to the library (and the timeline at `at`), and record its credit in CREDITS.txt.", obj(json!({ "id": { "type": "string" }, "at": { "type": "number" }, "track": { "type": "integer" } }), &["id"]), Kind::Edit).limit(Duration::from_secs(700)),
            ToolDef::new("find_broll", "Search free stock video (Pexels, Pixabay) for B-roll. Needs the person's free keys (Settings).", obj(json!({ "query": { "type": "string" }, "orientation": { "type": "string", "enum": ["landscape", "portrait"] } }), &["query"]), Kind::Read).limit(Duration::from_secs(60)),
            ToolDef::new("get_broll", "Download a stock video found with find_broll into the project and add it to the library (and the timeline at `at`).", obj(json!({ "source": { "type": "string", "enum": ["pexels", "pixabay"] }, "url": { "type": "string" }, "name": { "type": "string" }, "credit": { "type": "string" }, "at": { "type": "number" }, "track": { "type": "integer" } }), &["source", "url"]), Kind::Edit).limit(Duration::from_secs(700)),
            ToolDef::new("find_clips", "Search free video clips with no key: reactions, meme-style moments, funny animals, crowds, archive film, space, nature. Sources: YouTube Creative Commons (CC BY), Internet Archive (public domain / CC BY), Wikimedia Commons (CC0 / PD / CC BY) and NASA. Only licences that allow any video, monetised included. Use plain words (\"surprised cat\", \"crowd cheering\", \"1950s kitchen\"); `sources` limits which are searched. Pexels/Pixabay stock is find_broll.", obj(json!({ "query": { "type": "string" }, "sources": { "type": "array", "items": { "type": "string", "enum": ["youtube", "archive", "commons", "nasa"] } }, "per_source": { "type": "integer" } }), &["query"]), Kind::Read).limit(Duration::from_secs(90)),
            ToolDef::new("get_clip", "Download a clip found with find_clips (its `source` and `id`), only the part from `start` to `end` seconds when given (keep clips short: download just the moment you need), add it to the library (and the timeline at `at`), and record its credit in CREDITS.txt. The licence is checked again before download.", obj(json!({ "source": { "type": "string", "enum": ["youtube", "archive", "commons", "nasa"] }, "id": { "type": "string" }, "start": { "type": "number" }, "end": { "type": "number" }, "name": { "type": "string" }, "at": { "type": "number" }, "track": { "type": "integer" } }), &["source", "id"]), Kind::Edit).limit(Duration::from_secs(900)),
        ];
        if crate::addons::provides("sound-list") && crate::addons::provides("sound-make") {
            t.push(ToolDef::new("list_sfx", "List designed sound effects from the installed sound add-on (rendered locally). Kinds include whoosh, riser, hit, ui_pop, glitch, knock, shutter, swell.", obj(json!({ "kind": { "type": "string" } }), &[]), Kind::Read).limit(Duration::from_secs(60)));
            t.push(ToolDef::new("make_sfx", "Render a designed sound effect by id (from list_sfx) to a file, add it to the library and place it at `at`. `seconds` sets its length; `peak` (seconds into it) places its loudest moment, for example on a cut.", obj(json!({ "id": { "type": "string" }, "seconds": { "type": "number" }, "peak": { "type": "number" }, "at": { "type": "number" }, "track": { "type": "integer" } }), &["id"]), Kind::Edit).limit(Duration::from_secs(120)));
        }
        t
    }
    fn call(&self, name: &str, args: &Value, cx: &Cx) -> Option<Out> {
        let s = |k: &str| args[k].as_str().unwrap_or("").trim().to_string();
        let keys = crate::ai::Config::load().keys;
        Some(match name {
            "find_music" | "find_sound" => match openverse_search(&s("query"), if name == "find_music" { "music" } else { "sound_effect" }, args["min_seconds"].as_f64(), if name == "find_sound" { Some(30.0) } else { None }) {
                Ok(r) if r.is_empty() => Out::ok(json!({ "ok": true, "results": [], "note": "Nothing found; try other words (genre, mood, instrument)." })),
                Ok(r) => Out::ok(json!({ "ok": true, "results": r })),
                Err(e) => Out::fail(e),
            },
            "get_music" => {
                let id = s("id");
                if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
                    return Some(Out::fail("Give the id from find_music."));
                }
                let r = match get_json(&format!("{OPENVERSE}/audio/{id}/"), None) {
                    Ok(r) => r,
                    Err(e) => return Some(Out::fail(e)),
                };
                let licence = r["license"].as_str().unwrap_or("");
                if !MUSIC_LICENCES.split(',').any(|l| l == licence) {
                    return Some(Out::fail(format!("That track's licence ({licence}) does not allow use in any video; pick another.")));
                }
                let url = r["url"].as_str().unwrap_or("");
                let ext = match r["filetype"].as_str().unwrap_or("mp3") {
                    "wav" => "wav",
                    "ogg" => "ogg",
                    "flac" => "flac",
                    _ => "mp3",
                };
                let file = stock_dir(cx).join(format!("{}-{}.{ext}", safe(r["title"].as_str().unwrap_or("track")), &id[..8.min(id.len())]));
                if !file.exists() {
                    if let Err(e) = download(url, &file) {
                        return Some(Out::fail(e));
                    }
                }
                let attribution = r["attribution"].as_str().map(str::to_string).unwrap_or_else(|| format!("\"{}\" by {} ({})", r["title"].as_str().unwrap_or(""), r["creator"].as_str().unwrap_or(""), licence));
                credit(cx, &format!("{} Source: {}", attribution.lines().next().unwrap_or(""), r["foreign_landing_url"].as_str().unwrap_or("")));
                match crate::motion::add_and_place(&cx.rt.host, &file, &safe(r["title"].as_str().unwrap_or("music")), args["at"].as_f64(), args["track"].as_u64(), Some(false)) {
                    Ok(mut v) => {
                        v["credit"] = json!(attribution);
                        v["credits_file"] = json!(stock_dir(cx).join("CREDITS.txt").display().to_string());
                        Out::ok(v)
                    }
                    Err(e) => Out::fail(e),
                }
            }
            "find_broll" => {
                let q: String = s("query").chars().map(|c| if c.is_alphanumeric() { c.to_string() } else if c == ' ' { "+".into() } else { String::new() }).collect();
                let portrait = args["orientation"] == "portrait";
                let mut results = vec![];
                let mut notes = vec![];
                match keys.get("pexels") {
                    Some(k) => match get_json(&format!("https://api.pexels.com/videos/search?query={q}&per_page=8&orientation={}", if portrait { "portrait" } else { "landscape" }), Some(format!("Authorization: {k}"))) {
                        Ok(v) => {
                            for it in v["videos"].as_array().into_iter().flatten() {
                                let files = it["video_files"].as_array().cloned().unwrap_or_default();
                                let best = files.iter().filter(|f| f["file_type"] == "video/mp4" && f["width"].as_u64().unwrap_or(0) <= 2000).max_by_key(|f| f["width"].as_u64().unwrap_or(0));
                                if let Some(f) = best {
                                    results.push(json!({ "source": "pexels", "thumb": it["image"], "url": f["link"], "seconds": it["duration"], "size": format!("{}x{}", f["width"], f["height"]), "by": it["user"]["name"], "page": it["url"], "credit": format!("Video by {} on Pexels", it["user"]["name"].as_str().unwrap_or("")) }));
                                }
                            }
                        }
                        Err(e) => notes.push(format!("Pexels: {e}")),
                    },
                    None => notes.push("No Pexels key (free at pexels.com/api).".into()),
                }
                match keys.get("pixabay") {
                    Some(k) => match get_json(&format!("https://pixabay.com/api/videos/?key={k}&q={q}&per_page=8&safesearch=true"), None) {
                        Ok(v) => {
                            for it in v["hits"].as_array().into_iter().flatten() {
                                let f = &it["videos"]["medium"];
                                if f["url"].as_str().map(|u| !u.is_empty()).unwrap_or(false) {
                                    results.push(json!({ "source": "pixabay", "thumb": f["thumbnail"], "url": f["url"], "seconds": it["duration"], "size": format!("{}x{}", f["width"], f["height"]), "by": it["user"], "tags": it["tags"], "page": it["pageURL"], "credit": format!("Video by {} on Pixabay", it["user"].as_str().unwrap_or("")) }));
                                }
                            }
                        }
                        Err(e) => notes.push(format!("Pixabay: {e}")),
                    },
                    None => notes.push("No Pixabay key (free at pixabay.com/api/docs).".into()),
                }
                if results.is_empty() && !notes.is_empty() {
                    return Some(Out::fail(format!("No stock video: {}. Use B-roll from the person's own footage instead (footage_log, shots marked broll).", notes.join(" "))));
                }
                Out::ok(json!({ "ok": true, "results": results, "notes": notes }))
            }
            "get_broll" => {
                let url = s("url");
                let allowed = ["https://videos.pexels.com/", "https://player.vimeo.com/", "https://cdn.pixabay.com/", "https://pixabay.com/"];
                if !allowed.iter().any(|a| url.starts_with(a)) {
                    return Some(Out::fail("Use a video url from find_broll."));
                }
                let name = if s("name").is_empty() { "broll".to_string() } else { safe(&s("name")) };
                let file = stock_dir(cx).join(format!("{name}-{}.mp4", crate::agent::unique() % 100_000));
                if let Err(e) = download(&url, &file) {
                    return Some(Out::fail(e));
                }
                if !s("credit").is_empty() {
                    credit(cx, &format!("{} ({})", s("credit"), s("source")));
                }
                match crate::motion::add_and_place(&cx.rt.host, &file, &name, args["at"].as_f64(), args["track"].as_u64(), Some(false)) {
                    Ok(v) => Out::ok(v),
                    Err(e) => Out::fail(e),
                }
            }
            "find_clips" => {
                let sources: Vec<String> = args["sources"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
                let n = args["per_source"].as_u64().unwrap_or(6).clamp(1, 15) as usize;
                let (results, notes) = crate::clips::find(&s("query"), &sources, n);
                if results.is_empty() {
                    return Some(Out::ok(json!({ "ok": true, "results": [], "notes": notes, "note": "Nothing found; try other plain words, or find_broll for Pexels/Pixabay." })));
                }
                Out::ok(json!({ "ok": true, "results": results, "notes": notes }))
            }
            "get_clip" => {
                let name = if s("name").is_empty() { format!("{}-clip", s("source")) } else { safe(&s("name")) };
                match crate::clips::fetch(&s("source"), &s("id"), args["start"].as_f64(), args["end"].as_f64(), &stock_dir(cx).join("clips"), &name) {
                    Ok((file, line)) => {
                        credit(cx, &line);
                        match crate::motion::add_and_place(&cx.rt.host, &file, &name, args["at"].as_f64(), args["track"].as_u64(), Some(false)) {
                            Ok(mut v) => {
                                v["credit"] = json!(line);
                                v["file"] = json!(file.display().to_string());
                                Out::ok(v)
                            }
                            Err(e) => Out::fail(e),
                        }
                    }
                    Err(e) => Out::fail(e),
                }
            }
            "list_sfx" => {
                let Some(mut c) = crate::addons::job("sound-list", &[("kind", s("kind"))]) else { return Some(Out::fail("No sound add-on is installed (account menu, Add-ons).")) };
                match c.output() {
                    Ok(o) if o.status.success() => Out::ok(json!({ "ok": true, "sounds": String::from_utf8_lossy(&o.stdout).chars().take(6000).collect::<String>() })),
                    Ok(o) => Out::fail(String::from_utf8_lossy(&o.stderr).chars().take(400).collect::<String>()),
                    Err(e) => Out::fail(e.to_string()),
                }
            }
            "make_sfx" => {
                let id = s("id");
                if id.is_empty() || !id.chars().all(|c| c.is_alphanumeric() || "_/-".contains(c)) {
                    return Some(Out::fail("Give a sound id from list_sfx, like whoosh_fast/crisp."));
                }
                let file = stock_dir(cx).join("sfx").join(format!("{}-{}.wav", safe(&id), crate::agent::unique() % 100_000));
                let _ = std::fs::create_dir_all(file.parent().unwrap());
                let vars = [
                    ("id", id.clone()),
                    ("out", file.display().to_string()),
                    ("seconds", args["seconds"].as_f64().map(|d| format!("{d:.2}")).unwrap_or_default()),
                    ("peak", args["peak"].as_f64().map(|p| format!("{p:.2}")).unwrap_or_default()),
                ];
                let Some(mut c) = crate::addons::job("sound-make", &vars) else { return Some(Out::fail("No sound add-on is installed (account menu, Add-ons).")) };
                match c.output() {
                    Ok(o) if o.status.success() && file.is_file() => match crate::motion::add_and_place(&cx.rt.host, &file, &safe(&id), args["at"].as_f64(), args["track"].as_u64(), Some(false)) {
                        Ok(v) => Out::ok(v),
                        Err(e) => Out::fail(e),
                    },
                    Ok(o) => Out::fail(format!("The sound add-on could not render it: {}", String::from_utf8_lossy(&o.stderr).chars().take(300).collect::<String>())),
                    Err(e) => Out::fail(e.to_string()),
                }
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live: Openverse answers and only usable licences come back. `cargo test -p lara-media live_openverse -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_openverse_music_search() {
        let r = openverse_search("happy upbeat acoustic", "music", Some(30.0), None).unwrap();
        eprintln!("{}", serde_json::to_string_pretty(&r).unwrap());
        assert!(!r.is_empty());
        assert!(r.iter().all(|x| { let l = x["licence"].as_str().unwrap_or(""); l.starts_with("CC0") || l.starts_with("PDM") || l.starts_with("BY ") }), "only free-to-use licences");
    }
}
