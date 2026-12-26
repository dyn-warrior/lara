//! Export choices and the export queue. Writing a file is done by the app and the command-line tool; these
//! commands decide what is written, keep the list of ready-made and saved choices, and keep the queue in order.

use super::*;
use crate::exporting::{self as ex, ExportSettings, UserPreset};
use crate::model::Project;

pub static EXPORTING: &[Command] = &[
    cmd!("export.preset.list", "List export choices", "Export", "", false, presets_list, "The ready-made and saved ways of exporting, with their groups.", [opt("query", "text", "Search names, groups and tags."), opt("category", "text", "Only this group."), opt("format", "text", "Only this kind of file."), opt("favorites", "bool", "Only favourites.")]),
    cmd!("export.preset.get", "Show an export choice", "Export", "", false, presets_get, "All the settings of one choice.", [req("name", "text", "Its name.")]),
    cmd!("export.preset.save", "Save an export choice", "Export", "", false, presets_save, "Keep a set of export settings under a name. Name any export setting to change it, or start from another choice with from.", [
        req("name", "text", "Its name."), opt("from", "text", "Start from this choice."), opt("settings", "text", "Settings as {name: value}."), opt("category", "text", "Group. Default My choices."), opt("description", "text", "What it is for."), opt("overwrite", "bool", "Replace a choice with that name (default).")]),
    cmd!("export.preset.delete", "Delete an export choice", "Export", "", false, presets_delete, "Remove a choice you saved.", [req("name", "text", "Its name.")]),
    cmd!("export.preset.favorite", "Mark an export choice as a favourite", "Export", "", false, presets_favorite, "Keep a choice at the top of the list.", [req("name", "text", "Its name."), opt("favorite", "bool", "Leave out to switch.")]),
    cmd!("export.preset.import", "Bring in export choices", "Export", "", false, presets_import, "Read export choices from a file.", [req("path", "text", "The file."), opt("text", "text", "Filled in by Lara.")]),
    cmd!("export.preset.export", "Save export choices to a file", "Export", "", false, presets_export, "Write your saved choices to a file to share.", [req("path", "text", "Where to save it."), opt("names", "text", "Only these (a list).")]),
    cmd!("export.resolve", "Show what an export would do", "Export", "", false, resolve, "Check export settings and say what they come to: file name, size, length and what is left out. Nothing is written.", [
        opt("preset", "text", "Start from this choice."), opt("path", "text", "Where it would be saved."), opt("settings", "text", "Settings as {name: value}. Any export setting can also be given by name here."), opt("existing", "text", "Filled in by Lara.")]),
    cmd!("queue.add", "Add an export to the queue", "Export", "", true, queue_add, "Put an export in the queue; it uses the project as it is now. Name any export setting to change it.", [
        opt("preset", "text", "Start from this choice."), opt("path", "text", "The file, or a folder to put it in."), opt("settings", "text", "Settings as {name: value}."), opt("sequences", "text", "Which sequences. Lara has one."), opt("ranges", "text", "Several parts, each {start, end} in seconds; each becomes its own export."),
        opt("start", "bool", "Start the queue now."), opt("wait", "bool", "Wait until it is done."), opt("existing", "text", "Filled in by Lara."), opt("isDir", "bool", "Filled in by Lara.")]),
    cmd!("queue.list", "Show the export queue", "Export", "", false, queue_list, "What is waiting, running and finished.", []),
    cmd!("queue.start", "Start the export queue", "Export", "", true, queue_start, "Work through the waiting exports, one after another.", [opt("wait", "bool", "Wait until the queue is finished.")]),
    cmd!("queue.stop", "Stop the export queue", "Export", "", true, queue_stop, "Stop after putting the running export back in the queue.", []),
    cmd!("queue.cancel", "Cancel an export", "Export", "", true, queue_cancel, "Cancel a waiting or running export.", [opt("id", "number", "Which one. Leave out to cancel the running one."), opt("wait", "bool", "Wait until it has stopped.")]),
    cmd!("queue.retry", "Try an export again", "Export", "", true, queue_retry, "Put a failed or cancelled export back in the queue.", [req("id", "number", "Which one."), opt("start", "bool", "Start the queue now."), opt("wait", "bool", "Wait until it is done.")]),
    cmd!("queue.remove", "Remove an export from the queue", "Export", "", true, queue_remove, "Take an export out of the list. A running one has to be cancelled first.", [req("id", "number", "Which one.")]),
    cmd!("queue.move", "Move an export in the queue", "Export", "", true, queue_move, "Change the order exports are done in.", [req("id", "number", "Which one."), opt("to", "number", "Its new place, from 0."), opt("by", "number", "Or move it this many places (negative is earlier).")]),
    cmd!("queue.clear", "Clear the export queue", "Export", "", true, queue_clear, "Remove finished exports from the list; with all, the waiting ones too.", [opt("all", "bool", "Also the waiting ones.")]),
];

