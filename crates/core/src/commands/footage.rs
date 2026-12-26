//! Footage and clip settings: subclips, frame holds, how slow motion is made, library pictures,
//! swapping the file a clip plays, finding cuts in footage, and laying a bin out as a sequence.

use super::*;
use crate::model::{Marker, MediaKind, TrackKind};

pub static FOOTAGE: &[Command] = &[
    // Subclips and notes about files
    cmd!("clip.make-subclip", "Make a subclip", "Library", "", true, make_subclip, "Make a new library item from a part of a file. Clips made from it start out with just that part.", [
        opt("item", "media", "The file. Default the one open in the source monitor or chosen in the library."), opt("clip", "clip", "Or a clip: its file, with the part it plays."), opt("name", "text", "Name of the subclip."),
        opt("start", "seconds", "Where the part starts in the file."), opt("end", "seconds", "Where the part ends."), opt("startFrame", "number", "Or a frame number."), opt("endFrame", "number", "Or a frame number."),
        opt("restrictTrims", "bool", "Clips made from it cannot be trimmed outside the part. Default yes.")]),
    cmd!("clip.edit-subclip", "Change a subclip", "Library", "", true, edit_subclip, "Move the start or end of a subclip, or turn it into a file of its own.", [
        opt("item", "media", "The subclip."), opt("start", "seconds", "New start in the file."), opt("end", "seconds", "New end."), opt("startFrame", "number", "Or a frame number."), opt("endFrame", "number", "Or a frame number."),
        opt("restrictTrims", "bool", "Keep clips made from it inside the part."), opt("convertToMaster", "bool", "Make it an ordinary library file again, showing all of the file.")]),
    cmd!("clip.edit-offline", "Notes about a file", "Library", "", true, edit_offline, "Change the name and notes of a library file, for example one that is offline.", [
        opt("item", "media", "Which file."), opt("mediaName", "text", "Its name."), opt("tapeName", "text", "Tape name."), opt("description", "text", "Description."), opt("scene", "text", "Scene."), opt("shot", "text", "Shot."), opt("logNote", "text", "Log note.")]),
    cmd!("clip.source-settings", "Show a file's settings", "Library", "", false, source_settings, "Where the file is, how big and long it is, its frame rate, colour space, timecode, proxy and notes.", [opt("item", "media", "Which file.")]),
    cmd!("clip.modify-timecode", "Change a file's timecode", "Library", "", true, modify_timecode, "Set the time of day the file starts at.", [
        opt("item", "media", "Which file."), opt("timecode", "text", "For example 01:00:00:00."), opt("frame", "number", "Or the frame count at the start."), opt("tapeName", "text", "Tape name."), opt("reset", "bool", "Remove the start time.")]),
    cmd!("clip.footage-settings", "Say how to read footage", "Library", "", true, interpret_footage, "Choose the colour space a file is read in. Only square pixels are supported.", [
        opt("items", "text", "Which files (a list). Default the chosen ones."), opt("colorSpace", "text", "A colour space, or auto."), opt("pixelAspect", "text", "[1, 1] or file.")]),
    cmd!("clip.set-poster-frame", "Choose the picture shown for a file", "Library", "", true, set_poster, "The moment of the file that stands for it in the library.", [opt("item", "media", "Which file."), opt("time", "seconds", "Seconds into the file. Default the source monitor's playhead.")]),
    cmd!("clip.clear-poster-frame", "Go back to the first picture", "Library", "", true, clear_poster, "Show the start of the file in the library again.", [opt("item", "media", "Which file.")]),
    cmd!("clip.reveal-in-project", "Show a clip's file in the library", "Library", "", false, reveal, "Choose the library file the clip plays.", [opt("clip", "clip", "Which clip. Default the selected one.")]),
    // Frame holds and slow motion
    cmd!("clip.frame-hold", "Freeze a frame", "Clips", "", true, frame_hold, "Make the picture of the clip stand still on one moment. The sound plays on.", [CLIPS, opt("time", "seconds", "Timeline time to freeze. Default the playhead.")]),
    cmd!("clip.frame-hold-options", "Freeze options", "Clips", "", true, frame_hold_options, "Turn a freeze on or off, and say which moment it holds.", [
        CLIPS, opt("enabled", "bool", "On (default) or off."), opt("holdOn", "choice:sourceTimecode|sequenceTime|in|out|playhead", "Which moment: a time in the file, a time on the timeline, the clip's first or last picture, or the playhead."),
        opt("time", "seconds", "The time for sourceTimecode (seconds into the file) or sequenceTime."), opt("timecode", "text", "Or a timecode in the file."), opt("holdFilters", "bool", "Freeze the effects too.")]),
    cmd!("clip.insert-frame-hold-segment", "Insert a freeze", "Clips", "", true, insert_hold, "Cut the clip at a moment and put a still of that picture there, pushing everything after it along.", [
        opt("clip", "clip", "Which clip. Default the picture clip under the playhead."), opt("time", "seconds", "Where. Default the playhead."), opt("seconds", "seconds", "How long the freeze lasts. Default 2.")]),
    cmd!("clip.set-time-interpolation", "How slow motion is made", "Clips", "", true, set_interp, "Slow motion can show the nearest frame, a mix of the two frames either side, or new frames made by following the movement (optical flow).", [
        CLIPS, req("mode", "choice:frameSampling|frameBlending|opticalFlow", "Which way.")]),
    cmd!("clip.time-interpolation.frame-sampling", "Show the nearest frame", "Clips", "", true, interp_sampling, "Slow motion shows the nearest frame.", [CLIPS]),
    cmd!("clip.time-interpolation.frame-blending", "Mix the frames either side", "Clips", "", true, interp_blending, "Slow motion mixes the two frames either side of the moment.", [CLIPS]),
    // Swapping what a clip plays
    cmd!("clip.replace-from-source", "Replace with the source file", "Clips", "", true, replace_source, "Make the clips play the file open in the source monitor, from its In point.", [CLIPS]),
    cmd!("clip.replace-from-source-match-frame", "Replace with the source file, matching the frame", "Clips", "", true, replace_source_match, "Make the clip play the source file so that the source playhead lines up with the timeline playhead.", [CLIPS]),
    cmd!("clip.replace-from-folder", "Replace with a library file", "Clips", "", true, replace_bin, "Make the clips play another file from the library.", [CLIPS, opt("item", "media", "Which file. Default the chosen one."), opt("keepSourceIn", "bool", "Start at the same point of the new file."), opt("at", "seconds", "Start at this moment of the new file."), opt("alone", "bool", "Leave the clips linked with it as they are.")]),
    cmd!("clip.sound-parts", "Swap a clip's sound for its parts", "Clips", "", true, sound_parts, "Swap the sound of a clip for files of its parts, such as the voice and the music. The first takes the place of the sound; the others go on the next free sound tracks with the same length, volume and fades.", [
        opt("clip", "clip", "A clip with sound, or the picture it is linked with. Default the selected one."), req("parts", "text", "The library files of the parts (a list), first to last."), opt("at", "seconds", "The moment of those files where the clip starts. Default the beginning.")]),
    // From files on disk (Lara reads them first)
    cmd!("clip.audio-peak", "Find the loudest peak", "Sound types", "", false, audio_peak, "The loudest moment of each clip's sound, in dB below full scale. Lara listens first.", [CLIPS, opt("measured", "text", "Filled in by Lara after listening.")]),
    cmd!("clip.generate-audio-waveform", "Draw sound waves for files", "Library", "", false, gen_waveform, "Listen to files and prepare the sound waves shown on the timeline.", [opt("items", "text", "Which files (a list). Default the ones with sound on the timeline."), opt("waveforms", "text", "Filled in by Lara.")]),
    cmd!("clip.update-metadata", "Read files again", "Library", "", true, super::media::update_metadata, "Read length, size and frame rate of files again.", [opt("items", "text", "Which files (a list). Default the chosen ones."), opt("infos", "text", "Filled in by Lara.")]),
    cmd!("clip.extract-audio", "Make a sound file from a video", "Library", "", true, extract_audio, "Write the sound of files to new sound files and add them to the library.", [opt("items", "text", "Which files (a list). Default the chosen ones."), opt("dir", "text", "Where to write them."), opt("made", "text", "Filled in by Lara.")]),
    cmd!("clip.breakout-to-mono", "Split sound into left and right files", "Library", "", true, breakout_mono, "Write each side of a file's sound to its own mono file and add them to the library.", [opt("items", "text", "Which files (a list). Default the chosen ones."), opt("dir", "text", "Where to write them."), opt("made", "text", "Filled in by Lara.")]),
    cmd!("clip.scene-edit-detection", "Find the cuts in footage", "Clips", "", true, scene_detect, "Find where the picture changes from one shot to the next, and cut there, mark it, or make subclips.", [
        CLIPS, opt("sensitivity", "number", "0 to 100. More finds more cuts. Default 50."), opt("minShotFrames", "number", "Shots shorter than this are not made. Default 6."), opt("applyCuts", "bool", "Cut the clip at each change. Default yes."),
        opt("createSubclips", "bool", "Make a subclip of each shot."), opt("generateMarkers", "bool", "Put a marker at each change."), opt("wait", "bool", "Not used."), opt("scenes", "text", "Filled in by Lara.")]),
    cmd!("clip.place-in-order", "Lay files out on the timeline", "Library", "", true, automate, "Put library files on the timeline one after another, with dissolves between them.", [
        opt("items", "text", "Which files (a list). Default the chosen ones."), opt("ordering", "choice:sort|selection", "In the library's order, or the order chosen."), opt("placement", "choice:sequentially|unnumberedMarkers", "End to end, or each at a marker."),
        opt("method", "choice:insert|overwrite", "Push later clips along, or replace what is there."), opt("overlapFrames", "number", "Length of each dissolve in frames. Default 30."), opt("stillFrames", "number", "How long a picture stays, in frames."),
        opt("videoTransition", "bool", "Dissolve between pictures. Default yes."), opt("audioTransition", "bool", "Fade between sounds. Default yes."), opt("ignoreAudio", "bool", "Leave out the sound."), opt("ignoreVideo", "bool", "Leave out the picture.")]),
];

