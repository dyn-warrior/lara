//! Several sequences in one project: making them, switching between them in tabs, nesting clips into a sequence of their own,
//! and putting one sequence inside another.

use super::*;
use crate::model::{new_track, Clip, MediaKind, Sequence, Track, TrackKind};
use std::collections::BTreeMap;

pub static SEQUENCES: &[Command] = &[
    cmd!("file.new-sequence", "New sequence", "Project", "", true, new_sequence, "Make another sequence in this project and open it in a tab.", [
        opt("name", "text", "Name. Default Sequence 02 and so on."), opt("width", "number", "Picture width. Default 1920."), opt("height", "number", "Picture height. Default 1080."), opt("fps", "number", "Pictures a second. Default 23.976."),
        opt("sampleRate", "number", "Sound quality. Default 48000."), opt("video", "number", "How many picture tracks. Default 3."), opt("audio", "number", "How many sound tracks. Default 3."),
        opt("fromItem", "media", "Match the size and frame rate of this library file and put it on the new sequence."), opt("fromItems", "text", "Or several files (a list), put end to end."), opt("bin", "number", "Not used.")]),
    cmd!("file.new-sequence-from-clip", "New sequence from a clip", "Project", "", true, new_from_clip, "Make a sequence with the size and frame rate of a library file, with the file already on it.", [opt("items", "text", "Which library files (a list). Default the chosen ones.")]),
    cmd!("sequence.open", "Open a sequence", "Sequence", "", true, open, "Show another sequence in the timeline, in a tab of its own.", [req("item", "number", "The sequence: its library item, or its number.")]),
    cmd!("sequence.close", "Close a sequence tab", "Sequence", "", true, close, "Close a sequence's tab. The sequence stays in the project.", [opt("item", "number", "Which sequence. Default the open one.")]),
    cmd!("sequence.close-others", "Close the other tabs", "Sequence", "", true, close_others, "Close every sequence tab but one.", [opt("item", "number", "The one to keep. Default the open one.")]),
    cmd!("sequence.move-tab", "Move a sequence tab", "Sequence", "", true, move_tab, "Put a sequence's tab at another place along the row of tabs.", [opt("item", "number", "Which sequence. Default the open one."), req("index", "number", "Its new place, counting from 0.")]),
    cmd!("sequence.reveal-in-project", "Show the sequence in the library", "Sequence", "", false, reveal_in_project, "Choose the library item of a sequence.", [opt("item", "number", "Which sequence. Default the open one.")]),
    cmd!("sequence.make-subsequence", "Make a subsequence", "Sequence", "Shift+U", true, make_subsequence, "Make a new sequence from the stretch between the In and Out points (or under the chosen clips), and open it.", [opt("name", "text", "Name of the new sequence.")]),
    cmd!("clip.nest", "Nest the chosen clips", "Clips", "", true, nest, "Move the chosen clips into a sequence of their own and put that sequence on the timeline in their place as one clip.", [opt("name", "text", "Name of the nested sequence.")]),
    cmd!("sequence.nest-sequences", "Put sequences in as nests", "Sequence", "", true, nest_option, "When on, a sequence put on the timeline is one nested clip; when off, its clips go in one by one.", [opt("on", "bool", "On (default) or off. Leave out to switch.")]),
    cmd!("sequence.reveal-nested", "Open the nested sequence", "Sequence", "", true, reveal_nested, "For the chosen nested clip, open the sequence it stands for.", []),
];

// ---- helpers -----------------------------------------------------------------------------------

fn seq_id_of(s: &Session, p: &Value, k: &str) -> Result<Id> {
    match id(p, k) {
        Some(x) => {
            // A library item of a sequence, or the sequence itself.
            if let Some(m) = s.project.media(x).and_then(|m| m.seq) {
                return Ok(m);
            }
            if s.project.sequence(x).is_some() {
                return Ok(x);
            }
            bail!("That is not a sequence.")
        }
        None => Ok(s.project.seq.id),
    }
}

