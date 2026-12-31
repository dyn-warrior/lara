//! Footage Lara makes itself: colour bars, black, mattes, a counting leader, clear stretches and demo scenes.

use crate::ffmpeg::tool;
use crate::Result;
use std::path::{Path, PathBuf};

pub struct Spec<'a> {
    /// bars, black, matte, transparent, adjustment or leader.
    pub kind: &'a str,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub seconds: f64,
    /// #rrggbb, for a matte.
    pub color: &'a str,
}

fn even(x: u32) -> u32 {
    (x.max(2) / 2) * 2
}

fn unique(dir: &Path, stem: &str, ext: &str) -> PathBuf {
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

fn font_file() -> Option<&'static str> {
    ["C:/Windows/Fonts/arial.ttf", "C:/Windows/Fonts/segoeui.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/System/Library/Fonts/Supplemental/Arial.ttf"].into_iter().find(|f| Path::new(f).is_file())
}

fn run(mut cmd: std::process::Command, out: &Path) -> Result<String> {
    let status = cmd.status().map_err(|e| format!("Lara could not start FFmpeg ({e})."))?;
    if !status.success() || !out.is_file() {
        let _ = std::fs::remove_file(out);
        return Err("Lara could not make the footage.".into());
    }
    Ok(out.to_string_lossy().replace('\\', "/"))
}

/// Make the footage and return where it is.
pub fn make(spec: &Spec, dir: &str, title: &str) -> Result<String> {
    let dir = Path::new(dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("Lara could not make the folder {} ({e}).", dir.display()))?;
    let (w, h) = (even(spec.width), even(spec.height));
    let size = format!("{w}x{h}");
    let rate = format!("{:.5}", spec.fps.clamp(1.0, 240.0));
    let secs = format!("{:.3}", spec.seconds.max(0.1));
    let mut c = tool("ffmpeg");
    c.args(["-y", "-v", "error"]);
    match spec.kind {
        "bars" => {
            let out = unique(dir, title, "mp4");
            c.args(["-f", "lavfi", "-i", &format!("smptebars=s={size}:r={rate}"), "-f", "lavfi", "-i", "sine=frequency=1000:sample_rate=48000", "-af", "volume=0.1", "-t", &secs])
                .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"])
                .arg(&out);
            run(c, &out)
        }
        "black" | "matte" => {
            let colour = if spec.kind == "black" { "black".to_string() } else { format!("0x{}", spec.color.trim_start_matches('#')) };
            let out = unique(dir, title, "mp4");
            c.args(["-f", "lavfi", "-i", &format!("color=c={colour}:s={size}:r={rate}"), "-t", &secs]).args(["-c:v", "libx264", "-pix_fmt", "yuv420p"]).arg(&out);
            run(c, &out)
        }
        "transparent" | "adjustment" => {
            let out = unique(dir, title, "mov");
            c.args(["-f", "lavfi", "-i", &format!("color=c=black@0:s={size}:r={rate},format=yuva444p10le"), "-t", &secs])
                .args(["-c:v", "prores_ks", "-profile:v", "4444", "-pix_fmt", "yuva444p10le"])
                .arg(&out);
            run(c, &out)
        }
        "leader" => {
            let Some(font) = font_file() else { return Err("Lara found no font to draw the numbers with.".into()) };
            let out = unique(dir, title, "mp4");
            // 8 down to 2, a second each, then two seconds of black. A beep at the start of each second, and a short pop on the 2.
            let fontfile = font.replace(':', "\\:");
            let digits = format!(
                "color=c=0x1c1c1c:s={size}:r={rate}:d=9,drawbox=x=(iw-ih*0.6)/2:y=ih*0.2:w=ih*0.6:h=ih*0.6:color=0x3a3a3a:t=fill:enable='lt(t,7)',\
                 drawtext=fontfile='{fontfile}':text='%{{eif\\:8-floor(t)\\:d}}':fontcolor=white:fontsize=h*0.5:x=(w-text_w)/2:y=(h-text_h)/2:enable='lt(t,7)'"
            );
            let beep = "aevalsrc='sin(2*PI*1000*t)*0.25*lt(mod(t,1),0.1)*lt(t,7)':s=48000:d=9";
            c.args(["-f", "lavfi", "-i", &digits, "-f", "lavfi", "-i", beep, "-t", "9"])
                .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"])
                .arg(&out);
            run(c, &out)
        }
        other => Err(format!("Lara cannot make \"{other}\" footage.")),
    }
}

