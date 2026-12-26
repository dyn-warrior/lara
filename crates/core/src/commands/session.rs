//! Projects as files: made-up footage, offline stand-ins, demo footage, templates, automatic copies and
//! recovery, closing and reverting, and a few small file chores.

use super::*;
use crate::model::{MediaKind, TrackKind};
use crate::Session;

/// Ready-made starting points: (name, title, width, height, frames a second).
pub const TEMPLATES: &[(&str, &str, u32, u32, f64)] = &[
    ("hd30", "Standard HD, 30 frames a second", 1920, 1080, 30.0),
    ("hd24", "Film look, HD at 24 frames a second", 1920, 1080, 24.0),
    ("hd60", "Smooth motion, HD at 60 frames a second", 1920, 1080, 60.0),
    ("uhd24", "4K, 24 frames a second", 3840, 2160, 24.0),
    ("vertical", "Upright for phones, 1080 by 1920", 1080, 1920, 30.0),
    ("square", "Square, 1080 by 1080", 1080, 1080, 30.0),
    ("cinema", "Wide cinema, 2.39 to 1", 2048, 858, 24.0),
];

pub const DEMO_SCENES: &[&str] = &["OceanSunset", "Aurora", "CityNight", "Dunes", "Plasma", "Forest"];

pub fn builtin_template(name: &str) -> Option<&'static (&'static str, &'static str, u32, u32, f64)> {
    TEMPLATES.iter().find(|t| t.0.eq_ignore_ascii_case(name))
}

