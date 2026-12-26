//! Colour: grading, ready-made looks, colour tables (LUTs), colour spaces, scopes, saved colours,
//! label names and saved effect presets. Commands that need to read or write a file, or look at the
//! picture, take what they need as settings that Lara's app and command-line tool fill in first.

use super::*;
use crate::grade::{self, GP};
use crate::model::{EffectPreset, Grade, LutEntry};
use std::collections::BTreeMap;

pub static COLOUR: &[Command] = &[
    // Grading
    cmd!("grade.set", "Change a colour setting", "Colour", "", true, grade_set, "Change one colour control: exposure, contrast, temperature, saturation and so on.", [
        CLIPS, req("key", "text", "Which control, for example exposure."), req("value", "number", "The value.")]),
    cmd!("grade.set-curve", "Change a colour curve", "Colour", "", true, grade_set_curve, "Set the points of the master, red, green or blue curve. Points are pairs from 0 to 1.", [
        opt("clip", "clip", "Which clip."), req("curve", "choice:master|red|green|blue|hue_hue|hue_sat|hue_lum|lum_sat|sat_sat", "Which curve. hue_hue, hue_sat, hue_lum: by hue (x 0-1 is 0-360°); lum_sat by brightness; sat_sat by colour strength. On those y = 0.5 changes nothing."), req("points", "text", "A list of [x, y] pairs, for example [[0,0],[0.5,0.6],[1,1]].")]),
    cmd!("grade.reset", "Reset colour", "Colour", "", true, grade_reset, "Remove the grade from clips.", [CLIPS]),
    cmd!("grade.inspect", "Show the colour settings", "Colour", "", false, grade_inspect, "Every colour control with its range, and the current value on a clip.", [opt("clip", "clip", "Which clip.")]),
    cmd!("grade.looks", "List looks", "Colour", "", false, look_list, "The ready-made looks, grouped in folders.", [opt("folder", "text", "Only this folder.")]),
    cmd!("grade.use-look", "Use a look", "Colour", "", true, look_apply, "Give clips the settings of a ready-made look.", [req("name", "text", "The look's name."), CLIPS]),
    cmd!("grade.look-sheet", "Picture of every look", "Colour", "", false, look_thumbnails, "Save one image showing the current picture with each look applied. Lara draws it first.", [
        opt("folder", "text", "Only this folder."), opt("names", "text", "Only these looks (a list of names)."), opt("width", "number", "Width of each small picture. Default 160."), opt("columns", "number", "Pictures per row. Default 4."), req("path", "text", "Where to save the image (png)."), opt("done", "bool", "Filled in by Lara.")]),
    cmd!("grade.set-section", "Switch a colour section on or off", "Colour", "", true, grade_section, "Sections: basic, creative, curves, wheels, hsl, vignette, primaries, huecurves.", [
        opt("clip", "clip", "Which clip."), req("section", "choice:basic|creative|curves|wheels|hsl|vignette|primaries|huecurves", "Which section."), opt("on", "bool", "Leave out to switch.")]),
    cmd!("grade.set-input-lut", "Choose the starting colour table", "Colour", "", true, set_input_lut, "A colour table applied first, to turn camera footage into normal colour.", [
        opt("clip", "clip", "Which clip."), opt("lut", "text", "lib:<id>, builtin:<id>, or empty to remove."), opt("path", "text", "Or a file to bring in and use."), opt("text", "text", "Filled in by Lara.")]),
    cmd!("grade.set-look", "Choose the look colour table", "Colour", "", true, set_look, "A colour table applied last, as a finished look.", [
        opt("clip", "clip", "Which clip."), opt("lut", "text", "lib:<id>, builtin:<id>, or empty to remove."), opt("path", "text", "Or a file to bring in and use."), opt("amount", "number", "How strongly, 0 to 100."), opt("text", "text", "Filled in by Lara.")]),
    cmd!("grade.apply-match", "Match colour to another moment", "Colour", "", true, apply_match, "Adjust the clip so its colour matches the picture at another moment. Lara compares the two pictures first. Face detection is not available.", [
        opt("clip", "clip", "Which clip."), opt("referenceTime", "seconds", "Timeline time of the picture to match."), opt("referenceFrame", "number", "Or a frame number."), opt("referenceTimecode", "text", "Or a timecode such as 00:00:05:12."),
        opt("faceDetection", "bool", "Not available."), opt("matched", "text", "Filled in by Lara.")]),
    cmd!("grade.save-lut", "Save the grade as a colour table", "Colour", "", false, export_cube, "Write the clip's colour grade to a .cube file other programs can use.", [
        opt("clip", "clip", "Which clip."), req("path", "text", "Where to save it."), opt("size", "number", "Grid size, 17 to 65. Default 33."), opt("text", "text", "Filled in by Lara.")]),
    // Colour tables
    cmd!("lut.import", "Bring in a colour table", "Colour", "", true, lut_import, "Add a .cube or .3dl colour table to the project.", [req("path", "text", "The file."), opt("name", "text", "Name to show."), opt("text", "text", "Filled in by Lara.")]),
    cmd!("lut.list", "List colour tables", "Colour", "", false, lut_list, "Built-in tables and the ones in this project.", []),
    cmd!("lut.remove", "Remove a colour table", "Colour", "", true, lut_remove, "Take a table out of the project.", [req("id", "text", "lib:<id>."), opt("force", "bool", "Also stop using it on clips.")]),
    cmd!("lut.export", "Save a colour table to a file", "Colour", "", false, lut_export, "Write a table as .cube or .3dl.", [req("lut", "text", "lib:<id> or builtin:<id>."), req("path", "text", "Where to save it."), opt("format", "choice:cube|3dl", "File type. Default cube.")]),
    // Colour spaces and scopes
    cmd!("colour.spaces", "List colour spaces", "Colour", "", false, spaces, "Every colour space Lara understands, and the one the project uses.", [opt("spaces", "text", "Filled in by Lara.")]),
    cmd!("project.set-working-space", "Choose the project colour space", "Colour", "", true, set_working_space, "The colour space the edit is done in.", [req("space", "text", "For example rec709.")]),
    cmd!("media.set-color-space", "Say how a file's colours are stored", "Colour", "", true, media_space, "Tell Lara a file is, for example, log footage so it is converted properly.", [req("media", "media", "Which file."), req("space", "text", "For example slog3.")]),
    cmd!("scopes.read", "Read the scopes", "Colour", "", false, scopes_read, "Waveform, parade, histogram and vectorscopes of the picture at a moment. Lara looks at the picture first.", [
        opt("scopes", "text", "Which scopes (a list)."), opt("time", "seconds", "Timeline time. Leave out for the playhead."), opt("columns", "number", "Waveform columns. Default 8."), opt("peaks", "number", "Peaks per column. Default 8."), opt("data", "text", "Filled in by Lara.")]),
    // Saved colours
    cmd!("swatch.add-custom", "Save a colour", "Colour", "", true, color_add, "Keep a colour in the palette.", [req("color", "text", "A colour such as #FF8800."), opt("name", "text", "Name for it.")]),
    cmd!("swatch.update-custom", "Change a saved colour", "Colour", "", true, color_update, "Rename a saved colour or give it another value.", [req("color", "text", "The saved colour."), opt("replacement", "text", "New value."), opt("name", "text", "New name.")]),
    cmd!("swatch.remove-custom", "Remove a saved colour", "Colour", "", true, color_remove, "Take a colour out of the palette.", [req("color", "text", "The saved colour.")]),
    // Labels
    cmd!("label.set", "Name a label colour", "Edit", "", true, label_set, "Say what a label colour means, for example violet is Interviews.", [req("color", "text", "violet, mango, forest..."), req("text", "text", "What it means.")]),
    cmd!("label.presets", "List label sets", "Edit", "", false, label_presets, "The saved sets of label names and the names in use now.", []),
    cmd!("label.apply", "Use a label set", "Edit", "", true, label_apply, "Switch to a saved set of label names.", [req("name", "text", "The set.")]),
    cmd!("label.import-preset", "Bring in a label set", "Edit", "", true, label_import, "Read a set of label names from a file and use it.", [req("path", "text", "The file."), opt("text", "text", "Filled in by Lara.")]),
    cmd!("label.export-preset", "Save the label names to a file", "Edit", "", false, label_export, "Write the label names in use to a file.", [req("path", "text", "Where to save it."), opt("name", "text", "Name of the set.")]),
    cmd!("label.delete-preset", "Delete a label set", "Edit", "", true, label_delete, "Remove a saved label set.", [req("name", "text", "The set.")]),
    // Saved effect settings
    cmd!("fx-preset.list", "List saved effect settings", "Effects", "", false, preset_list, "Effect settings you saved to use again.", []),
    cmd!("fx-preset.save", "Save effect settings", "Effects", "", true, preset_save, "Keep the effects of a clip under a name.", [
        opt("clip", "clip", "Which clip."), opt("effects", "text", "Which effects, by position (a list). Leave out for all."), req("name", "text", "Name."), opt("description", "text", "What it does."), opt("keyframes", "choice:none|all", "Keep the keys. Default none.")]),
    cmd!("fx-preset.apply", "Use saved effect settings", "Effects", "", true, preset_apply, "Put the saved effects on clips.", [req("preset", "text", "The name."), CLIPS]),
    cmd!("fx-preset.delete", "Delete saved effect settings", "Effects", "", true, preset_delete, "Remove a saved set.", [req("name", "text", "The name.")]),
    cmd!("fx-preset.rename", "Rename saved effect settings", "Effects", "", true, preset_rename, "Give a saved set another name.", [req("name", "text", "The name."), req("to", "text", "The new name.")]),
    cmd!("fx-preset.export", "Save effect settings to a file", "Effects", "", false, preset_export, "Write saved effect settings to a file to share.", [req("path", "text", "Where to save it."), opt("names", "text", "Only these (a list).")]),
    cmd!("fx-preset.import", "Bring in effect settings", "Effects", "", true, preset_import, "Read saved effect settings from a file.", [req("path", "text", "The file."), opt("text", "text", "Filled in by Lara.")]),
    cmd!("fx-preset.scan", "Look for new effect settings", "Effects", "", false, preset_scan, "Check the saved effect settings. They live in the project, so there is nothing else to scan.", []),
];

