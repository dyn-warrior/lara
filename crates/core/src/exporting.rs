//! What an export is: the settings, the ready-made choices, and what a set of settings comes to for a project.
//! Writing the file is done by Lara's app and command-line tool; this part only decides and checks.

use crate::model::Project;
use crate::time::{to_secs, Tick};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// A kind of file Lara can write.
pub struct FormatInfo {
    pub id: &'static str,
    pub title: &'static str,
    pub ext: &'static str,
    /// movie (picture and sound), silent (picture only), sound or frames (one picture file per frame).
    pub sort: &'static str,
    /// h264, hevc, av1, vp9, prores, dnx, mjpeg, mxf, gif, pictures or sound.
    pub family: &'static str,
}

pub static FORMATS: &[FormatInfo] = &[
    FormatInfo { id: "mp4", title: "MP4 video (H.264) - plays everywhere", ext: "mp4", sort: "movie", family: "h264" },
    FormatInfo { id: "mp4-hevc", title: "MP4 video (H.265) - smaller files", ext: "mp4", sort: "movie", family: "hevc" },
    FormatInfo { id: "mp4-av1", title: "MP4 video (AV1) - smallest files", ext: "mp4", sort: "movie", family: "av1" },
    FormatInfo { id: "webm", title: "WebM video (VP9) - for websites", ext: "webm", sort: "movie", family: "vp9" },
    FormatInfo { id: "prores", title: "ProRes 422 HQ - for more editing", ext: "mov", sort: "movie", family: "prores" },
    FormatInfo { id: "prores-4444", title: "ProRes 4444 - best quality", ext: "mov", sort: "movie", family: "prores" },
    FormatInfo { id: "dnxhr", title: "DNxHR HQ - for more editing", ext: "mov", sort: "movie", family: "dnx" },
    FormatInfo { id: "mjpeg", title: "Motion JPEG", ext: "mov", sort: "movie", family: "mjpeg" },
    FormatInfo { id: "mxf", title: "MXF (OP1a) - for broadcast", ext: "mxf", sort: "movie", family: "dnx" },
    FormatInfo { id: "gif", title: "Animated GIF", ext: "gif", sort: "silent", family: "gif" },
    FormatInfo { id: "png", title: "PNG pictures, one per frame", ext: "png", sort: "frames", family: "pictures" },
    FormatInfo { id: "jpg", title: "JPEG pictures, one per frame", ext: "jpg", sort: "frames", family: "pictures" },
    FormatInfo { id: "tiff", title: "TIFF pictures, one per frame", ext: "tiff", sort: "frames", family: "pictures" },
    FormatInfo { id: "bmp", title: "BMP pictures, one per frame", ext: "bmp", sort: "frames", family: "pictures" },
    FormatInfo { id: "tga", title: "TGA pictures, one per frame", ext: "tga", sort: "frames", family: "pictures" },
    FormatInfo { id: "dpx", title: "DPX pictures, one per frame", ext: "dpx", sort: "frames", family: "pictures" },
    FormatInfo { id: "exr", title: "EXR pictures, one per frame", ext: "exr", sort: "frames", family: "pictures" },
    FormatInfo { id: "wav", title: "WAV sound", ext: "wav", sort: "sound", family: "sound" },
    FormatInfo { id: "aiff", title: "AIFF sound", ext: "aiff", sort: "sound", family: "sound" },
    FormatInfo { id: "mp3", title: "MP3 sound", ext: "mp3", sort: "sound", family: "sound" },
    FormatInfo { id: "m4a", title: "AAC sound", ext: "m4a", sort: "sound", family: "sound" },
    FormatInfo { id: "flac", title: "FLAC sound", ext: "flac", sort: "sound", family: "sound" },
];

