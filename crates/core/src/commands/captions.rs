//! Captions: rows of timed text, their look, and subtitle files.

use super::*;
use crate::model::{Caption, CaptionStyle, CaptionTrack};

pub static CAPTIONS: &[Command] = &[
    cmd!("captions.new-track", "Add caption track", "Captions", "", true, new_track, "Make a new row of captions.", [
        opt("format", "choice:Subtitle|CEA-608|CEA-708|Teletext", "Kind of captions. Default Subtitle."), opt("name", "text", "Name of the row."), opt("language", "text", "Language code, for example en.")]),
    cmd!("captions.delete-track", "Delete caption track", "Captions", "", true, delete_track, "Remove a row of captions and everything on it.", [req("track", "text", "The track id or C1, C2...")]),
    cmd!("captions.set-track", "Change caption track", "Captions", "", true, set_track, "Rename a caption row, change its language, or lock or hide it.", [
        req("track", "text", "The track id or C1, C2..."), opt("name", "text", "New name."), opt("format", "choice:Subtitle|CEA-608|CEA-708|Teletext", "Kind of captions."), opt("language", "text", "Language code."),
        opt("enabled", "bool", "Show these captions on the picture."), opt("locked", "bool", "Locked rows cannot be changed."), opt("syncLock", "bool", "Keep in step when the timeline is changed.")]),
    cmd!("captions.set-style", "Change how captions look", "Captions", "", true, set_style, "Font, size, colour, background, position and outline of a caption row.", [
        req("track", "text", "The track id or C1, C2..."), opt("font", "text", "Font name."), opt("fontStyle", "text", "Regular, Medium, SemiBold, Bold..."), opt("size", "number", "Letter height as a share of the picture, for example 0.055."),
        opt("color", "text", "Text colour, #RRGGBB or #RRGGBBAA."), opt("background", "bool", "Put a box behind the words."), opt("backgroundColor", "text", "Box colour."), opt("align", "choice:left|center|right", "Sideways position."),
        opt("anchor", "choice:top|middle|bottom", "Up and down position."), opt("margin", "number", "Distance from the edge as a share of the picture height, 0 to 0.45."), opt("lineSpacing", "number", "Space between lines, 1 is normal."),
        opt("outline", "number", "Outline thickness as a share of the letter height, 0 to 0.2."), opt("outlineColor", "text", "Outline colour."), opt("reset", "bool", "Go back to the starting look first.")]),
    cmd!("captions.add", "Add a caption", "Captions", "", true, add, "Put a new caption on a row. The first caption makes its row.", [
        opt("track", "text", "The track id or C1. Default the first row."), opt("text", "text", "The words."), opt("seconds", "seconds", "Where it starts. Default the playhead."), opt("durationSeconds", "seconds", "How long it stays. Default 3.")]),
    cmd!("captions.split", "Split a caption", "Captions", "", true, split, "Cut a caption in two at the playhead.", [opt("caption", "number", "Which caption."), opt("seconds", "seconds", "Where. Default the playhead.")]),
    cmd!("captions.merge", "Join captions", "Captions", "", true, merge, "Make the chosen captions into one.", [opt("captions", "text", "Which captions (a list). Default the chosen ones.")]),
    cmd!("captions.set-text", "Change what a caption says", "Captions", "", true, set_text, "Rewrite a caption, or say who is speaking.", [opt("caption", "number", "Which caption."), opt("text", "text", "The words."), opt("speaker", "text", "Who speaks. Empty to clear.")]),
    cmd!("captions.set-times", "Change when a caption shows", "Captions", "", true, set_times, "Set the start and end of a caption.", [
        opt("caption", "number", "Which caption."), opt("startSeconds", "seconds", "Start."), opt("startFrame", "number", "Or a frame number."), opt("startTimecode", "text", "Or a timecode."),
        opt("endSeconds", "seconds", "End."), opt("endFrame", "number", "Or a frame number."), opt("endTimecode", "text", "Or a timecode.")]),
    cmd!("captions.trim", "Trim a caption", "Captions", "", true, trim, "Move the start or the end of a caption.", [
        req("caption", "number", "Which caption."), req("edge", "choice:in|out", "Which end."), opt("deltaSeconds", "seconds", "How far. Negative is earlier."), opt("deltaFrames", "number", "Or a number of frames.")]),
    cmd!("captions.move", "Move captions", "Captions", "", true, move_captions, "Slide captions earlier or later. They replace what they land on.", [
        opt("captions", "text", "Which captions (a list). Default the chosen ones."), opt("deltaSeconds", "seconds", "How far."), opt("deltaFrames", "number", "Or a number of frames.")]),
    cmd!("captions.duplicate", "Copy captions", "Captions", "", true, duplicate, "Make a copy of captions, later by a chosen amount (default straight after).", [
        opt("captions", "text", "Which captions (a list). Default the chosen ones."), opt("deltaSeconds", "seconds", "How much later."), opt("deltaFrames", "number", "Or a number of frames.")]),
    cmd!("captions.delete", "Delete captions", "Captions", "", true, delete, "Remove captions, and optionally close the gap on the row.", [opt("captions", "text", "Which captions (a list). Default the chosen ones."), opt("ripple", "bool", "Move later captions earlier.")]),
    cmd!("captions.select", "Choose captions", "Captions", "", false, select, "Choose which captions the next action applies to.", [req("captions", "text", "A list of caption ids."), opt("add", "bool", "Add to the chosen ones.")]),
    cmd!("captions.go-to", "Go to a caption", "Captions", "", false, go_to, "Move the playhead to a caption and choose it.", [req("caption", "number", "Which caption.")]),
    cmd!("captions.next", "Go to the next caption", "Captions", "", false, next, "Move the playhead to the next caption.", []),
    cmd!("captions.previous", "Go to the previous caption", "Captions", "", false, previous, "Move the playhead to the previous caption.", []),
    cmd!("captions.show-all", "Show all captions", "Captions", "", true, show_all, "Show every caption row on the picture.", []),
    cmd!("captions.hide-all", "Hide all captions", "Captions", "", true, hide_all, "Hide every caption row from the picture.", []),
    cmd!("captions.show-active-only", "Show only the current caption in the list", "Captions", "", true, show_active_only, "In the caption list, show just the caption at the playhead.", [opt("track", "text", "Which row. Default all.")]),
    cmd!("captions.import", "Bring in a subtitle file", "Captions", "", true, import, "Read an .srt, .vtt, .ttml or .dfxp file into a new caption row.", [
        req("path", "text", "The file."), opt("name", "text", "Name for the row."), opt("language", "text", "Language code."), opt("text", "text", "Filled in by Lara.")]),
    cmd!("captions.export", "Save captions to a file", "Captions", "", false, export, "Write a caption row as .srt, .vtt, .ttml or .dfxp.", [
        req("path", "text", "Where to save it."), opt("format", "choice:srt|vtt|ttml|dfxp", "File type. Default from the file name."), opt("track", "text", "Which row. Default the first."), opt("dropFrame", "bool", "Not used by these file types.")]),
    cmd!("captions.list", "List captions", "Captions", "", false, list, "Every caption on a row, or on all rows.", [opt("track", "text", "Which row.")]),
];

