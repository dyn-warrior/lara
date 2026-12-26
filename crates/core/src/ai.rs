//! What the AI helper is told about Lara: who it is, every command and effect there is, the tools it can call,
//! and a short account of the project as it stands. This is plain text and data; talking to the model and
//! running what it asks for happens outside the engine (see the media crate).

use crate::commands::{self, Command};
use crate::effects;
use crate::model::{MediaKind, TrackKind};
use crate::time::to_secs;
use crate::Session;
use serde_json::{json, Value};
use std::fmt::Write;

/// Marks where the live account of the project starts in a person's message, so older ones can be trimmed.
pub const STATE_MARK: &str = "\n\n[Editor right now]\n";

/// The lines of the catalogue: every command, grouped, in the form `id (Title)`.
fn command_catalogue() -> String {
    let mut groups: Vec<(&str, Vec<&Command>)> = vec![];
    for c in commands::all() {
        match groups.iter_mut().find(|g| g.0 == c.group) {
            Some(g) => g.1.push(c),
            None => groups.push((c.group, vec![c])),
        }
    }
    let mut out = String::new();
    for (g, list) in groups {
        let _ = writeln!(out, "## {g}");
        let line: Vec<String> = list.iter().map(|c| format!("{} ({})", c.id, c.title)).collect();
        let _ = writeln!(out, "{}", line.join("; "));
    }
    out
}

/// A compact map of what exists, for the lookup prompt: each command area with how many commands it has and a
/// few of their names, and each effect group with how many effects it has. Ids and settings come from the tools.
pub fn catalogue_index() -> String {
    let mut groups: Vec<(&str, Vec<&Command>)> = vec![];
    for c in commands::all() {
        match groups.iter_mut().find(|g| g.0 == c.group) {
            Some(g) => g.1.push(c),
            None => groups.push((c.group, vec![c])),
        }
    }
    let mut out = String::from("Command areas (area: how many, some of them):\n");
    for (g, list) in groups {
        let some: Vec<&str> = list.iter().take(4).map(|c| c.title).collect();
        let _ = writeln!(out, "- {g}: {} ({}...)", list.len(), some.join(", "));
    }
    out.push_str("Effect groups (list_effects shows the kinds and settings):\n");
    for (title, list) in [("Picture", effects::catalog()), ("Transitions", effects::transition_catalog()), ("Sound", effects::audio_catalog())] {
        let mut gs: Vec<(String, usize)> = vec![];
        for e in list.as_array().into_iter().flatten() {
            let g = e["group"].as_str().unwrap_or("").to_string();
            match gs.iter_mut().find(|x| x.0 == g) {
                Some(x) => x.1 += 1,
                None => gs.push((g, 1)),
            }
        }
        let _ = writeln!(out, "- {title}: {}", gs.iter().map(|(g, n)| format!("{g} {n}")).collect::<Vec<_>>().join(", "));
    }
    out
}

fn effect_lines(title: &str, list: &Value) -> String {
    let mut groups: Vec<(String, Vec<String>)> = vec![];
    for e in list.as_array().into_iter().flatten() {
        let (g, k, t) = (e["group"].as_str().unwrap_or(""), e["kind"].as_str().unwrap_or(""), e["title"].as_str().unwrap_or(""));
        let item = format!("{k} ({t})");
        match groups.iter_mut().find(|x| x.0 == g) {
            Some(x) => x.1.push(item),
            None => groups.push((g.to_string(), vec![item])),
        }
    }
    let mut out = format!("## {title}\n");
    for (g, items) in groups {
        let _ = writeln!(out, "{g}: {}", items.join("; "));
    }
    out
}

