//! The timeline as a whole: the work area, separate picture and sound marks, which markers show and
//! how they move, picking gaps, tidying a timeline, and jumping between a clip and its file.

use super::*;
use crate::model::{MediaKind, SplitMarks, TrackKind};
use crate::Source;

const PARTS: &str = "choice:videoIn|videoOut|audioIn|audioOut";

pub static SEQUENCE: &[Command] = &[
    // Separate marks for picture and sound
    cmd!("marker.split-mark", "Mark a picture or sound point", "In and Out", "", false, split_mark, "Set a separate In or Out point for the picture or for the sound, to make a split edit.", [
        req("part", PARTS, "Which point."), opt("at", "seconds", "Default the playhead."), opt("target", "choice:program|source", "The timeline or the source monitor.")]),
    cmd!("marker.go-to-split", "Go to a picture or sound point", "In and Out", "", false, go_to_split, "Move the playhead to a separate picture or sound point.", [
        req("part", PARTS, "Which point."), opt("target", "choice:program|source", "The timeline or the source monitor.")]),
    cmd!("marker.clear-split", "Clear picture and sound points", "In and Out", "", false, clear_split, "Remove one or all of the separate picture and sound points.", [
        opt("part", PARTS, "Leave out to clear all four."), opt("target", "choice:program|source", "The timeline or the source monitor.")]),
    // Which markers are shown and how they move
    cmd!("marker.show-all-colors", "Show markers of every colour", "Markers", "", true, show_all_colors, "Bring back every hidden marker colour.", []),
    cmd!("marker.filter-colors", "Hide or show marker colours", "Markers", "", true, filter_colors, "Choose which marker colours are shown. Give hidden (a list) to set them all, or one colour to switch.", [
        opt("hidden", "text", "The colours to hide (a list). Everything else is shown."), opt("color", "text", "One colour to hide or show."), opt("visible", "bool", "Show it (true) or hide it (false). Leave out to switch.")]),
    cmd!("marker.ripple-with-edits", "Markers move with edits", "Markers", "", true, ripple_markers, "When an edit opens or closes room on the timeline, the markers after it move too.", [opt("on", "bool", "Leave out to switch.")]),
    cmd!("marker.copy-with-clips", "Copying clips copies their markers", "Markers", "", true, copy_markers, "Markers under copied clips are pasted along with them.", [opt("on", "bool", "Leave out to switch.")]),
    // Gaps, effects, files
    cmd!("timeline.select-gap", "Select a gap", "Edit", "", false, select_gap, "Pick the empty stretch of a track at a time, so it can be closed.", [opt("track", "track", "Default the main picture track."), opt("at", "seconds", "Default the playhead.")]),
    cmd!("effects.select", "Pick an effect on a clip", "Effects", "", false, effect_select, "Choose the effect whose settings are being worked on.", [opt("clip", "clip", "Which clip."), opt("effect", "number", "The effect's id, or its place in the clip's list, from 0."), opt("none", "bool", "Pick nothing.")]),
    cmd!("edit.edit-original", "Open the original file", "Edit", "", false, edit_original, "Open the files of the selected clips in the program Windows uses for them.", [CLIPS]),
    cmd!("edit.paste-media", "Paste files", "Edit", "", true, paste_media, "Bring in files by their paths and put them on the timeline at the playhead.", [
        req("paths", "text", "Files or folders (a list)."), opt("insert", "bool", "Push later clips along instead of replacing what is there."), opt("place", "bool", "Put them on the timeline (default), or only add them to the library."),
        opt("bin", "number", "The library folder to put them in."), opt("infos", "text", "Filled in by Lara.")]),
    // The work area
    cmd!("sequence.work-area-bar", "Show the work area bar", "Timeline", "", true, work_bar, "Show or hide the bar over the ruler that marks the work area.", [opt("show", "bool", "Leave out to switch.")]),
    cmd!("sequence.set-work-area-in", "Start the work area here", "Timeline", "", true, work_in, "The work area is the part that is rendered and exported when asked for.", [opt("at", "seconds", "Default the playhead.")]),
    cmd!("sequence.set-work-area-out", "End the work area here", "Timeline", "", true, work_out, "Set where the work area ends.", [opt("at", "seconds", "Default the playhead.")]),
    cmd!("sequence.set-work-area", "Set the work area", "Timeline", "", true, work_area, "Set both ends of the work area; leave both out to use the In and Out points.", [opt("start", "seconds", "Where it starts."), opt("end", "seconds", "Where it ends.")]),
    cmd!("sequence.clear-work-area", "Clear the work area", "Timeline", "", true, work_clear, "Use the whole timeline again.", []),
    // Looking at the timeline
    cmd!("sequence.inspect", "Show the timeline's details", "Timeline", "", false, inspect, "Size, frame rate, length, tracks, markers and choices of the timeline.", [opt("item", "number", "Not used: a project has one timeline.")]),
    cmd!("sequence.selection-follows-playhead", "Selection follows the playhead", "Timeline", "", true, follow_playhead, "Moving the playhead selects the clips under it on the targeted tracks.", [opt("on", "bool", "Leave out to switch.")]),
    cmd!("sequence.show-through-edits", "Show through edits", "Timeline", "", true, show_through, "Mark the cuts that join two pieces of the same shot without a change.", [opt("on", "bool", "Leave out to switch.")]),
    cmd!("sequence.through-edits", "List through edits", "Timeline", "", false, list_through, "The cuts that join two pieces of the same shot without a change.", []),
    cmd!("sequence.show-duplicate-frame-markers", "Show repeated frames", "Timeline", "", true, show_duplicates, "Mark the parts of the timeline that show the same frames of a file as another part.", [opt("on", "bool", "Leave out to switch.")]),
    cmd!("sequence.duplicate-frames", "List repeated frames", "Timeline", "", false, list_duplicates, "The parts of files that are used more than once on the timeline.", []),
    cmd!("sequence.simplify", "Simplify the timeline", "Timeline", "", true, simplify, "Tidy the timeline: remove switched-off clips, empty tracks, gaps and effects. This timeline is changed in place; undo brings it back.", [
        opt("name", "text", "Not used: a project has one timeline."), opt("removeDisabled", "bool", "Remove switched-off clips. Default yes."), opt("removeEmptyTracks", "bool", "Remove tracks with nothing on them. Default yes."),
        opt("closeGaps", "bool", "Close the empty stretches on each track."), opt("moveClipsDown", "bool", "Move clips to the lowest track they fit on."), opt("removeVideoEffects", "bool", "Take effects off picture clips."),
        opt("removeAudioEffects", "bool", "Take effects off sound clips."), opt("removeText", "bool", "Remove text and titles."), opt("keep", "choice:both|video|audio", "Keep only the picture or only the sound.")]),
    cmd!("sequence.color-settings", "Colour settings of the timeline", "Colour", "", true, color_settings, "The colour space the timeline is edited in.", [
        opt("workingSpace", "text", "For example rec709."), opt("wideGamut", "bool", "Not available."), opt("autoToneMap", "bool", "Not available.")]),
    cmd!("sequence.match-frame", "Find this frame's file", "Source", "F", false, match_frame, "Open the file of the clip under the playhead in the source monitor, at the frame being shown.", []),
    cmd!("sequence.reverse-match-frame", "Find this frame on the timeline", "Source", "Shift+R", false, reverse_match_frame, "Move the playhead to the frame of the file shown in the source monitor, in the nearest clip that uses it.", []),
    cmd!("sequence.normalize-mix-track", "Set the loudest peak of the mix", "Mixer", "", true, normalize_mix, "Change the main output's level so the loudest moment of the mix reaches a level.", [
        opt("db", "number", "The level in dB below full scale; 0 is as loud as it can be. Default 0."), opt("peakDb", "number", "Filled in by Lara.")]),
    cmd!("sequence.transcribe", "Write down the timeline's speech", "Transcript", "", true, transcribe, "Listen to the speech of the sound on the timeline (or one sound track) and write it down.", [
        opt("track", "track", "One sound track. Leave out for all of them."), opt("model", "text", "Which recognition model."), opt("language", "text", "en, or auto."), opt("diarize", "bool", "Not available yet."),
        opt("maxSpeakers", "number", "Not used."), opt("items", "text", "Filled in by Lara."), opt("results", "text", "Filled in by Lara.")]),
];

