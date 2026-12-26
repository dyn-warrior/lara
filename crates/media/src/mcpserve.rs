//! Lara as an MCP server, giving an AI assistant the editor:
//! - one typed tool per common edit (its parameters come from the command's own definition, with enums and an
//!   example), and every edit answers with the timeline as it is afterwards;
//! - tools to inspect (timeline, project, one clip) and to look (`render_frame` returns the pictures themselves);
//! - for the hundreds of rarer commands: `find_commands` -> `command_info` -> `run_command` / `run_commands`.
//!
//! The same handler serves Streamable HTTP inside the running app (127.0.0.1 only, with a token) and stdio from
//! `lara-cli`. Each call works on whatever `Host` it is given: the open project in the app, or a project file.

use crate::ai::{self, Host};
use lara_core::ai as know;
use serde_json::{json, Map, Value};
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};

pub const PROTOCOL: &str = "2025-06-18";
pub const DEFAULT_PORT: u16 = 9877;

const INSTRUCTIONS: &str = "Lara video editor: the project open in the Lara window (or a project file).
- Common edits have their own tools (add_clip, split_clips, trim_clip, move_clips, set_clip, change_speed, add_transition, add_effect, grade, add_title, ...). Each edit is one undo step and answers with the timeline as it is now: read the new clip ids from it (splitting and adding make new ids).
- Check your work: timeline_inspect (every track and clip), clip_inspect (one clip in full), project_inspect (library files and their ids), render_frame (the pictures at given times: look at them).
- Times are seconds on the timeline. Ids are plain numbers. Leaving out clips/clip uses the selected clips.
- Anything else (about 590 more commands: captions, masks, multicam, audio repair, colour wheels, export settings...): find_commands -> command_info -> run_command, or run_commands for several as one undo step.
- Effect and transition kinds and their settings: list_effects.
- These tools edit the project. Lara itself (its preferences, keyboard shortcuts, program and settings) is not changed through them.";

/// The common edits, each its own tool: (tool name, command id, what to add to the command's own help).
const TYPED: &[(&str, &str, &str)] = &[
    ("import_media", "", ""),
    ("add_clip", "clip.add", "Example: {\"media\": 5, \"at\": 12.5, \"mode\": \"insert\"}. Media ids come from import_media or project_inspect. Leave out at to add at the end."),
    ("split_clips", "clip.split", "Example: {\"at\": 4.2} cuts everything under 4.2 s (or the clips given). The pieces get new ids: read them from the answer."),
    ("trim_clip", "clip.trim", "Example: {\"clip\": 12, \"edge\": \"end\", \"to\": 8.0, \"ripple\": true}."),
    ("move_clips", "clip.move", "Example: {\"clips\": [12, 13], \"by\": -1.5} or {\"clips\": [12], \"to\": 20, \"trackBy\": -1} (one track up)."),
    ("delete_clips", "clip.delete", "Example: {\"clips\": [12], \"ripple\": true} closes the gap."),
    ("duplicate_clips", "clip.duplicate", ""),
    ("set_clip", "clip.set", "Position, size, opacity, volume, fades, name, on/off. Example: {\"clips\": [12], \"scale\": 1.2, \"x\": 0.1, \"opacity\": 0.8}."),
    ("change_speed", "clip.speed", "Example: {\"clips\": [12], \"speed\": 0.5, \"ripple\": true}."),
    ("freeze_frame", "clip.frame-hold", ""),
    ("fit_to_frame", "clip.fit", ""),
    ("fill_frame", "clip.fill", ""),
    ("add_text", "text.add", "Simple words on the picture. For styled titles use add_title."),
    ("add_title", "graphics.new-text", "A styled text graphic. Example: {\"text\": \"LARA\", \"size\": 160, \"font\": \"Inter\", \"fontStyle\": \"Bold\", \"time\": 2, \"seconds\": 3}. Style it with style_title."),
    ("style_title", "graphics.set", "Example: {\"clip\": 30, \"layer\": 0, \"props\": {\"fill_color\": \"#C6FF00\", \"size\": 160, \"font_style\": \"Bold\"}}."),
    ("add_effect", "effect.add", "Kinds come from list_effects (type picture). Example: {\"clips\": [12], \"kind\": \"gaussian_blur\"}. The answer gives the effect's id on the clip; change its settings with set_effect."),
    ("set_effect", "effect.set", "Example: {\"clip\": 12, \"effect\": 1, \"param\": \"radius\", \"value\": 20}. Setting names and ranges: list_effects."),
    ("remove_effect", "effect.remove", ""),
    ("add_transition", "transition.add", "The transition leads into the clip given. Kinds: list_effects (type transition). Example: {\"clips\": [13], \"kind\": \"cross_dissolve\", \"duration\": 0.5}."),
    ("set_transition", "transition.set", ""),
    ("transition_on_every_cut", "transition.add-to-all-cuts", ""),
    ("grade", "grade.set", "One colour control per call. Warmer = higher temperature. Example: {\"clips\": [12, 13], \"key\": \"contrast\", \"value\": 15}."),
    ("grade_curve", "grade.set-curve", "Example: {\"clip\": 12, \"curve\": \"master\", \"points\": [[0,0],[0.25,0.2],[0.75,0.82],[1,1]]}."),
    ("reset_grade", "grade.reset", ""),
    ("add_caption", "captions.add", ""),
    ("set_caption_text", "captions.set-text", ""),
    ("speak_text", "voice.create", "A computer voice reads the text; the recording goes on the timeline."),
    ("add_track", "track.add", ""),
    ("add_marker", "marker.add", ""),
    ("close_gaps", "timeline.close-all-gaps", ""),
    ("select_clips", "edit.select", ""),
    ("move_playhead", "playhead.set", ""),
    ("undo", "edit.undo", ""),
    ("redo", "edit.redo", ""),
    ("measure_loudness", "audio.loudness", ""),
    ("export_video", "queue.add", "Example: {\"preset\": \"youtube\", \"path\": \"<folder>/film.mp4\", \"start\": true, \"wait\": true}. export.preset.list (run_command) lists the presets."),
];