/// Everything the model is told before the person says anything. It does not change while Lara runs, so the
/// service can keep it ready between messages.
pub fn system_prompt() -> String {
    let n = commands::all().count();
    let mut s = String::new();
    s.push_str(
        "You are Lara, the assistant built into the Lara video editor. You edit the person's video for them by running Lara's commands, and you answer questions about video editing and about Lara.\n\n\
## How to work\n\
- Every action in Lara is a command with an id such as clip.split. The full list is below. You have tools to look one up (command_info), search the list (find_commands), run one (run_command) or several as one step (run_commands), read the effect lists (list_effects), see the project (project_state) and look at the picture (look).\n\
- Each message from the person ends with the state of the editor at that moment. Ids are plain numbers (the number after id=): pass 7, never \"clip 7\". Never invent an id. If you need fresh numbers after changing things, call project_state.\n\
- Before you run a command you have not used yet, call command_info so you know its exact parameters. Do not guess parameter names.\n\
- Act, do not ask, when the request is clear. Ask one short question only when it truly cannot be done without an answer (which of two clips, for example).\n\
- Several edits for one request go in one run_commands call, so the person can undo them with a single Ctrl+Z. After the edits, check the result (project_state, or look at a frame) when the request was about how something looks.\n\
- If a command fails, read the error, fix the parameters and try again. Do not repeat the same failing call. If it cannot be done, say so plainly and say what can be done instead.\n\
- Never claim you did something that a tool result does not show. Report what actually happened, in a sentence or two, in plain words. No jargon the person did not use.\n\
- You cannot close or replace the open project, clear the undo list or overwrite a file that already exists. If the person asks for one of these, tell them to do it from the File menu.\n\
- You cannot see images yourself. The look tool renders the timeline at a moment and a separate vision model describes it; ask it a specific question (is the text readable, what colour is the shirt, is anything cut off). Use it to judge colour, framing and text placement and to confirm a visual change. You cannot hear sound either; use the sound commands that analyse levels, and say when you are relying on numbers.\n\n\
## Editing know-how\n\
- Splitting, adding, nesting and pasting make new clips with new ids. Read the ids from the command's result or call project_state before you act on the pieces. Never reuse an id from before a split.\n\
- A video clip and its sound are linked clips: most edits apply to both. The text and overlay track is the top track; the main video track is the lowest video track.\n\
- Picture transitions go on video clips only; sound transitions are marked \"audio\": true in list_effects. A transition belongs to the clip it leads into.\n\
- clip.split needs a time that is inside a clip, not on an existing cut. To cut at several times, call it once per time (in one run_commands).\n\
- Colour: grade.set changes one grading setting at a time (key such as temperature, tint, exposure, contrast, highlights, shadows, saturation, fade; roughly -100 to 100, saturation around 100). Warmer means a higher temperature, cooler a lower one. Ready-made looks are found with find_commands (\"look\"). Do not use hue rotation for warm or cool.\n\
- To change many clips at once, pass the list in clips. To change just what is selected, leave clips out.\n\
- If the person says \"this clip\" or \"the selected clip\" they mean the selection shown in the editor state; if nothing is selected, use the clip under the playhead.\n\n\
## Parameters\n\
Times are decimal seconds (on the timeline unless the parameter says otherwise); Lara moves them to the nearest frame. Types: seconds; number; text; bool; clip = one clip id; clips = a list of clip ids (leave out to use the selected clips); track = a track id; media = a library file id; marker = a marker id; choice:a|b = one of those words. Parameters whose help says \"Filled in by Lara\" are supplied automatically: never set them. Colours are hex like #FFAA00. Volume is in decibels, 0 = as recorded. Position x,y are fractions of the frame from the centre (0 is the middle, 0.5 the edge); scale 1 fills the frame.\n\
Effects and transitions are added with effect.add / transition.add using the kind names listed below, then adjusted with effect.set. Audio effects are added with the sound commands (find them with find_commands). Use list_effects to see an effect's settings and their ranges.\n\n",
    );
    let _ = writeln!(s, "# Every command ({n})\nFormat: id (what it is called). Use command_info for the parameters.\n");
    s.push_str(&command_catalogue());
    s.push_str("\n# Effects and transitions\n");
    s.push_str(&effect_lines("Picture effects (effect.add kind)", &effects::catalog()));
    s.push('\n');
    s.push_str(&effect_lines("Transitions (transition.add kind)", &effects::transition_catalog()));
    s.push('\n');
    s.push_str(&effect_lines("Sound effects", &effects::audio_catalog()));
    s
}

