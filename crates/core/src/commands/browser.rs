//! The file browser: looking through folders for files to bring in, picture sequences, and the cache of
//! files Lara makes for itself. The engine never reads a folder; the app and the command-line tool do
//! that first and fill the answer in.

use super::*;

pub static BROWSER: &[Command] = &[
    cmd!("browse.roots", "Places to look in", "Browser", "", false, roots, "Drives, well-known folders, favourites and folders looked at lately.", [opt("places", "text", "Filled in by Lara.")]),
    cmd!("browse.list", "List a folder", "Browser", "", false, list, "The files and folders in a folder, filtered by kind.", [opt("path", "text", "Which folder. Default the one you are in."), opt("fileTypes", "text", "all, video, audio, image, project, caption or a file ending such as mov."), opt("entries", "text", "Filled in by Lara.")]),
    cmd!("browse.navigate", "Go to a folder", "Browser", "", false, navigate, "Go to a folder, back, forward or up.", [opt("path", "text", "The folder."), opt("back", "bool", "Go back."), opt("forward", "bool", "Go forward."), opt("up", "bool", "Go up one folder."), opt("exists", "text", "Filled in by Lara.")]),
    cmd!("browse.select", "Choose files in the browser", "Browser", "", false, select, "Choose which files the next import uses.", [req("paths", "text", "A list of paths.")]),
    cmd!("browse.favorite", "Keep a folder as a favourite", "Browser", "", false, favorite, "Add a folder to the favourites, or take it away.", [opt("path", "text", "The folder. Default the one you are in."), opt("remove", "bool", "Take it away."), opt("exists", "text", "Filled in by Lara.")]),
    cmd!("browse.clear-recent", "Forget recent folders", "Browser", "", false, clear_recent, "Empty the list of folders looked at lately.", []),
    cmd!("browse.settings", "Browser settings", "Browser", "", false, settings, "Which kinds of file show, how they are laid out, and what happens when a picture sequence is brought in. Leave everything out to read them.", [
        opt("fileTypes", "text", "all, video, audio, image, project, caption or a file ending."), opt("view", "choice:list|thumbnails", "How files are shown."), opt("columns", "text", "Columns (a list): Name, Type, Size, Modified."),
        opt("columnWidths", "text", "{column: width}."), opt("importAsImageSequence", "bool", "Treat numbered pictures as one video."), opt("hoverScrub", "bool", "Move the pointer over a picture to look through it."), opt("thumbnailSize", "number", "Picture size, 0.5 to 3.")]),
    cmd!("browse.import", "Bring in files from the browser", "Browser", "", true, import, "Add the chosen files (or the files in a chosen folder) to the library.", [
        opt("paths", "text", "Files or folders (a list). Default the chosen ones."), opt("bin", "number", "The library folder to put them in."), opt("imageSequence", "bool", "Treat numbered pictures as one video."), opt("infos", "text", "Filled in by Lara.")]),
    cmd!("browse.open-in-source", "Look at a file in the source monitor", "Browser", "", true, open_in_source, "Bring a file in if needed and open it in the source monitor.", [opt("path", "text", "The file. Default the first chosen one."), opt("infos", "text", "Filled in by Lara.")]),
    cmd!("browse.probe", "Read a file's details", "Browser", "", false, probe, "Size, length, frame rate and streams of a file on disk.", [req("path", "text", "The file."), opt("info", "text", "Filled in by Lara.")]),
    cmd!("file.import-image-sequence", "Bring in numbered pictures as a video", "File", "", true, import_sequence, "Bring in pictures numbered one after another (frame_0001.png, frame_0002.png...) as one video.", [
        req("path", "text", "Any picture of the sequence."), opt("fps", "number", "Pictures a second. Default the project's rate."), opt("bin", "number", "The library folder to put it in."), opt("siblings", "text", "Filled in by Lara."), opt("infos", "text", "Filled in by Lara.")]),
    cmd!("cache.info", "What Lara keeps for itself", "Browser", "", false, cache_info, "Files Lara made for its own use (stand-in files, spoken text, recordings, speech models) and how much room they take.", [opt("cache", "text", "Filled in by Lara.")]),
    cmd!("cache.clean", "Clear what Lara keeps", "Browser", "", false, cache_clean, "Delete stand-in files and spoken text no clip uses. With all, also the proxies in use, which are then detached.", [opt("all", "bool", "Also remove files that are in use."), opt("cache", "text", "Filled in by Lara.")]),
    cmd!("voice.download-voices", "Add more voices", "Speech", "", false, download_voices, "Lara speaks with the voices your computer has. This opens the place in its settings where more can be added.", [opt("wait", "bool", "Not used."), opt("opened", "bool", "Filled in by Lara.")]),
];