fn nothing(p: &Value, k: &str) -> bool {
    p.get(k).map_or(true, Value::is_null)
}

// ---- separate picture and sound marks -------------------------------------------------------

fn source_side(p: &Value) -> bool {
    text(p, "target") == Some("source")
}

fn part_of(p: &Value) -> Result<String> {
    let part = need(text(p, "part"), "which point: videoIn, videoOut, audioIn or audioOut")?;
    if !["videoIn", "videoOut", "audioIn", "audioOut"].contains(&part) {
        bail!("The point is videoIn, videoOut, audioIn or audioOut.");
    }
    Ok(part.to_string())
}

fn split_of<'a>(s: &'a mut Session, source: bool) -> Result<&'a mut SplitMarks> {
    if source {
        match s.source.as_mut() {
            Some(src) => Ok(&mut src.split),
            None => bail!("Open a file in the source monitor first."),
        }
    } else {
        Ok(&mut s.project.seq.options.split)
    }
}

fn split_mark(s: &mut Session, p: &Value) -> Result<Value> {
    let part = part_of(p)?;
    let source = source_side(p);
    let at = if source {
        let src = s.source.as_ref().ok_or_else(|| EditError("Open a file in the source monitor first.".into()))?;
        let max = s.project.media(src.media).map_or(0, |m| m.duration);
        num(p, "at").map(secs).unwrap_or(src.playhead).clamp(0, max)
    } else {
        time(s, p, "at").unwrap_or(s.playhead).max(0)
    };
    let split = split_of(s, source)?;
    *split.slot(&part).unwrap() = Some(at);
    // A start that comes after its end sends the end away, as with the ordinary marks.
    let (mine, other, mine_is_in) = match part.as_str() {
        "videoIn" => (at, split.video_out, true),
        "videoOut" => (at, split.video_in, false),
        "audioIn" => (at, split.audio_out, true),
        _ => (at, split.audio_in, false),
    };
    if let Some(o) = other {
        if (mine_is_in && o <= mine) || (!mine_is_in && o >= mine) {
            let twin = match part.as_str() { "videoIn" => "videoOut", "videoOut" => "videoIn", "audioIn" => "audioOut", _ => "audioIn" };
            *split.slot(twin).unwrap() = None;
        }
    }
    Ok(json!({ "part": part, "at": to_secs(at), "target": if source { "source" } else { "program" } }))
}

