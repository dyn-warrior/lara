//! Multicam: making a clip from several cameras, cutting between them, and putting separately
//! recorded pictures and sound in step with each other.

use super::*;
use crate::model::{Angle, Cut, Multicam};
use crate::multicam as mc;

const METHODS: &str = "choice:in|out|timecode|marker|audio";
const AUDIO: &str = "choice:camera1|all|switch";

pub static MULTICAM: &[Command] = &[
    cmd!("clip.create-multicam", "Make a multicam clip", "Multicam", "", true, create, "Line up several cameras that filmed the same thing and put them on the timeline as one clip you can cut between. Lara listens first when lining up by sound.", [
        req("items", "text", "The camera files from the library (a list of file numbers)."), opt("name", "text", "Name."), opt("method", METHODS, "How to line them up. Default in (their starts)."),
        opt("ignoreHours", "bool", "With timecode: ignore the hour part."), opt("marker", "text", "Not available."), opt("offset", "number", "Extra frames added to every camera after the first."),
        opt("audio", AUDIO, "Which sound to use. Default switch (follows the cuts)."), opt("cameraNames", "choice:clip|track|metadata", "Name cameras after their files (clip) or Camera 1, 2... (track)."),
        opt("processedBin", "bool", "Not used: Lara has no folders for finished clips."), opt("reference", "media", "The file that becomes camera 1."), opt("at", "seconds", "Where to put it. Default the playhead."),
        opt("offsets", "text", "Filled in by Lara.")]),
    cmd!("clip.merge-clips", "Join a picture with separately recorded sound", "Multicam", "", true, merge, "Put one picture file and one or more sound files on the timeline in step with each other.", [
        req("items", "text", "A list of file numbers: one with a picture, the rest sound."), opt("method", METHODS, "How to line them up. Default in."), opt("name", "text", "Name for the picture clip."),
        opt("removeVideoAudio", "bool", "Leave out the picture file's own sound."), opt("ignoreHours", "bool", "With timecode: ignore the hour part."), opt("marker", "text", "Not available."),
        opt("offset", "number", "Extra frames added to the sound."), opt("at", "seconds", "Where to put it. Default the playhead."), opt("offsets", "text", "Filled in by Lara.")]),
    cmd!("clip.synchronize", "Line clips up with each other", "Multicam", "", true, synchronize, "Move clips so they are in step with a reference clip: by their starts, ends, timecode or sound.", [
        opt("clips", "clips", "The clips to move. Leave out for the selected ones."), opt("method", METHODS, "How to line them up. Default in."), opt("reference", "clip", "The clip the others follow. Default the first one."),
        opt("track", "text", "Or use the clip on this track, for example V1 or A1."), opt("ignoreHours", "bool", "With timecode: ignore the hour part."), opt("marker", "text", "Not available."),
        opt("offset", "number", "Extra frames."), opt("offsets", "text", "Filled in by Lara.")]),
    cmd!("clip.multicam-enable", "Switch cutting between cameras on or off", "Multicam", "", true, enable, "While off, the cuts of a multicam clip are kept as they are.", [CLIPS, opt("enabled", "bool", "Leave out to switch.")]),
    cmd!("clip.multicam-flatten", "Turn a multicam clip into ordinary clips", "Multicam", "", true, flatten, "Replace the clip by the pictures and sound it was showing, one clip for each stretch between cuts.", [CLIPS]),
    cmd!("multicam.inspect", "Show a multicam clip's cameras and cuts", "Multicam", "", false, inspect, "The cameras, which one is shown and heard at a moment, and the list of cuts.", [opt("clip", "clip", "Which clip."), opt("time", "seconds", "Timeline time. Default the playhead.")]),
    cmd!("multicam.switch-angle", "Change the camera of this stretch", "Multicam", "", true, switch_angle, "Show another camera for the stretch between the cuts around the time, without adding a cut.", [
        opt("camera", "number", "Camera number, from 1."), opt("angle", "number", "Or the camera's position from 0."), CLIPS, opt("time", "seconds", "Default the playhead."), opt("videoOnly", "bool", "Leave the sound alone."), opt("audioOnly", "bool", "Change only the sound.")]),
    cmd!("multicam.cut-to-camera", "Cut to a camera", "Multicam", "", true, cut_to, "Cut at the time and show that camera from there until the next cut.", [
        opt("camera", "number", "Camera number, from 1."), opt("angle", "number", "Or the camera's position from 0."), CLIPS, opt("time", "seconds", "Default the playhead."), opt("videoOnly", "bool", "Leave the sound alone.")]),
    cmd!("multicam.record-start", "Start cutting live", "Multicam", "", true, record_start, "Cuts made from here on replace the ones after this moment. Play, and cut with the camera buttons.", [CLIPS, opt("time", "seconds", "Default the playhead.")]),
    cmd!("multicam.cut", "Cut while recording", "Multicam", "", true, cut_live, "Cut to a camera while cutting live.", [
        opt("camera", "number", "Camera number, from 1."), opt("angle", "number", "Or the camera's position from 0."), opt("time", "seconds", "Default the playhead."), opt("videoOnly", "bool", "Leave the sound alone.")]),
    cmd!("multicam.record-stop", "Stop cutting live", "Multicam", "", false, record_stop, "Finish cutting live.", [opt("time", "seconds", "Default the playhead.")]),
    cmd!("multicam.audio-follows-video", "Sound follows the picture", "Multicam", "", true, audio_follows, "When on, a cut to a camera also switches to that camera's sound.", [CLIPS, opt("enabled", "bool", "Leave out to switch.")]),
    cmd!("multicam.edit-cameras", "Rename or switch off cameras", "Multicam", "", true, edit_cameras, "Change camera names, switch cameras off, or choose which sound the clip uses.", [
        CLIPS, opt("cameras", "text", "A list of {angle, name, enabled}."), opt("audio", AUDIO, "Which sound to use.")]),
    cmd!("multicam.grid-layout", "Choose the camera grid layout", "Multicam", "", false, grid_layout, "How many cameras the grid shows at once.", [req("layout", "choice:auto|2x2|3x3|4x4", "The layout.")]),
    cmd!("multicam.page", "Go to a page of cameras", "Multicam", "", false, page, "When there are more cameras than fit, show another page.", [req("page", "text", "A page number from 0, or next or prev.")]),
    cmd!("multicam.next-page", "Next page of cameras", "Multicam", "", false, next_page, "Show the next page of cameras.", []),
    cmd!("multicam.prev-page", "Previous page of cameras", "Multicam", "", false, prev_page, "Show the previous page of cameras.", []),
    cmd!("multicam.selection-top-down", "Number cameras from the top", "Multicam", "", false, top_down, "Camera 1 is the first camera (on) or the last (off).", [opt("enabled", "bool", "Leave out to switch.")]),
    cmd!("multicam.show-preview-monitor", "Show the result beside the grid", "Multicam", "", false, preview_monitor, "Show what the cuts make next to the cameras.", [opt("enabled", "bool", "Leave out to switch.")]),
    cmd!("multicam.auto-adjust-quality", "Lower the grid's detail when needed", "Multicam", "", false, auto_quality, "Draw small pictures when many cameras show at once, so playing stays smooth.", [opt("enabled", "bool", "Leave out to switch.")]),
    cmd!("multicam.transmit-view", "Fill the window with the cameras", "Multicam", "", false, transmit, "The camera grid takes the whole window.", [opt("enabled", "bool", "Leave out to switch.")]),
    cmd!("multicam.grid", "Draw the camera grid", "Multicam", "", false, grid, "One picture with every camera of the page at a moment. Lara draws it.", [
        opt("clip", "clip", "Which clip."), opt("time", "seconds", "Timeline time. Default the playhead."), opt("playing", "bool", "Draw small, for playing."), opt("cellPixels", "number", "Width of each camera. Default depends on the number of cameras."),
        opt("playbackScale", "number", "How much smaller to draw while playing, 0.25 to 1."), opt("path", "text", "Save the picture here (png)."), opt("done", "bool", "Filled in by Lara.")]),
];