#[derive(Clone, Debug, Default)]
pub struct Nav {
    pub path: String,
    pub back: Vec<String>,
    pub forward: Vec<String>,
    pub selection: Vec<String>,
}

// ---- kinds of file -----------------------------------------------------------------------------

const VIDEO: &[&str] = &["mp4", "mov", "mkv", "avi", "webm", "m4v", "mxf", "mpg", "mpeg", "wmv", "flv", "ts", "mts", "m2ts", "3gp", "ogv"];
const AUDIO: &[&str] = &["mp3", "wav", "aac", "m4a", "flac", "ogg", "opus", "aif", "aiff", "wma"];
const IMAGE: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff", "tga", "exr", "dpx"];
const CAPTION: &[&str] = &["srt", "vtt", "ttml", "dfxp", "scc", "mcc", "stl"];

fn ext_of(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

/// What sort of thing a name is: folder, video, audio, image, project, caption or other.
pub fn kind_of(name: &str, is_dir: bool) -> &'static str {
    if is_dir {
        return "folder";
    }
    let e = ext_of(name);
    if VIDEO.contains(&e.as_str()) { "video" } else if AUDIO.contains(&e.as_str()) { "audio" } else if IMAGE.contains(&e.as_str()) { "image" } else if e == "lara" { "project" } else if CAPTION.contains(&e.as_str()) { "caption" } else { "other" }
}

fn type_ok(kind: &str, name: &str, filter: &str) -> bool {
    match filter {
        "all" | "" => true,
        "video" | "audio" | "image" | "project" | "caption" => kind == filter,
        ext => ext_of(name) == ext.trim_start_matches('.').to_lowercase(),
    }
}

fn check_filter(f: &str) -> Result<()> {
    if f.is_empty() || f.len() > 8 && !["video", "audio", "image", "project", "caption"].contains(&f) {
        bail!("fileTypes is all, video, audio, image, project, caption or a file ending such as mov.");
    }
    Ok(())
}

// ---- picture sequences -------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Seq {
    /// The path with the number written as %04d, for example C:/s/frame_%04d.png.
    pub pattern: String,
    pub start: i64,
    pub count: usize,
    pub first: String,
}

fn split_path(p: &str) -> (String, String) {
    match p.rsplit_once(|c: char| c == '/' || c == '\\') {
        Some((d, n)) => (format!("{}/", d.replace('\\', "/")), n.to_string()),
        None => (String::new(), p.to_string()),
    }
}

/// (folder, text before the number, the number, its digits, the ending) of a numbered picture.
fn numbered(path: &str) -> Option<(String, String, i64, String, String)> {
    let (dir, name) = split_path(path);
    let (stem, ext) = name.rsplit_once('.')?;
    if !IMAGE.contains(&ext.to_lowercase().as_str()) {
        return None;
    }
    let digits: String = stem.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
    if digits.is_empty() {
        return None;
    }
    let prefix = &stem[..stem.len() - digits.len()];
    Some((dir, prefix.to_string(), digits.parse().ok()?, digits, ext.to_string()))
}