fn go_to_split(s: &mut Session, p: &Value) -> Result<Value> {
    let part = part_of(p)?;
    let source = source_side(p);
    let at = *split_of(s, source)?.slot(&part).unwrap();
    let Some(at) = at else { bail!("That point is not set.") };
    if source {
        s.source.as_mut().unwrap().playhead = at;
        Ok(json!({ "playhead": to_secs(at), "target": "source" }))
    } else {
        go(s, at)
    }
}

fn clear_split(s: &mut Session, p: &Value) -> Result<Value> {
    let source = source_side(p);
    let split = split_of(s, source)?;
    match text(p, "part") {
        Some(_) => {
            let part = part_of(p)?;
            *split.slot(&part).unwrap() = None;
        }
        None => *split = SplitMarks::default(),
    }
    Ok(json!({}))
}

// ---- marker colours and movement ------------------------------------------------------------

fn key(c: &str) -> String {
    c.trim().to_lowercase()
}

fn show_all_colors(s: &mut Session, _: &Value) -> Result<Value> {
    s.project.seq.options.hidden_marker_colors.clear();
    Ok(json!({}))
}

fn filter_colors(s: &mut Session, p: &Value) -> Result<Value> {
    let hidden = &mut s.project.seq.options.hidden_marker_colors;
    if !nothing(p, "hidden") {
        let list: Vec<String> = match p.get("hidden") {
            Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(key)).collect(),
            Some(Value::String(t)) => serde_json::from_str::<Vec<String>>(t).map_err(|_| EditError("hidden is a list of colours.".into()))?.iter().map(|x| key(x)).collect(),
            _ => bail!("hidden is a list of colours."),
        };
        *hidden = list;
        hidden.sort();
        hidden.dedup();
    } else {
        let c = key(need(text(p, "color"), "a colour, or a list called hidden")?);
        let is_hidden = hidden.contains(&c);
        let show = flag(p, "visible").unwrap_or(is_hidden);
        if show {
            hidden.retain(|x| *x != c);
        } else if !is_hidden {
            hidden.push(c);
            hidden.sort();
        }
    }
    Ok(json!({ "hidden": hidden.clone() }))
}

