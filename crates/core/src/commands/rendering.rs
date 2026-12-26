//! Rendering stretches of the timeline ahead of time, throwing the files away, and the bar that shows what is ready.
//! Lara draws the files; these commands decide what to draw and keep track of what is good.

use super::*;
use crate::model::{RenderEntry, TrackKind};
use crate::render_cache::{plan_video, segments, sig_text, signature};

pub static RENDERING: &[Command] = &[
    cmd!("sequence.render-in-to-out", "Render In to Out", "Sequence", "", true, render_in_out, "Draw the whole stretch between the In and Out points into files, so it plays smoothly.", [opt("wait", "bool", "Wait until it is finished."), opt("cacheDir", "text", "Filled in by Lara."), opt("made", "text", "Filled in by Lara.")]),
    cmd!("sequence.render-effects-in-to-out", "Render effects In to Out", "Sequence", "", true, render_effects, "Draw only the parts between the In and Out points that have effects, transitions or colour work.", [opt("wait", "bool", "Wait until it is finished."), opt("cacheDir", "text", "Filled in by Lara."), opt("made", "text", "Filled in by Lara.")]),
    cmd!("sequence.render-selection", "Render the chosen clips", "Sequence", "", true, render_selection, "Draw the stretches under the chosen clips into files.", [opt("wait", "bool", "Wait until it is finished."), opt("cacheDir", "text", "Filled in by Lara."), opt("made", "text", "Filled in by Lara.")]),
    cmd!("sequence.render-audio", "Render the sound", "Sequence", "", true, render_audio, "Mix the sound between the In and Out points into a file.", [opt("wait", "bool", "Wait until it is finished."), opt("cacheDir", "text", "Filled in by Lara."), opt("made", "text", "Filled in by Lara.")]),
    cmd!("sequence.delete-render-files", "Delete all rendered files", "Sequence", "", true, delete_all, "Throw away every rendered file of this project.", []),
    cmd!("sequence.delete-render-files-in-to-out", "Delete rendered files In to Out", "Sequence", "", true, delete_in_out, "Throw away the rendered files that touch the stretch between the In and Out points.", []),
    cmd!("sequence.render-bar", "Show what is ready to play", "Sequence", "", false, render_bar, "For each stretch of the timeline: empty, plays as it is, needs rendering, or already rendered.", []),
];

fn in_out(s: &Session) -> (Tick, Tick) {
    let seq = &s.project.seq;
    let end = seq.duration();
    (seq.mark_in.unwrap_or(0).clamp(0, end), seq.mark_out.unwrap_or(end).clamp(0, end))
}

fn size_for(s: &Session) -> (u32, u32) {
    let seq = &s.project.seq;
    let w = seq.width.min(1280).max(2) & !1;
    let h = (((w as f64 * seq.height as f64 / seq.width.max(1) as f64).round() as u32).max(2)) & !1;
    (w, h)
}

fn json_list(p: &Value, k: &str) -> Option<Vec<Value>> {
    match p.get(k)? {
        Value::Array(a) => Some(a.clone()),
        Value::String(t) => serde_json::from_str(t).ok(),
        _ => None,
    }
}

/// The files Lara made: keep those whose fingerprint still matches the timeline.
fn attach(s: &mut Session, made: Vec<Value>) -> Result<Value> {
    let (mut kept, mut stale) = (0, 0);
    for m in made {
        let kind = m.get("kind").and_then(Value::as_str).unwrap_or("video").to_string();
        let (a, b) = (m.get("start").and_then(Value::as_i64).unwrap_or(0), m.get("end").and_then(Value::as_i64).unwrap_or(0));
        let file = m.get("file").and_then(Value::as_str).unwrap_or("").to_string();
        let sig = sig_text(signature(&s.project, &kind, a, b));
        if file.is_empty() || b <= a || m.get("signature").and_then(Value::as_str) != Some(sig.as_str()) {
            stale += 1;
            continue;
        }
        s.project.render_cache.retain(|e| !(e.kind == kind && e.start < b && e.end > a));
        let id = s.project.new_id();
        s.project.render_cache.push(RenderEntry {
            id, kind, start: a, end: b, signature: sig, file,
            width: m.get("width").and_then(Value::as_u64).unwrap_or(0) as u32, height: m.get("height").and_then(Value::as_u64).unwrap_or(0) as u32, valid: true,
        });
        kept += 1;
    }
    s.project.render_cache.sort_by_key(|e| e.start);
    Ok(json!({ "attached": kept, "stale": stale }))
}