/// The runs of consecutively numbered pictures among these paths, and the paths that are not part of one.
pub fn sequences(paths: &[String]) -> (Vec<Seq>, Vec<String>) {
    use std::collections::BTreeMap;
    let mut groups: BTreeMap<(String, String, String), Vec<(i64, String, String)>> = BTreeMap::new();
    let mut rest = vec![];
    for p in paths {
        match numbered(p) {
            Some((dir, prefix, n, digits, ext)) => groups.entry((dir, prefix, ext)).or_default().push((n, digits, p.clone())),
            None => rest.push(p.clone()),
        }
    }
    let mut out = vec![];
    for ((dir, prefix, ext), mut list) in groups {
        list.sort();
        list.dedup_by_key(|x| x.0);
        let mut i = 0;
        while i < list.len() {
            let mut j = i;
            // The next number joins when it follows on and is written the same way (the same width, or both with no leading zero).
            while j + 1 < list.len() && list[j + 1].0 == list[j].0 + 1 && (list[j + 1].1.len() == list[j].1.len() || (!list[j].1.starts_with('0') && !list[j + 1].1.starts_with('0'))) {
                j += 1;
            }
            if j > i {
                let same = list[i..=j].iter().all(|x| x.1.len() == list[i].1.len());
                let width = if same && list[i].1.len() > 1 { format!("%0{}d", list[i].1.len()) } else { "%d".to_string() };
                out.push(Seq { pattern: format!("{dir}{prefix}{width}.{ext}"), start: list[i].0, count: j - i + 1, first: list[i].2.clone() });
            } else {
                rest.push(list[i].2.clone());
            }
            i = j + 1;
        }
    }
    (out, rest)
}

/// The path a sequence is kept under in the library: the pattern, then the rate, the first number and how many.
pub fn sequence_path(s: &Seq, fps: f64) -> String {
    format!("{}#fps={}&start={}&count={}", s.pattern, fps, s.start, s.count)
}

/// The run of numbered pictures, among the pictures beside it, that this one belongs to.
pub fn sequence_of(path: &str, siblings: &[String]) -> Option<Seq> {
    let me = numbered(path)?;
    let (seqs, _) = sequences(&siblings.iter().filter(|x| numbered(x).map_or(false, |n| (&n.0, &n.1, &n.4) == (&me.0, &me.1, &me.4))).cloned().collect::<Vec<_>>());
    seqs.into_iter().find(|q| q.start <= me.2 && me.2 < q.start + q.count as i64)
}

fn infos_of(p: &Value) -> serde_json::Map<String, Value> {
    match p.get("infos") {
        Some(Value::Object(o)) => o.clone(),
        Some(Value::String(t)) => serde_json::from_str(t).unwrap_or_default(),
        _ => Default::default(),
    }
}

fn add_sequence(s: &mut Session, q: &Seq, info: &Value, fps: f64, bin: Option<Id>) -> Result<Id> {
    let mut name = split_path(&q.pattern).1;
    for w in ["%d", "%02d", "%03d", "%04d", "%05d", "%06d", "%07d", "%08d"] {
        name = name.replace(w, "");
    }
    name = name.split_once('.').map_or(name.clone(), |(a, _)| a.trim_end_matches(['_', '-', ' ', '.']).to_string());
    if name.is_empty() {
        name = "Pictures".into();
    }
    let mut params = json!({
        "path": sequence_path(q, fps), "kind": "video", "name": format!("{name} ({} pictures)", q.count), "duration": q.count as f64 / fps,
        "width": info.get("width").cloned().unwrap_or(json!(0)), "height": info.get("height").cloned().unwrap_or(json!(0)), "fps": fps, "hasVideo": true, "hasAudio": false,
    });
    if let Some(b) = bin { params["bin"] = json!(b); }
    Ok(media_add(s, &params)?["media"].as_u64().unwrap_or(0))
}

// ---- roots, listing, moving --------------------------------------------------------------------

