//! The project manager's copying: collect whole files, or cut each down to the part used.

use crate::ffmpeg::tool;
use crate::Result;
use serde_json::{json, Map, Value};
use std::path::Path;
use std::process::Stdio;

fn safe(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() || "-_. ()".contains(c) { c } else { '_' }).collect()
}

/// A file name not used yet in the folder.
fn free_name(dir: &str, stem: &str, ext: &str, taken: &mut Vec<String>) -> String {
    let mut n = 0;
    loop {
        let name = if n == 0 { format!("{stem}.{ext}") } else { format!("{stem} {n}.{ext}") };
        if !taken.contains(&name.to_lowercase()) && !Path::new(&format!("{dir}/{name}")).exists() {
            taken.push(name.to_lowercase());
            return name;
        }
        n += 1;
    }
}

/// Make the files of a plan from the command. Returns the `made` object to hand back to the command:
/// library file number to {path, from, to, trimmed, proxy}. `progress` gets (which file, how many, how far through it) and says whether to go on.
pub fn run_plan(plan: &Value, overwrite: bool, progress: &mut dyn FnMut(usize, usize, f64) -> bool) -> Result<Value> {
    let dir = plan["directory"].as_str().ok_or("There is no folder in the plan.")?.to_string();
    let media_dir = plan["mediaDirectory"].as_str().ok_or("There is no folder in the plan.")?.to_string();
    let preset = plan["preset"].as_str().unwrap_or("h264").to_string();
    if Path::new(&dir).exists() && std::fs::read_dir(&dir).map_or(false, |mut d| d.next().is_some()) {
        if !overwrite {
            return Err(format!("The folder {dir} is already there and not empty. Choose another, or ask to replace it."));
        }
        let _ = std::fs::remove_dir_all(&media_dir);
    }
    std::fs::create_dir_all(&media_dir).map_err(|e| format!("Lara could not make the folder {media_dir} ({e})."))?;
    let items = plan["items"].as_array().cloned().unwrap_or_default();
    let mut made = Map::new();
    let mut taken: Vec<String> = vec![];
    for (n, it) in items.iter().enumerate() {
        let (id, src) = (it["media"].as_u64().unwrap_or(0), it["path"].as_str().unwrap_or(""));
        if src.is_empty() || !Path::new(src).exists() {
            return Err(format!("The file {src} is not there, so it cannot be copied. Relink it first."));
        }
        let (from, to, whole) = (it["from"].as_f64().unwrap_or(0.0), it["to"].as_f64().unwrap_or(0.0), it["whole"].as_bool().unwrap_or(true));
        let ext = it["ext"].as_str().unwrap_or("");
        let stem = safe(Path::new(src).file_stem().and_then(|s| s.to_str()).unwrap_or("file"));
        let name = free_name(&media_dir, &stem, ext, &mut taken);
        let target = format!("{media_dir}/{name}");
        if whole {
            std::fs::copy(src, &target).map_err(|e| format!("Lara could not copy {src} ({e})."))?;
            if !progress(n, items.len(), 1.0) {
                return Err("Stopped.".into());
            }
        } else {
            let kind = it["kind"].as_str().unwrap_or("video");
            let mut cmd = tool("ffmpeg");
            cmd.args(["-y", "-v", "error", "-ss", &format!("{from:.4}"), "-i", src, "-t", &format!("{:.4}", to - from)]);
            match (kind, preset.as_str()) {
                ("audio", _) => cmd.args(["-vn", "-c:a", "pcm_s16le"]),
                (_, "prores_lt") => cmd.args(["-c:v", "prores_ks", "-profile:v", "1", "-pix_fmt", "yuv422p10le", "-c:a", "pcm_s16le"]),
                (_, "prores_hq") => cmd.args(["-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le", "-c:a", "pcm_s16le"]),
                _ => cmd.args(["-c:v", "libx264", "-preset", "fast", "-crf", "16", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "256k"]),
            };
            let out = cmd.arg(&target).stdout(Stdio::null()).stderr(Stdio::piped()).output().map_err(|e| format!("Lara could not start FFmpeg ({e})."))?;
            if !out.status.success() {
                return Err(format!("FFmpeg could not cut {src}: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("")));
            }
            if !progress(n, items.len(), 1.0) {
                return Err("Stopped.".into());
            }
        }
        let proxy = match it["proxy"].as_str().filter(|p| Path::new(p).is_file()) {
            Some(p) => {
                let pd = format!("{media_dir}/Proxies");
                std::fs::create_dir_all(&pd).map_err(|e| e.to_string())?;
                let pn = free_name(&pd, &stem, Path::new(p).extension().and_then(|e| e.to_str()).unwrap_or("mp4"), &mut taken);
                std::fs::copy(p, format!("{pd}/{pn}")).map_err(|e| format!("Lara could not copy the proxy ({e})."))?;
                Some(format!("{pd}/{pn}"))
            }
            None => None,
        };
        made.insert(id.to_string(), json!({ "path": target, "from": from, "to": to, "trimmed": !whole, "proxy": proxy }));
    }
    Ok(Value::Object(made))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffmpeg;
    use crate::picture::Picture;
    use lara_core::time::{secs, to_secs};
    use lara_core::Session;

    fn make(out: &Path, args: &[&str]) -> bool {
        ffmpeg::tool("ffmpeg").args(["-y", "-v", "error"]).args(args).arg(out).status().map(|s| s.success()).unwrap_or(false)
    }

    /// Run the manager as the app does: plan, copy, hand the files back, write the project.
    fn manage(s: &mut Session, params: Value) -> Result<Value> {
        let planned = s.run("file.collect", &params).map_err(|e| e.0)?;
        if planned.get("dryRun").is_some() || planned.get("plan").is_none() {
            return Ok(planned);
        }
        let made = run_plan(&planned["plan"], planned["overwrite"].as_bool().unwrap_or(false), &mut |_, _, _| true)?;
        let mut again = params.clone();
        again["made"] = made;
        let out = s.run("file.collect", &again).map_err(|e| e.0)?;
        crate::bridge::after("file.collect", &again, &out)?;
        Ok(out)
    }

    fn setup(name: &str) -> Option<(Session, std::path::PathBuf)> {
        let d = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // Red for four seconds, green for four, blue for four, with a tone.
        let a = d.join("rgb.mp4");
        if !make(&a, &["-f", "lavfi", "-i", "color=c=black:s=160x90:r=30:d=12", "-f", "lavfi", "-i", "sine=frequency=300:d=12", "-vf", "geq=r=255*lt(T\\,4):g=255*gt(T\\,4)*lt(T\\,8):b=255*gt(T\\,8):a=255", "-pix_fmt", "yuv420p", "-shortest"]) {
            return None;
        }
        let unused = d.join("unused.mp4");
        if !make(&unused, &["-f", "lavfi", "-i", "color=c=white:s=160x90:r=30:d=2", "-pix_fmt", "yuv420p"]) {
            return None;
        }
        let mut s = Session::new("Manager Test");
        let m = s.run("media.add", &ffmpeg::probe(&a.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        s.run("media.add", &ffmpeg::probe(&unused.to_string_lossy()).unwrap()).unwrap();
        // The clip plays 5 s to 8 s of the file.
        s.run("clip.add", &json!({"media": m, "at": 0.0, "mode": "overwrite", "sourceIn": 5.0, "sourceOut": 8.0})).unwrap();
        Some((s, d))
    }

    fn centre(pic: &mut Picture, s: &Session, t: f64) -> [u8; 3] {
        let f = pic.frame(&s.project, secs(t)).to_vec();
        let (w, h) = (pic.size().0 as usize, pic.size().1 as usize);
        let i = ((h / 2) * w + w / 2) * 4;
        [f[i], f[i + 1], f[i + 2]]
    }

    #[test]
    fn collect_copies_the_files_that_are_used_and_points_the_new_project_at_them() {
        let Some((mut s, d)) = setup("lara_pm1") else { return };
        let dest = d.join("out").to_string_lossy().replace('\\', "/");
        let dry = manage(&mut s, json!({"destination": dest, "dryRun": true})).unwrap();
        assert_eq!(dry["files"], 1, "only the used file: {dry}");
        assert!(!Path::new(&format!("{dest}/Manager Test")).exists(), "a dry run writes nothing");
        let r = manage(&mut s, json!({"destination": dest})).unwrap();
        assert_eq!(r["copied"], 1);
        let proj = format!("{dest}/Manager Test/Manager Test.lara");
        let t = Session::from_file_text(&std::fs::read_to_string(&proj).unwrap()).unwrap();
        assert_eq!(t.project.media.len(), 1, "the unused file is left out");
        let path = t.project.media[0].path.clone();
        assert!(path.contains("Manager Test/Media/rgb"), "{path}");
        assert_eq!(std::fs::metadata(&path).unwrap().len(), std::fs::metadata(d.join("rgb.mp4")).unwrap().len(), "copied as it is");
        // The new project plays the same picture as the old one.
        let (mut a, mut b) = (Picture::new(160, 90), Picture::new(160, 90));
        assert_eq!(centre(&mut a, &s, 1.0), centre(&mut b, &t, 1.0));
        // A folder that is there is not trampled on, unless asked.
        assert!(manage(&mut s, json!({"destination": dest})).is_err());
        assert!(manage(&mut s, json!({"destination": dest, "overwrite": true})).is_ok());
        // Keeping unused files too.
        let r = manage(&mut s, json!({"destination": dest, "excludeUnused": false, "overwrite": true, "projectName": "All"})).unwrap();
        assert_eq!(r["copied"], 2);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn consolidate_keeps_only_the_part_used_plus_handles_and_the_clips_still_show_the_same_picture() {
        let Some((mut s, d)) = setup("lara_pm2") else { return };
        let dest = d.join("out").to_string_lossy().replace('\\', "/");
        manage(&mut s, json!({"destination": dest, "mode": "consolidate", "handles": 15, "preset": "h264"})).unwrap();
        let t = Session::from_file_text(&std::fs::read_to_string(format!("{dest}/Manager Test/Manager Test.lara")).unwrap()).unwrap();
        let m = &t.project.media[0];
        assert!(m.path.ends_with(".mp4") && m.path.contains("/Media/"), "{}", m.path);
        let info = ffmpeg::probe(&m.path).unwrap();
        let dur = info["duration"].as_f64().unwrap();
        // 3 s used + half a second either side = 4 s.
        assert!((dur - 4.0).abs() < 0.3, "{dur}");
        assert!((to_secs(m.duration) - 4.0).abs() < 0.1);
        let clip = t.project.seq.clips().next().unwrap();
        assert!((to_secs(clip.src_in) - 0.5).abs() < 0.05, "the clip starts half a second in: {}", to_secs(clip.src_in));
        // Same pictures: green at 0.5 s and 1 s (source 5.5 and 6 s), and at 2.5 s (source 7.5 s).
        let (mut a, mut b) = (Picture::new(160, 90), Picture::new(160, 90));
        for at in [0.5, 1.0, 2.5] {
            let (x, y) = (centre(&mut a, &s, at), centre(&mut b, &t, at));
            assert!((0..3).all(|c| (x[c] as i32 - y[c] as i32).abs() < 40), "{at}: {x:?} {y:?}");
        }
        assert!(info["hasAudio"].as_bool().unwrap_or(true), "the sound travelled too");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_nested_sequence_brings_its_files_along_and_only_chosen_sequences_are_kept() {
        let Some((mut s, d)) = setup("lara_pm3") else { return };
        s.selection = s.project.seq.clips().map(|c| c.id).collect();
        let r = s.run("clip.nest", &json!({"name": "Inner"})).unwrap();
        let inner = r["sequence"].as_u64().unwrap();
        s.run("file.new-sequence", &json!({"name": "Scrap"})).unwrap();
        let outer = s.project.others.iter().find(|q| q.name != "Inner").unwrap().id;
        let dest = d.join("out").to_string_lossy().replace('\\', "/");
        manage(&mut s, json!({"destination": dest, "sequences": [outer]})).unwrap();
        let t = Session::from_file_text(&std::fs::read_to_string(format!("{dest}/Manager Test/Manager Test.lara")).unwrap()).unwrap();
        let names: Vec<String> = t.project.all_sequences().map(|q| q.name.clone()).collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert!(t.project.sequence(inner).is_some(), "the nested one comes too");
        assert!(!names.contains(&"Scrap".to_string()));
        assert!(t.project.media.iter().any(|m| m.seq.is_none() && m.path.contains("/Media/")));
        assert!(s.run("file.collect", &json!({"destination": dest, "mode": "weird"})).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
