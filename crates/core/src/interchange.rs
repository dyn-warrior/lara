//! Writing the timeline in the formats other editing programs read: EDL (CMX 3600), ALE, OpenTimelineIO,
//! Final Cut Pro 7 XML and Final Cut Pro X XML. Each writer says what it could not carry.

use crate::model::*;
use crate::time::{Fps, Tick};
use serde_json::{json, Value};

pub struct Out {
    pub text: String,
    pub warnings: Vec<String>,
}

/// One clip of the timeline as the writers see it.
#[derive(Clone)]
struct Ev {
    kind: TrackKind,
    /// V1 is the lowest picture track; A1 is the first sound track.
    track: usize,
    clip: Clip,
    media: Option<Media>,
    rin: i64,
    rout: i64,
    /// Where it starts and ends in its file, in frames of the sequence's rate, counted from the file's start.
    sin: i64,
    sout: i64,
}

// ---- reading the project -----------------------------------------------------------------------

/// The project with multicam clips replaced by the pieces they show, and their sound on tracks of its own.
fn expanded(p: &Project) -> Project {
    let mut q = crate::multicam::with_sound(p).unwrap_or_else(|| p.clone());
    for tr in &mut q.seq.tracks {
        if tr.kind != TrackKind::Video || !tr.clips.iter().any(|c| c.multicam.is_some()) {
            continue;
        }
        let mut out = vec![];
        for c in tr.clips.drain(..) {
            if c.multicam.is_some() {
                for mut piece in crate::multicam::video_pieces(&c, p) {
                    piece.name = c.name.clone();
                    out.push(piece);
                }
            } else {
                out.push(c);
            }
        }
        tr.clips = out;
    }
    q
}

fn frames(fps: Fps, t: Tick) -> i64 {
    fps.frame_of(t + fps.frame() / 2)
}

fn events(p: &Project) -> (Vec<Ev>, Vec<String>) {
    let q = expanded(p);
    let fps = q.seq.fps;
    let mut warnings: Vec<String> = vec![];
    let video: Vec<usize> = (0..q.seq.tracks.len()).filter(|i| q.seq.tracks[*i].kind == TrackKind::Video).collect();
    let audio: Vec<usize> = (0..q.seq.tracks.len()).filter(|i| q.seq.tracks[*i].kind == TrackKind::Audio).collect();
    let (mut titles, mut effects, mut grades, mut masks, mut keys, mut disabled) = (0, 0, 0, 0, 0, 0);
    let mut out = vec![];
    for (ti, tr) in q.seq.tracks.iter().enumerate() {
        let (kind, number) = if tr.kind == TrackKind::Video { (TrackKind::Video, video.len() - video.iter().position(|x| *x == ti).unwrap()) } else { (TrackKind::Audio, audio.iter().position(|x| *x == ti).unwrap() + 1) };
        for c in &tr.clips {
            if !c.enabled {
                disabled += 1;
            }
            if c.text.is_some() || c.graphic.is_some() {
                titles += 1;
            }
            effects += c.effects.iter().filter(|e| e.enabled).count();
            grades += c.grade.as_ref().map_or(0, |g| (!g.is_plain()) as usize);
            masks += c.masks.len();
            keys += c.keys.values().filter(|k| !k.is_empty()).count();
            let media = c.media.and_then(|m| q.media(m)).cloned();
            let (rin, rout) = (frames(fps, c.start), frames(fps, c.end()));
            let sin = frames(fps, c.src_in);
            let sout = sin + ((rout - rin) as f64 * c.speed).round() as i64;
            out.push(Ev { kind, track: number, clip: c.clone(), media, rin, rout, sin, sout });
        }
    }
    let note = |n: usize, what: &str, warnings: &mut Vec<String>| {
        if n > 0 {
            warnings.push(format!("{n} {what}"));
        }
    };
    note(titles, "title or graphic clip(s) have no file behind them and are left out or written as empty placeholders", &mut warnings);
    note(effects, "effect(s) are not carried; the other program will show the clips without them", &mut warnings);
    note(grades, "colour grade(s) are not carried", &mut warnings);
    note(masks, "mask(s) are not carried", &mut warnings);
    note(keys, "animated picture or sound setting(s) are not carried", &mut warnings);
    note(disabled, "switched-off clip(s) are marked as off where the format allows, and left out otherwise", &mut warnings);
    out.sort_by_key(|e| (e.rin, e.kind == TrackKind::Audio, e.track));
    (out, warnings)
}

// ---- timecode and names ---------------------------------------------------------------------------

fn is_drop(fps: Fps) -> bool {
    fps.den == 1001 && (fps.num == 30000 || fps.num == 60000)
}

/// Whole frames per second the timecode counts in.
fn base(fps: Fps) -> i64 {
    (fps.as_f64().round() as i64).max(1)
}

