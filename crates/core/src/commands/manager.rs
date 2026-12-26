//! The project manager: gather the files a project uses into one folder (collect), or cut each down to the part that is used, with a little extra
//! at each end (consolidate), and write a copy of the project that points at them. The files are copied by Lara; this decides what and then builds the new project.

use super::*;
use crate::model::{MediaKind, Project};

pub static MANAGER: &[Command] = &[cmd!("file.collect", "Project manager", "File", "", false, project_manager, "Copy a project and the files it uses into a folder: all of them as they are (collect), or only the parts used with a little extra at each end, in a format you choose (consolidate).", [
    req("destination", "text", "The folder to put it in."), opt("mode", "choice:collect|consolidate", "Collect copies whole files; consolidate keeps only the part used. Default collect."), opt("sequences", "text", "Which sequences (a list of numbers). Default all."),
    opt("excludeUnused", "bool", "Leave out library files no chosen sequence uses. Default yes."), opt("handles", "number", "Extra pictures kept at each end when consolidating. Default 30."),
    opt("preset", "choice:prores_lt|prores_hq|h264", "The file type consolidated pictures are made in. Default h264."), opt("includeProxies", "bool", "Copy the stand-in files too."),
    opt("includePreviews", "bool", "Not used: rendered previews are never copied."), opt("projectName", "text", "Name of the new project. Default the same."), opt("dryRun", "bool", "Only say what would be done."),
    opt("overwrite", "bool", "Replace a folder that is already there."), opt("wait", "bool", "Wait until it is finished."), opt("made", "text", "Filled in by Lara.")])];

fn list(p: &Value, k: &str) -> Option<Vec<Id>> {
    match p.get(k)? {
        Value::Array(a) => Some(a.iter().filter_map(Value::as_u64).collect()),
        Value::String(t) => serde_json::from_str(t).ok(),
        _ => None,
    }
}

/// The library files (and sequences) the chosen sequences use, following nests.
fn used(p: &Project, chosen: &[Id]) -> (Vec<Id>, Vec<Id>) {
    let (mut media, mut seqs): (Vec<Id>, Vec<Id>) = (vec![], chosen.to_vec());
    let mut i = 0;
    while i < seqs.len() {
        if let Some(seq) = p.sequence(seqs[i]) {
            for m in seq.clips().filter_map(|c| c.media).filter_map(|m| p.media(m)) {
                match m.seq {
                    Some(inner) if !seqs.contains(&inner) => seqs.push(inner),
                    Some(_) => {}
                    None if !media.contains(&m.id) => media.push(m.id),
                    None => {}
                }
            }
        }
        i += 1;
    }
    (media, seqs)
}

fn safe(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() || "-_. ()".contains(c) { c } else { '_' }).collect::<String>().trim().to_string()
}

fn project_manager(s: &mut Session, p: &Value) -> Result<Value> {
    s.project.ensure_sequences();
    let dest = need(text(p, "destination"), "a folder to put it in")?.replace('\\', "/");
    let dest = dest.trim_end_matches('/').to_string();
    let mode = text(p, "mode").unwrap_or("collect");
    if !matches!(mode, "collect" | "consolidate") {
        bail!("The mode is collect or consolidate, not \"{mode}\".");
    }
    let preset = text(p, "preset").unwrap_or("h264");
    if !matches!(preset, "prores_lt" | "prores_hq" | "h264") {
        bail!("The file type is prores_lt, prores_hq or h264, not \"{preset}\".");
    }
    let chosen: Vec<Id> = match list(p, "sequences") {
        Some(l) if !l.is_empty() => {
            for x in &l {
                if s.project.sequence(*x).is_none() {
                    bail!("There is no sequence number {x}.");
                }
            }
            l
        }
        _ => s.project.all_sequences().map(|q| q.id).collect(),
    };
    let exclude = flag(p, "excludeUnused").unwrap_or(true);
    let handles = num(p, "handles").unwrap_or(30.0).max(0.0) as i64;
    let name = text(p, "projectName").map(safe).filter(|n| !n.is_empty()).unwrap_or_else(|| safe(&s.project.name));
    let name = if name.is_empty() { "Project".to_string() } else { name };
    let (used_media, used_seqs) = used(&s.project, &chosen);
    let keep_media: Vec<Id> = if exclude { used_media.clone() } else { s.project.media.iter().filter(|m| m.seq.is_none()).map(|m| m.id).collect() };
    // Each file, and for consolidating the stretch of it that is used.
    let mut items = vec![];
    for mid in &keep_media {
        let Some(m) = s.project.media(*mid) else { continue };
        if m.generated.is_some() && m.path.is_empty() {
            continue;
        }
        let mut range: Option<(Tick, Tick)> = None;
        for seq in used_seqs.iter().filter_map(|q| s.project.sequence(*q)) {
            for c in seq.clips().filter(|c| c.media == Some(*mid)) {
                let (a, b) = (c.src_in, c.src_in + c.src_len(c.dur));
                range = Some(range.map_or((a, b), |r| (r.0.min(a), r.1.max(b))));
            }
        }
        let whole = mode == "collect" || m.kind == MediaKind::Image || range.is_none() || m.generated.is_some();
        let (from, to) = if whole { (0, m.duration) } else {
            let h = m.fps.frame() * handles;
            let r = range.unwrap();
            ((r.0 - h).max(0), (r.1 + h).min(m.duration))
        };
        let ext = match (mode, m.kind, preset) {
            ("consolidate", MediaKind::Video, _) if !whole => if preset == "h264" { "mp4" } else { "mov" },
            ("consolidate", MediaKind::Audio, _) if !whole => "wav",
            _ => m.path.rsplit_once('.').map_or("", |x| x.1),
        };
        items.push(json!({ "media": mid, "name": m.name, "path": m.path, "from": to_secs(from), "to": to_secs(to), "whole": whole, "ext": ext, "kind": format!("{:?}", m.kind).to_lowercase(), "proxy": if flag(p, "includeProxies") == Some(true) { m.proxy.clone() } else { None } }));
    }
    let dir = format!("{dest}/{name}");
    if let Some(made) = p.get("made").filter(|m| m.is_object()) {
        return finish(s, p, made, &chosen, &keep_media, &used_seqs, &name, &dir, mode == "consolidate");
    }
    let plan = json!({ "directory": dir, "mediaDirectory": format!("{dir}/Media"), "projectFile": format!("{dir}/{name}.lara"), "mode": mode, "preset": preset, "items": items, "sequences": used_seqs.len() });
    if flag(p, "dryRun") == Some(true) {
        return Ok(json!({ "dryRun": true, "plan": plan, "files": items.len(), "message": format!("It would copy {} file(s) into {dir}.", items.len()) }));
    }
    Ok(json!({ "plan": plan, "overwrite": flag(p, "overwrite").unwrap_or(false), "wait": flag(p, "wait").unwrap_or(false), "files": items.len(), "name": name }))
}