fn picture_clip(s: &Session, p: &Value) -> Result<Id> {
    let first_picture = || s.selection.iter().copied().find(|c| s.project.seq.find(*c).map_or(false, |(ti, _)| s.project.seq.tracks[ti].kind == TrackKind::Video));
    let c = id(p, "clip").or_else(first_picture).or_else(|| s.selection.first().copied()).ok_or_else(|| EditError("Select a clip first.".into()))?;
    match s.project.seq.find(c) {
        Some((ti, _)) if s.project.seq.tracks[ti].kind == TrackKind::Video => {
            unlocked(&s.project.seq, ti)?;
            Ok(c)
        }
        Some(_) => bail!("Colour grading is for picture clips."),
        None => bail!("That clip is no longer on the timeline."),
    }
}

fn picture_clips(s: &Session, p: &Value) -> Result<Vec<Id>> {
    let list = targets(s, p)?;
    let explicit = p.get("clips").is_some() || p.get("clip").is_some();
    let mut out = vec![];
    for c in list {
        match picture_clip(s, &json!({ "clip": c })) {
            Ok(c) => out.push(c),
            // Choosing a picture and its sound together grades the picture and ignores the sound.
            Err(_) if !explicit && s.project.seq.find(c).map_or(false, |(ti, _)| s.project.seq.tracks[ti].kind == TrackKind::Audio) => {}
            Err(e) => return Err(e),
        }
    }
    if out.is_empty() {
        bail!("Colour grading is for picture clips. Select one first.");
    }
    Ok(out)
}