pub static SESSION: &[Command] = &[
    // Footage Lara makes itself
    cmd!("file.new-bars-and-tone", "New colour bars and tone", "Library", "", true, new_bars, "Make colour bars with a steady tone, to check a screen and the sound.", [opt("seconds", "seconds", "How long. Default 10."), opt("bin", "number", "The library folder to put it in."), opt("made", "text", "Filled in by Lara.")]),
    cmd!("file.new-black-video", "New black video", "Library", "", true, new_black, "Make a stretch of black.", [opt("seconds", "seconds", "How long. Default 5."), opt("bin", "number", "The library folder to put it in."), opt("made", "text", "Filled in by Lara.")]),
    cmd!("file.new-color-matte", "New colour matte", "Library", "", true, new_matte, "Make a stretch of one colour.", [opt("color", "text", "For example #3366FF. Default grey."), opt("seconds", "seconds", "How long. Default 5."), opt("bin", "number", "The library folder to put it in."), opt("made", "text", "Filled in by Lara.")]),
    cmd!("project.matte-color", "Change a matte's colour", "Library", "", true, matte_color, "Give a colour matte another colour.", [opt("item", "media", "Which matte. Default the chosen one."), req("color", "text", "For example #3366FF."), opt("made", "text", "Filled in by Lara.")]),
    cmd!("file.new-counting-leader", "New counting leader", "Library", "", true, new_leader, "Make a countdown from 8 to 2 with a beep each second, then two seconds of black.", [opt("bin", "number", "The library folder to put it in."), opt("made", "text", "Filled in by Lara.")]),
    cmd!("file.new-transparent-video", "New transparent video", "Library", "", true, new_transparent, "Make a clear stretch with nothing in it, for effects and titles to sit on.", [opt("seconds", "seconds", "How long. Default 5."), opt("bin", "number", "The library folder to put it in."), opt("made", "text", "Filled in by Lara.")]),
    cmd!("file.new-adjustment-layer", "New adjustment layer", "Library", "", true, new_adjustment, "Make a layer whose effects change everything on the tracks below it.", [opt("seconds", "seconds", "How long. Default 5."), opt("bin", "number", "The library folder to put it in."), opt("made", "text", "Filled in by Lara.")]),
    cmd!("file.new-offline-file", "New offline file", "Library", "", true, new_offline, "Make a stand-in for footage that is not here yet, with its name, notes and length.", [
        opt("name", "text", "Its name."), opt("fileName", "text", "The file name it will have."), opt("tapeName", "text", "Tape name."), opt("video", "bool", "Has picture. Default yes."), opt("audio", "bool", "Has sound. Default yes."),
        opt("width", "number", "Width in pixels. Default the project's."), opt("height", "number", "Height in pixels."), opt("fps", "number", "Frames a second. Default the project's."), opt("sampleRate", "number", "Sound rate. Default 48000."),
        opt("channels", "number", "Sound channels. Default 2."), opt("timecode", "text", "Start timecode, like 01:00:00:00."), opt("seconds", "seconds", "How long. Default 10."), opt("description", "text", "A note.")]),
    cmd!("file.import-samples", "Add demo footage", "Library", "", true, import_demo, "Make a short moving picture to try things on: OceanSunset, Aurora, CityNight, Dunes, Plasma or Forest.", [req("scene", "text", "Which one."), opt("made", "text", "Filled in by Lara.")]),
    cmd!("file.open-sample-project", "Open a demo project", "File", "", false, open_demo, "Start a new project with three demo scenes laid out and a title.", [opt("made", "text", "Filled in by Lara.")]),
    // Closing, saving, going back
    cmd!("file.close", "Close the open file", "File", "", false, close_item, "Close the file open in the source monitor.", [opt("item", "media", "Not used.")]),
    cmd!("file.close-project", "Close the project", "File", "", false, close_project, "Start again with an empty project. Unsaved changes stop this unless you say force.", [opt("force", "bool", "Throw away unsaved changes.")]),
    cmd!("file.close-all-projects", "Close all projects", "File", "", false, close_all, "Lara has one project open at a time, so this closes it.", [opt("force", "bool", "Throw away unsaved changes.")]),
    cmd!("file.close-all-other-projects", "Close all other projects", "File", "", false, close_others, "Lara has one project open at a time, so there is nothing else to close.", []),
    cmd!("file.save-all", "Save all projects", "File", "", false, save_all, "Save the project to the file it came from.", []),
    cmd!("file.revert", "Go back to the saved project", "File", "", false, revert, "Throw away every change since the project was last saved.", [opt("text", "text", "Filled in by Lara.")]),
    // Automatic copies and recovery
    cmd!("file.auto-save-now", "Keep a copy now", "File", "", false, autosave_now, "Write an automatic copy of the project right away.", [opt("path", "text", "Filled in by Lara."), opt("dir", "text", "Filled in by Lara.")]),
    cmd!("file.auto-save-status", "Automatic copies", "File", "", false, autosave_status, "Whether automatic copies are on, how often, and the newest one.", [opt("files", "text", "Filled in by Lara."), opt("dir", "text", "Filled in by Lara.")]),
    cmd!("file.list-auto-saves", "List automatic copies", "File", "", false, list_autosaves, "Every automatic copy that is kept.", [opt("files", "text", "Filled in by Lara.")]),
    cmd!("file.recovery-list", "List recoverable work", "File", "", false, recovery_list, "Automatic copies newer than the last time their project was saved.", [opt("files", "text", "Filled in by Lara.")]),
    cmd!("file.recover", "Recover unsaved work", "File", "", false, recover, "Open an automatic copy. Leave out the name for the newest one.", [opt("id", "text", "Which copy (its file name)."), opt("text", "text", "Filled in by Lara."), opt("files", "text", "Filled in by Lara.")]),
    cmd!("file.discard-recovery", "Throw away automatic copies", "File", "", false, discard_recovery, "Delete an automatic copy, or all of them.", [opt("id", "text", "Which copy (its file name)."), opt("all", "bool", "Every one."), opt("files", "text", "Filled in by Lara.")]),
    // Templates
    cmd!("file.templates", "List project templates", "File", "", false, templates, "Ready-made starting points and the templates you saved.", [opt("files", "text", "Filled in by Lara.")]),
    cmd!("file.save-as-template", "Save as a template", "File", "", false, save_template, "Keep the settings and tracks of this project, without its footage, to start other projects from.", [opt("name", "text", "Its name. Default the project's."), opt("path", "text", "Where to save it. Default Lara's templates folder."), opt("dir", "text", "Filled in by Lara.")]),
    cmd!("file.new-project-from-template", "New project from a template", "File", "", false, from_template, "Start a project from a ready-made or saved template.", [req("template", "text", "A name from the list, or a file."), opt("name", "text", "Name of the new project."), opt("text", "text", "Filled in by Lara.")]),
    // Small chores
    cmd!("file.cache-folders", "Folders for the project's own files", "File", "", true, scratch_disks, "Where made-up footage and automatic copies are kept. Lara makes no preview files, so those two are refused.", [
        opt("captured", "text", "Folder for footage Lara makes or records. Null clears it."), opt("autoSave", "text", "Folder for automatic copies."), opt("videoPreviews", "text", "Not available."), opt("audioPreviews", "text", "Not available.")]),
    cmd!("file.reveal", "Show in the file manager", "File", "", false, reveal, "Open the folder of a library file with the file chosen.", [opt("items", "text", "Which files (a list). Default the chosen ones.")]),
    cmd!("file.media-properties", "Properties of files", "Library", "", false, media_properties, "Container, codecs, sizes and rates of library files.", [opt("items", "text", "Which files (a list). Default the chosen ones."), opt("details", "text", "Filled in by Lara.")]),
    cmd!("file.media-properties-file", "Properties of a file on disk", "Library", "", false, media_properties_file, "Container, codecs, sizes and rates of any file.", [req("path", "text", "The file."), opt("details", "text", "Filled in by Lara.")]),
    cmd!("file.replace-fonts", "Swap one font for another", "Graphics", "", true, replace_fonts, "Change a font in every title, graphic, template and caption style of the project.", [
        req("from", "text", "The font to replace: its name, or {family, style}."), req("to", "text", "The new font: its name, or {family, style}."), opt("toStyle", "text", "The new style, for example Bold.")]),
    cmd!("file.import-from-media-browser", "Bring in files from the browser", "File", "", true, super::browser::import, "Add the chosen files (or the files in a chosen folder) to the library.", [
        opt("paths", "text", "Files or folders (a list). Default the chosen ones."), opt("bin", "number", "The library folder to put them in."), opt("imageSequence", "bool", "Treat numbered pictures as one video."), opt("infos", "text", "Filled in by Lara.")]),
];

