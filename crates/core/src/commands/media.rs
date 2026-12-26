//! Keeping the project's files in order: finding the ones that went missing, linking them again, setting
//! files aside, and small stand-in files (proxies) for smooth editing. The engine never looks at the disk;
//! Lara's app and command-line tool fill in what is on it first.

use super::*;
use std::collections::BTreeMap;

pub const PRESETS: &[(&str, &str, &str, f64)] = &[
    // id, title, kind, size of the picture compared with the original
    ("prores_proxy_quarter", "ProRes Proxy, quarter size", "prores", 0.25),
    ("prores_proxy_half", "ProRes Proxy, half size", "prores", 0.5),
    ("prores_lt_half", "ProRes LT, half size", "prores_lt", 0.5),
    ("h264_quarter", "H.264, quarter size", "h264", 0.25),
    ("h264_half", "H.264, half size", "h264", 0.5),
];

pub static MEDIA: &[Command] = &[
    cmd!("media.status", "Check the files", "Files", "", false, status, "Whether each file is there, set aside, changed on disk, and whether it has a proxy. Lara looks at the disk first.", [opt("item", "media", "One file. Leave out for all."), opt("present", "text", "Filled in by Lara.")]),
    cmd!("media.find-missing", "Find missing files", "Files", "", false, find_missing, "The files the project uses that are no longer where they were.", [opt("present", "text", "Filled in by Lara.")]),
    cmd!("media.link-media", "Link missing files again", "Files", "", false, link_media, "Show the missing files so each can be found again. Use media.relink or media.auto-relink to do it.", [opt("present", "text", "Filled in by Lara.")]),
    cmd!("media.relink", "Point a file at another place", "Files", "", true, relink, "Link a missing file to where it is now. Lara checks it is the same footage unless forced.", [
        req("item", "media", "Which file."), req("path", "text", "Where it is now."), opt("force", "bool", "Skip the checks."), opt("relinkOthers", "bool", "Also link other missing files that are in the same folder. Default true."),
        opt("alignTimecode", "bool", "Move the clips so the same moment stays in place when the timecodes differ."), opt("match", "text", "What has to agree: {fileName, extension, duration, mediaStart}. Default duration."), opt("info", "text", "Filled in by Lara."), opt("others", "text", "Filled in by Lara.")]),
    cmd!("media.auto-relink", "Find and relink missing files", "Files", "", true, auto_relink, "Link every missing file again, by changing the start of their paths, or by looking through a folder.", [
        opt("from", "text", "The start of the old paths."), opt("to", "text", "What it is now."), opt("folder", "text", "Or a folder to look through, with its folders."), opt("match", "text", "What has to agree: {fileName, extension, duration, mediaStart}."), opt("found", "text", "Filled in by Lara.")]),
    cmd!("media.search", "Look for a file in a folder", "Files", "", false, search, "Find files by name in a folder and the folders inside it.", [req("folder", "text", "Where to look."), opt("item", "media", "The file whose name to look for. Leave out for all missing files."), opt("exactName", "bool", "The whole name has to agree (default) or just the start."), opt("results", "text", "Filled in by Lara.")]),
    cmd!("media.make-offline", "Set files aside", "Files", "", true, make_offline, "Mark files as offline: clips keep their place but show that the file is not there. Optionally move the files to the recycle bin.", [opt("items", "text", "Which files (a list). Default the chosen ones."), opt("deleteFiles", "bool", "Also move the files to the recycle bin.")]),
    cmd!("media.offline-all", "Set every missing file aside", "Files", "", true, offline_all, "Mark every missing file offline.", [opt("present", "text", "Filled in by Lara.")]),
    cmd!("media.refresh-changed", "Pick up changed files", "Files", "", true, refresh, "Read again the files that were changed on disk since they were brought in.", [opt("present", "text", "Filled in by Lara."), opt("infos", "text", "Filled in by Lara.")]),
    cmd!("media.replace-footage", "Replace a file with another", "Files", "", true, replace, "Use another file in place of one, keeping every clip where it is. The new one has to be long enough.", [req("item", "media", "Which file."), req("path", "text", "The new file."), opt("info", "text", "Filled in by Lara.")]),
    cmd!("media.create-proxies", "Make small stand-in files", "Files", "", true, create_proxies, "Make light copies of video files for smooth editing. They take as long as it takes to convert the video.", [
        opt("items", "text", "Which files. Default the chosen ones, or every video without a proxy."), opt("preset", "choice:prores_proxy_quarter|prores_proxy_half|prores_lt_half|h264_quarter|h264_half", "Default h264_half."), opt("destination", "text", "Folder for them."),
        opt("attach", "bool", "Use them as the files' proxies when done (default)."), opt("wait", "bool", "Wait for them to finish."), opt("cacheDir", "text", "Filled in by Lara."), opt("made", "text", "Filled in by Lara.")]),
    cmd!("media.attach-proxies", "Use stand-in files you already have", "Files", "", true, attach, "Tell Lara which existing files are the proxies of files in the library.", [
        opt("item", "media", "One file."), opt("path", "text", "Its proxy."), opt("items", "text", "Several files (a list)."), opt("paths", "text", "Their proxies, in the same order."), opt("force", "bool", "Skip the length check."), opt("infos", "text", "Filled in by Lara.")]),
    cmd!("media.detach-proxies", "Stop using stand-in files", "Files", "", true, detach, "Forget the proxies of files. The proxy files stay on disk.", [opt("items", "text", "Which files. Default the chosen ones, or all.")]),
    cmd!("media.reconnect-full-res", "Find the original of a proxy again", "Files", "", true, reconnect, "Point a file back at its full-size original after it went missing.", [req("item", "media", "Which file."), req("path", "text", "The original."), opt("info", "text", "Filled in by Lara.")]),
    cmd!("media.toggle-proxies", "Play proxies or originals", "Files", "", true, toggle, "While on, files that have proxies play from them in the preview. Exports always use the originals.", [opt("enabled", "bool", "Leave out to switch.")]),
    cmd!("media.proxy-presets", "List proxy presets", "Files", "", false, proxy_presets, "The kinds of stand-in file Lara can make.", []),
    cmd!("project.ingest-settings", "What happens to files brought in", "Files", "", true, ingest, "Copy files into a folder, convert them, or make proxies as they are brought in.", [
        opt("enabled", "bool", "Switch it on or off."), opt("action", "choice:copy|transcode|createProxies|copyAndCreateProxies", "What to do."), opt("destination", "text", "Folder for copies and proxies."), opt("preset", "choice:prores_proxy_quarter|prores_proxy_half|prores_lt_half|h264_quarter|h264_half", "The proxy kind.")]),
];

