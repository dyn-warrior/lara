//! Looking through footage: where the shots change, and writing sound out as files of its own.

use crate::ffmpeg::tool;
use crate::Result;
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// Seconds into the file where the picture changes from one shot to the next, between `from` and `to`.
/// `sensitivity` runs from 0 (only very hard cuts) to 100 (any change at all).
/// The subtitles that travel inside a file (its first subtitle stream, or failing that closed captions hidden in the picture), as .srt text.
pub fn embedded_subtitles(path: &str) -> Result<String> {
    let run = |args: Vec<String>| -> String {
        tool("ffmpeg").args(["-v", "error"]).args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default()
    };
    let mut got = run(vec!["-i".into(), path.into(), "-map".into(), "0:s:0".into(), "-f".into(), "srt".into(), "-".into()]);
    if got.trim().is_empty() {
        // Closed captions inside the picture data: FFmpeg's movie source can pull them out as a subtitle stream.
        let esc = path.replace('\\', "/").replace(':', "\\:").replace('\'', "\\'");
        got = run(vec!["-f".into(), "lavfi".into(), "-i".into(), format!("movie='{esc}'[out0+subcc]"), "-map".into(), "0:s:0".into(), "-f".into(), "srt".into(), "-".into()]);
    }
    if got.trim().is_empty() {
        return Err("There are no subtitles or captions inside this file.".to_string());
    }
    Ok(got)
}

pub fn scene_changes(path: &str, from: f64, to: f64, sensitivity: f64) -> Result<Vec<f64>> {
    let threshold = 0.6 - sensitivity.clamp(0.0, 100.0) * 0.0055;
    let out = tool("ffmpeg")
        .args(["-v", "info", "-nostats", "-ss", &format!("{from:.3}"), "-t", &format!("{:.3}", (to - from).max(0.1)), "-i", path, "-an", "-vf"])
        .arg(format!("select='gt(scene,{threshold:.3})',showinfo"))
        .args(["-f", "null", "-"])
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Lara could not start FFmpeg ({e})."))?;
    let log = String::from_utf8_lossy(&out.stderr);
    let mut found: Vec<f64> = vec![];
    for line in log.lines().filter(|l| l.contains("Parsed_showinfo")) {
        if let Some(rest) = line.split("pts_time:").nth(1) {
            if let Some(t) = rest.split_whitespace().next().and_then(|x| x.parse::<f64>().ok()) {
                found.push(from + t);
            }
        }
    }
    Ok(found)
}

/// A name that is not taken yet in `dir`.
fn free_name(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut n = 0;
    loop {
        let name = if n == 0 { format!("{stem}.{ext}") } else { format!("{stem} {n}.{ext}") };
        let p = dir.join(name);
        if !p.exists() {
            return p;
        }
        n += 1;
    }
}