/// Frames counted from a timecode like 01:02:03:04 (drop frame when the rate calls for it).
pub(crate) fn parse_tc(t: &str, fps: Fps) -> Option<i64> {
    let parts: Vec<i64> = t.trim().split(|c| c == ':' || c == ';' || c == '.').map(|x| x.trim().parse::<i64>().ok()).collect::<Option<Vec<_>>>()?;
    let (hh, mm, ss, ff) = match parts.as_slice() {
        [h, m, s, f] => (*h, *m, *s, *f),
        [m, s, f] => (0, *m, *s, *f),
        [s, f] => (0, 0, *s, *f),
        _ => return None,
    };
    let b = base(fps);
    if hh < 0 || mm < 0 || ss < 0 || ff < 0 || ff >= b || ss >= 60 || mm >= 60 {
        return None;
    }
    let mut n = ((hh * 60 + mm) * 60 + ss) * b + ff;
    if is_drop(fps) {
        let drop = b / 15;
        let minutes = hh * 60 + mm;
        n -= drop * (minutes - minutes / 10);
    }
    Some(n)
}

pub(crate) fn tc(n: i64, fps: Fps) -> String {
    let b = base(fps);
    let mut n = n.max(0);
    if is_drop(fps) {
        // Drop frame: two frame numbers (four at 60) are skipped each minute except every tenth.
        let drop = b / 15;
        let per_min = b * 60 - drop;
        let per_10 = per_min * 10 + drop;
        let (d, m) = (n / per_10, n % per_10);
        n += drop * 9 * d + if m > drop { drop * ((m - drop) / per_min) } else { 0 };
    }
    let (ff, ss, mm, hh) = (n % b, (n / b) % 60, (n / (b * 60)) % 60, n / (b * 3600));
    format!("{hh:02}:{mm:02}:{ss:02}{}{ff:02}", if is_drop(fps) { ';' } else { ':' })
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn file_url(path: &str) -> String {
    let p = path.replace('\\', "/");
    let enc: String = p.chars().map(|c| match c { ' ' => "%20".to_string(), '#' => "%23".to_string(), '%' => "%25".to_string(), c => c.to_string() }).collect();
    if enc.starts_with('/') { format!("file://{enc}") } else { format!("file:///{enc}") }
}

fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

fn start_frames(m: &Media, fps: Fps) -> i64 {
    m.start.map_or(0, |s| (s * fps.as_f64()).round() as i64)
}

fn transition_frames(fps: Fps, c: &Clip) -> Option<i64> {
    c.transition.as_ref().map(|t| frames(fps, t.dur).max(1))
}

// ---- EDL ------------------------------------------------------------------------------------------

pub fn edl(p: &Project) -> Out {
    let fps = p.seq.fps;
    let (evs, mut warnings) = events(p);
    // One hour on the clock: 3600 s of frames, or one frame number fewer per skipped number in drop frame.
    let origin = if is_drop(fps) { (base(fps) * 600 - base(fps) / 15 * 9) * 6 } else { 3600 * base(fps) };
    let mut text = format!("TITLE: {}\nFCM: {}\n\n", p.name, if is_drop(fps) { "DROP FRAME" } else { "NON-DROP FRAME" });
    let mut n = 0;
    let mut layered = false;
    if evs.iter().filter(|e| e.kind == TrackKind::Video).map(|e| e.track).collect::<std::collections::BTreeSet<_>>().len() > 1 {
        layered = true;
    }
    let line = |text: &mut String, num: usize, ch: &str, kind: &str, dur: Option<i64>, sin: i64, sout: i64, rin: i64, rout: i64| {
        let kind_col = match dur { Some(d) => format!("{kind}    {d:03}"), None => format!("{kind}       ") };
        text.push_str(&format!("{num:03}  AX       {ch:<5} {kind_col} {} {} {} {}\n", tc(sin, fps), tc(sout, fps), tc(origin + rin, fps), tc(origin + rout, fps)));
    };
    let mut dissolves_lost = 0;
    let mut no_handles = false;
    // Clips already written as the second half of a dissolve.
    let mut taken: Vec<Id> = vec![];
    for (i, e) in evs.iter().enumerate() {
        let Some(m) = &e.media else { continue };
        if !e.clip.enabled || taken.contains(&e.clip.id) {
            continue;
        }
        n += 1;
        let ch = if e.kind == TrackKind::Video { "V" } else { "AA" };
        let src0 = start_frames(m, fps);
        let (mut rout, mut sout) = (e.rout, e.sout);
        // A dissolve into the next clip on this track starts half a transition early.
        let next = evs.iter().skip(i + 1).find(|x| x.kind == e.kind && x.track == e.track && x.rin >= e.rout);
        let mut into: Option<(&Ev, i64)> = None;
        if e.kind == TrackKind::Video {
            if let Some(nx) = next {
                if nx.rin == e.rout && nx.media.is_some() && nx.clip.enabled {
                    if let Some(t) = transition_frames(fps, &nx.clip) {
                        // Centred on the cut when both clips have the footage; otherwise it starts at the cut.
                        let wanted = t / 2;
                        let room = (nx.sin as f64 / nx.clip.speed.max(1e-6)).floor() as i64;
                        let half = if room >= wanted { wanted } else { no_handles = true; 0 };
                        rout -= half;
                        sout -= (half as f64 * e.clip.speed).round() as i64;
                        taken.push(nx.clip.id);
                        into = Some((nx, half * 1000 + t));
                    }
                }
            }
        }
        line(&mut text, n, ch, "C", None, src0 + e.sin, src0 + sout, e.rin, rout);
        if e.clip.speed != 1.0 {
            text.push_str(&format!("M2   AX       {:05.1}                {}\n", fps.as_f64() * e.clip.speed, tc(src0 + e.sin, fps)));
        }
        text.push_str(&format!("* FROM CLIP NAME: {}\n", file_name(&m.path)));
        if e.clip.name != file_name(&m.path) {
            text.push_str(&format!("* COMMENT: {}\n", e.clip.name));
        }
        if layered && e.kind == TrackKind::Video {
            text.push_str(&format!("* TRACK: V{}\n", e.track));
        }
        if let Some((nx, packed)) = into {
            let m2 = nx.media.as_ref().unwrap();
            let (half, t) = (packed / 1000, packed % 1000);
            let s_in = nx.sin - (half as f64 * nx.clip.speed).round() as i64;
            n += 1;
            let src_a = src0 + sout;
            line(&mut text, n, "V", "C", None, src_a, src_a, nx.rin - half, nx.rin - half);
            let b0 = start_frames(m2, fps);
            line(&mut text, n, "V", "D", Some(t), b0 + s_in, b0 + nx.sout, nx.rin - half, nx.rout);
            text.push_str(&format!("* FROM CLIP NAME: {}\n", file_name(&m2.path)));
        } else if e.kind == TrackKind::Video && e.clip.transition.is_some() && !evs.iter().any(|x| x.kind == e.kind && x.track == e.track && x.rout == e.rin) {
            dissolves_lost += 1;
        }
        text.push('\n');
    }
    for e in &evs {
        if e.kind == TrackKind::Video && e.clip.transition.as_ref().map_or(false, |t| !t.kind.contains("dissolve")) {
            warnings.push(format!("The \"{}\" transition into \"{}\" is written as a dissolve.", e.clip.transition.as_ref().unwrap().kind, e.clip.name));
            break;
        }
    }
    if no_handles {
        warnings.push("A dissolve whose clips have no extra footage starts at the cut instead of being centred on it.".into());
    }
    if dissolves_lost > 0 {
        warnings.push(format!("{dissolves_lost} fade(s) from nothing are written as cuts."));
    }
    if evs.iter().any(|e| e.kind == TrackKind::Audio && e.clip.transition.is_some()) {
        warnings.push("Sound crossfades are written as cuts.".into());
    }
    if layered {
        warnings.push("An EDL cannot layer pictures; every picture track is listed, marked with its track in a comment.".into());
    }
    for m in &p.seq.markers {
        text.push_str(&format!("* LOC: {} {:<7} {}\n", tc(origin + frames(fps, m.at), fps), m.color.to_uppercase(), m.name));
    }
    Out { text, warnings }
}

// ---- ALE ------------------------------------------------------------------------------------------

pub fn ale(p: &Project, items: &[Id]) -> Out {
    let fps = p.seq.fps;
    let list: Vec<&Media> = p.media.iter().filter(|m| (items.is_empty() || items.contains(&m.id)) && m.kind != MediaKind::Image).collect();
    let mut text = String::new();
    text.push_str("Heading\nFIELD_DELIM\tTABS\n");
    text.push_str(&format!("VIDEO_FORMAT\t{}\nAUDIO_FORMAT\t48khz\nFPS\t{}\n\nColumn\nName\tTracks\tStart\tEnd\tTape\tSource File\n\nData\n", if p.seq.height >= 1080 { "1080".to_string() } else { p.seq.height.to_string() }, if fps.den == 1001 { format!("{:.3}", fps.as_f64()) } else { base(fps).to_string() }));
    for m in list {
        let tracks = match (m.has_video, m.has_audio) { (true, true) => "VA1A2", (true, false) => "V", _ => "A1A2" };
        let start = start_frames(m, fps);
        let len = frames(fps, m.duration);
        let tape: String = file_name(&m.path).rsplit_once('.').map_or(file_name(&m.path), |(a, _)| a.to_string()).chars().filter(|c| c.is_alphanumeric() || *c == '_').take(24).collect();
        text.push_str(&format!("{}\t{}\t{}\t{}\t{}\t{}\n", m.name, tracks, tc(start, fps), tc(start + len, fps), tape, file_name(&m.path)));
    }
    let mut warnings = vec![];
    if p.media.iter().any(|m| m.kind == MediaKind::Image) {
        warnings.push("Pictures are not listed; a log of footage lists video and sound files.".into());
    }
    Out { text, warnings }
}

// ---- OpenTimelineIO -------------------------------------------------------------------------------

fn rt(v: i64, rate: f64) -> Value {
    json!({ "OTIO_SCHEMA": "RationalTime.1", "rate": rate, "value": v as f64 })
}

fn range(start: i64, dur: i64, rate: f64) -> Value {
    json!({ "OTIO_SCHEMA": "TimeRange.1", "start_time": rt(start, rate), "duration": rt(dur, rate) })
}

fn marker_color(c: &str) -> &'static str {
    match c.to_lowercase().as_str() {
        "red" | "rose" | "cerise" => "RED",
        "pink" => "PINK",
        "orange" | "mango" | "tan" => "ORANGE",
        "yellow" | "iris" => "YELLOW",
        "green" | "forest" | "lime" => "GREEN",
        "cyan" | "caribbean" => "CYAN",
        "blue" | "lavender" => "BLUE",
        "purple" | "violet" => "PURPLE",
        "magenta" => "MAGENTA",
        "black" => "BLACK",
        "white" => "WHITE",
        _ => "RED",
    }
}

