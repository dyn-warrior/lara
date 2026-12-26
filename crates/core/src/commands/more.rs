//! More commands: labels, track targeting, sliding and rolling edits, ranges and chapters,
//! gaps, history, and clean-up of the library.

use super::*;
use crate::model::TrackKind;

pub static MORE: &[Command] = &[
    // Labels and finding things
    cmd!("clip.label", "Colour label", "Clips", "", true, clip_label, "Tag clips with a colour so they are easy to find again.", [
        CLIPS,
        opt("label", "text", "Colour name, for example violet, mango or forest. Leave out to remove the label."),
    ]),
    cmd!("edit.select-label-group", "Select clips with the same label", "Edit", "", false, select_label_group, "Select every clip that has the same colour label as the selected clip.", [opt("label", "text", "Or name a colour.")]),
    cmd!("edit.select-all-matching", "Select clips from the same file", "Edit", "", false, select_matching, "Select every clip that plays the same file as the selected clip.", []),
    cmd!("edit.find", "Find clips by name", "Edit", "Ctrl+F", false, edit_find, "Select the clips whose name contains some words.", [req("text", "text", "The words to look for.")]),
    cmd!("edit.find-next", "Find next", "Edit", "F3", false, edit_find_next, "Jump to the next clip that matches the last search.", []),
    cmd!("edit.paste-attributes", "Paste look and sound settings", "Edit", "Ctrl+Alt+V", true, paste_attributes, "Give the selected clips the size, position, loudness and fades of the copied clip.", [
        opt("which", "choice:all|picture|sound", "What to copy over."),
    ]),
    cmd!("edit.remove-attributes", "Reset look and sound settings", "Edit", "", true, remove_attributes, "Put the selected clips back to their original size, position and loudness.", [
        CLIPS,
        opt("which", "choice:all|picture|sound", "What to reset."),
    ]),
    cmd!("edit.ripple-delete-head", "Delete from clip start to playhead", "Edit", "Q", true, ripple_delete_head, "Remove the start of the clip under the playhead and close the gap.", [CLIPS]),
    cmd!("edit.remove-unused", "Remove unused files from library", "Library", "", true, remove_unused, "Take every library file that is not on the timeline out of the library.", []),
    cmd!("edit.consolidate-duplicates", "Merge duplicate files in library", "Library", "", true, consolidate_duplicates, "When the same file was added twice, keep one copy and point the clips at it.", []),
    // Fitting
    cmd!("clip.fit", "Fit to frame", "Clips", "", true, clip_fit, "Show the whole picture inside the frame.", [CLIPS]),
    cmd!("clip.fill", "Fill the frame", "Clips", "", true, clip_fill, "Enlarge the picture until it covers the whole frame, cropping the edges.", [CLIPS]),
    // Groups
    cmd!("clip.group", "Group clips", "Clips", "Ctrl+G", true, clip_group, "Make clips select together.", [CLIPS]),
    cmd!("clip.ungroup", "Ungroup clips", "Clips", "", true, clip_ungroup, "Let grouped clips be selected one at a time again.", [CLIPS]),
    // Track targeting
    cmd!("timeline.set-targeting", "Aim at a track", "Tracks", "", true, set_targeting, "Targeted tracks receive new clips and cuts made without a selection.", [
        req("track", "track", "Which track."),
        opt("on", "bool", "Leave out to switch."),
    ]),
    cmd!("timeline.toggle-target", "Aim at track by number", "Tracks", "", true, toggle_target, "Switch targeting for V1, V2… (picture tracks counted from the bottom) or A1, A2… (sound tracks counted from the top).", [
        req("kind", "choice:video|audio", "Picture or sound."),
        req("number", "number", "1 is the main track of that kind."),
    ]),
    cmd!("timeline.toggle-all-targets", "Aim at all tracks of one kind", "Tracks", "", true, toggle_all_targets, "Switch targeting for every picture or every sound track at once.", [
        req("kind", "choice:video|audio", "Picture or sound."),
        opt("on", "bool", "Leave out to switch."),
    ]),
    cmd!("timeline.move-targets", "Move aim up or down", "Tracks", "", true, move_targets, "Shift the targeted tracks of one kind by a row.", [
        req("kind", "choice:video|audio", "Picture or sound."),
        req("by", "number", "Rows. Negative is up."),
    ]),
    cmd!("timeline.mute-targeted", "Mute targeted sound tracks", "Tracks", "", true, mute_targeted, "Silence (or bring back) every targeted sound track.", [opt("on", "bool", "Leave out to switch.")]),
    cmd!("timeline.solo-targeted", "Solo targeted sound tracks", "Tracks", "", true, solo_targeted, "Hear only the targeted sound tracks.", [opt("on", "bool", "Leave out to switch.")]),
    cmd!("timeline.hide-targeted", "Hide targeted picture tracks", "Tracks", "", true, hide_targeted, "Hide (or show) every targeted picture track.", [opt("on", "bool", "Leave out to switch.")]),
    // Selecting along the timeline
    cmd!("timeline.select-clip-at-playhead", "Select clips under the playhead", "Edit", "D", false, select_at_playhead, "Select every clip under the playhead on targeted tracks.", []),
    cmd!("timeline.select-next-clip", "Select next clip", "Edit", "Ctrl+Down", false, select_next, "Move the selection to the next clip on the same track.", []),
    cmd!("timeline.select-prev-clip", "Select previous clip", "Edit", "Ctrl+Up", false, select_prev, "Move the selection to the previous clip on the same track.", []),
    // Slide, roll, stretch
    cmd!("timeline.slide", "Slide", "Clips", "", true, timeline_slide, "Move a clip while its neighbours give or take the time, so the whole stays the same length.", [
        opt("clip", "clip", "Which clip."),
        opt("by", "seconds", "How far. Negative is earlier."),
        opt("frames", "number", "Or a number of frames."),
    ]),
    cmd!("timeline.roll", "Roll an edit", "Clips", "", true, timeline_roll, "Move the cut between two clips earlier or later without changing the length.", [
        opt("clip", "clip", "The clip before the cut."),
        opt("by", "seconds", "How far. Negative is earlier."),
        opt("frames", "number", "Or a number of frames."),
    ]),
    cmd!("timeline.rate-stretch", "Stretch to a length", "Clips", "R", true, rate_stretch, "Drag a clip's end to a new place and change its speed so all of it still shows.", [
        opt("clip", "clip", "Which clip."),
        req("to", "seconds", "New end time."),
    ]),
    // Playhead
    cmd!("playhead.to-selection", "Go to selected clip", "Playhead", "", false, to_selection, "Move the playhead to the start or end of the selected clip.", [req("edge", "choice:start|end", "Which end.")]),
    cmd!("playhead.next-gap", "Go to next gap", "Playhead", "", false, next_gap, "Move the playhead to the next empty space on a track.", [opt("track", "track", "Only this track.")]),
    cmd!("playhead.prev-gap", "Go to previous gap", "Playhead", "", false, prev_gap, "Move the playhead to the previous empty space on a track.", [opt("track", "track", "Only this track.")]),
    cmd!("mark.go-to-in", "Go to In point", "In and Out", "Shift+I", false, go_in, "Move the playhead to the In point.", []),
    cmd!("mark.go-to-out", "Go to Out point", "In and Out", "Shift+O", false, go_out, "Move the playhead to the Out point.", []),
    cmd!("mark.clear-in", "Clear In point", "In and Out", "Ctrl+Shift+I", false, clear_in, "Remove the In point.", []),
    cmd!("mark.clear-out", "Clear Out point", "In and Out", "Ctrl+Shift+O", false, clear_out, "Remove the Out point.", []),
    // Markers
    cmd!("marker.add-range", "Add range marker", "Markers", "", true, marker_range, "Mark a stretch of time.", [
        opt("from", "seconds", "Start. Leave out for the playhead."),
        opt("to", "seconds", "End. Leave out to use the Out point."),
        opt("name", "text", "What the note says."),
    ]),
    cmd!("marker.add-range-in-out", "Add range marker from In to Out", "Markers", "", true, marker_range_in_out, "Turn the In and Out points into a range marker.", [opt("name", "text", "What the note says.")]),
    cmd!("marker.add-chapter", "Add chapter", "Markers", "", true, marker_chapter, "Mark where a chapter starts, for the chapter list in the exported video.", [opt("at", "seconds", "Leave out for the playhead."), opt("name", "text", "Chapter title.")]),
    cmd!("marker.add-flash-cue", "Add flash cue", "Markers", "", true, marker_flash, "Mark a moment where a screen should flash, for presentations.", [opt("at", "seconds", "Leave out for the playhead."), opt("name", "text", "Note.")]),
    cmd!("marker.export-csv", "Markers as a spreadsheet", "Markers", "", false, marker_csv, "List every marker as comma-separated text that opens in a spreadsheet.", [opt("path", "text", "Where to save the file. Leave out to just get the text.")]),
    // Gaps and cuts
    cmd!("timeline.lift", "Lift out the marked part", "Timeline", "", true, timeline_lift, "Remove the part between In and Out and leave an empty space.", [opt("tracks", "tracks", "Only these tracks.")]),
    cmd!("timeline.join-through-edits", "Join cuts that show nothing", "Timeline", "", true, join_through_edits, "Merge neighbouring clips that were cut but still play on without a break.", [opt("track", "track", "Only this track.")]),
    cmd!("timeline.through-edits", "Find cuts that show nothing", "Timeline", "", false, through_edits, "List the places where a clip was cut but still plays on without a break.", []),
    // History
    cmd!("history.list", "What you did", "Edit", "", false, history_list, "The changes that can still be undone, newest first.", []),
    cmd!("history.clear", "Forget what you did", "Edit", "", false, history_clear, "Throw away the undo list to free memory. This cannot be undone.", []),
    cmd!("history.delete-redoable", "Forget what you undid", "Edit", "", false, history_drop_redo, "Throw away the redo list.", []),
];