fn roots(s: &mut Session, p: &Value) -> Result<Value> {
    Ok(json!({ "places": p.get("places").cloned().unwrap_or(Value::Null), "favorites": s.prefs.favorites, "recent": s.prefs.recent, "current": s.nav.path }))
}

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    let path = text(p, "path").map(str::to_string).unwrap_or_else(|| s.nav.path.clone());
    if path.is_empty() {
        bail!("Say which folder, or go to one first.");
    }
    let filter = text(p, "fileTypes").unwrap_or(&s.prefs.browser.file_types).to_lowercase();
    check_filter(&filter)?;
    let Some(entries) = p.get("entries").and_then(|e| match e { Value::String(t) => serde_json::from_str::<Vec<Value>>(t).ok(), Value::Array(a) => Some(a.clone()), _ => None }) else {
        bail!("Lara has to read the folder first. Use this from the app or the command-line tool.")
    };
    let mut out: Vec<Value> = entries.iter().filter_map(|e| {
        let name = e.get("name")?.as_str()?;
        let dir = e.get("isDir").and_then(Value::as_bool).unwrap_or(false);
        let kind = kind_of(name, dir);
        (kind == "folder" || type_ok(kind, name, &filter)).then(|| json!({ "name": name, "path": e.get("path"), "kind": kind, "size": e.get("size"), "modified": e.get("modified") }))
    }).collect();
    // Folders first, then by name.
    out.sort_by_key(|e| (e["kind"] != "folder", e["name"].as_str().unwrap_or("").to_lowercase()));
    // Numbered pictures are pointed out as sequences.
    let pics: Vec<String> = out.iter().filter(|e| e["kind"] == "image").filter_map(|e| e["path"].as_str().map(str::to_string)).collect();
    let (seqs, _) = sequences(&pics);
    Ok(json!({ "path": path, "filter": filter, "count": out.len(), "entries": out, "sequences": seqs.iter().map(|q| json!({ "pattern": q.pattern, "first": q.first, "pictures": q.count })).collect::<Vec<_>>() }))
}

fn remember(s: &mut Session, path: &str) {
    s.prefs.recent.retain(|r| r != path);
    s.prefs.recent.insert(0, path.to_string());
    s.prefs.recent.truncate(12);
}

fn parent(path: &str) -> Option<String> {
    let t = path.trim_end_matches(['/', '\\']);
    match t.rsplit_once(['/', '\\']) {
        Some((a, _)) if !a.is_empty() => Some(if a.len() == 2 && a.ends_with(':') { format!("{a}\\") } else { a.to_string() }),
        _ => None,
    }
}

fn navigate(s: &mut Session, p: &Value) -> Result<Value> {
    let (path, back, forward, up) = (text(p, "path"), flag(p, "back") == Some(true), flag(p, "forward") == Some(true), flag(p, "up") == Some(true));
    if [path.is_some(), back, forward, up].iter().filter(|x| **x).count() != 1 {
        bail!("Say one thing: a path, back, forward or up.");
    }
    let target = if back {
        let Some(t) = s.nav.back.pop() else { bail!("There is nowhere to go back to.") };
        s.nav.forward.push(s.nav.path.clone());
        t
    } else if forward {
        let Some(t) = s.nav.forward.pop() else { bail!("There is nowhere to go forward to.") };
        s.nav.back.push(s.nav.path.clone());
        t
    } else {
        let t = if up {
            if s.nav.path.is_empty() { bail!("You are not in a folder yet."); }
            let Some(par) = parent(&s.nav.path) else { bail!("This is the top.") };
            par
        } else {
            path.unwrap().to_string()
        };
        if p.get("exists").and_then(Value::as_bool) == Some(false) {
            bail!("The folder {t} does not exist.");
        }
        if !s.nav.path.is_empty() && s.nav.path != t {
            s.nav.back.push(s.nav.path.clone());
        }
        s.nav.forward.clear();
        t
    };
    s.nav.path = target.clone();
    s.nav.selection.clear();
    remember(s, &target);
    Ok(json!({ "path": target, "canGoBack": !s.nav.back.is_empty(), "canGoForward": !s.nav.forward.is_empty() }))
}

