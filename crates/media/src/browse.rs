//! The media browser: one search over free stock video, pictures, GIFs, music and sound effects, for the
//! window's Stock tab (the agent has the same sources as tools in `stock`).
//!
//! Only material that may go into any video, monetised ones included, is offered for the timeline:
//! - Pexels and Pixabay (their own free licences; the person's free keys),
//! - Openverse pictures and sound (CC0, public domain mark, CC BY: credit the author),
//! - Freesound sound effects (CC0 and CC BY only; the person's free key),
//! - YouTube Creative Commons, Internet Archive, Wikimedia Commons and NASA video (`clips`).
//!
//! Everything else (films, TV, most memes) is searched in Lara's built-in browser window, which shows the web
//! but does not put copyrighted material into the project.

use crate::stock::{download, get_json, safe};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const OPENVERSE: &str = "https://api.openverse.org/v1";

fn q(s: &str) -> String {
    s.trim().bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{b:02X}") }).collect()
}

fn key(name: &str) -> Option<String> {
    crate::ai::Config::load().keys.get(name).cloned().filter(|k| !k.trim().is_empty())
}

fn licence_text(l: &str, v: &str) -> String {
    match l {
        "cc0" => "CC0 (public domain)".into(),
        "pdm" => "Public domain".into(),
        "by" => format!("CC BY {v} (credit the author)").trim().to_string(),
        other => format!("{} {v}", other.to_uppercase()),
    }
}

/// An Openverse search. Without a key it gives at most 20 a page. The licence filter is asked of the server and
/// checked again here (the server sometimes fails on the filter; then it is asked without it).
fn openverse(what: &str, query: &str, page: u32, extra: &str) -> Result<Vec<Value>, String> {
    let base = format!("{OPENVERSE}/{what}/?q={}&page_size=20&page={page}&mature=false{extra}", q(query));
    let filtered = || get_json(&format!("{base}&license=cc0,pdm,by"), None).ok().filter(|v| v["results"].is_array());
    let v = match filtered().or_else(filtered) {
        Some(v) => v,
        None => get_json(&base, None)?,
    };
    if !v["results"].is_array() {
        return Err(v["detail"].as_str().or(v["error"].as_str()).unwrap_or("Openverse gave no results list").to_string());
    }
    Ok(v["results"].as_array().into_iter().flatten().filter(|r| ["cc0", "pdm", "by"].contains(&r["license"].as_str().unwrap_or(""))).cloned().collect())
}

fn openverse_images(query: &str, page: u32, gif: bool) -> Result<Vec<Value>, String> {
    let found = openverse("images", query, page, if gif { "&extension=gif" } else { "" })?;
    Ok(found.iter().map(|r| {
        let lic = licence_text(r["license"].as_str().unwrap_or(""), r["license_version"].as_str().unwrap_or(""));
        json!({ "source": "openverse", "id": r["id"], "kind": "image", "title": r["title"], "by": r["creator"], "thumb": r["thumbnail"], "preview": r["url"],
            "width": r["width"], "height": r["height"], "licence": lic, "page": r["foreign_landing_url"],
            "credit": r["attribution"].as_str().map(str::to_string).unwrap_or_else(|| format!("\"{}\" by {} ({lic})", r["title"].as_str().unwrap_or(""), r["creator"].as_str().unwrap_or(""))), "ext": r["filetype"] })
    }).collect())
}

