//! Writing the finished video (or sound, or pictures) to a file.

use crate::ffmpeg::tool;
use crate::picture::Picture;
use crate::sound::{mix, Sounds, RATE};
use crate::Result;
use lara_core::exporting::ExportSettings;
use lara_core::model::Project;
use lara_core::time::{to_secs, Tick};
use serde_json::{json, Value};
use std::io::Write;
use std::process::Stdio;

#[derive(Clone, Copy, PartialEq)]
pub enum Sort {
    /// Picture and sound in one file.
    Movie,
    /// Picture only.
    Silent,
    /// Sound only.
    Sound,
    /// One picture file per frame.
    Frames,
}

pub struct Format {
    pub id: &'static str,
    pub title: &'static str,
    pub ext: &'static str,
    pub sort: Sort,
    /// FFmpeg settings for the picture. "{q}" is replaced by the quality number.
    pub video: &'static [&'static str],
    pub audio: &'static [&'static str],
}

const AAC: &[&str] = &["-c:a", "aac", "-b:a", "192k"];
const PCM: &[&str] = &["-c:a", "pcm_s16le"];

pub static FORMATS: &[Format] = &[
    Format { id: "mp4", title: "MP4 video (H.264) - plays everywhere", ext: "mp4", sort: Sort::Movie, video: &["-c:v", "libx264", "-preset", "medium", "-crf", "{q}", "-pix_fmt", "yuv420p", "-movflags", "+faststart"], audio: AAC },
    Format { id: "mp4-hevc", title: "MP4 video (H.265) - smaller files", ext: "mp4", sort: Sort::Movie, video: &["-c:v", "libx265", "-preset", "medium", "-crf", "{q}", "-pix_fmt", "yuv420p", "-tag:v", "hvc1", "-movflags", "+faststart"], audio: AAC },
    Format { id: "mp4-av1", title: "MP4 video (AV1) - smallest files", ext: "mp4", sort: Sort::Movie, video: &["-c:v", "libsvtav1", "-preset", "8", "-crf", "{q}", "-pix_fmt", "yuv420p", "-movflags", "+faststart"], audio: AAC },
    Format { id: "webm", title: "WebM video (VP9) - for websites", ext: "webm", sort: Sort::Movie, video: &["-c:v", "libvpx-vp9", "-crf", "{q}", "-b:v", "0", "-pix_fmt", "yuv420p", "-row-mt", "1"], audio: &["-c:a", "libopus", "-b:a", "160k"] },
    Format { id: "prores", title: "ProRes 422 HQ - for more editing", ext: "mov", sort: Sort::Movie, video: &["-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le"], audio: PCM },
    Format { id: "prores-4444", title: "ProRes 4444 - best quality", ext: "mov", sort: Sort::Movie, video: &["-c:v", "prores_ks", "-profile:v", "4", "-pix_fmt", "yuv444p10le"], audio: PCM },
    Format { id: "dnxhr", title: "DNxHR HQ - for more editing", ext: "mov", sort: Sort::Movie, video: &["-c:v", "dnxhd", "-profile:v", "dnxhr_hq", "-pix_fmt", "yuv422p"], audio: PCM },
    Format { id: "mjpeg", title: "Motion JPEG", ext: "mov", sort: Sort::Movie, video: &["-c:v", "mjpeg", "-q:v", "3", "-pix_fmt", "yuvj422p"], audio: PCM },
    Format { id: "mxf", title: "MXF (OP1a) - for broadcast", ext: "mxf", sort: Sort::Movie, video: &["-c:v", "dnxhd", "-profile:v", "dnxhr_hq", "-pix_fmt", "yuv422p"], audio: PCM },
    Format { id: "gif", title: "Animated GIF", ext: "gif", sort: Sort::Silent, video: &["-filter_complex", "[0:v]fps=15,split[a][b];[a]palettegen[p];[b][p]paletteuse"], audio: &[] },
    Format { id: "png", title: "PNG pictures, one per frame", ext: "png", sort: Sort::Frames, video: &[], audio: &[] },
    Format { id: "jpg", title: "JPEG pictures, one per frame", ext: "jpg", sort: Sort::Frames, video: &["-q:v", "2"], audio: &[] },
    Format { id: "tiff", title: "TIFF pictures, one per frame", ext: "tiff", sort: Sort::Frames, video: &[], audio: &[] },
    Format { id: "bmp", title: "BMP pictures, one per frame", ext: "bmp", sort: Sort::Frames, video: &[], audio: &[] },
    Format { id: "tga", title: "TGA pictures, one per frame", ext: "tga", sort: Sort::Frames, video: &[], audio: &[] },
    Format { id: "dpx", title: "DPX pictures, one per frame", ext: "dpx", sort: Sort::Frames, video: &["-pix_fmt", "rgb48le"], audio: &[] },
    Format { id: "exr", title: "EXR pictures, one per frame", ext: "exr", sort: Sort::Frames, video: &["-pix_fmt", "gbrpf32le"], audio: &[] },
    Format { id: "wav", title: "WAV sound", ext: "wav", sort: Sort::Sound, video: &[], audio: PCM },
    Format { id: "aiff", title: "AIFF sound", ext: "aiff", sort: Sort::Sound, video: &[], audio: &["-c:a", "pcm_s16be"] },
    Format { id: "mp3", title: "MP3 sound", ext: "mp3", sort: Sort::Sound, video: &[], audio: &["-c:a", "libmp3lame", "-b:a", "256k"] },
    Format { id: "m4a", title: "AAC sound", ext: "m4a", sort: Sort::Sound, video: &[], audio: &["-c:a", "aac", "-b:a", "256k"] },
    Format { id: "flac", title: "FLAC sound", ext: "flac", sort: Sort::Sound, video: &[], audio: &["-c:a", "flac"] },
];

