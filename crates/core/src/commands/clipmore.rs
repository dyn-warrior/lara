//! More clip settings: which sound channels are heard, how interlaced footage is read, optical-flow slow motion,
//! captions that travel inside a file, and rearranging music to fit a new length.

use super::*;
use crate::model::{Caption, FieldOptions, MediaKind, Remix, TrackKind};
use crate::remix;

pub static CLIPMORE: &[Command] = &[
    cmd!("clip.audio-channels", "Choose sound channels", "Clips", "Shift+G", true, audio_channels, "Choose which channel of the file is heard on each side: both mixed to one, the stereo pair as it is, left only, right only, or swapped.", [
        opt("items", "text", "Which library files (a list). Default the sound clips chosen on the timeline."), req("format", "choice:mono|stereo|5.1|adaptive", "mono mixes to one; stereo keeps two; adaptive leaves it as recorded. Lara mixes in stereo, so 5.1 is refused."),
        opt("clips", "text", "For stereo: for each side, which file channels it plays, like [[0],[1]] (normal), [[1],[0]] (swapped) or [[0],[0]] (left on both sides)."), opt("channels", "text", "For mono: which file channels are heard, like [0] for left only. Default both.")]),
    cmd!("clip.field-options", "Interlaced footage options", "Clips", "", true, field_options, "Say how interlaced footage is read: turn it into whole pictures, take out flicker, or swap which half-picture comes first.", [
        opt("clips", "text", "Which clips. Default the chosen ones."), opt("reverseFieldDominance", "bool", "The other half-picture comes first."),
        opt("processing", "choice:none|alwaysDeinterlace|flickerRemoval", "None, always make whole pictures, or take out the flicker of thin lines.")]),
    cmd!("clip.time-interpolation.optical-flow", "Make new frames for slow motion", "Clips", "", true, interp_optical, "Slow motion makes new in-between pictures by following how things move, which looks smoother than mixing two pictures.", [CLIPS]),
    cmd!("clip.restore-captions-from-source", "Bring back the captions in the file", "Clips", "", true, restore_captions, "Put the subtitles or captions that travel inside the clip's file back on the timeline as a caption row.", [opt("clip", "clip", "Which clip. Default the chosen one."), opt("text", "text", "Filled in by Lara.")]),
    cmd!("clip.fit-music.enable", "Allow fitting to a length", "Clips", "", true, remix_enable, "Turn a music clip into one that can be rearranged to a new length.", [opt("clip", "clip", "Which clip. Default the chosen one.")]),
    cmd!("clip.fit-music.settings", "Fit music settings", "Clips", "", true, remix_properties, "Set the new length and how finely and how much the music is rearranged.", [
        opt("clip", "clip", "Which clip."), opt("duration", "number", "New length in ticks."), opt("seconds", "seconds", "Or in seconds."), opt("frame", "number", "Or in frames."), opt("timecode", "text", "Or a timecode like 00:02:30:00."),
        opt("segments", "number", "0 to 100. More cuts the music into shorter stretches."), opt("variations", "number", "0 to 100. More shuffles the order."), opt("beats", "text", "Filled in by Lara.")]),
    cmd!("clip.fit-music", "Fit music to a length", "Clips", "", true, remix_now, "Rearrange the music so it lasts about the length you give, keeping its beginning and its ending and joining stretches on bar lines.", [
        opt("clip", "clip", "Which clip."), opt("duration", "number", "New length in ticks."), opt("seconds", "seconds", "Or in seconds."), opt("frame", "number", "Or in frames."), opt("timecode", "text", "Or a timecode like 00:02:30:00."),
        opt("segments", "number", "0 to 100. More cuts the music into shorter stretches."), opt("variations", "number", "0 to 100. More shuffles the order."), opt("beats", "text", "Filled in by Lara.")]),
    cmd!("clip.fit-music.undo", "Undo the music fit", "Clips", "", true, remix_revert, "Put the music back as it was.", [opt("clip", "clip", "Which clip.")]),
];