// ---- choices -----------------------------------------------------------------------------------

fn find_user<'a>(s: &'a Session, name: &str) -> Option<&'a UserPreset> {
    s.prefs.export_presets.iter().find(|p| p.name.eq_ignore_ascii_case(name))
}

/// The settings a name stands for: a saved choice, or a ready-made one.
fn named(s: &Session, name: &str) -> Result<ExportSettings> {
    if let Some(u) = find_user(s, name) {
        return Ok(u.settings.clone());
    }
    ex::builtin(name).ok_or_else(|| EditError(format!("There is no export choice called \"{name}\". Use export.preset.list.")))
}

/// Settings that work for any project: used to check a choice before it is saved.
fn check(settings: &ExportSettings) -> Result<()> {
    let mut p = Project::new("check");
    p.seq.tracks[1].clips.push(blank_clip(1, "x", 0, secs(5.0)));
    ex::resolve(settings, &p, "check", (None, None), (None, None)).map(|_| ()).map_err(EditError)
}

fn summary(set: &ExportSettings) -> Value {
    let f = ex::format(&set.format);
    json!({ "format": set.format, "title": f.map(|x| x.title), "quality": set.quality, "longSide": set.long_side, "upright": set.upright, "fps": set.fps, "audio": set.audio, "loudnessLufs": set.loudness_lufs })
}

fn presets_list(s: &mut Session, p: &Value) -> Result<Value> {
    let q = text(p, "query").map(str::to_lowercase);
    let cat = text(p, "category").map(str::to_lowercase);
    let fmt = text(p, "format").map(str::to_lowercase);
    let only_fav = flag(p, "favorites") == Some(true);
    let fav = |n: &str| s.prefs.export_favorites.iter().any(|f| f.eq_ignore_ascii_case(n));
    let mut rows: Vec<Value> = vec![];
    for u in &s.prefs.export_presets {
        rows.push(json!({ "name": u.name, "builtIn": false, "category": if u.category.is_empty() { "My choices" } else { &u.category }, "description": u.description, "tags": [], "favorite": fav(&u.name), "settings": summary(&u.settings) }));
    }
    for b in ex::BUILTIN {
        let mut set = ExportSettings::default();
        (b.set)(&mut set);
        rows.push(json!({ "name": b.id, "title": b.title, "builtIn": true, "category": b.category, "description": b.help, "tags": b.tags, "favorite": fav(b.id), "settings": summary(&set) }));
    }
    rows.retain(|r| {
        q.as_ref().map_or(true, |q| ["name", "title", "category", "description"].iter().any(|k| r[k].as_str().map_or(false, |t| t.to_lowercase().contains(q))) || r["tags"].as_array().map_or(false, |t| t.iter().any(|x| x.as_str().map_or(false, |x| x.contains(q.as_str())))))
            && cat.as_ref().map_or(true, |c| r["category"].as_str().map_or(false, |x| x.to_lowercase() == *c))
            && fmt.as_ref().map_or(true, |f| r["settings"]["format"].as_str().map_or(false, |x| x == f))
            && (!only_fav || r["favorite"] == true)
    });
    rows.sort_by_key(|r| (r["favorite"] != true, r["builtIn"] == true, r["category"].as_str().unwrap_or("").to_string(), r["name"].as_str().unwrap_or("").to_lowercase()));
    Ok(json!({ "count": rows.len(), "presets": rows }))
}

fn presets_get(s: &mut Session, p: &Value) -> Result<Value> {
    let n = need(text(p, "name"), "its name")?;
    let set = named(s, n)?;
    let user = find_user(s, n);
    Ok(json!({ "name": user.map_or(n.to_lowercase(), |u| u.name.clone()), "builtIn": user.is_none(), "category": user.map(|u| u.category.clone()), "description": user.map(|u| u.description.clone()), "settings": set }))
}