pub fn formats() -> Value {
    json!({
        "formats": FORMATS.iter().map(|f| json!({"id": f.id, "title": f.title, "ext": f.ext,
            "sort": match f.sort { Sort::Movie => "movie", Sort::Silent => "silent", Sort::Sound => "sound", Sort::Frames => "frames" }})).collect::<Vec<_>>(),
        "presets": lara_core::exporting::BUILTIN.iter().map(|b| {
            let mut s = ExportSettings::default();
            (b.set)(&mut s);
            json!({"id": b.id, "title": b.title, "help": b.help, "category": b.category, "tags": b.tags, "format": s.format, "settings": s})
        }).collect::<Vec<_>>(),
    })
}

/// What to write and where, once the settings have been checked against the project.
pub struct Job {
    pub path: String,
    pub settings: ExportSettings,
    pub from: Tick,
    pub to: Tick,
}

impl Job {
    /// Check the settings against the project and work out the file name and the part to write.
    pub fn new(project: &Project, settings: ExportSettings, path: &str) -> Result<Job> {
        let seq = &project.seq;
        let r = lara_core::exporting::resolve(&settings, project, path, (seq.mark_in, seq.mark_out), (seq.work_in, seq.work_out))?;
        Ok(Job { path: r.path, settings, from: r.from, to: r.to })
    }

    pub fn from_preset(project: &Project, preset: &str, path: &str) -> Result<Job> {
        let s = lara_core::exporting::builtin(preset).ok_or_else(|| format!("There is no export choice called \"{preset}\"."))?;
        Job::new(project, s, path)
    }
}

fn even(x: f64) -> u32 {
    (((x / 2.0).round() as u32) * 2).max(2)
}

fn write_wav(path: &std::path::Path, samples: &[f32]) -> std::io::Result<()> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    let bytes = (samples.len() * 2) as u32;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + bytes).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&RATE.to_le_bytes())?;
    f.write_all(&(RATE * 4).to_le_bytes())?;
    f.write_all(&4u16.to_le_bytes())?;
    f.write_all(&16u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&bytes.to_le_bytes())?;
    for s in samples {
        f.write_all(&((s * 32767.0) as i16).to_le_bytes())?;
    }
    f.flush()
}