// ---- made-up footage -------------------------------------------------------------------------

fn made_of(p: &Value) -> Option<Value> {
    match p.get("made") {
        Some(Value::String(t)) => serde_json::from_str(t).ok(),
        Some(v) if !v.is_null() => Some(v.clone()),
        _ => None,
    }
}

fn unique_name(s: &Session, base: &str) -> String {
    if !s.project.media.iter().any(|m| m.name == base) {
        return base.to_string();
    }
    (2..).map(|n| format!("{base} {n}")).find(|n| !s.project.media.iter().any(|m| m.name == *n)).unwrap()
}

fn add_generated(s: &mut Session, p: &Value, made: &Value, name: &str, tag: &str) -> Result<Id> {
    let (Some(path), Some(info)) = (made["path"].as_str(), made.get("info")) else { bail!("Lara has to make the file first. Use this from the app or the command-line tool.") };
    let mut params = info.clone();
    params["path"] = json!(path);
    params["kind"] = json!("video");
    params["name"] = json!(unique_name(s, name));
    if let Some(b) = id(p, "bin") {
        params["bin"] = json!(b);
    }
    let r = super::media_add(s, &params)?;
    let mid = r["media"].as_u64().unwrap_or(0);
    if let Some(m) = s.project.media.iter_mut().find(|m| m.id == mid) {
        m.generated = Some(tag.to_string());
    }
    s.lib_sel = vec![mid];
    Ok(mid)
}