// ---- what is on disk ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Disk {
    exists: bool,
    size: u64,
    modified: u64,
}

fn disk(p: &Value) -> Option<BTreeMap<Id, Disk>> {
    let v = match p.get("present")? {
        Value::String(t) => serde_json::from_str::<Value>(t).ok()?,
        v => v.clone(),
    };
    let o = v.as_object()?;
    Some(o.iter().filter_map(|(k, x)| Some((k.parse::<Id>().ok()?, Disk { exists: x.get("exists")?.as_bool()?, size: x.get("size").and_then(Value::as_u64).unwrap_or(0), modified: x.get("modified").and_then(Value::as_u64).unwrap_or(0) }))).collect())
}

fn need_disk(p: &Value) -> Result<BTreeMap<Id, Disk>> {
    disk(p).ok_or_else(|| EditError("Lara has to look at the files first. Use this from the app or the command-line tool.".into()))
}

fn state(m: &Media, d: &BTreeMap<Id, Disk>) -> &'static str {
    match d.get(&m.id) {
        _ if m.offline => "offline",
        Some(x) if !x.exists => "missing",
        Some(x) if m.stamp.map_or(false, |(size, when)| (size, when) != (x.size, x.modified)) => "changed",
        Some(_) => "online",
        None => "unknown",
    }
}

fn proxy_state(m: &Media, p: &Value) -> Value {
    let Some(path) = &m.proxy else { return Value::Null };
    let there = p.get("proxiesPresent").and_then(|v| v.get(m.id.to_string())).and_then(Value::as_bool);
    json!({ "path": path, "found": there })
}