// ---- finding things --------------------------------------------------------------------------

fn mc_clips(s: &Session, p: &Value) -> Result<Vec<Id>> {
    let named = ids(p, "clips").or_else(|| id(p, "clip").map(|c| vec![c]));
    let list: Vec<Id> = match named {
        Some(l) => l,
        None => {
            let sel: Vec<Id> = s.selection.iter().copied().filter(|c| s.project.seq.clip(*c).map_or(false, |c| c.multicam.is_some())).collect();
            if sel.is_empty() {
                s.project.seq.tracks.iter().flat_map(|t| t.clips.iter()).filter(|c| c.multicam.is_some() && c.start <= s.playhead && s.playhead < c.end()).map(|c| c.id).take(1).collect()
            } else {
                sel
            }
        }
    };
    if list.is_empty() {
        bail!("Select a multicam clip first, or make one with \"Make a multicam clip\".");
    }
    for c in &list {
        let Some((ti, ci)) = s.project.seq.find(*c) else { bail!("That clip is no longer on the timeline.") };
        if s.project.seq.tracks[ti].clips[ci].multicam.is_none() {
            bail!("That clip is not a multicam clip.");
        }
        unlocked(&s.project.seq, ti)?;
    }
    Ok(list)
}

pub fn one_clip(s: &Session, p: &Value) -> Result<Id> {
    Ok(mc_clips(s, p)?[0])
}

fn mcm(s: &Session, c: Id) -> &Multicam {
    s.project.seq.clip(c).unwrap().multicam.as_ref().unwrap()
}

fn mcm_mut(s: &mut Session, c: Id) -> &mut Multicam {
    s.project.seq.clip_mut(c).unwrap().multicam.as_mut().unwrap()
}