// ---- reading what was asked ----------------------------------------------------------------

pub fn list_arg(p: &Value, k: &str) -> Option<Vec<Id>> {
    match p.get(k)? {
        Value::Array(a) => Some(a.iter().filter_map(|x| x.as_u64().or_else(|| x.as_str().and_then(|t| t.trim().parse().ok()))).collect()),
        Value::Number(n) => n.as_u64().map(|n| vec![n]),
        // "[9, 10]", "9" or "9, 10": ids written as text.
        Value::String(t) => serde_json::from_str(t).ok().or_else(|| {
            let ids: Vec<Id> = t.split(|c: char| c == ',' || c.is_whitespace()).filter(|x| !x.is_empty()).map(|x| x.parse().ok()).collect::<Option<Vec<_>>>()?;
            (!ids.is_empty()).then_some(ids)
        }),
        _ => None,
    }
}

fn item_arg(s: &Session, p: &Value) -> Result<Id> {
    let m = match id(p, "item") {
        Some(i) => i,
        None => match (s.lib_sel.first(), &s.source) {
            (Some(i), _) => *i,
            (None, Some(src)) => src.media,
            _ => bail!("Say which file (item), or choose one in the library."),
        },
    };
    if s.project.media(m).is_none() {
        bail!("That file is not in the library.");
    }
    Ok(m)
}