fn select(s: &mut Session, p: &Value) -> Result<Value> {
    let list: Vec<String> = match p.get("paths") {
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        Some(Value::String(t)) => serde_json::from_str(t).map_err(|_| EditError("paths is a list of paths.".into()))?,
        _ => bail!("Say which paths."),
    };
    s.nav.selection = list.clone();
    Ok(json!({ "selected": list.len() }))
}

fn favorite(s: &mut Session, p: &Value) -> Result<Value> {
    let path = text(p, "path").map(str::to_string).unwrap_or_else(|| s.nav.path.clone());
    if path.is_empty() {
        bail!("Say which folder, or go to one first.");
    }
    if flag(p, "remove") == Some(true) {
        let n = s.prefs.favorites.len();
        s.prefs.favorites.retain(|f| *f != path);
        if s.prefs.favorites.len() == n {
            bail!("{path} is not one of the favourites.");
        }
    } else {
        if p.get("exists").and_then(Value::as_bool) == Some(false) {
            bail!("The folder {path} does not exist.");
        }
        if !s.prefs.favorites.contains(&path) {
            s.prefs.favorites.push(path.clone());
        }
    }
    Ok(json!({ "favorites": s.prefs.favorites }))
}

fn clear_recent(s: &mut Session, _: &Value) -> Result<Value> {
    let n = s.prefs.recent.len();
    s.prefs.recent.clear();
    Ok(json!({ "cleared": n }))
}

fn settings(s: &mut Session, p: &Value) -> Result<Value> {
    let b = &mut s.prefs.browser;
    if let Some(t) = text(p, "fileTypes") {
        let t = t.to_lowercase();
        check_filter(&t)?;
        b.file_types = t;
    }
    if let Some(v) = text(p, "view") {
        if !["list", "thumbnails"].contains(&v) {
            bail!("The view must be list or thumbnails.");
        }
        b.view = v.to_string();
    }
    if let Some(c) = p.get("columns") {
        let list: Vec<String> = match c { Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(), Value::String(t) => serde_json::from_str(t).unwrap_or_default(), _ => vec![] };
        let known = ["Name", "Type", "Size", "Modified"];
        let fixed: Vec<String> = list.iter().filter_map(|c| known.iter().find(|k| k.eq_ignore_ascii_case(c)).map(|k| k.to_string())).collect();
        if fixed.is_empty() || fixed.len() != list.len() {
            bail!("The columns are Name, Type, Size and Modified.");
        }
        b.columns = fixed;
    }
    if let Some(w) = p.get("columnWidths") {
        let map: std::collections::BTreeMap<String, f64> = match w { Value::Object(o) => o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect(), Value::String(t) => serde_json::from_str(t).unwrap_or_default(), _ => Default::default() };
        for (k, v) in map {
            b.column_widths.insert(k, v.clamp(40.0, 800.0));
        }
    }
    if let Some(v) = flag(p, "importAsImageSequence") { b.import_as_image_sequence = v; }
    if let Some(v) = flag(p, "hoverScrub") { b.hover_scrub = v; }
    if let Some(v) = num(p, "thumbnailSize") { b.thumbnail_size = v.clamp(0.5, 3.0); }
    Ok(json!(s.prefs.browser))
}

// ---- bringing files in -------------------------------------------------------------------------

fn add_files(s: &mut Session, paths: &[String], infos: &serde_json::Map<String, Value>, bin: Option<Id>, as_sequence: bool) -> Result<(Vec<Id>, Vec<Value>)> {
    let fps = s.project.seq.fps.as_f64();
    let (seqs, rest) = if as_sequence { sequences(paths) } else { (vec![], paths.to_vec()) };
    let (mut added, mut problems) = (vec![], vec![]);
    for q in seqs {
        match infos.get(&q.first) {
            Some(info) => added.push(add_sequence(s, &q, info, fps, bin)?),
            None => problems.push(json!({ "path": q.first, "why": "Lara could not read the first picture." })),
        }
    }
    for path in rest {
        match infos.get(&path) {
            Some(info) => {
                let mut params = info.clone();
                params["path"] = json!(path);
                if let Some(b) = bin { params["bin"] = json!(b); }
                added.push(media_add(s, &params)?["media"].as_u64().unwrap_or(0));
            }
            None => problems.push(json!({ "path": path, "why": "Lara could not read this file." })),
        }
    }
    Ok((added, problems))
}