fn list(p: &Value, k: &str) -> Option<Vec<Id>> {
    match p.get(k)? {
        Value::Array(a) => Some(a.iter().filter_map(Value::as_u64).collect()),
        Value::String(t) => serde_json::from_str(t).ok(),
        _ => None,
    }
}

fn json_arg(p: &Value, k: &str) -> Option<Value> {
    match p.get(k)? {
        Value::String(t) => serde_json::from_str(t).ok(),
        v => Some(v.clone()),
    }
}

// ---- sound channels --------------------------------------------------------------------------

fn audio_channels(s: &mut Session, p: &Value) -> Result<Value> {
    let format = need(text(p, "format"), "mono, stereo or adaptive")?;
    let map: Option<[i8; 2]> = match format {
        "mono" => {
            let chosen: Vec<i64> = json_arg(p, "channels").and_then(|v| v.as_array().map(|a| a.iter().filter_map(Value::as_i64).collect())).unwrap_or_default();
            match chosen.as_slice() {
                [c] if (0..=1).contains(c) => Some([*c as i8, *c as i8]),
                _ => Some([-1, -1]),
            }
        }
        "stereo" => match json_arg(p, "clips") {
            Some(Value::Array(sides)) if sides.len() == 2 => {
                let mut m = [0i8; 2];
                for (i, side) in sides.iter().enumerate() {
                    let ch: Vec<i64> = side.as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
                    if ch.iter().any(|c| !(0..=1).contains(c)) {
                        bail!("The file has two channels, numbered 0 and 1.");
                    }
                    m[i] = match ch.as_slice() { [c] => *c as i8, [] => bail!("Each side needs a channel."), _ => -1 };
                }
                if m == [0, 1] { None } else { Some(m) }
            }
            Some(_) => bail!("Give the channels for each side, like [[0],[1]]."),
            None => None,
        },
        "adaptive" => None,
        "5.1" => bail!("Lara mixes in stereo, so it cannot keep 5.1 channels. Use mono, stereo or adaptive."),
        other => bail!("The format is mono, stereo or adaptive, not \"{other}\"."),
    };
    let wanted: Vec<Id> = match list(p, "items") {
        Some(items) => s.project.seq.clips().filter(|c| c.media.map_or(false, |m| items.contains(&m))).map(|c| c.id).collect(),
        None => s.selection.clone(),
    };
    let sound: Vec<Id> = wanted.into_iter().filter(|c| s.project.seq.find(*c).map_or(false, |(ti, _)| s.project.seq.tracks[ti].kind == TrackKind::Audio)).collect();
    if sound.is_empty() {
        bail!("Select a sound clip, or say which files (items).");
    }
    for c in &sound {
        s.project.seq.clip_mut(*c).unwrap().audio_map = map;
    }
    Ok(json!({ "clips": sound.len(), "map": map }))
}

// ---- interlaced footage -------------------------------------------------------------------------

fn field_options(s: &mut Session, p: &Value) -> Result<Value> {
    let named = list(p, "clips");
    let wanted = named.unwrap_or_else(|| s.selection.clone());
    let video: Vec<Id> = wanted.into_iter().filter(|c| s.project.seq.find(*c).map_or(false, |(ti, ci)| s.project.seq.tracks[ti].kind == TrackKind::Video && s.project.seq.tracks[ti].clips[ci].media.and_then(|m| s.project.media(m)).map_or(false, |m| m.kind == MediaKind::Video))).collect();
    if video.is_empty() {
        bail!("Select a clip that plays a video file.");
    }
    let processing = text(p, "processing");
    if let Some(x) = processing {
        if !matches!(x, "none" | "alwaysDeinterlace" | "flickerRemoval") {
            bail!("Processing is none, alwaysDeinterlace or flickerRemoval, not \"{x}\".");
        }
    }
    let reverse = flag(p, "reverseFieldDominance");
    for c in &video {
        let clip = s.project.seq.clip_mut(*c).unwrap();
        let mut f = clip.field.clone().unwrap_or(FieldOptions { reverse: false, processing: "none".into() });
        if let Some(r) = reverse {
            f.reverse = r;
        }
        if let Some(x) = processing {
            f.processing = x.to_string();
        }
        clip.field = if !f.reverse && f.processing == "none" { None } else { Some(f) };
    }
    Ok(json!({ "clips": video.len() }))
}