fn generated(s: &mut Session, p: &Value, name: &str, tag: &str) -> Result<Value> {
    let Some(made) = made_of(p) else { bail!("Lara has to make the file first. Use this from the app or the command-line tool.") };
    let mid = add_generated(s, p, &made, name, tag)?;
    Ok(json!({ "item": mid }))
}

fn new_bars(s: &mut Session, p: &Value) -> Result<Value> {
    generated(s, p, "Bars and Tone", "bars")
}
fn new_black(s: &mut Session, p: &Value) -> Result<Value> {
    generated(s, p, "Black Video", "black")
}
fn new_leader(s: &mut Session, p: &Value) -> Result<Value> {
    generated(s, p, "Counting Leader", "leader")
}
fn new_transparent(s: &mut Session, p: &Value) -> Result<Value> {
    generated(s, p, "Transparent Video", "transparent")
}
fn new_adjustment(s: &mut Session, p: &Value) -> Result<Value> {
    generated(s, p, "Adjustment Layer", "adjustment")
}

pub fn clean_color(c: &str) -> Option<String> {
    let t = c.trim().trim_start_matches('#');
    if t.len() == 6 && t.chars().all(|x| x.is_ascii_hexdigit()) { Some(format!("#{}", t.to_uppercase())) } else { None }
}

fn new_matte(s: &mut Session, p: &Value) -> Result<Value> {
    let color = match text(p, "color") {
        Some(c) => clean_color(c).ok_or_else(|| EditError("The colour is six hex digits, like #3366FF.".into()))?,
        None => "#808080".to_string(),
    };
    let Some(made) = made_of(p) else { bail!("Lara has to make the file first. Use this from the app or the command-line tool.") };
    let mid = add_generated(s, p, &made, "Color Matte", &format!("matte:{color}"))?;
    Ok(json!({ "item": mid, "color": color }))
}

fn matte_color(s: &mut Session, p: &Value) -> Result<Value> {
    let item = match id(p, "item").or_else(|| s.lib_sel.first().copied()) {
        Some(i) => i,
        None => bail!("Choose a colour matte first, or name it in item."),
    };
    let color = clean_color(need(text(p, "color"), "a colour")?).ok_or_else(|| EditError("The colour is six hex digits, like #3366FF.".into()))?;
    let Some(m) = s.project.media(item) else { bail!("That file is not in the library.") };
    if !m.generated.as_deref().map_or(false, |g| g.starts_with("matte:")) {
        bail!("\"{}\" is not a colour matte.", m.name);
    }
    let Some(made) = made_of(p) else { bail!("Lara has to make the new colour first. Use this from the app or the command-line tool.") };
    let path = made["path"].as_str().ok_or_else(|| EditError("Lara has to make the new colour first.".into()))?.to_string();
    let x = s.project.media.iter_mut().find(|m| m.id == item).unwrap();
    x.path = path;
    x.generated = Some(format!("matte:{color}"));
    Ok(json!({ "item": item, "color": color }))
}