fn items_arg(s: &Session, p: &Value) -> Result<Vec<Id>> {
    let list = list_arg(p, "items").unwrap_or_else(|| s.lib_sel.clone());
    if list.is_empty() {
        bail!("Choose files in the library first, or name them in items.");
    }
    for i in &list {
        if s.project.media(*i).is_none() {
            bail!("A file you named is not in the library.");
        }
    }
    Ok(list)
}

fn media_mut(s: &mut Session, m: Id) -> &mut Media {
    s.project.media.iter_mut().find(|x| x.id == m).unwrap()
}

/// A moment given in seconds or as a frame number of the file.
fn moment(p: &Value, secs_key: &str, frame_key: &str, fps: crate::time::Fps) -> Option<Tick> {
    match (num(p, secs_key), whole(p, frame_key)) {
        (Some(x), _) => Some(secs(x)),
        (None, Some(f)) => Some(fps.time_of(f)),
        _ => None,
    }
}

fn picture_clips(s: &Session, p: &Value) -> Result<Vec<Id>> {
    let list = targets(s, p)?;
    let seq = &s.project.seq;
    let out: Vec<Id> = list.into_iter().filter(|c| {
        seq.find(*c).map_or(false, |(ti, ci)| seq.tracks[ti].kind == TrackKind::Video && seq.tracks[ti].clips[ci].media.and_then(|m| s.project.media(m)).map_or(false, |m| m.kind == MediaKind::Video))
    }).collect();
    if out.is_empty() {
        bail!("Select a clip that plays a video file.");
    }
    Ok(out)
}

// ---- subclips and notes ----------------------------------------------------------------------

fn make_subclip(s: &mut Session, p: &Value) -> Result<Value> {
    let (item, from_clip) = match id(p, "clip") {
        Some(c) => {
            let Some(clip) = s.project.seq.clip(c) else { bail!("That clip is no longer on the timeline.") };
            let Some(m) = clip.media else { bail!("That clip does not play a file.") };
            (m, Some((clip.src_in, clip.src_in + clip.src_len(clip.dur))))
        }
        None => (item_arg(s, p)?, None),
    };
    let m = s.project.media(item).unwrap().clone();
    if m.kind == MediaKind::Image {
        bail!("A picture has no length to take a part of.");
    }
    let marks = match (&s.source, from_clip) {
        (_, Some(r)) => Some(r),
        (Some(src), None) if src.media == item && (src.mark_in.is_some() || src.mark_out.is_some()) => Some((src.mark_in.unwrap_or(0), src.mark_out.unwrap_or(m.duration))),
        _ => m.mark_in.or(m.mark_out).map(|_| (m.mark_in.unwrap_or(0), m.mark_out.unwrap_or(m.duration))),
    };
    let start = moment(p, "start", "startFrame", m.fps).or(marks.map(|r| r.0)).unwrap_or(0);
    let end = moment(p, "end", "endFrame", m.fps).or(marks.map(|r| r.1)).unwrap_or(m.duration);
    if start < 0 || end > m.duration || end <= start {
        bail!("The part has to be inside the file ({:.2} s long), with the end after the start.", to_secs(m.duration));
    }
    let master = m.subclip_of.unwrap_or(item);
    let nid = s.project.new_id();
    let name = text(p, "name").map(str::to_string).unwrap_or_else(|| format!("{} (sub)", m.name));
    let mut sub = m.clone();
    sub.id = nid;
    sub.name = name;
    sub.subclip_of = Some(master);
    sub.sub_restrict = flag(p, "restrictTrims").unwrap_or(true);
    sub.mark_in = Some(start);
    sub.mark_out = Some(end);
    sub.poster = None;
    s.project.media.push(sub);
    s.lib_sel = vec![nid];
    Ok(json!({ "item": nid, "start": to_secs(start), "end": to_secs(end), "of": master }))
}

fn edit_subclip(s: &mut Session, p: &Value) -> Result<Value> {
    let item = item_arg(s, p)?;
    let m = s.project.media(item).unwrap().clone();
    if m.subclip_of.is_none() {
        bail!("\"{}\" is not a subclip.", m.name);
    }
    let start = moment(p, "start", "startFrame", m.fps).or(m.mark_in).unwrap_or(0);
    let end = moment(p, "end", "endFrame", m.fps).or(m.mark_out).unwrap_or(m.duration);
    if start < 0 || end > m.duration || end <= start {
        bail!("The part has to be inside the file ({:.2} s long), with the end after the start.", to_secs(m.duration));
    }
    let x = media_mut(s, item);
    if flag(p, "convertToMaster") == Some(true) {
        x.subclip_of = None;
        x.sub_restrict = false;
        x.mark_in = None;
        x.mark_out = None;
        return Ok(json!({ "item": item, "master": true }));
    }
    x.mark_in = Some(start);
    x.mark_out = Some(end);
    if let Some(r) = flag(p, "restrictTrims") {
        x.sub_restrict = r;
    }
    Ok(json!({ "item": item, "start": to_secs(start), "end": to_secs(end) }))
}

fn edit_offline(s: &mut Session, p: &Value) -> Result<Value> {
    let item = item_arg(s, p)?;
    let x = media_mut(s, item);
    if let Some(n) = text(p, "mediaName") {
        if n.trim().is_empty() {
            bail!("A file needs a name.");
        }
        x.name = n.trim().to_string();
    }
    for (k, field) in [("tapeName", "Tape Name"), ("description", "Description"), ("scene", "Scene"), ("shot", "Shot"), ("logNote", "Log Note")] {
        if let Some(v) = text(p, k) {
            if v.is_empty() {
                x.fields.remove(field);
            } else {
                x.fields.insert(field.to_string(), v.to_string());
            }
        }
    }
    Ok(json!({ "item": item, "name": x.name, "fields": x.fields }))
}