pub fn format(id: &str) -> Option<&'static FormatInfo> {
    FORMATS.iter().find(|f| f.id == id)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExportSettings {
    pub format: String,
    /// Lower is better and bigger (the CRF number); 18 is very good, 28 is small.
    pub quality: u32,
    /// 0 for either means the project's own size.
    pub width: u32,
    pub height: u32,
    /// The longest side in pixels when no width and height are given; 0 keeps the project's size.
    pub long_side: u32,
    /// Turn a wide video into an upright one by cropping the sides.
    pub upright: bool,
    /// Multiplies the size. 1 leaves it as it is.
    pub scale: f64,
    /// 0 keeps the project's frame rate.
    pub fps: f64,
    pub audio: bool,
    /// auto, aac, pcm or flac.
    pub audio_codec: String,
    /// 0 chooses by quality.
    pub bitrate_kbps: u32,
    /// crf, cbr or vbr1Pass.
    pub bitrate_mode: String,
    /// off or auto (use the graphics card's encoder when there is one).
    pub hardware: String,
    pub prores_profile: String,
    pub dnx_profile: String,
    pub h264_profile: String,
    pub burn_captions: bool,
    /// "", srt or vtt.
    pub caption_sidecar: String,
    pub loudness_lufs: Option<f64>,
    /// entire, inOut, workArea or custom.
    pub range: String,
    pub start_seconds: f64,
    pub end_seconds: f64,
}

impl Default for ExportSettings {
    fn default() -> ExportSettings {
        ExportSettings {
            format: "mp4".into(), quality: 18, width: 0, height: 0, long_side: 0, upright: false, scale: 1.0, fps: 0.0, audio: true, audio_codec: "auto".into(),
            bitrate_kbps: 0, bitrate_mode: "crf".into(), hardware: "off".into(), prores_profile: String::new(), dnx_profile: String::new(), h264_profile: String::new(),
            burn_captions: true, caption_sidecar: String::new(), loudness_lufs: None, range: "entire".into(), start_seconds: 0.0, end_seconds: 0.0,
        }
    }
}

// ---- ready-made choices ---------------------------------------------------------------------

pub struct Builtin {
    pub id: &'static str,
    pub title: &'static str,
    pub category: &'static str,
    pub help: &'static str,
    pub tags: &'static [&'static str],
    pub set: fn(&mut ExportSettings),
}

macro_rules! preset {
    ($id:literal, $title:literal, $cat:literal, $help:literal, [$($tag:literal),*], |$s:ident| $body:block) => {
        Builtin { id: $id, title: $title, category: $cat, help: $help, tags: &[$($tag),*], set: |$s: &mut ExportSettings| $body }
    };
}