/// Write the sound of a file as a WAV in `dir`. `channel` is None for both sides, or 0 / 1 for the left / right side alone.
pub fn write_sound(path: &str, dir: &str, label: &str, channel: Option<u32>) -> Result<String> {
    let dir = Path::new(dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("Lara could not make the folder {} ({e}).", dir.display()))?;
    let stem = Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "sound".into());
    let out = free_name(dir, &format!("{stem} {label}"), "wav");
    let mut cmd = tool("ffmpeg");
    cmd.args(["-y", "-v", "error", "-i", path, "-vn"]);
    if let Some(c) = channel {
        cmd.args(["-af", &format!("pan=mono|c0=c{c}")]);
    }
    cmd.args(["-acodec", "pcm_s16le"]).arg(&out);
    let status = cmd.status().map_err(|e| format!("Lara could not start FFmpeg ({e})."))?;
    if !status.success() || !out.is_file() {
        return Err(format!("\"{}\" has no sound to write.", Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
    }
    Ok(out.to_string_lossy().replace('\\', "/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::{after, before};
    use crate::ffmpeg;
    use crate::picture::Picture;
    use crate::sound::{Sounds, RATE};
    use lara_core::time::to_secs;
    use lara_core::Session;
    use serde_json::{json, Value};

    fn ffmpeg_ok(args: &[&str], out: &Path) -> bool {
        tool("ffmpeg").args(["-y", "-v", "error"]).args(args).arg(out).status().map(|s| s.success()).unwrap_or(false)
    }

    fn go(s: &mut Session, sounds: &Sounds, id: &str, p: Value) -> Value {
        let p = before(s, sounds, id, &p).unwrap_or_else(|e| panic!("{id} before: {e}"));
        let out = s.run(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"));
        after(id, &p, &out).unwrap();
        out
    }

    fn track_spans(s: &Session, name: &str) -> Vec<(f64, f64)> {
        s.project.seq.tracks.iter().find(|t| t.name == name).unwrap().clips.iter().map(|c| (to_secs(c.start), to_secs(c.end()))).collect()
    }

    #[test]
    fn real_shot_changes_are_found_and_cut_at() {
        let d = std::env::temp_dir().join("lara_scenes");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("shots.mp4");
        let ok = ffmpeg_ok(&["-f", "lavfi", "-i", "color=c=red:s=160x90:r=30:d=2", "-f", "lavfi", "-i", "color=c=blue:s=160x90:r=30:d=2", "-f", "lavfi", "-i", "color=c=green:s=160x90:r=30:d=2", "-f", "lavfi", "-i", "sine=frequency=300:d=6",
            "-filter_complex", "[0:v][1:v][2:v]concat=n=3:v=1:a=0[v]", "-map", "[v]", "-map", "3:a", "-pix_fmt", "yuv420p"], &f);
        if !ok {
            return;
        }
        let sounds = Sounds::default();
        let found = scene_changes(&f.to_string_lossy(), 0.0, 6.0, 50.0).unwrap();
        assert_eq!(found.len(), 2, "{found:?}");
        assert!((found[0] - 2.0).abs() < 0.1 && (found[1] - 4.0).abs() < 0.1, "{found:?}");
        // Only the part a clip plays is searched.
        assert_eq!(scene_changes(&f.to_string_lossy(), 2.5, 6.0, 50.0).unwrap().len(), 1);

        let mut s = Session::new("scenes");
        let m = s.run("media.add", &ffmpeg::probe(&f.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m, "at": 0.0, "mode": "insert"})).unwrap();
        let v = s.project.seq.tracks.iter().find(|t| t.name == "Video").unwrap().clips[0].id;
        let r = go(&mut s, &sounds, "clip.scene-edit-detection", json!({"clips": [v], "createSubclips": true}));
        assert_eq!(r["cuts"], 2);
        let spans = track_spans(&s, "Video");
        assert_eq!(spans.len(), 3);
        assert!((spans[0].1 - 2.0).abs() < 0.1 && (spans[1].1 - 4.0).abs() < 0.1, "{spans:?}");
        assert_eq!(track_spans(&s, "Sound").len(), 3, "the sound is cut with the picture");
        assert_eq!(s.project.media.iter().filter(|m| m.subclip_of.is_some()).count(), 3);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sound_is_written_out_whole_and_by_side_and_files_are_read_again() {
        let d = std::env::temp_dir().join("lara_extract");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("two.mp4");
        // Different tones on the left and right sides.
        let ok = ffmpeg_ok(&["-f", "lavfi", "-i", "testsrc2=s=160x90:r=30:d=3", "-f", "lavfi", "-i", "sine=frequency=300:d=3", "-f", "lavfi", "-i", "sine=frequency=900:d=3",
            "-filter_complex", "[1:a][2:a]amerge=inputs=2[a]", "-map", "0:v", "-map", "[a]", "-pix_fmt", "yuv420p", "-shortest"], &f);
        if !ok {
            return;
        }
        let sounds = Sounds::default();
        let mut s = Session::new("extract");
        let m = s.run("media.add", &ffmpeg::probe(&f.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        let r = go(&mut s, &sounds, "clip.extract-audio", json!({"items": [m]}));
        let whole = s.project.media(r["added"][0].as_u64().unwrap()).unwrap().clone();
        assert!(Path::new(&whole.path).is_file() && whole.has_audio && !whole.has_video && (to_secs(whole.duration) - 3.0).abs() < 0.1, "{whole:?}");
        let into = d.join("mono");
        let r = go(&mut s, &sounds, "clip.breakout-to-mono", json!({"items": [m], "dir": into.to_string_lossy()}));
        assert_eq!(r["added"].as_array().unwrap().len(), 2);
        let names: Vec<String> = s.project.media.iter().map(|m| m.name.clone()).collect();
        assert!(names.iter().any(|n| n.ends_with("(left)")) && names.iter().any(|n| n.ends_with("(right)")), "{names:?}");
        // Each side has one channel, and the two sides really are different tones.
        let side = |label: &str| s.project.media.iter().find(|m| m.name.ends_with(label)).unwrap().path.clone();
        let (l, rr) = (side("(left)"), side("(right)"));
        for p in [&l, &rr] {
            let o = tool("ffprobe").args(["-v", "error", "-select_streams", "a:0", "-show_entries", "stream=channels", "-of", "csv=p=0", p]).output().unwrap();
            assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "1");
        }
        let hertz = |p: &str| {
            let pcm = ffmpeg::sound(p, RATE).unwrap();
            let left: Vec<i16> = pcm.chunks(2).map(|c| c[0]).collect();
            left.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count() as f64 / 3.0 / 2.0
        };
        let (fl, fr) = (hertz(&l), hertz(&rr));
        assert!((fl - 300.0).abs() < 25.0 && (fr - 900.0).abs() < 60.0, "left {fl} Hz, right {fr} Hz");
        // A file that has no sound is refused, not made up.
        let silent = d.join("silent.mp4");
        if ffmpeg_ok(&["-f", "lavfi", "-i", "testsrc2=s=160x90:r=30:d=1", "-pix_fmt", "yuv420p"], &silent) {
            let m2 = s.run("media.add", &ffmpeg::probe(&silent.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
            let p = before(&s, &sounds, "clip.extract-audio", &json!({"items": [m2]})).unwrap();
            assert!(s.run("clip.extract-audio", &p).is_err());
        }
        // Read again after the file changed on disk: shorter now.
        let shorter = d.join("short.mp4");
        assert!(ffmpeg_ok(&["-i", &f.to_string_lossy(), "-t", "1", "-c", "copy"], &shorter));
        std::fs::copy(&shorter, &f).unwrap();
        s.run("clip.add", &json!({"media": m, "at": 0.0, "mode": "insert"})).unwrap();
        let r = go(&mut s, &sounds, "clip.update-metadata", json!({"items": [m]}));
        assert_eq!(r["updated"], 1);
        assert!((to_secs(s.project.media(m).unwrap().duration) - 1.0).abs() < 0.1);
        assert!(to_secs(s.project.seq.duration()) <= 1.1, "the clip was shortened to the new length");
        // Waves of a file that is not on the timeline are made too.
        let w = go(&mut s, &sounds, "clip.generate-audio-waveform", json!({"items": [m]}));
        assert!(w["points"].as_u64().unwrap() > 50, "{w}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_loudest_peak_of_a_clip_is_found() {
        let mut s = Session::new("peak");
        let m = s.run("media.add", &json!({"path": "tone.wav", "kind": "audio", "duration": 3.0})).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m, "at": 0.0, "mode": "overwrite"})).unwrap();
        let mut sounds = Sounds::default();
        sounds.put(m, Some(vec![8192i16; RATE as usize * 2 * 3]));
        let c = s.project.seq.tracks.iter().find(|t| t.name == "Sound").unwrap().clips[0].id;
        let r = go(&mut s, &sounds, "clip.audio-peak", json!({"clips": [c]}));
        assert!((r["peaks"][0]["peakDb"].as_f64().unwrap() + 12.04).abs() < 0.05, "{r}");
    }

    #[test]
    fn slow_motion_shows_the_nearest_frame_or_a_mix_of_two() {
        let d = std::env::temp_dir().join("lara_blend");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("ramp.mp4");
        // A grey that gets 10 brighter with every frame.
        let ok = ffmpeg_ok(&["-f", "lavfi", "-i", "color=c=black:s=64x36:r=30:d=2", "-vf", "geq=lum='N*10':cb=128:cr=128", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "0"], &f);
        if !ok {
            return;
        }
        // What the file holds, read frame by frame.
        let grey = |frame: i64| -> f64 {
            let mut r = ffmpeg::FrameReader::new(&f.to_string_lossy(), 64, 36, 30.0);
            r.frame_at(frame as f64 / 30.0)[(18 * 64 + 32) * 4] as f64
        };
        let (g3, g4) = (grey(3), grey(4));
        assert!(g4 > g3 + 5.0, "{g3} {g4}");
        let mut s = Session::new("blend");
        let m = s.run("media.add", &ffmpeg::probe(&f.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m, "at": 0.0, "mode": "insert"})).unwrap();
        let v = s.project.seq.tracks.iter().find(|t| t.name == "Video").unwrap().clips[0].id;
        s.run("clip.speed", &json!({"clips": [v], "speed": 0.5})).unwrap();
        s.project.seq.width = 64;
        s.project.seq.height = 36;
        let mut pic = Picture::new(64, 36);
        let centre = |pic: &mut Picture, p: &lara_core::model::Project, frame: i64| -> f64 {
            let px = pic.frame(p, p.seq.fps.time_of(frame)).to_vec();
            let i = (18 * 64 + 32) * 4;
            px[i] as f64
        };
        // At speed 0.5, timeline frame 7 shows file frame 3.5. Sampling shows frame 3, mixing shows about half a step more.
        let sampled = centre(&mut pic, &s.project, 7);
        s.run("clip.time-interpolation.frame-blending", &json!({"clips": [v]})).unwrap();
        let blended = centre(&mut pic, &s.project, 7);
        let whole = centre(&mut pic, &s.project, 6);
        // At speed 0.5, timeline frame 7 shows file frame 3.5: sampling shows one of the two, blending shows their average.
        assert!((sampled - g3).abs() < 1.5 || (sampled - g4).abs() < 1.5, "sampled {sampled} from {g3} and {g4}");
        assert!((blended - (g3 + g4) / 2.0).abs() < 2.0, "blended {blended}, wanted about {}", (g3 + g4) / 2.0);
        // On a whole frame there is nothing to mix: timeline frame 6 is file frame 3.
        assert!((whole - g3).abs() < 1.5, "whole {whole} from {g3}");
        // A held frame stays put while the clip plays on.
        s.run("clip.frame-hold", &json!({"clips": [v], "time": 0.2})).unwrap();
        let (a, b) = (centre(&mut pic, &s.project, 0), centre(&mut pic, &s.project, 40));
        assert!((a - b).abs() < 1.0 && (a - g3).abs() < 1.5, "held: {a} then {b}, wanted {g3}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