fn new_offline(s: &mut Session, p: &Value) -> Result<Value> {
    let (video, audio) = (flag(p, "video").unwrap_or(true), flag(p, "audio").unwrap_or(true));
    if !video && !audio {
        bail!("An offline file needs picture, sound or both.");
    }
    let secs_len = num(p, "seconds").unwrap_or(10.0);
    if secs_len <= 0.0 {
        bail!("It has to last longer than nothing.");
    }
    let name = text(p, "name").map(str::to_string).or_else(|| text(p, "fileName").map(str::to_string)).unwrap_or_else(|| "Offline file".into());
    let path = text(p, "fileName").map(str::to_string).unwrap_or_else(|| format!("{name}.mov"));
    let nid = s.project.new_id();
    let seq = &s.project.seq;
    let mut m = Media::new(nid, &unique_name(s, &name), &path, if video { MediaKind::Video } else { MediaKind::Audio });
    m.duration = secs(secs_len);
    m.has_video = video;
    m.has_audio = audio;
    m.width = if video { num(p, "width").map(|w| w as u32).unwrap_or(seq.width) } else { 0 };
    m.height = if video { num(p, "height").map(|h| h as u32).unwrap_or(seq.height) } else { 0 };
    m.fps = num(p, "fps").map(|f| fps_from(f.clamp(1.0, 240.0))).unwrap_or(seq.fps);
    m.offline = true;
    if let Some(t) = text(p, "timecode") {
        let Some(n) = crate::interchange::parse_tc(t, m.fps) else { bail!("\"{t}\" is not a timecode like 01:00:00:00.") };
        m.start = Some(to_secs(m.fps.time_of(n)));
    }
    for (k, field) in [("tapeName", "Tape Name"), ("description", "Description")] {
        if let Some(v) = text(p, k).filter(|v| !v.is_empty()) {
            m.fields.insert(field.to_string(), v.to_string());
        }
    }
    m.bin = id_of_bin(s, p);
    s.project.media.push(m);
    s.lib_sel = vec![nid];
    Ok(json!({ "item": nid }))
}

fn import_demo(s: &mut Session, p: &Value) -> Result<Value> {
    let scene = need(text(p, "scene"), "which scene")?;
    let Some(scene) = DEMO_SCENES.iter().find(|x| x.eq_ignore_ascii_case(scene)) else { bail!("The scenes are {}.", DEMO_SCENES.join(", ")) };
    let Some(made) = made_of(p) else { bail!("Lara has to make the footage first. Use this from the app or the command-line tool.") };
    let mid = add_generated(s, p, &made, &format!("Demo {scene}"), &format!("demo:{scene}"))?;
    Ok(json!({ "item": mid, "scene": scene }))
}

fn open_demo(s: &mut Session, p: &Value) -> Result<Value> {
    let Some(made) = made_of(p) else { bail!("Lara has to make the footage first. Use this from the app or the command-line tool.") };
    let mut fresh = Session::new("Demo project");
    fresh.project.seq.width = 1280;
    fresh.project.seq.height = 720;
    let mut at = 0.0;
    for scene in ["OceanSunset", "Aurora", "CityNight"] {
        let Some(one) = made.get(scene) else { bail!("The footage for {scene} was not made.") };
        let mid = add_generated(&mut fresh, &json!({}), one, &format!("Demo {scene}"), &format!("demo:{scene}"))?;
        super::clip_add(&mut fresh, &json!({ "media": mid, "at": at, "mode": "overwrite", "sourceIn": 0.0, "sourceOut": 4.0 }))?;
        at += 4.0;
    }
    super::text_add(&mut fresh, &json!({ "text": "Made with Lara", "at": 0.5, "duration": 3.0 }))?;
    fresh.playhead = 0;
    fresh.selection.clear();
    s.replace_with(fresh);
    s.dirty = false;
    Ok(json!({ "replaced": true }))
}

// ---- closing, saving, going back ---------------------------------------------------------------

fn close_item(s: &mut Session, _: &Value) -> Result<Value> {
    if s.source.take().is_none() {
        bail!("Nothing is open to close.");
    }
    Ok(json!({}))
}

fn guard(s: &Session, p: &Value) -> Result<()> {
    if s.dirty && flag(p, "force") != Some(true) {
        bail!("\"{}\" has changes that are not saved. Save first, or say force to throw them away.", s.project.name);
    }
    Ok(())
}

fn close_project(s: &mut Session, p: &Value) -> Result<Value> {
    guard(s, p)?;
    s.replace_with(Session::new("Untitled"));
    Ok(json!({ "replaced": true }))
}

fn close_all(s: &mut Session, p: &Value) -> Result<Value> {
    close_project(s, p)
}

fn close_others(_: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({ "closed": 0, "note": "Lara has one project open at a time." }))
}