fn status_row(m: &Media, d: &BTreeMap<Id, Disk>, p: &Value) -> Value {
    json!({ "id": m.id, "name": m.name, "path": m.path, "status": state(m, d), "proxy": proxy_state(m, p), "usedByClips": 0 })
}

fn status(s: &mut Session, p: &Value) -> Result<Value> {
    let d = need_disk(p)?;
    let list: Vec<&Media> = match id(p, "item") {
        Some(i) => vec![s.project.media(i).ok_or_else(|| EditError("That file is not in the library.".into()))?],
        None => s.project.media.iter().collect(),
    };
    let rows: Vec<Value> = list.iter().map(|m| {
        let mut r = status_row(m, &d, p);
        r["usedByClips"] = json!(s.project.seq.clips().filter(|c| c.media == Some(m.id)).count());
        r
    }).collect();
    let count = |st: &str| rows.iter().filter(|r| r["status"] == st).count();
    Ok(json!({ "files": rows, "online": count("online"), "missing": count("missing"), "offline": count("offline"), "changed": count("changed") }))
}

fn missing_rows(s: &Session, p: &Value) -> Result<Vec<Value>> {
    let d = need_disk(p)?;
    Ok(s.project.media.iter().filter(|m| state(m, &d) == "missing").map(|m| {
        let mut r = status_row(m, &d, p);
        r["usedByClips"] = json!(s.project.seq.clips().filter(|c| c.media == Some(m.id)).count());
        r
    }).collect())
}

fn find_missing(s: &mut Session, p: &Value) -> Result<Value> {
    let rows = missing_rows(s, p)?;
    Ok(json!({ "count": rows.len(), "missing": rows }))
}

fn link_media(s: &mut Session, p: &Value) -> Result<Value> {
    let rows = missing_rows(s, p)?;
    Ok(json!({ "count": rows.len(), "missing": rows, "hint": "Use media.relink for one file, or media.auto-relink to change a folder or look through one." }))
}

// ---- linking again -----------------------------------------------------------------------------

struct Match {
    file_name: bool,
    extension: bool,
    duration: bool,
    media_start: bool,
}

fn match_opts(p: &Value) -> Result<Match> {
    let v = match p.get("match") {
        Some(Value::String(t)) => serde_json::from_str::<Value>(t).map_err(|_| EditError("match is {fileName, extension, duration, mediaStart}.".into()))?,
        Some(v) => v.clone(),
        None => json!({}),
    };
    for k in ["clipId", "metadata"] {
        if v.get(k).and_then(Value::as_bool) == Some(true) {
            bail!("Lara's files carry no clip number or notes of their own, so \"{k}\" cannot be compared.");
        }
    }
    let get = |k: &str, d: bool| v.get(k).and_then(Value::as_bool).unwrap_or(d);
    Ok(Match { file_name: get("fileName", false), extension: get("extension", false), duration: get("duration", true), media_start: get("mediaStart", false) })
}

fn stem(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |(a, _)| a).to_lowercase()
}

