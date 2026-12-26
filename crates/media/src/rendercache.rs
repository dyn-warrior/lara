//! Drawing stretches of the timeline into files ahead of time (the render cache), and throwing them away.

use crate::ffmpeg::tool;
use crate::picture::Picture;
use crate::sound::{graph, Bank, Want, RATE};
use crate::Result;
use lara_core::model::Project;
use lara_core::time::{to_secs, Tick};
use serde_json::{json, Value};
use std::io::Write;
use std::process::Stdio;

/// Draw the stretch of picture from `from` to `to` into an H.264 file at `w` x `h`. `progress` gets 0 to 1 and says whether to go on.
pub fn render_video(project: &Project, from: Tick, to: Tick, w: u32, h: u32, out: &str, progress: &mut dyn FnMut(f64) -> bool) -> Result<()> {
    let fps = project.seq.fps;
    let (first, last) = (fps.frame_of(from), fps.frame_of(to - 1));
    let frames = (last - first + 1).max(1);
    let rate = format!("{}/{}", fps.num, fps.den);
    let mut child = tool("ffmpeg")
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-framerate", &rate, "-i", "-"])
        .args(["-an", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "16", "-pix_fmt", "yuv420p", "-movflags", "+faststart"])
        .arg(out)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Lara could not start FFmpeg to write the rendered file ({e})."))?;
    let mut pipe = child.stdin.take().unwrap();
    // Captions are laid over the finished picture when playing, so they are not drawn in.
    let mut pic = Picture::new(w, h);
    pic.captions = false;
    let mut stopped = false;
    for f in 0..frames {
        let pixels = pic.frame(project, fps.time_of(first + f));
        if pipe.write_all(pixels).is_err() {
            break;
        }
        if !progress((f + 1) as f64 / frames as f64) {
            stopped = true;
            break;
        }
    }
    drop(pipe);
    if stopped {
        let _ = child.kill();
    }
    let done = child.wait_with_output().map_err(|e| e.to_string())?;
    if stopped {
        let _ = std::fs::remove_file(out);
        return Err("Rendering stopped.".into());
    }
    if !done.status.success() {
        let why = String::from_utf8_lossy(&done.stderr);
        return Err(format!("The rendered file was not finished. FFmpeg said: {}", why.lines().last().unwrap_or("no reason given")));
    }
    Ok(())
}

/// Mix the sound from `from` to `to` into a .wav file.
pub fn render_audio(project: &Project, bank: &Bank, from: Tick, to: Tick, out: &str, progress: &mut dyn FnMut(f64) -> bool) -> Result<()> {
    let (a, b) = (to_secs(from), to_secs(to));
    let mut child = tool("ffmpeg")
        .args(["-y", "-v", "error", "-f", "f32le", "-ar", &RATE.to_string(), "-ac", "2", "-i", "-", "-c:a", "pcm_s16le"])
        .arg(out)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Lara could not start FFmpeg to write the rendered sound ({e})."))?;
    let mut pipe = child.stdin.take().unwrap();
    let mut at = a;
    let mut stopped = false;
    while at < b - 1e-9 {
        let secs = (b - at).min(10.0);
        let frames = (secs * RATE as f64).round() as usize;
        let mix = graph(project, bank, at, RATE, frames, Want::Output);
        let bytes: Vec<u8> = mix.iter().flat_map(|v| v.to_le_bytes()).collect();
        if pipe.write_all(&bytes).is_err() {
            break;
        }
        at += secs;
        if !progress(((at - a) / (b - a)).min(1.0)) {
            stopped = true;
            break;
        }
    }
    drop(pipe);
    if stopped {
        let _ = child.kill();
    }
    let done = child.wait_with_output().map_err(|e| e.to_string())?;
    if stopped {
        let _ = std::fs::remove_file(out);
        return Err("Rendering stopped.".into());
    }
    if !done.status.success() {
        return Err("The rendered sound was not finished.".into());
    }
    Ok(())
}

/// Do everything a render command planned. Returns the `made` list to hand back to the command.
/// `progress` gets (which one, how many, how far through it) and says whether to go on.
pub fn run_plan(project: &Project, bank: &Bank, result: &Value, default_dir: &str, progress: &mut dyn FnMut(usize, usize, f64) -> bool) -> Result<Vec<Value>> {
    let plan = result["plan"].as_array().cloned().unwrap_or_default();
    let dir = result["dir"].as_str().map(str::to_string).unwrap_or_else(|| default_dir.to_string());
    std::fs::create_dir_all(&dir).map_err(|e| format!("Lara could not make the folder for rendered files ({e})."))?;
    let mut made = vec![];
    let total = plan.len();
    for (n, item) in plan.iter().enumerate() {
        let kind = item["kind"].as_str().unwrap_or("video");
        let (from, to) = (item["start"].as_i64().unwrap_or(0), item["end"].as_i64().unwrap_or(0));
        let sig = item["signature"].as_str().unwrap_or("0");
        let (w, h) = (item["width"].as_u64().unwrap_or(0) as u32, item["height"].as_u64().unwrap_or(0) as u32);
        let ext = if kind == "audio" { "wav" } else { "mp4" };
        let file = format!("{dir}/{kind}_{}_{from}.{ext}", &sig[..sig.len().min(10)]);
        let mut report = |f: f64| progress(n, total, f);
        if kind == "audio" {
            render_audio(project, bank, from, to, &file, &mut report)?;
        } else {
            render_video(project, from, to, w.max(2), h.max(2), &file, &mut report)?;
        }
        made.push(json!({ "kind": kind, "start": from, "end": to, "signature": sig, "file": file, "width": w, "height": h }));
    }
    Ok(made)
}