pub(super) fn import(s: &mut Session, p: &Value) -> Result<Value> {
    let paths: Vec<String> = match p.get("paths") {
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        Some(Value::String(t)) => serde_json::from_str(t).map_err(|_| EditError("paths is a list of paths.".into()))?,
        _ => s.nav.selection.clone(),
    };
    if paths.is_empty() {
        bail!("Choose some files in the browser first, or give paths.");
    }
    let bin = match id(p, "bin") { Some(b) if s.project.bins.iter().any(|x| x.id == b && x.search.is_none()) => Some(b), Some(_) => bail!("That is not a library folder that can hold files."), None => None };
    let infos = infos_of(p);
    if infos.is_empty() {
        bail!("Lara has to read the files first. Use this from the app or the command-line tool.");
    }
    let as_seq = flag(p, "imageSequence").unwrap_or(s.prefs.browser.import_as_image_sequence);
    let (added, problems) = add_files(s, &paths, &infos, bin, as_seq)?;
    if added.is_empty() {
        bail!("None of those files could be brought in.");
    }
    s.lib_sel = added.clone();
    Ok(json!({ "added": added, "problems": problems }))
}

fn open_in_source(s: &mut Session, p: &Value) -> Result<Value> {
    let path = text(p, "path").map(str::to_string).or_else(|| s.nav.selection.first().cloned());
    let Some(path) = path else { bail!("Choose a file in the browser first, or give a path.") };
    let existing = s.project.media.iter().find(|m| m.path == path).map(|m| m.id);
    let mid = match existing {
        Some(m) => m,
        None => {
            let infos = infos_of(p);
            let Some(info) = infos.get(&path) else { bail!("Lara has to read the file first. Use this from the app or the command-line tool.") };
            let mut params = info.clone();
            params["path"] = json!(path);
            media_add(s, &params)?["media"].as_u64().unwrap_or(0)
        }
    };
    s.run("viewer.open", &json!({ "item": mid })).map_err(|e| EditError(e.0))?;
    Ok(json!({ "item": mid, "brought": existing.is_none() }))
}

fn probe(s: &mut Session, p: &Value) -> Result<Value> {
    let path = need(text(p, "path"), "the file")?;
    let Some(info) = p.get("info").cloned() else { bail!("Lara has to read the file first. Use this from the app or the command-line tool.") };
    let _ = s;
    Ok(json!({ "path": path, "kind": kind_of(path, false), "info": info }))
}

fn import_sequence(s: &mut Session, p: &Value) -> Result<Value> {
    let path = need(text(p, "path"), "a picture of the sequence")?.to_string();
    if numbered(&path).is_none() {
        bail!("That picture has no number at the end of its name (like frame_0001.png).");
    }
    let siblings: Vec<String> = match p.get("siblings") {
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        Some(Value::String(t)) => serde_json::from_str(t).unwrap_or_default(),
        _ => bail!("Lara has to look at the folder first. Use this from the app or the command-line tool."),
    };
    let me = numbered(&path).unwrap();
    let Some(q) = sequence_of(&path, &siblings) else { bail!("There are no pictures numbered after this one.") };
    let _ = me;
    let fps = num(p, "fps").unwrap_or_else(|| s.project.seq.fps.as_f64());
    if !(1.0..=240.0).contains(&fps) {
        bail!("The rate must be between 1 and 240 pictures a second.");
    }
    let infos = infos_of(p);
    let Some(info) = infos.get(&q.first) else { bail!("Lara has to read the first picture first. Use this from the app or the command-line tool.") };
    let bin = id(p, "bin");
    let m = add_sequence(s, &q, info, fps, bin)?;
    Ok(json!({ "media": m, "pictures": q.count, "seconds": q.count as f64 / fps }))
}