/// Wikimedia Commons pictures (`gif`: animated GIFs only), free licences only.
fn commons_images(query: &str, page: u32, gif: bool) -> Result<Vec<Value>, String> {
    let mime = if gif { "filemime:image/gif" } else { "filetype:bitmap" };
    let offset = (page.max(1) - 1) * 20;
    let url = format!("https://commons.wikimedia.org/w/api.php?action=query&generator=search&gsrsearch={}&gsrnamespace=6&gsrlimit=20&gsroffset={offset}&prop=imageinfo&iiprop=url%7Cextmetadata%7Csize&iiurlwidth=360&iiextmetadatafilter=LicenseShortName%7CArtist&format=json", q(&format!("{mime} {query}")));
    let v = get_json(&url, None)?;
    let mut pages: Vec<&Value> = v["query"]["pages"].as_object().into_iter().flatten().map(|(_, p)| p).collect();
    pages.sort_by_key(|p| p["index"].as_u64().unwrap_or(0));
    Ok(pages.into_iter().filter_map(|p| {
        let ii = &p["imageinfo"][0];
        let lic = ii["extmetadata"]["LicenseShortName"]["value"].as_str().unwrap_or("").to_string();
        if !crate::clips::licence_ok(&lic) {
            return None;
        }
        let by: String = ii["extmetadata"]["Artist"]["value"].as_str().unwrap_or("").split('<').map(|s| s.rsplit('>').next().unwrap_or(s)).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
        let file = p["title"].as_str().unwrap_or("").trim_start_matches("File:").to_string();
        let url = ii["url"].as_str()?.split('?').next()?.to_string();
        Some(json!({ "source": "commons", "id": url, "kind": "image", "title": file, "by": by, "thumb": ii["thumburl"], "preview": ii["thumburl"], "url": url,
            "width": ii["width"], "height": ii["height"], "seconds": ii["duration"], "licence": lic, "page": ii["descriptionurl"],
            "credit": format!("\"{file}\" by {by} ({lic}), Wikimedia Commons"), "ext": url.rsplit('.').next().unwrap_or("jpg").to_lowercase() }))
    }).collect())
}

fn openverse_audio(query: &str, page: u32, category: &str) -> Result<Vec<Value>, String> {
    // Openverse files sound effects under no category; most come from Freesound, so that source is asked for.
    let extra = if category == "sound_effect" { "&source=freesound".to_string() } else { format!("&category={category}") };
    let found = openverse("audio", query, page, &extra)?;
    Ok(found.iter().map(|r| {
        let lic = licence_text(r["license"].as_str().unwrap_or(""), r["license_version"].as_str().unwrap_or(""));
        json!({ "source": "openverse", "id": r["id"], "kind": "audio", "title": r["title"], "by": r["creator"], "thumb": r["thumbnail"], "preview": r["url"],
            "seconds": r["duration"].as_f64().map(|d| (d / 100.0).round() / 10.0), "licence": lic, "page": r["foreign_landing_url"],
            "credit": r["attribution"].as_str().map(str::to_string).unwrap_or_else(|| format!("\"{}\" by {} ({lic})", r["title"].as_str().unwrap_or(""), r["creator"].as_str().unwrap_or(""))), "ext": r["filetype"] })
    }).collect())
}

fn pexels(query: &str, page: u32, video: bool, portrait: bool) -> Result<Vec<Value>, String> {
    let k = key("pexels").ok_or("No Pexels key (free at pexels.com/api; paste it in Settings).")?;
    let o = if portrait { "&orientation=portrait" } else { "" };
    if video {
        let v = get_json(&format!("https://api.pexels.com/videos/search?query={}&per_page=20&page={page}{o}", q(query)), Some(format!("Authorization: {k}")))?;
        Ok(v["videos"].as_array().into_iter().flatten().filter_map(|it| {
            let files = it["video_files"].as_array()?;
            let best = files.iter().filter(|f| f["file_type"] == "video/mp4" && f["width"].as_u64().unwrap_or(0) <= 1920).max_by_key(|f| f["width"].as_u64().unwrap_or(0))?;
            let small = files.iter().filter(|f| f["file_type"] == "video/mp4").min_by_key(|f| f["width"].as_u64().unwrap_or(9999)).unwrap_or(best);
            Some(json!({ "source": "pexels", "id": it["id"].to_string(), "kind": "video", "title": it["url"].as_str().unwrap_or("").trim_end_matches('/').rsplit('/').next().unwrap_or("").replace('-', " "), "by": it["user"]["name"], "thumb": it["image"], "preview": small["link"], "url": best["link"],
                "seconds": it["duration"], "width": best["width"], "height": best["height"], "licence": "Pexels licence (free, no credit needed)", "page": it["url"], "credit": format!("Video by {} on Pexels", it["user"]["name"].as_str().unwrap_or("")), "ext": "mp4" }))
        }).collect())
    } else {
        let v = get_json(&format!("https://api.pexels.com/v1/search?query={}&per_page=24&page={page}{o}", q(query)), Some(format!("Authorization: {k}")))?;
        Ok(v["photos"].as_array().into_iter().flatten().map(|p| json!({ "source": "pexels", "id": p["id"].to_string(), "kind": "image", "title": p["alt"], "by": p["photographer"], "thumb": p["src"]["medium"], "preview": p["src"]["large"], "url": p["src"]["large2x"],
            "width": p["width"], "height": p["height"], "licence": "Pexels licence (free, no credit needed)", "page": p["url"], "credit": format!("Photo by {} on Pexels", p["photographer"].as_str().unwrap_or("")), "ext": "jpg" })).collect())
    }
}