pub static BUILTIN: &[Builtin] = &[
    preset!("youtube", "YouTube", "Web", "Full quality, plays everywhere.", ["mp4", "h264", "upload"], |s| { s.format = "mp4".into(); s.quality = 18; }),
    preset!("youtube-4k", "YouTube 4K", "Web", "Up to 3840 pixels on the long side.", ["4k", "uhd"], |s| { s.format = "mp4".into(); s.quality = 18; s.long_side = 3840; }),
    preset!("youtube-720", "YouTube 720p", "Web", "Smaller, for slow connections.", ["720"], |s| { s.format = "mp4".into(); s.quality = 23; s.long_side = 1280; }),
    preset!("h265", "H.265 (HEVC)", "Web", "Half the size of H.264 at the same look.", ["hevc"], |s| { s.format = "mp4-hevc".into(); s.quality = 22; }),
    preset!("av1", "AV1", "Web", "The smallest files; slow to make.", ["av1"], |s| { s.format = "mp4-av1".into(); s.quality = 30; }),
    preset!("webm", "WebM for websites", "Web", "VP9 video for web pages.", ["vp9", "web"], |s| { s.format = "webm".into(); s.quality = 30; }),
    preset!("social", "Shorts, Reels, TikTok", "Social", "Upright 1080 x 1920.", ["vertical", "upright", "tiktok", "reels", "shorts"], |s| { s.format = "mp4".into(); s.quality = 20; s.long_side = 1920; s.upright = true; }),
    preset!("social-hq", "Upright, best quality", "Social", "Upright 1080 x 1920 with extra detail.", ["vertical", "upright"], |s| { s.format = "mp4".into(); s.quality = 16; s.long_side = 1920; s.upright = true; }),
    preset!("friend", "Send to a friend", "Share", "Small file, quick to send.", ["small", "message", "email"], |s| { s.format = "mp4".into(); s.quality = 27; s.long_side = 1280; }),
    preset!("tiny", "Tiny preview", "Share", "A very small file to check something.", ["preview", "draft"], |s| { s.format = "mp4".into(); s.quality = 32; s.long_side = 640; }),
    preset!("gif", "Animated GIF", "Share", "A short looping picture, no sound.", ["loop", "animation"], |s| { s.format = "gif".into(); s.long_side = 480; s.fps = 15.0; s.audio = false; }),
    preset!("best", "Best quality", "Editing", "Very large file, for more editing later.", ["prores", "master"], |s| { s.format = "prores".into(); s.quality = 0; }),
    preset!("prores-4444", "ProRes 4444", "Editing", "Even more detail, for effects work.", ["prores", "alpha"], |s| { s.format = "prores-4444".into(); s.quality = 0; }),
    preset!("dnxhr", "DNxHR", "Editing", "For editing programs that prefer DNxHR.", ["avid"], |s| { s.format = "dnxhr".into(); s.quality = 0; }),
    preset!("mjpeg", "Motion JPEG", "Editing", "Simple and quick to read.", ["mjpeg"], |s| { s.format = "mjpeg".into(); s.quality = 0; }),
    preset!("broadcast", "Broadcast MXF", "Broadcast", "MXF with loudness set to -23 LUFS.", ["mxf", "tv", "ebu"], |s| { s.format = "mxf".into(); s.quality = 0; s.loudness_lufs = Some(-23.0); }),
    preset!("wav", "WAV sound", "Sound", "Uncompressed sound.", ["audio", "pcm"], |s| { s.format = "wav".into(); }),
    preset!("aiff", "AIFF sound", "Sound", "Uncompressed sound for Apple programs.", ["audio"], |s| { s.format = "aiff".into(); }),
    preset!("mp3", "MP3 sound", "Sound", "Small sound files that play anywhere.", ["audio"], |s| { s.format = "mp3".into(); }),
    preset!("aac", "AAC sound", "Sound", "Small sound files with good quality.", ["audio", "m4a"], |s| { s.format = "m4a".into(); }),
    preset!("flac", "FLAC sound", "Sound", "Smaller than WAV with nothing lost.", ["audio", "lossless"], |s| { s.format = "flac".into(); }),
    preset!("podcast", "Podcast", "Sound", "MP3 at the loudness podcasts use, -16 LUFS.", ["audio", "speech", "loudness"], |s| { s.format = "mp3".into(); s.loudness_lufs = Some(-16.0); }),
    preset!("png", "PNG pictures", "Pictures", "One picture file for every frame.", ["frames", "sequence"], |s| { s.format = "png".into(); s.audio = false; }),
    preset!("jpg", "JPEG pictures", "Pictures", "Smaller picture files for every frame.", ["frames", "sequence"], |s| { s.format = "jpg".into(); s.audio = false; }),
    preset!("tiff", "TIFF pictures", "Pictures", "Picture files for printing and editing.", ["frames", "sequence"], |s| { s.format = "tiff".into(); s.audio = false; }),
    preset!("exr", "EXR pictures", "Pictures", "High range pictures for effects work.", ["frames", "hdr"], |s| { s.format = "exr".into(); s.audio = false; }),
];

pub fn builtin(id: &str) -> Option<ExportSettings> {
    let b = BUILTIN.iter().find(|b| b.id.eq_ignore_ascii_case(id))?;
    let mut s = ExportSettings::default();
    (b.set)(&mut s);
    Some(s)
}

/// A user's own saved choice.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UserPreset {
    pub name: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub description: String,
    pub settings: ExportSettings,
}

// ---- checking and working out ----------------------------------------------------------------