// ---------------------------------------------------------------------------------------------

const LABELS: &[&str] = &[
    "violet", "iris", "caribbean", "lavender", "cerulean", "forest", "rose", "mango", "purple", "blue", "teal", "magenta", "tan", "green", "brown", "yellow",
];

fn clip_label(s: &mut Session, p: &Value) -> Result<Value> {
    let list = targets(s, p)?;
    let label = text(p, "label").map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty());
    if let Some(l) = &label {
        if !LABELS.contains(&l.as_str()) {
            bail!("\"{l}\" is not a label colour. Choose one of: {}.", LABELS.join(", "));
        }
    }
    for c in list {
        s.project.seq.clip_mut(c).unwrap().label = label.clone();
    }
    Ok(json!({}))
}

fn select_label_group(s: &mut Session, p: &Value) -> Result<Value> {
    let want = match text(p, "label") {
        Some(l) => l.to_lowercase(),
        None => {
            let first = s.selection.first().and_then(|c| s.project.seq.clip(*c)).and_then(|c| c.label.clone());
            match first {
                Some(l) => l,
                None => bail!("Select a clip that has a colour label first."),
            }
        }
    };
    s.selection = s.project.seq.clips().filter(|c| c.label.as_deref() == Some(want.as_str())).map(|c| c.id).collect();
    Ok(json!({ "selection": s.selection }))
}