fn ext(path: &str) -> String {
    path.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

fn info_of(p: &Value, k: &str) -> Option<Value> {
    match p.get(k)? {
        Value::String(t) => serde_json::from_str(t).ok(),
        v => Some(v.clone()),
    }
}

/// How much of a file the timeline uses, as the furthest point of it that plays.
fn extent(s: &Session, m: Id) -> Tick {
    s.project.seq.clips().filter(|c| c.media == Some(m)).map(|c| c.src_in + c.src_len(c.dur)).max().unwrap_or(0)
}

/// Is this file fit to stand in for the one in the library?
fn acceptable(s: &Session, m: &Media, path: &str, info: &Value, opts: &Match, force: bool) -> std::result::Result<(), String> {
    let kind = info.get("kind").and_then(Value::as_str).unwrap_or("");
    let want = match m.kind { MediaKind::Video => "video", MediaKind::Audio => "audio", MediaKind::Image => "image" };
    if kind != want {
        return Err(format!("\"{}\" is a {kind} file, but \"{}\" is {want}.", path, m.name));
    }
    if force {
        return Ok(());
    }
    if opts.file_name && stem(path) != stem(&m.path) {
        return Err(format!("The file is called {}, not {}.", stem(path), stem(&m.path)));
    }
    if opts.extension && ext(path) != ext(&m.path) {
        return Err(format!("The file ends in .{}, not .{}.", ext(path), ext(&m.path)));
    }
    let dur = info.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
    if m.kind != MediaKind::Image {
        if opts.duration && (dur - to_secs(m.duration)).abs() > 0.1 {
            return Err(format!("It is {dur:.2} s long, but the original is {:.2} s.", to_secs(m.duration)));
        }
        if secs(dur) < extent(s, m.id) {
            return Err(format!("The timeline uses {:.2} s of it, but it is only {dur:.2} s long.", to_secs(extent(s, m.id))));
        }
    }
    if opts.media_start {
        let (a, b) = (m.start, info.get("timecode").and_then(Value::as_f64));
        if a.is_none() || b.is_none() || (a.unwrap() - b.unwrap()).abs() > 0.05 {
            return Err("The timecode does not agree.".into());
        }
    }
    if m.has_audio && !info.get("hasAudio").and_then(Value::as_bool).unwrap_or(false) {
        return Err("It has no sound, but the original does.".into());
    }
    Ok(())
}

fn point_at(m: &mut Media, path: &str, info: &Value) {
    m.path = path.to_string();
    m.offline = false;
    if m.kind != MediaKind::Image {
        m.duration = secs(info.get("duration").and_then(Value::as_f64).unwrap_or(0.0));
    }
    m.width = info.get("width").and_then(Value::as_u64).unwrap_or(m.width as u64) as u32;
    m.height = info.get("height").and_then(Value::as_u64).unwrap_or(m.height as u64) as u32;
    if let Some(f) = info.get("fps").and_then(Value::as_f64) {
        m.fps = fps_from(f.clamp(1.0, 240.0));
    }
    m.has_video = info.get("hasVideo").and_then(Value::as_bool).unwrap_or(m.has_video);
    m.has_audio = info.get("hasAudio").and_then(Value::as_bool).unwrap_or(m.has_audio);
    m.start = info.get("timecode").and_then(Value::as_f64);
    m.stamp = match (info.get("size").and_then(Value::as_u64), info.get("modified").and_then(Value::as_u64)) { (Some(a), Some(b)) => Some((a, b)), _ => None };
}

fn media_of(s: &Session, i: Id) -> Result<Media> {
    s.project.media(i).cloned().ok_or_else(|| EditError("That file is not in the library.".into()))
}

fn relink_one(s: &mut Session, item: Id, path: &str, info: &Value, opts: &Match, force: bool, align: bool) -> Result<()> {
    let old = media_of(s, item)?;
    acceptable(s, &old, path, info, opts, force).map_err(|e| EditError(format!("\"{}\": {e}", old.name)))?;
    let shift = if align {
        match (old.start, info.get("timecode").and_then(Value::as_f64)) {
            (Some(a), Some(b)) => Some(a - b),
            _ => bail!("Both files need a timecode to line the clips up by it."),
        }
    } else {
        None
    };
    point_at(s.project.media.iter_mut().find(|m| m.id == item).unwrap(), path, info);
    if let Some(d) = shift {
        for tr in &mut s.project.seq.tracks {
            for c in tr.clips.iter_mut().filter(|c| c.media == Some(item)) {
                c.src_in = (c.src_in + secs(d)).max(0);
            }
        }
    }
    Ok(())
}

fn relink(s: &mut Session, p: &Value) -> Result<Value> {
    let item = need(id(p, "item"), "which file")?;
    let path = need(text(p, "path"), "where it is now")?.to_string();
    let Some(info) = info_of(p, "info") else { bail!("Lara has to read the new file first. Use this from the app or the command-line tool.") };
    let (opts, force) = (match_opts(p)?, flag(p, "force") == Some(true));
    relink_one(s, item, &path, &info, &opts, force, flag(p, "alignTimecode") == Some(true))?;
    let mut others_done = vec![];
    let mut others_skipped = vec![];
    if flag(p, "relinkOthers") != Some(false) {
        if let Some(Value::Object(list)) = info_of(p, "others") {
            for (k, v) in list {
                let Ok(oid) = k.parse::<Id>() else { continue };
                if oid == item || s.project.media(oid).is_none() {
                    continue;
                }
                let (Some(op), Some(oi)) = (v.get("path").and_then(Value::as_str), v.get("info")) else { continue };
                match relink_one(s, oid, op, oi, &opts, false, false) {
                    Ok(()) => others_done.push(oid),
                    Err(e) => others_skipped.push(json!({ "item": oid, "why": e.0 })),
                }
            }
        }
    }
    Ok(json!({ "item": item, "alsoLinked": others_done, "notLinked": others_skipped }))
}

fn auto_relink(s: &mut Session, p: &Value) -> Result<Value> {
    let opts = match_opts(p)?;
    if text(p, "from").is_none() && text(p, "folder").is_none() {
        bail!("Say how to find them: from and to, or folder.");
    }
    if text(p, "from").is_some() && text(p, "to").is_none() {
        bail!("Say what the start of the paths is now: to.");
    }
    let Some(Value::Object(found)) = info_of(p, "found") else { bail!("Lara has to look for the files first. Use this from the app or the command-line tool.") };
    let (mut done, mut failed) = (vec![], vec![]);
    for (k, v) in found {
        let Ok(item) = k.parse::<Id>() else { continue };
        let Some(m) = s.project.media(item).cloned() else { continue };
        let (Some(path), Some(info)) = (v.get("path").and_then(Value::as_str), v.get("info")) else {
            failed.push(json!({ "item": item, "name": m.name, "why": "Nothing was found." }));
            continue;
        };
        match relink_one(s, item, path, info, &opts, false, false) {
            Ok(()) => done.push(json!({ "item": item, "name": m.name, "path": path })),
            Err(e) => failed.push(json!({ "item": item, "name": m.name, "why": e.0 })),
        }
    }
    Ok(json!({ "linked": done.len(), "notLinked": failed.len(), "files": done, "failed": failed }))
}

/// The files that need looking for: the ones the folder or prefix search is for.
pub fn lost_files(s: &Session, present: &Value) -> Vec<Id> {
    let d = disk(&json!({ "present": present })).unwrap_or_default();
    s.project.media.iter().filter(|m| state(m, &d) == "missing").map(|m| m.id).collect()
}

fn search(s: &mut Session, p: &Value) -> Result<Value> {
    let folder = need(text(p, "folder"), "where to look")?;
    if folder.trim().is_empty() {
        bail!("Say where to look.");
    }
    if let Some(i) = id(p, "item") {
        media_of(s, i)?;
    }
    let results = info_of(p, "results").ok_or_else(|| EditError("Lara has to look through the folder first. Use this from the app or the command-line tool.".into()))?;
    Ok(json!({ "folder": folder, "results": results }))
}

fn chosen_files(s: &Session, p: &Value) -> Result<Vec<Id>> {
    let list: Vec<Id> = match p.get("items") {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_u64).collect(),
        Some(Value::String(t)) => serde_json::from_str(t).map_err(|_| EditError("items is a list of file numbers.".into()))?,
        _ => s.lib_sel.iter().copied().filter(|i| s.project.media(*i).is_some()).collect(),
    };
    for i in &list {
        media_of(s, *i)?;
    }
    Ok(list)
}