fn grade_mut(s: &mut Session, c: Id) -> &mut Grade {
    s.project.seq.clip_mut(c).unwrap().grade.get_or_insert_with(Grade::default)
}

fn tidy(s: &mut Session, c: Id) {
    if let Some(clip) = s.project.seq.clip_mut(c) {
        if clip.grade.as_ref().map_or(false, Grade::is_plain) {
            clip.grade = None;
        }
    }
}

// ---- grading -------------------------------------------------------------------------------

fn grade_set(s: &mut Session, p: &Value) -> Result<Value> {
    let key = need(text(p, "key"), "which control")?;
    let v = need(num(p, "value"), "a value")?;
    let Some(gp) = grade::param(key) else { bail!("\"{key}\" is not a colour control. Use grade.inspect to see them all.") };
    for c in picture_clips(s, p)? {
        grade_mut(s, c).values.insert(key.to_string(), v.clamp(gp.min, gp.max));
        tidy(s, c);
    }
    Ok(json!({}))
}

fn grade_set_curve(s: &mut Session, p: &Value) -> Result<Value> {
    let c = picture_clip(s, p)?;
    let name = need(text(p, "curve"), "which curve")?.to_string();
    if !grade::CURVES.contains(&name.as_str()) {
        bail!("There is no curve called {name}. The curves: {}.", grade::CURVES.join(", "));
    }
    let raw = p.get("points").cloned().unwrap_or(Value::Null);
    let raw = if let Some(t) = raw.as_str() { serde_json::from_str(t).unwrap_or(Value::Null) } else { raw };
    let Some(list) = raw.as_array() else { bail!("The points must be a list of [x, y] pairs.") };
    let mut pts: Vec<[f64; 2]> = vec![];
    for q in list {
        let (Some(x), Some(y)) = (q.get(0).and_then(Value::as_f64), q.get(1).and_then(Value::as_f64)) else { bail!("Each point must be a pair of numbers.") };
        pts.push([x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)]);
    }
    pts.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap());
    if pts.len() < 2 {
        bail!("A curve needs at least two points.");
    }
    grade_mut(s, c).curves.insert(name, pts);
    tidy(s, c);
    Ok(json!({}))
}