fn presets_save(s: &mut Session, p: &Value) -> Result<Value> {
    let name = need(text(p, "name"), "a name")?.trim().to_string();
    if name.is_empty() {
        bail!("Give the choice a name.");
    }
    if ex::BUILTIN.iter().any(|b| b.id.eq_ignore_ascii_case(&name)) {
        bail!("\"{name}\" is the name of a ready-made choice. Pick another name.");
    }
    let base = match text(p, "from") { Some(f) => named(s, f)?, None => ExportSettings::default() };
    let set = ex::from_request(&base, p).map_err(EditError)?;
    check(&set)?;
    let existing = s.prefs.export_presets.iter().position(|u| u.name.eq_ignore_ascii_case(&name));
    if existing.is_some() && flag(p, "overwrite") == Some(false) {
        bail!("You already have a choice called \"{name}\".");
    }
    let preset = UserPreset { name: name.clone(), category: text(p, "category").unwrap_or("My choices").to_string(), description: text(p, "description").unwrap_or("").to_string(), settings: set };
    match existing {
        Some(i) => s.prefs.export_presets[i] = preset,
        None => s.prefs.export_presets.push(preset),
    }
    Ok(json!({ "name": name, "replaced": existing.is_some() }))
}

fn presets_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let n = need(text(p, "name"), "its name")?;
    let Some(i) = s.prefs.export_presets.iter().position(|u| u.name.eq_ignore_ascii_case(n)) else {
        if ex::builtin(n).is_some() { bail!("Ready-made choices cannot be deleted; only the ones you saved.") }
        bail!("You have no export choice called \"{n}\".")
    };
    let gone = s.prefs.export_presets.remove(i).name;
    s.prefs.export_favorites.retain(|f| !f.eq_ignore_ascii_case(&gone));
    Ok(json!({}))
}

fn presets_favorite(s: &mut Session, p: &Value) -> Result<Value> {
    let n = need(text(p, "name"), "its name")?;
    named(s, n)?;
    let canonical = find_user(s, n).map(|u| u.name.clone()).unwrap_or_else(|| ex::BUILTIN.iter().find(|b| b.id.eq_ignore_ascii_case(n)).map(|b| b.id.to_string()).unwrap_or_else(|| n.to_string()));
    let is = s.prefs.export_favorites.iter().any(|f| f.eq_ignore_ascii_case(&canonical));
    let want = flag(p, "favorite").unwrap_or(!is);
    s.prefs.export_favorites.retain(|f| !f.eq_ignore_ascii_case(&canonical));
    if want {
        s.prefs.export_favorites.push(canonical);
    }
    Ok(json!({ "favorite": want }))
}

fn presets_export(s: &mut Session, p: &Value) -> Result<Value> {
    let path = need(text(p, "path"), "where to save it")?;
    let names: Option<Vec<String>> = match p.get("names") { Some(Value::Array(a)) => Some(a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()), Some(Value::String(t)) => serde_json::from_str(t).ok(), _ => None };
    let list: Vec<&UserPreset> = s.prefs.export_presets.iter().filter(|u| names.as_ref().map_or(true, |n| n.iter().any(|x| x.eq_ignore_ascii_case(&u.name)))).collect();
    if list.is_empty() {
        bail!("There are no saved export choices to write. Save one first.");
    }
    Ok(json!({ "path": path, "text": serde_json::to_string_pretty(&json!({ "lara": "export-presets", "presets": list })).unwrap_or_default(), "count": list.len() }))
}

fn presets_import(s: &mut Session, p: &Value) -> Result<Value> {
    let Some(body) = text(p, "text") else { bail!("Lara has to read that file first. Use this from the app or the command-line tool.") };
    let v: Value = serde_json::from_str(body).map_err(|_| EditError("This is not a Lara export choices file.".into()))?;
    if v.get("lara").and_then(Value::as_str) != Some("export-presets") {
        bail!("This is not a Lara export choices file.");
    }
    let list: Vec<UserPreset> = serde_json::from_value(v["presets"].clone()).map_err(|_| EditError("The export choices in this file are not understood.".into()))?;
    for u in &list {
        if ex::BUILTIN.iter().any(|b| b.id.eq_ignore_ascii_case(&u.name)) {
            bail!("\"{}\" is the name of a ready-made choice.", u.name);
        }
        check(&u.settings).map_err(|e| EditError(format!("\"{}\": {}", u.name, e.0)))?;
    }
    let n = list.len();
    for u in list {
        match s.prefs.export_presets.iter().position(|x| x.name.eq_ignore_ascii_case(&u.name)) {
            Some(i) => s.prefs.export_presets[i] = u,
            None => s.prefs.export_presets.push(u),
        }
    }
    Ok(json!({ "imported": n }))
}