fn pixabay(query: &str, page: u32, video: bool) -> Result<Vec<Value>, String> {
    let k = key("pixabay").ok_or("No Pixabay key (free at pixabay.com/api/docs; paste it in Settings).")?;
    if video {
        let v = get_json(&format!("https://pixabay.com/api/videos/?key={k}&q={}&per_page=20&page={page}&safesearch=true", q(query)), None)?;
        Ok(v["hits"].as_array().into_iter().flatten().filter_map(|it| {
            let f = &it["videos"]["medium"];
            let url = f["url"].as_str().filter(|u| !u.is_empty())?;
            Some(json!({ "source": "pixabay", "id": it["id"].to_string(), "kind": "video", "title": it["tags"], "by": it["user"], "thumb": f["thumbnail"], "preview": it["videos"]["tiny"]["url"], "url": url,
                "seconds": it["duration"], "width": f["width"], "height": f["height"], "licence": "Pixabay licence (free, no credit needed)", "page": it["pageURL"], "credit": format!("Video by {} on Pixabay", it["user"].as_str().unwrap_or("")), "ext": "mp4" }))
        }).collect())
    } else {
        let v = get_json(&format!("https://pixabay.com/api/?key={k}&q={}&per_page=24&page={page}&safesearch=true", q(query)), None)?;
        Ok(v["hits"].as_array().into_iter().flatten().map(|p| json!({ "source": "pixabay", "id": p["id"].to_string(), "kind": "image", "title": p["tags"], "by": p["user"], "thumb": p["webformatURL"], "preview": p["webformatURL"], "url": p["largeImageURL"],
            "width": p["imageWidth"], "height": p["imageHeight"], "licence": "Pixabay licence (free, no credit needed)", "page": p["pageURL"], "credit": format!("Image by {} on Pixabay", p["user"].as_str().unwrap_or("")), "ext": "jpg" })).collect())
    }
}

fn freesound(query: &str, page: u32) -> Result<Vec<Value>, String> {
    let k = key("freesound").ok_or("No Freesound key (free at freesound.org/apiv2/apply; paste it in Settings).")?;
    let filter = q("license:(\"Creative Commons 0\" OR \"Attribution\")");
    let v = get_json(&format!("https://freesound.org/apiv2/search/text/?query={}&token={k}&fields=id,name,username,license,previews,duration,url,images&filter={filter}&page_size=24&page={page}", q(query)), None)?;
    Ok(v["results"].as_array().into_iter().flatten().map(|r| {
        let lic = if r["license"].as_str().unwrap_or("").contains("zero") { "CC0 (public domain)" } else { "CC BY (credit the author)" };
        json!({ "source": "freesound", "id": r["id"].to_string(), "kind": "audio", "title": r["name"], "by": r["username"], "thumb": r["images"]["waveform_m"], "preview": r["previews"]["preview-hq-mp3"], "url": r["previews"]["preview-hq-mp3"],
            "seconds": r["duration"].as_f64().map(|d| (d * 10.0).round() / 10.0), "licence": lic, "page": r["url"], "credit": format!("\"{}\" by {} on Freesound ({lic})", r["name"].as_str().unwrap_or(""), r["username"].as_str().unwrap_or("")), "ext": "mp3" })
    }).collect())
}