pub fn otio(p: &Project) -> Out {
    let fps = p.seq.fps;
    let rate = fps.as_f64();
    let (evs, warnings) = events(p);
    let mut tracks = vec![];
    let q = expanded(p);
    let video: Vec<usize> = (0..q.seq.tracks.len()).filter(|i| q.seq.tracks[*i].kind == TrackKind::Video).collect();
    let audio: Vec<usize> = (0..q.seq.tracks.len()).filter(|i| q.seq.tracks[*i].kind == TrackKind::Audio).collect();
    let order: Vec<(TrackKind, usize)> = video.iter().rev().enumerate().map(|(i, _)| (TrackKind::Video, i + 1)).chain(audio.iter().enumerate().map(|(i, _)| (TrackKind::Audio, i + 1))).collect();
    for (kind, number) in order {
        let mut mine: Vec<&Ev> = evs.iter().filter(|e| e.kind == kind && e.track == number).collect();
        mine.sort_by_key(|e| e.rin);
        let name = {
            let idx = if kind == TrackKind::Video { video[video.len() - number] } else { audio[number - 1] };
            q.seq.tracks[idx].name.clone()
        };
        let mut children: Vec<Value> = vec![];
        let mut at = 0i64;
        let mut prev_end: Option<i64> = None;
        for e in mine {
            // A transition sits between the clip before and this clip, centred on the cut.
            if let (Some(t), Some(pe)) = (e.clip.transition.as_ref(), prev_end) {
                if pe == e.rin && !children.is_empty() {
                    let tf = frames(fps, t.dur).max(1);
                    let half = tf / 2;
                    children.push(json!({
                        "OTIO_SCHEMA": "Transition.1", "name": t.kind, "transition_type": "SMPTE_Dissolve", "metadata": { "lara": { "kind": t.kind } },
                        "in_offset": rt(half, rate), "out_offset": rt(tf - half, rate),
                    }));
                }
            }
            if e.rin > at {
                children.push(json!({ "OTIO_SCHEMA": "Gap.1", "name": "", "source_range": range(0, e.rin - at, rate), "metadata": {} }));
            }
            let reference = match &e.media {
                Some(m) => json!({
                    "OTIO_SCHEMA": "ExternalReference.1", "name": m.name, "target_url": file_url(&m.path),
                    "available_range": range(start_frames(m, fps), frames(fps, m.duration), rate), "metadata": {},
                }),
                None => json!({ "OTIO_SCHEMA": "MissingReference.1", "name": e.clip.name, "metadata": {} }),
            };
            let mut effects: Vec<Value> = vec![];
            if (e.clip.speed - 1.0).abs() > 1e-9 {
                effects.push(json!({ "OTIO_SCHEMA": "LinearTimeWarp.1", "name": "", "effect_name": "LinearTimeWarp", "time_scalar": e.clip.speed, "metadata": {} }));
            }
            let src0 = e.media.as_ref().map_or(0, |m| start_frames(m, fps));
            children.push(json!({
                "OTIO_SCHEMA": "Clip.1", "name": e.clip.name, "enabled": e.clip.enabled, "source_range": range(src0 + e.sin, e.sout - e.sin, rate),
                "media_reference": reference, "effects": effects, "markers": [],
                "metadata": { "lara": { "id": e.clip.id, "link": e.clip.link, "title": e.clip.text.is_some() || e.clip.graphic.is_some() } },
            }));
            at = e.rout;
            prev_end = Some(e.rout);
        }
        tracks.push(json!({
            "OTIO_SCHEMA": "Track.1", "name": name, "kind": if kind == TrackKind::Video { "Video" } else { "Audio" },
            "source_range": null, "children": children, "effects": [], "markers": [], "metadata": {},
        }));
    }
    let markers: Vec<Value> = p.seq.markers.iter().map(|m| json!({
        "OTIO_SCHEMA": "Marker.2", "name": m.name, "color": marker_color(&m.color), "comment": "", "metadata": {},
        "marked_range": range(frames(fps, m.at), frames(fps, m.dur).max(0), rate),
    })).collect();
    let doc = json!({
        "OTIO_SCHEMA": "Timeline.1", "name": p.name, "global_start_time": null, "metadata": { "lara": { "width": p.seq.width, "height": p.seq.height } },
        "tracks": { "OTIO_SCHEMA": "Stack.1", "name": "tracks", "children": tracks, "source_range": null, "effects": [], "markers": markers, "metadata": {} },
    });
    Out { text: serde_json::to_string_pretty(&doc).unwrap_or_default(), warnings }
}