const FORMATS: &[&str] = &["Subtitle", "CEA-608", "CEA-708", "Teletext"];

fn track_index(seq: &Sequence, spec: &str) -> Result<usize> {
    let spec = spec.trim();
    if let Some(n) = spec.strip_prefix(['C', 'c']).and_then(|x| x.parse::<usize>().ok()) {
        if n >= 1 && n <= seq.captions.len() {
            return Ok(n - 1);
        }
        bail!("There is no caption track {spec}.");
    }
    match spec.parse::<Id>().ok().and_then(|id| seq.captions.iter().position(|t| t.id == id)) {
        Some(i) => Ok(i),
        None => bail!("There is no caption track \"{spec}\". Use C1, C2... or a track id."),
    }
}

fn track_spec(p: &Value) -> Result<String> {
    match p.get("track") {
        Some(Value::String(t)) => Ok(t.clone()),
        Some(v @ Value::Number(_)) => Ok(v.to_string()),
        _ => bail!("This needs which track."),
    }
}

fn track_arg(s: &Session, p: &Value) -> Result<usize> {
    match p.get("track") {
        Some(v) => {
            let spec = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
            track_index(&s.project.seq, &spec)
        }
        None if s.project.seq.captions.is_empty() => bail!("There are no caption tracks yet. Add one first."),
        None => Ok(0),
    }
}

fn open_track(s: &Session, ti: usize) -> Result<()> {
    if s.project.seq.captions[ti].locked {
        bail!("The caption track \"{}\" is locked.", s.project.seq.captions[ti].name);
    }
    Ok(())
}

fn find(seq: &Sequence, cid: Id) -> Option<(usize, usize)> {
    seq.captions.iter().enumerate().find_map(|(ti, t)| t.captions.iter().position(|c| c.id == cid).map(|ci| (ti, ci)))
}

