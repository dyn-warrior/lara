//! AAF files, the interchange format Avid and others use: the timeline goes out as a composition that links to the original files, and an AAF
//! timeline comes in as a new sequence. Lara reads and writes the file itself outside the engine; these commands decide what goes in and what comes out.

use super::sequences::{adopt, blank_sequence, next_name};
use super::*;
use crate::model::{blank_clip, Media, MediaKind, TrackKind};
use crate::time::Fps;

pub static AAF: &[Command] = &[
    cmd!("exchange.export-aaf", "Save as AAF", "File", "", false, export_aaf, "The timeline as an AAF file whose clips link to the original files. Other ways of carrying the sound or picture (embedding, copies, a mixdown) are not available.", [
        req("path", "text", "Where to save it."), opt("sequence", "number", "Which sequence. Default the open one."), opt("mixdownVideo", "bool", "Not available."), opt("mixdownFormat", "choice:mov|mxf", "Not available."),
        opt("breakoutToMono", "bool", "Not available."), opt("audio", "choice:embedded|separate|linked", "Only linked (the default) is available."), opt("audioFormat", "choice:wav|aiff|mxf", "Not used."), opt("sampleRate", "number", "Not used."),
        opt("bitDepth", "choice:16|24", "Not used."), opt("trimAudio", "bool", "Not available."), opt("handles", "number", "Not used."), opt("renderAudioEffects", "bool", "Not available."), opt("smallSectors", "bool", "Not used."), opt("aaf", "text", "Filled in by Lara.")]),
    cmd!("exchange.import-aaf", "Bring in an AAF timeline", "File", "", true, import_aaf, "Read an AAF file and make its timeline a new sequence, with the files it links to. Files that are not found are put in as offline, to be relinked.", [
        req("path", "text", "The AAF file."), opt("bin", "number", "Which library folder to put the new files in."), opt("aaf", "text", "Filled in by Lara."), opt("infos", "text", "Filled in by Lara.")]),
];

fn export_aaf(s: &mut Session, p: &Value) -> Result<Value> {
    let path = need(text(p, "path"), "where to save it")?.to_string();
    if !path.to_lowercase().ends_with(".aaf") {
        bail!("The file name should end in .aaf.");
    }
    if flag(p, "mixdownVideo") == Some(true) || flag(p, "breakoutToMono") == Some(true) || flag(p, "trimAudio") == Some(true) || flag(p, "renderAudioEffects") == Some(true) {
        bail!("Lara's AAF links to the original files. It cannot mix down, break out or trim sound, or render effects into the file.");
    }
    if let Some(a) = text(p, "audio").filter(|a| *a != "linked") {
        bail!("Lara's AAF links to the original files, so the sound cannot be {a}.");
    }
    s.project.ensure_sequences();
    let sid = match id(p, "sequence") {
        Some(x) => x,
        None => s.project.seq.id,
    };
    let Some(seq) = s.project.sequence(sid) else { bail!("There is no such sequence.") };
    let mut media: Vec<Value> = vec![];
    let mut used: Vec<Id> = vec![];
    let mut tracks: Vec<Value> = vec![];
    // Bottom picture track first, then the sound tracks top to bottom.
    let order: Vec<&crate::model::Track> = seq.tracks.iter().rev().filter(|t| t.kind == TrackKind::Video).chain(seq.tracks.iter().filter(|t| t.kind == TrackKind::Audio)).collect();
    for t in order {
        let mut clips = vec![];
        for c in t.clips.iter().filter(|c| c.enabled) {
            let Some(m) = c.media.and_then(|m| s.project.media(m)) else { continue };
            if m.seq.is_some() {
                bail!("This sequence has a nested sequence in it. Lara's AAF cannot carry nests; put the sequence's clips in one by one first.");
            }
            if m.path.is_empty() {
                continue;
            }
            if !used.contains(&m.id) {
                used.push(m.id);
                media.push(json!({ "id": m.id, "name": m.name, "path": m.path, "duration": to_secs(m.duration), "fps": [m.fps.num, m.fps.den], "hasVideo": m.has_video && m.kind != MediaKind::Audio, "hasAudio": m.has_audio }));
            }
            clips.push(json!({ "media": m.id, "start": to_secs(c.start), "dur": to_secs(c.dur), "srcIn": to_secs(c.src_in) }));
        }
        tracks.push(json!({ "kind": if t.kind == TrackKind::Video { "video" } else { "audio" }, "name": t.name, "clips": clips }));
    }
    if media.is_empty() {
        bail!("There is nothing on the timeline to save.");
    }
    let desc = json!({ "name": if seq.name.is_empty() { s.project.name.clone() } else { seq.name.clone() }, "fps": [seq.fps.num, seq.fps.den], "media": media, "tracks": tracks });
    Ok(json!({ "path": path, "aaf": desc, "clips": tracks.iter().map(|t| t["clips"].as_array().map_or(0, Vec::len)).sum::<usize>() }))
}