/// The command behind one of the typed tools.
pub fn command_of(tool: &str) -> Option<&'static str> {
    TYPED.iter().find(|t| t.0 == tool && !t.1.is_empty()).map(|t| t.1)
}

fn tool(name: &str, description: &str, props: Value, required: &[&str]) -> Value {
    json!({ "name": name, "description": description, "inputSchema": { "type": "object", "properties": props, "required": required } })
}

/// A parameter's JSON schema from its kind in the command definition.
fn param_schema(id: &str, p: &lara_core::commands::Param) -> Value {
    let help = p.help;
    let mut s = match p.kind {
        "seconds" => json!({ "type": "number", "description": format!("Seconds. {help}") }),
        "number" => json!({ "type": "number" }),
        "bool" => json!({ "type": "boolean" }),
        "clip" | "track" | "media" | "marker" => json!({ "type": "integer", "description": format!("A {} id. {help}", p.kind) }),
        "clips" | "tracks" => json!({ "type": "array", "items": { "type": "integer" } }),
        k if k.starts_with("choice:") => json!({ "type": "string", "enum": k[7..].split('|').collect::<Vec<_>>() }),
        // "text" settings that hold a list or a set of values take them as JSON.
        _ if help.contains('[') || help.contains('{') || help.contains("(a list)") || help.contains("A list") => json!({}),
        _ => json!({ "type": "string" }),
    };
    if s.get("description").is_none() {
        s["description"] = json!(help);
    }
    // The grade's controls are a fixed set: name them.
    if id == "grade.set" && p.name == "key" {
        s["enum"] = json!(lara_core::grade::PARAMS.iter().map(|g| g.key).collect::<Vec<_>>());
    }
    if id == "grade.set" && p.name == "value" {
        let normal: Vec<String> = lara_core::grade::PARAMS.iter().filter(|g| g.default != 0.0).map(|g| format!("{} {}", g.key, g.default)).collect();
        s["description"] = json!(format!("The new value, not a change. 0 leaves the picture unchanged, except for these: {}.", normal.join(", ")));
    }
    if id == "transition.add" && p.name == "kind" || id == "transition.add-to-all-cuts" && p.name == "kind" {
        let kinds: Vec<Value> = lara_core::effects::transition_catalog().as_array().into_iter().flatten().filter(|t| t["audio"] != true).map(|t| t["kind"].clone()).collect();
        if !kinds.is_empty() {
            s["enum"] = json!(kinds);
        }
    }
    s
}

fn typed_tool(name: &str, id: &str, extra: &str) -> Option<Value> {
    let c = lara_core::commands::find(id)?;
    let mut props = Map::new();
    let mut required = vec![];
    for p in c.params.iter().filter(|p| !p.help.starts_with("Filled in by Lara")) {
        props.insert(p.name.to_string(), param_schema(id, p));
        if p.required {
            required.push(p.name);
        }
    }
    let answer = if c.edits { " Answers with the timeline afterwards." } else { "" };
    // A title's settings are a fixed set: name them all.
    let extra = if id == "graphics.set" {
        use lara_core::graphics as g;
        format!(
            "{extra} Settings for props: numbers {}; colours {} (#RRGGBB or #RRGGBBAA); on/off {}; text {}.",
            g::NUMS.iter().map(|n| n.0).collect::<Vec<_>>().join(", "),
            g::COLORS.iter().map(|c| c.0).collect::<Vec<_>>().join(", "),
            g::FLAGS.iter().map(|f| f.0).collect::<Vec<_>>().join(", "),
            g::TEXTS.join(", ")
        )
    } else {
        extra.to_string()
    };
    let extra = extra.as_str();
    let desc = format!("{}: {}{}{}", c.title, c.help, if extra.is_empty() { String::new() } else { format!(" {extra}") }, answer);
    Some(tool(name, &desc, Value::Object(props), &required))
}

/// Every tool this server offers.
pub fn tools() -> Vec<Value> {
    let mut out = vec![tool(
        "import_media",
        "Bring video, sound or picture files into the library (their details are read first). Answers with each file's media id, for add_clip.",
        json!({ "paths": { "type": "array", "items": { "type": "string" }, "description": "Full paths of the files." } }),
        &["paths"],
    )];
    out.extend(TYPED.iter().filter(|t| !t.1.is_empty()).filter_map(|(n, id, x)| typed_tool(n, id, x)));
    out.extend([
        tool("timeline_inspect", "The timeline now: size, frame rate, length, playhead, selection, markers, and every track with every clip (id, name, start-end, file, speed, volume, effects, grade, transition, text). Use it after edits to check and to get fresh ids.", json!({ "json": { "type": "boolean", "description": "The full data as JSON instead of the compact text (keyframes, effect settings)." } }), &[]),
        tool("clip_inspect", "One clip in full, as JSON: position, size, opacity, keyframes, every effect with its settings, grade, transition, text.", json!({ "clip": { "type": "integer" } }), &["clip"]),
        tool("project_inspect", "The whole project: sequence settings, every library file with its media id, path and length, the tracks with their clips, selection and playhead.", json!({}), &[]),
        tool("render_frame", "Draw the timeline at one or more moments and return the pictures, so you can see the result: framing, text, colour, effects. Look before you report a visual change done.", json!({ "times": { "type": "array", "items": { "type": "number" }, "description": "Seconds on the timeline, up to 6. Default the playhead." }, "size": { "type": "string", "enum": ["small", "normal", "full"], "description": "small (512 px) for quick checks, normal (768 px, the default), full (as big as Lara draws it) to read small text. Bigger pictures cost more." } }), &[]),
        tool("find_commands", "Search Lara's 590+ other commands by what they do, in plain words. Returns the best matches with their parameters.", json!({ "query": { "type": "string" }, "limit": { "type": "integer", "description": "Default 8, at most 25." } }), &["query"]),
        tool("command_info", "The exact parameters of one command, with their types and what they do. Call it before run_command with a command you have not used.", json!({ "id": { "type": "string", "description": "For example captions.set-style." } }), &["id"]),
        tool("list_effects", "The effects, transitions or sound effects with their kinds, settings, ranges and defaults. Give words to narrow it.", json!({ "type": { "type": "string", "enum": ["picture", "transition", "sound"] }, "query": { "type": "string", "description": "For example: blur, glitch, film." } }), &["type"]),
        tool("run_command", "Run any Lara command by id (from find_commands / command_info). Answers with the timeline afterwards when it changed the project.", json!({ "id": { "type": "string" }, "params": { "type": "object" } }), &["id"]),
        tool("run_commands", "Run several commands in order as ONE undo step. Stops at the first that fails (the ones before it stay). Answers with the timeline afterwards.", json!({ "label": { "type": "string", "description": "Name in the undo list." }, "steps": { "type": "array", "items": { "type": "object", "properties": { "id": { "type": "string" }, "params": { "type": "object" } }, "required": ["id"] } } }), &["steps"]),
    ]);
    out
}