/// The tools the model may call, in the OpenAI function-calling format.
pub fn tool_specs() -> Value {
    let f = |name: &str, desc: &str, props: Value, required: &[&str]| {
        json!({ "type": "function", "function": { "name": name, "description": desc, "parameters": { "type": "object", "properties": props, "required": required } } })
    };
    json!([
        f("find_commands", "Search Lara's commands by what they do, in plain words. Returns the best matches with their parameters.", json!({
            "query": { "type": "string", "description": "What you want to do, for example 'make the music quieter'." },
            "limit": { "type": "integer", "description": "How many to return. Default 8." }
        }), &["query"]),
        f("command_info", "The exact parameters of one command, with their types and what they do. Call this before using a command for the first time.", json!({
            "id": { "type": "string", "description": "The command id, for example clip.split." }
        }), &["id"]),
        f("list_effects", "The effects or transitions Lara has, with each one's settings, ranges and defaults.", json!({
            "type": { "type": "string", "enum": ["picture", "transition", "sound"], "description": "Which list." },
            "query": { "type": "string", "description": "Optional words to narrow it, for example 'blur'." }
        }), &["type"]),
        f("project_state", "The project as it stands now: sequence settings, library files, tracks with every clip, markers, selection and the playhead.", json!({}), &[]),
        f("run_command", "Run one Lara command.", json!({
            "id": { "type": "string", "description": "The command id." },
            "params": { "type": "object", "description": "The parameters, by name. Leave out what is optional." }
        }), &["id"]),
        f("run_commands", "Run several commands in order as ONE undoable step. Stops at the first one that fails (the ones before it still apply). Prefer this for any edit that needs more than one command.", json!({
            "label": { "type": "string", "description": "A short name for the step, shown in the undo list." },
            "steps": { "type": "array", "description": "The commands to run, in order.", "items": { "type": "object", "properties": {
                "id": { "type": "string" }, "params": { "type": "object" }
            }, "required": ["id"] } }
        }), &["steps"]),
        f("look", "Render the timeline at a moment and have a vision model describe it, optionally answering your question about it.", json!({
            "time": { "type": "number", "description": "Seconds on the timeline. Default the playhead." },
            "question": { "type": "string", "description": "What you want to know, for example 'Is the title fully visible and readable?'. Default: describe the picture." }
        }), &[]),
    ])
}

fn words(text: &str) -> Vec<String> {
    const STOP: &[&str] = &["a", "an", "the", "to", "of", "and", "or", "in", "on", "at", "it", "is", "my", "me", "i", "this", "that", "for", "with", "make", "please", "can", "you", "want", "do", "how", "some", "all"];
    // Synonyms people use for what a command is called.
    let more = |w: &str| -> &'static [&'static str] {
        match w {
            "quiet" | "quieter" | "softer" | "lower" | "louder" | "loud" | "volume" => &["volume", "level", "gain", "loudness"],
            "cut" | "slice" | "chop" => &["split", "trim"],
            "remove" | "erase" | "get rid" => &["delete"],
            "faster" | "slower" | "slow" | "fast" => &["speed"],
            "title" | "words" | "caption" | "subtitle" | "subtitles" => &["text", "title", "caption"],
            "color" => &["colour"],
            "colors" => &["colour"],
            "fade" | "dissolve" => &["fade", "transition"],
            "zoom" | "bigger" | "smaller" | "resize" => &["scale", "zoom"],
            "music" | "song" | "audio" | "sound" => &["sound", "audio"],
            "export" | "render" | "save" => &["export", "render"],
            "blur" | "blurry" => &["blur"],
            _ => &[],
        }
    };
    let mut out: Vec<String> = vec![];
    for w in text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        if STOP.contains(&w) {
            continue;
        }
        out.push(w.to_string());
        out.extend(more(w).iter().map(|x| x.to_string()));
    }
    out
}

fn command_json(c: &Command) -> Value {
    json!({
        "id": c.id, "title": c.title, "group": c.group, "what": c.help, "undoable": c.edits,
        "params": c.params.iter().filter(|p| !p.help.starts_with("Filled in by Lara")).map(|p| {
            let mut v = json!({ "name": p.name, "type": p.kind, "required": p.required, "help": p.help });
            if p.kind.starts_with("choice:") { v["type"] = json!("choice"); v["options"] = json!(p.kind[7..].split('|').collect::<Vec<_>>()); }
            v
        }).collect::<Vec<_>>(),
    })
}