fn interp_optical(s: &mut Session, p: &Value) -> Result<Value> {
    let wanted = list(p, "clips").or_else(|| id(p, "clip").map(|c| vec![c])).unwrap_or_else(|| s.selection.clone());
    let video: Vec<Id> = wanted.into_iter().filter(|c| s.project.seq.find(*c).map_or(false, |(ti, ci)| s.project.seq.tracks[ti].kind == TrackKind::Video && s.project.seq.tracks[ti].clips[ci].media.and_then(|m| s.project.media(m)).map_or(false, |m| m.kind == MediaKind::Video))).collect();
    if video.is_empty() {
        bail!("Select a clip that plays a video file.");
    }
    for c in &video {
        s.project.seq.clip_mut(*c).unwrap().interp = "opticalFlow".into();
    }
    Ok(json!({ "clips": video.len(), "mode": "opticalFlow" }))
}

// ---- captions inside the file ---------------------------------------------------------------

fn restore_captions(s: &mut Session, p: &Value) -> Result<Value> {
    let c = id(p, "clip").or_else(|| s.selection.first().copied());
    let Some(c) = c else { bail!("Select a clip first.") };
    let Some(clip) = s.project.seq.clip(c) else { bail!("That clip is no longer on the timeline.") };
    let Some(body) = text(p, "text") else { bail!("Lara has to read the file for its captions first. Use this from the app or the command-line tool.") };
    let (start, src_in, src_out) = (clip.start, clip.src_in, clip.src_in + clip.src_len(clip.dur));
    let name = clip.name.clone();
    let cues = super::captions::parse_cues(body);
    if cues.is_empty() {
        bail!("There are no captions or subtitles inside this clip's file.");
    }
    let fps = s.project.seq.fps;
    let made = super::captions::new_track(s, &json!({ "name": format!("{name} captions"), "language": "en" }))?;
    let ti = s.project.seq.captions.len() - 1;
    let mut kept = 0;
    for (a, b, t) in &cues {
        // Only what falls in the part of the file the clip plays, moved to where the clip is on the timeline.
        let (a, b) = (secs(*a), secs(*b));
        if b <= src_in || a >= src_out {
            continue;
        }
        let (a, b) = (a.max(src_in), b.min(src_out));
        let (ta, tb) = (fps.snap(start + (a - src_in)), fps.snap(start + (b - src_in)));
        let cid = s.project.new_id();
        s.project.seq.captions[ti].captions.push(Caption { id: cid, start: ta, end: tb.max(ta + fps.frame()), text: t.clone(), speaker: None });
        kept += 1;
    }
    if kept == 0 {
        s.project.seq.captions.pop();
        bail!("The captions in this file are all outside the part this clip plays.");
    }
    super::captions::sort(&mut s.project.seq.captions[ti]);
    Ok(json!({ "track": made["track"], "count": kept }))
}

// ---- remix ----------------------------------------------------------------------------------------

fn remix_clip(s: &Session, p: &Value) -> Result<Id> {
    let c = id(p, "clip").or_else(|| s.selection.first().copied());
    let Some(c) = c else { bail!("Select a music clip first.") };
    let Some((ti, _)) = s.project.seq.find(c) else { bail!("That clip is no longer on the timeline.") };
    if s.project.seq.tracks[ti].kind != TrackKind::Audio {
        bail!("Only sound clips can be remixed.");
    }
    Ok(c)
}

fn remix_enable(s: &mut Session, p: &Value) -> Result<Value> {
    let c = remix_clip(s, p)?;
    let clip = s.project.seq.clip_mut(c).unwrap();
    if clip.remix.is_none() {
        clip.remix = Some(Remix { target: None, segments: 50.0, variations: 50.0, pieces: vec![], original: clip.dur });
    }
    Ok(json!({ "clip": c }))
}