// ---- what an export would do -------------------------------------------------------------------

fn settings_for(s: &Session, p: &Value) -> Result<ExportSettings> {
    let base = match text(p, "preset") { Some(n) => named(s, n)?, None => ExportSettings::default() };
    ex::from_request(&base, p).map_err(EditError)
}

fn taken_names(p: &Value) -> Vec<String> {
    match p.get("existing") {
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(|t| t.replace('\\', "/").to_lowercase())).collect(),
        Some(Value::String(t)) => serde_json::from_str::<Vec<String>>(t).unwrap_or_default().into_iter().map(|x| x.replace('\\', "/").to_lowercase()).collect(),
        _ => vec![],
    }
}

fn resolve(s: &mut Session, p: &Value) -> Result<Value> {
    let set = settings_for(s, p)?;
    let path = text(p, "path").map(str::to_string).unwrap_or_else(|| format!("{}", s.project.name));
    let r = ex::resolve(&set, &s.project, &path, (s.project.seq.mark_in, s.project.seq.mark_out), (s.project.seq.work_in, s.project.seq.work_out)).map_err(EditError)?;
    let mut d = ex::describe(&set, &r, &s.project);
    d["willReplace"] = json!(taken_names(p).contains(&r.path.replace('\\', "/").to_lowercase()));
    d["settings"] = json!(set);
    Ok(d)
}

// ---- the queue ---------------------------------------------------------------------------------

#[derive(Clone)]
pub struct QueueItem {
    pub id: u64,
    pub title: String,
    pub settings: ExportSettings,
    pub path: String,
    pub from: Tick,
    pub to: Tick,
    /// queued, running, done, failed or cancelled.
    pub state: String,
    pub progress: f64,
    pub error: String,
    pub job: Option<u64>,
    /// The project as it was when the export was added.
    pub project: Project,
    pub cancel: bool,
    /// Stopped because the queue was stopped: goes back to waiting.
    pub requeue: bool,
}

impl QueueItem {
    pub fn json(&self) -> Value {
        json!({ "id": self.id, "title": self.title, "path": self.path, "state": self.state, "progress": self.progress, "error": self.error, "format": self.settings.format,
            "seconds": to_secs(self.to - self.from), "range": [to_secs(self.from), to_secs(self.to)], "job": self.job })
    }
}

fn unique_path(s: &Session, wanted: &str, existing: &[String]) -> String {
    let norm = |p: &str| p.replace('\\', "/").to_lowercase();
    let used = |c: &str| existing.contains(&norm(c)) || s.queue.iter().any(|q| norm(&q.path) == norm(c));
    if !used(wanted) {
        return wanted.to_string();
    }
    let (stem, ext) = wanted.rsplit_once('.').filter(|(a, e)| !a.ends_with(['/', '\\']) && e.len() <= 5).unwrap_or((wanted, ""));
    for n in 1.. {
        let c = if ext.is_empty() { format!("{stem} ({n})") } else { format!("{stem} ({n}).{ext}") };
        if !used(&c) {
            return c;
        }
    }
    unreachable!()
}