// ---------------------------------------------------------------------------------------------
// The timeline as compact text

fn n(v: &Value) -> String {
    match v.as_f64() {
        Some(x) => {
            let s = format!("{x:.3}");
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        }
        None => v.to_string(),
    }
}

/// The timeline, one line per clip: what an editor sees, in words a model reads quickly.
pub fn timeline_text(t: &Value) -> String {
    if t.is_null() {
        return "(This editor gives no timeline.)".into();
    }
    let mut o = String::new();
    let _ = writeln!(o, "Timeline {}x{} at {} fps, {} s long. Playhead {} s. Selected clips: {}.", t["width"], t["height"], n(&t["fps"]), n(&t["duration"]), n(&t["playhead"]), t["selection"]);
    let (mut v, mut a) = (0, 0);
    let tracks = t["tracks"].as_array().cloned().unwrap_or_default();
    let vcount = tracks.iter().filter(|x| x["kind"] == "video").count();
    for tr in &tracks {
        let label = if tr["kind"] == "video" {
            v += 1;
            format!("V{}", vcount - v + 1)
        } else {
            a += 1;
            format!("A{a}")
        };
        let flags: Vec<&str> = [("locked", "locked"), ("muted", "muted"), ("hidden", "hidden")].iter().filter(|(k, _)| tr[*k] == true).map(|(_, w)| *w).collect();
        let clips = tr["clips"].as_array().cloned().unwrap_or_default();
        let _ = writeln!(o, "{label} track id={} \"{}\" ({}{}) — {} clip{}:", tr["id"], tr["name"].as_str().unwrap_or(""), tr["role"].as_str().unwrap_or(""), if flags.is_empty() { String::new() } else { format!(", {}", flags.join(", ")) }, clips.len(), if clips.len() == 1 { "" } else { "s" });
        for c in &clips {
            let mut line = format!("  #{} \"{}\" {}–{}", c["id"], c["name"].as_str().unwrap_or(""), n(&c["start"]), n(&c["end"]));
            if !c["media"].is_null() {
                let _ = write!(line, " media={}", c["media"]);
            }
            if c["in"].as_f64().unwrap_or(0.0) > 0.0005 {
                let _ = write!(line, " from {}s", n(&c["in"]));
            }
            if (c["speed"].as_f64().unwrap_or(1.0) - 1.0).abs() > 1e-6 {
                let _ = write!(line, " speed {}", n(&c["speed"]));
            }
            if c["volume"].as_f64().map(|x| x.abs() > 1e-6).unwrap_or(false) {
                let _ = write!(line, " vol {}dB", n(&c["volume"]));
            }
            for (k, d) in [("x", 0.0), ("y", 0.0), ("scale", 1.0), ("opacity", 1.0)] {
                if c[k].as_f64().map(|x| (x - d).abs() > 1e-6).unwrap_or(false) {
                    let _ = write!(line, " {k} {}", n(&c[k]));
                }
            }
            if c["enabled"] == false {
                line.push_str(" OFF");
            }
            if let Some(t) = c["text"].as_str() {
                let _ = write!(line, " text \"{}\"", t.chars().take(60).collect::<String>().replace('\n', " / "));
            }
            if c["graphic"] == true {
                line.push_str(" graphic");
            }
            let fx: Vec<String> = c["effects"].as_array().into_iter().flatten().map(|e| format!("{}#{}{}", e["kind"].as_str().unwrap_or(""), e["id"], if e["enabled"] == false { " off" } else { "" })).collect();
            if !fx.is_empty() {
                let _ = write!(line, " fx[{}]", fx.join(", "));
            }
            if let Some(g) = c["grade"].as_object().filter(|g| !g.is_empty()) {
                let _ = write!(line, " grade[{}]", g.iter().map(|(k, v)| format!("{k} {}", n(v))).collect::<Vec<_>>().join(", "));
            }
            if c["transition"].is_object() {
                let _ = write!(line, " in-transition {} {}s", c["transition"]["kind"].as_str().unwrap_or(""), n(&c["transition"]["dur"]));
            }
            let keyed: Vec<&String> = c["keys"].as_object().map(|k| k.keys().collect()).unwrap_or_default();
            if !keyed.is_empty() {
                let _ = write!(line, " animated[{}]", keyed.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "));
            }
            o.push_str(&line);
            o.push('\n');
        }
    }
    let markers = t["markers"].as_array().cloned().unwrap_or_default();
    if !markers.is_empty() {
        let _ = writeln!(o, "Markers: {}", markers.iter().map(|m| format!("#{} {}s \"{}\"", m["id"], n(&m["at"]), m["name"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("; "));
    }
    o
}

// ---------------------------------------------------------------------------------------------
// Calls

/// What a tool call answers: MCP content blocks, and whether it failed.
pub struct Answer {
    pub content: Vec<Value>,
    pub error: bool,
}

impl Answer {
    fn text(t: impl Into<String>) -> Answer {
        Answer { content: vec![json!({ "type": "text", "text": t.into() })], error: false }
    }
    fn fail(t: impl Into<String>) -> Answer {
        Answer { content: vec![json!({ "type": "text", "text": t.into() })], error: true }
    }
}

fn after_edit(host: &mut dyn Host, result: &Value) -> Answer {
    let r = serde_json::to_string(result).unwrap_or_default();
    let r = if r.len() > 6000 { format!("{}… (cut)", r.chars().take(6000).collect::<String>()) } else { r };
    Answer::text(format!("Done. Result: {r}\n\n{}", timeline_text(&host.timeline())))
}

fn failed(id: &str, e: &str) -> Answer {
    let how = know::command_info(id);
    Answer::fail(format!("{id} failed: {e}\nIts parameters: {}", serde_json::to_string(&how["params"]).unwrap_or_default()))
}

/// Run one command as its own undo step, answering with the timeline when it changed the project.
fn run_one(host: &mut dyn Host, id: &str, params: &Value) -> Answer {
    let edits = lara_core::commands::find(id).map(|c| c.edits).unwrap_or(false);
    // Undo and redo are not undo steps themselves, but they change the timeline.
    let changes = edits || matches!(id, "edit.undo" | "edit.redo" | "edit.paste" | "edit.cut");
    if edits {
        host.begin(&format!("AI: {id}"));
    }
    let out = ai::run_asked(host, id, params);
    if edits {
        host.end();
    }
    match out {
        Ok(r) if changes => after_edit(host, &r),
        Ok(r) => Answer::text(serde_json::to_string_pretty(&r).unwrap_or_default()),
        Err(e) => failed(id, &e),
    }
}

fn import(host: &mut dyn Host, paths: &[Value]) -> Answer {
    if paths.is_empty() {
        return Answer::fail("Give the full paths of the files in paths.");
    }
    let mut lines = vec![];
    let mut bad = false;
    host.begin("AI: import files");
    for p in paths.iter().filter_map(Value::as_str) {
        let line = crate::ffmpeg::probe(p).and_then(|info| host.run("media.add", &info));
        match line {
            Ok(r) => lines.push(format!("{p} -> media id {}", r["media"])),
            Err(e) => {
                bad = true;
                lines.push(format!("{p}: {e}"));
            }
        }
    }
    host.end();
    Answer { content: vec![json!({ "type": "text", "text": lines.join("\n") })], error: bad && lines.iter().all(|l| !l.contains("media id")) }
}

/// The longest side of a frame Claude gets, by the size asked for. Pictures cost many tokens: about
/// width x height / 750, so a 768-wide frame costs about a third of a 1280-wide one.
fn frame_side(size: &str) -> Option<u32> {
    match size {
        "small" => Some(512),
        "full" => None,
        _ => Some(768),
    }
}

/// A JPEG made smaller (longest side `max`), or the same one when it already fits or FFmpeg cannot help.
fn shrink(jpeg: Vec<u8>, max: u32) -> Vec<u8> {
    use std::io::Write as _;
    let scale = format!("scale='if(gt(iw,ih),min({max},iw),-2)':'if(gt(iw,ih),-2,min({max},ih))'");
    let child = crate::ffmpeg::tool("ffmpeg")
        .args(["-v", "error", "-f", "jpeg_pipe", "-i", "-", "-frames:v", "1", "-vf", &scale, "-q:v", "4", "-f", "image2pipe", "-vcodec", "mjpeg", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return jpeg };
    let input = jpeg.clone();
    let mut stdin = child.stdin.take();
    let writer = std::thread::spawn(move || {
        if let Some(s) = stdin.as_mut() {
            let _ = s.write_all(&input);
        }
    });
    let out = child.wait_with_output();
    let _ = writer.join();
    match out {
        Ok(o) if o.status.success() && o.stdout.len() > 100 && o.stdout.len() < jpeg.len() => o.stdout,
        _ => jpeg,
    }
}

fn frames(host: &mut dyn Host, times: &[Value], size: &str) -> Answer {
    let times: Vec<Option<f64>> = if times.is_empty() { vec![None] } else { times.iter().take(6).map(Value::as_f64).collect() };
    let mut content = vec![];
    for t in times {
        match host.frame(t) {
            Ok(jpeg) => {
                let jpeg = match frame_side(size) {
                    Some(max) => shrink(jpeg, max),
                    None => jpeg,
                };
                content.push(json!({ "type": "text", "text": format!("Frame at {}:", t.map(|x| format!("{x} s")).unwrap_or_else(|| "the playhead".into())) }));
                content.push(json!({ "type": "image", "data": ai::base64(&jpeg), "mimeType": "image/jpeg" }));
            }
            Err(e) => content.push(json!({ "type": "text", "text": format!("No picture at {:?}: {e}", t) })),
        }
    }
    let error = !content.iter().any(|c| c["type"] == "image");
    Answer { content, error }
}

/// Carry out one tool call on the host.
pub fn call(host: &mut dyn Host, name: &str, args: &Value) -> Answer {
    let args = if args.is_object() { args.clone() } else { json!({}) };
    if let Some((_, id, _)) = TYPED.iter().find(|t| t.0 == name && !t.1.is_empty()) {
        return run_one(host, id, &args);
    }
    match name {
        "import_media" => import(host, args["paths"].as_array().map(Vec::as_slice).unwrap_or(&[])),
        "timeline_inspect" => {
            let t = host.timeline();
            if args["json"] == true {
                Answer::text(serde_json::to_string(&t).unwrap_or_default())
            } else {
                Answer::text(timeline_text(&t))
            }
        }
        "clip_inspect" => {
            let t = host.timeline();
            let id = args["clip"].as_u64();
            let clip = t["tracks"].as_array().into_iter().flatten().flat_map(|tr| tr["clips"].as_array().cloned().unwrap_or_default().into_iter().map(move |c| (tr["id"].clone(), c))).find(|(_, c)| c["id"].as_u64() == id);
            match clip {
                Some((track, mut c)) => {
                    c["track"] = track;
                    Answer::text(serde_json::to_string_pretty(&c).unwrap_or_default())
                }
                None => Answer::fail(format!("There is no clip with id {}. timeline_inspect lists them.", args["clip"])),
            }
        }
        "project_inspect" => Answer::text(host.state()),
        "render_frame" => frames(host, args["times"].as_array().map(Vec::as_slice).unwrap_or(&[]), args["size"].as_str().unwrap_or("normal")),
        "find_commands" => Answer::text(know::find_commands(args["query"].as_str().unwrap_or(""), args["limit"].as_u64().unwrap_or(8) as usize).to_string()),
        "command_info" => {
            let info = know::command_info(args["id"].as_str().unwrap_or(""));
            Answer { error: info.get("error").is_some(), ..Answer::text(info.to_string()) }
        }
        "list_effects" => Answer::text(know::list_effects(args["type"].as_str().unwrap_or("picture"), args["query"].as_str().unwrap_or("")).to_string()),
        "run_command" => {
            let id = args["id"].as_str().unwrap_or("");
            run_one(host, id, &ai::object(&args["params"]))
        }
        "run_commands" => {
            let steps = args["steps"].as_array().cloned().unwrap_or_default();
            if steps.is_empty() {
                return Answer::fail("Give the commands in steps, each {id, params}.");
            }
            host.begin(args["label"].as_str().unwrap_or("AI: several edits"));
            let mut done = vec![];
            let mut fail = None;
            for (i, s) in steps.iter().enumerate() {
                let id = s["id"].as_str().unwrap_or("");
                match ai::run_asked(host, id, &ai::object(&s["params"])) {
                    Ok(r) => done.push(json!({ "id": id, "result": r })),
                    Err(e) => {
                        fail = Some((i, id.to_string(), e));
                        break;
                    }
                }
            }
            host.end();
            let state = timeline_text(&host.timeline());
            let results = serde_json::to_string(&done).unwrap_or_default();
            match fail {
                None => Answer::text(format!("All {} steps done. Results: {results}\n\n{state}", done.len())),
                Some((i, id, e)) => {
                    let how = know::command_info(&id);
                    Answer::fail(format!("Step {} ({id}) failed: {e}. The {} step(s) before it stayed. Its parameters: {}\nResults so far: {results}\n\n{state}", i + 1, done.len(), serde_json::to_string(&how["params"]).unwrap_or_default()))
                }
            }
        }
        _ => Answer::fail(format!("There is no tool called {name}.")),
    }
}

// ---------------------------------------------------------------------------------------------
// JSON-RPC

/// Where the server's tool calls go: the project (`host`), and any further tools the editor offers (Lara's media
/// tools in the app).
pub trait Backend {
    fn host(&self) -> Result<Box<dyn Host>, String>;
    fn more_tools(&self) -> Vec<Value> {
        vec![]
    }
    fn more_call(&self, _name: &str, _args: &Value) -> Option<Answer> {
        None
    }
}

impl<F: Fn() -> Result<Box<dyn Host>, String>> Backend for F {
    fn host(&self) -> Result<Box<dyn Host>, String> {
        self()
    }
}

/// An MCP tool from one of Lara's agent tools.
pub fn tool_of(t: &crate::agent::ToolDef) -> Value {
    json!({ "name": t.name, "description": t.description, "inputSchema": t.params })
}

/// A tool's JSON answer as MCP content.
pub fn answer_of(out: Result<Value, String>) -> Answer {
    match out {
        Ok(mut v) => {
            // A tool's `show` list names pictures for the model to look at: they go as images, not as paths.
            let show: Vec<String> = v.as_object_mut().and_then(|o| o.remove("show")).and_then(|s| s.as_array().cloned()).unwrap_or_default().iter().filter_map(|p| p.as_str().map(str::to_string)).collect();
            let mut a = Answer::text(if v.is_string() { v.as_str().unwrap_or("").to_string() } else { serde_json::to_string_pretty(&v).unwrap_or_default() });
            for p in show {
                if let Ok(bytes) = std::fs::read(&p) {
                    let mime = if p.to_lowercase().ends_with(".png") { "image/png" } else { "image/jpeg" };
                    a.content.push(json!({ "type": "image", "data": ai::base64(&bytes), "mimeType": mime }));
                }
            }
            a
        }
        Err(e) => Answer::fail(e),
    }
}

/// Answer one JSON-RPC message (None for a notification). `host` is only made when a tool runs.
pub fn handle(msg: &Value, backend: &dyn Backend) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg["method"].as_str().unwrap_or("");
    let id = id?;
    let ok = |result: Value| Some(json!({ "jsonrpc": "2.0", "id": id.clone(), "result": result }));
    let err = |code: i64, message: String| Some(json!({ "jsonrpc": "2.0", "id": id.clone(), "error": { "code": code, "message": message } }));
    match method {
        "initialize" => {
            let asked = msg["params"]["protocolVersion"].as_str().unwrap_or(PROTOCOL);
            let version = if ["2024-11-05", "2025-03-26", "2025-06-18"].contains(&asked) { asked } else { PROTOCOL };
            ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "lara", "title": "Lara video editor", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => ok(json!({})),
        "tools/list" => {
            let mut list = tools();
            list.extend(backend.more_tools());
            ok(json!({ "tools": list }))
        }
        "tools/call" => {
            let name = msg["params"]["name"].as_str().unwrap_or("");
            let args = msg["params"]["arguments"].clone();
            if let Some(a) = backend.more_call(name, &args) {
                return ok(json!({ "content": a.content, "isError": a.error }));
            }
            match backend.host() {
                Ok(mut h) => {
                    let a = call(&mut *h, name, &args);
                    ok(json!({ "content": a.content, "isError": a.error }))
                }
                Err(e) => ok(json!({ "content": [{ "type": "text", "text": e }], "isError": true })),
            }
        }
        "resources/list" => ok(json!({ "resources": [] })),
        "prompts/list" => ok(json!({ "prompts": [] })),
        _ => err(-32601, format!("Lara's MCP server has no method {method}.")),
    }
}

/// Answer a message or a batch of them.
pub fn handle_any(msg: &Value, backend: &dyn Backend) -> Option<Value> {
    match msg.as_array() {
        Some(list) => {
            let out: Vec<Value> = list.iter().filter_map(|m| handle(m, backend)).collect();
            (!out.is_empty()).then(|| json!(out))
        }
        None => handle(msg, backend),
    }
}

/// MCP over stdin/stdout, one JSON message per line.
pub fn serve_stdio(backend: &dyn Backend) {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(m) => handle_any(&m, backend),
            Err(e) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": format!("Not JSON: {e}") } })),
        };
        if let Some(r) = reply {
            let _ = writeln!(stdout, "{r}");
            let _ = stdout.flush();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Streamable HTTP inside the app

/// Where the app's server listens and the token it wants: `<data>/mcp-server.json`, made on first use.
/// Each computer makes its own token the first time Lara runs there; nothing of it is in the program, so a copied
/// lara.exe carries no token. LARA_MCP_TOKEN (and LARA_MCP_PORT) set one from the environment instead of the file.
pub fn connection() -> (u16, String) {
    if let Some(t) = std::env::var("LARA_MCP_TOKEN").ok().map(|t| t.trim().to_string()).filter(|t| t.len() >= 32) {
        let port = std::env::var("LARA_MCP_PORT").ok().and_then(|p| p.trim().parse().ok()).unwrap_or(DEFAULT_PORT);
        return (port, t);
    }
    let file = crate::settings::data_dir().join("mcp-server.json");
    if let Some(v) = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        if let (Some(p), Some(t)) = (v["port"].as_u64(), v["token"].as_str().filter(|t| t.len() >= 32)) {
            return (p as u16, t.to_string());
        }
    }
    let token = new_token();
    let _ = std::fs::create_dir_all(file.parent().unwrap_or(std::path::Path::new(".")));
    let _ = std::fs::write(&file, serde_json::to_string_pretty(&json!({ "port": DEFAULT_PORT, "token": token })).unwrap_or_default());
    (DEFAULT_PORT, token)
}

fn new_token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for i in 0..4u64 {
        // Each RandomState is seeded from the system's random source.
        let mut h = RandomState::new().build_hasher();
        h.write_u64(i);
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        let _ = write!(out, "{:016x}", h.finish());
    }
    out
}

/// The command a person types to connect Claude Code to the running app.
pub fn claude_code_command() -> String {
    let (port, token) = connection();
    format!("claude mcp add --transport http lara http://127.0.0.1:{port}/mcp --header \"Authorization: Bearer {token}\"")
}

/// The setup any MCP app takes (Antigravity, Claude Desktop, Cursor, Windsurf, VS Code...): `lara-cli mcp` over
/// stdio, which needs no token in the app's file (it reads this computer's token itself) and talks to the open Lara.
pub fn client_config() -> String {
    let cli = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join(if cfg!(windows) { "lara-cli.exe" } else { "lara-cli" }))).unwrap_or_else(|| "lara-cli".into());
    serde_json::to_string_pretty(&json!({ "mcpServers": { "lara": { "command": cli.display().to_string(), "args": ["mcp"] } } })).unwrap_or_default()
}

/// The HTTP address and header, for MCP apps that connect to a URL.
pub fn client_http() -> Value {
    let (port, token) = connection();
    json!({ "url": format!("http://127.0.0.1:{port}/mcp"), "header": format!("Authorization: Bearer {token}") })
}

/// Serve MCP over HTTP on 127.0.0.1 in background threads. `make_host` gives the open project for each call.
pub fn serve_http(backend: std::sync::Arc<dyn Backend + Send + Sync>) -> Result<u16, String> {
    let (port, token) = connection();
    let listener = std::net::TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("Lara could not open its MCP port {port} ({e})."))?;
    serve_on(listener, token, backend);
    Ok(port)
}

fn serve_on(listener: std::net::TcpListener, token: String, backend: std::sync::Arc<dyn Backend + Send + Sync>) {
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let token = token.clone();
            let make = backend.clone();
            std::thread::spawn(move || {
                let _ = serve_connection(stream, &token, &*make);
            });
        }
    });
}