fn save_all(s: &mut Session, _: &Value) -> Result<Value> {
    let Some(path) = s.path.clone() else { bail!("This project has not been saved yet. Use Save As first.") };
    let text = s.to_file_text();
    s.dirty = false;
    Ok(json!({ "path": path, "text": text }))
}

fn load_text(t: &str) -> Result<Session> {
    Session::from_file_text(t)
}

fn revert(s: &mut Session, p: &Value) -> Result<Value> {
    let Some(path) = s.path.clone() else { bail!("This project has never been saved, so there is nothing to go back to.") };
    let Some(t) = text(p, "text") else { bail!("Lara has to read the saved file first. Use this from the app or the command-line tool.") };
    let mut fresh = load_text(t)?;
    fresh.path = Some(path);
    s.replace_with(fresh);
    Ok(json!({ "replaced": true }))
}

// ---- automatic copies --------------------------------------------------------------------------

/// What the bridge found in the folder of automatic copies.
fn files_arg(p: &Value) -> Vec<Value> {
    match p.get("files") {
        Some(Value::Array(a)) => a.clone(),
        Some(Value::String(t)) => serde_json::from_str(t).unwrap_or_default(),
        _ => vec![],
    }
}

fn autosave_now(s: &mut Session, p: &Value) -> Result<Value> {
    let Some(path) = text(p, "path") else { bail!("Lara has to choose where to keep the copy. Use this from the app or the command-line tool.") };
    Ok(json!({ "path": path, "text": s.to_autosave_text() }))
}

fn autosave_status(s: &mut Session, p: &Value) -> Result<Value> {
    let files = files_arg(p);
    let newest = files.iter().filter(|f| f["name"] == json!(s.project.name)).max_by_key(|f| f["modified"].as_u64().unwrap_or(0));
    Ok(json!({
        "enabled": s.prefs.flag("autosave.enabled"), "minutes": s.prefs.get("autosave.minutes"), "keep": s.prefs.get("autosave.keep"),
        "folder": text(p, "dir"), "copies": files.len(), "newestForThisProject": newest.cloned(), "unsavedChanges": s.dirty,
    }))
}

fn list_autosaves(_: &mut Session, p: &Value) -> Result<Value> {
    let mut files = files_arg(p);
    files.sort_by_key(|f| std::cmp::Reverse(f["modified"].as_u64().unwrap_or(0)));
    Ok(json!({ "count": files.len(), "copies": files }))
}

fn recovery_list(_: &mut Session, p: &Value) -> Result<Value> {
    let mut files: Vec<Value> = files_arg(p).into_iter().filter(|f| f["newer"] == json!(true)).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f["modified"].as_u64().unwrap_or(0)));
    Ok(json!({ "count": files.len(), "recoverable": files }))
}

fn recover(s: &mut Session, p: &Value) -> Result<Value> {
    let Some(t) = text(p, "text") else { bail!("Lara has to read the copy first. Use this from the app or the command-line tool.") };
    let mut fresh = load_text(t)?;
    // It comes back as unsaved work: the saved file it grew from is not overwritten until the person saves.
    fresh.path = None;
    fresh.dirty = true;
    s.replace_with(fresh);
    s.dirty = true;
    Ok(json!({ "replaced": true }))
}

fn discard_recovery(_: &mut Session, p: &Value) -> Result<Value> {
    let files = files_arg(p);
    let doomed: Vec<String> = if flag(p, "all") == Some(true) {
        files.iter().filter_map(|f| f["path"].as_str().map(str::to_string)).collect()
    } else {
        let want = need(text(p, "id"), "which copy (id), or all")?;
        files.iter().filter(|f| f["id"] == json!(want)).filter_map(|f| f["path"].as_str().map(str::to_string)).collect()
    };
    if doomed.is_empty() {
        bail!("There is no automatic copy to throw away.");
    }
    Ok(json!({ "delete": doomed, "count": doomed.len() }))
}