fn source_settings(s: &mut Session, p: &Value) -> Result<Value> {
    let item = item_arg(s, p)?;
    let m = s.project.media(item).unwrap();
    Ok(json!({
        "item": item, "name": m.name, "path": m.path, "kind": match m.kind { MediaKind::Video => "video", MediaKind::Audio => "audio", MediaKind::Image => "image" },
        "seconds": to_secs(m.duration), "width": m.width, "height": m.height, "fps": m.fps.as_f64(), "hasVideo": m.has_video, "hasAudio": m.has_audio,
        "colorSpace": m.color_space, "startTimecode": m.start.map(|t| crate::interchange::tc(m.fps.frame_of(secs(t)), m.fps)), "offline": m.offline, "proxy": m.proxy,
        "subclipOf": m.subclip_of, "restrictTrims": m.sub_restrict, "markIn": m.mark_in.map(to_secs), "markOut": m.mark_out.map(to_secs), "poster": m.poster.map(to_secs),
        "notes": m.fields, "pixelAspect": [1, 1],
    }))
}

fn modify_timecode(s: &mut Session, p: &Value) -> Result<Value> {
    let item = item_arg(s, p)?;
    let fps = s.project.media(item).unwrap().fps;
    let start = if flag(p, "reset") == Some(true) {
        Some(None)
    } else if let Some(t) = text(p, "timecode") {
        match crate::interchange::parse_tc(t, fps) {
            Some(n) => Some(Some(to_secs(fps.time_of(n)))),
            None => bail!("\"{t}\" is not a timecode like 01:00:00:00."),
        }
    } else {
        whole(p, "frame").map(|f| Some(to_secs(fps.time_of(f.max(0)))))
    };
    let x = media_mut(s, item);
    if let Some(v) = start {
        x.start = v;
    }
    if let Some(t) = text(p, "tapeName") {
        x.fields.insert("Tape Name".into(), t.to_string());
    }
    if start.is_none() && text(p, "tapeName").is_none() {
        bail!("Give a timecode, a frame, a tape name, or reset.");
    }
    Ok(json!({ "item": item, "timecode": x.start.map(|t| crate::interchange::tc(fps.frame_of(secs(t)), fps)) }))
}

fn interpret_footage(s: &mut Session, p: &Value) -> Result<Value> {
    let list = items_arg(s, p)?;
    match p.get("pixelAspect") {
        None | Some(Value::Null) => {}
        Some(Value::String(t)) if t == "file" => {}
        Some(Value::Array(a)) if a.len() == 2 && a[0].as_f64() == a[1].as_f64() => {}
        Some(Value::String(t)) if serde_json::from_str::<Vec<f64>>(t).map_or(false, |a| a.len() == 2 && a[0] == a[1]) => {}
        _ => bail!("Only square pixels are supported, so the pixel aspect can only be [1, 1] or file."),
    }
    if let Some(sp) = text(p, "colorSpace") {
        let space = if sp == "auto" { "rec709" } else { sp };
        if !crate::grade::SPACE_IDS.contains(&space) {
            bail!("\"{sp}\" is not a colour space Lara knows. Use \"List colour spaces\".");
        }
        for i in &list {
            media_mut(s, *i).color_space = space.to_string();
        }
    }
    Ok(json!({ "items": list }))
}

fn set_poster(s: &mut Session, p: &Value) -> Result<Value> {
    let item = item_arg(s, p)?;
    let m = s.project.media(item).unwrap();
    if m.kind != MediaKind::Video {
        bail!("Only a video has pictures to choose from.");
    }
    let t = match num(p, "time") {
        Some(x) => secs(x),
        None => match &s.source {
            Some(src) if src.media == item => src.playhead,
            _ => bail!("Say which moment (time), or open the file in the source monitor and move to it."),
        },
    };
    if t < 0 || t > m.duration {
        bail!("That moment is outside the file ({:.2} s long).", to_secs(m.duration));
    }
    media_mut(s, item).poster = Some(t);
    Ok(json!({ "item": item, "at": to_secs(t) }))
}

fn clear_poster(s: &mut Session, p: &Value) -> Result<Value> {
    let item = item_arg(s, p)?;
    media_mut(s, item).poster = None;
    Ok(json!({ "item": item }))
}

fn reveal(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = id(p, "clip").or_else(|| s.selection.first().copied()).ok_or_else(|| EditError("Select a clip first.".into()))?;
    let Some(clip) = s.project.seq.clip(cid) else { bail!("That clip is no longer on the timeline.") };
    let Some(m) = clip.media else { bail!("That clip does not play a file.") };
    s.lib_sel = vec![m];
    Ok(json!({ "item": m }))
}

// ---- frame holds and slow motion ---------------------------------------------------------------

fn frame_hold(s: &mut Session, p: &Value) -> Result<Value> {
    let list = picture_clips(s, p)?;
    let at = time(s, p, "time").unwrap_or(s.playhead);
    for c in &list {
        let clip = s.project.seq.clip_mut(*c).unwrap();
        let inside = at.clamp(clip.start, clip.end() - 1);
        clip.hold = Some(clip.src_time(inside));
    }
    Ok(json!({ "held": list.len() }))
}