fn list_arg(p: &Value, k: &str) -> Option<Vec<Id>> {
    match p.get(k)? {
        Value::Array(a) => Some(a.iter().filter_map(Value::as_u64).collect()),
        Value::String(t) => serde_json::from_str::<Vec<Id>>(t).ok().or_else(|| t.parse::<Id>().ok().map(|x| vec![x])),
        Value::Number(n) => n.as_u64().map(|x| vec![x]),
        _ => None,
    }
}

fn caption_targets(s: &Session, p: &Value, key: &str) -> Result<Vec<Id>> {
    let list = list_arg(p, key).or_else(|| id(p, "caption").map(|c| vec![c])).unwrap_or_else(|| s.caption_sel.clone());
    if list.is_empty() {
        bail!("Choose a caption first.");
    }
    for c in &list {
        if find(&s.project.seq, *c).is_none() {
            bail!("That caption is no longer there.");
        }
    }
    Ok(list)
}

fn one(s: &Session, p: &Value) -> Result<Id> {
    caption_targets(s, p, "captions").map(|l| l[0])
}

/// A time given as seconds, frame number, timecode or ticks, using `base` as the name stem.
fn when(s: &Session, p: &Value, base: &str) -> Option<Tick> {
    let fps = s.project.seq.fps;
    if let Some(x) = num(p, &format!("{base}Seconds")) {
        return Some(fps.snap(secs(x)));
    }
    if let Some(f) = whole(p, &format!("{base}Frame")) {
        return Some(fps.time_of(f));
    }
    if let Some(t) = text(p, &format!("{base}Timecode")) {
        return timecode(t, fps.as_f64()).map(|x| fps.snap(secs(x)));
    }
    None
}

fn delta(s: &Session, p: &Value) -> Option<Tick> {
    let fps = s.project.seq.fps;
    num(p, "deltaSeconds").map(|x| fps.snap(secs(x))).or_else(|| whole(p, "deltaFrames").map(|f| fps.time_of(f)))
}

/// "00:00:05:12", "00:00:05.5" or "5:12" to seconds.
pub(crate) fn timecode(t: &str, fps: f64) -> Option<f64> {
    let parts: Vec<f64> = t.trim().split([':', ';']).map(|x| x.trim().replace(',', ".").parse::<f64>()).collect::<std::result::Result<_, _>>().ok()?;
    let (last, rest) = parts.split_last()?;
    let mut total = 0.0;
    for p in rest {
        total = total * 60.0 + p;
    }
    // The last part is frames when it is a whole number after at least one colon and the text has no dot.
    let frames = t.contains(':') && !t.contains('.') && !t.contains(',');
    Some(total * if rest.is_empty() { 0.0 } else { 1.0 } + if frames { last / fps } else { *last })
}

/// Make room for a caption at `a..b` on a row: other captions are shortened or removed there.
fn make_room(t: &mut CaptionTrack, a: Tick, b: Tick, keep: &[Id]) {
    let mut out = vec![];
    for c in t.captions.drain(..) {
        if keep.contains(&c.id) || c.end <= a || c.start >= b {
            out.push(c);
        } else if c.start < a {
            let mut left = c.clone();
            left.end = a;
            out.push(left);
        } else if c.end > b {
            let mut right = c.clone();
            right.start = b;
            out.push(right);
        }
    }
    t.captions = out;
}

pub(crate) fn sort(t: &mut CaptionTrack) {
    t.captions.sort_by_key(|c| c.start);
}

fn hex_ok(c: &str) -> bool {
    let t = c.trim_start_matches('#');
    (t.len() == 6 || t.len() == 8) && t.chars().all(|x| x.is_ascii_hexdigit())
}

// ---- rows ----------------------------------------------------------------------------------

pub(crate) fn new_track(s: &mut Session, p: &Value) -> Result<Value> {
    let format = text(p, "format").unwrap_or("Subtitle");
    if !FORMATS.contains(&format) {
        bail!("The format must be one of: {}.", FORMATS.join(", "));
    }
    let n = s.project.seq.captions.len() + 1;
    let tid = s.project.new_id();
    s.project.seq.captions.push(CaptionTrack {
        id: tid,
        name: text(p, "name").map(str::to_string).unwrap_or_else(|| if n == 1 { "Captions".into() } else { format!("Captions {n}") }),
        format: format.to_string(),
        language: text(p, "language").unwrap_or("en").to_string(),
        enabled: true,
        locked: false,
        sync_lock: true,
        show_active_only: false,
        style: CaptionStyle::default(),
        captions: vec![],
    });
    Ok(json!({ "track": tid, "label": format!("C{n}") }))
}

/// A new caption row with the starting look. Returns its id.
pub(crate) fn new_track_for(s: &mut Session, name: &str, format: &str) -> Result<Id> {
    Ok(new_track(s, &json!({ "name": name, "format": format }))?["track"].as_u64().unwrap())
}