pub(crate) fn marker_hidden(s: &Session, m: &Marker) -> bool {
    s.project.seq.options.hidden_marker_colors.contains(&key(&m.color))
}

fn ripple_markers(s: &mut Session, p: &Value) -> Result<Value> {
    let o = &mut s.project.seq.options;
    o.ripple_markers = switch(o.ripple_markers, p);
    Ok(json!({ "on": o.ripple_markers }))
}

fn copy_markers(s: &mut Session, p: &Value) -> Result<Value> {
    let o = &mut s.project.seq.options;
    o.markers_travel_with_clips = switch(o.markers_travel_with_clips, p);
    Ok(json!({ "on": o.markers_travel_with_clips }))
}

// ---- gaps, effects, files -------------------------------------------------------------------

fn select_gap(s: &mut Session, p: &Value) -> Result<Value> {
    let at = time(s, p, "at").unwrap_or(s.playhead);
    let ti = super::gap_track(s, p)?;
    let tr = &s.project.seq.tracks[ti];
    let Some((a, b)) = gaps(tr).into_iter().find(|(a, b)| *a <= at && at < *b) else { bail!("There is no gap on \"{}\" here.", tr.name) };
    s.gap_sel = Some((tr.id, a, b));
    s.selection.clear();
    Ok(json!({ "track": tr.id, "start": to_secs(a), "end": to_secs(b) }))
}

fn effect_select(s: &mut Session, p: &Value) -> Result<Value> {
    if flag(p, "none") == Some(true) {
        s.effect_sel = None;
        return Ok(json!({}));
    }
    let cid = need(id(p, "clip"), "a clip")?;
    let Some(clip) = s.project.seq.clip(cid) else { bail!("That clip is no longer on the timeline.") };
    let which = need(num(p, "effect"), "an effect (its id or place in the list)")? as u64;
    let eid = match clip.effects.iter().find(|e| e.id == which) {
        Some(e) => e.id,
        None => match clip.effects.get(which as usize) {
            Some(e) => e.id,
            None => bail!("That clip has no such effect."),
        },
    };
    s.effect_sel = Some((cid, eid));
    s.selection = vec![cid];
    Ok(json!({ "clip": cid, "effect": eid }))
}

fn edit_original(s: &mut Session, p: &Value) -> Result<Value> {
    let list = targets(s, p)?;
    let mut paths: Vec<String> = vec![];
    for c in list {
        if let Some(m) = s.project.seq.clip(c).and_then(|c| c.media).and_then(|m| s.project.media(m)) {
            if !paths.contains(&m.path) {
                paths.push(m.path.clone());
            }
        }
    }
    if paths.is_empty() {
        bail!("None of the selected clips plays a file.");
    }
    Ok(json!({ "launch": paths }))
}

