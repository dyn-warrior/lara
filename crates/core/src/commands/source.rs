//! The source monitor: look at one file on its own, mark the part you want, and put it on the timeline.

use super::*;
use crate::Source;

pub static SOURCE: &[Command] = &[
    cmd!("viewer.open", "Open a file in the source monitor", "Source", "", false, open, "Look at a library file (or the file a clip plays) on its own.", [opt("item", "media", "Which library file."), opt("clip", "clip", "Or a clip: its file opens with the part it uses marked.")]),
    cmd!("viewer.close", "Close the source monitor", "Source", "", false, close, "Stop looking at the file.", []),
    cmd!("viewer.close-all", "Close all sources", "Source", "", false, close_all, "Stop looking at every file.", []),
    cmd!("viewer.set-playhead", "Move in the source", "Source", "", false, set_playhead, "Go to a moment in the open file.", [opt("seconds", "seconds", "Seconds from the start of the file."), opt("frame", "number", "Or a frame number."), opt("time", "number", "Or ticks.")]),
    cmd!("viewer.mark-in", "Set the source In point", "Source", "", false, mark_in, "Mark where the part you want starts.", [opt("seconds", "seconds", "Default the source playhead.")]),
    cmd!("viewer.mark-out", "Set the source Out point", "Source", "", false, mark_out, "Mark where the part you want ends.", [opt("seconds", "seconds", "Default the source playhead.")]),
    cmd!("viewer.clear-marks", "Clear the source In and Out", "Source", "", false, clear_marks, "Use the whole file again.", []),
    cmd!("viewer.inspect", "Show the source monitor", "Source", "", false, inspect, "The open file, its playhead and marks.", []),
    cmd!("viewer.insert", "Insert from the source", "Source", ",", true, insert, "Put the marked part on the timeline at the playhead, pushing later clips along.", [opt("matchSequence", "bool", "First make the project's size and frame rate match the file.")]),
    cmd!("viewer.overwrite", "Overwrite from the source", "Source", ".", true, overwrite, "Put the marked part on the timeline at the playhead, replacing what is there.", [opt("matchSequence", "bool", "First make the project's size and frame rate match the file.")]),
];

fn current(s: &Session) -> Result<&Source> {
    s.source.as_ref().ok_or_else(|| EditError("Open a file in the source monitor first.".into()))
}

fn open(s: &mut Session, p: &Value) -> Result<Value> {
    let (mid, marks) = match (id(p, "item"), id(p, "clip")) {
        (Some(m), _) => (m, None),
        (None, Some(c)) => {
            let Some(clip) = s.project.seq.clip(c) else { bail!("That clip is no longer on the timeline.") };
            let Some(m) = clip.media else { bail!("That clip does not play a file.") };
            (m, Some((clip.src_in, clip.src_in + clip.src_len(clip.dur))))
        }
        _ => bail!("Say which file to open: item or clip."),
    };
    let Some(m) = s.project.media(mid) else { bail!("That file is not in the library.") };
    let _ = m;
    s.source = Some(Source { media: mid, playhead: marks.map_or(0, |m| m.0), mark_in: marks.map(|m| m.0), mark_out: marks.map(|m| m.1), split: Default::default() });
    Ok(json!({ "media": mid }))
}

fn close(s: &mut Session, _: &Value) -> Result<Value> {
    current(s)?;
    s.source = None;
    Ok(json!({}))
}

fn close_all(s: &mut Session, _: &Value) -> Result<Value> {
    s.source = None;
    Ok(json!({}))
}

fn span(s: &Session) -> Result<Tick> {
    let src = current(s)?;
    Ok(s.project.media(src.media).map_or(0, |m| m.duration))
}

fn set_playhead(s: &mut Session, p: &Value) -> Result<Value> {
    let max = span(s)?;
    let fps = s.project.seq.fps;
    let t = match (num(p, "seconds"), whole(p, "frame"), whole(p, "time")) {
        (Some(x), _, _) => secs(x),
        (None, Some(f), _) => fps.time_of(f),
        (None, None, Some(t)) => t,
        _ => bail!("Say where to go: seconds, frame or time."),
    };
    let t = fps.snap(t.clamp(0, max));
    s.source.as_mut().unwrap().playhead = t;
    Ok(json!({ "playhead": to_secs(t) }))
}