fn grade_reset(s: &mut Session, p: &Value) -> Result<Value> {
    for c in picture_clips(s, p)? {
        s.project.seq.clip_mut(c).unwrap().grade = None;
    }
    Ok(json!({}))
}

fn grade_json(gp: &GP, g: Option<&Grade>) -> Value {
    json!({ "key": gp.key, "section": gp.section, "title": gp.title, "min": gp.min, "max": gp.max, "default": gp.default, "value": g.map_or(gp.default, |g| g.value(gp.key)) })
}

fn grade_inspect(s: &mut Session, p: &Value) -> Result<Value> {
    let g = id(p, "clip").or_else(|| s.selection.first().copied()).and_then(|c| s.project.seq.clip(c)).and_then(|c| c.grade.clone());
    Ok(json!({
        "sections": grade::SECTIONS.iter().map(|(k, t)| json!({"key": k, "title": t, "on": g.as_ref().map_or(true, |g| g.on(k))})).collect::<Vec<_>>(),
        "controls": grade::PARAMS.iter().map(|gp| grade_json(gp, g.as_ref())).collect::<Vec<_>>(),
        "curves": g.as_ref().map(|g| g.curves.clone()),
        "inputLut": g.as_ref().and_then(|g| g.input_lut.clone()),
        "look": g.as_ref().and_then(|g| g.look.clone()),
        "lookAmount": g.as_ref().map_or(100.0, |g| g.look_amount),
    }))
}

fn look_list(_: &mut Session, p: &Value) -> Result<Value> {
    let only = text(p, "folder");
    let mut folders: Vec<&str> = vec![];
    for l in grade::LOOKS {
        if !folders.contains(&l.folder) {
            folders.push(l.folder);
        }
    }
    Ok(json!({
        "folders": folders,
        "presets": grade::LOOKS.iter().filter(|l| only.map_or(true, |f| f.eq_ignore_ascii_case(l.folder))).map(|l| json!({"name": l.name, "folder": l.folder, "description": l.description})).collect::<Vec<_>>(),
    }))
}

fn look_apply(s: &mut Session, p: &Value) -> Result<Value> {
    let name = need(text(p, "name"), "the look's name")?;
    let Some(look) = grade::look(name) else { bail!("There is no look called \"{name}\". Use \"List looks\" to see them.") };
    let list = picture_clips(s, p)?;
    for c in list.iter().copied() {
        let g = grade_mut(s, c);
        let keep = (g.input_lut.clone(), g.look.clone(), g.look_amount);
        *g = Grade::default();
        (g.input_lut, g.look, g.look_amount) = keep;
        for (k, v) in look.values {
            g.values.insert(k.to_string(), *v);
        }
        for (k, pts) in look.curves {
            g.curves.insert(k.to_string(), pts.to_vec());
        }
        // The section a look touches is switched on; the others are left off.
        for (sec, _) in grade::SECTIONS {
            let used = look.values.iter().any(|(k, _)| grade::param(k).map_or(false, |gp| gp.section == *sec)) || (*sec == "curves" && !look.curves.is_empty());
            g.sections.insert(sec.to_string(), used);
        }
    }
    Ok(json!({ "applied": list.len() }))
}

fn look_thumbnails(_: &mut Session, p: &Value) -> Result<Value> {
    if flag(p, "done") != Some(true) {
        bail!("Lara has to draw the picture first. Use this from the app or the command-line tool.");
    }
    Ok(json!({ "path": text(p, "path"), "count": num(p, "count") }))
}

fn grade_section(s: &mut Session, p: &Value) -> Result<Value> {
    let c = picture_clip(s, p)?;
    let sec = need(text(p, "section"), "which section")?;
    if !grade::SECTIONS.iter().any(|(k, _)| *k == sec) {
        bail!("The section must be one of: basic, creative, curves, wheels, hsl, vignette.");
    }
    let g = grade_mut(s, c);
    let on = switch(g.on(sec), p);
    g.sections.insert(sec.to_string(), on);
    Ok(json!({ "on": on }))
}

fn lut_exists(p: &Project, spec: &str) -> bool {
    match spec.split_once(':') {
        Some(("builtin", id)) => grade::builtin_lut(id).is_some(),
        Some(("lib", id)) => p.luts.iter().any(|l| l.id == id),
        _ => false,
    }
}