fn frame_hold_options(s: &mut Session, p: &Value) -> Result<Value> {
    let list = picture_clips(s, p)?;
    let enabled = flag(p, "enabled").unwrap_or(true);
    let on = text(p, "holdOn");
    let here = s.playhead;
    for c in &list {
        let (media_start, fps) = {
            let clip = s.project.seq.clip(*c).unwrap();
            let m = s.project.media(clip.media.unwrap()).unwrap();
            (m.start.unwrap_or(0.0), m.fps)
        };
        let clip = s.project.seq.clip_mut(*c).unwrap();
        if let Some(h) = flag(p, "holdFilters") {
            clip.hold_filters = h;
        }
        if !enabled {
            clip.hold = None;
            clip.hold_filters = false;
            continue;
        }
        let last = clip.src_in + clip.src_len(clip.dur) - fps.frame();
        let picked = match on {
            Some("in") => Some(clip.src_in),
            Some("out") => Some(last.max(clip.src_in)),
            Some("playhead") => Some(clip.src_time(here.clamp(clip.start, clip.end() - 1))),
            Some("sequenceTime") => {
                let t = need(num(p, "time"), "the timeline time (time)")?;
                Some(clip.src_time(secs(t).clamp(clip.start, clip.end() - 1)))
            }
            Some("sourceTimecode") => match (text(p, "timecode"), num(p, "time")) {
                (Some(t), _) => match crate::interchange::parse_tc(t, fps) {
                    Some(n) => Some(secs((to_secs(fps.time_of(n)) - media_start).max(0.0))),
                    None => bail!("\"{t}\" is not a timecode like 01:00:00:00."),
                },
                (None, Some(x)) => Some(secs(x)),
                _ => bail!("Give the timecode (timecode) or the seconds into the file (time)."),
            },
            Some(other) => bail!("holdOn is sourceTimecode, sequenceTime, in, out or playhead, not \"{other}\"."),
            None => clip.hold.or(Some(clip.src_time(here.clamp(clip.start, clip.end() - 1)))),
        };
        clip.hold = picked;
    }
    Ok(json!({ "clips": list.len(), "enabled": enabled }))
}

fn insert_hold(s: &mut Session, p: &Value) -> Result<Value> {
    let at = time(s, p, "time").unwrap_or(s.playhead);
    let seq = &s.project.seq;
    let cid = match id(p, "clip") {
        Some(c) => c,
        None => {
            let under = seq.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hidden).flat_map(|t| t.clips.iter()).find(|c| c.media.is_some() && c.start <= at && at < c.end());
            match under {
                Some(c) => c.id,
                None => bail!("There is no picture clip under the playhead."),
            }
        }
    };
    let Some((ti, _)) = seq.find(cid) else { bail!("That clip is no longer on the timeline.") };
    let clip = seq.clip(cid).unwrap().clone();
    if seq.tracks[ti].kind != TrackKind::Video || clip.media.and_then(|m| s.project.media(m)).map_or(true, |m| m.kind != MediaKind::Video) {
        bail!("Only a clip that plays a video file can be frozen.");
    }
    if at < clip.start || at >= clip.end() {
        bail!("The moment has to be inside the clip.");
    }
    unlocked(seq, ti)?;
    let len = s.project.seq.fps.snap(secs(num(p, "seconds").unwrap_or(2.0))).max(s.project.seq.fps.frame());
    if num(p, "seconds").map_or(false, |x| x <= 0.0) {
        bail!("The freeze has to last longer than nothing.");
    }
    let frame = clip.src_time(at);
    let Project { seq, next_id, .. } = &mut s.project;
    let all: Vec<usize> = (0..seq.tracks.len()).filter(|i| !seq.tracks[*i].locked).collect();
    make_room(seq, next_id, &all, at, len);
    let mut still = clip;
    still.id = *next_id;
    *next_id += 1;
    still.start = at;
    still.dur = len;
    still.src_in = frame;
    still.speed = 1.0;
    still.hold = Some(frame);
    still.link = None;
    still.transition = None;
    still.fade_in = 0;
    still.fade_out = 0;
    let (ti, _) = seq.find(cid).unwrap();
    let made = still.id;
    seq.tracks[ti].insert(still);
    s.selection = vec![made];
    Ok(json!({ "clip": made, "seconds": to_secs(len) }))
}

fn set_mode(s: &mut Session, p: &Value, mode: &str) -> Result<Value> {
    let list = picture_clips(s, p)?;
    let value = match mode {
        "frameSampling" => "",
        "frameBlending" => "frameBlending",
        "opticalFlow" => "opticalFlow",
        other => bail!("The way is frameSampling, frameBlending or opticalFlow, not \"{other}\"."),
    };
    for c in &list {
        s.project.seq.clip_mut(*c).unwrap().interp = value.to_string();
    }
    Ok(json!({ "clips": list.len(), "mode": mode }))
}

fn set_interp(s: &mut Session, p: &Value) -> Result<Value> {
    let mode = need(text(p, "mode"), "frameSampling, frameBlending or opticalFlow")?.to_string();
    set_mode(s, p, &mode)
}
fn interp_sampling(s: &mut Session, p: &Value) -> Result<Value> {
    set_mode(s, p, "frameSampling")
}
fn interp_blending(s: &mut Session, p: &Value) -> Result<Value> {
    set_mode(s, p, "frameBlending")
}

// ---- swapping what a clip plays ----------------------------------------------------------------

/// Make a clip play its file from another moment while everything on it that changes over time stays where it was on
/// the timeline. Keyframes, the movement of masks, a frozen picture and rearranged music are kept in the file's time.
fn play_from(c: &mut Clip, to: Tick, file_length: Tick) {
    let by = to - c.src_in;
    c.src_in = to;
    if by == 0 {
        return;
    }
    for keys in c.keys.values_mut().chain(c.effects.iter_mut().flat_map(|e| e.keys.values_mut())) {
        keys.iter_mut().for_each(|k| k.t += by);
    }
    for m in &mut c.masks {
        m.track.iter_mut().for_each(|p| p.0 += by);
    }
    c.hold = c.hold.map(|t| (t + by).clamp(0, file_length));
    if let Some(r) = &mut c.remix {
        r.pieces.iter_mut().for_each(|p| *p = (p.0 + to_secs(by), p.1 + to_secs(by)));
    }
}

