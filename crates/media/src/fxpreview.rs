//! Moving previews for the effect, transition and look tiles, each one playing on sample pictures.
//! Each preview is drawn by Lara's own renderer on two sample clips, so it shows exactly what the effect does, and
//! is kept on disk: `<cache>/fxpreview/<what>-<kind>-v<N>.{jpg,mp4}`.
use crate::ffmpeg;
use crate::picture::Picture;
use lara_core::time::secs;
use lara_core::Session;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;

const W: u32 = 256;
const H: u32 = 144;
const FPS: f64 = 15.0;
/// Raise when the samples or the way previews are drawn change, so old ones are drawn again.
const VERSION: u32 = 2;

fn dir() -> PathBuf {
    crate::settings::cache_dir().join("fxpreview")
}

/// One preview at a time: drawing them all at once would slow the editor while a panel opens.
static BUSY: Mutex<()> = Mutex::new(());

/// The two sample clips: A is full of detail and colour (to show blurs, sharpening and colour), B is calm colour.
fn samples() -> Result<(PathBuf, PathBuf), String> {
    let d = dir();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let (a, b) = (d.join("sample-a.mp4"), d.join("sample-b.mp4"));
    let make = |out: &Path, src: &str| -> Result<(), String> {
        if out.exists() {
            return Ok(());
        }
        let tmp = out.with_extension("part.mp4");
        let ok = ffmpeg::tool("ffmpeg")
            .args(["-y", "-v", "error", "-f", "lavfi", "-i", src, "-t", "4", "-r", "30", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "20"])
            .arg(&tmp)
            .status()
            .map_err(|e| e.to_string())?
            .success();
        if !ok {
            return Err("FFmpeg could not make the sample pictures for the previews.".into());
        }
        std::fs::rename(&tmp, out).map_err(|e| e.to_string())
    };
    make(&a, "mandelbrot=size=512x288:rate=30:start_scale=2.4:end_scale=0.9")?;
    make(&b, "gradients=size=512x288:rate=30:speed=0.04:c0=0x0b3d91:c1=0xff7a59:c2=0xffd166:c3=0x12b886:nb_colors=4")?;
    Ok((a, b))
}

fn file_name(what: &str, kind: &str) -> String {
    let safe: String = kind.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
    format!("{what}-{safe}-v{VERSION}")
}

/// The spoken sample the sound effects are heard on (Windows reads a line aloud; a chord when it cannot).
fn voice_sample() -> Result<PathBuf, String> {
    let out = dir().join("sample-voice.wav");
    if out.exists() {
        return Ok(out);
    }
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let spoken = crate::speech::speak("This is how this effect sounds. One, two, three.", "", "", 1.0, Some(&dir().to_string_lossy())).map(|(p, _)| p);
    let src = match spoken {
        Ok(p) => vec!["-i".to_string(), p],
        Err(_) => vec!["-f".into(), "lavfi".into(), "-i".into(), "sine=frequency=220:duration=3,volume=0.4".into()],
    };
    let ok = ffmpeg::tool("ffmpeg").args(["-y", "-v", "error"]).args(&src).args(["-ac", "2", "-ar", "48000", "-t", "4"]).arg(&out).status().map_err(|e| e.to_string())?.success();
    if !ok {
        return Err("The sound sample could not be made.".into());
    }
    Ok(out)
}

