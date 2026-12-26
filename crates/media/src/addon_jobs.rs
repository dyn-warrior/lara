//! What installed add-ons do for Lara's own buttons and tools: taking the background away from a picture or a video,
//! splitting sound into the voice and the music, and finding and offering the add-on a job needs.

use crate::addons;
use crate::agent::{lock_host, Cx, Kind, Out, Plugin, ToolDef, View};
use crate::ai::{run_one, Event};
use crate::workspace::{Approval, Question};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Spare footage kept on either side of the part a clip plays, so that it can still be trimmed a little longer.
const SPARE: f64 = 1.0;

/// What a job works on: the part of a file that a clip plays, or a whole file.
#[derive(Debug, PartialEq)]
struct Part {
    path: PathBuf,
    name: String,
    picture: bool,
    clip: Option<u64>,
    /// Where the job starts in the file, and how long it goes on (0 for the rest of the file).
    start: f64,
    seconds: f64,
    /// Where the clip starts in the file the job makes.
    lead: f64,
    fps: f64,
}

/// Which part of its file a clip needs, with some to spare: (start, seconds, where the clip starts in it). For a
/// picture (`fps` above 0) the start falls on one of the file's own frames, so that the clip shows the same ones after.
fn span(from: f64, used: f64, length: f64, fps: f64) -> (f64, f64, f64) {
    let on_frame = |t: f64| if fps > 0.0 { (t * fps).round() / fps } else { t };
    // The timeline is given in thousandths of a second.
    let from = if (on_frame(from) - from).abs() < 0.001 { on_frame(from) } else { from };
    let start = on_frame((from - SPARE).max(0.0));
    let end = (from + used + SPARE).min(length.max(from + used));
    (start, end - start, from - start)
}

fn part_of(args: &Value, cx: &Cx, sound: bool) -> Result<Part, String> {
    let mut host = lock_host(&cx.rt.host);
    let library = host.library();
    let timeline = host.timeline();
    drop(host);
    let file = |id: &Value| library.iter().find(|m| m["id"] == *id);
    let clips = || timeline["tracks"].as_array().into_iter().flatten().flat_map(|t| t["clips"].as_array().into_iter().flatten().map(move |c| (t["kind"].as_str().unwrap_or(""), c)));
    if let Some(id) = args["clip"].as_u64() {
        let (kind, given) = clips().find(|(_, c)| c["id"] == id).ok_or("That clip is no longer on the timeline.")?;
        // A picture and its sound are two linked clips: use the one the job is about.
        let wanted = if sound { "audio" } else { "video" };
        let clip = if kind == wanted {
            given
        } else {
            clips().find(|(k, c)| *k == wanted && !given["link"].is_null() && c["link"] == given["link"]).map(|(_, c)| c).ok_or(if sound { "That clip has no sound on the timeline." } else { "That clip has no picture." })?
        };
        let m = file(&clip["media"]).ok_or("That clip does not play a file.")?;
        let (from, length) = (clip["in"].as_f64().unwrap_or(0.0), m["seconds"].as_f64().unwrap_or(0.0));
        let used = clip["dur"].as_f64().unwrap_or(0.0) * clip["speed"].as_f64().unwrap_or(1.0);
        let remapped = clip["effects"].as_array().is_some_and(|e| e.iter().any(|e| e["kind"] == "time_remap" && e["enabled"] != false));
        // A clip whose speed changes along the way can reach any part of its file.
        let (start, seconds, lead) = if remapped { (0.0, 0.0, from) } else { span(from, used, length, if sound { 0.0 } else { m["fps"].as_f64().unwrap_or(0.0) }) };
        return Ok(Part { path: m["path"].as_str().unwrap_or("").into(), name: m["name"].as_str().unwrap_or("").into(), picture: m["kind"] == "picture", clip: clip["id"].as_u64(), start, seconds, lead, fps: m["fps"].as_f64().unwrap_or(0.0) });
    }
    let path = args["file"].as_str().map(str::trim).filter(|p| !p.is_empty()).ok_or("Say which clip or file.")?;
    let path = library.iter().find(|m| m["name"] == path || m["id"].to_string() == path).and_then(|m| m["path"].as_str()).unwrap_or(path);
    if !Path::new(path).is_file() {
        return Err(format!("There is no file at {path}."));
    }
    let info = crate::ffmpeg::probe(path)?;
    let name = Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let start = args["start"].as_f64().unwrap_or(0.0).max(0.0);
    let seconds = args["end"].as_f64().map(|e| (e - start).max(0.1)).unwrap_or(0.0);
    Ok(Part { path: path.into(), name, picture: info["kind"] == "image", clip: None, start, seconds, lead: 0.0, fps: info["fps"].as_f64().unwrap_or(0.0) })
}