/// Settings from a request: start from `base`, then change what is named. Unknown names are mistakes.
pub fn apply(base: &ExportSettings, changes: &Value) -> Result<ExportSettings, String> {
    let mut v = serde_json::to_value(base).map_err(|e| e.to_string())?;
    let o = changes.as_object().ok_or("The settings have to be a set of {name: value}.")?;
    for (k, x) in o {
        if v.get(k).is_none() {
            return Err(format!("\"{k}\" is not an export setting."));
        }
        v[k] = if x.is_null() { Value::Null } else { x.clone() };
    }
    serde_json::from_value(v).map_err(|e| format!("An export setting has the wrong kind of value ({e})."))
}

/// The names that may appear in settings.
pub fn setting_names() -> Vec<String> {
    serde_json::to_value(ExportSettings::default()).ok().and_then(|v| v.as_object().map(|o| o.keys().cloned().collect())).unwrap_or_default()
}

/// Pull the settings out of a request that spells them flat (alongside other things) or in "settings".
pub fn from_request(base: &ExportSettings, p: &Value) -> Result<ExportSettings, String> {
    let mut changes = serde_json::Map::new();
    if let Some(s) = p.get("settings") {
        let obj = match s {
            Value::String(t) => serde_json::from_str::<Value>(t).map_err(|_| "settings has to be {name: value}.".to_string())?,
            v => v.clone(),
        };
        changes.extend(obj.as_object().cloned().ok_or("settings has to be {name: value}.")?);
    }
    for k in setting_names() {
        if let Some(v) = p.get(&k) {
            changes.insert(k, v.clone());
        }
    }
    apply(base, &Value::Object(changes))
}

#[derive(Debug)]
pub struct Resolved {
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub from: Tick,
    pub to: Tick,
    pub frames: i64,
    pub warnings: Vec<String>,
}

fn even(x: f64) -> u32 {
    (((x / 2.0).round() as u32) * 2).max(2)
}

/// The picture size these settings give for a project.
pub fn size_of(s: &ExportSettings, p: &Project) -> (u32, u32) {
    let (sw, sh) = (p.seq.width as f64, p.seq.height as f64);
    if s.width > 0 && s.height > 0 {
        return (even(s.width as f64 * s.scale), even(s.height as f64 * s.scale));
    }
    if s.width > 0 {
        return (even(s.width as f64 * s.scale), even(s.width as f64 * sh / sw * s.scale));
    }
    if s.height > 0 {
        return (even(s.height as f64 * sw / sh * s.scale), even(s.height as f64 * s.scale));
    }
    let (mut w, mut h) = if s.upright && sw > sh { (sh * sh / sw, sh) } else { (sw, sh) };
    if s.long_side > 0 {
        let k = s.long_side as f64 / w.max(h);
        (w, h) = (w * k, h * k);
    }
    (even(w * s.scale), even(h * s.scale))
}

/// Which audio codecs a format can carry.
fn codecs_for(family: &str, id: &str) -> &'static [&'static str] {
    match (family, id) {
        ("h264" | "hevc" | "av1", _) => &["aac", "flac"],
        ("vp9", _) => &[],
        ("prores" | "dnx" | "mjpeg", "mxf") => &["pcm"],
        ("prores" | "dnx" | "mjpeg", _) => &["pcm", "aac"],
        _ => &[],
    }
}