/// What is to be drawn: the plan goes back to the app or tool, which draws the files and then calls the command again with `made`.
fn answer(s: &Session, p: &Value, plan: Vec<RenderEntry>) -> Result<Value> {
    let (w, h) = size_for(s);
    let list: Vec<Value> = plan.iter().map(|e| json!({ "kind": e.kind, "start": e.start, "end": e.end, "signature": e.signature, "width": w, "height": h })).collect();
    if list.is_empty() {
        return Ok(json!({ "plan": [], "message": "Nothing in that stretch needs rendering." }));
    }
    let dir = text(p, "cacheDir").map(str::to_string);
    Ok(json!({ "plan": list, "dir": dir, "fps": [s.project.seq.fps.num, s.project.seq.fps.den] }))
}

fn render_in_out(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(m) = json_list(p, "made") {
        return attach(s, m);
    }
    let (a, b) = in_out(s);
    answer(s, p, plan_video(&s.project, a, b, false, None))
}

fn render_effects(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(m) = json_list(p, "made") {
        return attach(s, m);
    }
    let (a, b) = in_out(s);
    answer(s, p, plan_video(&s.project, a, b, true, None))
}

fn render_selection(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(m) = json_list(p, "made") {
        return attach(s, m);
    }
    let ranges: Vec<(Tick, Tick)> = s.selection.iter().filter_map(|c| s.project.seq.find(*c).map(|(ti, ci)| (ti, &s.project.seq.tracks[ti].clips[ci]))).filter(|(ti, _)| s.project.seq.tracks[*ti].kind == TrackKind::Video).map(|(_, c)| (c.start, c.end())).collect();
    if ranges.is_empty() {
        bail!("Choose a picture clip first.");
    }
    let end = s.project.seq.duration();
    answer(s, p, plan_video(&s.project, 0, end, false, Some(&ranges)))
}

fn render_audio(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(m) = json_list(p, "made") {
        return attach(s, m);
    }
    let (a, b) = in_out(s);
    let has = s.project.seq.tracks.iter().filter(|t| t.kind == TrackKind::Audio).flat_map(|t| t.clips.iter()).any(|c| c.enabled && c.start < b && c.end() > a);
    if !has || b <= a {
        return answer(s, p, vec![]);
    }
    let sig = sig_text(signature(&s.project, "audio", a, b));
    if s.project.render_cache.iter().any(|e| e.kind == "audio" && e.valid && e.start <= a && e.end >= b && e.signature == sig) {
        return Ok(json!({ "plan": [], "message": "The sound there is already rendered." }));
    }
    answer(s, p, vec![RenderEntry { id: 0, kind: "audio".into(), start: a, end: b, signature: sig, file: String::new(), width: 0, height: 0, valid: false }])
}

fn delete_all(s: &mut Session, _: &Value) -> Result<Value> {
    let files: Vec<String> = s.project.render_cache.iter().map(|e| e.file.clone()).collect();
    s.project.render_cache.clear();
    Ok(json!({ "deleted": files.len(), "delete": files }))
}

fn delete_in_out(s: &mut Session, _: &Value) -> Result<Value> {
    let (a, b) = in_out(s);
    let (gone, keep): (Vec<RenderEntry>, Vec<RenderEntry>) = s.project.render_cache.drain(..).partition(|e| e.start < b && e.end > a);
    s.project.render_cache = keep;
    let files: Vec<String> = gone.iter().map(|e| e.file.clone()).collect();
    Ok(json!({ "deleted": files.len(), "delete": files }))
}

fn render_bar(s: &mut Session, _: &Value) -> Result<Value> {
    let end = s.project.seq.duration();
    let segs: Vec<Value> = segments(&s.project, 0, end).iter().map(|x| json!({ "start": x.start, "end": x.end, "state": x.state })).collect();
    Ok(json!({ "segments": segs }))
}