fn import_aaf(s: &mut Session, p: &Value) -> Result<Value> {
    let Some(a) = p.get("aaf").filter(|a| a.is_object()) else { bail!("Lara has to read that file first. Use this from the app or the command-line tool.") };
    let infos = match p.get("infos") {
        Some(Value::String(t)) => serde_json::from_str::<Value>(t).unwrap_or(json!({})),
        Some(v) => v.clone(),
        None => json!({}),
    };
    let tracks = a["tracks"].as_array().cloned().unwrap_or_default();
    if tracks.iter().all(|t| t["clips"].as_array().map_or(true, Vec::is_empty)) {
        bail!("There are no clips in this AAF file.");
    }
    s.project.ensure_sequences();
    let fps = {
        let f = a["fps"].as_array().map(|x| x.iter().filter_map(Value::as_u64).collect::<Vec<_>>()).unwrap_or_default();
        if f.len() == 2 && f[0] > 0 && f[1] > 0 { Fps::new(f[0] as u32, f[1] as u32) } else { s.project.seq.fps }
    };
    let (vn, an) = (tracks.iter().filter(|t| t["kind"] == "video").count().max(1), tracks.iter().filter(|t| t["kind"] == "audio").count().max(1));
    // The files: those already in the library, those found, and those that are not there (set aside until relinked).
    let mut by_path: Vec<(String, Id)> = vec![];
    let (mut offline, mut size) = (0usize, (s.project.seq.width, s.project.seq.height));
    let mut size_set = false;
    for t in &tracks {
        for c in t["clips"].as_array().into_iter().flatten() {
            let path = c["path"].as_str().unwrap_or("").to_string();
            let name = c["name"].as_str().unwrap_or("").to_string();
            let key = if path.is_empty() { format!("name:{name}") } else { path.clone() };
            if by_path.iter().any(|(k, _)| *k == key) {
                continue;
            }
            let same = |a: &str, b: &str| a.replace('\\', "/").eq_ignore_ascii_case(&b.replace('\\', "/"));
            let mid = if let Some(m) = s.project.media.iter().find(|m| !path.is_empty() && same(&m.path, &path)) {
                m.id
            } else if let Some(info) = infos.get(&path).filter(|i| i.is_object()) {
                s.run("media.add", info)?["media"].as_u64().unwrap_or(0)
            } else {
                offline += 1;
                let mid = s.project.new_id();
                let shown = if name.is_empty() { path.rsplit(['/', '\\']).next().unwrap_or("File").to_string() } else { name.clone() };
                let mut m = Media::new(mid, &shown, &path, MediaKind::Video);
                m.offline = true;
                m.has_video = t["kind"] == "video";
                m.has_audio = t["kind"] == "audio";
                (m.width, m.height, m.fps) = (s.project.seq.width, s.project.seq.height, fps);
                m.duration = secs(4.0 * 3600.0);
                s.project.media.push(m);
                mid
            };
            if let (false, Some(m)) = (size_set, s.project.media(mid).filter(|m| m.width > 0 && m.has_video && m.kind != MediaKind::Audio && !m.offline)) {
                size = (m.width, m.height);
                size_set = true;
            }
            by_path.push((key, mid));
        }
    }
    let name = a["name"].as_str().filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| "Imported".into());
    let name = if s.project.all_sequences().any(|q| q.name == name) { next_name(&s.project) } else { name };
    let rate = s.project.seq.sample_rate;
    let seq = blank_sequence(&mut s.project, &name, size.0, size.1, fps, rate, vn, an);
    let sid = adopt(s, seq);
    let (mut vi, mut ai, mut count) = (0usize, 0usize, 0usize);
    let mut seen: Vec<(String, i64, i64, i64, Id)> = vec![];
    for t in &tracks {
        let video = t["kind"] == "video";
        // Pictures are listed bottom first; the sequence keeps its top track first.
        let ti = if video { vn - 1 - vi.min(vn - 1) } else { vn + ai.min(an - 1) };
        if video { vi += 1 } else { ai += 1 }
        for c in t["clips"].as_array().into_iter().flatten() {
            let path = c["path"].as_str().unwrap_or("").to_string();
            let key = if path.is_empty() { format!("name:{}", c["name"].as_str().unwrap_or("")) } else { path };
            let Some(mid) = by_path.iter().find(|(k, _)| *k == key).map(|(_, m)| *m) else { continue };
            let (start, dur, src_in) = (fps.snap(secs(c["start"].as_f64().unwrap_or(0.0))), fps.snap(secs(c["dur"].as_f64().unwrap_or(0.0))).max(fps.frame()), secs(c["srcIn"].as_f64().unwrap_or(0.0)));
            let nm = s.project.media(mid).map(|m| m.name.clone()).unwrap_or_default();
            let cid = s.project.new_id();
            let mut clip = blank_clip(cid, &nm, start, dur);
            clip.media = Some(mid);
            clip.src_in = src_in;
            // A picture and a sound of the same part of the same file belong together.
            let tag = (key.clone(), start, dur, src_in);
            if let Some(other) = seen.iter().find(|x| (x.0.clone(), x.1, x.2, x.3) == tag).map(|x| x.4) {
                let link = s.project.seq.clip(other).and_then(|o| o.link).unwrap_or_else(|| s.project.new_id());
                clip.link = Some(link);
                if let Some(o) = s.project.seq.clip_mut(other) {
                    o.link = Some(link);
                }
            }
            seen.push((tag.0, tag.1, tag.2, tag.3, cid));
            s.project.seq.tracks[ti].insert(clip);
            count += 1;
        }
    }
    s.selection.clear();
    Ok(json!({ "sequence": sid, "name": name, "clips": count, "offline": offline, "files": by_path.len() }))
}