/// Make (or find, if made before) one of the demo scenes.
pub fn demo(scene: &str, dir: &str) -> Result<String> {
    let dir = Path::new(dir);
    let out = dir.join(format!("Demo {scene}.mp4"));
    if out.is_file() {
        return Ok(out.to_string_lossy().replace('\\', "/"));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("Lara could not make the folder {} ({e}).", dir.display()))?;
    let (source, filter): (String, &str) = match scene {
        "OceanSunset" => ("gradients=s=1280x720:r=30:c0=0x1b4f72:c1=0xf39c12:c2=0xe74c3c:c3=0x2e86c1:nb_colors=4:speed=0.2:type=linear".into(), "null"),
        "Aurora" => ("gradients=s=1280x720:r=30:c0=0x0b3d2e:c1=0x35e0a1:c2=0x7a4dff:c3=0x0b1d3d:nb_colors=4:speed=0.3:type=radial".into(), "boxblur=20:2"),
        "CityNight" => ("life=s=320x180:r=30:mold=10:ratio=0.08:death_color=0x0b0b2a:life_color=0xffd166:random_seed=7".into(), "scale=1280:720:flags=neighbor"),
        "Dunes" => ("gradients=s=1280x720:r=30:c0=0xf4d03f:c1=0xd68910:c2=0x8e5b22:c3=0xfad7a0:nb_colors=4:speed=0.15:type=spiral".into(), "null"),
        "Plasma" => ("gradients=s=1280x720:r=30:nb_colors=5:speed=0.5:type=spiral:seed=3".into(), "null"),
        "Forest" => ("gradients=s=1280x720:r=30:c0=0x0b3d1e:c1=0x2e8b3e:c2=0x9bd36b:c3=0x14532d:nb_colors=4:speed=0.2:type=square".into(), "noise=alls=12:allf=t"),
        other => return Err(format!("There is no demo scene called \"{other}\".")),
    };
    let mut c = tool("ffmpeg");
    c.args(["-y", "-v", "error", "-f", "lavfi", "-i", &source, "-t", "10", "-vf", filter, "-c:v", "libx264", "-pix_fmt", "yuv420p"]).arg(&out);
    run(c, &out)
}

#[cfg(test)]
mod tests {
    use crate::bridge::{after, before};
    use crate::ffmpeg;
    use crate::picture::Picture;
    use crate::sound::Sounds;
    use lara_core::Session;
    use serde_json::{json, Value};