fn delete_track(s: &mut Session, p: &Value) -> Result<Value> {
    let ti = track_index(&s.project.seq, &track_spec(p)?)?;
    open_track(s, ti)?;
    let gone: Vec<Id> = s.project.seq.captions[ti].captions.iter().map(|c| c.id).collect();
    s.project.seq.captions.remove(ti);
    s.caption_sel.retain(|c| !gone.contains(c));
    Ok(json!({}))
}

fn set_track(s: &mut Session, p: &Value) -> Result<Value> {
    let ti = track_index(&s.project.seq, &track_spec(p)?)?;
    // A locked track can still be unlocked.
    if flag(p, "locked") != Some(false) {
        open_track(s, ti)?;
    }
    if let Some(f) = text(p, "format") {
        if !FORMATS.contains(&f) {
            bail!("The format must be one of: {}.", FORMATS.join(", "));
        }
    }
    let t = &mut s.project.seq.captions[ti];
    if let Some(v) = text(p, "name") { t.name = v.to_string(); }
    if let Some(v) = text(p, "format") { t.format = v.to_string(); }
    if let Some(v) = text(p, "language") { t.language = v.to_string(); }
    if let Some(v) = flag(p, "enabled") { t.enabled = v; }
    if let Some(v) = flag(p, "locked") { t.locked = v; }
    if let Some(v) = flag(p, "syncLock") { t.sync_lock = v; }
    Ok(json!({}))
}

fn set_style(s: &mut Session, p: &Value) -> Result<Value> {
    let ti = track_index(&s.project.seq, &track_spec(p)?)?;
    open_track(s, ti)?;
    for k in ["color", "backgroundColor", "outlineColor"] {
        if let Some(c) = text(p, k) {
            if !hex_ok(c) {
                bail!("\"{c}\" is not a colour. Write it like #FFFFFF or #000000B3.");
            }
        }
    }
    if let Some(a) = text(p, "align") {
        if !["left", "center", "right"].contains(&a) { bail!("align must be left, center or right."); }
    }
    if let Some(a) = text(p, "anchor") {
        if !["top", "middle", "bottom"].contains(&a) { bail!("anchor must be top, middle or bottom."); }
    }
    let st = &mut s.project.seq.captions[ti].style;
    if flag(p, "reset") == Some(true) {
        *st = CaptionStyle::default();
    }
    if let Some(v) = text(p, "font") { st.font = v.to_string(); }
    if let Some(v) = text(p, "fontStyle") { st.font_style = v.to_string(); }
    if let Some(v) = num(p, "size") { st.size = v.clamp(0.01, 0.3); }
    if let Some(v) = text(p, "color") { st.color = v.to_string(); }
    if let Some(v) = flag(p, "background") { st.background = v; }
    if let Some(v) = text(p, "backgroundColor") { st.background_color = v.to_string(); }
    if let Some(v) = text(p, "align") { st.align = v.to_string(); }
    if let Some(v) = text(p, "anchor") { st.anchor = v.to_string(); }
    if let Some(v) = num(p, "margin") { st.margin = v.clamp(0.0, 0.45); }
    if let Some(v) = num(p, "lineSpacing") { st.line_spacing = v.clamp(0.5, 3.0); }
    if let Some(v) = num(p, "outline") { st.outline = v.clamp(0.0, 0.2); }
    if let Some(v) = text(p, "outlineColor") { st.outline_color = v.to_string(); }
    Ok(json!({}))
}

// ---- captions ------------------------------------------------------------------------------

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    if s.project.seq.captions.is_empty() && text(p, "track").map_or(true, |t| t.eq_ignore_ascii_case("C1")) {
        new_track_for(s, "Captions", "Subtitle")?;
    }
    let ti = track_arg(s, p)?;
    open_track(s, ti)?;
    let fps = s.project.seq.fps;
    let a = time(s, p, "seconds").unwrap_or(s.playhead).max(0);
    let dur = fps.snap(secs(num(p, "durationSeconds").unwrap_or(3.0))).max(fps.frame());
    let cid = s.project.new_id();
    let t = &mut s.project.seq.captions[ti];
    make_room(t, a, a + dur, &[]);
    t.captions.push(Caption { id: cid, start: a, end: a + dur, text: text(p, "text").unwrap_or("").to_string(), speaker: None });
    sort(t);
    s.caption_sel = vec![cid];
    Ok(json!({ "caption": cid }))
}