/// A new file or folder name for what a job makes, in the project's own folder when it has one.
fn target(cx: &Cx, name: &str, what: &str) -> Result<PathBuf, String> {
    let dir = match cx.project_dir {
        Some(p) => p.join("Lara renders"),
        None => crate::settings::data_dir().join("renders"),
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("Lara could not make the folder {} ({e}).", dir.display()))?;
    let stem: String = Path::new(name).file_stem().map(|s| s.to_string_lossy().chars().filter(|c| c.is_alphanumeric() || " -_".contains(*c)).take(40).collect()).unwrap_or_default();
    Ok(dir.join(free_name(&dir, &format!("{}-{what}", stem.trim()))))
}

/// The name itself, or with the next number when something in the folder has it. Clips play the files made before.
fn free_name(dir: &Path, name: &str) -> String {
    let taken = |n: &str| dir.join(n).exists() || ["png", "mov"].iter().any(|e| dir.join(format!("{n}.{e}")).exists());
    (1..).map(|i| if i == 1 { name.to_string() } else { format!("{name}-{i}") }).find(|n| !taken(n)).unwrap()
}

/// The answer when no installed add-on does a job: the one that would, for the person to install.
fn missing(slot: &str) -> String {
    match addons::offer(slot) {
        Ok(a) => format!("This needs the add-on \"{}\" (id {}, {}), which is not installed. Offer it with install_addon.", a["name"].as_str().unwrap_or(""), a["id"].as_str().unwrap_or(""), a["size"].as_str().unwrap_or("size not given")),
        Err(e) => format!("This needs an add-on that is not installed, and it could not be looked up: {e}"),
    }
}

fn run(cx: &Cx, slot: &str, label: &str, vars: &[(&str, String)]) -> Result<Value, String> {
    let mut shown = -1;
    (cx.rt.emit)(Event::Progress(format!("{label}…")));
    addons::run_job(slot, vars, &cx.rt.cancel, &mut |p| {
        let percent = (p * 100.0).round() as i32;
        if percent != shown {
            shown = percent;
            (cx.rt.emit)(Event::Progress(format!("{label}: {percent}%")));
        }
    })
}

fn seconds(v: f64) -> String {
    if v > 0.0 { format!("{v:.6}") } else { String::new() }
}

/// Add a made file to the library under a name of its own.
fn add(host: &mut dyn crate::ai::Host, path: &Path, name: &str) -> Result<Value, String> {
    let mut info = crate::ffmpeg::probe(&path.to_string_lossy())?;
    info["name"] = json!(name);
    Ok(run_one(host, "media.add", &info)?["media"].clone())
}

fn remove_background(args: &Value, cx: &Cx) -> Result<Value, String> {
    let part = part_of(args, cx, false)?;
    if !addons::provides("cutout") {
        return Err(missing("cutout"));
    }
    let base = target(cx, &part.name, "cutout")?;
    let out = PathBuf::from(format!("{}.{}", base.display(), if part.picture { "png" } else { "mov" }));
    // Asking for a moment just before the frame makes sure that it is the first one read.
    let start = if part.fps > 0.0 { part.start - 0.25 / part.fps } else { part.start };
    let done = run(cx, "cutout", "Removing the background", &[("in", part.path.display().to_string()), ("out", out.display().to_string()), ("start", seconds(start)), ("seconds", seconds(part.seconds))]);
    let done = match done {
        Ok(d) if out.is_file() => d,
        other => {
            let _ = std::fs::remove_file(&out);
            return Err(other.err().unwrap_or_else(|| "The background could not be removed.".into()));
        }
    };
    // Next to nothing left, or next to nothing gone, means no subject stood out.
    let share = done["covered"].as_f64().unwrap_or(0.5);
    let note = if share < 0.005 { "Almost nothing was kept: no clear subject was found." } else if share > 0.97 { "Almost everything was kept: no clear background was found." } else { "" };
    let mut host = lock_host(&cx.rt.host);
    host.begin("Remove background");
    let result = (|| {
        let media = add(&mut *host, &out, &format!("{} (cut out)", part.name))?;
        match part.clip {
            Some(c) => {
                run_one(&mut *host, "clip.replace-from-folder", &json!({ "clips": [c], "item": media, "at": part.lead, "alone": true }))?;
            }
            None => {
                if let Some(at) = args["at"].as_f64() {
                    let track = args["track"].as_u64().or(crate::motion::sequence_from_state(&host.state()).3);
                    run_one(&mut *host, "clip.add", &json!({ "media": media, "at": at, "track": track, "mode": "overwrite" }))?;
                }
            }
        }
        Ok(json!({ "ok": true, "file": out.display().to_string(), "media": media, "clip": part.clip, "kept": format!("{:.0}% of the picture", share * 100.0), "note": note }))
    })();
    host.end();
    result
}