/// Check the settings and say what they come to. Everything wrong is reported as a plain sentence.
pub fn resolve(s: &ExportSettings, p: &Project, path: &str, marks: (Option<Tick>, Option<Tick>), work: (Option<Tick>, Option<Tick>)) -> Result<Resolved, String> {
    let Some(f) = format(&s.format) else { return Err(format!("Lara cannot export \"{}\" files. Choose one of: {}.", s.format, FORMATS.iter().map(|x| x.id).collect::<Vec<_>>().join(", "))) };
    let mut warnings = vec![];
    if s.quality > 51 {
        return Err("The quality number is between 0 (best) and 51 (smallest).".into());
    }
    if !(0.1..=4.0).contains(&s.scale) {
        return Err("The scale is between 0.1 and 4.".into());
    }
    if s.fps != 0.0 && !(1.0..=240.0).contains(&s.fps) {
        return Err("The frame rate is between 1 and 240, or 0 to keep the project's.".into());
    }
    if s.width > 16384 || s.height > 16384 {
        return Err("The size is at most 16384 pixels each way.".into());
    }
    if !["auto", "aac", "pcm", "flac"].contains(&s.audio_codec.as_str()) {
        return Err("The audio codec is auto, aac, pcm or flac.".into());
    }
    if !["crf", "cbr", "vbr1Pass"].contains(&s.bitrate_mode.as_str()) {
        return Err(if s.bitrate_mode == "vbr2Pass" { "Two-pass bitrate is not available. Use cbr, vbr1Pass or crf.".to_string() } else { "The bitrate mode is crf, cbr or vbr1Pass.".to_string() });
    }
    if !["off", "auto"].contains(&s.hardware.as_str()) {
        return Err("hardware is off or auto.".into());
    }
    if !["", "srt", "vtt"].contains(&s.caption_sidecar.as_str()) {
        return Err("The caption file is srt or vtt.".into());
    }
    if !["entire", "inOut", "workArea", "custom"].contains(&s.range.as_str()) {
        return Err("The range is entire, inOut, workArea or custom.".into());
    }
    if f.sort == "sound" && !s.audio {
        return Err(format!("{} is a sound file, so the sound cannot be left out.", f.title));
    }
    if (s.audio_codec != "auto") && (f.sort == "sound" || f.sort == "frames" || f.sort == "silent") {
        warnings.push(format!("The audio codec is ignored: {} has its own.", f.id));
    } else if s.audio_codec != "auto" && s.audio {
        let ok = codecs_for(f.family, f.id);
        if !ok.contains(&s.audio_codec.as_str()) {
            return Err(if ok.is_empty() { format!("{} always uses its own sound codec; leave the audio codec on auto.", f.id) } else { format!("{} can carry {} sound, not {}.", f.id, ok.join(" or "), s.audio_codec) });
        }
    }
    if s.bitrate_kbps > 0 || s.bitrate_mode != "crf" {
        if !["h264", "hevc", "av1", "vp9"].contains(&f.family) {
            return Err(format!("{} does not use a bitrate. It is set by the format.", f.id));
        }
        if s.bitrate_mode != "crf" && s.bitrate_kbps == 0 {
            return Err("Give the bitrate in kilobits a second (bitrateKbps) for cbr or vbr1Pass.".into());
        }
        if s.bitrate_kbps > 0 && s.bitrate_kbps < 50 || s.bitrate_kbps > 1_000_000 {
            return Err("The bitrate is between 50 and 1000000 kilobits a second.".into());
        }
    }
    let profile = |name: &str, value: &str, family_ok: bool, allowed: &[&str]| -> Result<(), String> {
        if value.is_empty() {
            return Ok(());
        }
        if !family_ok {
            return Err(format!("{name} does not apply to {}.", f.id));
        }
        if !allowed.contains(&value) {
            return Err(format!("{name} is one of: {}.", allowed.join(", ")));
        }
        Ok(())
    };
    profile("The ProRes profile", &s.prores_profile, f.family == "prores", &["proxy", "lt", "standard", "hq", "4444", "4444xq"])?;
    profile("The DNx profile", &s.dnx_profile, f.family == "dnx", &["lb", "sq", "hq", "hqx"])?;
    profile("The H.264 profile", &s.h264_profile, f.id == "mp4", &["baseline", "main", "high", "high10"])?;
    if s.hardware == "auto" && !["h264", "hevc"].contains(&f.family) {
        warnings.push(format!("The graphics card is not used for {}.", f.id));
    }
    if s.burn_captions && p.seq.captions.iter().all(|t| t.captions.is_empty()) {
        // Nothing to burn in; no need to say so.
    }
    if !s.caption_sidecar.is_empty() && p.seq.captions.iter().all(|t| t.captions.is_empty()) {
        warnings.push("There are no captions, so no caption file will be written.".into());
    }
    if s.loudness_lufs.map_or(false, |l| !(-70.0..=0.0).contains(&l)) {
        return Err("The loudness target is between -70 and 0 LUFS.".into());
    }
    if s.loudness_lufs.is_some() && !s.audio {
        warnings.push("The loudness target is ignored without sound.".into());
    }

    let total = p.seq.duration();
    let (from, to) = match s.range.as_str() {
        "entire" => (0, total),
        "inOut" => (marks.0.unwrap_or(0), marks.1.unwrap_or(total)),
        "workArea" => match work {
            (Some(a), Some(b)) => (a, b),
            _ => return Err("There is no work area set. Set one first, or choose another range.".into()),
        },
        _ => {
            if s.end_seconds <= s.start_seconds || s.start_seconds < 0.0 {
                return Err("For a custom range the end has to come after the start (startSeconds and endSeconds).".into());
            }
            (crate::time::secs(s.start_seconds), crate::time::secs(s.end_seconds))
        }
    };
    let to = to.min(total);
    if to <= from {
        return Err(if total == 0 { "There is nothing on the timeline to export yet.".into() } else { "The range to export is empty.".to_string() });
    }
    let fps = if s.fps > 0.0 { s.fps } else { p.seq.fps.as_f64() };
    let frames = ((to_secs(to - from)) * fps).round() as i64;
    let (width, height) = size_of(s, p);
    if f.sort == "sound" {
        warnings.retain(|w| !w.contains("graphics card"));
    }
    // A name with no ending, or the wrong one, gets the right one.
    let mut out = path.trim().to_string();
    if out.is_empty() {
        return Err("Say where to save it.".into());
    }
    if f.sort != "frames" {
        let ok = out.to_lowercase().ends_with(&format!(".{}", f.ext)) || (f.ext == "mov" && out.to_lowercase().ends_with(".qt"));
        if !ok {
            out = match out.rsplit_once('.') {
                Some((stem, e)) if e.len() <= 5 && !e.contains(['/', '\\']) => { warnings.push(format!("The file ending .{e} was changed to .{}.", f.ext)); format!("{stem}.{}", f.ext) }
                _ => format!("{out}.{}", f.ext),
            };
        }
    }
    Ok(Resolved { path: out, width, height, fps, from, to, frames, warnings })
}