// ---- Final Cut Pro 7 XML --------------------------------------------------------------------------

fn rate_xml(fps: Fps) -> String {
    format!("<rate><timebase>{}</timebase><ntsc>{}</ntsc></rate>", base(fps), if fps.den == 1001 { "TRUE" } else { "FALSE" })
}

pub fn fcp7(p: &Project) -> Out {
    let fps = p.seq.fps;
    let (evs, mut warnings) = events(p);
    if fps.den != 1 && fps.den != 1001 {
        warnings.push(format!("The frame rate {:.3} is written as {} frames a second; Final Cut 7 only knows whole and NTSC rates.", fps.as_f64(), base(fps)));
    }
    let mut x = String::new();
    x.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xmeml>\n<xmeml version=\"4\">\n");
    let total = evs.iter().map(|e| e.rout).max().unwrap_or(0);
    x.push_str(&format!("<sequence id=\"sequence-1\">\n<name>{}</name>\n<duration>{}</duration>\n{}\n<timecode>{}<string>00:00:00:00</string><frame>0</frame><displayformat>{}</displayformat></timecode>\n<media>\n", esc(&p.name), total, rate_xml(fps), rate_xml(fps), if is_drop(fps) { "DF" } else { "NDF" }));
    let mut file_defined: Vec<Id> = vec![];
    // Link groups: clips sharing a link number are listed on each other.
    let mut index: Vec<(Id, Option<Id>, &'static str, usize, usize)> = vec![]; // (clip, link, media type, track number, position)
    let mut pos_in_track: std::collections::BTreeMap<(bool, usize), usize> = Default::default();
    let mut sorted: Vec<&Ev> = evs.iter().filter(|e| e.media.is_some() && e.clip.enabled).collect();
    sorted.sort_by_key(|e| (e.kind == TrackKind::Audio, e.track, e.rin));
    for e in &sorted {
        let k = (e.kind == TrackKind::Audio, e.track);
        let n = pos_in_track.entry(k).or_insert(0);
        *n += 1;
        index.push((e.clip.id, e.clip.link, if e.kind == TrackKind::Video { "video" } else { "audio" }, e.track, *n));
    }
    // Every clip item gets its number before anything is written, so links can point forwards.
    let ids: std::collections::BTreeMap<Id, String> = sorted.iter().enumerate().map(|(i, e)| (e.clip.id, format!("clipitem-{}", i + 1))).collect();
    let mut file_xml = |x: &mut String, m: &Media| {
        if file_defined.contains(&m.id) {
            x.push_str(&format!("<file id=\"file-{}\"/>\n", m.id));
            return;
        }
        file_defined.push(m.id);
        x.push_str(&format!("<file id=\"file-{}\">\n<name>{}</name>\n<pathurl>{}</pathurl>\n{}\n<duration>{}</duration>\n<timecode>{}<string>{}</string><frame>{}</frame></timecode>\n<media>\n",
            m.id, esc(&file_name(&m.path)), esc(&file_url(&m.path).replacen("file:///", "file://localhost/", 1)), rate_xml(fps), frames(fps, m.duration),
            rate_xml(fps), tc(start_frames(m, fps), fps), start_frames(m, fps)));
        if m.has_video {
            x.push_str(&format!("<video><samplecharacteristics>{}<width>{}</width><height>{}</height></samplecharacteristics></video>\n", rate_xml(fps), m.width, m.height));
        }
        if m.has_audio {
            x.push_str("<audio><samplecharacteristics><depth>16</depth><samplerate>48000</samplerate></samplecharacteristics><channelcount>2</channelcount></audio>\n");
        }
        x.push_str("</media>\n</file>\n");
    };
    for kind in [TrackKind::Video, TrackKind::Audio] {
        let tag = if kind == TrackKind::Video { "video" } else { "audio" };
        x.push_str(&format!("<{tag}>\n"));
        if kind == TrackKind::Video {
            x.push_str(&format!("<format><samplecharacteristics>{}<width>{}</width><height>{}</height><pixelaspectratio>square</pixelaspectratio></samplecharacteristics></format>\n", rate_xml(fps), p.seq.width, p.seq.height));
        } else {
            x.push_str("<numOutputChannels>2</numOutputChannels>\n<format><samplecharacteristics><depth>16</depth><samplerate>48000</samplerate></samplecharacteristics></format>\n");
        }
        let numbers: std::collections::BTreeSet<usize> = sorted.iter().filter(|e| e.kind == kind).map(|e| e.track).collect();
        for number in numbers {
            x.push_str("<track>\n");
            let mine: Vec<&&Ev> = sorted.iter().filter(|e| e.kind == kind && e.track == number).collect();
            for (i, e) in mine.iter().enumerate() {
                let m = e.media.as_ref().unwrap();
                let id = ids[&e.clip.id].clone();
                // A transition before this clip.
                if let (Some(t), true) = (e.clip.transition.as_ref(), i > 0 && mine[i - 1].rout == e.rin && kind == TrackKind::Video) {
                    let tf = frames(fps, t.dur).max(1);
                    let half = tf / 2;
                    x.push_str(&format!("<transitionitem>\n<start>{}</start>\n<end>{}</end>\n<alignment>center</alignment>\n{}\n<effect><name>Cross Dissolve</name><effectid>Cross Dissolve</effectid><effectcategory>Dissolve</effectcategory><effecttype>transition</effecttype><mediatype>video</mediatype></effect>\n</transitionitem>\n", e.rin - half, e.rin + (tf - half), rate_xml(fps)));
                    if !t.kind.contains("dissolve") {
                        warnings.push(format!("The \"{}\" transition into \"{}\" is written as a cross dissolve.", t.kind, e.clip.name));
                    }
                }
                x.push_str(&format!("<clipitem id=\"{id}\">\n<name>{}</name>\n<enabled>TRUE</enabled>\n<duration>{}</duration>\n{}\n<start>{}</start>\n<end>{}</end>\n<in>{}</in>\n<out>{}</out>\n", esc(&e.clip.name), frames(fps, m.duration), rate_xml(fps), e.rin, e.rout, e.sin, e.sout));
                file_xml(&mut x, m);
                if kind == TrackKind::Audio {
                    x.push_str(&format!("<sourcetrack><mediatype>audio</mediatype><trackindex>{}</trackindex></sourcetrack>\n", number));
                }
                if (e.clip.speed - 1.0).abs() > 1e-9 {
                    x.push_str(&format!("<filter><effect><name>Time Remap</name><effectid>timeremap</effectid><effectcategory>motion</effectcategory><effecttype>motion</effecttype><mediatype>video</mediatype><parameter><parameterid>speed</parameterid><name>speed</name><valuemin>-100000</valuemin><valuemax>100000</valuemax><value>{:.3}</value></parameter></effect></filter>\n", e.clip.speed * 100.0));
                }
                // Everything in the same link group.
                if let Some(l) = e.clip.link {
                    for (cid, link, mt, tn, ci) in &index {
                        if *link == Some(l) {
                            x.push_str(&format!("<link><linkclipref>{}</linkclipref><mediatype>{mt}</mediatype><trackindex>{tn}</trackindex><clipindex>{ci}</clipindex></link>\n", ids.get(cid).cloned().unwrap_or_default()));
                        }
                    }
                }
                x.push_str("</clipitem>\n");
            }
            x.push_str("</track>\n");
        }
        x.push_str(&format!("</{tag}>\n"));
    }
    x.push_str("</media>\n");
    for m in &p.seq.markers {
        x.push_str(&format!("<marker><name>{}</name><comment></comment><in>{}</in><out>{}</out></marker>\n", esc(&m.name), frames(fps, m.at), if m.dur > 0 { frames(fps, m.at + m.dur) } else { -1 }));
    }
    x.push_str("</sequence>\n</xmeml>\n");
    Out { text: x, warnings }
}