// ---- templates ---------------------------------------------------------------------------------

fn templates(_: &mut Session, p: &Value) -> Result<Value> {
    let mut list: Vec<Value> = TEMPLATES.iter().map(|t| json!({ "name": t.0, "title": t.1, "builtIn": true, "width": t.2, "height": t.3, "fps": t.4 })).collect();
    for f in files_arg(p) {
        list.push(json!({ "name": f["name"], "title": f["name"], "builtIn": false, "path": f["path"] }));
    }
    Ok(json!({ "templates": list }))
}

fn save_template(s: &mut Session, p: &Value) -> Result<Value> {
    let name = text(p, "name").map(str::to_string).unwrap_or_else(|| s.project.name.clone());
    if name.trim().is_empty() {
        bail!("A template needs a name.");
    }
    let path = match text(p, "path") {
        Some(x) => x.to_string(),
        None => {
            let Some(dir) = text(p, "dir") else { bail!("Say where to save it (path), or use this from the app or the command-line tool.") };
            let safe: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
            format!("{}/{}.lara", dir.trim_end_matches(['/', '\\']), safe.trim())
        }
    };
    let t = s.project.as_template(name.trim());
    let text = serde_json::to_string_pretty(&json!({ "lara": 1, "project": t, "template": true })).unwrap_or_default();
    Ok(json!({ "path": path, "text": text, "name": name.trim() }))
}

fn from_template(s: &mut Session, p: &Value) -> Result<Value> {
    let which = need(text(p, "template"), "which template")?;
    let mut fresh = match builtin_template(which) {
        Some(t) => {
            let mut x = Session::new(t.1);
            x.project.seq.width = t.2;
            x.project.seq.height = t.3;
            x.project.seq.fps = fps_from(t.4);
            x.project.name = "Untitled".into();
            x
        }
        None => {
            let Some(t) = text(p, "text") else { bail!("There is no template called \"{which}\". Use \"List project templates\".") };
            load_text(t)?
        }
    };
    if let Some(n) = text(p, "name").filter(|n| !n.trim().is_empty()) {
        fresh.project.name = n.trim().to_string();
    }
    fresh.path = None;
    s.replace_with(fresh);
    s.dirty = false;
    Ok(json!({ "replaced": true, "name": s.project.name }))
}

// ---- small chores ------------------------------------------------------------------------------

fn scratch_disks(s: &mut Session, p: &Value) -> Result<Value> {
    for k in ["videoPreviews", "audioPreviews"] {
        if p.get(k).map_or(false, |v| !v.is_null()) {
            bail!("Lara makes no preview files, so there is no folder to choose for them.");
        }
    }
    for k in ["captured", "autoSave"] {
        match p.get(k) {
            Some(Value::String(t)) if !t.trim().is_empty() => {
                s.project.scratch.insert(k.to_string(), t.trim().to_string());
            }
            Some(Value::Null) => {
                s.project.scratch.remove(k);
            }
            Some(_) => bail!("{k} is a folder, or null to clear it."),
            None => {}
        }
    }
    Ok(json!({ "captured": s.project.scratch.get("captured"), "autoSave": s.project.scratch.get("autoSave") }))
}

fn reveal(s: &mut Session, p: &Value) -> Result<Value> {
    let list = super::footage::list_arg(p, "items").unwrap_or_else(|| s.lib_sel.clone());
    let paths: Vec<String> = list.iter().filter_map(|i| s.project.media(*i)).filter(|m| !m.path.is_empty()).map(|m| m.path.clone()).collect();
    if paths.is_empty() {
        bail!("Choose files in the library first, or name them in items.");
    }
    Ok(json!({ "reveal": paths }))
}