/// The files are in place (`made`: library file number to {path, from, to}). Write the project that points at them.
fn finish(s: &Session, _p: &Value, made: &Value, chosen: &[Id], keep_media: &[Id], used_seqs: &[Id], name: &str, dir: &str, consolidate: bool) -> Result<Value> {
    let mut np = s.project.clone();
    np.name = name.to_string();
    // Only the chosen sequences (and what they nest).
    np.others.retain(|q| used_seqs.contains(&q.id));
    if !used_seqs.contains(&np.seq.id) {
        let first = chosen.first().copied().unwrap_or(used_seqs[0]);
        np.open_sequence(first);
        np.others.retain(|q| used_seqs.contains(&q.id));
    }
    np.tabs.retain(|t| np.seq.id == *t || np.others.iter().any(|q| q.id == *t));
    np.media.retain(|m| m.seq.is_some() || keep_media.contains(&m.id));
    let mut copied = 0;
    for m in np.media.iter_mut().filter(|m| m.seq.is_none()) {
        let Some(info) = made.get(m.id.to_string()) else { continue };
        let Some(path) = info.get("path").and_then(Value::as_str) else { continue };
        m.path = path.to_string();
        copied += 1;
        let from = info.get("from").and_then(Value::as_f64).unwrap_or(0.0);
        if consolidate && info.get("trimmed").and_then(Value::as_bool) == Some(true) {
            let to = info.get("to").and_then(Value::as_f64).unwrap_or(0.0);
            m.duration = secs(to - from);
            m.mark_in = None;
            m.mark_out = None;
            m.start = m.start.map(|t| t + from);
        }
        m.proxy = info.get("proxy").and_then(Value::as_str).map(str::to_string);
        m.stamp = None;
        m.offline = false;
    }
    // Clips now play from their place in the shorter files.
    if consolidate {
        let shift: std::collections::BTreeMap<Id, Tick> = made.as_object().into_iter().flatten().filter(|(_, v)| v.get("trimmed").and_then(Value::as_bool) == Some(true)).filter_map(|(k, v)| Some((k.parse().ok()?, secs(v.get("from")?.as_f64()?)))).collect();
        let fix = |seq: &mut crate::model::Sequence| {
            for t in seq.tracks.iter_mut() {
                for c in t.clips.iter_mut() {
                    if let Some(d) = c.media.and_then(|m| shift.get(&m)) {
                        c.src_in -= *d;
                        if let Some(h) = c.hold.as_mut() {
                            *h -= *d;
                        }
                    }
                }
            }
        };
        fix(&mut np.seq);
        for q in np.others.iter_mut() {
            fix(q);
        }
    }
    np.render_cache.clear();
    np.sync_sequence_items();
    let text = serde_json::to_string_pretty(&json!({ "lara": 1, "project": np })).unwrap_or_default();
    Ok(json!({ "path": format!("{dir}/{name}.lara"), "text": text, "copied": copied, "sequences": np.others.len() + 1 }))
}