/// The graphics card's encoder for a family, when there is one that really works.
pub fn hardware_encoder(family: &str) -> Option<&'static str> {
    use std::sync::OnceLock;
    static FOUND: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    let found = FOUND.get_or_init(|| {
        let listed = tool("ffmpeg").args(["-hide_banner", "-encoders"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        let mut ok = vec![];
        for (fam, names) in [("h264", ["h264_nvenc", "h264_qsv", "h264_amf", "h264_videotoolbox"]), ("hevc", ["hevc_nvenc", "hevc_qsv", "hevc_amf", "hevc_videotoolbox"])] {
            for n in names {
                if !listed.contains(n) {
                    continue;
                }
                // Listed is not the same as usable: try one small picture.
                let works = tool("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", "color=c=black:s=256x256:d=0.1", "-frames:v", "1", "-c:v", n, "-f", "null", "-"]).output().map_or(false, |o| o.status.success());
                if works {
                    ok.push((fam, n));
                    break;
                }
            }
        }
        ok
    });
    found.iter().find(|(f, _)| *f == family).map(|(_, n)| *n)
}

/// The FFmpeg picture settings for a format and the person's choices.
fn picture_args(format: &Format, info: &lara_core::exporting::FormatInfo, s: &ExportSettings) -> Vec<String> {
    let q = s.quality.to_string();
    let mut args: Vec<String> = format.video.iter().map(|a| if *a == "{q}" { q.clone() } else { a.to_string() }).collect();
    let set = |args: &mut Vec<String>, key: &str, value: &str| {
        match args.iter().position(|a| a == key) {
            Some(i) if i + 1 < args.len() => args[i + 1] = value.to_string(),
            _ => args.extend([key.to_string(), value.to_string()]),
        }
    };
    // A graphics card does the picture, when asked and when there is one.
    let hardware = if s.hardware == "auto" { hardware_encoder(info.family) } else { None };
    if let Some(enc) = hardware {
        // Apple's encoder counts quality the other way: 1 to 100, higher is better.
        let apple = (100 - 2 * s.quality as i64).clamp(1, 100).to_string();
        let quality_args: Vec<&str> = if enc.ends_with("videotoolbox") { vec!["-q:v", &apple] } else if enc.ends_with("nvenc") { vec!["-preset", "p5", "-cq", &q] } else if enc.ends_with("qsv") { vec!["-global_quality", &q] } else { vec!["-quality", "quality", "-rc", "cqp", "-qp_i", &q, "-qp_p", &q] };
        let keep: Vec<String> = args.iter().skip_while(|a| *a != "-pix_fmt").take(2).cloned().chain(args.iter().skip_while(|a| *a != "-movflags").take(2).cloned()).chain(args.iter().skip_while(|a| *a != "-tag:v").take(2).cloned()).collect();
        args = vec!["-c:v".into(), enc.into()];
        args.extend(quality_args.iter().map(|x| x.to_string()));
        args.extend(keep);
    }
    if s.bitrate_kbps > 0 || s.bitrate_mode != "crf" {
        // Bits a second instead of a quality number.
        for key in ["-crf", "-cq", "-global_quality", "-q:v"] {
            if let Some(i) = args.iter().position(|a| a == key) {
                args.drain(i..(i + 2).min(args.len()));
            }
        }
        if let Some(i) = args.iter().position(|a| a == "-b:v") {
            args.drain(i..(i + 2).min(args.len()));
        }
        let k = s.bitrate_kbps;
        args.extend(["-b:v".to_string(), format!("{k}k")]);
        if s.bitrate_mode == "cbr" {
            args.extend(["-minrate".into(), format!("{k}k"), "-maxrate".into(), format!("{k}k"), "-bufsize".into(), format!("{}k", k * 2)]);
        }
    }
    match info.family {
        "prores" if !s.prores_profile.is_empty() => {
            let n = ["proxy", "lt", "standard", "hq", "4444", "4444xq"].iter().position(|p| *p == s.prores_profile).unwrap_or(3);
            set(&mut args, "-profile:v", &n.to_string());
            set(&mut args, "-pix_fmt", if n >= 4 { "yuv444p10le" } else { "yuv422p10le" });
        }
        "dnx" if !s.dnx_profile.is_empty() => {
            set(&mut args, "-profile:v", &format!("dnxhr_{}", s.dnx_profile));
            set(&mut args, "-pix_fmt", if s.dnx_profile == "hqx" { "yuv422p10le" } else { "yuv422p" });
        }
        "h264" if !s.h264_profile.is_empty() && hardware.is_none() => {
            args.extend(["-profile:v".to_string(), s.h264_profile.clone()]);
            if s.h264_profile == "high10" {
                set(&mut args, "-pix_fmt", "yuv420p10le");
            }
        }
        _ => {}
    }
    args
}