fn replace_with(s: &mut Session, list: Vec<Id>, new: Id, alone: bool, at: &dyn Fn(&Clip, &Media) -> Tick) -> Result<Value> {
    let Some(m) = s.project.media(new).cloned() else { bail!("That file is not in the library.") };
    let all = if alone { list } else { s.project.seq.with_links(&list) };
    let still = m.kind == MediaKind::Image;
    if still && all.iter().any(|c| s.project.seq.clip(*c).and_then(|c| c.media).and_then(|id| s.project.media(id)).is_none_or(|old| old.kind != MediaKind::Image)) {
        bail!("A picture cannot replace a clip of video or sound.");
    }
    let mut plan = vec![];
    for c in &all {
        let (ti, _) = s.project.seq.find(*c).unwrap();
        unlocked(&s.project.seq, ti)?;
        let clip = s.project.seq.clip(*c).unwrap();
        if clip.media.is_none() {
            bail!("\"{}\" does not play a file, so there is nothing to replace.", clip.name);
        }
        let kind = s.project.seq.tracks[ti].kind;
        if (kind == TrackKind::Video && !m.has_video) || (kind == TrackKind::Audio && !m.has_audio) {
            bail!("\"{}\" has no {}, which \"{}\" needs.", m.name, if kind == TrackKind::Video { "picture" } else { "sound" }, clip.name);
        }
        let start = if still { clip.src_in } else { at(clip, &m) };
        if !still && (start < 0 || start + clip.src_len(clip.dur) > m.duration) {
            bail!("\"{}\" is too short for \"{}\": it needs {:.2} s from {:.2} s.", m.name, clip.name, to_secs(clip.src_len(clip.dur)), to_secs(start.max(0)));
        }
        plan.push((*c, start));
    }
    for (c, start) in &plan {
        let old_name = s.project.seq.clip(*c).and_then(|x| x.media).and_then(|id| s.project.media(id)).map(|m| m.name.clone());
        let clip = s.project.seq.clip_mut(*c).unwrap();
        if old_name.as_deref() == Some(clip.name.as_str()) {
            clip.name = m.name.clone();
        }
        clip.media = Some(new);
        play_from(clip, *start, m.duration);
    }
    Ok(json!({ "replaced": plan.len(), "with": new }))
}

fn replace_source(s: &mut Session, p: &Value) -> Result<Value> {
    let Some(src) = s.source.clone() else { bail!("Open a file in the source monitor first.") };
    let list = targets(s, p)?;
    replace_with(s, list, src.media, false, &|_, _| src.mark_in.unwrap_or(0))
}

fn replace_source_match(s: &mut Session, p: &Value) -> Result<Value> {
    let Some(src) = s.source.clone() else { bail!("Open a file in the source monitor first.") };
    let list = targets(s, p)?;
    let here = s.playhead;
    for c in &list {
        let clip = s.project.seq.clip(*c).unwrap();
        if here < clip.start || here >= clip.end() {
            bail!("Put the playhead on the clip to line the frames up.");
        }
    }
    replace_with(s, list, src.media, false, &|c, _| src.playhead - c.src_len(here - c.start))
}

fn replace_bin(s: &mut Session, p: &Value) -> Result<Value> {
    let item = match id(p, "item").or_else(|| s.lib_sel.first().copied()) {
        Some(i) => i,
        None => bail!("Choose a file in the library first, or name it in item."),
    };
    let list = targets(s, p)?;
    let keep = flag(p, "keepSourceIn") == Some(true);
    let from = num(p, "at").map(secs);
    replace_with(s, list, item, flag(p, "alone") == Some(true), &move |c, m| from.unwrap_or(if keep { c.src_in } else { m.default_range().0 }))
}

fn sound_parts(s: &mut Session, p: &Value) -> Result<Value> {
    let given = targets(s, p)?;
    let parts = list_arg(p, "parts").unwrap_or_default();
    if parts.is_empty() {
        bail!("Say which library files hold the parts.");
    }
    let from = num(p, "at").map(secs).unwrap_or(0);
    let seq = &s.project.seq;
    let sounds = |c: &Id| seq.find(*c).is_some_and(|(t, _)| seq.tracks[t].kind == TrackKind::Audio) && seq.clip(*c).is_some_and(|c| c.media.is_some());
    let Some(first) = given.iter().copied().find(sounds).or_else(|| seq.with_links(&given).into_iter().find(sounds)) else {
        bail!("That clip has no sound on the timeline.");
    };
    // Every part is checked before anything changes.
    let need = seq.clip(first).map(|c| c.src_len(c.dur)).unwrap_or(0);
    for part in &parts {
        match s.project.media(*part) {
            Some(m) if m.has_audio && from >= 0 && from + need <= m.duration => {}
            Some(m) if m.has_audio => bail!("\"{}\" is too short for the clip.", m.name),
            Some(m) => bail!("\"{}\" has no sound.", m.name),
            None => bail!("That file is not in the library."),
        }
    }
    replace_with(s, vec![first], parts[0], true, &|_, _| from)?;
    if s.project.seq.clip(first).is_some_and(|c| c.link.is_none()) && parts.len() > 1 {
        let link = s.project.new_id();
        s.project.seq.clip_mut(first).unwrap().link = Some(link);
    }
    let mut made = vec![first];
    for part in &parts[1..] {
        let mut copy = s.project.seq.clip(first).unwrap().clone();
        copy.id = s.project.new_id();
        copy.media = Some(*part);
        copy.transition = None;
        let above = s.project.seq.find(*made.last().unwrap()).unwrap().0;
        let free = |i: &usize| *i > above && !s.project.seq.tracks[*i].locked && s.project.seq.tracks[*i].is_free(copy.start, copy.end());
        let row = match kind_tracks(&s.project.seq, TrackKind::Audio).into_iter().find(free) {
            Some(i) => i,
            None => {
                super::track_add(s, &json!({ "kind": "audio" }))?;
                s.project.seq.tracks.len() - 1
            }
        };
        made.push(copy.id);
        s.project.seq.tracks[row].insert(copy);
    }
    for (c, part) in made.iter().zip(&parts) {
        let name = s.project.media(*part).map(|m| m.name.clone()).unwrap_or_default();
        s.project.seq.clip_mut(*c).unwrap().name = name;
    }
    s.selection = made.clone();
    Ok(json!({ "clips": made }))
}