fn editing_on(s: &Session, c: Id) -> Result<()> {
    if !mcm(s, c).enabled {
        bail!("Cutting between cameras is switched off for this clip. Switch it on first.");
    }
    Ok(())
}

fn camera(s: &Session, c: Id, p: &Value) -> Result<usize> {
    let m = mcm(s, c);
    let angle = if let Some(a) = whole(p, "angle") {
        if a < 0 || a as usize >= m.angles.len() {
            bail!("There is no camera at position {a}. This clip has {} (from 0).", m.angles.len());
        }
        a as usize
    } else if let Some(n) = whole(p, "camera") {
        m.angle_of(&s.mc, n.max(0) as usize).ok_or_else(|| EditError(format!("There is no camera {n}. This clip has {}.", m.angles.len())))?
    } else {
        bail!("Say which camera: camera (1, 2, 3...) or angle (from 0).")
    };
    if !m.angles[angle].enabled {
        bail!("Camera \"{}\" is switched off.", m.angles[angle].name);
    }
    Ok(angle)
}

/// The moment on the clip's own time line for a time on the timeline, kept inside the clip.
fn at_time(s: &Session, c: Id, p: &Value) -> Tick {
    let clip = s.project.seq.clip(c).unwrap();
    let t = time(s, p, "time").unwrap_or(s.playhead).clamp(clip.start, (clip.end() - s.project.seq.fps.frame()).max(clip.start));
    clip.src_time(t)
}

// ---- lining up ------------------------------------------------------------------------------

fn offset_secs(p: &Value, media: Id) -> Option<f64> {
    let v = p.get("offsets").and_then(|o| match o { Value::String(t) => serde_json::from_str::<Value>(t).ok(), v => Some(v.clone()) })?;
    v.get(media.to_string()).and_then(Value::as_f64)
}

/// The files that have to be listened to in order to line the given ones up, reference first.
pub fn sync_media(s: &Session, id_: &str, p: &Value) -> Result<Vec<Id>> {
    let mut out: Vec<Id> = match id_ {
        "clip.synchronize" => {
            let (clips, reference) = sync_clips(s, p)?;
            std::iter::once(reference).chain(clips).filter_map(|c| s.project.seq.clip(c).and_then(|c| c.media)).collect()
        }
        _ => ids(p, "items").unwrap_or_default(),
    };
    if let Some(r) = id(p, "reference") {
        if id_ != "clip.synchronize" {
            if let Some(i) = out.iter().position(|m| *m == r) {
                let m = out.remove(i);
                out.insert(0, m);
            }
        }
    }
    let mut seen = vec![];
    out.retain(|m| if seen.contains(m) { false } else { seen.push(*m); true });
    Ok(out)
}

/// Where each file begins, in seconds on a shared line, found by the chosen method.
fn file_offsets(s: &Session, files: &[Id], p: &Value) -> Result<Vec<f64>> {
    let method = text(p, "method").unwrap_or("in");
    let media: Vec<&Media> = files.iter().map(|m| s.project.media(*m).ok_or_else(|| EditError("One of those files is not in the library.".into()))).collect::<Result<_>>()?;
    let dur = |m: &Media| to_secs(m.duration);
    let mut off: Vec<f64> = match method {
        "in" => vec![0.0; media.len()],
        "out" => {
            let end = media.iter().map(|m| dur(m)).fold(0.0, f64::max);
            media.iter().map(|m| end - dur(m)).collect()
        }
        "timecode" => {
            let missing: Vec<&str> = media.iter().filter(|m| m.start.is_none()).map(|m| m.name.as_str()).collect();
            if !missing.is_empty() {
                bail!("These files carry no timecode: {}. Use another way to line them up.", missing.join(", "));
            }
            let hours = flag(p, "ignoreHours") == Some(true);
            let starts: Vec<f64> = media.iter().map(|m| if hours { m.start.unwrap().rem_euclid(3600.0) } else { m.start.unwrap() }).collect();
            let lo = starts.iter().copied().fold(f64::MAX, f64::min);
            starts.iter().map(|x| x - lo).collect()
        }
        "audio" => {
            let mut v = vec![];
            for m in &media {
                v.push(offset_secs(p, m.id).ok_or_else(|| EditError("Lara has to listen to the files first. Use this from the app or the command-line tool.".into()))?);
            }
            v
        }
        "marker" => bail!("Lining up by marker is not available: Lara's files do not carry markers. Use in, out, timecode or audio."),
        other => bail!("\"{other}\" is not a way to line up. Use in, out, timecode or audio."),
    };
    if media.len() > 1 && method != "audio" {
        let extra = to_secs(s.project.seq.fps.frame()) * num(p, "offset").unwrap_or(0.0);
        for o in off.iter_mut().skip(1) {
            *o += extra;
        }
    }
    let lo = off.iter().copied().fold(f64::MAX, f64::min);
    off.iter_mut().for_each(|x| *x -= lo);
    Ok(off)
}