fn sound_args(format: &Format, info: &lara_core::exporting::FormatInfo, s: &ExportSettings) -> Vec<String> {
    let chosen: Option<Vec<&str>> = match (s.audio_codec.as_str(), info.sort) {
        ("aac", "movie") => Some(vec!["-c:a", "aac", "-b:a", "192k"]),
        ("flac", "movie") => Some(vec!["-c:a", "flac", "-strict", "-2"]),
        ("pcm", "movie") => Some(vec!["-c:a", "pcm_s16le"]),
        _ => None,
    };
    chosen.map_or_else(|| format.audio.iter().map(|a| a.to_string()).collect(), |c| c.iter().map(|a| a.to_string()).collect())
}

fn unique_name() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::SeqCst)
}

/// The captions that show during the written part, with times counted from its start.
fn captions_for(project: &Project, from: Tick, to: Tick) -> Option<lara_core::model::CaptionTrack> {
    let track = project.seq.captions.iter().find(|t| t.enabled && !t.captions.is_empty())?;
    let mut t = track.clone();
    t.captions = track.captions.iter().filter(|c| c.end > from && c.start < to).map(|c| {
        let mut x = c.clone();
        x.start = (c.start - from).max(0);
        x.end = (c.end.min(to) - from).max(0);
        x
    }).collect();
    (!t.captions.is_empty()).then_some(t)
}