fn select_matching(s: &mut Session, _: &Value) -> Result<Value> {
    let seq = &s.project.seq;
    let media: Vec<Id> = s.selection.iter().filter_map(|c| seq.clip(*c)).filter_map(|c| c.media).collect();
    if media.is_empty() {
        bail!("Select a clip that plays a file first.");
    }
    s.selection = seq.clips().filter(|c| c.media.map_or(false, |m| media.contains(&m))).map(|c| c.id).collect();
    Ok(json!({ "selection": s.selection }))
}

fn matches(s: &Session) -> Vec<Id> {
    let term = s.find_term.to_lowercase();
    let mut hits: Vec<(Tick, Id)> = s
        .project
        .seq
        .clips()
        .filter(|c| c.name.to_lowercase().contains(&term) || c.text.as_ref().map_or(false, |t| t.content.to_lowercase().contains(&term)))
        .map(|c| (c.start, c.id))
        .collect();
    hits.sort();
    hits.into_iter().map(|(_, id)| id).collect()
}

fn edit_find(s: &mut Session, p: &Value) -> Result<Value> {
    s.find_term = need(text(p, "text"), "some words to look for")?.trim().to_string();
    let hits = matches(s);
    if hits.is_empty() {
        bail!("No clip has \"{}\" in its name.", s.find_term);
    }
    s.selection = hits.clone();
    Ok(json!({ "found": hits.len() }))
}

fn edit_find_next(s: &mut Session, _: &Value) -> Result<Value> {
    if s.find_term.is_empty() {
        bail!("Search for something first.");
    }
    let hits = matches(s);
    let at = s.playhead;
    let next = hits.iter().copied().find(|c| s.project.seq.clip(*c).map_or(false, |c| c.start > at)).or(hits.first().copied());
    let Some(c) = next else { bail!("No clip has \"{}\" in its name.", s.find_term) };
    let start = s.project.seq.clip(c).unwrap().start;
    s.selection = vec![c];
    go(s, start)
}

fn which(p: &Value) -> (bool, bool) {
    match text(p, "which") {
        Some("picture") => (true, false),
        Some("sound") => (false, true),
        _ => (true, true),
    }
}

fn paste_attributes(s: &mut Session, p: &Value) -> Result<Value> {
    let Some((_, _, from)) = s.clipboard.first().cloned() else { bail!("Copy a clip first, then select the clips to give its settings to.") };
    let list = targets(s, p)?;
    let (picture, sound) = which(p);
    for c in list {
        let c = s.project.seq.clip_mut(c).unwrap();
        if picture {
            (c.x, c.y, c.scale, c.rotation, c.opacity) = (from.x, from.y, from.scale, from.rotation, from.opacity);
        }
        if sound {
            c.volume = from.volume;
        }
        c.fade_in = from.fade_in.min(c.dur);
        c.fade_out = from.fade_out.min(c.dur - c.fade_in);
    }
    Ok(json!({}))
}