fn first_free_video(s: &mut Session, at: Tick, dur: Tick) -> Result<usize> {
    let seq = &s.project.seq;
    let video = kind_tracks(seq, TrackKind::Video);
    if let Some(i) = video.iter().copied().find(|i| !seq.tracks[*i].locked && seq.tracks[*i].is_free(at, at + dur)) {
        return Ok(i);
    }
    let tid = s.project.new_id();
    s.project.seq.tracks.insert(0, new_track(tid, TrackKind::Video, "Cameras"));
    Ok(0)
}

fn create(s: &mut Session, p: &Value) -> Result<Value> {
    let mut files = sync_media(s, "clip.create-multicam", p)?;
    if files.len() < 2 {
        bail!("A multicam clip needs at least two camera files.");
    }
    if files.len() > 16 {
        bail!("A multicam clip can have up to 16 cameras.");
    }
    for m in &files {
        let Some(media) = s.project.media(*m) else { bail!("File {m} is not in the library.") };
        if !media.has_video || media.kind != MediaKind::Video {
            bail!("\"{}\" has no moving picture, so it cannot be a camera.", media.name);
        }
    }
    let audio = text(p, "audio").unwrap_or("switch");
    if !["camera1", "all", "switch"].contains(&audio) {
        bail!("The sound must be camera1, all or switch.");
    }
    let names = text(p, "cameraNames").unwrap_or("clip");
    if !["clip", "track", "metadata"].contains(&names) {
        bail!("cameraNames must be clip, track or metadata.");
    }
    let offs = file_offsets(s, &files, p)?;
    let (mut offs, order): (Vec<f64>, Vec<usize>) = (offs.clone(), (0..files.len()).collect());
    let _ = order;
    let mut angles = vec![];
    for (i, m) in files.drain(..).enumerate() {
        let media = s.project.media(m).unwrap();
        angles.push(Angle {
            name: if names == "track" { format!("Camera {}", i + 1) } else { media.name.rsplit_once('.').map_or(media.name.clone(), |(a, _)| a.to_string()) },
            media: m,
            offset: s.project.seq.fps.snap(secs(offs[i])),
            enabled: true,
        });
    }
    offs.clear();
    let length = angles.iter().map(|a| a.offset + s.project.media(a.media).map_or(0, |m| m.duration)).max().unwrap_or(0);
    let at = time(s, p, "at").unwrap_or(s.playhead).max(0);
    let dur = s.project.seq.fps.snap(length).max(s.project.seq.fps.frame());
    let ti = first_free_video(s, at, dur)?;
    unlocked(&s.project.seq, ti)?;
    let cid = s.project.new_id();
    let name = text(p, "name").map(str::to_string).unwrap_or_else(|| "Multicam".into());
    let mut c = blank_clip(cid, &name, at, dur);
    c.multicam = Some(Multicam { name: name.clone(), angles: angles.clone(), cuts: vec![Cut { at: 0, video: 0, audio: 0 }], audio: audio.to_string(), audio_follows: true, enabled: true, length: dur });
    let Project { seq, next_id, .. } = &mut s.project;
    seq.tracks[ti].clear(at, at + dur, next_id);
    seq.tracks[ti].insert(c);
    s.selection = vec![cid];
    Ok(json!({ "clip": cid, "cameras": angles.iter().map(|a| json!({"name": a.name, "offset": to_secs(a.offset)})).collect::<Vec<_>>(), "length": to_secs(dur) }))
}