fn split(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = one(s, p)?;
    let at = time(s, p, "seconds").unwrap_or(s.playhead);
    let (ti, ci) = find(&s.project.seq, cid).unwrap();
    open_track(s, ti)?;
    let c = s.project.seq.captions[ti].captions[ci].clone();
    if !(c.start < at && at < c.end) {
        bail!("Put the playhead inside the caption to split it.");
    }
    // Words are divided in proportion to the time.
    let words: Vec<&str> = c.text.split_whitespace().collect();
    let cut = ((words.len() as f64) * (at - c.start) as f64 / (c.end - c.start) as f64).round() as usize;
    let (first, second) = (words[..cut.min(words.len())].join(" "), words[cut.min(words.len())..].join(" "));
    let nid = s.project.new_id();
    let t = &mut s.project.seq.captions[ti];
    t.captions[ci].end = at;
    t.captions[ci].text = first;
    t.captions.insert(ci + 1, Caption { id: nid, start: at, end: c.end, text: second, speaker: c.speaker });
    s.caption_sel = vec![nid];
    Ok(json!({ "caption": nid }))
}

fn merge(s: &mut Session, p: &Value) -> Result<Value> {
    let list = caption_targets(s, p, "captions")?;
    if list.len() < 2 {
        bail!("Choose two or more captions to join.");
    }
    let (ti, _) = find(&s.project.seq, list[0]).unwrap();
    open_track(s, ti)?;
    if list.iter().any(|c| find(&s.project.seq, *c).map(|x| x.0) != Some(ti)) {
        bail!("Captions can only be joined on one row.");
    }
    let t = &mut s.project.seq.captions[ti];
    let mut chosen: Vec<Caption> = t.captions.iter().filter(|c| list.contains(&c.id)).cloned().collect();
    chosen.sort_by_key(|c| c.start);
    let (first, last) = (chosen[0].clone(), chosen[chosen.len() - 1].end);
    let joined = chosen.iter().map(|c| c.text.trim()).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
    t.captions.retain(|c| !list.contains(&c.id) || c.id == first.id);
    let c = t.captions.iter_mut().find(|c| c.id == first.id).unwrap();
    c.end = last;
    c.text = joined;
    make_room(t, first.start, last, &[first.id]);
    s.caption_sel = vec![first.id];
    Ok(json!({ "caption": first.id }))
}

fn set_text(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = one(s, p)?;
    let (ti, ci) = find(&s.project.seq, cid).unwrap();
    open_track(s, ti)?;
    let c = &mut s.project.seq.captions[ti].captions[ci];
    if let Some(t) = text(p, "text") {
        c.text = t.to_string();
    }
    if p.get("speaker").is_some() {
        c.speaker = text(p, "speaker").map(str::to_string).filter(|x| !x.is_empty());
    }
    Ok(json!({}))
}

fn set_times(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = one(s, p)?;
    let (ti, ci) = find(&s.project.seq, cid).unwrap();
    open_track(s, ti)?;
    let c = s.project.seq.captions[ti].captions[ci].clone();
    let (a, b) = (when(s, p, "start").unwrap_or(c.start).max(0), when(s, p, "end").unwrap_or(c.end));
    if b <= a {
        bail!("The end of a caption has to come after its start.");
    }
    let t = &mut s.project.seq.captions[ti];
    make_room(t, a, b, &[cid]);
    let x = t.captions.iter_mut().find(|x| x.id == cid).unwrap();
    (x.start, x.end) = (a, b);
    sort(t);
    Ok(json!({}))
}

fn trim(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = need(id(p, "caption"), "which caption")?;
    let Some((ti, ci)) = find(&s.project.seq, cid) else { bail!("That caption is no longer there.") };
    open_track(s, ti)?;
    let d = delta(s, p).ok_or_else(|| EditError("Say how far, in seconds or frames.".into()))?;
    let c = s.project.seq.captions[ti].captions[ci].clone();
    let (a, b) = match text(p, "edge") {
        Some("in") => (c.start + d, c.end),
        Some("out") => (c.start, c.end + d),
        _ => bail!("Say which end: in or out."),
    };
    let frame = s.project.seq.fps.frame();
    let (a, b) = (a.max(0), if b - a < frame { a + frame } else { b });
    let t = &mut s.project.seq.captions[ti];
    make_room(t, a, b, &[cid]);
    let x = t.captions.iter_mut().find(|x| x.id == cid).unwrap();
    (x.start, x.end) = (a, b);
    sort(t);
    Ok(json!({}))
}