fn import_text(s: &mut Session, text: &str, name: &str) -> Result<String> {
    let mut lut = grade::parse_lut(text, name).map_err(EditError)?;
    lut.id = format!("l{}", s.project.new_id());
    let id = format!("lib:{}", lut.id);
    s.project.luts.push(lut);
    Ok(id)
}

fn choose_lut(s: &mut Session, p: &Value, look: bool) -> Result<Value> {
    let c = picture_clip(s, p)?;
    let spec = if let Some(t) = text(p, "text") {
        let name = text(p, "path").and_then(|x| x.rsplit(['/', '\\']).next()).map(|n| n.rsplit_once('.').map_or(n, |(a, _)| a)).unwrap_or("Colour table");
        import_text(s, t, name)?
    } else if text(p, "path").is_some() {
        bail!("Lara has to read that file first. Use this from the app or the command-line tool.");
    } else {
        text(p, "lut").unwrap_or("").to_string()
    };
    if !spec.is_empty() && !lut_exists(&s.project, &spec) {
        bail!("There is no colour table \"{spec}\". Use \"List colour tables\" to see them.");
    }
    let amount = num(p, "amount");
    let g = grade_mut(s, c);
    let value = (!spec.is_empty()).then(|| spec.clone());
    if look {
        g.look = value;
        if let Some(a) = amount {
            g.look_amount = a.clamp(0.0, 100.0);
        }
    } else {
        g.input_lut = value;
    }
    tidy(s, c);
    Ok(json!({ "lut": spec }))
}

fn set_input_lut(s: &mut Session, p: &Value) -> Result<Value> {
    choose_lut(s, p, false)
}
fn set_look(s: &mut Session, p: &Value) -> Result<Value> {
    choose_lut(s, p, true)
}

fn apply_match(s: &mut Session, p: &Value) -> Result<Value> {
    let c = picture_clip(s, p)?;
    let Some(m) = p.get("matched").and_then(Value::as_object) else { bail!("Lara has to compare the two pictures first. Use this from the app or the command-line tool.") };
    let g = grade_mut(s, c);
    for (k, v) in m {
        if let (Some(gp), Some(x)) = (grade::param(k), v.as_f64()) {
            g.values.insert(k.clone(), x.clamp(gp.min, gp.max));
        }
    }
    g.sections.insert("basic".into(), true);
    Ok(json!({ "matched": m, "faceDetection": false }))
}

fn export_cube(s: &mut Session, p: &Value) -> Result<Value> {
    let c = id(p, "clip").or_else(|| s.selection.first().copied()).ok_or_else(|| EditError("Select a clip first.".into()))?;
    if s.project.seq.clip(c).map_or(true, |c| c.grade.is_none()) {
        bail!("This clip has no colour grade to save.");
    }
    let path = need(text(p, "path"), "where to save it")?;
    let Some(t) = text(p, "text") else { bail!("Lara has to build the table first. Use this from the app or the command-line tool.") };
    Ok(json!({ "path": path, "text": t }))
}

// ---- colour tables -------------------------------------------------------------------------

fn lut_import(s: &mut Session, p: &Value) -> Result<Value> {
    let path = need(text(p, "path"), "the file")?;
    let Some(t) = text(p, "text") else { bail!("Lara has to read that file first. Use this from the app or the command-line tool.") };
    let name = text(p, "name").map(str::to_string).unwrap_or_else(|| {
        let n = path.rsplit(['/', '\\']).next().unwrap_or(path);
        n.rsplit_once('.').map_or(n, |(a, _)| a).to_string()
    });
    let id = import_text(s, t, &name)?;
    Ok(json!({ "id": id }))
}

fn lut_list(s: &mut Session, _: &Value) -> Result<Value> {
    let mut all: Vec<Value> = grade::BUILTIN_LUTS.iter().map(|(id, name)| json!({"id": format!("builtin:{id}"), "name": name, "builtin": true})).collect();
    all.extend(s.project.luts.iter().map(|l| json!({"id": format!("lib:{}", l.id), "name": l.name, "size": l.size, "builtin": false})));
    Ok(json!({ "luts": all }))
}