fn remove_attributes(s: &mut Session, p: &Value) -> Result<Value> {
    let list = targets(s, p)?;
    let (picture, sound) = which(p);
    for c in list {
        let c = s.project.seq.clip_mut(c).unwrap();
        if picture {
            (c.x, c.y, c.scale, c.rotation, c.opacity) = (0.0, 0.0, 1.0, 0.0, 1.0);
        }
        if sound {
            c.volume = 0.0;
        }
        c.fade_in = 0;
        c.fade_out = 0;
    }
    Ok(json!({}))
}

pub(super) fn ripple_delete_head(s: &mut Session, p: &Value) -> Result<Value> {
    let at = s.playhead;
    let list = match ids(p, "clips") {
        Some(l) => l,
        None if !s.selection.is_empty() => s.selection.clone(),
        None => s.project.seq.clips().filter(|c| c.start < at && at < c.end()).map(|c| c.id).collect(),
    };
    let seq = &s.project.seq;
    let all = seq.with_links(&list.into_iter().filter(|c| seq.clip(*c).map_or(false, |c| c.start < at && at < c.end())).collect::<Vec<_>>());
    if all.is_empty() {
        bail!("Put the playhead inside a clip first.");
    }
    let Project { seq, next_id, .. } = &mut s.project;
    let start = all.iter().filter_map(|c| seq.clip(*c)).map(|c| c.start).min().unwrap();
    for c in &all {
        let (ti, _) = seq.find(*c).unwrap();
        unlocked(seq, ti)?;
        let from = seq.clip(*c).unwrap().start;
        seq.tracks[ti].clear(from, at, next_id);
    }
    seq.close(start, at);
    s.playhead = start;
    Ok(json!({}))
}

fn remove_unused(s: &mut Session, _: &Value) -> Result<Value> {
    let used: Vec<Id> = s.project.seq.clips().filter_map(|c| c.media).collect();
    let before = s.project.media.len();
    s.project.media.retain(|m| used.contains(&m.id));
    let n = before - s.project.media.len();
    if n == 0 {
        bail!("Every file in the library is already used.");
    }
    Ok(json!({ "removed": n }))
}

fn consolidate_duplicates(s: &mut Session, _: &Value) -> Result<Value> {
    let mut keep: HashMap<String, Id> = HashMap::new();
    let mut swap: HashMap<Id, Id> = HashMap::new();
    for m in &s.project.media {
        if m.subclip_of.is_some() {
            continue;
        }
        let key = m.path.to_lowercase();
        match keep.get(&key) {
            Some(first) => {
                swap.insert(m.id, *first);
            }
            None => {
                keep.insert(key, m.id);
            }
        }
    }
    if swap.is_empty() {
        bail!("There are no duplicate files in the library.");
    }
    for tr in &mut s.project.seq.tracks {
        for c in &mut tr.clips {
            if let Some(m) = c.media.and_then(|m| swap.get(&m)) {
                c.media = Some(*m);
            }
        }
    }
    s.project.media.retain(|m| !swap.contains_key(&m.id));
    Ok(json!({ "merged": swap.len() }))
}

fn fit_scale(s: &Session, c: &Clip, fill: bool) -> f64 {
    let Some(m) = c.media.and_then(|id| s.project.media(id)).filter(|m| m.width > 0 && m.height > 0) else { return 1.0 };
    let (kw, kh) = (s.project.seq.width as f64 / m.width as f64, s.project.seq.height as f64 / m.height as f64);
    if fill { kw.max(kh) / kw.min(kh) } else { 1.0 }
}

fn clip_fit(s: &mut Session, p: &Value) -> Result<Value> {
    for id in targets(s, p)? {
        let k = fit_scale(s, s.project.seq.clip(id).unwrap(), false);
        let c = s.project.seq.clip_mut(id).unwrap();
        (c.scale, c.x, c.y) = (k, 0.0, 0.0);
    }
    Ok(json!({}))
}

fn clip_fill(s: &mut Session, p: &Value) -> Result<Value> {
    for id in targets(s, p)? {
        let k = fit_scale(s, s.project.seq.clip(id).unwrap(), true);
        let c = s.project.seq.clip_mut(id).unwrap();
        (c.scale, c.x, c.y) = (k, 0.0, 0.0);
    }
    Ok(json!({}))
}

fn clip_group(s: &mut Session, p: &Value) -> Result<Value> {
    let list = targets(s, p)?;
    if list.len() < 2 {
        bail!("Select two or more clips to group.");
    }
    let g = s.project.new_id();
    for c in list {
        s.project.seq.clip_mut(c).unwrap().group = Some(g);
    }
    Ok(json!({}))
}