fn media_properties(s: &mut Session, p: &Value) -> Result<Value> {
    let list = super::footage::list_arg(p, "items").unwrap_or_else(|| s.lib_sel.clone());
    if list.is_empty() {
        bail!("Choose files in the library first, or name them in items.");
    }
    let Some(details) = p.get("details").and_then(Value::as_object) else { bail!("Lara has to read the files first. Use this from the app or the command-line tool.") };
    let rows: Vec<Value> = list.iter().filter_map(|i| s.project.media(*i).map(|m| json!({ "item": i, "name": m.name, "path": m.path, "file": details.get(&i.to_string()) }))).collect();
    Ok(json!({ "files": rows }))
}

fn media_properties_file(_: &mut Session, p: &Value) -> Result<Value> {
    let path = need(text(p, "path"), "the file")?;
    let Some(d) = p.get("details").filter(|d| !d.is_null()) else { bail!("Lara has to read the file first. Use this from the app or the command-line tool.") };
    Ok(json!({ "path": path, "file": d }))
}

fn font_pair(v: Option<&Value>, extra_style: Option<&str>) -> Result<(String, Option<String>)> {
    let (family, style) = match v {
        Some(Value::String(t)) if t.trim_start().starts_with('{') => {
            let o: Value = serde_json::from_str(t).map_err(|_| EditError("A font is its name, or {family, style}.".into()))?;
            (o["family"].as_str().unwrap_or("").to_string(), o["style"].as_str().map(str::to_string))
        }
        Some(Value::String(t)) => (t.clone(), None),
        Some(o) if o.is_object() => (o["family"].as_str().unwrap_or("").to_string(), o["style"].as_str().map(str::to_string)),
        _ => bail!("Name the font."),
    };
    if family.trim().is_empty() {
        bail!("Name the font.");
    }
    Ok((family.trim().to_string(), extra_style.map(str::to_string).or(style)))
}

fn replace_fonts(s: &mut Session, p: &Value) -> Result<Value> {
    let (from, from_style) = font_pair(p.get("from"), None)?;
    let (to, to_style) = font_pair(p.get("to"), text(p, "toStyle"))?;
    let hits = |family: &str, style: &str| family.eq_ignore_ascii_case(&from) && from_style.as_deref().map_or(true, |f| f.eq_ignore_ascii_case(style));
    let mut n = 0usize;
    let fix_graphic = |g: &mut Graphic, n: &mut usize| {
        for l in g.layers.iter_mut().filter(|l| l.kind == "text") {
            let style = l.texts.get("font_style").cloned().unwrap_or_default();
            if hits(l.texts.get("font").map(String::as_str).unwrap_or(""), &style) {
                l.texts.insert("font".into(), to.clone());
                if let Some(st) = &to_style {
                    l.texts.insert("font_style".into(), st.clone());
                }
                *n += 1;
            }
            for cs in l.styles.iter_mut() {
                let family = cs.values.get("font").and_then(Value::as_str).unwrap_or("").to_string();
                let style = cs.values.get("fontStyle").and_then(Value::as_str).unwrap_or("").to_string();
                if !family.is_empty() && hits(&family, &style) {
                    cs.values.insert("font".into(), json!(to));
                    if let Some(st) = &to_style {
                        cs.values.insert("fontStyle".into(), json!(st));
                    }
                    *n += 1;
                }
            }
        }
    };
    for tr in s.project.seq.tracks.iter_mut() {
        for c in tr.clips.iter_mut() {
            if let Some(g) = c.graphic.as_mut() {
                fix_graphic(g, &mut n);
            }
        }
    }
    for t in s.project.templates.values_mut() {
        fix_graphic(&mut t.graphic, &mut n);
    }
    for ct in s.project.seq.captions.iter_mut() {
        if hits(&ct.style.font, &ct.style.font_style) {
            ct.style.font = to.clone();
            if let Some(st) = &to_style {
                ct.style.font_style = st.clone();
            }
            n += 1;
        }
    }
    if n == 0 {
        bail!("\"{from}\" is not used in this project.");
    }
    Ok(json!({ "replaced": n, "with": to }))
}

#[allow(dead_code)]
fn _kinds(_: TrackKind) {}