fn move_captions(s: &mut Session, p: &Value) -> Result<Value> {
    let list = caption_targets(s, p, "captions")?;
    let d = delta(s, p).ok_or_else(|| EditError("Say how far, in seconds or frames.".into()))?;
    let first = list.iter().filter_map(|c| find(&s.project.seq, *c)).map(|(ti, ci)| s.project.seq.captions[ti].captions[ci].start).min().unwrap();
    let d = d.max(-first);
    for ti in 0..s.project.seq.captions.len() {
        let mine: Vec<Id> = s.project.seq.captions[ti].captions.iter().filter(|c| list.contains(&c.id)).map(|c| c.id).collect();
        if mine.is_empty() {
            continue;
        }
        open_track(s, ti)?;
        let t = &mut s.project.seq.captions[ti];
        for c in t.captions.iter_mut().filter(|c| mine.contains(&c.id)) {
            c.start += d;
            c.end += d;
        }
        let ranges: Vec<(Tick, Tick)> = t.captions.iter().filter(|c| mine.contains(&c.id)).map(|c| (c.start, c.end)).collect();
        for (a, b) in ranges {
            make_room(t, a, b, &mine);
        }
        sort(t);
    }
    Ok(json!({ "by": to_secs(d) }))
}

fn duplicate(s: &mut Session, p: &Value) -> Result<Value> {
    let list = caption_targets(s, p, "captions")?;
    let mut copies = vec![];
    for ti in 0..s.project.seq.captions.len() {
        let mine: Vec<Caption> = s.project.seq.captions[ti].captions.iter().filter(|c| list.contains(&c.id)).cloned().collect();
        if mine.is_empty() {
            continue;
        }
        open_track(s, ti)?;
        let span = mine.iter().map(|c| c.end).max().unwrap() - mine.iter().map(|c| c.start).min().unwrap();
        let d = delta(s, p).unwrap_or(span);
        let mut made = vec![];
        for mut c in mine {
            c.id = s.project.new_id();
            c.start += d;
            c.end += d;
            made.push(c);
        }
        let t = &mut s.project.seq.captions[ti];
        for c in &made {
            make_room(t, c.start, c.end, &made.iter().map(|x| x.id).collect::<Vec<_>>());
        }
        copies.extend(made.iter().map(|c| c.id));
        t.captions.extend(made);
        sort(t);
    }
    s.caption_sel = copies.clone();
    Ok(json!({ "captions": copies }))
}

fn delete(s: &mut Session, p: &Value) -> Result<Value> {
    let list = caption_targets(s, p, "captions")?;
    let ripple = flag(p, "ripple").unwrap_or(false);
    for ti in 0..s.project.seq.captions.len() {
        let mine: Vec<Caption> = s.project.seq.captions[ti].captions.iter().filter(|c| list.contains(&c.id)).cloned().collect();
        if mine.is_empty() {
            continue;
        }
        open_track(s, ti)?;
        let t = &mut s.project.seq.captions[ti];
        t.captions.retain(|c| !list.contains(&c.id));
        if ripple {
            let mut gone: Vec<(Tick, Tick)> = mine.iter().map(|c| (c.start, c.end)).collect();
            gone.sort_unstable();
            for (a, b) in gone.into_iter().rev() {
                for c in t.captions.iter_mut().filter(|c| c.start >= b) {
                    c.start -= b - a;
                    c.end -= b - a;
                }
            }
        }
    }
    s.caption_sel.retain(|c| !list.contains(c));
    Ok(json!({ "removed": list.len() }))
}

fn select(s: &mut Session, p: &Value) -> Result<Value> {
    let list: Vec<Id> = list_arg(p, "captions").unwrap_or_default().into_iter().filter(|c| find(&s.project.seq, *c).is_some()).collect();
    if flag(p, "add") == Some(true) {
        for c in list {
            if !s.caption_sel.contains(&c) {
                s.caption_sel.push(c);
            }
        }
    } else {
        s.caption_sel = list;
    }
    Ok(json!({ "selected": s.caption_sel }))
}

fn go_to(s: &mut Session, p: &Value) -> Result<Value> {
    let cid = need(id(p, "caption"), "which caption")?;
    let Some((ti, ci)) = find(&s.project.seq, cid) else { bail!("That caption is no longer there.") };
    let at = s.project.seq.captions[ti].captions[ci].start;
    s.caption_sel = vec![cid];
    s.playhead = at;
    Ok(json!({ "playhead": to_secs(at) }))
}

fn step(s: &mut Session, forward: bool) -> Result<Value> {
    let at = s.playhead;
    let mut all: Vec<(Tick, Id)> = s.project.seq.captions.iter().flat_map(|t| t.captions.iter().map(|c| (c.start, c.id))).collect();
    all.sort_unstable();
    let pick = if forward { all.iter().find(|(t, _)| *t > at) } else { all.iter().rev().find(|(t, _)| *t < at) };
    let Some((t, c)) = pick.copied() else { bail!("There is no {} caption.", if forward { "next" } else { "previous" }) };
    s.caption_sel = vec![c];
    s.playhead = t;
    Ok(json!({ "caption": c, "playhead": to_secs(t) }))
}