fn clip_ungroup(s: &mut Session, p: &Value) -> Result<Value> {
    let list = targets(s, p)?;
    let groups: Vec<Id> = list.iter().filter_map(|c| s.project.seq.clip(*c).and_then(|c| c.group)).collect();
    for tr in &mut s.project.seq.tracks {
        for c in &mut tr.clips {
            if c.group.map_or(false, |g| groups.contains(&g)) {
                c.group = None;
            }
        }
    }
    Ok(json!({}))
}

// ---- targeting -----------------------------------------------------------------------------

fn kind_of(p: &Value) -> Result<TrackKind> {
    match text(p, "kind") {
        Some("video") => Ok(TrackKind::Video),
        Some("audio") => Ok(TrackKind::Audio),
        _ => bail!("Say whether it is a video track or a sound track."),
    }
}

/// Picture tracks are counted from the bottom (V1 is the main one); sound tracks from the top.
fn numbered(seq: &Sequence, kind: TrackKind) -> Vec<usize> {
    let mut v = kind_tracks(seq, kind);
    if kind == TrackKind::Video {
        v.reverse();
    }
    v
}

fn set_targeting(s: &mut Session, p: &Value) -> Result<Value> {
    let ti = track_index(&s.project.seq, need(id(p, "track"), "a track")?)?;
    let t = &mut s.project.seq.tracks[ti];
    t.target = switch(t.target, p);
    Ok(json!({ "on": t.target }))
}

fn toggle_target(s: &mut Session, p: &Value) -> Result<Value> {
    let kind = kind_of(p)?;
    let n = need(whole(p, "number"), "a track number")?;
    let rows = numbered(&s.project.seq, kind);
    let Some(ti) = (n >= 1).then(|| rows.get(n as usize - 1)).flatten().copied() else {
        bail!("There is no {} track number {n}.", if kind == TrackKind::Video { "picture" } else { "sound" });
    };
    let t = &mut s.project.seq.tracks[ti];
    t.target = !t.target;
    Ok(json!({ "on": t.target }))
}

fn toggle_all_targets(s: &mut Session, p: &Value) -> Result<Value> {
    let kind = kind_of(p)?;
    let rows = kind_tracks(&s.project.seq, kind);
    let on = flag(p, "on").unwrap_or(!rows.iter().all(|i| s.project.seq.tracks[*i].target));
    for i in rows {
        s.project.seq.tracks[i].target = on;
    }
    Ok(json!({ "on": on }))
}

fn move_targets(s: &mut Session, p: &Value) -> Result<Value> {
    let kind = kind_of(p)?;
    let by = need(whole(p, "by"), "how many rows to move")?;
    let rows = kind_tracks(&s.project.seq, kind);
    let flags: Vec<bool> = rows.iter().map(|i| s.project.seq.tracks[*i].target).collect();
    let mut next = vec![false; rows.len()];
    for (r, on) in flags.iter().enumerate() {
        if *on {
            let to = (r as i64 + by).clamp(0, rows.len() as i64 - 1) as usize;
            next[to] = true;
        }
    }
    for (r, i) in rows.iter().enumerate() {
        s.project.seq.tracks[*i].target = next[r];
    }
    Ok(json!({}))
}

fn targeted<'a>(s: &'a mut Session, kind: TrackKind) -> impl Iterator<Item = &'a mut Track> {
    s.project.seq.tracks.iter_mut().filter(move |t| t.kind == kind && t.target)
}

fn mute_targeted(s: &mut Session, p: &Value) -> Result<Value> {
    let on = flag(p, "on").unwrap_or_else(|| !s.project.seq.tracks.iter().filter(|t| t.kind == TrackKind::Audio && t.target).all(|t| t.muted));
    targeted(s, TrackKind::Audio).for_each(|t| t.muted = on);
    Ok(json!({ "on": on }))
}

fn solo_targeted(s: &mut Session, p: &Value) -> Result<Value> {
    let on = flag(p, "on").unwrap_or_else(|| !s.project.seq.tracks.iter().filter(|t| t.kind == TrackKind::Audio && t.target).all(|t| t.solo));
    targeted(s, TrackKind::Audio).for_each(|t| t.solo = on);
    Ok(json!({ "on": on }))
}

fn hide_targeted(s: &mut Session, p: &Value) -> Result<Value> {
    let on = flag(p, "on").unwrap_or_else(|| !s.project.seq.tracks.iter().filter(|t| t.kind == TrackKind::Video && t.target).all(|t| t.hidden));
    targeted(s, TrackKind::Video).for_each(|t| t.hidden = on);
    Ok(json!({ "on": on }))
}

// ---- selecting -----------------------------------------------------------------------------