fn respond(s: &mut std::net::TcpStream, status: &str, extra: &str, body: &str) -> std::io::Result<()> {
    write!(s, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra}Connection: keep-alive\r\n\r\n{body}", body.len())?;
    s.flush()
}

fn serve_connection(stream: std::net::TcpStream, token: &str, make: &(dyn Backend + Send + Sync)) -> std::io::Result<()> {
    let mut out = stream.try_clone()?;
    let mut r = BufReader::new(stream);
    loop {
        let mut first = String::new();
        if r.read_line(&mut first)? == 0 {
            return Ok(());
        }
        let mut parts = first.split_whitespace();
        let (method, path) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
        let mut length = 0usize;
        let mut auth = String::new();
        let mut close = false;
        loop {
            let mut h = String::new();
            if r.read_line(&mut h)? == 0 {
                return Ok(());
            }
            let h = h.trim_end();
            if h.is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                match k.trim().to_ascii_lowercase().as_str() {
                    "content-length" => length = v.trim().parse().unwrap_or(0),
                    "authorization" => auth = v.trim().to_string(),
                    "connection" => close = v.trim().eq_ignore_ascii_case("close"),
                    _ => {}
                }
            }
        }
        let mut body = vec![0u8; length.min(64 << 20)];
        r.read_exact(&mut body)?;
        if !path.split('?').next().unwrap_or("").eq("/mcp") {
            respond(&mut out, "404 Not Found", "", "{\"error\":\"Lara's MCP server is at /mcp\"}")?;
            if close { return Ok(()); }
            continue;
        }
        if auth.strip_prefix("Bearer ").map(str::trim) != Some(token) {
            respond(&mut out, "401 Unauthorized", "", "{\"error\":\"Wrong or missing token (see mcp-server.json in Lara's data folder)\"}")?;
            if close { return Ok(()); }
            continue;
        }
        match method.as_str() {
            "POST" => {
                let msg: Value = match serde_json::from_slice(&body) {
                    Ok(m) => m,
                    Err(e) => {
                        respond(&mut out, "400 Bad Request", "", &json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": format!("Not JSON: {e}") } }).to_string())?;
                        if close { return Ok(()); }
                        continue;
                    }
                };
                let initializing = msg["method"] == "initialize";
                match handle_any(&msg, make) {
                    Some(reply) => respond(&mut out, "200 OK", if initializing { "Mcp-Session-Id: lara\r\n" } else { "" }, &reply.to_string())?,
                    None => respond(&mut out, "202 Accepted", "", "")?,
                }
            }
            "DELETE" => respond(&mut out, "200 OK", "", "")?,
            _ => respond(&mut out, "405 Method Not Allowed", "Allow: POST\r\n", "")?,
        }
        if close {
            return Ok(());
        }
    }
}

