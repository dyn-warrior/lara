//! Looking at what Lara is doing: the log, background jobs, speed, state and the list of commands.

use super::*;

pub static DIAG: &[Command] = &[
    cmd!("events.list", "Show the log", "Help", "", false, events_list, "Problems and notes Lara has made while you worked, newest last.", [opt("level", "choice:info|warning|error", "Only this kind, or worse."), opt("since", "number", "Only entries after this number.")]),
    cmd!("events.clear", "Clear the log", "Help", "", false, events_clear, "Forget the entries in the log.", []),
    cmd!("jobs.list", "Show background jobs", "Help", "", false, jobs_list, "Exports, proxies and other work going on in the background, and what finished lately.", []),
    cmd!("jobs.cancel", "Stop a background job", "Help", "", false, jobs_cancel, "Ask a running job to stop.", [req("job", "number", "Which job.")]),
    cmd!("perf.stats", "How fast Lara is", "Help", "", false, perf_stats, "How long commands and pictures take, and how big the project is.", [opt("render", "text", "Filled in by Lara.")]),
    cmd!("state.inspect", "Show what is going on", "Help", "", false, state_inspect, "The playhead, what is chosen, which modes are on and how much can be undone.", []),
    cmd!("help.system-report", "Report on this computer", "Help", "", false, system_report, "What Lara is running on: version, computer, FFmpeg and where files are kept. Useful when asking for help.", [opt("system", "text", "Filled in by Lara.")]),
    cmd!("fonts.list", "List fonts", "Help", "", false, fonts_list, "Fonts used in this project and the ones Lara can draw with.", [opt("system", "bool", "Also scan the computer's font folders. Default true."), opt("fonts", "text", "Filled in by Lara.")]),
];

fn level_rank(l: &str) -> u8 {
    match l { "error" => 2, "warning" => 1, _ => 0 }
}

fn events_list(s: &mut Session, p: &Value) -> Result<Value> {
    let min = match text(p, "level") {
        Some(l) if ["info", "warning", "error"].contains(&l) => level_rank(l),
        Some(_) => bail!("The level must be info, warning or error."),
        None => 0,
    };
    let since = id(p, "since").unwrap_or(0);
    let list: Vec<&crate::diag::Event> = s.diag.events.iter().filter(|e| e.id > since && level_rank(&e.level) >= min).collect();
    Ok(json!({ "count": list.len(), "latest": s.diag.next_event, "events": list }))
}

fn events_clear(s: &mut Session, _: &Value) -> Result<Value> {
    let n = s.diag.events.len();
    s.diag.events.clear();
    Ok(json!({ "cleared": n }))
}

fn jobs_list(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({ "running": s.diag.jobs.iter().filter(|j| j.state == "running").count(), "jobs": s.diag.jobs }))
}

fn jobs_cancel(s: &mut Session, p: &Value) -> Result<Value> {
    let j = need(id(p, "job"), "which job")?;
    let Some(job) = s.diag.jobs.iter_mut().find(|x| x.id == j) else { bail!("There is no job {j}.") };
    if job.state != "running" {
        bail!("\"{}\" is not running any more.", job.title);
    }
    job.cancel = true;
    Ok(json!({ "job": j, "kind": job.kind }))
}

fn perf_stats(s: &mut Session, p: &Value) -> Result<Value> {
    let perf = &s.diag.perf;
    let mut slow: Vec<(&String, &(u64, u64, u64))> = perf.per.iter().collect();
    slow.sort_by_key(|(_, v)| std::cmp::Reverse(v.2));
    let bytes = serde_json::to_string(&s.project).map_or(0, |t| t.len());
    Ok(json!({
        "commandsRun": perf.runs, "averageMs": if perf.runs > 0 { perf.total_us as f64 / perf.runs as f64 / 1000.0 } else { 0.0 },
        "slowest": slow.iter().take(8).map(|(k, v)| json!({ "command": k, "calls": v.0, "averageMs": v.1 as f64 / v.0.max(1) as f64 / 1000.0, "worstMs": v.2 as f64 / 1000.0 })).collect::<Vec<_>>(),
        "project": { "bytes": bytes, "clips": s.project.seq.clips().count(), "files": s.project.media.len(), "undoSteps": s.undo_depth() },
        "render": p.get("render").cloned().unwrap_or(Value::Null),
    }))
}

fn state_inspect(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({
        "project": s.project.name, "path": s.path, "unsaved": s.dirty, "revision": s.revision,
        "playhead": to_secs(s.playhead), "selection": s.selection, "librarySelection": s.lib_sel, "snapping": s.snapping, "scrubSound": s.scrubbing,
        "undoSteps": s.undo_depth(), "redoSteps": s.redo_depth(), "recordingAutomation": s.recording, "recordingVoice": s.recording_voice.is_some(),
        "source": s.source.as_ref().map(|x| x.media), "trimPoints": s.view()["trim"].as_array().map_or(0, Vec::len), "layers": s.gfx_sel, "mask": s.mask_sel, "liveCutting": s.mc_rec.map(|r| r.0),
        "captionsChosen": s.caption_sel.len(), "clipboard": s.view()["canPaste"], "backgroundJobs": s.diag.jobs.iter().filter(|j| j.state == "running").count(),
        "problemsLogged": s.diag.events.iter().filter(|e| e.level == "error").count(), "changedPreferences": s.prefs.values.len(), "changedShortcuts": s.prefs.shortcuts.len(),
    }))
}

fn system_report(s: &mut Session, p: &Value) -> Result<Value> {
    Ok(json!({
        "lara": env!("CARGO_PKG_VERSION"), "commands": all().count(), "project": { "name": s.project.name, "clips": s.project.seq.clips().count(), "files": s.project.media.len() },
        "system": p.get("system").cloned().unwrap_or(Value::Null), "problemsLogged": s.diag.events.iter().filter(|e| e.level == "error").count(),
    }))
}

fn fonts_list(s: &mut Session, p: &Value) -> Result<Value> {
    let mut used: Vec<(String, String)> = vec![];
    let mut add = |f: &str, st: &str| {
        if !used.iter().any(|(a, b)| a == f && b == st) {
            used.push((f.to_string(), st.to_string()));
        }
    };
    for c in s.project.seq.clips() {
        for l in c.graphic.iter().flat_map(|g| g.layers.iter()).filter(|l| l.kind == "text") {
            add(l.text("font"), l.text("font_style"));
        }
        if c.text.is_some() {
            add("Segoe UI", "Bold");
        }
    }
    for t in &s.project.seq.captions {
        if !t.captions.is_empty() {
            add(&t.style.font, &t.style.font_style);
        }
    }
    let _ = flag(p, "system");
    Ok(json!({ "used": used.iter().map(|(f, st)| json!({ "font": f, "style": st })).collect::<Vec<_>>(), "fonts": p.get("fonts").cloned().unwrap_or(Value::Null) }))
}