// ---- listening and reading files ---------------------------------------------------------------

fn audio_peak(s: &mut Session, p: &Value) -> Result<Value> {
    let list = targets(s, p)?;
    let Some(measured) = p.get("measured").and_then(Value::as_object) else { bail!("Lara has to listen to the sound first. Use this from the app or the command-line tool.") };
    let mut out = vec![];
    for c in list {
        match measured.get(&c.to_string()) {
            Some(m) => out.push(json!({ "clip": c, "peakDb": m["peak"] })),
            None => bail!("That clip has no sound to listen to."),
        }
    }
    Ok(json!({ "peaks": out }))
}

fn gen_waveform(s: &mut Session, p: &Value) -> Result<Value> {
    let _ = s;
    let Some(w) = p.get("waveforms").and_then(Value::as_object) else { bail!("Lara has to listen to the files first. Use this from the app or the command-line tool.") };
    Ok(json!({ "files": w.len(), "points": w.values().filter_map(Value::as_u64).sum::<u64>() }))
}

fn made_files(s: &mut Session, p: &Value, what: &str, label: &dyn Fn(&Media, &Value) -> String) -> Result<Value> {
    let Some(Value::Array(made)) = (match p.get("made") { Some(Value::String(t)) => serde_json::from_str(t).ok(), Some(v) => Some(v.clone()), None => None }) else {
        bail!("Lara has to write the {what} first. Use this from the app or the command-line tool.");
    };
    let mut added = vec![];
    for m in &made {
        let (Some(path), Some(info)) = (m["path"].as_str(), m.get("info")) else { continue };
        let source = m["item"].as_u64().and_then(|i| s.project.media(i)).cloned();
        let mut params = info.clone();
        params["path"] = json!(path);
        params["kind"] = json!("audio");
        params["hasVideo"] = json!(false);
        params["hasAudio"] = json!(true);
        if let Some(src) = &source {
            params["name"] = json!(label(src, m));
            if let Some(b) = src.bin {
                params["bin"] = json!(b);
            }
        }
        let r = super::media_add(s, &params)?;
        if let Some(id) = r["media"].as_u64() {
            added.push(id);
        }
    }
    if added.is_empty() {
        bail!("None of those files has sound to {what}.");
    }
    s.lib_sel = added.clone();
    Ok(json!({ "added": added }))
}

fn extract_audio(s: &mut Session, p: &Value) -> Result<Value> {
    items_arg(s, p)?;
    made_files(s, p, "extract", &|src, _| format!("{} (sound)", src.name))
}

fn breakout_mono(s: &mut Session, p: &Value) -> Result<Value> {
    items_arg(s, p)?;
    made_files(s, p, "split", &|src, m| format!("{} ({})", src.name, m["channel"].as_str().unwrap_or("mono")))
}

fn scene_detect(s: &mut Session, p: &Value) -> Result<Value> {
    let list = picture_clips(s, p)?;
    let Some(scenes) = (match p.get("scenes") { Some(Value::String(t)) => serde_json::from_str::<Value>(t).ok(), Some(v) => Some(v.clone()), None => None }).and_then(|v| v.as_object().cloned()) else {
        bail!("Lara has to look through the footage first. Use this from the app or the command-line tool.");
    };
    let (apply, subclips, markers) = (flag(p, "applyCuts").unwrap_or(true), flag(p, "createSubclips") == Some(true), flag(p, "generateMarkers") == Some(true));
    let fps = s.project.seq.fps;
    let min_len = fps.frame() * whole(p, "minShotFrames").unwrap_or(6).max(1);
    let mut found = 0usize;
    let mut subs = 0usize;
    for cid in list {
        let Some(times) = scenes.get(&cid.to_string()).and_then(Value::as_array) else { continue };
        let clip = s.project.seq.clip(cid).unwrap().clone();
        let end = clip.src_in + clip.src_len(clip.dur);
        // Changes inside the part the clip plays, kept only when the shots they leave are long enough.
        let mut cuts: Vec<Tick> = vec![];
        let mut last = clip.src_in;
        for t in times.iter().filter_map(Value::as_f64).map(secs) {
            let at_tl = fps.snap(clip.start + ((t - clip.src_in) as f64 / clip.speed).round() as Tick);
            let t_src = clip.src_in + clip.src_len(at_tl - clip.start);
            if t_src <= last || t_src >= end || (t_src - last) < clip.src_len(min_len) || (end - t_src) < clip.src_len(min_len) {
                continue;
            }
            cuts.push(t_src);
            last = t_src;
        }
        found += cuts.len();
        let tl = |t_src: Tick| clip.start + ((t_src - clip.src_in) as f64 / clip.speed).round() as Tick;
        if markers {
            for t in &cuts {
                let mid = s.project.new_id();
                s.project.seq.markers.push(Marker { id: mid, at: fps.snap(tl(*t)), name: "Scene change".into(), color: "#FFC83D".into(), dur: 0, kind: "comment".into() });
            }
            s.project.seq.markers.sort_by_key(|m| m.at);
        }
        if subclips {
            let m = s.project.media(clip.media.unwrap()).unwrap().clone();
            let mut edges = vec![clip.src_in];
            edges.extend(cuts.iter().copied());
            edges.push(end);
            for (n, w) in edges.windows(2).enumerate() {
                let nid = s.project.new_id();
                let mut sub = m.clone();
                sub.id = nid;
                sub.name = format!("{} shot {}", m.name, n + 1);
                sub.subclip_of = Some(m.subclip_of.unwrap_or(m.id));
                sub.sub_restrict = true;
                sub.mark_in = Some(w[0]);
                sub.mark_out = Some(w[1]);
                sub.poster = None;
                s.project.media.push(sub);
                subs += 1;
            }
        }
        if apply {
            let Project { seq, next_id, .. } = &mut s.project;
            let (ti, _) = seq.find(cid).unwrap();
            unlocked(seq, ti)?;
            let all = seq.with_links(&[cid]);
            // From the end backwards, so the pieces on the left keep the ids that were named.
            for t in cuts.iter().rev() {
                seq.split_at(fps.snap(tl(*t)), Some(&all), next_id);
            }
        }
    }
    if found == 0 {
        bail!("No change of shot was found in the selected clips.");
    }
    Ok(json!({ "cuts": found, "subclips": subs }))
}