fn paste_media(s: &mut Session, p: &Value) -> Result<Value> {
    if nothing(p, "paths") {
        bail!("Give the paths of the files to paste.");
    }
    let out = super::browser::import(s, p)?;
    let added: Vec<Id> = out["added"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
    let mut clips: Vec<Id> = vec![];
    if flag(p, "place").unwrap_or(true) {
        let mode = if flag(p, "insert") == Some(true) { "insert" } else { "overwrite" };
        for m in &added {
            let made = super::clip_add(s, &json!({ "media": m, "at": to_secs(s.playhead), "mode": mode }))?;
            let ids: Vec<Id> = made["clips"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
            if let Some(end) = ids.iter().filter_map(|c| s.project.seq.clip(*c)).map(|c| c.end()).max() {
                s.playhead = end;
            }
            clips.extend(ids);
        }
        s.selection = clips.clone();
    }
    Ok(json!({ "added": added, "clips": clips, "problems": out["problems"] }))
}

// ---- the work area ---------------------------------------------------------------------------

fn work_bar(s: &mut Session, p: &Value) -> Result<Value> {
    let o = &mut s.project.seq.options;
    let shown = flag(p, "show").unwrap_or(o.work_bar_hidden);
    o.work_bar_hidden = !shown;
    Ok(json!({ "show": shown }))
}

fn work_in(s: &mut Session, p: &Value) -> Result<Value> {
    let t = time(s, p, "at").unwrap_or(s.playhead).max(0);
    let seq = &mut s.project.seq;
    seq.work_in = Some(t);
    if seq.work_out.map_or(false, |o| o <= t) {
        seq.work_out = None;
    }
    Ok(json!({ "start": to_secs(t) }))
}

fn work_out(s: &mut Session, p: &Value) -> Result<Value> {
    let t = time(s, p, "at").unwrap_or(s.playhead).max(0);
    let seq = &mut s.project.seq;
    seq.work_out = Some(t);
    if seq.work_in.map_or(false, |i| i >= t) {
        seq.work_in = None;
    }
    Ok(json!({ "end": to_secs(t) }))
}

fn work_area(s: &mut Session, p: &Value) -> Result<Value> {
    let seq = &s.project.seq;
    let a = time(s, p, "start").or(seq.mark_in);
    let b = time(s, p, "end").or(seq.mark_out);
    let (Some(a), Some(b)) = (a, b) else { bail!("Give a start and an end, or set the In and Out points first.") };
    if b <= a || a < 0 {
        bail!("The end of the work area has to come after its start.");
    }
    s.project.seq.work_in = Some(a);
    s.project.seq.work_out = Some(b);
    Ok(json!({ "start": to_secs(a), "end": to_secs(b) }))
}

fn work_clear(s: &mut Session, _: &Value) -> Result<Value> {
    s.project.seq.work_in = None;
    s.project.seq.work_out = None;
    Ok(json!({}))
}

// ---- looking at the timeline -----------------------------------------------------------------

fn inspect(s: &mut Session, _: &Value) -> Result<Value> {
    let q = &s.project.seq;
    Ok(json!({
        "name": s.project.name, "width": q.width, "height": q.height, "fps": q.fps.as_f64(), "sampleRate": q.sample_rate, "duration": to_secs(q.duration()),
        "tracks": q.tracks.iter().map(|t| json!({ "id": t.id, "name": t.name, "kind": if t.kind == TrackKind::Video { "video" } else { "audio" }, "clips": t.clips.len(), "locked": t.locked, "muted": t.muted, "hidden": t.hidden, "target": t.target })).collect::<Vec<_>>(),
        "clips": q.clips().count(), "markers": q.markers.len(), "captionTracks": q.captions.len(),
        "markIn": q.mark_in.map(to_secs), "markOut": q.mark_out.map(to_secs), "workIn": q.work_in.map(to_secs), "workOut": q.work_out.map(to_secs),
        "options": q.options, "workingSpace": s.project.working_space,
    }))
}

fn follow_playhead(s: &mut Session, p: &Value) -> Result<Value> {
    let o = &mut s.project.seq.options;
    o.selection_follows_playhead = switch(o.selection_follows_playhead, p);
    let on = o.selection_follows_playhead;
    if on {
        s.follow_playhead();
    }
    Ok(json!({ "on": on }))
}

fn show_through(s: &mut Session, p: &Value) -> Result<Value> {
    let o = &mut s.project.seq.options;
    o.show_through_edits = switch(o.show_through_edits, p);
    Ok(json!({ "on": o.show_through_edits }))
}

fn show_duplicates(s: &mut Session, p: &Value) -> Result<Value> {
    let o = &mut s.project.seq.options;
    o.show_duplicate_frames = switch(o.show_duplicate_frames, p);
    Ok(json!({ "on": o.show_duplicate_frames }))
}

/// Cuts where one piece of a shot continues straight into the next on the same track: (track, time).
pub fn through_edits(seq: &Sequence) -> Vec<(Id, Tick)> {
    let mut out = vec![];
    for tr in &seq.tracks {
        for w in tr.clips.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            let joined = a.media.is_some() && a.media == b.media && a.end() == b.start && (a.speed - b.speed).abs() < 1e-9 && b.transition.is_none()
                && a.src_in + a.src_len(a.dur) == b.src_in && a.enabled == b.enabled;
            if joined {
                out.push((tr.id, b.start));
            }
        }
    }
    out.sort_by_key(|(_, t)| *t);
    out
}

fn list_through(s: &mut Session, _: &Value) -> Result<Value> {
    let list = through_edits(&s.project.seq);
    Ok(json!({ "count": list.len(), "edits": list.iter().map(|(t, at)| json!({ "track": t, "at": to_secs(*at) })).collect::<Vec<_>>() }))
}

/// Stretches of a file that two clips both show: each as the file, the shared part of it, and the two places it is used.
pub fn duplicate_frames(project: &Project) -> Value {
    let used: Vec<(&Clip, &Track)> = project.seq.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hidden).flat_map(|t| t.clips.iter().map(move |c| (c, t)))
        .filter(|(c, _)| c.enabled && c.media.map_or(false, |m| project.media(m).map_or(false, |m| m.kind == MediaKind::Video))).collect();
    let mut out = vec![];
    for (i, (a, ta)) in used.iter().enumerate() {
        for (b, tb) in used.iter().skip(i + 1) {
            if a.media != b.media {
                continue;
            }
            let (a0, a1) = (a.src_in, a.src_in + a.src_len(a.dur));
            let (b0, b1) = (b.src_in, b.src_in + b.src_len(b.dur));
            let (lo, hi) = (a0.max(b0), a1.min(b1));
            if hi <= lo {
                continue;
            }
            let on_timeline = |c: &Clip| (c.start + ((lo - c.src_in) as f64 / c.speed).round() as Tick, c.start + ((hi - c.src_in) as f64 / c.speed).round() as Tick);
            let (x, y) = (on_timeline(a), on_timeline(b));
            out.push(json!({
                "media": a.media, "name": a.media.and_then(|m| project.media(m)).map(|m| m.name.clone()), "fileFrom": to_secs(lo), "fileTo": to_secs(hi),
                "uses": [{ "clip": a.id, "track": ta.id, "from": x.0, "to": x.1 }, { "clip": b.id, "track": tb.id, "from": y.0, "to": y.1 }],
            }));
        }
    }
    Value::Array(out)
}