fn select_at_playhead(s: &mut Session, _: &Value) -> Result<Value> {
    let at = s.playhead;
    s.selection = s.project.seq.tracks.iter().filter(|t| t.target).flat_map(|t| t.clips.iter()).filter(|c| c.start <= at && at < c.end()).map(|c| c.id).collect();
    if s.selection.is_empty() {
        bail!("There is no clip under the playhead on the targeted tracks.");
    }
    Ok(json!({ "selection": s.selection }))
}

fn step_selection(s: &mut Session, forward: bool) -> Result<Value> {
    let Some(&cur) = s.selection.first() else { bail!("Select a clip first.") };
    let Some((ti, ci)) = s.project.seq.find(cur) else { bail!("Select a clip first.") };
    let clips = &s.project.seq.tracks[ti].clips;
    let to = if forward { clips.get(ci + 1) } else { ci.checked_sub(1).and_then(|i| clips.get(i)) };
    let Some(c) = to else { bail!("There is no {} clip on this track.", if forward { "next" } else { "previous" }) };
    s.selection = vec![c.id];
    Ok(json!({ "selection": s.selection }))
}

fn select_next(s: &mut Session, _: &Value) -> Result<Value> {
    step_selection(s, true)
}
fn select_prev(s: &mut Session, _: &Value) -> Result<Value> {
    step_selection(s, false)
}

// ---- slide, roll, stretch ------------------------------------------------------------------

fn amount(s: &Session, p: &Value) -> Result<Tick> {
    let fps = s.project.seq.fps;
    match (num(p, "by"), whole(p, "frames")) {
        (Some(by), _) => Ok(fps.snap(secs(by))),
        (None, Some(n)) => Ok(fps.time_of(n) ),
        _ => bail!("Say how far, in seconds or frames."),
    }
}

fn one_clip(s: &Session, p: &Value) -> Result<Id> {
    id(p, "clip").or_else(|| s.selection.first().copied()).ok_or_else(|| EditError("Select a clip first.".into()))
}

fn timeline_slide(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = one_clip(s, p)?;
    let want = amount(s, p)?;
    let media = s.project.media.clone();
    let seq = &mut s.project.seq;
    let Some((ti, ci)) = seq.find(cid) else { bail!("That clip is no longer on the timeline.") };
    unlocked(seq, ti)?;
    let clips = &seq.tracks[ti].clips;
    let c = &clips[ci];
    let (prev, next) = (ci.checked_sub(1).map(|i| &clips[i]), clips.get(ci + 1));
    let touching = |a: Option<&Clip>, b: Option<&Clip>| a.zip(b).map_or(false, |(a, b)| a.end() == b.start);
    // Sliding needs a neighbour on each side that touches the clip, to trade time with.
    let (Some(pv), Some(nx)) = (prev.filter(|p| touching(Some(p), Some(c))), next.filter(|n| touching(Some(c), Some(n)))) else {
        bail!("Slide needs a clip right before and right after this one to trade time with.");
    };
    let spare = |c: &Clip, tail: bool| -> Tick {
        let m = c.media.and_then(|id| media.iter().find(|m| m.id == id)).filter(|m| m.kind != MediaKind::Image);
        match (m, tail) {
            (None, _) => Tick::MAX / 4,
            (Some(m), true) => ((m.limit_range().1 - c.src_in) as f64 / c.speed) as Tick - c.dur,
            (Some(m), false) => ((c.src_in - m.limit_range().0).max(0) as f64 / c.speed) as Tick,
        }
    };
    // Earlier (negative): previous clip shortens, next clip grows at its start.
    let lo = -(pv.dur - seq.fps.frame()).max(0).min(spare(nx, false));
    let hi = (nx.dur - seq.fps.frame()).max(0).min(spare(pv, true));
    let d = want.clamp(lo, hi);
    if d == 0 {
        return Ok(json!({ "by": 0.0 }));
    }
    let (pid, nid) = (pv.id, nx.id);
    let moved = seq.clip_mut(cid).unwrap();
    moved.start += d;
    let p = seq.clip_mut(pid).unwrap();
    p.dur += d;
    let n = seq.clip_mut(nid).unwrap();
    n.src_in += n.src_len(d);
    n.start += d;
    n.dur -= d;
    Ok(json!({ "by": to_secs(d) }))
}