/// Remove rendered files. Files that are already gone are fine.
pub fn delete_files(files: &[String]) -> usize {
    files.iter().filter(|f| !f.is_empty() && std::fs::remove_file(f).is_ok()).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffmpeg;
    use crate::sound::Sounds;
    use lara_core::time::secs;
    use lara_core::Session;

    fn make(out: &std::path::Path, args: &[&str]) -> bool {
        ffmpeg::tool("ffmpeg").args(["-y", "-v", "error"]).args(args).arg(out).status().map(|s| s.success()).unwrap_or(false)
    }

    fn setup(name: &str) -> Option<(Session, u64, std::path::PathBuf)> {
        let d = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("v.mp4");
        if !make(&f, &["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=3", "-f", "lavfi", "-i", "sine=frequency=330:d=3", "-pix_fmt", "yuv420p"]) {
            return None;
        }
        let mut s = Session::new("rc");
        s.run("project.settings", &json!({"width": 320, "height": 180, "fps": 30})).ok();
        let m = s.run("media.add", &ffmpeg::probe(&f.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m, "at": 0.0, "mode": "overwrite"})).unwrap();
        s.run("clip.add", &json!({"media": m})).unwrap();
        let c = s.project.seq.tracks.iter().find(|t| t.name == "Video").unwrap().clips[0].id;
        Some((s, c, d))
    }

    fn go(s: &mut Session, id: &str, p: Value) -> Value {
        let p = crate::bridge::before(s, &Sounds::default(), id, &p).unwrap();
        let out = s.run(id, &p).unwrap();
        crate::bridge::after(id, &p, &out).unwrap();
        out
    }

    /// Plan, draw and attach, as the app does.
    fn render(s: &mut Session, id: &str, dir: &std::path::Path, bank: &Bank) -> Value {
        let plan = go(s, id, json!({"cacheDir": dir.to_string_lossy().replace('\\', "/")}));
        let made = run_plan(&s.project, bank, &plan, &dir.to_string_lossy(), &mut |_, _, _| true).unwrap();
        s.run(id, &json!({"made": made})).unwrap()
    }

    fn mean_err(a: &[u8], b: &[u8]) -> f32 {
        a.chunks_exact(4).zip(b.chunks_exact(4)).map(|(p, q)| (0..3).map(|c| (p[c] as f32 - q[c] as f32).abs()).sum::<f32>() / 3.0).sum::<f32>() / (a.len() / 4) as f32
    }

    #[test]
    fn rendering_effects_makes_a_file_that_plays_in_place_of_the_slow_drawing_until_something_changes() {
        let Some((mut s, c, d)) = setup("lara_rc1") else { return };
        let bank = Bank::default();
        // Nothing to render yet: both clips are plain.
        let none = go(&mut s, "sequence.render-effects-in-to-out", json!({}));
        assert!(none["plan"].as_array().unwrap().is_empty(), "{none}");
        s.run("effect.add", &json!({"clips": [c], "kind": "gaussian_blur"})).unwrap();
        let bar = s.run("sequence.render-bar", &json!({})).unwrap();
        assert_eq!(bar["segments"][0]["state"], "needs");
        assert_eq!(bar["segments"][1]["state"], "plain");
        // Only the clip with the effect is drawn.
        let r = render(&mut s, "sequence.render-effects-in-to-out", &d, &bank);
        assert_eq!(r["attached"], 1);
        let e = s.project.render_cache[0].clone();
        assert!(std::path::Path::new(&e.file).is_file() && e.valid && (e.end - e.start) == secs(3.0), "{e:?}");
        let bar = s.run("sequence.render-bar", &json!({})).unwrap();
        assert_eq!(bar["segments"][0]["state"], "rendered");
        // Played from the file it looks like the drawn picture (the file is lossy, so nearly).
        let mut pic = Picture::new(320, 180);
        let drawn = pic.frame(&s.project, secs(1.0)).to_vec();
        pic.use_render_cache = true;
        let played = pic.frame(&s.project, secs(1.0)).to_vec();
        assert!(mean_err(&drawn, &played) < 4.0, "{}", mean_err(&drawn, &played));
        // Prove it really reads the file: swap the file for a red one and the picture turns red.
        assert!(make(std::path::Path::new(&e.file), &["-f", "lavfi", "-i", "color=c=red:s=320x180:r=30:d=3", "-pix_fmt", "yuv420p"]));
        drop(pic);
        let mut pic = Picture::new(320, 180);
        pic.use_render_cache = true;
        let red = pic.frame(&s.project, secs(1.0)).to_vec();
        assert!(red[(90 * 320 + 160) * 4] > 200 && red[(90 * 320 + 160) * 4 + 1] < 60, "{:?}", &red[(90 * 320 + 160) * 4..(90 * 320 + 160) * 4 + 3]);
        // Edit the effect: the file is stale and the picture is drawn again.
        let eid = s.project.seq.clip(c).unwrap().effects[0].id;
        s.run("effect.set", &json!({"clip": c, "effect": eid, "param": "radius", "value": 60})).unwrap();
        assert!(!s.project.render_cache[0].valid);
        let again = pic.frame(&s.project, secs(1.0)).to_vec();
        assert!(again[(90 * 320 + 160) * 4 + 1] > 60, "back to the real picture");
        // A stale file is not kept when it is handed in late.
        let plan = go(&mut s, "sequence.render-effects-in-to-out", json!({}));
        let made = run_plan(&s.project, &bank, &plan, &d.to_string_lossy(), &mut |_, _, _| true).unwrap();
        s.run("effect.set", &json!({"clip": c, "effect": eid, "param": "radius", "value": 10})).unwrap();
        let r = s.run("sequence.render-effects-in-to-out", &json!({"made": made})).unwrap();
        assert_eq!((r["attached"].as_u64().unwrap(), r["stale"].as_u64().unwrap()), (0, 1));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn in_to_out_selection_and_deleting_work_on_the_right_stretches() {
        let Some((mut s, c, d)) = setup("lara_rc2") else { return };
        let bank = Bank::default();
        // In to Out draws the plain parts too.
        s.run("sequence.setInOut", &json!({"in": 1.0, "out": 5.0})).ok();
        if s.project.seq.mark_in.is_none() {
            s.project.seq.mark_in = Some(secs(1.0));
            s.project.seq.mark_out = Some(secs(5.0));
        }
        let r = render(&mut s, "sequence.render-in-to-out", &d, &bank);
        assert_eq!(r["attached"], 1);
        let e = s.project.render_cache[0].clone();
        assert_eq!((e.start, e.end), (secs(1.0), secs(5.0)), "the two clips are one stretch of plain picture");
        // Deleting the files in the in-to-out range removes the file from the disk too.
        let r = go(&mut s, "sequence.delete-render-files-in-to-out", json!({}));
        assert_eq!(r["deleted"], 1);
        assert!(!std::path::Path::new(&e.file).exists());
        assert!(s.project.render_cache.is_empty());
        // Render the chosen clip only.
        s.project.seq.mark_in = None;
        s.project.seq.mark_out = None;
        s.selection = vec![c];
        let r = render(&mut s, "sequence.render-selection", &d, &bank);
        assert_eq!(r["attached"], 1);
        let e = s.project.render_cache[0].clone();
        assert_eq!((e.start, e.end), (0, secs(3.0)), "the stretch under the chosen clip");
        // Delete all.
        let r = go(&mut s, "sequence.delete-render-files", json!({}));
        assert_eq!(r["deleted"], 1);
        assert!(!std::path::Path::new(&e.file).exists() && s.project.render_cache.is_empty());
        s.selection.clear();
        assert!(s.run("sequence.render-selection", &json!({})).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_sound_can_be_mixed_into_a_file() {
        let Some((mut s, _c, d)) = setup("lara_rc3") else { return };
        let mut sounds = Sounds::default();
        let m = s.project.media[0].id;
        sounds.put(m, Some(ffmpeg::sound(&s.project.media[0].path, crate::sound::RATE).unwrap()));
        let plan = crate::bridge::before(&s, &sounds, "sequence.render-audio", &json!({"cacheDir": d.to_string_lossy().replace('\\', "/")})).unwrap();
        let plan = s.run("sequence.render-audio", &plan).unwrap();
        assert_eq!(plan["plan"][0]["kind"], "audio");
        let made = run_plan(&s.project, &sounds.bank, &plan, &d.to_string_lossy(), &mut |_, _, _| true).unwrap();
        let r = s.run("sequence.render-audio", &json!({"made": made})).unwrap();
        assert_eq!(r["attached"], 1);
        let e = s.project.render_cache[0].clone();
        let info = ffmpeg::probe(&e.file).unwrap();
        let dur = info["duration"].as_f64().unwrap();
        assert!((dur - to_secs(e.end - e.start)).abs() < 0.1, "{dur}");
        // The tone is in it.
        let data = ffmpeg::sound(&e.file, crate::sound::RATE).unwrap();
        let peak = data.iter().map(|v| v.unsigned_abs()).max().unwrap();
        assert!(peak > 2000, "{peak}"); // the level differs a little between FFmpeg versions
        // Already rendered: nothing more to do.
        let again = s.run("sequence.render-audio", &json!({})).unwrap();
        assert!(again["plan"].as_array().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}