fn target_seconds(s: &Session, p: &Value) -> Result<Option<f64>> {
    let fps = s.project.seq.fps;
    if let Some(t) = num(p, "duration") {
        return Ok(Some(to_secs(t.round() as Tick)));
    }
    if let Some(x) = num(p, "seconds") {
        return Ok(Some(x));
    }
    if let Some(f) = num(p, "frame") {
        return Ok(Some(to_secs(fps.time_of(f.round() as i64))));
    }
    if let Some(t) = text(p, "timecode") {
        return match crate::interchange::parse_tc(t, fps) {
            Some(n) => Ok(Some(to_secs(fps.time_of(n)))),
            None => bail!("\"{t}\" is not a timecode like 00:02:30:00."),
        };
    }
    Ok(None)
}

fn remix_set(s: &mut Session, p: &Value, run: bool) -> Result<Value> {
    let c = remix_clip(s, p)?;
    let target = target_seconds(s, p)?;
    {
        let clip = s.project.seq.clip_mut(c).unwrap();
        if clip.remix.is_none() {
            clip.remix = Some(Remix { target: None, segments: 50.0, variations: 50.0, pieces: vec![], original: clip.dur });
        }
        let r = clip.remix.as_mut().unwrap();
        if let Some(t) = target {
            r.target = Some(t);
        }
        if let Some(x) = num(p, "segments") {
            r.segments = x.clamp(0.0, 100.0);
        }
        if let Some(x) = num(p, "variations") {
            r.variations = x.clamp(0.0, 100.0);
        }
    }
    let r = s.project.seq.clip(c).unwrap().remix.clone().unwrap();
    // Without a length and the beats there is nothing to rearrange yet; the settings are kept.
    let Some(want) = r.target else {
        if run {
            bail!("Say how long it should be (seconds, duration, frame or timecode).");
        }
        return Ok(json!({ "clip": c, "planned": false }));
    };
    let beats: Vec<f64> = match json_arg(p, "beats") {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_f64).collect(),
        _ if run => bail!("Lara has to listen to the music for its beat first. Use this from the app or the command-line tool."),
        _ => return Ok(json!({ "clip": c, "planned": false })),
    };
    let clip = s.project.seq.clip(c).unwrap();
    if (clip.speed - 1.0).abs() > 1e-9 {
        bail!("Set the clip's speed back to 100 % before remixing it.");
    }
    // The part of the file as it was before any remix.
    let (from, to) = (to_secs(clip.src_in), to_secs(clip.src_in) + to_secs(r.original));
    let pieces = match remix::plan(&beats, from, to, want, r.segments, r.variations) {
        Ok(x) => x,
        Err(e) => bail!("{e}"),
    };
    let new_len = secs(remix::length(&pieces));
    // The new length must fit before the next clip.
    let (ti, ci) = s.project.seq.find(c).unwrap();
    let end = clip.start + new_len;
    if let Some(next) = s.project.seq.tracks[ti].clips.get(ci + 1) {
        if next.start < end {
            bail!("There is not room: the remixed music would run into the next clip. Move that clip along first.");
        }
    }
    let clip = s.project.seq.clip_mut(c).unwrap();
    clip.dur = new_len;
    clip.fade_in = clip.fade_in.min(new_len);
    clip.fade_out = clip.fade_out.min(new_len);
    clip.remix.as_mut().unwrap().pieces = pieces.clone();
    Ok(json!({ "clip": c, "planned": true, "seconds": to_secs(new_len), "pieces": pieces.len() }))
}

fn remix_properties(s: &mut Session, p: &Value) -> Result<Value> {
    remix_set(s, p, false)
}

fn remix_now(s: &mut Session, p: &Value) -> Result<Value> {
    remix_set(s, p, true)
}

fn remix_revert(s: &mut Session, p: &Value) -> Result<Value> {
    let c = remix_clip(s, p)?;
    let clip = s.project.seq.clip_mut(c).unwrap();
    let Some(r) = clip.remix.take() else { bail!("That clip has not been remixed.") };
    clip.dur = r.original;
    Ok(json!({ "clip": c, "seconds": to_secs(clip.dur) }))
}