/// A new, empty sequence with the tracks asked for. Not yet part of the project.
pub(crate) fn blank_sequence(p: &mut Project, name: &str, w: u32, h: u32, fps: crate::time::Fps, rate: u32, video: usize, audio: usize) -> Sequence {
    let mut tracks: Vec<Track> = vec![];
    for i in (1..=video).rev() {
        let tid = p.new_id();
        tracks.push(new_track(tid, TrackKind::Video, &format!("Video {i}")));
    }
    for i in 1..=audio {
        let tid = p.new_id();
        tracks.push(new_track(tid, TrackKind::Audio, &format!("Audio {i}")));
    }
    let mut seq = p.seq.clone();
    seq.tracks = tracks;
    seq.markers.clear();
    seq.captions.clear();
    seq.buses.clear();
    seq.master = Default::default();
    seq.mark_in = None;
    seq.mark_out = None;
    seq.work_in = None;
    seq.work_out = None;
    seq.options.split = Default::default();
    seq.width = w;
    seq.height = h;
    seq.fps = fps;
    seq.sample_rate = rate;
    seq.id = p.new_id();
    seq.name = name.to_string();
    seq
}

pub(crate) fn next_name(p: &Project) -> String {
    let mut n = p.all_sequences().count() + 1;
    loop {
        let name = format!("Sequence {n:02}");
        if !p.all_sequences().any(|s| s.name == name) {
            return name;
        }
        n += 1;
    }
}

/// Add a finished sequence to the project, give it a library item, and open it.
pub(crate) fn adopt(s: &mut Session, seq: Sequence) -> Id {
    let sid = seq.id;
    s.project.others.push(seq);
    s.project.sequence_item(sid);
    s.project.open_sequence(sid);
    s.selection.clear();
    s.playhead = 0;
    sid
}

/// Copies of clips with new numbers, so no two clips in the project share one. Links, groups and effects are kept together.
fn fresh_copies(p: &mut Project, clips: &[Clip]) -> Vec<Clip> {
    let (mut links, mut groups, mut effects): (BTreeMap<Id, Id>, BTreeMap<Id, Id>, BTreeMap<Id, Id>) = Default::default();
    let mut out = vec![];
    for c in clips {
        let mut n = c.clone();
        n.id = p.new_id();
        if let Some(l) = c.link {
            n.link = Some(*links.entry(l).or_insert_with(|| p.new_id()));
        }
        if let Some(g) = c.group {
            n.group = Some(*groups.entry(g).or_insert_with(|| p.new_id()));
        }
        for e in n.effects.iter_mut() {
            let new = p.new_id();
            effects.insert(e.id, new);
            e.id = new;
        }
        for m in n.masks.iter_mut() {
            if let Some(x) = m.effect {
                m.effect = effects.get(&x).copied();
            }
        }
        out.push(n);
    }
    out
}

// ---- making sequences ---------------------------------------------------------------------------

fn new_sequence(s: &mut Session, p: &Value) -> Result<Value> {
    s.project.ensure_sequences();
    let from: Vec<Id> = super::footage::list_arg(p, "fromItems").or_else(|| id(p, "fromItem").map(|x| vec![x])).unwrap_or_default();
    let first = from.first().and_then(|m| s.project.media(*m)).cloned();
    if !from.is_empty() && first.is_none() {
        bail!("That file is not in the library.");
    }
    let (mut w, mut h, mut fps) = (num(p, "width").map(|x| x as u32), num(p, "height").map(|x| x as u32), num(p, "fps").map(fps_from));
    if let Some(m) = &first {
        if m.width > 0 && m.kind != MediaKind::Audio {
            w = w.or(Some(m.width));
            h = h.or(Some(m.height));
            fps = fps.or(Some(m.fps));
        }
    }
    let (w, h, fps) = (w.unwrap_or(1920), h.unwrap_or(1080), fps.unwrap_or(fps_from(23.976)));
    if w < 16 || h < 16 || w > 16384 || h > 16384 {
        bail!("The picture size must be between 16 and 16384 pixels.");
    }
    let name = text(p, "name").map(str::to_string).unwrap_or_else(|| next_name(&s.project));
    if s.project.all_sequences().any(|q| q.name == name) {
        bail!("There is already a sequence called \"{name}\".");
    }
    let rate = num(p, "sampleRate").map_or(48_000, |x| x as u32);
    let (video, audio) = (num(p, "video").map_or(3, |x| x as usize).clamp(1, 99), num(p, "audio").map_or(3, |x| x as usize).clamp(1, 99));
    let seq = blank_sequence(&mut s.project, &name, w, h, fps, rate, video, audio);
    let sid = adopt(s, seq);
    for m in from {
        let mut q = json!({ "media": m });
        if s.project.media(m).map_or(false, |x| x.kind == MediaKind::Image) {
            q["duration"] = json!(DEFAULT_STILL as f64 / crate::time::TPS as f64);
        }
        clip_add(s, &q)?;
    }
    s.selection.clear();
    Ok(json!({ "sequence": sid, "item": s.project.sequence_item(sid), "name": name }))
}