// ---- Final Cut Pro X XML --------------------------------------------------------------------------

/// A time as a fraction of a second, counted in frames.
fn fcpx_time(n: i64, fps: Fps) -> String {
    if n == 0 {
        return "0s".into();
    }
    let (mut a, mut b) = (n * fps.den as i64, fps.num as i64);
    let g = { let (mut x, mut y) = (a.abs(), b); while y != 0 { (x, y) = (y, x % y); } x.max(1) };
    (a, b) = (a / g, b / g);
    if b == 1 { format!("{a}s") } else { format!("{a}/{b}s") }
}

pub fn fcpxml(p: &Project) -> Out {
    let fps = p.seq.fps;
    let (evs, mut warnings) = events(p);
    let files: Vec<&Ev> = evs.iter().filter(|e| e.media.is_some() && e.clip.enabled).collect();
    let mut x = String::new();
    x.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE fcpxml>\n<fcpxml version=\"1.10\">\n<resources>\n");
    x.push_str(&format!("<format id=\"r1\" name=\"FFVideoFormat{}p{}\" frameDuration=\"{}/{}s\" width=\"{}\" height=\"{}\"/>\n", p.seq.height, base(fps), fps.den, fps.num, p.seq.width, p.seq.height));
    let mut media_ids: Vec<(Id, String)> = vec![];
    for e in &files {
        let m = e.media.as_ref().unwrap();
        if media_ids.iter().any(|(i, _)| *i == m.id) {
            continue;
        }
        let rid = format!("r{}", media_ids.len() + 3);
        media_ids.push((m.id, rid.clone()));
        let start = start_frames(m, fps);
        x.push_str(&format!("<asset id=\"{rid}\" name=\"{}\" start=\"{}\" duration=\"{}\" hasVideo=\"{}\" hasAudio=\"{}\" format=\"r1\"{}>\n<media-rep kind=\"original-media\" src=\"{}\"/>\n</asset>\n",
            esc(&m.name), fcpx_time(start, fps), fcpx_time(frames(fps, m.duration), fps), m.has_video as u8, m.has_audio as u8, if m.has_audio { " audioChannels=\"2\" audioRate=\"48000\"" } else { "" }, esc(&file_url(&m.path))));
    }
    x.push_str("<effect id=\"r2\" name=\"Cross Dissolve\" uid=\"FxPlug:4731E73A-8DAC-4113-9A30-AE85B1761265\"/>\n</resources>\n");
    let rid = |m: Id| media_ids.iter().find(|(i, _)| *i == m).map(|(_, r)| r.clone()).unwrap_or_default();
    let total = evs.iter().map(|e| e.rout).max().unwrap_or(0).max(1);

    // The main storyline is the lowest picture track that has clips; the other picture tracks and every sound
    // track hang from it as connected clips.
    let main_track = files.iter().filter(|e| e.kind == TrackKind::Video).map(|e| e.track).min();
    let mut spine: Vec<&Ev> = files.iter().copied().filter(|e| e.kind == TrackKind::Video && Some(e.track) == main_track).collect();
    spine.sort_by_key(|e| e.rin);
    // A sound clip that goes with a spine clip (same file, same place) is carried by the clip itself.
    let carried = |a: &Ev| spine.iter().any(|s| s.media.as_ref().map(|m| m.id) == a.media.as_ref().map(|m| m.id) && s.rin == a.rin && s.rout == a.rout && s.sin == a.sin && s.media.as_ref().map_or(false, |m| m.has_audio));
    let connected: Vec<&Ev> = files.iter().copied().filter(|e| !(e.kind == TrackKind::Video && Some(e.track) == main_track) && !(e.kind == TrackKind::Audio && carried(e))).collect();

    // Pieces of the storyline: (offset, duration, item) with gaps in between.
    enum Piece<'a> { Clip(&'a Ev), Gap }
    let mut pieces: Vec<(i64, i64, Piece)> = vec![];
    let mut at = 0i64;
    for e in &spine {
        if e.rin > at {
            pieces.push((at, e.rin - at, Piece::Gap));
        }
        pieces.push((e.rin, e.rout - e.rin, Piece::Clip(e)));
        at = e.rout;
    }
    if pieces.is_empty() {
        pieces.push((0, total, Piece::Gap));
    }
    let tcs = if is_drop(fps) { "DF" } else { "NDF" };
    x.push_str(&format!("<library>\n<event name=\"{}\">\n<project name=\"{}\">\n<sequence format=\"r1\" duration=\"{}\" tcStart=\"0s\" tcFormat=\"{tcs}\" audioLayout=\"stereo\" audioRate=\"48k\">\n<spine>\n", esc(&p.name), esc(&p.name), fcpx_time(total, fps)));
    let attach = |x: &mut String, parent_off: i64, parent_start: i64, want: &dyn Fn(&Ev) -> bool| {
        for c in connected.iter().filter(|c| want(c)) {
            let m = c.media.as_ref().unwrap();
            let lane = if c.kind == TrackKind::Video { c.track as i64 - main_track.unwrap_or(1) as i64 } else { -(c.track as i64) };
            let lane = if c.kind == TrackKind::Video && lane <= 0 { 1 } else { lane };
            x.push_str(&format!("<asset-clip ref=\"{}\" lane=\"{}\" offset=\"{}\" name=\"{}\" start=\"{}\" duration=\"{}\"{}>
", rid(m.id), lane, fcpx_time(parent_start + (c.rin - parent_off), fps), esc(&c.clip.name),
                fcpx_time(start_frames(m, fps) + c.sin, fps), fcpx_time(c.rout - c.rin, fps), if c.kind == TrackKind::Audio { " audioRole=\"dialogue\"" } else { "" }));
            if (c.clip.speed - 1.0).abs() > 1e-9 {
                x.push_str(&format!("<timeMap><timept time=\"0s\" value=\"0s\" interp=\"linear\"/><timept time=\"{}\" value=\"{}\" interp=\"linear\"/></timeMap>
", fcpx_time(c.rout - c.rin, fps), fcpx_time(c.sout - c.sin, fps)));
            }
            x.push_str("</asset-clip>
");
        }
    };
    let mut placed: Vec<Id> = vec![];
    for (i, (off, dur, piece)) in pieces.iter().enumerate() {
        let in_piece = |c: &Ev| c.rin >= *off && (c.rin < off + dur || i + 1 == pieces.len()) && !placed.contains(&c.clip.id);
        // Transition into this clip (centred on the cut).
        if let Piece::Clip(e) = piece {
            if let (Some(t), true) = (e.clip.transition.as_ref(), i > 0 && matches!(pieces[i - 1].2, Piece::Clip(_))) {
                let tf = frames(fps, t.dur).max(1);
                x.push_str(&format!("<transition name=\"Cross Dissolve\" offset=\"{}\" duration=\"{}\">\n<filter-video ref=\"r2\" name=\"Cross Dissolve\"/>\n</transition>\n", fcpx_time(e.rin - tf / 2, fps), fcpx_time(tf, fps)));
                if !t.kind.contains("dissolve") {
                    warnings.push(format!("The \"{}\" transition into \"{}\" is written as a cross dissolve.", t.kind, e.clip.name));
                }
            }
        }
        let owned: Vec<Id> = connected.iter().filter(|c| in_piece(c)).map(|c| c.clip.id).collect();
        match piece {
            Piece::Clip(e) => {
                let m = e.media.as_ref().unwrap();
                x.push_str(&format!("<asset-clip ref=\"{}\" offset=\"{}\" name=\"{}\" start=\"{}\" duration=\"{}\" tcFormat=\"{tcs}\">\n", rid(m.id), fcpx_time(*off, fps), esc(&e.clip.name), fcpx_time(start_frames(m, fps) + e.sin, fps), fcpx_time(*dur, fps)));
                if (e.clip.speed - 1.0).abs() > 1e-9 {
                    x.push_str(&format!("<timeMap><timept time=\"0s\" value=\"0s\" interp=\"linear\"/><timept time=\"{}\" value=\"{}\" interp=\"linear\"/></timeMap>\n", fcpx_time(*dur, fps), fcpx_time(e.sout - e.sin, fps)));
                }
                attach(&mut x, *off, start_frames(m, fps) + e.sin, &|c| owned.contains(&c.clip.id));
                x.push_str("</asset-clip>\n");
            }
            Piece::Gap => {
                x.push_str(&format!("<gap name=\"Gap\" offset=\"{}\" duration=\"{}\" start=\"0s\">\n", fcpx_time(*off, fps), fcpx_time(*dur, fps)));
                attach(&mut x, *off, 0, &|c| owned.contains(&c.clip.id));
                x.push_str("</gap>\n");
            }
        }
        placed.extend(owned);
    }
    x.push_str("</spine>\n");
    for m in &p.seq.markers {
        x.push_str(&format!("<marker start=\"{}\" duration=\"{}\" value=\"{}\"/>\n", fcpx_time(frames(fps, m.at), fps), fcpx_time(frames(fps, m.dur).max(1), fps), esc(&m.name)));
    }
    x.push_str("</sequence>\n</project>\n</event>\n</library>\n</fcpxml>\n");
    if p.seq.markers.iter().any(|_| true) {
        warnings.push("Markers are written on the sequence.".into());
    }
    let mut seen = std::collections::BTreeSet::new();
    warnings.retain(|w| seen.insert(w.clone()));
    Out { text: x, warnings }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::secs;

    #[test]
    fn timecode_counts_frames_and_drops_the_right_numbers_at_ntsc() {
        let f30 = Fps::new(30, 1);
        assert_eq!(tc(0, f30), "00:00:00:00");
        assert_eq!(tc(30 * 3600 + 45, f30), "01:00:01:15");
        let ntsc = Fps::new(30000, 1001);
        assert_eq!(tc(1799, ntsc), "00:00:59;29");
        assert_eq!(tc(1800, ntsc), "00:01:00;02", "two numbers are skipped at each new minute");
        assert_eq!(tc(17982, ntsc), "00:10:00;00", "except every tenth minute");
        assert_eq!(tc(107_892, ntsc), "01:00:00;00");
        assert_eq!(tc(24 * 60, Fps::new(24, 1)), "00:01:00:00");
    }

    #[test]
    fn names_and_paths_are_made_safe() {
        assert_eq!(esc("a<b>&\"c\""), "a&lt;b&gt;&amp;&quot;c&quot;");
        assert_eq!(file_url("C:\\My Films\\a#1.mp4"), "file:///C:/My%20Films/a%231.mp4");
        assert_eq!(file_url("/home/me/a.mp4"), "file:///home/me/a.mp4");
        assert_eq!(fcpx_time(30, Fps::new(30, 1)), "1s");
        assert_eq!(fcpx_time(15, Fps::new(30, 1)), "1/2s");
        assert_eq!(fcpx_time(1001, Fps::new(30000, 1001)), "1002001/30000s");
        let _ = secs(1.0);
    }
}