fn queue_add(s: &mut Session, p: &Value) -> Result<Value> {
    let set = settings_for(s, p)?;
    if let Some(Value::Array(a)) = p.get("sequences") {
        if !a.is_empty() {
            bail!("Lara has one timeline per project, so there is only one sequence to export.");
        }
    }
    let raw = text(p, "path").map(str::to_string).unwrap_or_else(|| s.project.name.clone());
    let is_dir = flag(p, "isDir") == Some(true);
    let ext = ex::format(&set.format).map_or("mp4", |f| f.ext);
    let base = if is_dir { format!("{}/{}.{ext}", raw.trim_end_matches(['/', '\\']), if s.project.name.is_empty() { "Untitled" } else { &s.project.name }) } else { raw };
    let ranges: Vec<(Tick, Tick)> = match p.get("ranges") {
        None | Some(Value::Null) => vec![],
        Some(v) => {
            let list: Vec<Value> = match v { Value::String(t) => serde_json::from_str(t).map_err(|_| EditError("ranges is a list of {start, end} in seconds.".into()))?, Value::Array(a) => a.clone(), _ => bail!("ranges is a list of {{start, end}} in seconds.") };
            let mut out = vec![];
            for r in list {
                let (a, b) = (r.get("start").and_then(Value::as_f64), r.get("end").and_then(Value::as_f64));
                let (Some(a), Some(b)) = (a, b) else { bail!("Each range needs a start and an end in seconds.") };
                if b <= a || a < 0.0 {
                    bail!("A range's end has to come after its start.");
                }
                out.push((secs(a), secs(b)));
            }
            out
        }
    };
    let existing = taken_names(p);
    let jobs: Vec<Option<(Tick, Tick)>> = if ranges.is_empty() { vec![None] } else { ranges.into_iter().map(Some).collect() };
    let many = jobs.len() > 1;
    let mut made = vec![];
    for (n, range) in jobs.iter().enumerate() {
        let mut this = set.clone();
        if let Some((a, b)) = range {
            this.range = "custom".into();
            this.start_seconds = to_secs(*a);
            this.end_seconds = to_secs(*b);
        }
        let wanted = if many {
            match base.rsplit_once('.') { Some((stem, e)) if e.len() <= 5 && !e.contains(['/', '\\']) => format!("{stem}_{}.{e}", n + 1), _ => format!("{base}_{}", n + 1) }
        } else {
            base.clone()
        };
        let r = ex::resolve(&this, &s.project, &wanted, (s.project.seq.mark_in, s.project.seq.mark_out), (s.project.seq.work_in, s.project.seq.work_out)).map_err(EditError)?;
        let path = unique_path(s, &r.path, &existing);
        s.queue_seq += 1;
        let id = s.queue_seq;
        let name = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
        s.queue.push(QueueItem { id, title: name, settings: this, path, from: r.from, to: r.to, state: "queued".into(), progress: 0.0, error: String::new(), job: None, project: s.project.clone(), cancel: false, requeue: false });
        made.push(id);
    }
    if flag(p, "start") == Some(true) {
        s.queue_active = true;
    }
    Ok(json!({ "added": made, "queued": s.queue.iter().filter(|q| q.state == "queued").count(), "starting": s.queue_active }))
}

fn queue_list(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({ "active": s.queue_active, "items": s.queue.iter().map(QueueItem::json).collect::<Vec<_>>(),
        "queued": s.queue.iter().filter(|q| q.state == "queued").count(), "running": s.queue.iter().filter(|q| q.state == "running").count() }))
}

fn queue_start(s: &mut Session, _: &Value) -> Result<Value> {
    if !s.queue.iter().any(|q| q.state == "queued") {
        bail!("There is nothing waiting in the export queue.");
    }
    s.queue_active = true;
    Ok(json!({ "waiting": s.queue.iter().filter(|q| q.state == "queued").count() }))
}

fn queue_stop(s: &mut Session, _: &Value) -> Result<Value> {
    if !s.queue_active && !s.queue.iter().any(|q| q.state == "running") {
        bail!("The export queue is not running.");
    }
    s.queue_active = false;
    for q in s.queue.iter_mut().filter(|q| q.state == "running") {
        q.cancel = true;
        q.requeue = true;
    }
    Ok(json!({}))
}

fn item_index(s: &Session, p: &Value) -> Result<usize> {
    let i = need(id(p, "id"), "which export")?;
    s.queue.iter().position(|q| q.id == i).ok_or_else(|| EditError(format!("There is no export {i} in the queue.")))
}

fn queue_cancel(s: &mut Session, p: &Value) -> Result<Value> {
    let i = match id(p, "id") {
        Some(_) => item_index(s, p)?,
        None => s.queue.iter().position(|q| q.state == "running").ok_or_else(|| EditError("No export is running. Say which one: id.".into()))?,
    };
    let q = &mut s.queue[i];
    match q.state.as_str() {
        "queued" => q.state = "cancelled".into(),
        "running" => q.cancel = true,
        other => bail!("\"{}\" is already {other}.", q.title),
    }
    Ok(json!({ "id": q.id, "state": q.state }))
}