fn new_from_clip(s: &mut Session, p: &Value) -> Result<Value> {
    let items = super::footage::list_arg(p, "items").unwrap_or_else(|| s.lib_sel.clone());
    let items: Vec<Id> = items.into_iter().filter(|m| s.project.media(*m).map_or(false, |m| m.seq.is_none())).collect();
    let Some(first) = items.first().copied() else { bail!("Choose a library file first.") };
    let name = s.project.media(first).map(|m| m.name.rsplit_once('.').map_or(m.name.clone(), |x| x.0.to_string())).unwrap_or_default();
    let name = if s.project.all_sequences().any(|q| q.name == name) { next_name(&s.project) } else { name };
    new_sequence(s, &json!({ "fromItems": items, "name": name }))
}

fn make_subsequence(s: &mut Session, p: &Value) -> Result<Value> {
    s.project.ensure_sequences();
    let src = &s.project.seq;
    // The stretch: under the chosen clips, or between In and Out.
    let chosen: Vec<&Clip> = s.selection.iter().filter_map(|c| src.clip(*c)).collect();
    let (a, b) = if !chosen.is_empty() {
        (chosen.iter().map(|c| c.start).min().unwrap(), chosen.iter().map(|c| c.end()).max().unwrap())
    } else {
        (src.mark_in.unwrap_or(0), src.mark_out.unwrap_or(src.duration()))
    };
    if b <= a {
        bail!("There is nothing between the In and Out points. Set them, or choose clips.");
    }
    let mut kept: Vec<(usize, Clip)> = vec![];
    for (ti, t) in src.tracks.iter().enumerate() {
        for c in t.clips.iter().filter(|c| c.start < b && c.end() > a) {
            let mut n = c.clone();
            let (from, to) = (c.start.max(a), c.end().min(b));
            n.src_in = c.src_in + ((from - c.start) as f64 * c.speed).round() as Tick;
            n.start = from - a;
            n.dur = to - from;
            n.fade_in = n.fade_in.min(n.dur);
            n.fade_out = n.fade_out.min(n.dur);
            kept.push((ti, n));
        }
    }
    let name = text(p, "name").map(str::to_string).unwrap_or_else(|| format!("{} Subsequence", src.name));
    let name = if s.project.all_sequences().any(|q| q.name == name) { next_name(&s.project) } else { name };
    let (w, h, fps, rate) = (src.width, src.height, src.fps, src.sample_rate);
    let mut seq = blank_sequence(&mut s.project, &name, w, h, fps, rate, 1, 1);
    // Same tracks as the open sequence (new numbers), with the clips copied in.
    seq.tracks = s.project.seq.tracks.clone();
    for t in seq.tracks.iter_mut() {
        t.id = s.project.new_id();
        t.clips.clear();
    }
    let originals: Vec<Clip> = kept.iter().map(|(_, c)| c.clone()).collect();
    let copies = fresh_copies(&mut s.project, &originals);
    for ((ti, _), c) in kept.iter().zip(copies) {
        seq.tracks[*ti].clips.push(c);
    }
    for t in seq.tracks.iter_mut() {
        t.clips.sort_by_key(|c| c.start);
    }
    seq.markers = s.project.seq.markers.iter().filter(|m| m.at >= a && m.at < b).cloned().map(|mut m| { m.at -= a; m }).collect();
    let count = seq.clips().count();
    let sid = adopt(s, seq);
    Ok(json!({ "sequence": sid, "name": name, "clips": count }))
}