// ---- what Lara keeps ---------------------------------------------------------------------------

fn cache_files(p: &Value) -> Result<Vec<(String, String, u64)>> {
    let v = match p.get("cache") {
        Some(Value::String(t)) => serde_json::from_str::<Value>(t).ok(),
        Some(v) => Some(v.clone()),
        None => None,
    }.ok_or_else(|| EditError("Lara has to look at the folders first. Use this from the app or the command-line tool.".into()))?;
    Ok(v.as_array().map(|a| a.iter().filter_map(|x| Some((x.get("kind")?.as_str()?.to_string(), x.get("path")?.as_str()?.to_string(), x.get("size")?.as_u64()?))).collect()).unwrap_or_default())
}

/// Files of the project that live in Lara's own folders and so must not be deleted behind its back.
fn referenced(s: &Session) -> Vec<String> {
    let norm = |p: &str| p.replace('\\', "/").to_lowercase();
    let mut out: Vec<String> = s.project.media.iter().map(|m| norm(&m.path)).collect();
    out.extend(s.project.media.iter().filter_map(|m| m.proxy.as_deref().map(norm)));
    out
}

fn cache_info(s: &mut Session, p: &Value) -> Result<Value> {
    let files = cache_files(p)?;
    let used = referenced(s);
    let norm = |p: &str| p.replace('\\', "/").to_lowercase();
    let mut kinds: std::collections::BTreeMap<String, (u64, u64, usize)> = Default::default();
    for (kind, path, size) in &files {
        let e = kinds.entry(kind.clone()).or_default();
        e.0 += size;
        e.2 += 1;
        if used.contains(&norm(path)) {
            e.1 += size;
        }
    }
    Ok(json!({
        "total": files.iter().map(|f| f.2).sum::<u64>(), "files": files.len(),
        "kinds": kinds.iter().map(|(k, (size, in_use, n))| json!({ "kind": k, "files": n, "bytes": size, "inUse": in_use, "canClean": k == "proxies" || k == "speech" })).collect::<Vec<_>>(),
    }))
}

fn cache_clean(s: &mut Session, p: &Value) -> Result<Value> {
    let files = cache_files(p)?;
    let all = flag(p, "all") == Some(true);
    let used = referenced(s);
    let norm = |p: &str| p.replace('\\', "/").to_lowercase();
    // Models and your own recordings are never touched.
    let doomed: Vec<(String, u64)> = files.iter().filter(|(k, path, _)| (k == "proxies" || k == "speech") && (all || !used.contains(&norm(path)))).map(|(_, path, size)| (path.clone(), *size)).collect();
    let gone: Vec<&String> = doomed.iter().map(|d| &d.0).collect();
    if all {
        for m in &mut s.project.media {
            if m.proxy.as_ref().map_or(false, |x| gone.iter().any(|g| norm(g) == norm(x))) {
                m.proxy = None;
            }
        }
        if s.project.media.iter().all(|m| m.proxy.is_none()) {
            s.project.proxies_on = false;
        }
        // A spoken clip whose file goes is set aside rather than left pointing at nothing.
        for m in &mut s.project.media {
            if gone.iter().any(|g| norm(g) == norm(&m.path)) {
                m.offline = true;
            }
        }
    }
    Ok(json!({ "delete": doomed.iter().map(|d| &d.0).collect::<Vec<_>>(), "files": doomed.len(), "bytes": doomed.iter().map(|d| d.1).sum::<u64>() }))
}

fn download_voices(_: &mut Session, p: &Value) -> Result<Value> {
    if flag(p, "opened") != Some(true) {
        bail!("Lara has to open the computer's settings for this. Use it from the app or the command-line tool.");
    }
    Ok(json!({ "opened": "Speech settings", "hint": "Add a voice there, then use \"List voices\" in Lara." }))
}
