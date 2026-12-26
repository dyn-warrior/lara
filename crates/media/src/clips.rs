//! A library of free video clips the director (and its helpers) can search and download: B-roll, reactions,
//! meme-style moments, archive film and space footage.
//!
//! Only clips whose licence allows use in any video, monetised ones included, are offered:
//! - **Internet Archive**: films marked public domain or CC BY (and the Prelinger collection, which is public domain).
//! - **Wikimedia Commons**: video files under CC0, public domain or CC BY. ShareAlike is left out (it would put the
//!   whole video under the same licence), as are non-commercial and no-derivatives licences.
//! - **NASA**: NASA's own pictures and films are not under copyright (some have a credit line, which is kept).
//! - **YouTube, Creative Commons only**: YouTube's own "Creative Commons" filter (CC BY), checked again on the
//!   video page before download. The licence is the uploader's claim; the credit and link are recorded.
//! - **Pexels and Pixabay** (with the person's free keys) through `find_broll`.
//!
//! Every download records a credit line in `Lara stock\CREDITS.txt`. Clips can be cut to a part on download.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn quiet(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

fn enc(q: &str) -> String {
    let mut s = String::new();
    for b in q.trim().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => s.push(b as char),
            b' ' => s.push_str("%20"),
            _ => s.push_str(&format!("%{b:02X}")),
        }
    }
    s
}

fn get(url: &str) -> Result<Value, String> {
    let mut c = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    let o = quiet(&mut c).args(["-sS", "-L", "--max-time", "40", "-A", "Lara video editor (free clip search)", url]).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).trim().chars().take(200).collect());
    }
    serde_json::from_slice(&o.stdout).map_err(|_| format!("unexpected answer: {}", String::from_utf8_lossy(&o.stdout).chars().take(160).collect::<String>()))
}