fn nest(s: &mut Session, p: &Value) -> Result<Value> {
    s.project.ensure_sequences();
    let ids = s.selection.clone();
    if ids.is_empty() {
        bail!("Choose the clips to nest first.");
    }
    let src = &s.project.seq;
    let mut moving: Vec<(usize, Clip)> = vec![];
    for c in ids.iter().filter_map(|c| src.find(*c)) {
        moving.push((c.0, src.tracks[c.0].clips[c.1].clone()));
    }
    // A linked clip travels with its partner.
    let links: Vec<Id> = moving.iter().filter_map(|(_, c)| c.link).collect();
    for (ti, t) in src.tracks.iter().enumerate() {
        for c in &t.clips {
            if c.link.map_or(false, |l| links.contains(&l)) && !moving.iter().any(|(_, m)| m.id == c.id) {
                moving.push((ti, c.clone()));
            }
        }
    }
    for (ti, _) in &moving {
        if src.tracks[*ti].locked {
            bail!("The track \"{}\" is locked. Unlock it first.", src.tracks[*ti].name);
        }
    }
    let t0 = moving.iter().map(|(_, c)| c.start).min().unwrap();
    let t1 = moving.iter().map(|(_, c)| c.end()).max().unwrap();
    let first_video = moving.iter().filter(|(ti, _)| src.tracks[*ti].kind == TrackKind::Video).map(|(ti, _)| *ti).max();
    let name = text(p, "name").map(str::to_string).unwrap_or_else(|| format!("Nested Sequence {:02}", s.project.all_sequences().count()));
    let name = if s.project.all_sequences().any(|q| q.name == name) { next_name(&s.project) } else { name };
    let (w, h, fps, rate) = (src.width, src.height, src.fps, src.sample_rate);
    let mut inner = blank_sequence(&mut s.project, &name, w, h, fps, rate, 1, 1);
    inner.tracks = s.project.seq.tracks.clone();
    for t in inner.tracks.iter_mut() {
        t.id = s.project.new_id();
        t.clips.clear();
    }
    let moved_ids: Vec<Id> = moving.iter().map(|(_, c)| c.id).collect();
    for (ti, mut c) in moving {
        c.start -= t0;
        inner.tracks[ti].clips.push(c);
    }
    for t in inner.tracks.iter_mut() {
        t.clips.sort_by_key(|c| c.start);
    }
    // Take them off the open sequence and set the nest in their place.
    for t in s.project.seq.tracks.iter_mut() {
        t.clips.retain(|c| !moved_ids.contains(&c.id));
    }
    let outer_track = first_video.map(|ti| s.project.seq.tracks[ti].id);
    let sid = inner.id;
    s.project.others.push(inner);
    let item = s.project.sequence_item(sid).unwrap();
    s.project.sync_sequence_items();
    let mut q = json!({ "media": item, "at": to_secs(t0), "mode": "overwrite" });
    if let Some(t) = outer_track {
        q["track"] = json!(t);
    }
    let r = clip_add(s, &q)?;
    // The nest lasts as long as what went into it.
    let want = t1 - t0;
    for cid in r["clips"].as_array().into_iter().flatten().filter_map(Value::as_u64) {
        if let Some(c) = s.project.seq.clip_mut(cid) {
            c.dur = want.min(c.dur.max(want));
        }
    }
    Ok(json!({ "sequence": sid, "item": item, "clips": r["clips"], "name": name }))
}

// ---- tabs ----------------------------------------------------------------------------------------

fn open(s: &mut Session, p: &Value) -> Result<Value> {
    s.project.ensure_sequences();
    let sid = seq_id_of(s, p, "item")?;
    if sid != s.project.seq.id {
        s.project.open_sequence(sid);
        s.selection.clear();
        s.playhead = 0;
    }
    Ok(json!({ "sequence": sid }))
}

fn close_tab(s: &mut Session, sid: Id) -> Result<()> {
    if !s.project.tabs.contains(&sid) {
        return Ok(());
    }
    if s.project.tabs.len() <= 1 {
        bail!("There has to be one sequence open. Open another before closing this one.");
    }
    let at = s.project.tabs.iter().position(|t| *t == sid).unwrap();
    s.project.tabs.remove(at);
    if s.project.seq.id == sid {
        let next = s.project.tabs[at.min(s.project.tabs.len() - 1)];
        s.project.open_sequence(next);
        s.selection.clear();
        s.playhead = 0;
    }
    Ok(())
}