// ---- a bin laid out as a sequence ---------------------------------------------------------------

fn automate(s: &mut Session, p: &Value) -> Result<Value> {
    let mut items = items_arg(s, p)?;
    if text(p, "ordering").unwrap_or("selection") == "sort" {
        items.sort_by_key(|i| s.project.media(*i).map(|m| m.name.to_lowercase()).unwrap_or_default());
    }
    let fps = s.project.seq.fps;
    let overlap = fps.frame() * whole(p, "overlapFrames").unwrap_or(30).max(0);
    let still = whole(p, "stillFrames").map(|f| fps.frame() * f.max(1));
    let (ignore_video, ignore_audio) = (flag(p, "ignoreVideo") == Some(true), flag(p, "ignoreAudio") == Some(true));
    if ignore_video && ignore_audio {
        bail!("Leaving out both the picture and the sound leaves nothing to put down.");
    }
    let (video_tx, audio_tx) = (flag(p, "videoTransition").unwrap_or(true), flag(p, "audioTransition").unwrap_or(true));
    let mode = if text(p, "method") == Some("insert") { "insert" } else { "overwrite" };
    let markers: Vec<Tick> = if text(p, "placement") == Some("unnumberedMarkers") {
        let m: Vec<Tick> = s.project.seq.markers.iter().map(|m| m.at).collect();
        if m.is_empty() {
            bail!("There are no markers to put the files at.");
        }
        m
    } else {
        vec![]
    };
    let mut cursor = s.playhead;
    let mut placed = 0usize;
    let mut tx = 0usize;
    let mut skipped = 0usize;
    let mut previous_video = false;
    let mut previous_audio = false;
    let mut all: Vec<Id> = vec![];
    for (n, item) in items.iter().enumerate() {
        let Some(m) = s.project.media(*item).cloned() else { continue };
        let at = if markers.is_empty() { cursor } else { match markers.get(n) { Some(t) => *t, None => break } };
        let mut params = json!({ "media": item, "at": to_secs(at), "mode": mode });
        if m.kind == MediaKind::Image {
            if let Some(d) = still {
                params["duration"] = json!(to_secs(d));
            }
        }
        let made = super::clip_add(s, &params)?;
        let ids: Vec<Id> = made["clips"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
        let (mut has_video, mut has_audio) = (false, false);
        for c in &ids {
            let (ti, _) = s.project.seq.find(*c).unwrap();
            let kind = s.project.seq.tracks[ti].kind;
            if (kind == TrackKind::Video && ignore_video) || (kind == TrackKind::Audio && ignore_audio) {
                let (ti, ci) = s.project.seq.find(*c).unwrap();
                s.project.seq.tracks[ti].clips.remove(ci);
                continue;
            }
            all.push(*c);
            match kind {
                TrackKind::Video => has_video = true,
                TrackKind::Audio => has_audio = true,
            }
            let wanted = if kind == TrackKind::Video { video_tx && previous_video && overlap > 0 } else { audio_tx && previous_audio && overlap > 0 };
            if wanted {
                let name = if kind == TrackKind::Video { s.project.default_transition.clone().filter(|k| crate::effects::find_transition(k).map_or(false, |(_, a)| !a)).unwrap_or_else(|| "cross_dissolve".into()) } else { "smooth_crossfade".to_string() };
                match super::transitions::put(s, *c, &name, to_secs(overlap)) {
                    Ok(()) => tx += 1,
                    Err(_) => skipped += 1,
                }
            }
        }
        previous_video = has_video;
        previous_audio = has_audio;
        let end = ids.iter().filter_map(|c| s.project.seq.clip(*c)).map(|c| c.end()).max().unwrap_or(at);
        cursor = end;
        placed += 1;
    }
    s.selection = all.clone();
    s.playhead = cursor;
    let mut out = json!({ "placed": placed, "clips": all, "transitions": tx });
    if skipped > 0 {
        out["warnings"] = json!([format!("{skipped} dissolve(s) were left out because the clips had too little extra footage to dissolve over.")]);
    }
    Ok(out)
}