fn next(s: &mut Session, _: &Value) -> Result<Value> {
    step(s, true)
}
fn previous(s: &mut Session, _: &Value) -> Result<Value> {
    step(s, false)
}

fn show_all(s: &mut Session, _: &Value) -> Result<Value> {
    s.project.seq.captions.iter_mut().for_each(|t| t.enabled = true);
    Ok(json!({}))
}
fn hide_all(s: &mut Session, _: &Value) -> Result<Value> {
    s.project.seq.captions.iter_mut().for_each(|t| t.enabled = false);
    Ok(json!({}))
}

fn show_active_only(s: &mut Session, p: &Value) -> Result<Value> {
    match p.get("track") {
        Some(v) => {
            let spec = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
            let ti = track_index(&s.project.seq, &spec)?;
            let t = &mut s.project.seq.captions[ti];
            t.show_active_only = !t.show_active_only;
        }
        None => {
            let on = !s.project.seq.captions.iter().all(|t| t.show_active_only);
            s.project.seq.captions.iter_mut().for_each(|t| t.show_active_only = on);
        }
    }
    Ok(json!({}))
}

// ---- files ---------------------------------------------------------------------------------

fn clock(t: Tick, comma: bool) -> String {
    let ms = (to_secs(t) * 1000.0).round() as i64;
    format!("{:02}:{:02}:{:02}{}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, if comma { "," } else { "." }, ms % 1000)
}

pub fn to_srt(t: &CaptionTrack) -> String {
    let mut out = String::new();
    for (i, c) in t.captions.iter().enumerate() {
        out += &format!("{}\n{} --> {}\n{}\n\n", i + 1, clock(c.start, true), clock(c.end, true), line_with_speaker(c, false));
    }
    out
}

fn line_with_speaker(c: &Caption, _vtt: bool) -> String {
    match &c.speaker {
        Some(s) => format!("{s}: {}", c.text),
        None => c.text.clone(),
    }
}

pub fn to_vtt(t: &CaptionTrack) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for c in &t.captions {
        out += &format!("{} --> {}\n{}\n\n", clock(c.start, false), clock(c.end, false), line_with_speaker(c, true));
    }
    out
}

fn escape(x: &str) -> String {
    x.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn to_ttml(t: &CaptionTrack) -> String {
    let mut out = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<tt xmlns=\"http://www.w3.org/ns/ttml\" xml:lang=\"{}\">\n  <body>\n    <div>\n", escape(&t.language));
    for c in &t.captions {
        let body = line_with_speaker(c, false).lines().map(escape).collect::<Vec<_>>().join("<br/>");
        out += &format!("      <p begin=\"{}\" end=\"{}\">{}</p>\n", clock(c.start, false), clock(c.end, false), body);
    }
    out + "    </div>\n  </body>\n</tt>\n"
}

fn parse_clock(x: &str) -> Option<f64> {
    let x = x.trim().replace(',', ".");
    if let Some(sec) = x.strip_suffix('s') {
        return sec.trim().parse().ok();
    }
    let parts: Vec<f64> = x.split(':').map(|p| p.parse::<f64>()).collect::<std::result::Result<_, _>>().ok()?;
    Some(parts.iter().fold(0.0, |acc, p| acc * 60.0 + p))
}

fn unescape(x: &str) -> String {
    x.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn strip_tags(x: &str) -> String {
    let mut out = String::new();
    let mut tag = String::new();
    let mut inside = false;
    for ch in x.chars() {
        match ch {
            '<' => { inside = true; tag.clear(); }
            '>' if inside => {
                inside = false;
                if tag.starts_with("br") { out.push('\n'); }
            }
            _ if inside => tag.push(ch),
            _ => out.push(ch),
        }
    }
    unescape(&out)
}

/// Read .srt and .vtt text: blocks of an optional number, a time line, then words.
pub fn parse_cues(text: &str) -> Vec<(f64, f64, String)> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut out = vec![];
    for block in text.split("\n\n") {
        let lines: Vec<&str> = block.lines().map(str::trim_end).collect();
        let Some(i) = lines.iter().position(|l| l.contains("-->")) else { continue };
        let (a, rest) = lines[i].split_once("-->").unwrap();
        let b = rest.trim().split_whitespace().next().unwrap_or("");
        let (Some(a), Some(b)) = (parse_clock(a), parse_clock(b)) else { continue };
        let body = strip_tags(&lines[i + 1..].join("\n")).trim().to_string();
        if b > a {
            out.push((a, b, body));
        }
    }
    out
}