fn close(s: &mut Session, p: &Value) -> Result<Value> {
    s.project.ensure_sequences();
    let sid = seq_id_of(s, p, "item")?;
    close_tab(s, sid)?;
    Ok(json!({ "closed": sid, "open": s.project.seq.id }))
}

fn close_others(s: &mut Session, p: &Value) -> Result<Value> {
    s.project.ensure_sequences();
    let keep = seq_id_of(s, p, "item")?;
    s.project.open_sequence(keep);
    s.project.tabs = vec![keep];
    s.selection.clear();
    Ok(json!({ "open": keep }))
}

fn move_tab(s: &mut Session, p: &Value) -> Result<Value> {
    s.project.ensure_sequences();
    let sid = seq_id_of(s, p, "item")?;
    let Some(at) = s.project.tabs.iter().position(|t| *t == sid) else { bail!("That sequence is not open in a tab.") };
    let to = need(num(p, "index"), "the new place")? as usize;
    let t = s.project.tabs.remove(at);
    let to = to.min(s.project.tabs.len());
    s.project.tabs.insert(to, t);
    Ok(json!({ "tabs": s.project.tabs }))
}

fn reveal_in_project(s: &mut Session, p: &Value) -> Result<Value> {
    s.project.ensure_sequences();
    let sid = seq_id_of(s, p, "item")?;
    let Some(item) = s.project.sequence_item(sid) else { bail!("That is not a sequence.") };
    s.lib_sel = vec![item];
    Ok(json!({ "item": item }))
}

fn nest_option(s: &mut Session, p: &Value) -> Result<Value> {
    let on = flag(p, "on").unwrap_or(s.project.seq.options.flatten_sequences);
    s.project.seq.options.flatten_sequences = !on;
    Ok(json!({ "on": on }))
}

fn reveal_nested(s: &mut Session, _: &Value) -> Result<Value> {
    s.project.ensure_sequences();
    let Some(c) = s.selection.iter().filter_map(|c| s.project.seq.clip(*c)).find(|c| c.media.and_then(|m| s.project.media(m)).map_or(false, |m| m.seq.is_some())) else { bail!("Choose a nested sequence clip first.") };
    let sid = s.project.media(c.media.unwrap()).and_then(|m| m.seq).unwrap();
    s.project.open_sequence(sid);
    s.selection.clear();
    s.playhead = 0;
    Ok(json!({ "sequence": sid }))
}

/// Put the clips of a sequence into the open one, one by one, starting at `at`, on the tracks of the same kind (counting from the bottom).
pub(crate) fn flatten_into(s: &mut Session, inner: Id, at: Tick) -> Result<Value> {
    let Some(src) = s.project.sequence(inner).cloned() else { bail!("That sequence is gone.") };
    let kinds = [TrackKind::Video, TrackKind::Audio];
    let mut made = vec![];
    let originals: Vec<(usize, Clip)> = src.tracks.iter().enumerate().flat_map(|(ti, t)| t.clips.iter().map(move |c| (ti, c.clone()))).collect();
    let copies = fresh_copies(&mut s.project, &originals.iter().map(|(_, c)| c.clone()).collect::<Vec<_>>());
    for ((ti, _), mut c) in originals.iter().zip(copies) {
        let kind = src.tracks[*ti].kind;
        debug_assert!(kinds.contains(&kind));
        // Which track of this kind it is, counting from the bottom of the list.
        let from_bottom = src.tracks.iter().skip(*ti + 1).filter(|t| t.kind == kind).count();
        let mine: Vec<usize> = (0..s.project.seq.tracks.len()).filter(|i| s.project.seq.tracks[*i].kind == kind).collect();
        if mine.is_empty() {
            continue;
        }
        let target = mine[mine.len().saturating_sub(1 + from_bottom.min(mine.len() - 1))];
        c.start += at;
        let (a, b) = (c.start, c.end());
        let Project { seq, next_id, .. } = &mut s.project;
        seq.tracks[target].clear(a, b, next_id);
        made.push(c.id);
        seq.tracks[target].insert(c);
    }
    s.selection = made.clone();
    Ok(json!({ "clips": made, "flattened": true }))
}