fn list_duplicates(s: &mut Session, _: &Value) -> Result<Value> {
    let list = duplicate_frames(&s.project);
    let shown: Vec<Value> = list.as_array().unwrap().iter().map(|d| {
        let mut d = d.clone();
        for u in d["uses"].as_array_mut().unwrap() {
            u["from"] = json!(to_secs(u["from"].as_i64().unwrap_or(0)));
            u["to"] = json!(to_secs(u["to"].as_i64().unwrap_or(0)));
        }
        d
    }).collect();
    Ok(json!({ "count": shown.len(), "repeats": shown }))
}

fn simplify(s: &mut Session, p: &Value) -> Result<Value> {
    let keep = text(p, "keep").unwrap_or("both");
    if !["both", "video", "audio"].contains(&keep) {
        bail!("keep is both, video or audio.");
    }
    let (remove_disabled, remove_empty) = (flag(p, "removeDisabled").unwrap_or(true), flag(p, "removeEmptyTracks").unwrap_or(true));
    let (close, down) = (flag(p, "closeGaps") == Some(true), flag(p, "moveClipsDown") == Some(true));
    let (fx_video, fx_audio, text_off) = (flag(p, "removeVideoEffects") == Some(true), flag(p, "removeAudioEffects") == Some(true), flag(p, "removeText") == Some(true));
    let seq = &mut s.project.seq;
    let mut removed = 0usize;
    let mut effects_removed = 0usize;
    for tr in seq.tracks.iter_mut().filter(|t| !t.locked) {
        let before = tr.clips.len();
        let wrong_kind = (keep == "video" && tr.kind == TrackKind::Audio) || (keep == "audio" && tr.kind == TrackKind::Video);
        tr.clips.retain(|c| !(wrong_kind || (remove_disabled && !c.enabled) || (text_off && c.text.is_some() && c.media.is_none())));
        removed += before - tr.clips.len();
        if (tr.kind == TrackKind::Video && fx_video) || (tr.kind == TrackKind::Audio && fx_audio) {
            for c in tr.clips.iter_mut() {
                effects_removed += c.effects.len();
                c.effects.clear();
            }
        }
    }
    if close {
        for tr in seq.tracks.iter_mut().filter(|t| !t.locked) {
            for (a, b) in gaps(tr).into_iter().rev() {
                for c in tr.clips.iter_mut().filter(|c| c.start >= b) {
                    c.start -= b - a;
                }
            }
        }
    }
    let mut moved = 0usize;
    if down {
        for kind in [TrackKind::Video, TrackKind::Audio] {
            let mut rows = kind_tracks(seq, kind);
            // "Down" is towards the main track: the last picture track, the first sound track.
            if kind == TrackKind::Audio {
                rows.reverse();
            }
            for i in (0..rows.len().saturating_sub(1)).rev() {
                let from = rows[i];
                if seq.tracks[from].locked {
                    continue;
                }
                let ids: Vec<Id> = seq.tracks[from].clips.iter().map(|c| c.id).collect();
                for cid in ids {
                    let Some(ci) = seq.tracks[from].clips.iter().position(|c| c.id == cid) else { continue };
                    let c = seq.tracks[from].clips[ci].clone();
                    let next_has_transition = seq.tracks[from].clips.get(ci + 1).map_or(false, |n| n.start == c.end() && n.transition.is_some());
                    if c.transition.is_some() || next_has_transition {
                        continue;
                    }
                    let dest = rows.iter().skip(i + 1).rev().copied().find(|d| !seq.tracks[*d].locked && seq.tracks[*d].is_free(c.start, c.end()));
                    if let Some(d) = dest {
                        let c = seq.tracks[from].clips.remove(ci);
                        seq.tracks[d].insert(c);
                        moved += 1;
                    }
                }
            }
        }
    }
    let mut tracks_removed = 0usize;
    if remove_empty {
        for kind in [TrackKind::Video, TrackKind::Audio] {
            let rows = kind_tracks(seq, kind);
            let main = match kind { TrackKind::Video => rows.last().copied(), TrackKind::Audio => rows.first().copied() };
            let mut gone: Vec<usize> = rows.into_iter().filter(|i| Some(*i) != main && seq.tracks[*i].clips.is_empty() && !seq.tracks[*i].locked).collect();
            gone.sort_unstable_by(|a, b| b.cmp(a));
            for i in gone {
                seq.tracks.remove(i);
                tracks_removed += 1;
            }
        }
    }
    // A clip whose partner went away is no longer linked.
    let mut count: HashMap<Id, usize> = HashMap::new();
    for c in seq.clips() {
        if let Some(l) = c.link {
            *count.entry(l).or_default() += 1;
        }
    }
    for tr in seq.tracks.iter_mut() {
        for c in tr.clips.iter_mut() {
            if c.link.map_or(false, |l| count.get(&l).copied().unwrap_or(0) < 2) {
                c.link = None;
            }
        }
    }
    let mut out = json!({ "clipsRemoved": removed, "tracksRemoved": tracks_removed, "clipsMoved": moved, "effectsRemoved": effects_removed });
    if text(p, "name").is_some() {
        out["warnings"] = json!(["A project has one timeline, so it was simplified in place. Undo brings it back."]);
    }
    Ok(out)
}