fn split_sound(args: &Value, cx: &Cx) -> Result<Value, String> {
    let part = part_of(args, cx, true)?;
    if !addons::provides("stems") {
        return Err(missing("stems"));
    }
    let folder = target(cx, &part.name, "sound")?;
    let parts = if args["parts"] == "four" { "four" } else { "two" };
    let done = run(cx, "stems", "Splitting the sound", &[("in", part.path.display().to_string()), ("folder", folder.display().to_string()), ("start", seconds(part.start)), ("seconds", seconds(part.seconds)), ("parts", parts.into())]);
    let done = match done {
        Ok(d) => d,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&folder);
            return Err(e);
        }
    };
    let made: Vec<(String, PathBuf, f64)> = done["parts"].as_array().into_iter().flatten().filter_map(|p| Some((p["name"].as_str()?.to_string(), PathBuf::from(p["file"].as_str()?), p["level"].as_f64().unwrap_or(0.0)))).collect();
    let mut host = lock_host(&cx.rt.host);
    host.begin("Split voice and music");
    let result = (|| {
        let mut ids = vec![];
        for (name, file, _) in &made {
            ids.push(add(&mut *host, file, &format!("{} ({name})", part.name))?);
        }
        let clips = match part.clip {
            Some(c) => run_one(&mut *host, "clip.sound-parts", &json!({ "clip": c, "parts": ids, "at": part.lead }))?["clips"].clone(),
            None => Value::Null,
        };
        let list: Vec<Value> = made.iter().zip(&ids).enumerate().map(|(i, ((name, file, level), id))| json!({ "part": name, "media": id, "clip": clips[i], "file": file.display().to_string(), "level_db": level, "silent": *level < -60.0 })).collect();
        Ok(json!({ "ok": true, "parts": list }))
    })();
    host.end();
    result
}

fn install_addon(args: &Value, cx: &Cx) -> Result<Value, String> {
    let entry = addons::entry(args["id"].as_str().unwrap_or("").trim())?;
    let text = |k: &str| entry[k].as_str().unwrap_or("").to_string();
    if entry["installed"] == true {
        return Ok(json!({ "ok": true, "installed": text("name"), "how_to_use": text("guide") }));
    }
    let lines = [text("description"), format!("Size: {}", text("size")), format!("Licence: {}", text("licence")), text("terms"), text("homepage")];
    let detail = lines.into_iter().filter(|l| !l.trim().is_empty() && l != "Size: ").collect::<Vec<_>>().join("\n");
    if (cx.rt.ask)(Question { kind: "addon".into(), title: format!("Install {}?", text("name")), detail }) == Approval::No {
        return Err("The person chose not to install it. Carry on without it, and do not ask again unless they bring it up.".into());
    }
    let name = text("name");
    let rec = addons::install(&entry, &|s| (cx.rt.emit)(Event::Progress(format!("{name}: {s}"))))?;
    Ok(json!({ "ok": true, "installed": name, "how_to_use": rec["guide"], "note": if rec["mcp"].is_object() { "Its own tools are there from the person's next message." } else { "It can be used now." } }))
}

pub struct AddonJobs;