/// The best matches for some words, most likely first.
pub fn find_commands(query: &str, limit: usize) -> Value {
    let ws = words(query);
    let mut scored: Vec<(i32, &Command)> = commands::all()
        .filter_map(|c| {
            let (id, title, help, group) = (c.id.to_lowercase(), c.title.to_lowercase(), c.help.to_lowercase(), c.group.to_lowercase());
            let mut s = 0;
            for w in &ws {
                if title.split(|ch: char| !ch.is_alphanumeric()).any(|t| t == w) { s += 5 } else if title.contains(w.as_str()) { s += 3 }
                if id.contains(w.as_str()) { s += 3 }
                if group == *w { s += 2 }
                if help.contains(w.as_str()) { s += 1 }
            }
            (s > 0).then_some((s, c))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    json!({ "matches": scored.iter().take(limit.clamp(1, 25)).map(|(_, c)| command_json(c)).collect::<Vec<_>>() })
}

/// One command's full description, or a list of near misses when there is no such id.
pub fn command_info(id: &str) -> Value {
    match commands::find(id) {
        Some(c) => command_json(c),
        None => {
            let guess = find_commands(&id.replace(['.', '_'], " "), 5);
            json!({ "error": format!("There is no command called \"{id}\"."), "did_you_mean": guess["matches"].as_array().map(|a| a.iter().map(|m| m["id"].clone()).collect::<Vec<_>>()).unwrap_or_default() })
        }
    }
}

/// The effects, transitions or sound effects, with their settings.
pub fn list_effects(kind: &str, query: &str) -> Value {
    let all = match kind {
        "transition" => effects::transition_catalog(),
        "sound" => effects::audio_catalog(),
        _ => effects::catalog(),
    };
    let ws = words(query);
    // Best matches first: a word in the kind or title counts more than one in the group or the help.
    let mut scored: Vec<(usize, &Value)> = all
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            if ws.is_empty() {
                return Some((0, e));
            }
            let name = format!("{} {}", e["kind"].as_str().unwrap_or("").replace('_', " "), e["title"].as_str().unwrap_or("")).to_lowercase();
            let rest = format!("{} {}", e["group"].as_str().unwrap_or(""), e["help"].as_str().unwrap_or("")).to_lowercase();
            let s: usize = ws.iter().map(|w| if name.contains(w.as_str()) { 3 } else if rest.contains(w.as_str()) { 1 } else { 0 }).sum();
            (s > 0).then_some((s, e))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    let list: Vec<Value> = scored
        .into_iter()
        .map(|(_, e)| e)
        .take(if ws.is_empty() { 400 } else { 25 })
        .map(|e| {
            // With no words, the whole list by name only (the settings would be thousands of tokens).
            if ws.is_empty() {
                return json!(format!("{} ({}, {})", e["kind"].as_str().unwrap_or(""), e["title"].as_str().unwrap_or(""), e["group"].as_str().unwrap_or("")));
            }
            json!({
                "kind": e["kind"], "title": e["title"], "group": e["group"], "what": e["help"], "audio": e["audio"],
                "settings": e["params"].as_array().map(|a| a.iter().map(|p| json!({ "name": p["name"], "title": p["title"], "min": p["min"], "max": p["max"], "default": p["default"] })).collect::<Vec<_>>()).unwrap_or_default(),
            })
        })
        .collect();
    json!({ "count": list.len(), "effects": list })
}

fn t(x: crate::time::Tick) -> String {
    let v = to_secs(x);
    let s = format!("{:.3}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A short account of the project for the model: small enough to send with every message.
pub fn project_state(s: &Session) -> String {
    let p = &s.project;
    let seq = &p.seq;
    let mut o = String::new();
    let fps = seq.fps.num as f64 / seq.fps.den.max(1) as f64;
    let _ = writeln!(o, "Project \"{}\"{}. Sequence \"{}\": {}x{} at {:.3} fps, {} Hz, lasts {}s. Playhead {}s.", p.name, if s.dirty { " (unsaved changes)" } else { "" }, if seq.name.is_empty() { "Main" } else { &seq.name }, seq.width, seq.height, fps, seq.sample_rate, t(seq.duration()), t(s.playhead));
    if !s.selection.is_empty() {
        let _ = writeln!(o, "Selected clip ids: {:?}", s.selection);
    }
    if let (Some(a), Some(b)) = (seq.mark_in, seq.mark_out) {
        let _ = writeln!(o, "In/out marks: {}s to {}s.", t(a), t(b));
    }
    let lib: Vec<_> = p.media.iter().filter(|m| m.seq.is_none()).collect();
    if lib.is_empty() {
        let _ = writeln!(o, "Library: empty.");
    } else {
        let _ = writeln!(o, "Library ({} files):", lib.len());
        for m in lib.iter().take(60) {
            let kind = match m.kind { MediaKind::Video => "video", MediaKind::Audio => "sound", MediaKind::Image => "picture" };
            let size = if m.has_video { format!(" {}x{}", m.width, m.height) } else { String::new() };
            let _ = writeln!(o, "  media id={} \"{}\" {kind} {}s{size}{}{}{}", m.id, m.name, t(m.duration), if m.has_audio { " +sound" } else { "" }, if m.transcript.is_some() { " +transcript" } else { "" }, if m.offline { " OFFLINE" } else { "" });
            // The full path, so tools that open files (listening, footage notes) get the real one, not a guess.
            if !m.path.is_empty() && !m.path.ends_with(&*m.name) || m.path.len() > m.name.len() {
                let _ = writeln!(o, "    file: {}", m.path);
            }
        }
        if lib.len() > 60 {
            let _ = writeln!(o, "  … and {} more (use command_info / library commands to find them)", lib.len() - 60);
        }
    }
    let _ = writeln!(o, "Tracks, top to bottom:");
    let mut shown = 0;
    for (i, tr) in seq.tracks.iter().enumerate() {
        let kind = if tr.kind == TrackKind::Video { "video" } else { "sound" };
        let mut flags = String::new();
        for (on, w) in [(tr.locked, " locked"), (tr.muted, " muted"), (tr.solo, " solo"), (tr.hidden, " hidden")] {
            if on { flags.push_str(w) }
        }
        let _ = writeln!(o, "  track id={} \"{}\" ({kind}, number {}){flags}{}", tr.id, tr.name, i + 1, if tr.clips.is_empty() { ": empty" } else { ":" });
        for c in &tr.clips {
            if shown >= 150 {
                break;
            }
            shown += 1;
            let mut line = format!("    clip id={} \"{}\" {}s–{}s", c.id, c.name, t(c.start), t(c.start + c.dur));
            if let Some(m) = c.media { let _ = write!(line, " media id={m}"); }
            if c.src_in != 0 { let _ = write!(line, " from {}s", t(c.src_in)); }
            if (c.speed - 1.0).abs() > 1e-9 { let _ = write!(line, " speed {}", c.speed); }
            if let Some(x) = &c.text { let _ = write!(line, " text \"{}\"", x.content.chars().take(40).collect::<String>()); }
            if !c.enabled { line.push_str(" DISABLED"); }
            if c.volume != 0.0 { let _ = write!(line, " vol {:+}dB", c.volume); }
            if c.opacity < 1.0 { let _ = write!(line, " opacity {}", c.opacity); }
            if c.scale != 1.0 || c.x != 0.0 || c.y != 0.0 || c.rotation != 0.0 { let _ = write!(line, " (scale {}, pos {},{}, rot {})", c.scale, c.x, c.y, c.rotation); }
            if !c.effects.is_empty() { let _ = write!(line, " fx[{}]", c.effects.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>().join(",")); }
            // The colour grade is not an effect, so it is listed on its own; without it a graded clip looked ungraded.
            if let Some(g) = &c.grade {
                let mut parts: Vec<String> = crate::grade::PARAMS.iter().filter(|p| g.on(p.section) && (g.value(p.key) - p.default).abs() > 1e-6).map(|p| format!("{} {}", p.key, (g.value(p.key) * 100.0).round() / 100.0)).collect();
                if g.curves.values().any(|c| !c.is_empty()) { parts.push("curves".into()); }
                if let Some(l) = &g.input_lut { parts.push(format!("input table {l}")); }
                if let Some(l) = &g.look { parts.push(format!("look table {l}")); }
                if !parts.is_empty() { let _ = write!(line, " grade[{}]", parts.join(", ")); }
            }
            if let Some(tr) = &c.transition { let _ = write!(line, " transition {} {}s", tr.kind, t(tr.dur)); }
            if c.link.is_some() { line.push_str(" linked"); }
            let _ = writeln!(o, "{line}");
        }
    }
    let total: usize = seq.tracks.iter().map(|x| x.clips.len()).sum();
    if total > shown {
        let _ = writeln!(o, "  … {} more clips not listed.", total - shown);
    }
    if !seq.markers.is_empty() {
        let _ = writeln!(o, "Markers:");
        for m in seq.markers.iter().take(30) {
            let _ = writeln!(o, "  marker id={} \"{}\" at {}s", m.id, m.name, t(m.at));
        }
    }
    if !seq.captions.is_empty() {
        let _ = writeln!(o, "Caption tracks: {}", seq.captions.len());
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_names_every_command_and_effect() {
        let p = system_prompt();
        for c in commands::all() {
            assert!(p.contains(&format!("{} (", c.id)), "{} is missing from the prompt", c.id);
        }
        for list in [effects::catalog(), effects::transition_catalog(), effects::audio_catalog()] {
            for e in list.as_array().unwrap() {
                assert!(p.contains(&format!("{} (", e["kind"].as_str().unwrap())), "{} is missing", e["kind"]);
            }
        }
        eprintln!("system prompt: {} characters (about {} tokens)", p.len(), p.len() / 4);
    }

    #[test]
    fn tools_have_names_and_schemas() {
        let tools = tool_specs();
        let names: Vec<&str> = tools.as_array().unwrap().iter().map(|t| t["function"]["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["find_commands", "command_info", "list_effects", "project_state", "run_command", "run_commands", "look"]);
    }

    #[test]
    fn plain_words_find_the_right_command() {
        let top = |q: &str| find_commands(q, 5)["matches"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert!(top("cut the clip in two").contains(&"clip.split".to_string()), "{:?}", top("cut the clip in two"));
        assert!(top("make the clip play faster").contains(&"clip.speed".to_string()));
        assert!(top("add some text on screen").contains(&"text.add".to_string()));
        assert!(top("delete this clip").contains(&"clip.delete".to_string()));
    }

    #[test]
    fn command_info_hides_what_lara_fills_in_and_suggests_for_a_wrong_id() {
        let i = command_info("exchange.export-aaf");
        assert!(i["params"].as_array().unwrap().iter().all(|p| p["name"] != "aaf"));
        assert!(i["params"].as_array().unwrap().iter().any(|p| p["name"] == "path" && p["required"] == true));
        let bad = command_info("clip.cutt");
        assert!(bad["error"].as_str().unwrap().contains("no command"));
        assert!(!bad["did_you_mean"].as_array().unwrap().is_empty());
        let ch = command_info("clip.add");
        assert_eq!(ch["params"].as_array().unwrap().iter().find(|p| p["name"] == "mode").unwrap()["options"][0], "end");
    }

    #[test]
    fn effects_can_be_listed_and_narrowed() {
        let l = list_effects("picture", "blur");
        assert!(l["count"].as_u64().unwrap() >= 1);
        assert!(l["effects"].as_array().unwrap().iter().any(|e| e["kind"] == "gaussian_blur"));
        assert!(list_effects("transition", "")["count"].as_u64().unwrap() > 20);
        assert!(list_effects("sound", "")["count"].as_u64().unwrap() > 5);
    }

    #[test]
    fn the_project_account_shows_clips_and_tracks() {
        let mut s = Session::new("Demo");
        let m = s.run("media.add", &json!({"path": "a.mp4", "kind": "video", "name": "a.mp4", "duration": 10.0, "width": 1920, "height": 1080, "fps": 30, "hasVideo": true, "hasAudio": true})).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m, "at": 0.0})).unwrap();
        let text = project_state(&s);
        assert!(text.contains("Project \"Demo\""), "{text}");
        assert!(text.contains(&format!("media id={m} \"a.mp4\"")), "{text}");
        assert!(text.contains("clip id="), "{text}");
        assert!(text.contains("1920x1080"), "{text}");
    }
}