pub(super) fn timeline_roll(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = one_clip(s, p)?;
    let want = amount(s, p)?;
    let media = s.project.media.clone();
    let seq = &mut s.project.seq;
    let Some((ti, ci)) = seq.find(cid) else { bail!("That clip is no longer on the timeline.") };
    unlocked(seq, ti)?;
    let clips = &seq.tracks[ti].clips;
    let (l, r) = (&clips[ci], clips.get(ci + 1));
    let Some(r) = r.filter(|r| r.start == l.end()) else { bail!("Roll needs another clip right after this one.") };
    let room = |c: &Clip, tail: bool| -> Tick {
        match c.media.and_then(|id| media.iter().find(|m| m.id == id)).filter(|m| m.kind != MediaKind::Image) {
            None => Tick::MAX / 4,
            Some(m) if tail => ((m.limit_range().1 - c.src_in) as f64 / c.speed) as Tick - c.dur,
            Some(m) => ((c.src_in - m.limit_range().0).max(0) as f64 / c.speed) as Tick,
        }
    };
    let frame = seq.fps.frame();
    let lo = -(l.dur - frame).max(0).min(room(r, false));
    let hi = (r.dur - frame).max(0).min(room(l, true));
    let d = want.clamp(lo, hi);
    if d == 0 {
        return Ok(json!({ "by": 0.0 }));
    }
    let (lid, rid) = (l.id, r.id);
    seq.clip_mut(lid).unwrap().dur += d;
    let r = seq.clip_mut(rid).unwrap();
    r.src_in += r.src_len(d);
    r.start += d;
    r.dur -= d;
    Ok(json!({ "by": to_secs(d) }))
}

fn rate_stretch(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = one_clip(s, p)?;
    let to = time(s, p, "to").ok_or_else(|| EditError("Say where the clip should end.".into()))?;
    let seq = &mut s.project.seq;
    let Some((ti, ci)) = seq.find(cid) else { bail!("That clip is no longer on the timeline.") };
    unlocked(seq, ti)?;
    let frame = seq.fps.frame();
    let c = &seq.tracks[ti].clips[ci];
    let limit = seq.tracks[ti].clips.get(ci + 1).map_or(Tick::MAX / 4, |n| n.start);
    let end = to.min(limit).max(c.start + frame);
    let new_dur = end - c.start;
    let speed = (c.speed * c.dur as f64 / new_dur as f64).clamp(0.05, 100.0);
    let c = &mut seq.tracks[ti].clips[ci];
    c.speed = speed;
    c.dur = new_dur;
    fit_fades(c);
    Ok(json!({ "speed": speed }))
}

// ---- playhead and marks --------------------------------------------------------------------

fn to_selection(s: &mut Session, p: &Value) -> Result<Value> {
    let seq = &s.project.seq;
    let list: Vec<&Clip> = s.selection.iter().filter_map(|c| seq.clip(*c)).collect();
    if list.is_empty() {
        bail!("Select a clip first.");
    }
    let t = match text(p, "edge") {
        Some("start") => list.iter().map(|c| c.start).min().unwrap(),
        Some("end") => list.iter().map(|c| c.end()).max().unwrap(),
        _ => bail!("Say which end: start or end."),
    };
    go(s, t)
}

fn gap_edges(s: &Session, p: &Value) -> Result<Vec<Tick>> {
    let only = match id(p, "track") {
        Some(t) => Some(track_index(&s.project.seq, t)?),
        None => None,
    };
    let mut v = vec![];
    for (i, t) in s.project.seq.tracks.iter().enumerate() {
        if only.map_or(true, |o| o == i) {
            for (a, _) in gaps(t) {
                v.push(a);
            }
            // The empty space after the last clip is not a gap.
        }
    }
    v.sort_unstable();
    v.dedup();
    Ok(v)
}

fn next_gap(s: &mut Session, p: &Value) -> Result<Value> {
    match gap_edges(s, p)?.into_iter().find(|t| *t > s.playhead) {
        Some(t) => go(s, t),
        None => bail!("There is no gap after the playhead."),
    }
}

fn prev_gap(s: &mut Session, p: &Value) -> Result<Value> {
    match gap_edges(s, p)?.into_iter().rev().find(|t| *t < s.playhead) {
        Some(t) => go(s, t),
        None => bail!("There is no gap before the playhead."),
    }
}

fn go_in(s: &mut Session, _: &Value) -> Result<Value> {
    match s.project.seq.mark_in {
        Some(t) => go(s, t),
        None => bail!("There is no In point."),
    }
}

fn go_out(s: &mut Session, _: &Value) -> Result<Value> {
    match s.project.seq.mark_out {
        Some(t) => go(s, t),
        None => bail!("There is no Out point."),
    }
}

fn clear_in(s: &mut Session, _: &Value) -> Result<Value> {
    s.project.seq.mark_in = None;
    s.dirty = true;
    Ok(json!({}))
}

fn clear_out(s: &mut Session, _: &Value) -> Result<Value> {
    s.project.seq.mark_out = None;
    s.dirty = true;
    Ok(json!({}))
}

// ---- markers -------------------------------------------------------------------------------