fn color_settings(s: &mut Session, p: &Value) -> Result<Value> {
    if flag(p, "wideGamut") == Some(true) || flag(p, "autoToneMap") == Some(true) {
        bail!("Wide gamut and automatic tone mapping are not available. Choose the colour space with workingSpace.");
    }
    if let Some(sp) = text(p, "workingSpace") {
        super::colour::set_working_space(s, &json!({ "space": sp }))?;
    }
    Ok(json!({ "workingSpace": s.project.working_space }))
}

// ---- jumping between a clip and its file ------------------------------------------------------

fn match_frame(s: &mut Session, p: &Value) -> Result<Value> {
    let _ = p;
    let at = s.playhead;
    let seq = &s.project.seq;
    let selected = s.selection.iter().filter_map(|c| seq.clip(*c)).find(|c| c.media.is_some() && c.start <= at && at < c.end());
    let top = seq.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hidden).flat_map(|t| t.clips.iter()).find(|c| c.media.is_some() && c.enabled && c.start <= at && at < c.end());
    let any = seq.clips().find(|c| c.media.is_some() && c.start <= at && at < c.end());
    let Some(c) = selected.or(top).or(any) else { bail!("There is no clip with a file under the playhead.") };
    let (media, src_t) = (c.media.unwrap(), c.src_time(at));
    s.source = Some(Source { media, playhead: src_t, mark_in: None, mark_out: None, split: Default::default() });
    Ok(json!({ "media": media, "sourceSeconds": to_secs(src_t) }))
}