/// Read TTML or DFXP: every <p begin=".." end="..">words</p>.
pub fn parse_ttml(text: &str) -> Vec<(f64, f64, String)> {
    let mut out = vec![];
    let mut rest = text;
    while let Some(i) = rest.find("<p ") {
        rest = &rest[i + 3..];
        let Some(head_end) = rest.find('>') else { break };
        let head = &rest[..head_end];
        let attr = |name: &str| -> Option<String> {
            let k = head.find(&format!("{name}=\""))? + name.len() + 2;
            head[k..].split('"').next().map(str::to_string)
        };
        let Some(close) = rest.find("</p>") else { break };
        let inner = &rest[head_end + 1..close];
        if let (Some(a), Some(b)) = (attr("begin").and_then(|x| parse_clock(&x)), attr("end").and_then(|x| parse_clock(&x))) {
            let body = strip_tags(inner).trim().to_string();
            if b > a {
                out.push((a, b, body));
            }
        }
        rest = &rest[close + 4..];
    }
    out
}

fn import(s: &mut Session, p: &Value) -> Result<Value> {
    let path = need(text(p, "path"), "the file")?;
    let Some(body) = text(p, "text") else { bail!("Lara has to read that file first. Use this from the app or the command-line tool.") };
    let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
    let cues = match ext.as_str() {
        "srt" | "vtt" => parse_cues(body),
        "ttml" | "dfxp" | "xml" => parse_ttml(body),
        "scc" | "mcc" | "stl" => bail!("Lara cannot read .{ext} caption files yet. It reads .srt, .vtt, .ttml and .dfxp."),
        _ => {
            let c = parse_cues(body);
            if c.is_empty() { parse_ttml(body) } else { c }
        }
    };
    if cues.is_empty() {
        bail!("There are no captions in this file, or Lara cannot read its format.");
    }
    let fps = s.project.seq.fps;
    let name = text(p, "name").map(str::to_string).unwrap_or_else(|| path.rsplit(['/', '\\']).next().unwrap_or("Captions").rsplit_once('.').map_or("Captions", |x| x.0).to_string());
    let made = new_track(s, &json!({ "name": name, "language": text(p, "language").unwrap_or("en") }))?;
    let ti = s.project.seq.captions.len() - 1;
    for (a, b, t) in &cues {
        let cid = s.project.new_id();
        let (a, b) = (fps.snap(secs(*a)), fps.snap(secs(*b)).max(fps.snap(secs(*a)) + fps.frame()));
        s.project.seq.captions[ti].captions.push(Caption { id: cid, start: a, end: b, text: t.clone(), speaker: None });
    }
    sort(&mut s.project.seq.captions[ti]);
    Ok(json!({ "track": made["track"], "count": cues.len() }))
}

fn export(s: &mut Session, p: &Value) -> Result<Value> {
    let path = need(text(p, "path"), "where to save it")?;
    let ti = track_arg(s, p)?;
    let fmt = text(p, "format").map(str::to_lowercase).unwrap_or_else(|| path.rsplit('.').next().unwrap_or("srt").to_lowercase());
    let t = &s.project.seq.captions[ti];
    let body = match fmt.as_str() {
        "srt" => to_srt(t),
        "vtt" => to_vtt(t),
        "ttml" | "dfxp" => to_ttml(t),
        "scc" | "mcc" | "stl" => bail!("Lara cannot write .{fmt} caption files yet. It writes .srt, .vtt, .ttml and .dfxp."),
        other => bail!("\"{other}\" is not a caption file type Lara knows."),
    };
    if t.captions.is_empty() {
        bail!("This caption track is empty.");
    }
    Ok(json!({ "path": path, "text": body, "count": t.captions.len() }))
}

fn track_json(i: usize, t: &CaptionTrack) -> Value {
    json!({
        "label": format!("C{}", i + 1), "id": t.id, "name": t.name, "format": t.format, "language": t.language, "enabled": t.enabled, "locked": t.locked,
        "captions": t.captions.iter().map(|c| json!({"id": c.id, "start": to_secs(c.start), "end": to_secs(c.end), "text": c.text, "speaker": c.speaker})).collect::<Vec<_>>(),
    })
}

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    let seq = &s.project.seq;
    match p.get("track") {
        Some(v) => {
            let spec = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
            let i = track_index(seq, &spec)?;
            Ok(json!({ "tracks": [track_json(i, &seq.captions[i])] }))
        }
        None => Ok(json!({ "tracks": seq.captions.iter().enumerate().map(|(i, t)| track_json(i, t)).collect::<Vec<_>>() })),
    }
}