fn mark(s: &mut Session, p: &Value, which_in: bool) -> Result<Value> {
    let max = span(s)?;
    let at = num(p, "seconds").map(secs).unwrap_or(current(s)?.playhead).clamp(0, max);
    let src = s.source.as_mut().unwrap();
    if which_in {
        src.mark_in = Some(at);
        if src.mark_out.map_or(false, |o| o <= at) {
            src.mark_out = None;
        }
    } else {
        src.mark_out = Some(at);
        if src.mark_in.map_or(false, |i| i >= at) {
            src.mark_in = None;
        }
    }
    Ok(json!({ "at": to_secs(at) }))
}

fn mark_in(s: &mut Session, p: &Value) -> Result<Value> {
    mark(s, p, true)
}
fn mark_out(s: &mut Session, p: &Value) -> Result<Value> {
    mark(s, p, false)
}

fn clear_marks(s: &mut Session, _: &Value) -> Result<Value> {
    current(s)?;
    let src = s.source.as_mut().unwrap();
    src.mark_in = None;
    src.mark_out = None;
    src.split = Default::default();
    Ok(json!({}))
}

fn inspect(s: &mut Session, _: &Value) -> Result<Value> {
    let src = current(s)?;
    let m = s.project.media(src.media);
    Ok(json!({
        "media": src.media, "name": m.map(|m| m.name.clone()), "duration": m.map(|m| to_secs(m.duration)),
        "playhead": to_secs(src.playhead), "markIn": src.mark_in.map(to_secs), "markOut": src.mark_out.map(to_secs),
    }))
}

fn put(s: &mut Session, p: &Value, mode: &str) -> Result<Value> {
    let src = current(s)?.clone();
    let Some(m) = s.project.media(src.media).cloned() else { bail!("That file is no longer in the library.") };
    if flag(p, "matchSequence") == Some(true) && m.has_video && m.width > 0 && m.height > 0 {
        s.project.seq.width = m.width;
        s.project.seq.height = m.height;
        s.project.seq.fps = m.fps;
    }
    let mut params = json!({ "media": src.media, "at": to_secs(s.playhead), "mode": mode });
    // With separate picture and sound points, each part is cut to its own range.
    let mut ranges: Option<((Tick, Tick), (Tick, Tick))> = None;
    if m.kind != crate::model::MediaKind::Image {
        let (a, b) = (src.mark_in.unwrap_or(0), src.mark_out.unwrap_or(m.duration));
        if b <= a {
            bail!("The Out point has to come after the In point.");
        }
        let sp = &src.split;
        if sp.any() {
            let v = (sp.video_in.unwrap_or(a), sp.video_out.unwrap_or(b));
            let au = (sp.audio_in.unwrap_or(a), sp.audio_out.unwrap_or(b));
            if v.1 <= v.0 || au.1 <= au.0 {
                bail!("A picture or sound Out point has to come after its In point.");
            }
            params["sourceIn"] = json!(to_secs(v.0.min(au.0)));
            params["sourceOut"] = json!(to_secs(v.1.max(au.1)));
            ranges = Some((v, au));
        } else {
            params["sourceIn"] = json!(to_secs(a));
            params["sourceOut"] = json!(to_secs(b));
        }
    }
    let out = super::clip_add(s, &params)?;
    if let Some((v, au)) = ranges {
        let lo = v.0.min(au.0);
        let made: Vec<Id> = out["clips"].as_array().map(|l| l.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
        for cid in made {
            let Some((ti, _)) = s.project.seq.find(cid) else { continue };
            let (from, to) = if s.project.seq.tracks[ti].kind == crate::model::TrackKind::Video { v } else { au };
            let c = s.project.seq.clip_mut(cid).unwrap();
            let (head, tail) = (from - lo, (c.src_in + c.src_len(c.dur)) - to);
            let (head_t, tail_t) = ((head as f64 / c.speed).round() as Tick, (tail as f64 / c.speed).round() as Tick);
            c.start += head_t;
            c.src_in += head;
            c.dur -= head_t + tail_t;
        }
    }
    // The playhead moves to the end of what was put down, ready for the next one.
    let end = s.project.seq.clips().filter(|c| out["clips"].as_array().map_or(false, |l| l.iter().any(|x| x.as_u64() == Some(c.id)))).map(|c| c.end()).max();
    if let Some(e) = end {
        s.playhead = e;
    }
    Ok(out)
}

fn insert(s: &mut Session, p: &Value) -> Result<Value> {
    put(s, p, "insert")
}
fn overwrite(s: &mut Session, p: &Value) -> Result<Value> {
    put(s, p, "overwrite")
}