fn reverse_match_frame(s: &mut Session, _: &Value) -> Result<Value> {
    let Some(src) = s.source.clone() else { bail!("Open a file in the source monitor first.") };
    let seq = &s.project.seq;
    let here = s.playhead;
    let best = seq.clips().filter(|c| c.media == Some(src.media)).filter(|c| c.src_in <= src.playhead && src.playhead < c.src_in + c.src_len(c.dur).max(1))
        .map(|c| (c.id, c.start + ((src.playhead - c.src_in) as f64 / c.speed).round() as Tick)).min_by_key(|(_, t)| (t - here).abs());
    let Some((cid, t)) = best else { bail!("No clip on the timeline shows this frame of the file.") };
    s.selection = vec![cid];
    go(s, t)?;
    Ok(json!({ "clip": cid, "playhead": to_secs(s.playhead) }))
}

fn normalize_mix(s: &mut Session, p: &Value) -> Result<Value> {
    let target = num(p, "db").unwrap_or(0.0);
    if !(-60.0..=6.0).contains(&target) {
        bail!("The level has to be between -60 and 6 dB.");
    }
    let Some(peak) = num(p, "peakDb") else { bail!("Lara has to listen to the mix first. Use this from the app or the command-line tool.") };
    if !peak.is_finite() || peak < -90.0 {
        bail!("The mix is silent, so there is nothing to level.");
    }
    let change = target - peak;
    let m = &mut s.project.seq.master;
    m.volume = (m.volume + change).clamp(-60.0, 24.0);
    Ok(json!({ "peakWas": peak, "changedBy": change, "masterVolume": m.volume }))
}

fn transcribe(s: &mut Session, p: &Value) -> Result<Value> {
    if p.get("items").is_none() {
        bail!("Lara has to listen to the speech first. Use this from the app or the command-line tool.");
    }
    super::transcript::generate(s, p)
}

/// The library files on one sound track, or on all of them: what `sequence.transcribe` listens to.
pub fn track_media(s: &Session, p: &Value) -> Vec<Id> {
    let only = id(p, "track");
    let mut out: Vec<Id> = vec![];
    for t in s.project.seq.tracks.iter().filter(|t| t.kind == TrackKind::Audio && only.map_or(true, |o| t.id == o)) {
        for m in t.clips.iter().filter_map(|c| c.media) {
            if !out.contains(&m) {
                out.push(m);
            }
        }
    }
    out
}