fn make_offline(s: &mut Session, p: &Value) -> Result<Value> {
    let list = chosen_files(s, p)?;
    if list.is_empty() {
        bail!("Choose some files first, or say which items.");
    }
    let delete = flag(p, "deleteFiles") == Some(true);
    let mut paths = vec![];
    for i in &list {
        if delete {
            let m = media_of(s, *i)?;
            if s.project.media.iter().any(|o| o.id != m.id && o.path == m.path && !list.contains(&o.id)) {
                bail!("\"{}\" shares its file with another item in the library that is staying.", m.name);
            }
            paths.push(m.path.clone());
        }
    }
    for i in &list {
        s.project.media.iter_mut().find(|m| m.id == *i).unwrap().offline = true;
    }
    paths.sort();
    paths.dedup();
    Ok(json!({ "offline": list.len(), "deleteFiles": paths }))
}

fn offline_all(s: &mut Session, p: &Value) -> Result<Value> {
    let d = need_disk(p)?;
    let lost: Vec<Id> = s.project.media.iter().filter(|m| state(m, &d) == "missing").map(|m| m.id).collect();
    for m in s.project.media.iter_mut().filter(|m| lost.contains(&m.id)) {
        m.offline = true;
    }
    Ok(json!({ "offline": lost.len() }))
}