/// A summary of resolved settings for a person (or an AI) to read.
pub fn describe(s: &ExportSettings, r: &Resolved, p: &Project) -> Value {
    let f = format(&s.format).unwrap();
    let secs = to_secs(r.to - r.from);
    let estimate = if s.bitrate_kbps > 0 && f.sort == "movie" { Some((s.bitrate_kbps as f64 * secs / 8.0 / 1024.0 * 10.0).round() / 10.0) } else if f.id == "wav" || f.id == "aiff" { Some((secs * 48000.0 * 4.0 / 1e6 * 10.0).round() / 10.0) } else { None };
    json!({
        "path": r.path, "format": f.id, "title": f.title, "sort": f.sort, "width": if f.sort == "sound" { Value::Null } else { json!(r.width) }, "height": if f.sort == "sound" { Value::Null } else { json!(r.height) },
        "fps": if f.sort == "sound" { Value::Null } else { json!(r.fps) }, "seconds": secs, "frames": r.frames, "from": to_secs(r.from), "to": to_secs(r.to),
        "audio": s.audio && f.sort != "silent" && f.sort != "frames", "captionsBurnedIn": s.burn_captions && f.sort != "sound" && p.seq.captions.iter().any(|t| t.enabled && !t.captions.is_empty()),
        "estimatedMegabytes": estimate, "warnings": r.warnings,
        "sizeChanged": (r.width, r.height) != (p.seq.width, p.seq.height),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        let mut p = Project::new("Film");
        p.seq.width = 1920;
        p.seq.height = 1080;
        p
    }

    #[test]
    fn sizes_follow_width_height_scale_long_side_and_upright() {
        let p = project();
        let mut s = ExportSettings::default();
        assert_eq!(size_of(&s, &p), (1920, 1080));
        s.long_side = 1280;
        assert_eq!(size_of(&s, &p), (1280, 720));
        s.scale = 0.5;
        assert_eq!(size_of(&s, &p), (640, 360));
        s = ExportSettings { upright: true, long_side: 1920, ..ExportSettings::default() };
        assert_eq!(size_of(&s, &p), (1080, 1920));
        s = ExportSettings { width: 1000, ..ExportSettings::default() };
        assert_eq!(size_of(&s, &p), (1000, 562));
        s = ExportSettings { height: 500, ..ExportSettings::default() };
        assert_eq!(size_of(&s, &p), (888, 500));
        s = ExportSettings { width: 801, height: 451, ..ExportSettings::default() };
        assert_eq!(size_of(&s, &p), (802, 452), "always even");
    }

    #[test]
    fn every_builtin_is_valid_and_has_a_known_format() {
        let p = project();
        let mut ids = std::collections::BTreeSet::new();
        for b in BUILTIN {
            assert!(ids.insert(b.id), "{} twice", b.id);
            let s = builtin(b.id).unwrap();
            assert!(format(&s.format).is_some(), "{}", b.id);
            // Valid for a project with something on it.
            let mut q = p.clone();
            q.seq.tracks[1].clips.push(crate::model::blank_clip(1, "x", 0, crate::time::secs(5.0)));
            resolve(&s, &q, "out", (None, None), (None, None)).unwrap_or_else(|e| panic!("{}: {e}", b.id));
        }
        assert!(BUILTIN.len() >= 25);
    }

    #[test]
    fn settings_are_checked_with_plain_sentences() {
        let mut p = project();
        p.seq.tracks[1].clips.push(crate::model::blank_clip(1, "x", 0, crate::time::secs(10.0)));
        let ok = |s: &ExportSettings| resolve(s, &p, "C:/out/film", (None, None), (None, None));
        assert!(ok(&ExportSettings { format: "avi".into(), ..Default::default() }).is_err());
        assert!(ok(&ExportSettings { quality: 99, ..Default::default() }).is_err());
        assert!(ok(&ExportSettings { format: "wav".into(), audio: false, ..Default::default() }).is_err());
        assert!(ok(&ExportSettings { audio_codec: "pcm".into(), ..Default::default() }).is_err(), "mp4 does not carry pcm");
        assert!(ok(&ExportSettings { audio_codec: "aac".into(), ..Default::default() }).is_ok());
        assert!(ok(&ExportSettings { format: "prores".into(), audio_codec: "pcm".into(), ..Default::default() }).is_ok());
        assert!(ok(&ExportSettings { format: "webm".into(), audio_codec: "aac".into(), ..Default::default() }).is_err());
        assert!(ok(&ExportSettings { bitrate_mode: "vbr2Pass".into(), bitrate_kbps: 4000, ..Default::default() }).unwrap_err().contains("Two-pass"));
        assert!(ok(&ExportSettings { bitrate_mode: "cbr".into(), ..Default::default() }).is_err(), "needs a number");
        assert!(ok(&ExportSettings { format: "prores".into(), bitrate_kbps: 4000, ..Default::default() }).is_err());
        assert!(ok(&ExportSettings { bitrate_kbps: 8000, bitrate_mode: "cbr".into(), ..Default::default() }).is_ok());
        assert!(ok(&ExportSettings { prores_profile: "hq".into(), ..Default::default() }).is_err());
        assert!(ok(&ExportSettings { format: "prores".into(), prores_profile: "proxy".into(), ..Default::default() }).is_ok());
        assert!(ok(&ExportSettings { format: "prores".into(), prores_profile: "tiny".into(), ..Default::default() }).is_err());
        assert!(ok(&ExportSettings { h264_profile: "main".into(), ..Default::default() }).is_ok());
        assert!(ok(&ExportSettings { fps: 500.0, ..Default::default() }).is_err());
        assert!(ok(&ExportSettings { scale: 9.0, ..Default::default() }).is_err());
        assert!(ok(&ExportSettings { loudness_lufs: Some(5.0), ..Default::default() }).is_err());
        assert!(ok(&ExportSettings { caption_sidecar: "ass".into(), ..Default::default() }).is_err());
        assert!(ok(&ExportSettings { hardware: "gpu".into(), ..Default::default() }).is_err());
        assert!(resolve(&ExportSettings::default(), &p, " ", (None, None), (None, None)).is_err());
    }

    #[test]
    fn ranges_and_file_names_are_worked_out() {
        let mut p = project();
        p.seq.tracks[1].clips.push(crate::model::blank_clip(1, "x", 0, crate::time::secs(10.0)));
        let s = ExportSettings::default();
        let r = resolve(&s, &p, "C:/out/film", (None, None), (None, None)).unwrap();
        assert_eq!((r.path.as_str(), r.frames, r.fps), ("C:/out/film.mp4", 300, 30.0));
        let r = resolve(&s, &p, "C:/out/film.mov", (None, None), (None, None)).unwrap();
        assert_eq!(r.path, "C:/out/film.mp4");
        assert!(r.warnings[0].contains("changed"));
        let r = resolve(&ExportSettings { format: "prores".into(), ..s.clone() }, &p, "C:/out/film.MOV", (None, None), (None, None)).unwrap();
        assert_eq!(r.path, "C:/out/film.MOV");
        let r = resolve(&ExportSettings { format: "png".into(), ..s.clone() }, &p, "C:/out/film", (None, None), (None, None)).unwrap();
        assert_eq!(r.path, "C:/out/film", "pictures are numbered by the exporter");
        let marked = ExportSettings { range: "inOut".into(), ..s.clone() };
        let r = resolve(&marked, &p, "o", (Some(crate::time::secs(2.0)), Some(crate::time::secs(4.0))), (None, None)).unwrap();
        assert_eq!((r.frames, to_secs(r.from)), (60, 2.0));
        let r = resolve(&marked, &p, "o", (Some(crate::time::secs(8.0)), None), (None, None)).unwrap();
        assert_eq!(r.frames, 60, "only an In point: to the end");
        assert!(resolve(&ExportSettings { range: "workArea".into(), ..s.clone() }, &p, "o", (None, None), (None, None)).is_err());
        let r = resolve(&ExportSettings { range: "workArea".into(), ..s.clone() }, &p, "o", (None, None), (Some(0), Some(crate::time::secs(1.0)))).unwrap();
        assert_eq!(r.frames, 30);
        assert!(resolve(&ExportSettings { range: "custom".into(), start_seconds: 3.0, end_seconds: 2.0, ..s.clone() }, &p, "o", (None, None), (None, None)).is_err());
        let r = resolve(&ExportSettings { range: "custom".into(), start_seconds: 3.0, end_seconds: 99.0, ..s.clone() }, &p, "o", (None, None), (None, None)).unwrap();
        assert_eq!(r.frames, 210, "kept inside the film");
        let r = resolve(&ExportSettings { fps: 24.0, ..s }, &p, "o", (None, None), (None, None)).unwrap();
        assert_eq!((r.frames, r.fps), (240, 24.0));
        assert!(resolve(&ExportSettings::default(), &project(), "o", (None, None), (None, None)).unwrap_err().contains("nothing"));
    }

    #[test]
    fn settings_come_from_names_and_reject_strangers() {
        let base = ExportSettings::default();
        let s = apply(&base, &json!({"quality": 22, "format": "webm", "loudnessLufs": -14})).unwrap();
        assert_eq!((s.quality, s.format.as_str(), s.loudness_lufs), (22, "webm", Some(-14.0)));
        assert!(apply(&base, &json!({"colour": "red"})).is_err());
        assert!(apply(&base, &json!({"quality": "high"})).is_err());
        let s = from_request(&base, &json!({"settings": {"quality": 30}, "format": "mp3", "path": "x"})).unwrap();
        assert_eq!((s.quality, s.format.as_str()), (30, "mp3"));
        assert!(from_request(&base, &json!({"settings": "not json"})).is_err());
        assert!(setting_names().contains(&"audioCodec".to_string()));
    }
}