/// Write the project to a file. `progress` gets 0 to 1 and returns false to stop early.
pub fn export(project: &Project, job: &Job, progress: &mut dyn FnMut(f64) -> bool) -> Result<()> {
    let s = &job.settings;
    let format = FORMATS.iter().find(|f| f.id == s.format).ok_or_else(|| format!("Lara cannot export \"{}\" files.", s.format))?;
    let info = lara_core::exporting::format(&s.format).ok_or_else(|| format!("Lara cannot export \"{}\" files.", s.format))?;
    let seq = &project.seq;
    let fps = if s.fps > 0.0 { lara_core::commands::fps_from(s.fps) } else { seq.fps };
    let (from, to) = (job.from.max(0), job.to);
    let frames = fps.frame_of(to) - fps.frame_of(from);
    if frames <= 0 {
        return Err("There is nothing on the timeline to export yet.".into());
    }
    let (out_w, out_h) = lara_core::exporting::size_of(s, project);
    // Draw at a size that covers the output, then let FFmpeg trim the overhang.
    let k = (out_w as f64 / seq.width as f64).max(out_h as f64 / seq.height as f64);
    let (draw_w, draw_h) = (even(seq.width as f64 * k).max(out_w), even(seq.height as f64 * k).max(out_h));

    let with_picture = format.sort != Sort::Sound;
    // Sound first, into a temporary file FFmpeg reads alongside the picture.
    let wav = std::env::temp_dir().join(format!("lara-export-{}-{}.wav", std::process::id(), unique_name()));
    let with_sound = s.audio && (format.sort == Sort::Movie || format.sort == Sort::Sound);
    if with_sound {
        let mut sounds = Sounds::default();
        // The sound of multicam clips is played from tracks made for it.
        let heard = lara_core::multicam::with_sound(project);
        let project = heard.as_ref().unwrap_or(project);
        sounds.load_all(project);
        let mut samples = vec![0f32; (to_secs(to - from) * RATE as f64).round() as usize * 2];
        mix(project, &sounds.bank, to_secs(from), RATE, &mut samples);
        if let Some(target) = s.loudness_lufs {
            samples = normalise(samples, target);
        }
        write_wav(&wav, &samples).map_err(|e| format!("Lara could not write a temporary sound file ({e})."))?;
    }

    let target = if format.sort == Sort::Frames {
        let stem = job.path.rsplit_once('.').map_or(job.path.as_str(), |(a, _)| a);
        format!("{stem}_%05d.{}", format.ext)
    } else {
        job.path.clone()
    };
    let rate = format!("{}/{}", fps.num, fps.den);
    let size = format!("{draw_w}x{draw_h}");
    let mut cmd = tool("ffmpeg");
    cmd.args(["-y", "-v", "error"]);
    if with_picture {
        cmd.args(["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-r", &rate, "-i", "-"]);
    }
    if with_sound {
        cmd.arg("-i").arg(&wav);
    }
    if with_picture {
        if (draw_w, draw_h) != (out_w, out_h) && !format.video.contains(&"-filter_complex") {
            cmd.args(["-vf", &format!("crop={out_w}:{out_h}")]);
        }
        let mut args = picture_args(format, info, s);
        if format.id == "gif" {
            // The animated picture runs at the rate asked for.
            let rate = if s.fps > 0.0 { s.fps } else { 15.0 };
            args = vec!["-filter_complex".into(), format!("[0:v]fps={rate},split[a][b];[a]palettegen[p];[b][p]paletteuse")];
        }
        cmd.args(&args);
    }
    if with_sound {
        cmd.args(sound_args(format, info, s));
    }
    if format.id == "mxf" {
        cmd.args(["-f", "mxf"]);
    }
    cmd.arg(&target).stdin(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("Lara could not start FFmpeg to write the file ({e})."))?;

    let mut stopped = false;
    if with_picture {
        let mut pipe = child.stdin.take().unwrap();
        let mut picture = Picture::new(draw_w, draw_h);
        picture.captions = s.burn_captions;
        let first = fps.frame_of(from);
        for f in 0..frames {
            let pixels = picture.frame(project, fps.time_of(first + f));
            if pipe.write_all(pixels).is_err() {
                break; // FFmpeg stopped; its message is reported below.
            }
            if !progress((f + 1) as f64 / frames as f64) {
                stopped = true;
                break;
            }
        }
    }
    if stopped {
        let _ = child.kill();
    }
    let done = child.wait_with_output().map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&wav);
    if stopped {
        let _ = std::fs::remove_file(&job.path);
        return Err("Export stopped.".into());
    }
    if !done.status.success() {
        let why = String::from_utf8_lossy(&done.stderr);
        let why = why.lines().last().unwrap_or("no reason given").to_string();
        return Err(format!("The export did not finish. FFmpeg said: {why}"));
    }
    // A separate file of the words, when asked for.
    if !s.caption_sidecar.is_empty() && format.sort != Sort::Sound {
        if let Some(t) = captions_for(project, from, to) {
            let text = if s.caption_sidecar == "vtt" { lara_core::commands::captions::to_vtt(&t) } else { lara_core::commands::captions::to_srt(&t) };
            let stem = job.path.rsplit_once('.').map_or(job.path.as_str(), |(a, _)| a);
            std::fs::write(format!("{stem}.{}", s.caption_sidecar), text).map_err(|e| format!("The video was written, but Lara could not write the caption file ({e})."))?;
        }
    }
    progress(1.0);
    Ok(())
}

/// Make the sound as loud as the target (integrated loudness, LUFS) without going over the top.
pub fn normalise(mut samples: Vec<f32>, target: f64) -> Vec<f32> {
    let pcm: Vec<i16> = samples.iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
    let l = crate::analysis::measure(&pcm);
    if l.lufs <= -69.0 {
        return samples;
    }
    let mut gain_db = (target - l.lufs).clamp(-30.0, 30.0);
    // Leave a little room below the highest possible level.
    let room = -1.0 - l.peak_db;
    if gain_db > room {
        gain_db = room;
    }
    let g = 10f32.powf(gain_db as f32 / 20.0);
    samples.iter_mut().for_each(|v| *v *= g);
    samples
}