    fn go(s: &mut Session, id: &str, p: Value) -> Value {
        let p = before(s, &Sounds::default(), id, &p).unwrap_or_else(|e| panic!("{id} before: {e}"));
        let out = s.run(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"));
        after(id, &p, &out).unwrap();
        out
    }

    fn ffmpeg_here() -> bool {
        ffmpeg::tool("ffmpeg").arg("-version").status().map(|s| s.success()).unwrap_or(false)
    }

    fn centre(pic: &mut Picture, s: &Session, t: f64) -> [u8; 3] {
        let (w, h) = pic.size();
        let px = pic.frame(&s.project, lara_core::time::secs(t)).to_vec();
        let i = ((h / 2 * w + w / 2) * 4) as usize;
        [px[i], px[i + 1], px[i + 2]]
    }

    #[test]
    fn made_up_footage_is_real_files_of_the_right_size_length_and_colour() {
        if !ffmpeg_here() {
            return;
        }
        let d = std::env::temp_dir().join("lara_generated");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mut s = Session::new("generated");
        s.project.seq.width = 640;
        s.project.seq.height = 360;
        go(&mut s, "file.cache-folders", json!({ "captured": d.to_string_lossy() }));
        let one = |s: &mut Session, id: &str, p: Value| -> lara_core::model::Media {
            let r = go(s, id, p);
            s.project.media(r["item"].as_u64().unwrap()).unwrap().clone()
        };
        let bars = one(&mut s, "file.new-bars-and-tone", json!({ "seconds": 3.0 }));
        assert!(bars.has_video && bars.has_audio && (lara_core::time::to_secs(bars.duration) - 3.0).abs() < 0.15, "{bars:?}");
        assert_eq!((bars.width, bars.height), (640, 360));
        assert!(bars.path.starts_with(&d.to_string_lossy().replace('\\', "/")), "made in the chosen folder");
        let black = one(&mut s, "file.new-black-video", json!({ "seconds": 2.0 }));
        assert!(black.has_video && !black.has_audio);
        let matte = one(&mut s, "file.new-color-matte", json!({ "seconds": 2.0, "color": "#FF0000" }));
        let leader = one(&mut s, "file.new-counting-leader", json!({}));
        assert!(leader.has_video && leader.has_audio && (lara_core::time::to_secs(leader.duration) - 9.0).abs() < 0.2, "{leader:?}");
        let clear = one(&mut s, "file.new-transparent-video", json!({ "seconds": 1.0 }));
        let adjust = one(&mut s, "file.new-adjustment-layer", json!({ "seconds": 1.0 }));
        assert!(clear.path.ends_with(".mov") && adjust.path.ends_with(".mov"));

        // The colours in them are what was asked for.
        let mut pic = Picture::new(64, 36);
        let mut t = Session::new("look");
        t.project.seq.width = 64;
        t.project.seq.height = 36;
        t.project.media.push(black.clone());
        t.project.media.push(matte.clone());
        t.run("clip.add", &json!({ "media": black.id, "at": 0.0, "mode": "overwrite" })).unwrap();
        let k = centre(&mut pic, &t, 0.5);
        assert!(k.iter().all(|c| *c < 12), "black: {k:?}");
        t.run("clip.add", &json!({ "media": matte.id, "at": 5.0, "mode": "overwrite" })).unwrap();
        let r = centre(&mut pic, &t, 5.5);
        assert!(r[0] > 200 && r[1] < 40 && r[2] < 40, "red: {r:?}");

        // The matte takes another colour: a new file, and the library item follows it.
        let before_path = s.project.media(matte.id).unwrap().path.clone();
        go(&mut s, "project.matte-color", json!({ "item": matte.id, "color": "#0000FF" }));
        let m = s.project.media(matte.id).unwrap().clone();
        assert_ne!(m.path, before_path);
        assert_eq!(m.generated.as_deref(), Some("matte:#0000FF"));
        let mut u = Session::new("look2");
        u.project.seq.width = 64;
        u.project.seq.height = 36;
        u.project.media.push(m.clone());
        u.run("clip.add", &json!({ "media": m.id, "at": 0.0, "mode": "overwrite" })).unwrap();
        let b = centre(&mut Picture::new(64, 36), &u, 0.5);
        assert!(b[2] > 200 && b[0] < 40, "blue: {b:?}");
        // The leader's numbers are drawn: the first second is not a flat grey.
        let mut v = Session::new("leader");
        v.project.seq.width = 160;
        v.project.seq.height = 90;
        v.project.media.push(leader.clone());
        v.run("clip.add", &json!({ "media": leader.id, "at": 0.0, "mode": "overwrite" })).unwrap();
        let mut lp = Picture::new(160, 90);
        let first = lp.frame(&v.project, lara_core::time::secs(0.5)).to_vec();
        let bright = first.chunks(4).filter(|p| p[0] > 200 && p[1] > 200 && p[2] > 200).count();
        assert!(bright > 150, "white digit strokes on the grey: {bright} bright pixels");
        let end = lp.frame(&v.project, lara_core::time::secs(8.0)).to_vec();
        assert!(end.chunks(4).filter(|p| p[0] > 200).count() == 0, "black at the end");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_adjustment_layer_changes_what_is_below_it_and_a_clear_clip_shows_nothing() {
        if !ffmpeg_here() {
            return;
        }
        let d = std::env::temp_dir().join("lara_adjust");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mut s = Session::new("adjust");
        s.project.seq.width = 64;
        s.project.seq.height = 36;
        go(&mut s, "file.cache-folders", json!({ "captured": d.to_string_lossy() }));
        let m = go(&mut s, "file.new-color-matte", json!({ "seconds": 4.0, "color": "#FF0000" }))["item"].as_u64().unwrap();
        let a = go(&mut s, "file.new-adjustment-layer", json!({ "seconds": 2.0 }))["item"].as_u64().unwrap();
        let c = go(&mut s, "file.new-transparent-video", json!({ "seconds": 2.0 }))["item"].as_u64().unwrap();
        s.run("clip.add", &json!({ "media": m, "at": 0.0, "mode": "overwrite" })).unwrap();
        s.run("track.add", &json!({ "kind": "video", "name": "Above" })).unwrap();
        let above = s.project.seq.tracks.iter().find(|t| t.name == "Above").unwrap().id;
        s.run("clip.add", &json!({ "media": a, "track": above, "at": 1.0, "mode": "overwrite" })).unwrap();
        let adj = s.project.seq.tracks.iter().find(|t| t.name == "Above").unwrap().clips[0].id;
        let mut pic = Picture::new(64, 36);
        let plain = centre(&mut pic, &s, 1.5);
        assert!(plain[0] > 200 && plain[2] < 40, "red before any effect: {plain:?}");
        // An effect on the layer changes the red picture below it, but only while the layer is there.
        s.run("effect.add", &json!({ "clips": [adj], "kind": "invert" })).unwrap();
        let inverted = centre(&mut pic, &s, 1.5);
        assert!(inverted[0] < 60 && inverted[1] > 200 && inverted[2] > 200, "inverted: {inverted:?}");
        let outside = centre(&mut pic, &s, 0.5);
        assert!(outside[0] > 200 && outside[1] < 40, "before the layer starts: {outside:?}");
        let after_layer = centre(&mut pic, &s, 3.0);
        assert!(after_layer[0] > 200, "after it ends: {after_layer:?}");
        // Half strength with opacity.
        s.run("clip.set", &json!({ "clips": [adj], "opacity": 0.5 })).unwrap();
        let half = centre(&mut pic, &s, 1.5);
        assert!((half[0] as i32 - 128).abs() < 20 && (half[1] as i32 - 128).abs() < 20, "half way: {half:?}");
        // A clear clip over the picture leaves it alone.
        s.run("clip.set", &json!({ "clips": [adj], "enabled": false })).unwrap();
        s.run("clip.add", &json!({ "media": c, "track": above, "at": 2.5, "mode": "overwrite" })).unwrap();
        let through = centre(&mut pic, &s, 3.0);
        assert!(through[0] > 200 && through[1] < 40, "clear: {through:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn demo_scenes_are_made_once_and_moving() {
        if !ffmpeg_here() {
            return;
        }
        let d = std::env::temp_dir().join("lara_demo_scenes");
        let _ = std::fs::remove_dir_all(&d);
        let dir = d.to_string_lossy().to_string();
        let a = super::demo("Aurora", &dir).unwrap();
        let stamp = std::fs::metadata(&a).unwrap().modified().unwrap();
        assert_eq!(super::demo("Aurora", &dir).unwrap(), a);
        assert_eq!(std::fs::metadata(&a).unwrap().modified().unwrap(), stamp, "not made twice");
        assert!(super::demo("Nowhere", &dir).is_err());
        let info = ffmpeg::probe(&a).unwrap();
        assert_eq!((info["width"].as_u64(), info["hasVideo"].as_bool()), (Some(1280), Some(true)));
        // The picture moves: two moments are not the same.
        let f = |t: &str| ffmpeg::tool("ffmpeg").args(["-v", "error", "-ss", t, "-i", &a, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "gray", "-"]).output().unwrap().stdout;
        let (x, y) = (f("1"), f("8"));
        let diff = x.iter().zip(y.iter()).filter(|(p, q)| (**p as i32 - **q as i32).abs() > 6).count();
        assert!(diff > 1000, "{diff} pixels changed");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn automatic_copies_are_written_pruned_listed_and_recovered_from_real_files() {
        let base = std::env::temp_dir().join("lara_autosave_test");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let mut s = Session::new("Doc");
        s.run("file.cache-folders", &json!({ "autoSave": base.join("auto").to_string_lossy() })).unwrap();
        s.run("settings.set", &json!({ "key": "autosave.keep", "value": 2 })).unwrap();
        s.run("marker.add", &json!({ "at": 1.0, "name": "m" })).unwrap();
        // Three copies with different times: only the newest two are kept.
        let dir = base.join("auto");
        for n in 0..3 {
            let p = before(&s, &Sounds::default(), "file.auto-save-now", &json!({})).unwrap();
            let path = p["path"].as_str().unwrap().replace(".lara", &format!("-{n}.lara"));
            let mut q = p.clone();
            q["path"] = json!(path);
            let out = s.run("file.auto-save-now", &q).unwrap();
            after("file.auto-save-now", &q, &out).unwrap();
            let when = filetime_set(&path, super::super::keep::now() - 3000 + n * 100);
            assert!(when);
        }
        let left: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        assert_eq!(left.len(), 2, "{left:?}");
        // The listing, the status and the newest one recovered into another session.
        let list = go(&mut s, "file.list-auto-saves", json!({}));
        assert_eq!(list["count"], 2);
        let st = go(&mut s, "file.auto-save-status", json!({}));
        assert_eq!((st["copies"].as_u64(), st["keep"].as_f64()), (Some(2), Some(2.0)));
        let mut u = Session::new("Doc");
        u.project.scratch = s.project.scratch.clone();
        let rec = go(&mut u, "file.recovery-list", json!({}));
        assert_eq!(rec["count"], 2, "never saved, and recent");
        let newest = rec["recoverable"][0]["id"].as_str().unwrap().to_string();
        go(&mut u, "file.recover", json!({ "id": newest }));
        assert_eq!(u.project.seq.markers.len(), 1);
        assert!(u.dirty && u.path.is_none());
        // Throwing them away deletes the files.
        go(&mut u, "file.discard-recovery", json!({ "all": true }));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Set a file's time of change (seconds since 1970), so copies made in the same second can be told apart.
    fn filetime_set(path: &str, secs: u64) -> bool {
        let f = std::fs::OpenOptions::new().write(true).open(path).unwrap();
        f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs)).is_ok()
    }

    #[test]
    fn saving_everything_templates_reverting_and_file_details_use_real_files() {
        let d = std::env::temp_dir().join("lara_files_test");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mut s = Session::new("Film");
        let file = d.join("film.lara");
        s.path = Some(file.to_string_lossy().replace('\\', "/"));
        s.run("marker.add", &json!({ "at": 2.0 })).unwrap();
        go(&mut s, "file.save-all", json!({}));
        assert!(!s.dirty && std::fs::read_to_string(&file).unwrap().contains("\"markers\""));
        s.run("marker.add", &json!({ "at": 4.0 })).unwrap();
        go(&mut s, "file.revert", json!({}));
        assert_eq!(s.project.seq.markers.len(), 1, "back to what was written");
        // A template written to a folder, then used by its name or its path.
        let tdir = d.join("tpl");
        let saved = go(&mut s, "file.save-as-template", json!({ "name": "Mine", "path": tdir.join("Mine.lara").to_string_lossy() }));
        assert!(std::path::Path::new(saved["path"].as_str().unwrap()).is_file());
        let mut n = Session::new("n");
        go(&mut n, "file.new-project-from-template", json!({ "template": saved["path"] }));
        assert!(n.project.seq.markers.is_empty() && n.project.name == "Mine");
        // Details of a real file.
        let mp4 = d.join("a.mp4");
        let ok = ffmpeg::tool("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25:d=1", "-f", "lavfi", "-i", "sine=frequency=440:d=1", "-shortest", "-pix_fmt", "yuv420p"]).arg(&mp4).status().map(|s| s.success()).unwrap_or(false);
        if ok {
            let r = go(&mut n, "file.media-properties-file", json!({ "path": mp4.to_string_lossy() }));
            let streams = r["file"]["streams"].as_array().unwrap();
            let v = streams.iter().find(|x| x["kind"] == "video").unwrap();
            assert_eq!((v["codec"].as_str(), v["width"].as_u64(), v["fps"].as_f64()), (Some("h264"), Some(160), Some(25.0)));
            assert!(streams.iter().any(|x| x["kind"] == "audio" && x["channels"] == 1));
            let m = go(&mut n, "browse.import", json!({ "paths": [mp4.to_string_lossy()] }))["added"][0].as_u64().unwrap();
            let r = go(&mut n, "file.media-properties", json!({ "items": [m] }));
            assert_eq!(r["files"][0]["file"]["container"].as_str().map(|c| c.contains("MP4") || c.contains("QuickTime")), Some(true));
            let copy = d.join("b.mp4");
            std::fs::copy(&mp4, &copy).unwrap();
            let more = go(&mut n, "file.import-from-media-browser", json!({ "paths": [copy.to_string_lossy()] }));
            assert!(more["added"].is_array());
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