/// yt-dlp: Lara's own copy (tools\py) first, then one on the PATH.
pub fn ytdlp() -> Option<PathBuf> {
    let own = crate::settings::data_dir().join("tools").join("py").join(if cfg!(windows) { "Scripts/yt-dlp.exe" } else { "bin/yt-dlp" });
    if own.is_file() {
        return Some(own);
    }
    if let Some(p) = crate::addons::find_program("yt-dlp") {
        return Some(p);
    }
    let probe = quiet(&mut Command::new("yt-dlp")).arg("--version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    probe.ok().filter(|s| s.success()).map(|_| PathBuf::from("yt-dlp"))
}

/// Licences that allow a clip in any video: public domain, CC0 and CC BY (no ShareAlike, NonCommercial or NoDerivatives).
pub fn licence_ok(l: &str) -> bool {
    let l = l.to_lowercase().replace(['-', '_'], " ");
    if l.contains(" sa") || l.contains("sharealike") || l.contains(" nc") || l.contains("noncommercial") || l.contains(" nd") || l.contains("noderiv") {
        return false;
    }
    l.contains("public domain") || l.contains("publicdomain") || l.contains("cc0") || l.contains("pd ") || l == "pd" || l.contains("pdm")
        || l.contains("cc by") || l.contains("licenses/by/") || l.contains("creative commons attribution") || l.contains("no restrictions")
}

fn secs_of(s: &str) -> Option<f64> {
    // "1:02:03", "12:30", "95", "95.4"
    let parts: Vec<f64> = s.trim().split(':').filter_map(|p| p.trim().parse::<f64>().ok()).collect();
    match parts.len() {
        1 => Some(parts[0]),
        2 => Some(parts[0] * 60.0 + parts[1]),
        3 => Some(parts[0] * 3600.0 + parts[1] * 60.0 + parts[2]),
        _ => None,
    }
}

fn archive(q: &str, n: usize) -> Result<Vec<Value>, String> {
    // Slashes must be escaped inside a wildcard term, or the Archive's search refuses the whole query.
    let lic = r"(licenseurl:*publicdomain* OR licenseurl:*licenses\/by\/* OR collection:prelinger)";
    let query = format!("({q}) AND mediatype:movies AND {lic}");
    let url = format!("https://archive.org/advancedsearch.php?q={}&fl[]=identifier&fl[]=title&fl[]=licenseurl&fl[]=creator&fl[]=runtime&fl[]=year&rows={n}&output=json&sort[]=downloads+desc", enc(&query));
    let v = get(&url)?;
    if v["response"].is_null() {
        return Err(format!("the Archive refused the search: {}", v.to_string().chars().take(160).collect::<String>()));
    }
    Ok(v["response"]["docs"].as_array().cloned().unwrap_or_default().into_iter().filter_map(|d| {
        let id = d["identifier"].as_str()?.to_string();
        let lic = d["licenseurl"].as_str().unwrap_or("public domain (Prelinger Archives)").to_string();
        if !licence_ok(&lic) && !lic.contains("Prelinger") {
            return None;
        }
        Some(json!({ "source": "archive", "id": id, "title": d["title"], "by": d["creator"], "year": d["year"], "seconds": d["runtime"].as_str().and_then(secs_of), "licence": lic, "page": format!("https://archive.org/details/{id}") }))
    }).collect())
}

fn commons(q: &str, n: usize) -> Result<Vec<Value>, String> {
    let url = format!("https://commons.wikimedia.org/w/api.php?action=query&format=json&generator=search&gsrnamespace=6&gsrlimit={}&gsrsearch={}&prop=imageinfo&iiprop=url|size|mime|extmetadata", n * 2, enc(&format!("{q} filetype:video")));
    let v = get(&url)?;
    let mut out = vec![];
    for (_, p) in v["query"]["pages"].as_object().cloned().unwrap_or_default() {
        let ii = &p["imageinfo"][0];
        let meta = &ii["extmetadata"];
        let lic = meta["LicenseShortName"]["value"].as_str().unwrap_or("").to_string();
        if !licence_ok(&lic) {
            continue;
        }
        let strip = |s: &str| -> String {
            let mut o = String::new();
            let mut tag = false;
            for ch in s.chars() {
                match ch {
                    '<' => tag = true,
                    '>' => tag = false,
                    c if !tag => o.push(c),
                    _ => {}
                }
            }
            o.trim().chars().take(120).collect()
        };
        out.push(json!({ "source": "commons", "id": ii["url"], "title": p["title"].as_str().unwrap_or("").trim_start_matches("File:"), "by": strip(meta["Artist"]["value"].as_str().unwrap_or("")), "seconds": ii["duration"].as_f64().map(|d| d.round()), "size": format!("{}x{}", ii["width"], ii["height"]), "licence": lic, "page": ii["descriptionurl"] }));
        if out.len() >= n {
            break;
        }
    }
    Ok(out)
}

fn nasa(q: &str, n: usize) -> Result<Vec<Value>, String> {
    let v = get(&format!("https://images-api.nasa.gov/search?q={}&media_type=video&page_size={n}", enc(q)))?;
    Ok(v["collection"]["items"].as_array().cloned().unwrap_or_default().into_iter().take(n).filter_map(|it| {
        let d = &it["data"][0];
        let id = d["nasa_id"].as_str()?.to_string();
        Some(json!({ "source": "nasa", "id": id, "title": d["title"], "by": d["center"].as_str().map(|c| format!("NASA {c}")).unwrap_or("NASA".into()), "credit_line": d["secondary_creator"], "licence": "public domain (NASA)", "page": format!("https://images.nasa.gov/details/{}", enc(&id)) }))
    }).collect())
}

fn youtube_cc(q: &str, n: usize) -> Result<Vec<Value>, String> {
    // sp=EgIwAQ%3D%3D is YouTube's own "Creative Commons" search filter.
    let url = format!("https://www.youtube.com/results?search_query={}&sp=EgIwAQ%253D%253D", enc(q).replace("%20", "+"));
    let out = crate::download::run(&["--flat-playlist".into(), "-J".into(), "--no-warnings".into(), "--playlist-end".into(), n.to_string()], &url)?;
    let v: Value = serde_json::from_slice(&out).map_err(|_| "YouTube search gave an answer Lara could not read.".to_string())?;
    Ok(v["entries"].as_array().cloned().unwrap_or_default().into_iter().filter_map(|e| {
        let id = e["id"].as_str()?.to_string();
        if id.len() != 11 {
            return None;
        }
        Some(json!({ "source": "youtube", "id": id, "thumb": format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"), "title": e["title"], "by": e["channel"].as_str().or(e["uploader"].as_str()), "seconds": e["duration"], "licence": "Creative Commons BY (checked again on download)", "page": format!("https://www.youtube.com/watch?v={id}") }))
    }).collect())
}

/// Search the free sources (all, or the ones named). Each source's failure is a note, not an error.
pub fn find(query: &str, sources: &[String], per_source: usize) -> (Vec<Value>, Vec<String>) {
    let all = ["youtube", "archive", "commons", "nasa"];
    let want: Vec<&str> = if sources.is_empty() { all.to_vec() } else { all.iter().copied().filter(|s| sources.iter().any(|w| w == s)).collect() };
    let q = query.to_string();
    let handles: Vec<_> = want.iter().map(|s| {
        let (s, q) = (s.to_string(), q.clone());
        std::thread::spawn(move || {
            let r = match s.as_str() {
                "youtube" => youtube_cc(&q, per_source),
                "archive" => archive(&q, per_source),
                "commons" => commons(&q, per_source),
                _ => nasa(&q, per_source),
            };
            (s, r)
        })
    }).collect();
    let (mut results, mut notes) = (vec![], vec![]);
    for h in handles {
        match h.join() {
            Ok((_, Ok(r))) => results.extend(r),
            Ok((s, Err(e))) => notes.push(format!("{s}: {e}")),
            Err(_) => {}
        }
    }
    (results, notes)
}

/// Where a chosen clip's video file is, its licence (checked again) and its credit line.
fn resolve(source: &str, id: &str) -> Result<(Option<String>, String, String), String> {
    match source {
        "archive" => {
            if !id.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c)) {
                return Err("Give the id from find_clips.".into());
            }
            let m = get(&format!("https://archive.org/metadata/{id}"))?;
            let lic = m["metadata"]["licenseurl"].as_str().map(str::to_string).unwrap_or_else(|| {
                let cols = m["metadata"]["collection"].to_string();
                if cols.contains("prelinger") { "public domain (Prelinger Archives)".into() } else { String::new() }
            });
            if !licence_ok(&lic) && !lic.contains("Prelinger") {
                return Err(format!("This film's licence ({lic}) does not allow use in any video."));
            }
            let files = m["files"].as_array().cloned().unwrap_or_default();
            let mp4 = files.iter().filter(|f| f["name"].as_str().map(|n| n.ends_with(".mp4")).unwrap_or(false))
                .min_by_key(|f| { let s: u64 = f["size"].as_str().and_then(|s| s.parse().ok()).unwrap_or(u64::MAX); if s < 4_000_000 { u64::MAX - s } else { s } })
                .and_then(|f| f["name"].as_str()).ok_or("This item has no MP4 file.")?;
            let title = m["metadata"]["title"].as_str().unwrap_or(id);
            Ok((Some(format!("https://archive.org/download/{id}/{}", enc(mp4).replace("%2F", "/"))), lic.clone(), format!("\"{title}\", Internet Archive ({lic}). https://archive.org/details/{id}")))
        }
        "commons" => {
            if !id.starts_with("https://upload.wikimedia.org/") {
                return Err("Give the id (file url) from find_clips.".into());
            }
            let name = id.rsplit('/').next().unwrap_or("");
            let v = get(&format!("https://commons.wikimedia.org/w/api.php?action=query&format=json&titles=File:{}&prop=imageinfo&iiprop=extmetadata", name))?;
            let page = v["query"]["pages"].as_object().and_then(|p| p.values().next().cloned()).unwrap_or_default();
            let meta = &page["imageinfo"][0]["extmetadata"];
            let lic = meta["LicenseShortName"]["value"].as_str().unwrap_or("").to_string();
            if !licence_ok(&lic) {
                return Err(format!("This file's licence ({lic}) does not allow use in any video."));
            }
            let by: String = meta["Artist"]["value"].as_str().unwrap_or("").chars().filter(|c| *c != '\n').collect();
            let by = by.split('<').map(|s| s.rsplit('>').next().unwrap_or(s)).collect::<String>();
            Ok((Some(id.to_string()), lic.clone(), format!("\"{name}\" by {} ({lic}), Wikimedia Commons. https://commons.wikimedia.org/wiki/File:{name}", by.trim())))
        }
        "nasa" => {
            // NASA ids can hold spaces and punctuation; only path and query characters are refused.
            if id.is_empty() || id.chars().any(|c| c.is_control() || "/?#\\".contains(c)) {
                return Err("Give the id from find_clips.".into());
            }
            let v = get(&format!("https://images-api.nasa.gov/asset/{}", enc(id)))?;
            let urls: Vec<String> = v["collection"]["items"].as_array().cloned().unwrap_or_default().iter().filter_map(|i| i["href"].as_str().map(|s| s.replace("http://", "https://").replace(' ', "%20"))).filter(|u| u.ends_with(".mp4")).collect();
            let pick = urls.iter().find(|u| u.contains("~medium")).or_else(|| urls.iter().find(|u| u.contains("~orig"))).or(urls.first()).cloned().ok_or("This NASA item has no MP4 file.")?;
            Ok((Some(pick), "public domain (NASA)".into(), format!("Courtesy NASA ({id}). https://images.nasa.gov/details/{}", enc(id))))
        }
        "youtube" => {
            if id.len() != 11 || !id.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
                return Err("Give the 11-character id from find_clips.".into());
            }
            let out = crate::download::run(&["-J".into(), "--no-warnings".into(), "--skip-download".into()], &format!("https://www.youtube.com/watch?v={id}"))?;
            let v: Value = serde_json::from_slice(&out).map_err(|_| "YouTube did not give the video's details.".to_string())?;
            let lic = v["license"].as_str().unwrap_or("").to_string();
            if !lic.to_lowercase().contains("creative commons") {
                return Err("That video is not under a Creative Commons licence on YouTube; pick another.".into());
            }
            Ok((None, lic, format!("\"{}\" by {} (Creative Commons BY, YouTube). https://www.youtube.com/watch?v={id}", v["title"].as_str().unwrap_or(""), v["channel"].as_str().unwrap_or(""))))
        }
        _ => Err("source must be youtube, archive, commons or nasa (Pexels and Pixabay: get_broll).".into()),
    }
}

/// Download a chosen clip (only the part from `start` to `end` seconds when given) into `dir`.
/// Returns the file and its credit line.
pub fn fetch(source: &str, id: &str, start: Option<f64>, end: Option<f64>, dir: &Path, name: &str) -> Result<(PathBuf, String), String> {
    let (url, _lic, credit) = resolve(source, id)?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("{name}-{}.mp4", crate::agent::unique() % 100_000));
    let part = match (start, end) {
        (Some(s), Some(e)) if e > s => Some((s.max(0.0), e)),
        (Some(s), None) => Some((s.max(0.0), s.max(0.0) + 15.0)),
        _ => None,
    };
    let ok = if source == "youtube" {
        let mut args: Vec<String> = ["--no-warnings", "--no-playlist", "-f", "bv*[height<=1080][ext=mp4]+ba[ext=m4a]/b[ext=mp4]/bv*[height<=1080]+ba/b", "--merge-output-format", "mp4", "-o"].iter().map(|s| s.to_string()).collect();
        args.push(file.display().to_string());
        if let Some((s, e)) = part {
            args.extend(["--download-sections".to_string(), format!("*{s:.2}-{e:.2}"), "--force-keyframes-at-cuts".to_string()]);
        }
        crate::download::run(&args, &format!("https://www.youtube.com/watch?v={id}"))?;
        true
    } else {
        let url = url.unwrap_or_default();
        // FFmpeg reads the clip over the web, takes only the part asked for and writes an MP4 that every tool can read.
        let mut c = crate::ffmpeg::tool("ffmpeg");
        c.args(["-y", "-v", "error"]);
        if let Some((s, _)) = part {
            c.args(["-ss", &format!("{s:.3}")]);
        }
        c.args(["-i", &url]);
        if let Some((s, e)) = part {
            c.args(["-t", &format!("{:.3}", e - s)]);
        }
        c.args(["-map", "0:v:0", "-map", "0:a:0?", "-c:v", "libx264", "-preset", "veryfast", "-crf", "18", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"]).arg(&file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        c.status().map(|s| s.success()).unwrap_or(false)
    };
    if !ok || std::fs::metadata(&file).map(|m| m.len() < 1000).unwrap_or(true) {
        let _ = std::fs::remove_file(&file);
        return Err("The download did not work (the source may be slow or the part asked for may be outside the clip).".into());
    }
    Ok((file, credit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_licences_that_allow_any_use_pass() {
        for ok in ["CC0", "Public domain", "CC BY 4.0", "CC-BY-3.0", "http://creativecommons.org/licenses/by/4.0/", "http://creativecommons.org/publicdomain/mark/1.0/", "Creative Commons Attribution license (reuse allowed)", "public domain (NASA)"] {
            assert!(licence_ok(ok), "{ok}");
        }
        for bad in ["CC BY-SA 4.0", "CC-BY-SA-3.0", "CC BY-NC 4.0", "http://creativecommons.org/licenses/by-nc-nd/4.0/", "http://creativecommons.org/licenses/by-sa/3.0/", "All rights reserved", ""] {
            assert!(!licence_ok(bad), "{bad}");
        }
        assert_eq!(secs_of("1:02:03"), Some(3723.0));
        assert_eq!(secs_of("12:30"), Some(750.0));
        assert_eq!(enc("cat meme"), "cat%20meme");
    }

    /// Live: every source answers and a short part of a public-domain clip downloads.
    /// `cargo test -p lara-media live_free_clips -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_free_clips() {
        let (r, notes) = find("cat", &[], 4);
        eprintln!("{}\nnotes: {notes:?}", serde_json::to_string_pretty(&r).unwrap());
        for s in ["archive", "commons", "nasa", "youtube"] {
            assert!(r.iter().any(|x| x["source"] == s), "no results from {s}: {notes:?}");
        }
        let dir = std::env::temp_dir().join("lara-clip-test");
        let (n, _) = find("rocket launch", &["nasa".into()], 2);
        let id = n[0]["id"].as_str().unwrap();
        let (file, credit) = fetch("nasa", id, Some(1.0), Some(4.0), &dir, "nasa").unwrap();
        let secs = crate::ffmpeg::probe(&file.to_string_lossy()).unwrap()["duration"].as_f64().unwrap_or(0.0);
        eprintln!("{} {secs:.2}s — {credit}", file.display());
        assert!((secs - 3.0).abs() < 0.5);
        let yt = r.iter().find(|x| x["source"] == "youtube").unwrap()["id"].as_str().unwrap().to_string();
        let (file, credit) = fetch("youtube", &yt, Some(0.0), Some(3.0), &dir, "yt").unwrap();
        eprintln!("{} — {credit}", file.display());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