/// How a sound effect sounds: the spoken sample through the effect at its starting settings, as a short M4A.
pub fn sound_preview(kind: &str) -> Result<PathBuf, String> {
    let out = dir().join(file_name("sound", kind)).with_extension("m4a");
    if out.exists() {
        return Ok(out);
    }
    let _one = BUSY.lock().unwrap_or_else(|p| p.into_inner());
    let sample = voice_sample()?;
    let mut s = Session::new("Preview");
    let info = ffmpeg::probe(&sample.to_string_lossy())?;
    let media = s.run("media.add", &info).map_err(|e| e.0)?["media"].as_u64().unwrap_or(0);
    let clip = s.run("clip.add", &json!({ "media": media, "at": 0.0 })).map_err(|e| e.0)?["clips"][0].as_u64().unwrap_or(0);
    s.run("effect.add", &json!({ "clips": [clip], "kind": kind })).map_err(|e| e.0)?;
    let effects = s.project.seq.clip(clip).map(|c| c.effects.clone()).unwrap_or_default();
    let dry = ffmpeg::sound(&sample.to_string_lossy(), crate::sound::RATE)?;
    let wet = crate::sound::apply_effects(&dry, &effects);
    let bytes: Vec<u8> = wet.iter().flat_map(|x| x.to_le_bytes()).collect();
    let tmp = out.with_extension("part.m4a");
    let mut child = ffmpeg::tool("ffmpeg")
        .args(["-y", "-v", "error", "-f", "s16le", "-ar", "48000", "-ac", "2", "-i", "-", "-c:a", "aac", "-b:a", "96k"])
        .arg(&tmp)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    child.stdin.take().unwrap().write_all(&bytes).map_err(|e| e.to_string())?;
    if !child.wait().map_err(|e| e.to_string())?.success() {
        return Err("FFmpeg could not write the sound preview.".into());
    }
    std::fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// The preview of an effect ("effect"), a transition ("transition") or a look ("look"): its still picture and its
/// short looping video, drawn the first time they are asked for.
pub fn preview(what: &str, kind: &str) -> Result<(PathBuf, PathBuf), String> {
    let stem = dir().join(file_name(what, kind));
    let (poster, video) = (stem.with_extension("jpg"), stem.with_extension("mp4"));
    if poster.exists() && video.exists() {
        return Ok((poster, video));
    }
    let _one = BUSY.lock().unwrap_or_else(|p| p.into_inner());
    if poster.exists() && video.exists() {
        return Ok((poster, video));
    }
    let (sa, sb) = samples()?;
    let mut s = Session::new("Preview");
    s.run("project.settings", &json!({ "width": W, "height": H, "fps": 30 })).map_err(|e| e.0)?;
    let add = |s: &mut Session, p: &Path| -> Result<u64, String> {
        let info = ffmpeg::probe(&p.to_string_lossy())?;
        let out = s.run("media.add", &info).map_err(|e| e.0)?;
        out["media"].as_u64().ok_or_else(|| "The sample was not added.".to_string())
    };
    let (ma, mb) = (add(&mut s, &sa)?, add(&mut s, &sb)?);
    let first = |v: &Value| v["clips"][0].as_u64().unwrap_or(0);
    let a = first(&s.run("clip.add", &json!({ "media": ma, "at": 0.0, "sourceIn": 0.0, "sourceOut": 2.0 })).map_err(|e| e.0)?);
    // Times of the stretch to show: an effect or a look over the first clip, a transition around the cut.
    let (from, to) = match what {
        "transition" => {
            let b = first(&s.run("clip.add", &json!({ "media": mb, "at": 2.0, "sourceIn": 1.0, "sourceOut": 3.0 })).map_err(|e| e.0)?);
            s.run("transition.add", &json!({ "clips": [b], "kind": kind, "duration": 1.0 })).map_err(|e| e.0)?;
            (1.3, 2.7)
        }
        "look" => {
            s.run("grade.use-look", &json!({ "name": kind, "clips": [a] })).map_err(|e| e.0)?;
            (0.0, 1.6)
        }
        _ => {
            let defs = s.run("effect.list", &json!({})).map_err(|e| e.0)?;
            let defs = defs.as_array().cloned().unwrap_or_default();
            let def = defs.iter().find(|d| d["kind"] == kind);
            // Effects that work on the edge of a see-through picture are shown on a smaller picture over a calm one.
            if def.and_then(|d| d["help"].as_str()).map_or(false, |h| h.contains("see-through")) {
                s.run("clip.add", &json!({ "media": mb, "at": 0.0, "sourceIn": 0.0, "sourceOut": 2.0, "track": 1, "mode": "overwrite" })).ok();
                s.run("clip.set", &json!({ "clips": [a], "scale": 0.6 })).ok();
            }
            let probe = |s: &Session| -> Vec<u8> { Picture::new(W, H).frame(&s.project, s.project.seq.fps.snap(secs(0.8))).to_vec() };
            let before = probe(&s);
            let out = s.run("effect.add", &json!({ "clips": [a], "kind": kind })).map_err(|e| e.0)?;
            if let Some(fx) = out["effects"][0].as_u64() {
                if def.map_or(false, |d| d["params"].as_array().is_some_and(|p| p.iter().any(|p| p["name"] == "text")) || kind.contains("text")) {
                    s.run("effect.set-text", &json!({ "clip": a, "effect": fx, "text": "Lara" })).ok();
                }
                // Many effects start out doing nothing (brightness 0, contrast 0): the preview turns their settings
                // well up, so the tile shows what the effect is for.
                let same = before.iter().zip(probe(&s).iter()).map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as u64).sum::<u64>() < (W * H) as u64;
                if same {
                    for p in def.and_then(|d| d["params"].as_array()).cloned().unwrap_or_default() {
                        let (lo, hi, d) = (p["min"].as_f64().unwrap_or(0.0), p["max"].as_f64().unwrap_or(1.0), p["default"].as_f64().unwrap_or(0.0));
                        if matches!(p["name"].as_str(), Some("seed" | "alignment" | "opacity")) || hi - lo <= 1.0 {
                            continue;
                        }
                        let v = d + 0.6 * if (hi - d).abs() >= (d - lo).abs() { hi - d } else { lo - d };
                        s.run("effect.set", &json!({ "clip": a, "effect": fx, "param": p["name"], "value": v })).ok();
                    }
                }
            }
            (0.0, 2.0)
        }
    };
    let frames = ((to - from) * FPS).round() as usize;
    let mut picture = Picture::new(W, H);
    let mut raw: Vec<u8> = Vec::with_capacity(frames * (W * H * 4) as usize);
    for i in 0..frames {
        let t = from + i as f64 / FPS;
        raw.extend_from_slice(picture.frame(&s.project, s.project.seq.fps.snap(secs(t))));
    }
    let size = format!("{W}x{H}");
    let tmp = video.with_extension("part.mp4");
    let mut child = ffmpeg::tool("ffmpeg")
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-r", &FPS.to_string(), "-i", "-", "-c:v", "libx264", "-crf", "24", "-pix_fmt", "yuv420p", "-movflags", "+faststart", "-an"])
        .arg(&tmp)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    child.stdin.take().unwrap().write_all(&raw).map_err(|e| e.to_string())?;
    if !child.wait().map_err(|e| e.to_string())?.success() {
        return Err("FFmpeg could not write the preview.".into());
    }
    // The still: the frame where the effect shows best (the middle of a transition, a little way into an effect).
    let at = if what == "transition" { frames / 2 } else { frames * 2 / 5 };
    let one = (W * H * 4) as usize;
    let still = &raw[at * one..(at + 1) * one];
    let mut child = ffmpeg::tool("ffmpeg")
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-i", "-", "-frames:v", "1", "-q:v", "4"])
        .arg(&poster)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    child.stdin.take().unwrap().write_all(still).map_err(|e| e.to_string())?;
    child.wait().map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &video).map_err(|e| e.to_string())?;
    Ok((poster, video))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn im(p: &Path) -> Vec<u8> {
        std::fs::read(p).unwrap()
    }

    #[test]
    #[ignore = "draws with FFmpeg; run with --ignored"]
    fn previews_are_drawn_and_kept() {
        let tmp = std::env::temp_dir().join(format!("lara-fxprev-{}", std::process::id()));
        std::env::set_var("LARA_CACHE_DIR", &tmp);
        for (what, kind) in [("effect", "gaussian_blur"), ("effect", "drop_shadow"), ("transition", "cross_dissolve"), ("transition", "push"), ("look", "Clean Mono")] {
            let (p, v) = preview(what, kind).unwrap_or_else(|e| panic!("{what} {kind}: {e}"));
            assert!(std::fs::metadata(&p).unwrap().len() > 500 && std::fs::metadata(&v).unwrap().len() > 2000, "{what} {kind}");
        }
        let (blur, _) = preview("effect", "gaussian_blur").unwrap();
        let (mono, _) = preview("look", "Clean Mono").unwrap();
        assert_ne!(im(&blur), im(&mono), "different effects give different pictures");
        let echo = sound_preview("delay").unwrap();
        assert!(std::fs::metadata(&echo).unwrap().len() > 5000, "a sound preview is written");
        std::env::remove_var("LARA_CACHE_DIR");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