fn queue_retry(s: &mut Session, p: &Value) -> Result<Value> {
    let i = item_index(s, p)?;
    let q = &mut s.queue[i];
    if !["failed", "cancelled"].contains(&q.state.as_str()) {
        bail!("\"{}\" is {}; only a failed or cancelled export can be tried again.", q.title, q.state);
    }
    (q.state, q.progress, q.error, q.cancel, q.requeue) = ("queued".into(), 0.0, String::new(), false, false);
    if flag(p, "start") == Some(true) {
        s.queue_active = true;
    }
    Ok(json!({ "starting": s.queue_active }))
}

fn queue_remove(s: &mut Session, p: &Value) -> Result<Value> {
    let i = item_index(s, p)?;
    if s.queue[i].state == "running" {
        bail!("\"{}\" is running. Cancel it first.", s.queue[i].title);
    }
    s.queue.remove(i);
    Ok(json!({}))
}

fn queue_move(s: &mut Session, p: &Value) -> Result<Value> {
    let i = item_index(s, p)?;
    let n = s.queue.len() as i64;
    let to = match (whole(p, "to"), whole(p, "by")) {
        (Some(t), None) => t,
        (None, Some(b)) => i as i64 + b,
        _ => bail!("Say where: to (a place from 0) or by (places, negative is earlier)."),
    };
    if to < 0 || to >= n {
        bail!("There are {n} exports in the queue, numbered from 0.");
    }
    let item = s.queue.remove(i);
    s.queue.insert(to as usize, item);
    Ok(json!({ "to": to }))
}

fn queue_clear(s: &mut Session, p: &Value) -> Result<Value> {
    let all = flag(p, "all") == Some(true);
    let before = s.queue.len();
    s.queue.retain(|q| q.state == "running" || (!all && q.state == "queued"));
    Ok(json!({ "removed": before - s.queue.len() }))
}

// ---- for the worker that does the exporting --------------------------------------------------------

/// The next export to do, marked as running. None when the queue is stopped or empty.
pub fn next_job(s: &mut Session) -> Option<QueueItem> {
    if !s.queue_active {
        return None;
    }
    let i = s.queue.iter().position(|q| q.state == "queued");
    let Some(i) = i else {
        s.queue_active = false;
        return None;
    };
    let title = format!("Export {}", s.queue[i].title);
    let job = s.diag.job_start("export", &title);
    let q = &mut s.queue[i];
    (q.state, q.progress, q.error, q.cancel, q.requeue, q.job) = ("running".into(), 0.0, String::new(), false, false, Some(job));
    Some(q.clone())
}

/// Progress from the worker. Returns false when the export should stop (the item, the queue or the job was cancelled).
pub fn job_progress(s: &mut Session, id: u64, progress: f64) -> bool {
    let (mut keep, mut job) = (true, None);
    if let Some(q) = s.queue.iter_mut().find(|q| q.id == id) {
        q.progress = progress;
        keep = !q.cancel;
        job = q.job;
    }
    if let Some(j) = job {
        s.diag.job_progress(j, progress, "");
        if s.diag.cancelled(j) {
            if let Some(q) = s.queue.iter_mut().find(|q| q.id == id) {
                q.cancel = true;
            }
            keep = false;
        }
    }
    keep
}

pub fn job_finish(s: &mut Session, id: u64, outcome: std::result::Result<(), String>) {
    let Some(q) = s.queue.iter_mut().find(|q| q.id == id) else { return };
    let job = q.job;
    let (state, message) = match outcome {
        Ok(()) => ("done", String::new()),
        Err(_) if q.cancel && q.requeue => ("queued", String::new()),
        Err(_) if q.cancel => ("cancelled", String::new()),
        Err(e) => ("failed", e),
    };
    q.state = state.to_string();
    q.error = message.clone();
    if state == "done" {
        q.progress = 1.0;
    }
    q.cancel = false;
    q.requeue = false;
    let title = q.title.clone();
    if let Some(j) = job {
        s.diag.job_finish(j, if state == "done" { "done" } else if state == "queued" { "cancelled" } else { "failed" }, &message);
    }
    let _ = title;
    if !s.queue.iter().any(|q| q.state == "queued") {
        s.queue_active = false;
    }
}