fn merge(s: &mut Session, p: &Value) -> Result<Value> {
    let files = sync_media(s, "clip.merge-clips", p)?;
    if files.len() < 2 {
        bail!("Joining needs a picture file and at least one sound file.");
    }
    let with_picture: Vec<Id> = files.iter().copied().filter(|m| s.project.media(*m).map_or(false, |m| m.kind == MediaKind::Video && m.has_video)).collect();
    if with_picture.len() != 1 {
        bail!("Joining takes exactly one file with a picture; the others must be sound.");
    }
    for m in &files {
        let Some(media) = s.project.media(*m) else { bail!("File {m} is not in the library.") };
        if *m != with_picture[0] && !media.has_audio {
            bail!("\"{}\" has no sound to join.", media.name);
        }
    }
    let offs = file_offsets(s, &files, p)?;
    let at = time(s, p, "at").unwrap_or(s.playhead).max(0);
    let mut made = vec![];
    let mut video_clip = None;
    for (m, off) in files.iter().zip(&offs) {
        let when = at + s.project.seq.fps.snap(secs(*off));
        let r = clip_add(s, &json!({ "media": m, "at": to_secs(when), "mode": "overwrite" }))?;
        let ids: Vec<Id> = r["clips"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
        if *m == with_picture[0] {
            video_clip = ids.first().copied();
            if flag(p, "removeVideoAudio") == Some(true) {
                for c in ids.iter().skip(1) {
                    remove_clips(&mut s.project.seq, &[*c], false)?;
                }
                if let Some(v) = ids.first().and_then(|c| s.project.seq.clip_mut(*c)) {
                    v.link = None;
                }
                made.extend(ids.iter().take(1));
                continue;
            }
        }
        made.extend(ids);
    }
    if let (Some(v), Some(n)) = (video_clip, text(p, "name")) {
        if let Some(c) = s.project.seq.clip_mut(v) {
            c.name = n.to_string();
        }
    }
    s.selection = made.clone();
    Ok(json!({ "clips": made }))
}

/// The clips to move and the one they follow.
fn sync_clips(s: &Session, p: &Value) -> Result<(Vec<Id>, Id)> {
    let mut list = targets(s, p)?;
    // A picture and its linked sound count as one; only the first of each pair is lined up.
    let mut seen_links: Vec<Id> = vec![];
    list.retain(|c| match s.project.seq.clip(*c).and_then(|c| c.link) {
        Some(l) if seen_links.contains(&l) => false,
        Some(l) => { seen_links.push(l); true }
        None => true,
    });
    let reference = if let Some(r) = id(p, "reference") {
        if s.project.seq.clip(r).is_none() {
            bail!("The reference clip is no longer on the timeline.");
        }
        r
    } else if let Some(t) = text(p, "track") {
        let seq = &s.project.seq;
        let (kind, n) = match t.chars().next() { Some('V') | Some('v') => (TrackKind::Video, &t[1..]), Some('A') | Some('a') => (TrackKind::Audio, &t[1..]), _ => bail!("A track is named like V1 or A1.") };
        let n: usize = n.parse().map_err(|_| EditError("A track is named like V1 or A1.".into()))?;
        let all = kind_tracks(seq, kind);
        let ti = *all.get(n.saturating_sub(1)).ok_or_else(|| EditError(format!("There is no track {t}.")))?;
        match seq.tracks[ti].clips.iter().find(|c| list.contains(&c.id)).or_else(|| seq.tracks[ti].clips.first()) {
            Some(c) => c.id,
            None => bail!("Track {t} has no clip to follow."),
        }
    } else {
        *list.iter().min_by_key(|c| s.project.seq.clip(**c).map_or(0, |c| c.start)).unwrap()
    };
    list.retain(|c| *c != reference && s.project.seq.clip(*c).map_or(false, |a| s.project.seq.clip(reference).map_or(true, |r| a.link.is_none() || a.link != r.link)));
    if list.is_empty() {
        bail!("Select at least two clips to line up.");
    }
    Ok((list, reference))
}

fn synchronize(s: &mut Session, p: &Value) -> Result<Value> {
    let (list, reference) = sync_clips(s, p)?;
    let method = text(p, "method").unwrap_or("in").to_string();
    let r = s.project.seq.clip(reference).unwrap().clone();
    let frames = secs(to_secs(s.project.seq.fps.frame()) * num(p, "offset").unwrap_or(0.0));
    let src_secs = |c: &Clip| to_secs(c.src_in);
    let media_of = |c: &Clip| c.media.and_then(|m| s.project.media(m));
    let hours = flag(p, "ignoreHours") == Some(true);
    let tc = |c: &Clip| -> Result<f64> {
        let m = media_of(c).ok_or_else(|| EditError("Only clips made from files can be lined up by timecode.".into()))?;
        let st = m.start.ok_or_else(|| EditError(format!("\"{}\" carries no timecode.", m.name)))?;
        let v = st + src_secs(c);
        Ok(if hours { v.rem_euclid(3600.0) } else { v })
    };
    let mut plan: Vec<(Id, Tick)> = vec![];
    for cid in &list {
        let c = s.project.seq.clip(*cid).unwrap();
        let new_start = match method.as_str() {
            "in" => r.start,
            "out" => r.end() - c.dur,
            "timecode" => r.start + secs(tc(c)? - tc(&r)?),
            "audio" => {
                let off = |cl: &Clip| -> Result<f64> {
                    let m = cl.media.ok_or_else(|| EditError("Only clips made from files can be lined up by sound.".into()))?;
                    let o = offset_secs(p, m).ok_or_else(|| EditError("Lara has to listen to the clips first. Use this from the app or the command-line tool.".into()))?;
                    Ok(o + src_secs(cl))
                };
                r.start + secs(off(c)? - off(&r)?)
            }
            "marker" => bail!("Lining up by marker is not available: Lara's files do not carry markers. Use in, out, timecode or audio."),
            other => bail!("\"{other}\" is not a way to line up. Use in, out, timecode or audio."),
        };
        plan.push((*cid, s.project.seq.fps.snap(new_start + frames)));
    }
    // Work out the whole move first so nothing is half done.
    let mut moves: Vec<(Id, Tick)> = vec![];
    for (cid, to) in &plan {
        let delta = to - s.project.seq.clip(*cid).unwrap().start;
        for member in s.project.seq.with_links(&[*cid]) {
            if !moves.iter().any(|(m, _)| *m == member) {
                moves.push((member, s.project.seq.clip(member).unwrap().start + delta));
            }
        }
    }
    for (cid, to) in &moves {
        let (ti, _) = s.project.seq.find(*cid).unwrap();
        unlocked(&s.project.seq, ti)?;
        if *to < 0 {
            bail!("Lining up would move \"{}\" before the start of the timeline. Move the reference later first.", s.project.seq.clip(*cid).unwrap().name);
        }
    }
    for (cid, to) in &moves {
        s.project.seq.clip_mut(*cid).unwrap().start = *to;
    }
    for tr in &s.project.seq.tracks {
        for w in tr.clips.windows(2) {
            let mut sorted = [w[0].clone(), w[1].clone()];
            sorted.sort_by_key(|c| c.start);
            if sorted[0].end() > sorted[1].start {
                bail!("Lining up would put \"{}\" on top of \"{}\". Move one of them to another track first.", sorted[0].name, sorted[1].name);
            }
        }
    }
    for tr in &mut s.project.seq.tracks {
        tr.clips.sort_by_key(|c| c.start);
    }
    Ok(json!({ "moved": plan.len() }))
}

// ---- the multicam clip ------------------------------------------------------------------------

fn enable(s: &mut Session, p: &Value) -> Result<Value> {
    let list = mc_clips(s, p)?;
    let mut on = false;
    for c in list {
        let m = mcm_mut(s, c);
        m.enabled = flag(p, "enabled").unwrap_or(!m.enabled);
        on = m.enabled;
    }
    Ok(json!({ "enabled": on }))
}

fn flatten(s: &mut Session, p: &Value) -> Result<Value> {
    let list = mc_clips(s, p)?;
    let mut made = vec![];
    for cid in list {
        let clip = s.project.seq.clip(cid).unwrap().clone();
        let (ti, _) = s.project.seq.find(cid).unwrap();
        let video = mc::video_pieces(&clip, &s.project);
        let sound = mc::sound_pieces(&clip, &s.project);
        // Remove the multicam clip, then lay down the pieces.
        s.project.seq.tracks[ti].clips.retain(|c| c.id != cid);
        let mut link_of: Vec<(Id, Id)> = vec![];
        for mut v in video {
            let id_ = s.project.new_id();
            link_of.push((v.id, id_));
            v.id = id_;
            v.name = clip.name.clone();
            made.push(id_);
            s.project.seq.tracks[ti].insert(v);
        }
        for (_, mut a) in sound {
            let seq = &s.project.seq;
            let free = kind_tracks(seq, TrackKind::Audio).into_iter().find(|i| !seq.tracks[*i].locked && seq.tracks[*i].is_free(a.start, a.end()));
            let ati = match free {
                Some(i) => i,
                None => {
                    let tid = s.project.new_id();
                    s.project.seq.tracks.push(new_track(tid, TrackKind::Audio, "Multicam sound"));
                    s.project.seq.tracks.len() - 1
                }
            };
            a.id = s.project.new_id();
            a.name = clip.name.clone();
            made.push(a.id);
            s.project.seq.tracks[ati].insert(a);
        }
    }
    s.selection = made.clone();
    Ok(json!({ "clips": made }))
}

fn inspect(s: &mut Session, p: &Value) -> Result<Value> {
    let c = one_clip(s, p)?;
    let clip = s.project.seq.clip(c).unwrap();
    let m = mcm(s, c);
    let t = time(s, p, "time").unwrap_or(s.playhead).clamp(clip.start, (clip.end() - 1).max(clip.start));
    let at = clip.src_time(t);
    let (v, a) = (m.video_at(at), m.audio_at(at));
    Ok(json!({
        "clip": c, "name": m.name, "audio": m.audio, "audioFollows": m.audio_follows, "enabled": m.enabled, "length": to_secs(m.length),
        "cameras": m.angles.iter().enumerate().map(|(i, g)| json!({ "angle": i, "camera": m.camera_of(&s.mc, i), "name": g.name, "media": g.media, "offset": to_secs(g.offset), "enabled": g.enabled, "duration": s.project.media(g.media).map_or(0.0, |x| to_secs(x.duration)) })).collect::<Vec<_>>(),
        "cuts": m.cuts.iter().map(|x| json!({ "at": to_secs(x.at), "video": x.video, "audio": x.audio })).collect::<Vec<_>>(),
        "shown": { "video": v, "audio": if m.audio == "switch" { json!(a) } else if m.audio == "camera1" { json!(0) } else { json!("all") }, "videoCamera": m.camera_of(&s.mc, v) },
        "recording": s.mc_rec.map(|r| r.0 == c),
    }))
}

fn change(s: &mut Session, p: &Value, new_cut: bool) -> Result<Value> {
    let c = one_clip(s, p)?;
    editing_on(s, c)?;
    let angle = camera(s, c, p)?;
    let at = at_time(s, c, p);
    let (video_only, audio_only) = (flag(p, "videoOnly") == Some(true), flag(p, "audioOnly") == Some(true));
    if video_only && audio_only {
        bail!("Choose videoOnly or audioOnly, not both.");
    }
    let view = s.mc.clone();
    let m = mcm_mut(s, c);
    let follows = m.audio_follows;
    let cur = m.cuts.iter().rev().find(|x| x.at <= at).cloned().unwrap_or(Cut { at: 0, video: 0, audio: 0 });
    let new_video = if audio_only { cur.video } else { angle };
    let new_audio = if video_only { cur.audio } else if audio_only || follows { angle } else { cur.audio };
    if new_cut {
        // A cut made on top of an existing one replaces it.
        m.cuts.retain(|x| x.at != at);
        m.cuts.push(Cut { at, video: new_video, audio: new_audio });
    } else {
        let i = m.cuts.iter().rposition(|x| x.at <= at).unwrap_or(0);
        m.cuts[i].video = new_video;
        m.cuts[i].audio = new_audio;
    }
    m.tidy();
    Ok(json!({ "clip": c, "camera": m.camera_of(&view, angle), "angle": angle }))
}

fn switch_angle(s: &mut Session, p: &Value) -> Result<Value> {
    change(s, p, false)
}

fn cut_to(s: &mut Session, p: &Value) -> Result<Value> {
    change(s, p, true)
}

fn record_start(s: &mut Session, p: &Value) -> Result<Value> {
    let c = one_clip(s, p)?;
    editing_on(s, c)?;
    let t = time(s, p, "time").unwrap_or(s.playhead);
    let at = at_time(s, c, p);
    let m = mcm_mut(s, c);
    // What is already cut after this moment is replaced by the new cuts; what comes before is kept.
    m.cuts.retain(|x| x.at <= at);
    m.tidy();
    s.mc_rec = Some((c, t));
    Ok(json!({ "clip": c }))
}

fn cut_live(s: &mut Session, p: &Value) -> Result<Value> {
    let Some((c, _)) = s.mc_rec.filter(|(c, _)| s.project.seq.clip(*c).map_or(false, |x| x.multicam.is_some())) else {
        bail!("Start cutting live first, or use \"Cut to a camera\".");
    };
    let mut q = p.clone();
    q["clip"] = json!(c);
    change(s, &q, true)
}

fn record_stop(s: &mut Session, _: &Value) -> Result<Value> {
    if s.mc_rec.is_none() {
        bail!("You are not cutting live.");
    }
    let r = s.mc_rec.take();
    Ok(json!({ "clip": r.map(|x| x.0) }))
}

fn audio_follows(s: &mut Session, p: &Value) -> Result<Value> {
    let mut on = false;
    for c in mc_clips(s, p)? {
        let m = mcm_mut(s, c);
        m.audio_follows = flag(p, "enabled").unwrap_or(!m.audio_follows);
        on = m.audio_follows;
    }
    Ok(json!({ "enabled": on }))
}

fn edit_cameras(s: &mut Session, p: &Value) -> Result<Value> {
    let c = one_clip(s, p)?;
    let list: Option<Vec<Value>> = p.get("cameras").and_then(|v| match v { Value::String(t) => serde_json::from_str(t).ok(), Value::Array(a) => Some(a.clone()), _ => None });
    let mode = text(p, "audio").map(str::to_string);
    if list.is_none() && mode.is_none() {
        bail!("Say what to change: cameras and/or audio.");
    }
    if let Some(m) = &mode {
        if !["camera1", "all", "switch"].contains(&m.as_str()) {
            bail!("The sound must be camera1, all or switch.");
        }
    }
    let m = mcm_mut(s, c);
    for item in list.unwrap_or_default() {
        let Some(a) = item.get("angle").and_then(Value::as_u64).map(|a| a as usize).filter(|a| *a < m.angles.len()) else { bail!("Each camera needs an angle that exists (from 0).") };
        if let Some(n) = item.get("name").and_then(Value::as_str) {
            m.angles[a].name = n.to_string();
        }
        if let Some(e) = item.get("enabled").and_then(Value::as_bool) {
            m.angles[a].enabled = e;
        }
    }
    let Some(first_on) = m.angles.iter().position(|a| a.enabled) else { bail!("At least one camera has to stay on.") };
    // A cut that points at a camera that is now off goes to the first camera that is on.
    let on: Vec<bool> = m.angles.iter().map(|a| a.enabled).collect();
    for cut in &mut m.cuts {
        if !on[cut.video] { cut.video = first_on; }
        if !on[cut.audio] { cut.audio = first_on; }
    }
    if let Some(mode) = mode {
        m.audio = mode;
    }
    m.tidy();
    Ok(json!({}))
}

// ---- how the grid looks (not saved with the project) ------------------------------------------

fn grid_layout(s: &mut Session, p: &Value) -> Result<Value> {
    let l = need(text(p, "layout"), "a layout")?;
    if !["auto", "2x2", "3x3", "4x4"].contains(&l) {
        bail!("The layout must be auto, 2x2, 3x3 or 4x4.");
    }
    s.mc.layout = l.to_string();
    s.mc.page = 0;
    Ok(json!({ "layout": l }))
}

fn camera_count(s: &Session) -> usize {
    mc_clips(s, &json!({})).ok().map(|l| mcm(s, l[0]).angles.len()).unwrap_or(1)
}

fn go_page(s: &mut Session, to: i64) -> Result<Value> {
    let pages = s.mc.pages(camera_count(s)) as i64;
    if to < 0 || to >= pages {
        bail!("There {} {} page{} of cameras (from 0).", if pages == 1 { "is" } else { "are" }, pages, if pages == 1 { "" } else { "s" });
    }
    s.mc.page = to as usize;
    Ok(json!({ "page": to, "pages": pages }))
}

fn page(s: &mut Session, p: &Value) -> Result<Value> {
    let cur = s.mc.page as i64;
    match p.get("page") {
        Some(Value::String(t)) if t == "next" => go_page(s, cur + 1),
        Some(Value::String(t)) if t == "prev" => go_page(s, cur - 1),
        Some(Value::String(t)) => go_page(s, t.parse().map_err(|_| EditError("Say a page number, next or prev.".into()))?),
        Some(Value::Number(n)) => go_page(s, n.as_i64().unwrap_or(-1)),
        _ => bail!("Say a page number, next or prev."),
    }
}

fn next_page(s: &mut Session, _: &Value) -> Result<Value> {
    go_page(s, s.mc.page as i64 + 1)
}

fn prev_page(s: &mut Session, _: &Value) -> Result<Value> {
    go_page(s, s.mc.page as i64 - 1)
}

fn top_down(s: &mut Session, p: &Value) -> Result<Value> {
    s.mc.top_down = flag(p, "enabled").unwrap_or(!s.mc.top_down);
    Ok(json!({ "enabled": s.mc.top_down }))
}

fn preview_monitor(s: &mut Session, p: &Value) -> Result<Value> {
    s.mc.preview = flag(p, "enabled").unwrap_or(!s.mc.preview);
    Ok(json!({ "enabled": s.mc.preview }))
}

fn auto_quality(s: &mut Session, p: &Value) -> Result<Value> {
    s.mc.auto_quality = flag(p, "enabled").unwrap_or(!s.mc.auto_quality);
    Ok(json!({ "enabled": s.mc.auto_quality }))
}

fn transmit(s: &mut Session, p: &Value) -> Result<Value> {
    s.mc.transmit = flag(p, "enabled").unwrap_or(!s.mc.transmit);
    Ok(json!({ "enabled": s.mc.transmit }))
}

/// What the grid shows: the cameras of the current page and which are on air. The picture itself is drawn by Lara.
fn grid(s: &mut Session, p: &Value) -> Result<Value> {
    let c = one_clip(s, p)?;
    let clip = s.project.seq.clip(c).unwrap();
    let m = mcm(s, c);
    let n = m.angles.len();
    let (cols, rows, per) = s.mc.shape(n);
    let pages = s.mc.pages(n);
    let page = s.mc.page.min(pages - 1);
    let t = time(s, p, "time").unwrap_or(s.playhead).clamp(clip.start, (clip.end() - 1).max(clip.start));
    let at = clip.src_time(t);
    let on = (m.video_at(at), m.audio_at(at));
    // Cameras are listed in the order of their numbers.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|a| m.camera_of(&s.mc, *a));
    let cells: Vec<Value> = order.iter().skip(page * per).take(per).map(|a| json!({
        "angle": a, "camera": m.camera_of(&s.mc, *a), "name": m.angles[*a].name, "enabled": m.angles[*a].enabled, "video": *a == on.0, "audio": *a == on.1 || m.audio == "all",
        "file": to_secs(clip.src_time(t)) - to_secs(m.angles[*a].offset),
    })).collect();
    if p.get("path").is_some() && flag(p, "done") != Some(true) {
        bail!("Lara has to draw the grid first. Use this from the app or the command-line tool.");
    }
    let scale = num(p, "playbackScale").unwrap_or(0.5);
    if !(0.25..=1.0).contains(&scale) {
        bail!("playbackScale is between 0.25 and 1.");
    }
    Ok(json!({ "clip": c, "layout": s.mc.layout, "columns": cols, "rows": rows, "page": page, "pages": pages, "time": to_secs(t), "cells": cells, "path": text(p, "path") }))
}