fn lut_remove(s: &mut Session, p: &Value) -> Result<Value> {
    let spec = need(text(p, "id"), "which table")?.to_string();
    let Some(id) = spec.strip_prefix("lib:") else { bail!("Only tables you brought in can be removed (lib:<id>).") };
    if !s.project.luts.iter().any(|l| l.id == id) {
        bail!("There is no such colour table in this project.");
    }
    let users: Vec<Id> = s.project.seq.clips().filter(|c| c.grade.as_ref().map_or(false, |g| g.input_lut.as_deref() == Some(&spec) || g.look.as_deref() == Some(&spec))).map(|c| c.id).collect();
    if !users.is_empty() {
        if !flag(p, "force").unwrap_or(false) {
            bail!("{} clip{} use this table. Remove it from them first, or say force.", users.len(), if users.len() == 1 { "" } else { "s" });
        }
        for c in users {
            if let Some(g) = s.project.seq.clip_mut(c).unwrap().grade.as_mut() {
                if g.input_lut.as_deref() == Some(&spec) { g.input_lut = None; }
                if g.look.as_deref() == Some(&spec) { g.look = None; }
            }
            tidy(s, c);
        }
    }
    s.project.luts.retain(|l| l.id != id);
    Ok(json!({}))
}

fn find_lut(p: &Project, spec: &str) -> Result<LutEntry> {
    match spec.split_once(':') {
        Some(("builtin", id)) => grade::builtin_lut(id).ok_or_else(|| EditError("There is no such built-in table.".into())),
        Some(("lib", id)) => p.luts.iter().find(|l| l.id == id).cloned().ok_or_else(|| EditError("There is no such colour table in this project.".into())),
        _ => bail!("Say which table: lib:<id> or builtin:<id>."),
    }
}

fn lut_export(s: &mut Session, p: &Value) -> Result<Value> {
    let lut = find_lut(&s.project, need(text(p, "lut"), "which table")?)?;
    let path = need(text(p, "path"), "where to save it")?;
    let t = match text(p, "format").unwrap_or("cube") {
        "cube" => grade::lut_to_cube(&lut),
        "3dl" => grade::lut_to_3dl(&lut),
        o => bail!("\"{o}\" is not a file type Lara can write. Use cube or 3dl."),
    };
    Ok(json!({ "path": path, "text": t }))
}

// ---- colour spaces, scopes -----------------------------------------------------------------

fn spaces(s: &mut Session, p: &Value) -> Result<Value> {
    let Some(list) = p.get("spaces") else { bail!("Lara has to look the list up first. Use this from the app or the command-line tool.") };
    Ok(json!({ "spaces": list, "working": s.project.working_space }))
}

pub(super) fn set_working_space(s: &mut Session, p: &Value) -> Result<Value> {
    let sp = need(text(p, "space"), "which space")?;
    if !grade::SPACE_IDS.contains(&sp) {
        bail!("\"{sp}\" is not a colour space Lara knows. Use \"List colour spaces\".");
    }
    s.project.working_space = sp.to_string();
    Ok(json!({}))
}

fn media_space(s: &mut Session, p: &Value) -> Result<Value> {
    let m = need(id(p, "media"), "which file")?;
    let sp = need(text(p, "space"), "which space")?.to_string();
    if !grade::SPACE_IDS.contains(&sp.as_str()) {
        bail!("\"{sp}\" is not a colour space Lara knows. Use \"List colour spaces\".");
    }
    match s.project.media.iter_mut().find(|x| x.id == m) {
        Some(x) => x.color_space = sp,
        None => bail!("That file is not in the library."),
    }
    Ok(json!({}))
}

fn scopes_read(_: &mut Session, p: &Value) -> Result<Value> {
    match p.get("data") {
        Some(d) => Ok(d.clone()),
        None => bail!("Lara has to look at the picture first. Use this from the app or the command-line tool."),
    }
}

// ---- saved colours -------------------------------------------------------------------------

fn hex(c: &str) -> Result<String> {
    let t = c.trim().trim_start_matches('#');
    let ok = (t.len() == 6 || t.len() == 3) && t.chars().all(|x| x.is_ascii_hexdigit());
    if !ok {
        bail!("\"{c}\" is not a colour. Write it like #FF8800.");
    }
    Ok(format!("#{}", t.to_uppercase()))
}

fn color_add(s: &mut Session, p: &Value) -> Result<Value> {
    let c = hex(need(text(p, "color"), "a colour")?)?;
    if s.project.custom_colors.iter().any(|(x, _)| *x == c) {
        bail!("That colour is already saved.");
    }
    s.project.custom_colors.push((c.clone(), text(p, "name").unwrap_or("").to_string()));
    Ok(json!({ "color": c }))
}