fn refresh(s: &mut Session, p: &Value) -> Result<Value> {
    let d = need_disk(p)?;
    let changed: Vec<Id> = s.project.media.iter().filter(|m| state(m, &d) == "changed").map(|m| m.id).collect();
    if changed.is_empty() {
        return Ok(json!({ "refreshed": 0 }));
    }
    let Some(Value::Object(infos)) = info_of(p, "infos") else { bail!("Lara has to read the changed files again first. Use this from the app or the command-line tool.") };
    let mut trimmed = vec![];
    let mut done = 0;
    for i in changed {
        let Some(info) = infos.get(&i.to_string()) else { continue };
        let path = s.project.media(i).unwrap().path.clone();
        point_at(s.project.media.iter_mut().find(|m| m.id == i).unwrap(), &path, info);
        done += 1;
        // Clips that now reach past the end of a shorter file are shortened to fit.
        let limit = s.project.media(i).unwrap().duration;
        for tr in &mut s.project.seq.tracks {
            for c in tr.clips.iter_mut().filter(|c| c.media == Some(i) && c.src_in + c.src_len(c.dur) > limit) {
                let room = (limit - c.src_in).max(0);
                c.dur = (room as f64 / c.speed).floor() as Tick;
                trimmed.push(c.name.clone());
            }
        }
        s.project.seq.tracks.iter_mut().for_each(|t| t.clips.retain(|c| c.dur > 0));
    }
    Ok(json!({ "refreshed": done, "shortened": trimmed, "warnings": if trimmed.is_empty() { vec![] } else { vec![format!("{} clip(s) were shortened because their file got shorter.", trimmed.len())] } }))
}

fn replace(s: &mut Session, p: &Value) -> Result<Value> {
    let item = need(id(p, "item"), "which file")?;
    let path = need(text(p, "path"), "the new file")?.to_string();
    let Some(info) = info_of(p, "info") else { bail!("Lara has to read the new file first. Use this from the app or the command-line tool.") };
    let none = Match { file_name: false, extension: false, duration: false, media_start: false };
    relink_one(s, item, &path, &info, &none, false, false)?;
    Ok(json!({ "item": item }))
}

// ---- proxies -----------------------------------------------------------------------------------

fn preset_of(p: &Value, fallback: &str) -> Result<&'static (&'static str, &'static str, &'static str, f64)> {
    let name = text(p, "preset").unwrap_or(fallback);
    PRESETS.iter().find(|x| x.0 == name).ok_or_else(|| EditError(format!("There is no proxy preset called \"{name}\". Use media.proxy-presets.")))
}

fn proxy_presets(_: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({ "presets": PRESETS.iter().map(|(id_, title, kind, k)| json!({ "id": id_, "title": title, "codec": kind, "size": k })).collect::<Vec<_>>() }))
}