fn clips(query: &str, sources: &[&str]) -> (Vec<Value>, Vec<String>) {
    let (found, notes) = crate::clips::find(query, &sources.iter().map(|s| s.to_string()).collect::<Vec<_>>(), 8);
    (found.into_iter().map(|mut c| {
        c["kind"] = json!("video");
        if c["credit"].is_null() {
            c["credit"] = json!(format!("{} ({})", c["title"].as_str().unwrap_or(""), c["source"].as_str().unwrap_or("")));
        }
        c
    }).collect(), notes)
}

/// Search one kind: `video`, `image`, `gif`, `music` or `sfx`. `sources` limits which are asked (empty: all).
/// Each source runs at once; one that fails or has no key is a note, not an error.
pub fn search(kind: &str, query: &str, page: u32, sources: &[String], portrait: bool) -> Value {
    let query = query.trim();
    if query.is_empty() {
        return json!({ "results": [], "notes": ["Type what you are looking for."] });
    }
    let page = page.max(1);
    let want = |s: &str| sources.is_empty() || sources.iter().any(|x| x == s);
    type Job = Box<dyn FnOnce() -> (Vec<Value>, Vec<String>) + Send>;
    let one = |name: &'static str, f: Box<dyn FnOnce() -> Result<Vec<Value>, String> + Send>| -> Job {
        Box::new(move || match f() {
            Ok(r) => (r, vec![]),
            // A service that is down answers with an error page, not results.
            Err(e) if e.contains("error code") || e.contains("unexpected") || e.contains("could not be reached") => (vec![], vec![format!("{name} is not answering right now; the other sources were searched.")]),
            Err(e) => (vec![], vec![format!("{name}: {e}")]),
        })
    };
    let qs = query.to_string();
    let mut jobs: Vec<Job> = vec![];
    match kind {
        "video" => {
            if want("pexels") && key("pexels").is_some() { let q = qs.clone(); jobs.push(one("Pexels", Box::new(move || pexels(&q, page, true, portrait)))); }
            if want("pixabay") && key("pixabay").is_some() { let q = qs.clone(); jobs.push(one("Pixabay", Box::new(move || pixabay(&q, page, true)))); }
            if page == 1 {
                let srcs: Vec<&'static str> = ["youtube", "archive", "commons", "nasa"].into_iter().filter(|s| want(s)).collect();
                if !srcs.is_empty() { let q = qs.clone(); jobs.push(Box::new(move || clips(&q, &srcs))); }
            }
        }
        "image" => {
            if want("openverse") { let q = qs.clone(); jobs.push(one("Openverse", Box::new(move || openverse_images(&q, page, false)))); }
            if want("commons") { let q = qs.clone(); jobs.push(one("Wikimedia Commons", Box::new(move || commons_images(&q, page, false)))); }
            if want("pexels") && key("pexels").is_some() { let q = qs.clone(); jobs.push(one("Pexels", Box::new(move || pexels(&q, page, false, portrait)))); }
            if want("pixabay") && key("pixabay").is_some() { let q = qs.clone(); jobs.push(one("Pixabay", Box::new(move || pixabay(&q, page, false)))); }
        }
        "gif" => {
            let q = qs.clone();
            jobs.push(one("Wikimedia Commons", Box::new(move || commons_images(&q, page, true))));
            if want("openverse") { let q = qs.clone(); jobs.push(one("Openverse", Box::new(move || openverse_images(&q, page, true)))); }
        }
        "music" => {
            let q = qs.clone();
            jobs.push(one("Openverse", Box::new(move || openverse_audio(&q, page, "music"))));
        }
        "sfx" => {
            if want("openverse") { let q = qs.clone(); jobs.push(one("Openverse", Box::new(move || openverse_audio(&q, page, "sound_effect")))); }
            if want("freesound") && key("freesound").is_some() { let q = qs.clone(); jobs.push(one("Freesound", Box::new(move || freesound(&q, page)))); }
        }
        _ => return json!({ "results": [], "notes": [format!("Lara does not search for \"{kind}\".")] }),
    }
    let mut missing_keys = vec![];
    for (k, n) in [("pexels", "Pexels"), ("pixabay", "Pixabay"), ("freesound", "Freesound")] {
        let used_for = match k { "freesound" => kind == "sfx", _ => kind == "video" || kind == "image" };
        if used_for && key(k).is_none() {
            missing_keys.push(n);
        }
    }
    let outs: Vec<(Vec<Value>, Vec<String>)> = std::thread::scope(|s| {
        let hs: Vec<_> = jobs.into_iter().map(|j| s.spawn(j)).collect();
        hs.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    // Sources take turns in the list, so one does not bury the others.
    let mut lists: Vec<std::collections::VecDeque<Value>> = vec![];
    let mut notes = vec![];
    for (r, n) in outs {
        lists.push(r.into());
        notes.extend(n);
    }
    let mut results = vec![];
    while lists.iter().any(|l| !l.is_empty()) {
        for l in lists.iter_mut() {
            if let Some(x) = l.pop_front() {
                results.push(x);
            }
        }
    }
    if !missing_keys.is_empty() {
        notes.push(format!("More results with free keys for {} (Settings).", missing_keys.join(", ")));
    }
    json!({ "results": results, "notes": notes })
}

/// Where downloads go: the project's folder when it is saved, else Lara's own.
pub fn stock_dir(project_dir: Option<&Path>) -> PathBuf {
    match project_dir {
        Some(p) => p.join("Lara stock"),
        None => crate::settings::data_dir().join("stock"),
    }
}

/// Download a result into `dir` (for long clips only `start`..`end` seconds), checking the licence again where the
/// source can say. Returns the file and its credit line; the credit is also added to `CREDITS.txt` there.
pub fn fetch(item: &Value, dir: &Path, start: Option<f64>, end: Option<f64>) -> Result<(PathBuf, String), String> {
    let source = item["source"].as_str().unwrap_or("");
    let id = item["id"].as_str().map(str::to_string).unwrap_or_else(|| item["id"].to_string());
    let name = safe(item["title"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or(source));
    let name = if name.is_empty() { source.to_string() } else { name };
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let (file, credit) = match source {
        "commons" if item["kind"] == "image" => {
            if !id.starts_with("https://upload.wikimedia.org/") {
                return Err("That item has no Wikimedia file address.".into());
            }
            let file = id.rsplit('/').next().unwrap_or("");
            let v = get_json(&format!("https://commons.wikimedia.org/w/api.php?action=query&format=json&titles=File:{}&prop=imageinfo&iiprop=extmetadata&iiextmetadatafilter=LicenseShortName", file), None)?;
            let lic = v["query"]["pages"].as_object().and_then(|p| p.values().next()).map(|p| p["imageinfo"][0]["extmetadata"]["LicenseShortName"]["value"].as_str().unwrap_or("").to_string()).unwrap_or_default();
            if !crate::clips::licence_ok(&lic) {
                return Err(format!("Its licence ({lic}) does not allow use in any video."));
            }
            let ext = item["ext"].as_str().filter(|e| e.len() <= 5 && e.chars().all(char::is_alphanumeric)).unwrap_or("jpg");
            let f = dir.join(format!("{name}-{}.{ext}", crate::agent::unique() % 10_000));
            download(&id, &f)?;
            (f, format!("{} {}", item["credit"].as_str().unwrap_or(""), item["page"].as_str().unwrap_or("")).trim().to_string())
        }
        "youtube" | "archive" | "commons" | "nasa" => crate::clips::fetch(source, &id, start, end, dir, &name)?,
        "openverse" => {
            if !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
                return Err("That item has no Openverse id.".into());
            }
            let what = if item["kind"] == "audio" { "audio" } else { "images" };
            let r = get_json(&format!("{OPENVERSE}/{what}/{id}/"), None)?;
            let lic = r["license"].as_str().unwrap_or("");
            if !["cc0", "pdm", "by"].contains(&lic) {
                return Err(format!("Its licence ({lic}) does not allow use in any video."));
            }
            let ext = r["filetype"].as_str().filter(|e| e.len() <= 5 && e.chars().all(char::is_alphanumeric)).unwrap_or(if what == "audio" { "mp3" } else { "jpg" });
            let f = dir.join(format!("{name}-{}.{ext}", &id[..8.min(id.len())]));
            if !f.exists() {
                download(r["url"].as_str().unwrap_or(""), &f)?;
            }
            let credit = r["attribution"].as_str().map(str::to_string).unwrap_or_else(|| item["credit"].as_str().unwrap_or("").to_string());
            (f, format!("{} Source: {}", credit.lines().next().unwrap_or(""), r["foreign_landing_url"].as_str().unwrap_or("")))
        }
        "pexels" | "pixabay" | "freesound" => {
            let url = item["url"].as_str().unwrap_or("");
            let allowed = ["https://videos.pexels.com/", "https://images.pexels.com/", "https://player.vimeo.com/", "https://cdn.pixabay.com/", "https://pixabay.com/", "https://cdn.freesound.org/", "https://freesound.org/"];
            if !allowed.iter().any(|a| url.starts_with(a)) {
                return Err("That download address is not from the stock site.".into());
            }
            let ext = item["ext"].as_str().filter(|e| e.len() <= 4 && e.chars().all(char::is_alphanumeric)).unwrap_or("mp4");
            let f = dir.join(format!("{name}-{}-{}.{ext}", safe(&id), crate::agent::unique() % 10_000));
            download(url, &f)?;
            (f, format!("{} {}", item["credit"].as_str().unwrap_or(""), item["page"].as_str().unwrap_or("")).trim().to_string())
        }
        _ => return Err(format!("Lara cannot download from \"{source}\".")),
    };
    // An animated GIF becomes a short MP4, so it moves on the timeline like any clip.
    let file = if file.extension().map_or(false, |e| e.eq_ignore_ascii_case("gif")) { gif_to_video(&file).unwrap_or(file) } else { file };
    let credits = dir.join("CREDITS.txt");
    let old = std::fs::read_to_string(&credits).unwrap_or_default();
    if !old.contains(&credit) {
        let _ = std::fs::write(&credits, format!("{old}{credit}\n"));
    }
    Ok((file, credit))
}

/// An animated GIF as an MP4 (even size, every frame kept); a GIF with one frame stays as it is.
fn gif_to_video(gif: &Path) -> Option<PathBuf> {
    let mut p = crate::ffmpeg::tool("ffprobe");
    p.args(["-v", "error", "-count_packets", "-select_streams", "v:0", "-show_entries", "stream=nb_read_packets", "-of", "csv=p=0"]).arg(gif);
    let frames: u64 = String::from_utf8_lossy(&p.output().ok()?.stdout).trim().parse().ok()?;
    if frames < 2 {
        return None;
    }
    let out = gif.with_extension("mp4");
    let mut c = crate::ffmpeg::tool("ffmpeg");
    c.args(["-y", "-v", "error", "-i"]).arg(gif).args(["-movflags", "+faststart", "-pix_fmt", "yuv420p", "-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2", "-c:v", "libx264", "-crf", "18"]).arg(&out);
    let ok = c.output().map(|o| o.status.success()).unwrap_or(false) && std::fs::metadata(&out).map(|m| m.len() > 1000).unwrap_or(false);
    if ok {
        let _ = std::fs::remove_file(gif);
        Some(out)
    } else {
        let _ = std::fs::remove_file(&out);
        None
    }
}

/// Web searches for what is not free to use, opened in Lara's browser window.
pub fn web_search(site: &str, query: &str) -> Option<String> {
    let s = q(query);
    Some(match site {
        "youtube" => format!("https://www.youtube.com/results?search_query={s}"),
        "google" => format!("https://www.google.com/search?q={s}"),
        "images" => format!("https://www.google.com/search?tbm=isch&q={s}"),
        "giphy" => format!("https://giphy.com/search/{}", query.trim().replace(' ', "-")),
        "tenor" => format!("https://tenor.com/search/{}-gifs", query.trim().replace(' ', "-")),
        "kym" => format!("https://knowyourmeme.com/search?q={s}"),
        "imdb" => format!("https://www.imdb.com/find/?q={s}"),
        "pixabay" => format!("https://pixabay.com/videos/search/{}/", query.trim().replace(' ', "%20")),
        "pexels" => format!("https://www.pexels.com/search/videos/{}/", query.trim().replace(' ', "%20")),
        "vimeo" => format!("https://vimeo.com/search?q={s}"),
        "tiktok" => format!("https://www.tiktok.com/search?q={s}"),
        "instagram" => format!("https://www.instagram.com/explore/search/keyword/?q={s}"),
        "reddit" => format!("https://www.reddit.com/search/?q={s}"),
        "pinterest" => format!("https://www.pinterest.com/search/pins/?q={s}"),
        "x" => format!("https://x.com/search?q={s}"),
        "freesound" => format!("https://freesound.org/search/?q={s}"),
        "archive" => format!("https://archive.org/search?query={s}"),
        "commons" => format!("https://commons.wikimedia.org/w/index.php?search={s}"),
        "spotify" => format!("https://open.spotify.com/search/{}", query.trim().replace(' ', "%20")),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_explain_what_is_missing_and_web_searches_are_built() {
        assert_eq!(search("video", "  ", 1, &[], false)["notes"][0], "Type what you are looking for.");
        assert!(search("films", "cat", 1, &[], false)["notes"][0].as_str().unwrap().contains("does not search"));
        assert_eq!(web_search("youtube", "funny cat"), Some("https://www.youtube.com/results?search_query=funny+cat".into()));
        assert_eq!(web_search("giphy", "mind blown"), Some("https://giphy.com/search/mind-blown".into()));
        assert!(web_search("nowhere", "x").is_none());
        let bad = json!({ "source": "pexels", "id": "1", "url": "https://evil.example/x.mp4", "title": "x" });
        assert!(fetch(&bad, &std::env::temp_dir(), None, None).unwrap_err().contains("not from the stock site"));
    }

    #[test]
    fn an_animated_gif_becomes_a_video_and_a_still_one_stays() {
        let dir = std::env::temp_dir().join(format!("lara-gif-{}", crate::agent::unique()));
        std::fs::create_dir_all(&dir).unwrap();
        let moving = dir.join("moving.gif");
        let still = dir.join("still.gif");
        let ok = crate::ffmpeg::tool("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "testsrc=size=160x120:rate=10:duration=1"]).arg(&moving).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            eprintln!("ffmpeg is not here; skipped");
            return;
        }
        crate::ffmpeg::tool("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "testsrc=size=160x120:rate=10:duration=0.1", "-frames:v", "1"]).arg(&still).status().unwrap();
        let v = gif_to_video(&moving).expect("converted");
        assert_eq!(v.extension().unwrap(), "mp4");
        assert!(!moving.exists(), "the GIF is replaced");
        let secs = crate::ffmpeg::probe(&v.to_string_lossy()).unwrap()["duration"].as_f64().unwrap();
        assert!((secs - 1.0).abs() < 0.2, "{secs}");
        assert!(gif_to_video(&still).is_none() && still.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Live: Openverse pictures, GIFs and sound come back with free licences, and a picture downloads with its
    /// credit. `cargo test -p lara-media live_browse -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_browse() {
        // Openverse is often slow or failing (504s); at least most kinds must answer.
        let mut answered = 0;
        for kind in ["image", "gif", "music", "sfx"] {
            let r = search(kind, "ocean", 1, &["openverse".into(), "commons".into()], false);
            let n = r["results"].as_array().unwrap().len();
            eprintln!("{kind}: {n} results; notes {}", r["notes"]);
            assert!(r["results"].as_array().unwrap().iter().all(|x| !x["licence"].as_str().unwrap_or("").to_lowercase().contains("nc")), "no non-commercial licences");
            answered += (n > 0) as usize;
        }
        assert!(answered >= 3, "{answered} of 4 kinds answered");
        let r = search("gif", "lighthouse", 1, &["commons".into()], false);
        let dir = std::env::temp_dir().join(format!("lara-browse-{}", crate::agent::unique()));
        let (f, credit) = match fetch(&r["results"][0], &dir, None, None) {
            Err(e) if e.contains("too many requests") => {
                eprintln!("Wikimedia is rate-limiting this address; the download was not checked: {e}");
                return;
            }
            x => x.unwrap(),
        };
        eprintln!("{} — {credit}", f.display());
        assert!(std::fs::metadata(&f).unwrap().len() > 1000);
        assert!(std::fs::read_to_string(dir.join("CREDITS.txt")).unwrap().contains(&credit));
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The chat can open a page in Lara's browser window, for the person to look at, sign in or pick something there.
pub struct Browser;

impl crate::agent::Plugin for Browser {
    fn name(&self) -> &str {
        "browser"
    }
    fn tools(&self, _v: &crate::agent::View) -> Vec<crate::agent::ToolDef> {
        vec![crate::agent::ToolDef::new(
            "open_browser",
            "Open a web page in Lara's own browser window, in front of the person: a reference they should watch, a page where they sign in or choose something, an app you started on localhost, or a search (`url` may be plain search words). It shows the page to the person; to read a page yourself use web_search or fetch_url instead.",
            json!({ "type": "object", "properties": { "url": { "type": "string" } }, "required": ["url"] }),
            crate::agent::Kind::Read,
        )]
    }
    fn call(&self, name: &str, args: &Value, cx: &crate::agent::Cx) -> Option<crate::agent::Out> {
        if name != "open_browser" {
            return None;
        }
        Some(match browser_url(args["url"].as_str().unwrap_or("")) {
            Some(url) => {
                (cx.rt.emit)(crate::ai::Event::OpenWeb(url.clone()));
                crate::agent::Out::ok(json!({ "opened": url }))
            }
            None => crate::agent::Out::fail("Give a web address or search words.".to_string()),
        })
    }
}

/// An address for the browser: http(s) as given, a bare domain made https, anything else a web search.
pub fn browser_url(s: &str) -> Option<String> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let low = s.to_ascii_lowercase();
    if low.starts_with("https://") || low.starts_with("http://") {
        return Some(s.to_string());
    }
    if !s.contains(' ') && s.contains('.') && !low.contains(':') {
        return Some(format!("https://{s}"));
    }
    Some(format!("https://www.google.com/search?q={}", s.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{b:02X}") }).collect::<String>()))
}

#[cfg(test)]
mod browser_tests {
    #[test]
    fn addresses_and_searches() {
        assert_eq!(super::browser_url("https://x.com/a").as_deref(), Some("https://x.com/a"));
        assert_eq!(super::browser_url("github.com/D3voz").as_deref(), Some("https://github.com/D3voz"));
        assert_eq!(super::browser_url("cat memes").as_deref(), Some("https://www.google.com/search?q=cat+memes"));
        assert_eq!(super::browser_url("javascript:alert(1)").as_deref(), Some("https://www.google.com/search?q=javascript%3Aalert%281%29"));
        assert!(super::browser_url("  ").is_none());
    }
}