#[cfg(test)]
mod settings_tests {
    use super::*;
    use crate::ffmpeg;
    use lara_core::Session;
    use serde_json::json;

    fn setup(name: &str) -> Option<(std::path::PathBuf, Session)> {
        let d = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("src.mp4");
        let ok = ffmpeg::tool("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=3", "-f", "lavfi", "-i", "sine=frequency=440:d=3", "-shortest", "-pix_fmt", "yuv420p"]).arg(&f).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            return None;
        }
        let mut s = Session::new("Settings");
        let m = s.run("media.add", &ffmpeg::probe(&f.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m, "at": 0.0, "mode": "insert"})).unwrap();
        Some((d, s))
    }

    fn write(s: &Session, preset: &str, path: &str, changes: serde_json::Value) -> std::result::Result<Job, String> {
        let base = lara_core::exporting::builtin(preset).unwrap();
        let settings = lara_core::exporting::apply(&base, &changes)?;
        let job = Job::new(&s.project, settings, path)?;
        export(&s.project, &job, &mut |_| true)?;
        Ok(job)
    }

    fn stream(path: &str, entry: &str) -> serde_json::Value {
        let o = ffmpeg::tool("ffprobe").args(["-v", "error", "-print_format", "json", "-show_streams", "-show_format", path]).output().unwrap();
        let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
        let _ = entry;
        v
    }

    fn loudness(path: &str) -> f64 {
        let pcm = ffmpeg::sound(path, crate::sound::RATE).unwrap();
        crate::analysis::measure(&pcm).lufs
    }

    #[test]
    fn size_rate_range_and_sound_settings_change_the_file() {
        let Some((d, s)) = setup("lara_export_a") else { return };
        let out = |n: &str| d.join(n).to_string_lossy().to_string();
        // Rate, size and a part of the film.
        let j = write(&s, "youtube", &out("a"), json!({"fps": 24, "width": 160, "height": 90, "range": "custom", "startSeconds": 0.5, "endSeconds": 2.5})).unwrap();
        let v = stream(&j.path, "");
        let video = &v["streams"][0];
        assert_eq!((video["width"].as_u64(), video["height"].as_u64()), (Some(160), Some(90)));
        assert_eq!(video["r_frame_rate"], "24/1");
        assert!((v["format"]["duration"].as_str().unwrap().parse::<f64>().unwrap() - 2.0).abs() < 0.15, "{}", v["format"]["duration"]);
        // No sound at all.
        let j = write(&s, "youtube", &out("silent"), json!({"audio": false})).unwrap();
        assert_eq!(stream(&j.path, "")["streams"].as_array().unwrap().len(), 1);
        // A different sound codec in a movie file.
        let j = write(&s, "best", &out("pcm"), json!({"audioCodec": "aac"})).unwrap();
        assert!(stream(&j.path, "")["streams"].as_array().unwrap().iter().any(|x| x["codec_name"] == "aac"));
        assert!(write(&s, "youtube", &out("bad"), json!({"audioCodec": "pcm"})).is_err());
        // Half the size.
        let j = write(&s, "youtube", &out("half"), json!({"scale": 0.5})).unwrap();
        assert_eq!(stream(&j.path, "")["streams"][0]["width"], 960, "half of the project's 1920");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_target_loudness_is_reached_and_profiles_and_bitrates_are_used() {
        let Some((d, s)) = setup("lara_export_b") else { return };
        let out = |n: &str| d.join(n).to_string_lossy().to_string();
        let plain = write(&s, "wav", &out("plain"), json!({})).unwrap();
        let before = loudness(&plain.path);
        let loud = write(&s, "wav", &out("loud"), json!({"loudnessLufs": -18.0})).unwrap();
        let after = loudness(&loud.path);
        assert!((after - (-18.0)).abs() < 1.0, "from {before:.1} to {after:.1} LUFS, wanted -18");
        let quiet = write(&s, "wav", &out("quiet"), json!({"loudnessLufs": -40.0})).unwrap();
        assert!((loudness(&quiet.path) - (-40.0)).abs() < 1.0);
        // A profile.
        let j = write(&s, "youtube", &out("main"), json!({"h264Profile": "main"})).unwrap();
        assert_eq!(stream(&j.path, "")["streams"][0]["profile"], "Main");
        let j = write(&s, "best", &out("proxy"), json!({"proresProfile": "proxy"})).unwrap();
        assert_eq!(stream(&j.path, "")["streams"][0]["profile"], "Proxy");
        let j = write(&s, "best", &out("hq"), json!({})).unwrap();
        assert_eq!(stream(&j.path, "")["streams"][0]["profile"], "HQ");
        let j = write(&s, "best", &out("4444"), json!({"proresProfile": "4444"})).unwrap();
        assert!(stream(&j.path, "")["streams"][0]["pix_fmt"].as_str().unwrap().starts_with("yuv444p"));
        // A bit rate instead of a quality number: the file comes out near it.
        let j = write(&s, "youtube", &out("cbr"), json!({"bitrateMode": "cbr", "bitrateKbps": 800, "audio": false})).unwrap();
        let rate: f64 = stream(&j.path, "")["format"]["bit_rate"].as_str().unwrap().parse().unwrap();
        assert!(rate > 500_000.0 && rate < 1_300_000.0, "{rate}");
        let j = write(&s, "youtube", &out("crf"), json!({"audio": false})).unwrap();
        let rate2: f64 = stream(&j.path, "")["format"]["bit_rate"].as_str().unwrap().parse().unwrap();
        assert!(rate2 != rate);
        // Using the graphics card when asked: it works whether or not there is one.
        let j = write(&s, "youtube", &out("hw"), json!({"hardware": "auto"})).unwrap();
        assert_eq!(stream(&j.path, "")["streams"][0]["width"], 1920);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn captions_are_burned_in_left_out_or_written_to_their_own_file() {
        let Some((d, mut s)) = setup("lara_export_c") else { return };
        let out = |n: &str| d.join(n).to_string_lossy().to_string();
        let t = s.run("captions.new-track", &json!({"name": "English", "language": "en"})).unwrap()["track"].as_u64().unwrap();
        s.run("captions.add", &json!({"track": t, "text": "HELLO", "seconds": 1.0, "durationSeconds": 1.5})).unwrap();
        let frame = |path: &str| ffmpeg::tool("ffmpeg").args(["-v", "error", "-ss", "1.5", "-i", path, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]).output().unwrap().stdout;
        let with = write(&s, "youtube", &out("with"), json!({})).unwrap();
        let without = write(&s, "youtube", &out("without"), json!({"burnCaptions": false, "captionSidecar": "srt"})).unwrap();
        let (a, b) = (frame(&with.path), frame(&without.path));
        assert_eq!(a.len(), b.len());
        let differing = a.chunks_exact(3).zip(b.chunks_exact(3)).filter(|(x, y)| (0..3).any(|k| (x[k] as i32 - y[k] as i32).abs() > 40)).count();
        assert!(differing > 5000, "the words are in one picture and not the other: {differing} pixels differ");
        let srt = std::fs::read_to_string(out("without.srt")).unwrap();
        assert!(srt.contains("00:00:01,000 --> 00:00:02,500") && srt.contains("HELLO"), "{srt}");
        // A part of the film shifts the times, and the web format is written for vtt.
        let part = write(&s, "youtube", &out("part"), json!({"range": "custom", "startSeconds": 0.5, "endSeconds": 3.0, "captionSidecar": "vtt"})).unwrap();
        let vtt = std::fs::read_to_string(out("part.vtt")).unwrap();
        assert!(vtt.starts_with("WEBVTT") && vtt.contains("00:00:00.500 --> 00:00:02.000"), "{vtt}");
        let _ = part;
        // Sound files have no words to write.
        write(&s, "wav", &out("sound"), json!({"captionSidecar": "srt"})).unwrap();
        assert!(!std::path::Path::new(&out("sound.srt")).exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