fn create_proxies(s: &mut Session, p: &Value) -> Result<Value> {
    let preset = preset_of(p, &s.project.ingest.preset)?;
    let attach = flag(p, "attach") != Some(false);
    // The files that are done already.
    if let Some(Value::Object(made)) = info_of(p, "made") {
        let mut n = 0;
        for (k, v) in made {
            if let (Ok(i), Some(path)) = (k.parse::<Id>(), v.as_str()) {
                if attach && s.project.media(i).is_some() {
                    s.project.media.iter_mut().find(|m| m.id == i).unwrap().proxy = Some(path.to_string());
                    n += 1;
                }
            }
        }
        if attach && n > 0 {
            s.project.proxies_on = true;
        }
        return Ok(json!({ "made": n, "preset": preset.0 }));
    }
    let list: Vec<Id> = match p.get("items") {
        Some(_) => chosen_files(s, p)?,
        None => {
            let chosen: Vec<Id> = s.lib_sel.iter().copied().filter(|i| s.project.media(*i).is_some()).collect();
            if chosen.is_empty() { s.project.media.iter().filter(|m| m.kind == MediaKind::Video && m.has_video && m.proxy.is_none()).map(|m| m.id).collect() } else { chosen }
        }
    };
    let mut plan = vec![];
    let mut skipped = vec![];
    for i in list {
        let m = media_of(s, i)?;
        if m.kind != MediaKind::Video || !m.has_video {
            skipped.push(json!({ "item": i, "name": m.name, "why": "Only video files get proxies." }));
            continue;
        }
        if m.offline {
            skipped.push(json!({ "item": i, "name": m.name, "why": "The file is set aside (offline)." }));
            continue;
        }
        plan.push(json!({ "item": i, "name": m.name, "source": m.path, "stem": stem(&m.path) }));
    }
    if plan.is_empty() {
        bail!("There is no video here that needs a proxy.");
    }
    let dest = text(p, "destination").map(str::to_string).or_else(|| text(p, "cacheDir").map(|d| format!("{}/proxies", d.trim_end_matches(['/', '\\']))));
    Ok(json!({ "plan": plan, "skipped": skipped, "preset": preset.0, "destination": dest, "attach": attach, "job": null }))
}

fn proxy_ok(s: &Session, m: &Media, info: &Value, force: bool) -> std::result::Result<(), String> {
    let _ = s;
    if !info.get("hasVideo").and_then(Value::as_bool).unwrap_or(false) {
        return Err("The file has no picture.".into());
    }
    let dur = info.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
    if !force && (dur - to_secs(m.duration)).abs() > 0.25 {
        return Err(format!("It is {dur:.2} s long, but the original is {:.2} s. A proxy must be the same length.", to_secs(m.duration)));
    }
    Ok(())
}

fn attach(s: &mut Session, p: &Value) -> Result<Value> {
    let (items, paths): (Vec<Id>, Vec<String>) = match (id(p, "item"), text(p, "path")) {
        (Some(i), Some(path)) => (vec![i], vec![path.to_string()]),
        _ => {
            let items = match p.get("items") { Some(Value::Array(a)) => a.iter().filter_map(Value::as_u64).collect(), Some(Value::String(t)) => serde_json::from_str(t).unwrap_or_default(), _ => vec![] };
            let paths: Vec<String> = match p.get("paths") { Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(), Some(Value::String(t)) => serde_json::from_str(t).unwrap_or_default(), _ => vec![] };
            (items, paths)
        }
    };
    if items.is_empty() || items.len() != paths.len() {
        bail!("Give one file and its proxy (item and path), or lists of the same length (items and paths).");
    }
    let Some(Value::Object(infos)) = info_of(p, "infos") else { bail!("Lara has to read the proxy files first. Use this from the app or the command-line tool.") };
    let force = flag(p, "force") == Some(true);
    // Check all before changing any.
    for (i, path) in items.iter().zip(&paths) {
        let m = media_of(s, *i)?;
        let info = infos.get(path).ok_or_else(|| EditError(format!("Lara could not read {path}.")))?;
        proxy_ok(s, &m, info, force).map_err(|e| EditError(format!("{path}: {e}")))?;
    }
    for (i, path) in items.iter().zip(&paths) {
        s.project.media.iter_mut().find(|m| m.id == *i).unwrap().proxy = Some(path.clone());
    }
    Ok(json!({ "attached": items.len() }))
}

fn detach(s: &mut Session, p: &Value) -> Result<Value> {
    let list: Vec<Id> = match p.get("items") {
        Some(_) => chosen_files(s, p)?,
        None => {
            let c = chosen_files(s, p)?;
            if c.is_empty() { s.project.media.iter().map(|m| m.id).collect() } else { c }
        }
    };
    let mut n = 0;
    for m in s.project.media.iter_mut().filter(|m| list.contains(&m.id)) {
        if m.proxy.take().is_some() {
            n += 1;
        }
    }
    if n == 0 {
        bail!("None of those files has a proxy.");
    }
    if s.project.media.iter().all(|m| m.proxy.is_none()) {
        s.project.proxies_on = false;
    }
    Ok(json!({ "detached": n }))
}