fn color_update(s: &mut Session, p: &Value) -> Result<Value> {
    let c = hex(need(text(p, "color"), "a colour")?)?;
    let new = text(p, "replacement").map(hex).transpose()?;
    let Some(i) = s.project.custom_colors.iter().position(|(x, _)| *x == c) else { bail!("That colour is not in the palette.") };
    if let Some(n) = &new {
        if *n != c && s.project.custom_colors.iter().any(|(x, _)| x == n) {
            bail!("The new colour is already saved.");
        }
    }
    let entry = &mut s.project.custom_colors[i];
    if let Some(n) = new {
        entry.0 = n;
    }
    if let Some(name) = text(p, "name") {
        entry.1 = name.to_string();
    }
    Ok(json!({}))
}

fn color_remove(s: &mut Session, p: &Value) -> Result<Value> {
    let c = hex(need(text(p, "color"), "a colour")?)?;
    let before = s.project.custom_colors.len();
    s.project.custom_colors.retain(|(x, _)| *x != c);
    if s.project.custom_colors.len() == before {
        bail!("That colour is not in the palette.");
    }
    Ok(json!({}))
}

// ---- labels --------------------------------------------------------------------------------

const LABEL_COLOURS: &[&str] = &["violet", "iris", "caribbean", "lavender", "cerulean", "forest", "rose", "mango", "purple", "blue", "teal", "magenta", "tan", "green", "brown", "yellow"];

fn label_set(s: &mut Session, p: &Value) -> Result<Value> {
    let c = need(text(p, "color"), "a label colour")?.to_lowercase();
    if !LABEL_COLOURS.contains(&c.as_str()) {
        bail!("\"{c}\" is not a label colour. Choose one of: {}.", LABEL_COLOURS.join(", "));
    }
    let t = need(text(p, "text"), "what it means")?.trim().to_string();
    if t.is_empty() { s.project.label_names.remove(&c); } else { s.project.label_names.insert(c, t); }
    Ok(json!({}))
}

fn label_presets(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({ "current": s.project.label_names, "presets": s.project.label_presets.keys().collect::<Vec<_>>() }))
}

fn label_apply(s: &mut Session, p: &Value) -> Result<Value> {
    let n = need(text(p, "name"), "which set")?;
    let Some(set) = s.project.label_presets.get(n).cloned() else { bail!("There is no label set called \"{n}\".") };
    s.project.label_names = set;
    Ok(json!({}))
}

fn label_import(s: &mut Session, p: &Value) -> Result<Value> {
    let path = need(text(p, "path"), "the file")?;
    let Some(t) = text(p, "text") else { bail!("Lara has to read that file first. Use this from the app or the command-line tool.") };
    let v: Value = serde_json::from_str(t).map_err(|_| EditError("This is not a Lara label set file.".into()))?;
    let name = v.get("name").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| path.rsplit(['/', '\\']).next().unwrap_or("Labels").trim_end_matches(".json").to_string());
    let Some(map) = v.get("labels").and_then(Value::as_object) else { bail!("This is not a Lara label set file.") };
    let mut set = BTreeMap::new();
    for (k, x) in map {
        if let (true, Some(t)) = (LABEL_COLOURS.contains(&k.as_str()), x.as_str()) {
            set.insert(k.clone(), t.to_string());
        }
    }
    s.project.label_presets.insert(name.clone(), set.clone());
    s.project.label_names = set;
    Ok(json!({ "name": name }))
}

fn label_export(s: &mut Session, p: &Value) -> Result<Value> {
    let path = need(text(p, "path"), "where to save it")?;
    let name = text(p, "name").unwrap_or("Labels");
    let t = serde_json::to_string_pretty(&json!({ "lara": "labels", "name": name, "labels": s.project.label_names })).unwrap_or_default();
    Ok(json!({ "path": path, "text": t }))
}

fn label_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let n = need(text(p, "name"), "which set")?;
    if s.project.label_presets.remove(n).is_none() {
        bail!("There is no label set called \"{n}\".");
    }
    Ok(json!({}))
}

// ---- saved effect settings -----------------------------------------------------------------

fn preset_list(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({ "presets": s.project.effect_presets.iter().map(|(n, x)| json!({"name": n, "description": x.description, "effects": x.effects.len(), "audio": x.audio})).collect::<Vec<_>>() }))
}