impl Plugin for AddonJobs {
    fn name(&self) -> &str {
        "addon-jobs"
    }
    fn tools(&self, _v: &View) -> Vec<ToolDef> {
        let hour = Duration::from_secs(3600);
        vec![
            ToolDef::new(
                "remove_background",
                "Remove the background of a picture or a video, without a green screen (free, on this computer): the main subject is kept and the rest becomes transparent, so whatever is on the tracks below shows through. Give `clip` for a clip on the timeline (its file is swapped where it stands; trims, position, effects and keyframes are kept, and it can be undone), or `file` for a library file (the result goes to the library, and onto the timeline at `at` when given). For footage shot on a green or blue screen use the chroma key effect instead.",
                json!({ "type": "object", "properties": {
                    "clip": { "type": "integer", "description": "A clip on the timeline." },
                    "file": { "type": "string", "description": "Or a library file: its path, name or media id." },
                    "start": { "type": "number", "description": "With `file`: only from this second..." }, "end": { "type": "number", "description": "...to this one." },
                    "at": { "type": "number", "description": "With `file`: place it on the timeline here." }, "track": { "type": "integer" } } }),
                Kind::Edit,
            )
            .limit(hour),
            ToolDef::new(
                "split_sound",
                "Split sound into the voice and the music (free, on this computer), to remove or turn down music under speech, take the vocals out of a song, or clean up a voice. Give `clip` for a clip on the timeline (the parts take the place of its sound on tracks of their own, in sync, and it can be undone), or `file` for a library file (the parts go to the library). Then set the volume of each part, or delete the one not wanted. For steady hiss or hum use noise reduction instead.",
                json!({ "type": "object", "properties": {
                    "clip": { "type": "integer", "description": "A clip on the timeline (its sound, or the picture linked with it)." },
                    "file": { "type": "string", "description": "Or a library file: its path, name or media id." },
                    "parts": { "type": "string", "enum": ["two", "four"], "description": "two: voice, music (default). four: voice, drums, bass, other." },
                    "start": { "type": "number" }, "end": { "type": "number" } } }),
                Kind::Edit,
            )
            .limit(hour),
            ToolDef::new(
                "find_addons",
                "Look for an add-on when the task needs something Lara and the installed add-ons cannot do. Say the need in plain words. Answers with the add-ons that fit: what each does, its size, its licence, and whether it is installed.",
                json!({ "type": "object", "properties": { "need": { "type": "string", "description": "For example: web-style motion graphics." } }, "required": ["need"] }),
                Kind::Read,
            ),
            ToolDef::new(
                "install_addon",
                "Offer the person an add-on from Lara's list and install it when they agree (they are asked in the window). Use it when the task needs one, not to collect extras.",
                json!({ "type": "object", "properties": { "id": { "type": "string", "description": "The add-on's id from find_addons." } }, "required": ["id"] }),
                Kind::Edit,
            )
            .limit(hour),
        ]
    }
    fn call(&self, name: &str, args: &Value, cx: &Cx) -> Option<Out> {
        let r = match name {
            "remove_background" => remove_background(args, cx),
            "split_sound" => split_sound(args, cx),
            "find_addons" => addons::find(args["need"].as_str().unwrap_or("")).map(|a| if a.is_empty() { json!({ "addons": [], "note": "Nothing on the list fits." }) } else { json!({ "addons": a }) }),
            "install_addon" => install_addon(args, cx),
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
    fn a_new_file_never_takes_the_name_of_an_earlier_one() {
        let d = std::env::temp_dir().join(format!("lara-names-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(free_name(&d, "a-cutout"), "a-cutout");
        std::fs::write(d.join("a-cutout.mov"), "").unwrap();
        std::fs::create_dir(d.join("a-cutout-2")).unwrap();
        assert_eq!(free_name(&d, "a-cutout"), "a-cutout-3");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A job gets the part of the file a clip plays with a second to spare, and the clip starts at the same picture.
    #[test]
    fn a_clip_gets_its_part_of_the_file_with_some_to_spare() {
        assert_eq!(span(6.0, 3.0, 20.0, 0.0), (5.0, 5.0, 1.0));
        assert_eq!(span(0.4, 3.0, 20.0, 0.0), (0.0, 4.4, 0.4), "no more than there is before it");
        assert_eq!(span(6.0, 3.0, 9.0, 0.0), (5.0, 4.0, 1.0), "or after it");
        assert_eq!(span(0.0, 3.0, 2.99, 0.0), (0.0, 3.0, 0.0), "a length rounded down");
        // Frame 61 of a 30 fps file is at 2.0333..., given as 2.033.
        let (start, _, lead) = span(2.033, 3.0, 20.0, 30.0);
        assert!((start * 30.0 - 31.0).abs() < 1e-9 && (lead * 30.0 - 30.0).abs() < 1e-9, "{start} {lead}");
    }
}