fn reconnect(s: &mut Session, p: &Value) -> Result<Value> {
    let item = need(id(p, "item"), "which file")?;
    let path = need(text(p, "path"), "the original")?.to_string();
    let Some(info) = info_of(p, "info") else { bail!("Lara has to read the file first. Use this from the app or the command-line tool.") };
    let m = media_of(s, item)?;
    if m.proxy.is_none() {
        bail!("\"{}\" has no proxy. Use media.relink for an ordinary missing file.", m.name);
    }
    let opts = Match { file_name: false, extension: false, duration: true, media_start: false };
    relink_one(s, item, &path, &info, &opts, false, false)?;
    Ok(json!({ "item": item }))
}

fn toggle(s: &mut Session, p: &Value) -> Result<Value> {
    let on = flag(p, "enabled").unwrap_or(!s.project.proxies_on);
    if on && s.project.media.iter().all(|m| m.proxy.is_none()) {
        bail!("No file has a proxy yet. Make them first with \"Make small stand-in files\".");
    }
    s.project.proxies_on = on;
    Ok(json!({ "enabled": on }))
}

fn ingest(s: &mut Session, p: &Value) -> Result<Value> {
    let mut i = s.project.ingest.clone();
    if let Some(b) = flag(p, "enabled") { i.enabled = b; }
    if let Some(a) = text(p, "action") {
        if !["copy", "transcode", "createProxies", "copyAndCreateProxies"].contains(&a) {
            bail!("The action must be copy, transcode, createProxies or copyAndCreateProxies.");
        }
        i.action = a.to_string();
    }
    if let Some(d) = text(p, "destination") { i.destination = d.to_string(); }
    if text(p, "preset").is_some() { i.preset = preset_of(p, "h264_half")?.0.to_string(); }
    if i.enabled && ["copy", "transcode", "copyAndCreateProxies"].contains(&i.action.as_str()) && i.destination.trim().is_empty() {
        bail!("Say which folder the copies go to: destination.");
    }
    s.project.ingest = i.clone();
    Ok(json!({ "ingest": i }))
}

/// Read the chosen files again (Lara has read them) and shorten clips that now reach past the end of a shorter file.
pub(super) fn update_metadata(s: &mut Session, p: &Value) -> Result<Value> {
    let list = super::footage::list_arg(p, "items").unwrap_or_else(|| s.lib_sel.clone());
    if list.is_empty() {
        bail!("Choose files in the library first, or name them in items.");
    }
    let Some(Value::Object(infos)) = info_of(p, "infos") else { bail!("Lara has to read the files again first. Use this from the app or the command-line tool.") };
    let mut done = 0;
    let mut trimmed = vec![];
    for i in list {
        if s.project.media(i).is_none() {
            bail!("A file you named is not in the library.");
        }
        let Some(info) = infos.get(&i.to_string()) else { continue };
        let path = s.project.media(i).unwrap().path.clone();
        point_at(s.project.media.iter_mut().find(|m| m.id == i).unwrap(), &path, info);
        done += 1;
        let limit = s.project.media(i).unwrap().duration;
        for tr in &mut s.project.seq.tracks {
            for c in tr.clips.iter_mut().filter(|c| c.media == Some(i) && c.src_in + c.src_len(c.dur) > limit) {
                c.dur = (((limit - c.src_in).max(0)) as f64 / c.speed).floor() as Tick;
                trimmed.push(c.name.clone());
            }
        }
        s.project.seq.tracks.iter_mut().for_each(|t| t.clips.retain(|c| c.dur > 0));
    }
    if done == 0 {
        bail!("None of those files could be read.");
    }
    Ok(json!({ "updated": done, "shortened": trimmed, "warnings": if trimmed.is_empty() { vec![] } else { vec![format!("{} clip(s) were shortened because their file got shorter.", trimmed.len())] } }))
}