fn put_marker(s: &mut Session, at: Tick, dur: Tick, name: &str, color: &str, kind: &str) -> Value {
    let mid = s.project.new_id();
    let markers = &mut s.project.seq.markers;
    markers.push(Marker { id: mid, at: at.max(0), name: name.to_string(), color: color.to_string(), dur: dur.max(0), kind: kind.to_string() });
    markers.sort_by_key(|m| m.at);
    json!({ "marker": mid })
}

fn marker_range(s: &mut Session, p: &Value) -> Result<Value> {
    let a = time(s, p, "from").unwrap_or(s.playhead);
    let b = time(s, p, "to").or(s.project.seq.mark_out).unwrap_or(a);
    if b <= a {
        bail!("The end of the range has to come after its start.");
    }
    Ok(put_marker(s, a, b - a, text(p, "name").unwrap_or(""), "#4FB3FF", "comment"))
}

fn marker_range_in_out(s: &mut Session, p: &Value) -> Result<Value> {
    let (Some(a), Some(b)) = (s.project.seq.mark_in, s.project.seq.mark_out) else { bail!("Set an In and an Out point first.") };
    Ok(put_marker(s, a, b - a, text(p, "name").unwrap_or(""), "#4FB3FF", "comment"))
}

fn marker_chapter(s: &mut Session, p: &Value) -> Result<Value> {
    let at = time(s, p, "at").unwrap_or(s.playhead);
    Ok(put_marker(s, at, 0, text(p, "name").unwrap_or("Chapter"), "#B58CFF", "chapter"))
}

fn marker_flash(s: &mut Session, p: &Value) -> Result<Value> {
    let at = time(s, p, "at").unwrap_or(s.playhead);
    Ok(put_marker(s, at, 0, text(p, "name").unwrap_or(""), "#FF6B5E", "flash"))
}

fn marker_csv(s: &mut Session, _: &Value) -> Result<Value> {
    let q = |x: &str| format!("\"{}\"", x.replace('"', "\"\""));
    let mut out = String::from("Name,Kind,Start (seconds),Length (seconds),Colour\n");
    for m in &s.project.seq.markers {
        out += &format!("{},{},{:.3},{:.3},{}\n", q(&m.name), m.kind, to_secs(m.at), to_secs(m.dur), m.color);
    }
    Ok(json!({ "csv": out, "count": s.project.seq.markers.len() }))
}

// ---- gaps and cuts -------------------------------------------------------------------------

fn timeline_lift(s: &mut Session, p: &Value) -> Result<Value> {
    let mut params = json!({ "ripple": false });
    if let Some(t) = p.get("tracks") {
        params["tracks"] = t.clone();
    }
    timeline_cut_out(s, &params)
}

/// Pairs of neighbouring clips on one track that are really one continuous piece.
fn through(tr: &Track) -> Vec<usize> {
    (0..tr.clips.len().saturating_sub(1))
        .filter(|i| {
            let (a, b) = (&tr.clips[*i], &tr.clips[*i + 1]);
            a.end() == b.start && a.media == b.media && a.media.is_some() && a.speed == b.speed && a.src_time(a.end()) == b.src_in
                && (a.x, a.y, a.scale, a.rotation, a.opacity, a.volume) == (b.x, b.y, b.scale, b.rotation, b.opacity, b.volume)
                && a.fade_out == 0 && b.fade_in == 0
        })
        .collect()
}

fn join_through_edits(s: &mut Session, p: &Value) -> Result<Value> {
    let only = match id(p, "track") {
        Some(t) => Some(track_index(&s.project.seq, t)?),
        None => None,
    };
    let mut joined = 0;
    for (ti, tr) in s.project.seq.tracks.iter_mut().enumerate() {
        if tr.locked || only.map_or(false, |o| o != ti) {
            continue;
        }
        while let Some(i) = through(tr).first().copied() {
            let b = tr.clips.remove(i + 1);
            let a = &mut tr.clips[i];
            a.dur += b.dur;
            a.fade_out = b.fade_out;
            joined += 1;
        }
    }
    if joined == 0 {
        bail!("There are no cuts that can be joined.");
    }
    Ok(json!({ "joined": joined }))
}

fn through_edits(s: &mut Session, _: &Value) -> Result<Value> {
    let mut at: Vec<f64> = vec![];
    for tr in &s.project.seq.tracks {
        for i in through(tr) {
            at.push(to_secs(tr.clips[i].end()));
        }
    }
    at.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Ok(json!({ "at": at }))
}

// ---- history -------------------------------------------------------------------------------

fn history_list(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({ "steps": s.history() }))
}

fn history_clear(s: &mut Session, _: &Value) -> Result<Value> {
    s.clear_history();
    Ok(json!({}))
}

fn history_drop_redo(s: &mut Session, _: &Value) -> Result<Value> {
    s.drop_redo();
    Ok(json!({}))
}