fn preset_save(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = id(p, "clip").or_else(|| s.selection.first().copied()).ok_or_else(|| EditError("Select a clip first.".into()))?;
    let name = need(text(p, "name"), "a name")?.trim().to_string();
    if name.is_empty() {
        bail!("Give the saved settings a name.");
    }
    let Some((ti, _)) = s.project.seq.find(cid) else { bail!("That clip is no longer on the timeline.") };
    let audio = s.project.seq.tracks[ti].kind == TrackKind::Audio;
    let clip = s.project.seq.clip(cid).unwrap();
    let wanted: Option<Vec<usize>> = p.get("effects").and_then(|v| if let Some(t) = v.as_str() { serde_json::from_str(t).ok() } else { serde_json::from_value(v.clone()).ok() });
    let mut effects: Vec<crate::model::Effect> = clip
        .effects
        .iter()
        .enumerate()
        .filter(|(i, _)| wanted.as_ref().map_or(true, |w| w.contains(i)))
        .map(|(_, e)| e.clone())
        .collect();
    if effects.is_empty() {
        bail!("This clip has no effects to save.");
    }
    let keyframes = text(p, "keyframes").unwrap_or("none").to_string();
    if keyframes == "none" {
        effects.iter_mut().for_each(|e| e.keys.clear());
    }
    s.project.effect_presets.insert(name.clone(), EffectPreset { description: text(p, "description").unwrap_or("").to_string(), effects, keyframes, audio });
    Ok(json!({ "name": name }))
}

fn preset_apply(s: &mut Session, p: &Value) -> Result<Value> {
    let name = need(text(p, "preset"), "which saved settings")?;
    let Some(pre) = s.project.effect_presets.get(name).cloned() else { bail!("There are no saved effect settings called \"{name}\".") };
    let list = targets(s, p)?;
    for c in &list {
        let (ti, _) = s.project.seq.find(*c).unwrap();
        unlocked(&s.project.seq, ti)?;
        if (s.project.seq.tracks[ti].kind == TrackKind::Audio) != pre.audio {
            bail!("\"{name}\" is for {} clips.", if pre.audio { "sound" } else { "picture" });
        }
    }
    for c in &list {
        for e in &pre.effects {
            let mut e = e.clone();
            e.id = s.project.new_id();
            s.project.seq.clip_mut(*c).unwrap().effects.push(e);
        }
    }
    Ok(json!({ "applied": list.len() }))
}

fn preset_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let n = need(text(p, "name"), "which saved settings")?;
    if s.project.effect_presets.remove(n).is_none() {
        bail!("There are no saved effect settings called \"{n}\".");
    }
    Ok(json!({}))
}

fn preset_rename(s: &mut Session, p: &Value) -> Result<Value> {
    let (n, to) = (need(text(p, "name"), "which saved settings")?, need(text(p, "to"), "the new name")?.trim().to_string());
    if to.is_empty() || (to != n && s.project.effect_presets.contains_key(&to)) {
        bail!("Choose a new name that is not empty and not already used.");
    }
    let Some(x) = s.project.effect_presets.remove(n) else { bail!("There are no saved effect settings called \"{n}\".") };
    s.project.effect_presets.insert(to, x);
    Ok(json!({}))
}

fn preset_export(s: &mut Session, p: &Value) -> Result<Value> {
    let path = need(text(p, "path"), "where to save it")?;
    let only: Option<Vec<String>> = p.get("names").and_then(|v| if let Some(t) = v.as_str() { serde_json::from_str(t).ok() } else { serde_json::from_value(v.clone()).ok() });
    let chosen: BTreeMap<&String, &EffectPreset> = s.project.effect_presets.iter().filter(|(n, _)| only.as_ref().map_or(true, |o| o.contains(n))).collect();
    if chosen.is_empty() {
        bail!("There are no saved effect settings to export.");
    }
    let t = serde_json::to_string_pretty(&json!({ "lara": "effect-presets", "presets": chosen })).unwrap_or_default();
    Ok(json!({ "path": path, "text": t, "count": chosen.len() }))
}

fn preset_import(s: &mut Session, p: &Value) -> Result<Value> {
    let _ = need(text(p, "path"), "the file")?;
    let Some(t) = text(p, "text") else { bail!("Lara has to read that file first. Use this from the app or the command-line tool.") };
    let v: Value = serde_json::from_str(t).map_err(|_| EditError("This is not a Lara effect settings file.".into()))?;
    let Some(map) = v.get("presets").and_then(Value::as_object) else { bail!("This is not a Lara effect settings file.") };
    let mut n = 0;
    for (name, x) in map {
        let mut pre: EffectPreset = serde_json::from_value(x.clone()).map_err(|_| EditError("This file has damaged effect settings.".into()))?;
        for e in &mut pre.effects {
            e.id = s.project.new_id();
        }
        s.project.effect_presets.insert(name.clone(), pre);
        n += 1;
    }
    Ok(json!({ "imported": n }))
}

fn preset_scan(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({ "count": s.project.effect_presets.len() }))
}