/// Send one message to the running app's server and return its answer (None for a notification).
pub fn forward(msg: &Value) -> Result<Option<Value>, String> {
    let (port, token) = connection();
    post(port, &token, msg)
}

fn post(port: u16, token: &str, msg: &Value) -> Result<Option<Value>, String> {
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).map_err(|_| "Lara is not running (or its MCP server is off). Open Lara first.".to_string())?;
    let body = msg.to_string();
    write!(s, "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).map_err(|e| e.to_string())?;
    let mut text = String::new();
    s.read_to_string(&mut text).map_err(|e| e.to_string())?;
    let (head, rest) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    if !head.starts_with("HTTP/1.1 2") {
        return Err(format!("Lara's MCP server said: {}", head.lines().next().unwrap_or("")));
    }
    if rest.trim().is_empty() {
        return Ok(None);
    }
    serde_json::from_str(rest).map(Some).map_err(|e| e.to_string())
}

/// stdio <-> the running app, for MCP clients that only start local programs.
pub fn bridge_stdio() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        let reply = match forward(&msg) {
            Ok(r) => r,
            Err(e) => msg.get("id").map(|id| json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32000, "message": e } })),
        };
        if let Some(r) = reply {
            let _ = writeln!(stdout, "{r}");
            let _ = stdout.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames for Claude come at the size asked: a 960-wide picture becomes 768 (normal) or 512 (small) wide,
    /// which costs fewer tokens; full keeps it as drawn.
    #[test]
    fn frames_are_made_smaller_for_claude() {
        let big = crate::ffmpeg::tool("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", "testsrc=s=960x540", "-frames:v", "1", "-f", "mjpeg", "-"]).output().unwrap().stdout;
        let width = |jpeg: &[u8]| {
            let mut c = crate::ffmpeg::tool("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width", "-of", "csv=p=0", "-i", "-"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
            use std::io::Write as _;
            c.stdin.take().unwrap().write_all(jpeg).unwrap();
            String::from_utf8_lossy(&c.wait_with_output().unwrap().stdout).trim().parse::<u32>().unwrap()
        };
        assert_eq!(width(&shrink(big.clone(), frame_side("normal").unwrap())), 768);
        assert_eq!(width(&shrink(big.clone(), frame_side("small").unwrap())), 512);
        assert_eq!(frame_side("full"), None);
    }
    use lara_core::Session;
    use std::sync::{Arc, Mutex};

    /// A project in memory behind the server, shared between calls as the app's open project is.
    struct Shared(Arc<Mutex<Session>>);
    impl Host for Shared {
        fn state(&mut self) -> String {
            know::project_state(&self.0.lock().unwrap())
        }
        fn timeline(&mut self) -> Value {
            crate::timeline::timeline_of(&self.0.lock().unwrap())
        }
        fn run(&mut self, id: &str, params: &Value) -> Result<Value, String> {
            self.0.lock().unwrap().run(id, params).map_err(|e| e.0)
        }
        fn begin(&mut self, label: &str) {
            self.0.lock().unwrap().begin_group(label);
        }
        fn end(&mut self) {
            self.0.lock().unwrap().end_group();
        }
        fn frame(&mut self, _: Option<f64>) -> Result<Vec<u8>, String> {
            Ok(vec![0xFF, 0xD8, 0xFF])
        }
    }

    fn rpc(s: &Arc<Mutex<Session>>, method: &str, params: Value) -> Value {
        let s = s.clone();
        let make = move || Ok(Box::new(Shared(s.clone())) as Box<dyn Host>);
        handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }), &make).unwrap()
    }
    fn text(r: &Value) -> String {
        r["result"]["content"].as_array().unwrap().iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n")
    }

    /// Claude's side of a short edit: list the tools, add a clip, split it with the typed tool, see the new ids in
    /// the answer, make a mistake and read a clear error, undo, and look at a frame.
    #[test]
    fn a_client_edits_through_typed_tools_and_sees_the_timeline_after_each_edit() {
        let mut s = Session::new("T");
        let media = s.run("media.add", &json!({"path": "a.mp4", "kind": "video", "name": "a.mp4", "duration": 10.0, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": true})).unwrap()["media"].as_u64().unwrap();
        let s = Arc::new(Mutex::new(s));
        let init = rpc(&s, "initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } }));
        assert_eq!(init["result"]["serverInfo"]["name"], "lara");
        assert!(init["result"]["instructions"].as_str().unwrap().contains("render_frame"));
        assert!(rpc(&s, "tools/list", json!({}))["result"]["tools"].as_array().unwrap().len() > 40);

        let add = rpc(&s, "tools/call", json!({ "name": "add_clip", "arguments": { "media": media } }));
        assert_eq!(add["result"]["isError"], false, "{add}");
        let t = text(&add);
        assert!(t.contains("Timeline 1920x1080") && t.contains("\"a.mp4\" 0–10"), "{t}");

        let split = rpc(&s, "tools/call", json!({ "name": "split_clips", "arguments": { "at": 4 } }));
        let t = text(&split);
        assert!(t.contains("0–4") && t.contains("4–10"), "the answer shows both pieces: {t}");

        let bad = rpc(&s, "tools/call", json!({ "name": "trim_clip", "arguments": { "edge": "middle" } }));
        assert_eq!(bad["result"]["isError"], true);
        assert!(text(&bad).contains("trim") && text(&bad).contains("edge"), "{}", text(&bad));

        let unknown = rpc(&s, "tools/call", json!({ "name": "run_command", "arguments": { "id": "clip.split", "params": { "when": 2 } } }));
        assert!(text(&unknown).contains("no setting called \"when\""), "{}", text(&unknown));

        let undo = rpc(&s, "tools/call", json!({ "name": "undo", "arguments": {} }));
        assert!(text(&undo).contains("\"a.mp4\" 0–10"), "one undo takes back the whole split: {}", text(&undo));

        let frame = rpc(&s, "tools/call", json!({ "name": "render_frame", "arguments": { "times": [1, 2] } }));
        let images: Vec<&Value> = frame["result"]["content"].as_array().unwrap().iter().filter(|c| c["type"] == "image").collect();
        assert_eq!(images.len(), 2);
        assert_eq!(images[0]["mimeType"], "image/jpeg");

        let batch = rpc(&s, "tools/call", json!({ "name": "run_commands", "arguments": { "label": "two cuts", "steps": [{ "id": "clip.split", "params": { "at": 3 } }, { "id": "clip.split", "params": { "at": 6 } }] } }));
        assert!(text(&batch).contains("All 2 steps done") && text(&batch).contains("3–6"), "{}", text(&batch));
        let note = handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), &|| Err::<Box<dyn Host>, String>("unused".to_string()));
        assert!(note.is_none());
    }

    /// Lara's own media work (stock, AI pictures and video, the storyboard, motion graphics) is offered too, in
    /// full and with nothing held back, and never the harness's own tools (files, shell, skills, helpers).
    #[test]
    fn the_media_tools_come_from_the_media_plugins_only() {
        let _g = crate::settings::TEST_DIRS.lock().unwrap_or_else(|e| e.into_inner());
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("LARA_NO_ADDONS", "1");
        }
        let h = Arc::new(crate::agent::Harness::standard(None));
        let names: Vec<String> = crate::agent::media_tools(&h).iter().map(|t| t.name.clone()).collect();
        for want in ["find_music", "find_broll", "generate_image", "generate_video", "ai_storyboard", "list_styles"] {
            assert!(names.iter().any(|n| n == want), "{want} missing from {names:?}");
        }
        // Motion graphics are offered only where Python can draw them.
        assert_eq!(names.iter().any(|n| n == "motion_create"), crate::motion::python().is_some(), "{names:?}");
        for never in ["write_file", "shell", "skill", "delegate", "todo_write", "run_command"] {
            assert!(!names.iter().any(|n| n == never), "{never} must not be offered");
        }
        assert!(crate::agent::media_tools(&h).iter().all(|t| !t.deferred && t.params["type"] == "object"));
    }

    /// The app's way in: HTTP on 127.0.0.1 with the token; a wrong token is refused, a notification gets 202,
    /// and a client that asks to close gets its answer and the end of the connection (the stdio bridge waits for it).
    #[test]
    fn the_http_server_wants_the_token_and_answers_each_call() {
        let s = Arc::new(Mutex::new(Session::new("T")));
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = s.clone();
        serve_on(listener, "secret".into(), Arc::new(move || Ok(Box::new(Shared(shared.clone())) as Box<dyn Host>)));
        assert!(post(port, "wrong", &json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" })).unwrap_err().contains("401"));
        let r = post(port, "secret", &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })).unwrap().unwrap();
        assert_eq!(r["result"]["serverInfo"]["name"], "lara");
        assert!(post(port, "secret", &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).unwrap().is_none());
        let r = post(port, "secret", &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "add_marker", "arguments": { "at": 2, "name": "here" } } })).unwrap().unwrap();
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("\"here\""), "{r}");
        assert_eq!(s.lock().unwrap().project.seq.markers.len(), 1);
    }

    #[test]
    fn every_typed_tool_names_a_real_command_and_has_a_schema() {
        let list = tools();
        let names: Vec<&str> = list.iter().filter_map(|t| t["name"].as_str()).collect();
        for (n, id, _) in TYPED.iter().filter(|t| !t.1.is_empty()) {
            assert!(lara_core::commands::find(id).is_some(), "{id}");
            assert!(names.contains(n), "{n}");
        }
        let split = list.iter().find(|t| t["name"] == "split_clips").unwrap();
        assert_eq!(split["inputSchema"]["properties"]["at"]["type"], "number");
        assert_eq!(split["inputSchema"]["properties"]["clips"]["type"], "array");
        let trim = list.iter().find(|t| t["name"] == "trim_clip").unwrap();
        assert_eq!(trim["inputSchema"]["properties"]["edge"]["enum"], json!(["start", "end"]));
        assert_eq!(trim["inputSchema"]["required"], json!(["edge"]));
        let grade = list.iter().find(|t| t["name"] == "grade").unwrap();
        assert!(grade["inputSchema"]["properties"]["key"]["enum"].as_array().unwrap().iter().any(|k| k == "temperature"));
        let dupes = names.iter().filter(|n| names.iter().filter(|m| m == n).count() > 1).count();
        assert_eq!(dupes, 0);
        assert!(serde_json::to_string(&list).unwrap().len() < 60_000, "the tool list stays a sensible size");
    }
}
