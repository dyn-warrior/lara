//! Pictures and video made by AI models, with whichever key the person has: OpenRouter (every model it lists),
//! OpenAI (GPT Image) or Google (Nano Banana pictures, Gemini Omni video). Direct models carry their maker in the
//! id ("openai:gpt-image-2.6-flare", "google:gemini-omni-1.2-flash"); other ids are OpenRouter's.
//!
//! - Pictures: `POST /images` (GPT Image 2 by default: about $0.004 a picture at low quality).
//! - Video: `POST /videos` starts a job, `GET /videos/{id}` until it is done, then `/videos/{id}/content` is
//!   downloaded. A clip costs tens of cents or more, so Lara makes one only when the person asks, and asks them
//!   first with the estimated price.
//!
//! The model lists come live from OpenRouter (kept for 12 hours), so new models show up without a new Lara. The
//! calls are made with curl, and the key goes in through its standard input, never the command line.

use crate::agent::{Cx, Kind, Out, Plugin, ToolDef, View};
use crate::ai::{Config, Generation};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::time::Duration;

const BASE: &str = "https://openrouter.ai/api/v1";

/// One HTTPS call with a bearer key (OpenRouter, OpenAI). With `save_to`, the answer is written to that file.
fn call(key: &str, method: &str, url: &str, body: Option<&Value>, save_to: Option<&Path>, max_secs: u32) -> Result<(u16, String), String> {
    if key.trim().is_empty() {
        return Err("No API key for image and video generation.".into());
    }
    let k = key.replace(['"', '\\', '\r', '\n'], "");
    let headers = [format!("Authorization: Bearer {k}"), "Content-Type: application/json".to_string()];
    request(&headers, method, url, body.map(Payload::Json).unwrap_or(Payload::None), save_to, max_secs)
}

/// What a request sends.
enum Payload<'a> {
    None,
    Json(&'a Value),
    /// Multipart form: text fields, then files.
    Form(Vec<(String, String)>, Vec<(String, PathBuf)>),
}

/// One HTTPS call through curl. The headers (which hold the key) go in through curl's standard input, never the
/// command line.
fn request(headers: &[String], method: &str, url: &str, payload: Payload, save_to: Option<&Path>, max_secs: u32) -> Result<(u16, String), String> {
    let dir = crate::settings::cache_dir();
    let _ = std::fs::create_dir_all(&dir);
    let tmp = dir.join(format!("gen-request-{}-{}.json", std::process::id(), crate::agent::unique()));
    let mut c = std::process::Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c.args(["-sS", "-L", "--max-time", &max_secs.to_string(), "--connect-timeout", "30", "-K", "-", "-X", method, "-w", "\n@@HTTP:%{http_code}"]);
    match &payload {
        Payload::None => {}
        Payload::Json(b) => {
            std::fs::write(&tmp, b.to_string()).map_err(|e| format!("Lara could not prepare the request ({e})."))?;
            c.arg("--data-binary").arg(format!("@{}", tmp.display()));
        }
        Payload::Form(fields, files) => {
            for (k, v) in fields {
                c.arg("--form-string").arg(format!("{k}={v}"));
            }
            for (k, p) in files {
                c.arg("-F").arg(format!("{k}=@{}", p.display()));
            }
        }
    }
    if let Some(p) = save_to {
        c.arg("-o").arg(p);
    }
    c.arg(url).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let out = (|| {
        let mut child = c.spawn().map_err(|e| format!("Lara could not start curl ({e})."))?;
        {
            let mut stdin = child.stdin.take().ok_or("curl did not start properly.")?;
            let mut cfg: String = headers.iter().map(|h| format!("header = \"{}\"\n", h.replace(['"', '\\', '\r', '\n'], ""))).collect();
            cfg.push_str("header = \"User-Agent: lara\"\n");
            stdin.write_all(cfg.as_bytes()).map_err(|e| e.to_string())?;
        }
        child.wait_with_output().map_err(|e| e.to_string())
    })();
    let _ = std::fs::remove_file(&tmp);
    let out = out?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let (body, code) = text.rsplit_once("@@HTTP:").unwrap_or((&text, "0"));
    let code: u16 = code.trim().parse().unwrap_or(0);
    if code == 0 {
        let e = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Could not reach the AI service ({}).", e.lines().next().unwrap_or("no answer").trim()));
    }
    Ok((code, body.trim_end().to_string()))
}

/// A sentence for a refused call.
fn explain(code: u16, body: &str) -> String {
    let said = serde_json::from_str::<Value>(body.trim()).ok().and_then(|v| v["error"]["message"].as_str().or(v["error"].as_str()).map(str::to_string)).unwrap_or_else(|| body.chars().take(300).collect());
    match code {
        401 => format!("The API key was not accepted ({said})."),
        402 => format!("Out of AI credit ({said})."),
        429 => format!("The AI service is busy. Try again shortly ({said})."),
        _ => format!("The AI service refused the request ({code}): {said}"),
    }
}

fn get_json(key: &str, url: &str, max_secs: u32) -> Result<Value, String> {
    let (code, body) = call(key, "GET", url, None, None, max_secs)?;
    if code != 200 {
        return Err(explain(code, &body));
    }
    serde_json::from_str(&body).map_err(|_| "OpenRouter answered in a form Lara could not read.".to_string())
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string).or_else(|| x.as_i64().map(|n| n.to_string()))).collect()).unwrap_or_default()
}

/// A picture model, in the few words the pickers need.
fn image_entry(m: &Value) -> Value {
    let sp = &m["supported_parameters"];
    json!({ "id": m["id"], "name": m["name"], "aspects": strings(&sp["aspect_ratio"]["values"]), "resolutions": strings(&sp["resolution"]["values"]),
        "qualities": strings(&sp["quality"]["values"]), "references": sp["input_references"]["max"].as_u64().unwrap_or(0) })
}

/// A video model: what it can make and what it costs.
fn video_entry(m: &Value) -> Value {
    let durations: Vec<i64> = m["supported_durations"].as_array().map(|a| a.iter().filter_map(Value::as_i64).filter(|d| *d > 0).collect()).unwrap_or_default();
    json!({ "id": m["id"], "name": m["name"], "resolutions": strings(&m["supported_resolutions"]), "aspects": strings(&m["supported_aspect_ratios"]),
        "durations": durations, "audio": m["generate_audio"], "frames": strings(&m["supported_frame_images"]), "prices": m["pricing_skus"],
        "inputs": m["input_modalities"].as_array().map(|a| a.iter().filter_map(|x| x["type"].as_str().map(str::to_string)).collect::<Vec<_>>()).unwrap_or_default(),
        "needs": strings(&m["required_input_modalities"]) })
}

/// OpenRouter's picture ("images") or video ("videos") models, from a copy kept for 12 hours unless `fresh`.
pub fn models(key: &str, kind: &str, fresh: bool) -> Result<Vec<Value>, String> {
    let file = crate::settings::cache_dir().join(format!("openrouter-{kind}-models.json"));
    let young = std::fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map(|a| a < Duration::from_secs(12 * 3600)).unwrap_or(false);
    let raw: Value = match (!fresh && young).then(|| std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok())).flatten() {
        Some(v) => v,
        None => {
            let v = get_json(key, &format!("{BASE}/{kind}/models"), 60)?;
            let _ = std::fs::create_dir_all(crate::settings::cache_dir());
            let _ = std::fs::write(&file, v.to_string());
            v
        }
    };
    let list = raw["data"].as_array().cloned().unwrap_or_default();
    Ok(list.iter().map(|m| if kind == "videos" { video_entry(m) } else { image_entry(m) }).collect())
}

/// Every chat model OpenRouter offers (for the advisor and workhorse pickers): id, name, context, price per million
/// tokens in and out, and whether it sees pictures and calls tools. Kept for 12 hours unless `fresh`.
/// (Asked with the OpenRouter key.)
pub fn chat_models(key: &str, fresh: bool) -> Result<Vec<Value>, String> {
    let file = crate::settings::cache_dir().join("openrouter-chat-models.json");
    let young = std::fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map(|a| a < Duration::from_secs(12 * 3600)).unwrap_or(false);
    let raw: Value = match (!fresh && young).then(|| std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok())).flatten() {
        Some(v) => v,
        None => {
            let v = get_json(key, &format!("{BASE}/models"), 60)?;
            let _ = std::fs::create_dir_all(crate::settings::cache_dir());
            let _ = std::fs::write(&file, v.to_string());
            v
        }
    };
    let per_million = |x: &Value| x.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| x.as_f64()).map(|p| (p * 1_000_000.0 * 100.0).round() / 100.0);
    let mut list: Vec<Value> = raw["data"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|m| m["architecture"]["output_modalities"].as_array().map(|a| a.iter().any(|x| x == "text")).unwrap_or(true))
        .map(|m| {
            let has = |k: &str, v: &str| m[k].as_array().is_some_and(|a| a.iter().any(|x| x == v));
            json!({
                "id": m["id"], "name": m["name"], "context": m["context_length"],
                "input": per_million(&m["pricing"]["prompt"]), "output": per_million(&m["pricing"]["completion"]),
                "vision": m["architecture"]["input_modalities"].as_array().is_some_and(|a| a.iter().any(|x| x == "image")),
                "tools": has("supported_parameters", "tools"),
            })
        })
        .collect();
    list.sort_by(|a, b| a["id"].as_str().unwrap_or("").cmp(b["id"].as_str().unwrap_or("")));
    Ok(list)
}

/// What is left of the OpenRouter credit, in dollars.
pub fn balance(key: &str) -> Result<f64, String> {
    let v = get_json(key, &format!("{BASE}/credits"), 30)?;
    Ok(v["data"]["total_credits"].as_f64().unwrap_or(0.0) - v["data"]["total_usage"].as_f64().unwrap_or(0.0))
}

// ---------------------------------------------------------------------------------------------
// Keys and providers

/// The API keys that can make pictures and video (empty when not set).
#[derive(Clone, Debug, Default)]
pub struct Keys {
    pub openrouter: String,
    pub openai: String,
    pub google: String,
}

impl Keys {
    pub fn from(cfg: &Config) -> Keys {
        let get = |k: &str| cfg.keys.get(k).cloned().unwrap_or_default().trim().to_string();
        Keys { openrouter: get("openrouter"), openai: get("openai"), google: get("google") }
    }
    pub fn any(&self) -> bool {
        !self.openrouter.is_empty() || !self.openai.is_empty() || !self.google.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Provider {
    OpenRouter,
    OpenAi,
    Google,
}

/// Who runs a model, and its id there.
fn provider_of(model: &str) -> (Provider, &str) {
    if let Some(m) = model.strip_prefix("openai:") {
        (Provider::OpenAi, m)
    } else if let Some(m) = model.strip_prefix("google:") {
        (Provider::Google, m)
    } else {
        (Provider::OpenRouter, model)
    }
}

const OPENAI: &str = "https://api.openai.com/v1";
const GOOGLE: &str = "https://generativelanguage.googleapis.com/v1beta";

fn openai_images() -> Vec<Value> {
    [("gpt-image-2.6-flare", "GPT Image 2.6 Flare"), ("gpt-image-2.6-sunburst", "GPT Image 2.6 Sunburst"), ("gpt-image-2", "GPT Image 2")]
        .iter()
        .map(|(id, name)| json!({ "id": format!("openai:{id}"), "name": name, "aspects": ["1:1", "3:2", "2:3"], "resolutions": [], "qualities": ["low", "medium", "high", "auto"], "references": 16 }))
        .collect()
}

fn google_images() -> Vec<Value> {
    let aspects = ["1:1", "16:9", "9:16", "4:3", "3:4", "3:2", "2:3", "4:5", "5:4", "21:9"];
    [("gemini-nano-banana-3", "Nano Banana 3"), ("gemini-3.1-flash-image", "Gemini 3.1 Flash Image"), ("gemini-3.1-flash-lite-image", "Gemini 3.1 Flash Lite Image"), ("gemini-3-pro-image", "Gemini 3 Pro Image")]
        .iter()
        .map(|(id, name)| json!({ "id": format!("google:{id}"), "name": name, "aspects": aspects, "resolutions": ["1K", "2K", "4K"], "qualities": [], "references": 14 }))
        .collect()
}

fn google_videos() -> Vec<Value> {
    vec![json!({
        "id": "google:gemini-omni-1.2-flash", "name": "Gemini Omni Flash",
        "resolutions": ["360p", "720p", "1080p", "4k"], "aspects": ["16:9", "9:16"], "durations": (3..=15).collect::<Vec<i64>>(),
        "audio": null, "frames": ["first_frame", "last_frame"], "inputs": ["text", "image", "video"], "needs": ["text"],
        "prices": { "duration_seconds_360p": "0.023", "duration_seconds_720p": "0.07", "duration_seconds_1080p": "0.104", "duration_seconds_4k": "0.209" },
    })]
}

/// Every picture model the person's keys reach.
pub fn image_models(keys: &Keys, fresh: bool) -> Result<Vec<Value>, String> {
    let mut list = vec![];
    let mut err = None;
    if !keys.openai.is_empty() {
        list.extend(openai_images());
    }
    if !keys.google.is_empty() {
        list.extend(google_images());
    }
    if !keys.openrouter.is_empty() {
        match models(&keys.openrouter, "images", fresh) {
            Ok(l) => list.extend(l),
            Err(e) => err = Some(e),
        }
    }
    if list.is_empty() {
        return Err(err.unwrap_or_else(|| "No API key for image generation.".into()));
    }
    Ok(list)
}

/// Every video model the person's keys reach.
pub fn video_models(keys: &Keys, fresh: bool) -> Result<Vec<Value>, String> {
    let mut list = vec![];
    let mut err = None;
    if !keys.google.is_empty() {
        list.extend(google_videos());
    }
    if !keys.openrouter.is_empty() {
        match models(&keys.openrouter, "videos", fresh) {
            Ok(l) => list.extend(l),
            Err(e) => err = Some(e),
        }
    }
    if list.is_empty() {
        return Err(err.unwrap_or_else(|| if keys.any() { "None of the saved API keys can make video. Add a Google or OpenRouter key.".into() } else { "No API key for video generation.".into() }));
    }
    Ok(list)
}

/// The model to use: the one asked for when a saved key reaches it, else the first one that does.
fn choose(list: &[Value], wanted: &str) -> Option<Value> {
    list.iter().find(|m| m["id"] == wanted).or(list.first()).cloned()
}

fn key_for(keys: &Keys, p: Provider) -> &str {
    match p {
        Provider::OpenRouter => &keys.openrouter,
        Provider::OpenAi => &keys.openai,
        Provider::Google => &keys.google,
    }
}

fn google_headers(key: &str) -> Vec<String> {
    vec![format!("x-goog-api-key: {}", key.replace(['"', '\\', '\r', '\n'], "")), "Content-Type: application/json".into(), "Api-Revision: 2026-05-20".into()]
}

/// One Gemini Interactions call; answers the finished interaction.
fn google_interaction(key: &str, body: &Value, max_secs: u32) -> Result<Value, String> {
    let (code, text) = request(&google_headers(key), "POST", &format!("{GOOGLE}/interactions"), Payload::Json(body), None, max_secs)?;
    if code != 200 {
        return Err(explain(code, &text));
    }
    let v: Value = serde_json::from_str(&text).map_err(|_| "The AI service answered in a form Lara could not read.".to_string())?;
    if matches!(v["status"].as_str(), Some("failed" | "cancelled" | "incomplete")) {
        let why = v["errors"][0]["message"].as_str().or(v["error"]["message"].as_str()).unwrap_or("no reason given");
        return Err(format!("The AI service did not finish ({}): {why}", v["status"].as_str().unwrap_or("")));
    }
    Ok(v)
}

/// The first output of `kind` ("image" or "video") in an interaction: its `data` (base64) or `uri`, and type.
fn find_output(v: &Value, kind: &str) -> Option<Value> {
    fn walk(v: &Value, kind: &str) -> Option<Value> {
        match v {
            Value::Object(o) => {
                if o.get("type").and_then(Value::as_str) == Some(kind) && (o.get("data").is_some_and(Value::is_string) || o.get("uri").is_some_and(Value::is_string)) {
                    return Some(v.clone());
                }
                o.iter().filter(|(k, _)| k.as_str() != "input").find_map(|(_, x)| walk(x, kind))
            }
            Value::Array(a) => a.iter().find_map(|x| walk(x, kind)),
            _ => None,
        }
    }
    let outputs: Vec<&Value> = v["steps"].as_array().into_iter().flatten().filter(|s| s["type"] == "model_output").collect();
    outputs.iter().find_map(|s| walk(s, kind)).or_else(|| walk(v, kind))
}

/// Write a Gemini output to `path`: inline data, or a file to download (retried while it is being prepared).
fn google_save(key: &str, item: &Value, path: &Path) -> Result<(), String> {
    if let Some(d) = item["data"].as_str() {
        return std::fs::write(path, decode_base64(d)?).map_err(|e| format!("Lara could not save the file ({e})."));
    }
    let uri = item["uri"].as_str().ok_or("The AI service sent no file.")?;
    let url = if uri.contains("alt=media") { uri.to_string() } else if uri.contains('?') { format!("{uri}&alt=media") } else { format!("{uri}:download?alt=media") };
    let mut last = String::new();
    for _ in 0..40 {
        let (code, text) = request(&google_headers(key)[..1], "GET", &url, Payload::None, Some(path), 600)?;
        if code == 200 && std::fs::metadata(path).map(|m| m.len() > 1000).unwrap_or(false) {
            return Ok(());
        }
        last = std::fs::read_to_string(path).unwrap_or(text);
        let _ = std::fs::remove_file(path);
        std::thread::sleep(Duration::from_secs(3));
    }
    Err(format!("The file was made but could not be downloaded: {}", last.chars().take(200).collect::<String>()))
}

fn image_part(path: &Path) -> Result<Value, String> {
    let url = data_url(path)?;
    let (head, data) = url.split_once(";base64,").ok_or("A reference picture could not be read.")?;
    Ok(json!({ "type": "image", "mime_type": head.trim_start_matches("data:"), "data": data }))
}

/// The OpenAI size nearest an aspect.
fn openai_size(aspect: &str) -> &'static str {
    let r = ratio(aspect);
    if (r - 1.0).abs() < 0.15 {
        "1024x1024"
    } else if r > 1.0 {
        "1536x1024"
    } else {
        "1024x1536"
    }
}

/// A picture with GPT Image (OpenAI): generated, or edited from reference pictures.
fn openai_image(key: &str, model: &str, prompt: &str, aspect: &str, quality: &str, refs: &[String], path_stem: &Path) -> Result<(PathBuf, Value), String> {
    let size = openai_size(aspect);
    let (code, text) = if refs.is_empty() {
        let mut body = json!({ "model": model, "prompt": prompt, "n": 1, "size": size, "output_format": "png" });
        if !quality.is_empty() {
            body["quality"] = json!(quality);
        }
        call(key, "POST", &format!("{OPENAI}/images/generations"), Some(&body), None, 300)?
    } else {
        let mut fields = vec![("model".to_string(), model.to_string()), ("prompt".into(), prompt.to_string()), ("size".into(), size.to_string()), ("output_format".into(), "png".into())];
        if !quality.is_empty() {
            fields.push(("quality".into(), quality.to_string()));
        }
        let mut files = vec![];
        for r in refs.iter().take(16) {
            let p = PathBuf::from(r.trim());
            let ok = p.extension().map(|e| ["png", "jpg", "jpeg", "webp"].contains(&e.to_string_lossy().to_ascii_lowercase().as_str())).unwrap_or(false);
            let p = if ok {
                p
            } else {
                let j = crate::agent::image_jpeg(&p, 1600).map_err(|e| e.to_string())?;
                let t = crate::settings::cache_dir().join(format!("ref-{}.jpg", crate::agent::unique()));
                std::fs::write(&t, j).map_err(|e| e.to_string())?;
                t
            };
            files.push(("image[]".to_string(), p));
        }
        let k = key.replace(['"', '\\', '\r', '\n'], "");
        request(&[format!("Authorization: Bearer {k}")], "POST", &format!("{OPENAI}/images/edits"), Payload::Form(fields, files), None, 300)?
    };
    if code != 200 {
        return Err(explain(code, &text));
    }
    let v: Value = serde_json::from_str(&text).map_err(|_| "The AI service answered in a form Lara could not read.".to_string())?;
    let b64 = v["data"][0]["b64_json"].as_str().ok_or("The AI service sent no picture.")?;
    let path = path_stem.with_extension("png");
    std::fs::write(&path, decode_base64(b64)?).map_err(|e| format!("Lara could not save the picture ({e})."))?;
    Ok((path, json!({ "model": format!("openai:{model}"), "aspect_ratio": aspect, "quality": quality, "size": size })))
}

/// A picture with a Gemini image model (Nano Banana).
fn google_image(key: &str, model: &str, prompt: &str, aspect: &str, size: &str, refs: &[String], path_stem: &Path) -> Result<(PathBuf, Value), String> {
    let mut input: Vec<Value> = refs.iter().take(14).map(|r| image_part(Path::new(r.trim()))).collect::<Result<_, _>>()?;
    input.push(json!({ "type": "text", "text": prompt }));
    let mut format = json!({ "type": "image", "mime_type": "image/png", "aspect_ratio": aspect });
    if !size.is_empty() {
        format["image_size"] = json!(size.to_ascii_uppercase());
    }
    let body = json!({ "model": model, "input": input, "response_format": format });
    let v = google_interaction(key, &body, 300)?;
    let item = find_output(&v, "image").ok_or("The AI service sent no picture.")?;
    let ext = match item["mime_type"].as_str().unwrap_or("") {
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        _ => "png",
    };
    let path = path_stem.with_extension(ext);
    google_save(key, &item, &path)?;
    Ok((path, json!({ "model": format!("google:{model}"), "aspect_ratio": aspect, "image_size": format["image_size"] })))
}

/// Everything the settings show: both model lists and the credit left (OpenRouter keeps a balance).
pub fn catalogue(cfg: &Config, fresh: bool) -> Value {
    let keys = Keys::from(cfg);
    if !keys.any() {
        return json!({ "error": "No API key for image and video generation." });
    }
    let (images, videos, credit) = std::thread::scope(|s| {
        let a = s.spawn(|| image_models(&keys, fresh));
        let b = s.spawn(|| video_models(&keys, fresh));
        let c = s.spawn(|| if keys.openrouter.is_empty() { Err(String::new()) } else { balance(&keys.openrouter) });
        (a.join().unwrap_or_else(|_| Err("failed".into())), b.join().unwrap_or_else(|_| Err("failed".into())), c.join().unwrap_or_else(|_| Err("failed".into())))
    });
    let error = images.as_ref().err().cloned();
    json!({ "images": images.unwrap_or_default(), "videos": videos.unwrap_or_default(), "credit": credit.ok(), "error": error })
}

// ---------------------------------------------------------------------------------------------
// Choosing what to ask for

/// The short side in pixels of a resolution name.
fn short_side(res: &str) -> f64 {
    match res.to_ascii_lowercase().as_str() {
        "1k" => 1024.0,
        "1.5k" => 1536.0,
        "2k" => 1440.0,
        "4k" => 2160.0,
        r => r.trim_end_matches('p').parse().unwrap_or(720.0),
    }
}

fn ratio(aspect: &str) -> f64 {
    aspect.split_once(':').and_then(|(a, b)| Some(a.trim().parse::<f64>().ok()? / b.trim().parse::<f64>().ok()?)).filter(|r| *r > 0.0).unwrap_or(16.0 / 9.0)
}

/// The aspect to ask for: the one chosen, or the sequence's shape for "auto"; then the nearest the model makes.
fn aspect_for(wanted: &str, seq: (u32, u32), offered: &[String]) -> Option<String> {
    let want = if wanted.is_empty() || wanted == "auto" {
        if seq.1 > seq.0 { "9:16".to_string() } else if seq.0 == seq.1 { "1:1".to_string() } else { "16:9".to_string() }
    } else {
        wanted.to_string()
    };
    if offered.is_empty() || offered.contains(&want) {
        return Some(want);
    }
    let r = ratio(&want);
    offered.iter().filter(|a| a.contains(':')).min_by(|a, b| (ratio(a) / r).ln().abs().total_cmp(&(ratio(b) / r).ln().abs())).cloned()
}

/// The resolution to ask for: the one chosen when the model makes it, else the nearest it does.
fn resolution_for(wanted: &str, offered: &[String]) -> Option<String> {
    if offered.is_empty() {
        return (!wanted.is_empty()).then(|| wanted.to_string());
    }
    if offered.iter().any(|r| r.eq_ignore_ascii_case(wanted)) {
        return Some(wanted.to_string());
    }
    let w = short_side(if wanted.is_empty() { "720p" } else { wanted });
    offered.iter().min_by(|a, b| (short_side(a) - w).abs().total_cmp(&(short_side(b) - w).abs())).cloned()
}

fn seconds_for(wanted: u32, offered: &[i64]) -> u32 {
    if offered.is_empty() {
        return wanted.max(1);
    }
    offered.iter().min_by_key(|d| (**d - wanted as i64).abs()).map(|d| *d as u32).unwrap_or(wanted)
}

/// About what a video costs, in dollars, from the model's price list (prices per second, cents per second, or
/// per video token). None when Lara cannot tell.
pub fn estimate(model: &Value, resolution: &str, aspect: &str, seconds: u32, audio: bool) -> Option<f64> {
    let prices = model["prices"].as_object()?;
    let res = resolution.to_ascii_lowercase();
    let known = ["360p", "480p", "720p", "768p", "1080p", "1k", "2k", "4k"];
    let pixels = { let s = short_side(resolution); let r = ratio(aspect); s * s * r.max(1.0 / r) };
    let mut best: Option<(i32, f64)> = None;
    for (k, v) in prices {
        let Some(v) = v.as_str().and_then(|x| x.parse::<f64>().ok()).or_else(|| v.as_f64()) else { continue };
        let k = k.to_ascii_lowercase();
        if ["reference", "long_", "image_to_video", "continuation", "input", "minimum", "megapixel"].iter().any(|x| k.contains(x)) {
            continue;
        }
        let per_second = if k.starts_with("video_tokens") {
            v * pixels * 24.0 / 1024.0
        } else if k.contains("cents_per") && k.contains("second") {
            v / 100.0
        } else if k.contains("duration_seconds") {
            v
        } else {
            continue;
        };
        let mut score = 0;
        if k.ends_with(&res) || k.contains(&format!("_{res}_")) {
            score += 4;
        } else if known.iter().any(|r| k.ends_with(r) || k.contains(&format!("_{r}_"))) {
            score -= 6;
        }
        match (k.contains("without_audio"), k.contains("with_audio"), audio) {
            (true, _, true) => score -= 3,
            (true, _, false) => score += 1,
            (false, true, true) => score += 1,
            (false, true, false) => score -= 1,
            _ => {}
        }
        if best.map(|(s, _)| score > s).unwrap_or(true) {
            best = Some((score, per_second));
        }
    }
    best.map(|(_, p)| (p * seconds as f64 * 1000.0).round() / 1000.0)
}

// ---------------------------------------------------------------------------------------------
// Making them

/// A short video as a data URL for a model to follow (kept small: models take a few seconds of video).
fn video_data_url(path: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{} could not be read ({e}).", path.display()))?;
    if meta.len() > 40 * 1024 * 1024 {
        return Err(format!("{} is too big to send as a reference (over 40 MB); render it shorter or smaller.", path.display()));
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let mime = match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        _ => return Err("A reference video is an .mp4, .mov or .webm file.".into()),
    };
    Ok(format!("data:{mime};base64,{}", crate::ai::base64(&std::fs::read(path).map_err(|e| e.to_string())?)))
}

fn data_url(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{} could not be read ({e}).", path.display()))?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "webp" => "image/webp",
        "jpg" | "jpeg" => "image/jpeg",
        _ => {
            // Anything else (a video frame, a TIFF...) is turned into a JPEG first.
            return crate::agent::image_jpeg(path, 1600).map(|j| format!("data:image/jpeg;base64,{}", crate::ai::base64(&j))).map_err(|e| e.to_string());
        }
    };
    Ok(format!("data:{mime};base64,{}", crate::ai::base64(&bytes)))
}

pub(crate) fn decode_base64(s: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return Err("The AI service returned an unreadable image.".into()),
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(out)
}

/// Where made files go: the project's "Lara renders/AI" folder (or Lara's own when the project is not saved).
fn out_dir(cx: &Cx) -> PathBuf {
    let d = match cx.project_dir {
        Some(p) => p.join("Lara renders").join("AI"),
        None => crate::settings::data_dir().join("renders").join("AI"),
    };
    let _ = std::fs::create_dir_all(&d);
    d
}

fn slug(s: &str) -> String {
    // A name the model gave as a file name ("sunrise.png") loses its extension.
    let s = match s.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && (1..=4).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) => stem,
        _ => s,
    };
    let t: String = s.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let t = t.split('-').filter(|w| !w.is_empty()).take(6).collect::<Vec<_>>().join("-");
    if t.is_empty() { "ai".into() } else { t.chars().take(48).collect() }
}

/// A picture: returns the file and what it cost.
pub fn make_image(keys: &Keys, g: &Generation, args: &Value, seq: (u32, u32), dir: &Path) -> Result<(PathBuf, Option<f64>, Value), String> {
    let prompt = args["prompt"].as_str().unwrap_or("").trim();
    if prompt.is_empty() {
        return Err("Say what the picture should show in `prompt`.".into());
    }
    let wanted = args["model"].as_str().filter(|m| !m.trim().is_empty()).unwrap_or(&g.image_model).trim().to_string();
    let list = image_models(keys, false)?;
    let info = choose(&list, &wanted).unwrap_or(Value::Null);
    let model_id = info["id"].as_str().unwrap_or(&wanted).to_string();
    let (provider, native) = provider_of(&model_id);
    if provider != Provider::OpenRouter {
        let aspect = aspect_for(args["aspect_ratio"].as_str().unwrap_or(&g.image_aspect), seq, &strings(&info["aspects"])).unwrap_or_else(|| "1:1".into());
        let quality = args["quality"].as_str().unwrap_or(&g.image_quality).to_string();
        let quality = if strings(&info["qualities"]).contains(&quality) { quality } else { String::new() };
        let refs: Vec<String> = args["references"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
        let name = args["name"].as_str().filter(|n| !n.trim().is_empty()).map(slug).unwrap_or_else(|| slug(prompt));
        let stem = dir.join(format!("{name}-{}", crate::agent::unique() % 100_000));
        let key = key_for(keys, provider);
        let (path, body) = match provider {
            Provider::OpenAi => openai_image(key, native, prompt, &aspect, &quality, &refs, &stem)?,
            _ => google_image(key, native, prompt, &aspect, &resolution_for(&g.image_resolution, &strings(&info["resolutions"])).filter(|_| !g.image_resolution.is_empty()).unwrap_or_default(), &refs, &stem)?,
        };
        return Ok((path, None, body));
    }
    let key = keys.openrouter.as_str();
    let mut body = json!({ "model": model_id, "prompt": prompt, "n": 1 });
    if let Some(a) = aspect_for(args["aspect_ratio"].as_str().unwrap_or(&g.image_aspect), seq, &strings(&info["aspects"])) {
        body["aspect_ratio"] = json!(a);
    }
    let qualities = strings(&info["qualities"]);
    let q = args["quality"].as_str().unwrap_or(&g.image_quality).to_string();
    if !q.is_empty() && (qualities.is_empty() && info.is_null() || qualities.contains(&q)) {
        body["quality"] = json!(q);
    }
    let resolutions = strings(&info["resolutions"]);
    if !resolutions.is_empty() {
        if let Some(r) = resolution_for(&g.image_resolution, &resolutions).filter(|_| !g.image_resolution.is_empty()) {
            body["resolution"] = json!(r);
        }
    }
    let refs: Vec<Value> = args["references"].as_array().into_iter().flatten().filter_map(Value::as_str).take(8).map(|p| data_url(Path::new(p.trim())).map(|u| json!({ "type": "image_url", "image_url": { "url": u } }))).collect::<Result<_, _>>()?;
    if !refs.is_empty() {
        body["input_references"] = json!(refs);
    }
    let (code, text) = call(key, "POST", &format!("{BASE}/images"), Some(&body), None, 300)?;
    if code != 200 {
        return Err(explain(code, &text));
    }
    let v: Value = serde_json::from_str(&text).map_err(|_| "OpenRouter answered in a form Lara could not read.".to_string())?;
    let item = &v["data"][0];
    let b64 = item["b64_json"].as_str().ok_or("OpenRouter sent no picture.")?;
    let bytes = decode_base64(b64)?;
    let ext = match item["media_type"].as_str().unwrap_or("") {
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        _ => "png",
    };
    let name = args["name"].as_str().filter(|n| !n.trim().is_empty()).map(slug).unwrap_or_else(|| slug(prompt));
    let path = dir.join(format!("{name}-{}.{ext}", crate::agent::unique() % 100_000));
    std::fs::write(&path, bytes).map_err(|e| format!("Lara could not save the picture ({e})."))?;
    Ok((path, v["usage"]["cost"].as_f64(), body))
}

/// The settings a video request will use, worked out against what the model can make.
pub fn video_request(keys: &Keys, g: &Generation, args: &Value, seq: (u32, u32)) -> Result<(Value, Option<f64>, String), String> {
    let prompt = args["prompt"].as_str().unwrap_or("").trim();
    if prompt.is_empty() {
        return Err("Say what the video should show in `prompt`.".into());
    }
    let wanted = args["model"].as_str().filter(|m| !m.trim().is_empty()).unwrap_or(&g.video_model).trim().to_string();
    let list = video_models(keys, false)?;
    let asked = args["model"].as_str().is_some_and(|m| !m.trim().is_empty());
    let info = if asked { list.iter().find(|m| m["id"] == wanted.as_str()).cloned().ok_or_else(|| format!("There is no video model called {wanted} for the saved keys."))? } else { choose(&list, &wanted).ok_or("No video model.")? };
    let model_id = info["id"].as_str().unwrap_or(&wanted).to_string();
    let res = resolution_for(args["resolution"].as_str().unwrap_or(&g.video_resolution), &strings(&info["resolutions"])).unwrap_or_else(|| "720p".into());
    let aspect = aspect_for(args["aspect_ratio"].as_str().unwrap_or(&g.video_aspect), seq, &strings(&info["aspects"])).unwrap_or_else(|| "16:9".into());
    let durations: Vec<i64> = info["durations"].as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
    let secs = seconds_for(args["seconds"].as_u64().map(|s| s as u32).unwrap_or(g.video_seconds), &durations);
    let can_sound = info["audio"].as_bool();
    let audio = args["audio"].as_bool().unwrap_or(g.video_audio) && can_sound != Some(false);
    if let (Provider::Google, native) = provider_of(&model_id) {
        // Gemini Interactions: pictures (first frame, last frame, references), a reference video, then the words.
        let mut input = vec![];
        let mut frames = 0;
        for k in ["first_frame", "last_frame"] {
            if let Some(p) = args[k].as_str().filter(|p| !p.trim().is_empty()) {
                input.push(image_part(Path::new(p.trim()))?);
                frames += 1;
            }
        }
        for p in args["reference_images"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|p| !p.trim().is_empty()).take(6) {
            input.push(image_part(Path::new(p.trim()))?);
        }
        if let Some(v) = args["reference_video"].as_str().filter(|p| !p.trim().is_empty()) {
            let url = video_data_url(Path::new(v.trim()))?;
            let (head, data) = url.split_once(";base64,").unwrap_or(("", ""));
            input.push(json!({ "type": "video", "mime_type": head.trim_start_matches("data:"), "data": data }));
        }
        input.push(json!({ "type": "text", "text": prompt }));
        let secs = if frames == 2 { secs.min(10) } else { secs };
        let body = json!({ "_provider": "google", "model": native, "input": input,
            "response_format": { "type": "video", "aspect_ratio": aspect, "resolution": res, "duration": format!("{secs}s"), "delivery": "uri" } });
        let cost = estimate(&info, &res, &aspect, secs, true);
        let words = format!("{} · {secs} s · {res} {aspect} · with its own sound", info["name"].as_str().unwrap_or(&model_id));
        return Ok((body, cost, words));
    }
    let mut body = json!({ "model": model_id, "prompt": prompt, "resolution": res, "aspect_ratio": aspect, "duration": secs });
    if can_sound.is_some() {
        body["generate_audio"] = json!(audio);
    }
    if info["aspects"].as_array().map(|a| a.is_empty()).unwrap_or(true) {
        body.as_object_mut().unwrap().remove("aspect_ratio");
    }
    let mut frames = vec![];
    for (k, kind) in [("first_frame", "first_frame"), ("last_frame", "last_frame")] {
        if let Some(p) = args[k].as_str().filter(|p| !p.trim().is_empty()) {
            if !strings(&info["frames"]).iter().any(|f| f == kind) {
                return Err(format!("{model_id} cannot start or end on a given picture ({kind}); choose another model or leave it out."));
            }
            frames.push(json!({ "type": "image_url", "image_url": { "url": data_url(Path::new(p.trim()))? }, "frame_type": kind }));
        }
    }
    if !frames.is_empty() {
        body["frame_images"] = json!(frames);
    }
    // References: a video to follow (a 3D render, a rough cut, a phone clip), pictures to keep a look or a product.
    let inputs = strings(&info["inputs"]);
    let takes_video = || list.iter().filter(|m| strings(&m["inputs"]).iter().any(|i| i == "video")).filter_map(|m| m["id"].as_str()).collect::<Vec<_>>().join(", ");
    let mut refs = vec![];
    if let Some(v) = args["reference_video"].as_str().filter(|p| !p.trim().is_empty()) {
        if !inputs.iter().any(|i| i == "video") {
            return Err(format!("{model_id} cannot follow a video. Models that can: {}.", takes_video()));
        }
        refs.push(json!({ "type": "video_url", "video_url": { "url": video_data_url(Path::new(v.trim()))? } }));
    }
    for p in args["reference_images"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|p| !p.trim().is_empty()) {
        if !inputs.iter().any(|i| i == "image") {
            return Err(format!("{model_id} cannot take reference pictures."));
        }
        refs.push(json!({ "type": "image_url", "image_url": { "url": data_url(Path::new(p.trim()))? } }));
    }
    if strings(&info["needs"]).iter().any(|n| n == "video") && !refs.iter().any(|r| r["type"] == "video_url") {
        return Err(format!("{model_id} changes an existing video: give reference_video."));
    }
    if !refs.is_empty() {
        body["input_references"] = json!(refs);
    }
    let cost = estimate(&info, &res, &aspect, secs, audio);
    let sound = match (can_sound, audio) {
        (Some(false), _) => "no sound (this model makes none)",
        (_, true) => "with its own sound",
        _ => "no sound",
    };
    let words = format!("{} · {secs} s · {res} {aspect} · {sound}", info["name"].as_str().unwrap_or(&model_id));
    Ok((body, cost, words))
}

/// Start a video, wait for it, and download it. `stop` is checked while waiting.
pub fn make_video(keys: &Keys, body: &Value, path: &Path, stop: &dyn Fn() -> bool, progress: &dyn Fn(&str)) -> Result<Option<f64>, String> {
    if body["_provider"] == "google" {
        let mut body = body.clone();
        body.as_object_mut().map(|o| o.remove("_provider"));
        let key = keys.google.clone();
        progress("AI video: generating");
        let (tx, rx) = std::sync::mpsc::channel();
        let k = key.clone();
        std::thread::spawn(move || {
            let _ = tx.send(google_interaction(&k, &body, 1500));
        });
        let v = loop {
            if stop() {
                return Err("Stopped waiting. The video may still finish and be charged.".into());
            }
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(r) => break r?,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err("The video request ended unexpectedly.".into()),
            }
        };
        let item = find_output(&v, "video").ok_or("The AI service sent no video.")?;
        progress("AI video: downloading");
        google_save(&key, &item, path)?;
        return Ok(None);
    }
    let key = keys.openrouter.as_str();
    let (code, text) = call(key, "POST", &format!("{BASE}/videos"), Some(body), None, 120)?;
    if code != 200 && code != 202 {
        return Err(explain(code, &text));
    }
    let job: Value = serde_json::from_str(&text).map_err(|_| "OpenRouter answered in a form Lara could not read.".to_string())?;
    let id = job["id"].as_str().ok_or("OpenRouter did not start the video.")?.to_string();
    let started = std::time::Instant::now();
    let mut last = String::new();
    let done = loop {
        for _ in 0..50 {
            if stop() {
                return Err(format!("Stopped waiting. The video job {id} may still finish and be charged."));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let v = match get_json(key, &format!("{BASE}/videos/{id}"), 60) {
            Ok(v) => v,
            Err(e) if started.elapsed() < Duration::from_secs(1500) && e.contains("reach") => continue,
            Err(e) => return Err(e),
        };
        let status = v["status"].as_str().unwrap_or("").to_string();
        if status != last {
            progress(&format!("AI video: {}", status.replace('_', " ")));
            last = status.clone();
        }
        match status.as_str() {
            "completed" => break v,
            "failed" | "cancelled" | "expired" => return Err(format!("The video was not made ({status}): {}", v["error"].as_str().unwrap_or("no reason given"))),
            _ if started.elapsed() > Duration::from_secs(1500) => return Err(format!("The video took over 25 minutes; job {id} was left running.")),
            _ => {}
        }
    };
    let url = done["unsigned_urls"][0].as_str().map(str::to_string).unwrap_or_else(|| format!("{BASE}/videos/{id}/content?index=0"));
    let (code, text) = call(key, "GET", &url, None, Some(path), 600)?;
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if code != 200 || size < 1000 {
        let said = std::fs::read_to_string(path).unwrap_or(text);
        let _ = std::fs::remove_file(path);
        return Err(format!("The video was made but could not be downloaded: {}", explain(code, &said)));
    }
    Ok(done["usage"]["cost"].as_f64())
}

// ---------------------------------------------------------------------------------------------
// The prompt enhancer

/// The enhancer's instructions: the built-in video-prompts skill.
pub const PROMPT_SKILL: &str = include_str!("../../../skills/video-prompts/SKILL.md");

/// An enhanced prompt: the prompt itself and, for models that take one, what to avoid.
#[derive(Clone, Debug, PartialEq)]
pub struct Enhanced {
    pub prompt: String,
    pub negative: Option<String>,
}

/// Split the enhancer's answer into the prompt and its `Negative:` line, dropping quotes or fences around it.
pub fn parse_enhanced(answer: &str) -> Enhanced {
    let t = answer.trim().trim_start_matches("```text").trim_start_matches("```").trim_end_matches("```").trim();
    let mut prompt = vec![];
    let mut negative = None;
    for line in t.lines() {
        let l = line.trim_start();
        let lower = l.to_lowercase();
        if lower.starts_with("negative:") || lower.starts_with("negative prompt:") {
            negative = Some(l[l.find(':').unwrap() + 1..].trim().to_string()).filter(|n| !n.is_empty());
        } else {
            prompt.push(line);
        }
    }
    let mut p = prompt.join("\n").trim().to_string();
    for lead in ["Prompt:", "Enhanced prompt:"] {
        if let Some(rest) = p.strip_prefix(lead) {
            p = rest.trim().to_string();
        }
    }
    if p.len() > 2 && p.starts_with('"') && p.ends_with('"') && p.matches('"').count() == 2 {
        p = p[1..p.len() - 1].to_string();
    }
    Enhanced { prompt: p, negative }
}

/// Turn a short idea into a detailed prompt for `model` (a video or picture model id; empty: the default format),
/// following the video-prompts skill. `kind` is "video" or "image"; `first_frame` says the shot starts on a given
/// picture (then only motion and camera are described).
pub fn enhance(brain: &(dyn crate::ai::Brain + Send + Sync), idea: &str, model: &str, kind: &str, first_frame: bool, cancel: &std::sync::atomic::AtomicBool) -> Result<Enhanced, String> {
    let idea = idea.trim();
    if idea.is_empty() {
        return Err("There is nothing to enhance yet: write the idea first.".into());
    }
    let system = format!("You are the prompt writer inside Lara, a video editor. Follow this skill exactly and hand back only the finished prompt.\n\n{PROMPT_SKILL}");
    let mut ask = format!("Kind: {}\nModel: {}\n", if kind == "image" { "picture" } else { "video" }, if model.trim().is_empty() { "unknown (use the default format)" } else { model.trim() });
    if first_frame {
        ask.push_str("The shot starts on a given picture (image to video): describe only motion, camera and what changes.\n");
    }
    ask.push_str(&format!("\nThe idea:\n<<<\n{}\n>>>", idea.chars().take(6000).collect::<String>()));
    let req = crate::ai::Request { system, messages: vec![json!({ "role": "user", "content": ask })], tools: vec![] };
    let reply = brain.chat(&req, &mut |_| {}, cancel)?;
    let e = parse_enhanced(&reply.content);
    if e.prompt.chars().count() < idea.chars().count().min(20) {
        return Err("The prompt writer gave back nothing usable; the idea is kept as it is.".into());
    }
    Ok(e)
}

// ---------------------------------------------------------------------------------------------
// The plugin

/// Chats where the person allowed AI video for the rest of the chat.
fn allowed() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static A: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::OnceLock::new();
    A.get_or_init(Default::default)
}

/// Chats where the person has allowed AI pictures (asked once per chat: pictures are cheap but paid).
fn pictures_allowed() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static A: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::OnceLock::new();
    A.get_or_init(Default::default)
}

fn sequence(cx: &Cx) -> (u32, u32) {
    let state = crate::agent::lock_host(&cx.rt.host).state();
    let (w, h, _, _) = crate::motion::sequence_from_state(&state);
    (w, h)
}

fn money(c: Option<f64>) -> String {
    c.map(|c| if c < 0.01 { format!("${c:.4}") } else { format!("${c:.2}") }).unwrap_or_else(|| "an unknown amount".into())
}

pub struct AiMedia;

impl Plugin for AiMedia {
    fn name(&self) -> &str {
        "ai-media"
    }
    fn tools(&self, _v: &View) -> Vec<ToolDef> {
        let str = json!({ "type": "string" });
        vec![
            ToolDef::new(
                "generate_image",
                "Make a picture with an AI image model (any saved key: OpenAI, Google or OpenRouter; a picture costs about $0.004 to $0.15; the person approves the first one of a chat). For a picture the footage does not have: a background, an illustration, a thumbnail, a still for a beat, a first frame for generate_video. Describe it fully in `prompt` (subject, style, light, framing, any words to show). `references`: picture files to work from (edit one, keep a character or product the same). `aspect_ratio` defaults to the sequence's shape. Adds it to the library (and the timeline at `at`).",
                json!({ "type": "object", "properties": { "prompt": str, "aspect_ratio": str, "quality": { "type": "string", "enum": ["low", "medium", "high", "auto"] },
                    "references": { "type": "array", "items": { "type": "string" } }, "model": str, "name": str, "at": { "type": "number" }, "track": { "type": "integer" } }, "required": ["prompt"] }),
                Kind::Edit,
            )
            .limit(Duration::from_secs(330)),
            ToolDef::new(
                "generate_video",
                "Make a video clip with an AI video model (any saved key that reaches one: Google or OpenRouter; roughly $0.10 to $3 a clip). Only when the person asked for generated video; they are asked to approve each one with its price. Describe the shot in `prompt` (subject, action, camera move, style, light, and what is heard when `audio` is on). `first_frame` / `last_frame`: picture files to start or end on (for example from generate_image). `reference_video`: a short video the new one follows (its motion, camera and layout), for example a 3D Studio render (model3d_video) made photoreal or stylised; only models that take video in (the error lists them). `reference_images`: pictures of a look, character or product to keep. Model, resolution, length and sound default to the person's settings. Takes one to several minutes. Adds it to the library (and the timeline at `at`).",
                json!({ "type": "object", "properties": { "prompt": str, "seconds": { "type": "integer" }, "resolution": str, "aspect_ratio": str, "audio": { "type": "boolean" },
                    "first_frame": str, "last_frame": str, "reference_video": str, "reference_images": { "type": "array", "items": { "type": "string" } },
                    "model": str, "name": str, "at": { "type": "number" }, "track": { "type": "integer" },
                    "enhance": { "type": "boolean", "description": "false: send the prompt exactly as written (it is otherwise rewritten in detail by the video-prompts skill first)" } }, "required": ["prompt"] }),
                Kind::Edit,
            )
            .limit(Duration::from_secs(1800)),
            ToolDef::new(
                "enhance_prompt",
                "Turn a short idea into a detailed prompt for an AI video or picture model, in the format that model reads best (the video-prompts skill: subject, action, place, camera and lens, light, look, motion, sound). generate_video already does this by itself; use this to show the person a prompt, to write prompts for a ComfyUI workflow (run_workflow), or for a picture. `model`: the model id it is for.",
                json!({ "type": "object", "properties": { "idea": str, "model": str, "kind": { "type": "string", "enum": ["video", "image"] }, "first_frame": { "type": "boolean" } }, "required": ["idea"] }),
                Kind::Read,
            )
            .limit(Duration::from_secs(180)),
        ]
    }
    fn call(&self, name: &str, args: &Value, cx: &Cx) -> Option<Out> {
        if name == "enhance_prompt" {
            let model = args["model"].as_str().map(str::to_string).unwrap_or_else(|| { let g = Config::load().generation; if args["kind"] == "image" { g.image_model } else { g.video_model } });
            return Some(match enhance(cx.rt.brain.as_ref(), args["idea"].as_str().unwrap_or(""), &model, args["kind"].as_str().unwrap_or("video"), args["first_frame"].as_bool().unwrap_or(false), &cx.rt.cancel) {
                Ok(e) => Out::ok(json!({ "ok": true, "model": model, "prompt": e.prompt, "negative": e.negative })),
                Err(m) => Out::fail(m),
            });
        }
        if name != "generate_image" && name != "generate_video" {
            return None;
        }
        let cfg = Config::load();
        let key = Keys::from(&cfg);
        if !key.any() {
            return Some(Out::fail("No API key for image and video generation. Ask the person to add one in Settings."));
        }
        let g = &cfg.generation;
        let seq = sequence(cx);
        let dir = out_dir(cx);
        let place = |path: &Path, label: &str, cost: Option<f64>, extra: Value| -> Out {
            match crate::motion::add_and_place(&cx.rt.host, path, label, args["at"].as_f64(), args["track"].as_u64(), Some(false)) {
                Ok(mut v) => {
                    v["file"] = json!(path.display().to_string());
                    v["cost"] = json!(money(cost));
                    v["made_with"] = extra;
                    Out::ok(v)
                }
                Err(e) => Out::fail(e),
            }
        };
        if name == "generate_image" {
            // The first picture of a chat is asked for; "for this chat" covers the rest.
            let root = cx.agent.id.split('/').next().unwrap_or("").to_string();
            if !crate::agent::lock_set(pictures_allowed()).contains(&root) {
                let detail = format!("Pictures are made with your API key, about $0.004 to $0.15 each.\n\nFirst picture: {}", args["prompt"].as_str().unwrap_or(""));
                let q = crate::workspace::Question { kind: "spend".into(), title: "Lara wants to make AI pictures".into(), detail };
                match (cx.rt.ask)(q) {
                    crate::workspace::Approval::Once => {}
                    crate::workspace::Approval::Chat => {
                        crate::agent::lock_set(pictures_allowed()).insert(root);
                    }
                    crate::workspace::Approval::No => return Some(Out::fail("The person did not approve AI pictures. Do not try again unless they ask; go on with code-made graphics, stock or their footage.")),
                }
            }
            return Some(match make_image(&key, g, args, seq, &dir) {
                Ok((path, cost, body)) => {
                    (cx.rt.emit)(crate::ai::Event::Notice(format!("Made an AI picture with {} ({}).", body["model"].as_str().unwrap_or(""), money(cost))));
                    place(&path, "AI picture", cost, json!({ "model": body["model"], "aspect_ratio": body["aspect_ratio"], "quality": body["quality"] }))
                }
                Err(e) => Out::fail(e),
            });
        }
        // Every video prompt goes through the enhancer first (the video-prompts skill), unless told not to.
        let mut args = args.clone();
        if args["enhance"].as_bool() != Some(false) {
            let model = args["model"].as_str().filter(|m| !m.trim().is_empty()).unwrap_or(&g.video_model).to_string();
            let first = args["first_frame"].as_str().map_or(false, |p| !p.trim().is_empty());
            if let Ok(e) = enhance(cx.rt.brain.as_ref(), args["prompt"].as_str().unwrap_or(""), &model, "video", first, &cx.rt.cancel) {
                args["idea"] = args["prompt"].clone();
                args["prompt"] = json!(e.prompt);
            }
        }
        let args = &args;
        let (body, cost, words) = match video_request(&key, g, args, seq) {
            Ok(x) => x,
            Err(e) => return Some(Out::fail(e)),
        };
        let root = cx.agent.id.split('/').next().unwrap_or("").to_string();
        if !crate::agent::lock_set(allowed()).contains(&root) {
            let credit = if key.openrouter.is_empty() || body["_provider"] == "google" { String::new() } else { balance(&key.openrouter).ok().map(|b| format!("\nCredit left: ${b:.2}.")).unwrap_or_default() };
            let detail = format!("{words}\nEstimated cost: {}.{credit}\n\nPrompt: {}", money(cost), args["prompt"].as_str().unwrap_or(""));
            let q = crate::workspace::Question { kind: "spend".into(), title: "Lara wants to make an AI video".into(), detail };
            match (cx.rt.ask)(q) {
                crate::workspace::Approval::Once => {}
                crate::workspace::Approval::Chat => {
                    crate::agent::lock_set(allowed()).insert(root);
                }
                crate::workspace::Approval::No => return Some(Out::fail("The person did not approve this AI video. Do not try again unless they ask; offer another way (stock or free clips, a generated picture, motion graphics).")),
            }
        }
        (cx.rt.emit)(crate::ai::Event::Notice(format!("Making an AI video: {words}. This takes a few minutes.")));
        let label = args["name"].as_str().filter(|n| !n.trim().is_empty()).map(slug).unwrap_or_else(|| slug(args["prompt"].as_str().unwrap_or("")));
        let path = dir.join(format!("{label}-{}.mp4", crate::agent::unique() % 100_000));
        let cancel = cx.rt.cancel.clone();
        let emit = cx.rt.emit.clone();
        Some(match make_video(&key, &body, &path, &|| cancel.load(Ordering::SeqCst), &|s| emit(crate::ai::Event::Notice(s.to_string()))) {
            Ok(paid) => {
                (cx.rt.emit)(crate::ai::Event::Notice(format!("The AI video is ready ({}).", money(paid.or(cost)))));
                place(&path, "AI video", paid.or(cost), json!({ "model": body["model"], "seconds": body["duration"], "resolution": body["resolution"], "aspect_ratio": body["aspect_ratio"], "audio": body["generate_audio"] }))
            }
            Err(e) => Out::fail(e),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn veo() -> Value {
        json!({ "id": "google/veo-3.1-lite", "prices": { "duration_seconds_with_audio": "0.08", "duration_seconds_without_audio": "0.05", "duration_seconds_with_audio_720p": "0.05", "duration_seconds_without_audio_720p": "0.03" } })
    }

    /// A video reference goes into input_references, only for models that take video in.
    #[test]
    fn a_video_reference_goes_to_models_that_take_video() {
        let _g = crate::settings::TEST_DIRS.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("lara-v2v-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::env::set_var("LARA_CACHE_DIR", &d);
        let raw = json!({ "data": [
            { "id": "a/follows", "name": "Follows", "supported_resolutions": ["720p"], "supported_aspect_ratios": ["16:9"], "supported_durations": [5],
              "supported_frame_images": ["first_frame"], "input_modalities": [{ "type": "text" }, { "type": "image" }, { "type": "video" }], "required_input_modalities": ["text"] },
            { "id": "b/text-only", "name": "Text only", "supported_resolutions": ["720p"], "supported_aspect_ratios": ["16:9"], "supported_durations": [5],
              "supported_frame_images": [], "input_modalities": [{ "type": "text" }], "required_input_modalities": ["text"] },
            { "id": "c/edit", "name": "Edit", "supported_resolutions": [], "supported_aspect_ratios": [], "supported_durations": [],
              "input_modalities": [{ "type": "text" }, { "type": "video" }], "required_input_modalities": ["text", "video"] } ] });
        std::fs::write(d.join("openrouter-videos-models.json"), raw.to_string()).unwrap();
        let clip = d.join("render.mp4");
        std::fs::write(&clip, b"fake mp4").unwrap();
        let g = crate::ai::Generation::default();
        let args = json!({ "prompt": "a glass bottle on wet stone", "model": "a/follows", "reference_video": clip.display().to_string() });
        let (body, _, _) = video_request(&Keys { openrouter: "k".into(), ..Default::default() }, &g, &args, (1920, 1080)).unwrap();
        assert_eq!(body["input_references"][0]["type"], "video_url");
        assert!(body["input_references"][0]["video_url"]["url"].as_str().unwrap().starts_with("data:video/mp4;base64,"));
        let e = video_request(&Keys { openrouter: "k".into(), ..Default::default() }, &g, &json!({ "prompt": "x", "model": "b/text-only", "reference_video": clip.display().to_string() }), (1920, 1080)).unwrap_err();
        assert!(e.contains("Models that can: a/follows, c/edit"), "{e}");
        let e = video_request(&Keys { openrouter: "k".into(), ..Default::default() }, &g, &json!({ "prompt": "x", "model": "c/edit" }), (1920, 1080)).unwrap_err();
        assert!(e.contains("reference_video"), "{e}");
        std::env::remove_var("LARA_CACHE_DIR");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Live: a short idea comes back as a detailed Veo prompt. `cargo test -p lara-media live_enhance -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_enhance() {
        let cfg = Config::load();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let e = enhance(crate::claude::brain(&cfg).as_ref(), "a samurai in the rain", "google/veo-3.1-lite", "video", false, &stop).unwrap();
        eprintln!("{}
NEGATIVE: {:?}", e.prompt, e.negative);
        assert!(e.prompt.len() > 200 && e.prompt.to_lowercase().contains("samurai"));
    }

    #[test]
    fn the_enhancer_answer_splits_into_prompt_and_negative() {
        let e = parse_enhanced("```\nPrompt: Low-angle shot of a samurai.\nSFX: rain.\nNegative: blurry, extra fingers\n```");
        assert_eq!(e.prompt, "Low-angle shot of a samurai.\nSFX: rain.");
        assert_eq!(e.negative.as_deref(), Some("blurry, extra fingers"));
        let e = parse_enhanced("\"A cat on a roof at dusk.\"");
        assert_eq!(e.prompt, "A cat on a roof at dusk.");
        assert_eq!(e.negative, None);
        assert!(PROMPT_SKILL.contains("name: video-prompts"));
    }

    #[test]
    fn prices_follow_resolution_and_sound() {
        assert_eq!(estimate(&veo(), "720p", "16:9", 4, true), Some(0.2));
        assert_eq!(estimate(&veo(), "720p", "16:9", 4, false), Some(0.12));
        assert_eq!(estimate(&veo(), "1080p", "16:9", 8, true), Some(0.64));
        let grok = json!({ "prices": { "cents_per_image_input": "1", "cents_per_video_output_second_480p": "2", "cents_per_video_output_second_720p": "3" } });
        assert_eq!(estimate(&grok, "480p", "16:9", 5, true), Some(0.1));
        // Seedance is priced per video token: width x height x 24 fps x seconds / 1024.
        let seed = json!({ "prices": { "video_tokens": "0.0000035", "video_tokens_without_audio": "0.0000035" } });
        let e = estimate(&seed, "720p", "16:9", 5, true).unwrap();
        assert!((e - 1280.0 * 720.0 * 24.0 * 5.0 / 1024.0 * 0.0000035).abs() < 0.01, "{e}");
        assert_eq!(estimate(&json!({ "prices": {} }), "720p", "16:9", 5, true), None);
    }

    #[test]
    fn requests_fit_what_the_model_makes() {
        let offered = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(aspect_for("auto", (1080, 1920), &offered(&["16:9", "9:16"])).as_deref(), Some("9:16"));
        assert_eq!(aspect_for("auto", (1920, 1080), &[]).as_deref(), Some("16:9"));
        assert_eq!(aspect_for("4:5", (1920, 1080), &offered(&["16:9", "9:16", "1:1"])).as_deref(), Some("1:1"));
        assert_eq!(resolution_for("1080p", &offered(&["480p", "720p"])).as_deref(), Some("720p"));
        assert_eq!(resolution_for("720p", &offered(&["720p", "1080p"])).as_deref(), Some("720p"));
        assert_eq!(seconds_for(5, &[4, 6, 8]), 4);
        assert_eq!(seconds_for(7, &[4, 6, 8]), 6);
        assert_eq!(seconds_for(5, &[]), 5);
    }

    #[test]
    fn base64_round_trips() {
        let data: Vec<u8> = (0..=255u8).chain(0..7).collect();
        assert_eq!(decode_base64(&crate::ai::base64(&data)).unwrap(), data);
        assert_eq!(slug("A Cat, at Sunset!"), "a-cat-at-sunset");
        assert_eq!(slug("day-one-sunrise.png"), "day-one-sunrise");
    }

    /// Makes one real picture (about $0.004 from the OpenRouter credit).
    /// `cargo test -p lara-media live_generate_image -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_generate_image() {
        let cfg = Config::load();
        let key = Keys::from(&cfg);
        let dir = std::env::temp_dir().join("lara-genai-test");
        let _ = std::fs::create_dir_all(&dir);
        let (p, cost, body) = make_image(&key, &cfg.generation, &json!({ "prompt": "A red paper boat on a calm blue lake, morning light, photo" }), (1920, 1080), &dir).unwrap();
        println!("{} {:?} {body}", p.display(), cost);
        assert!(std::fs::metadata(&p).unwrap().len() > 10_000);
    }

    /// Makes one real, short, cheap video (a few cents). LARA_GEN_VIDEO_MODEL picks the model.
    /// `cargo test -p lara-media live_generate_video -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_generate_video() {
        let cfg = Config::load();
        let key = Keys::from(&cfg);
        let model = std::env::var("LARA_GEN_VIDEO_MODEL").unwrap_or_else(|_| "x-ai/grok-imagine-video-1.5-lite".into());
        let args = json!({ "prompt": "A red paper boat drifts on a calm lake, gentle water sounds, slow push in", "model": model, "seconds": 2, "resolution": "480p", "audio": true });
        let (body, cost, words) = video_request(&key, &cfg.generation, &args, (1920, 1080)).unwrap();
        println!("{words} estimate {cost:?} {body}");
        let path = std::env::temp_dir().join("lara-genai-test").join("boat.mp4");
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let paid = make_video(&key, &body, &path, &|| false, &|s| println!("{s}")).unwrap();
        println!("{} paid {paid:?}", path.display());
        assert!(std::fs::metadata(&path).unwrap().len() > 10_000);
    }

    #[test]
    fn any_saved_key_reaches_models_and_requests_fit_its_service() {
        let _g = crate::settings::TEST_DIRS.lock().unwrap_or_else(|e| e.into_inner());
        let google = Keys { google: "AIza-test".into(), ..Default::default() };
        let openai = Keys { openai: "sk-test".into(), ..Default::default() };
        assert!(image_models(&google, false).unwrap().iter().all(|m| m["id"].as_str().unwrap().starts_with("google:")));
        assert!(image_models(&openai, false).unwrap().iter().all(|m| m["id"].as_str().unwrap().starts_with("openai:")));
        assert!(video_models(&openai, false).unwrap_err().contains("Google or OpenRouter"));
        assert!(image_models(&Keys::default(), false).is_err());
        // The default OpenRouter model is not reachable with a Google key: the first Google model is used.
        let d = std::env::temp_dir().join(format!("lara-gen-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let frame = d.join("f.png");
        std::fs::write(&frame, crate::ai::base64(b"x").as_bytes()).unwrap();
        std::fs::write(&frame, [0x89u8, b'P', b'N', b'G']).unwrap();
        let g = crate::ai::Generation::default();
        let (body, cost, words) = video_request(&google, &g, &json!({ "prompt": "a boat at dawn", "seconds": 12, "first_frame": frame.display().to_string(), "last_frame": frame.display().to_string() }), (1080, 1920)).unwrap();
        assert_eq!(body["_provider"], "google");
        assert_eq!(body["model"], "gemini-omni-1.2-flash");
        assert_eq!(body["response_format"]["aspect_ratio"], "9:16");
        assert_eq!(body["response_format"]["duration"], "10s", "two frames allow at most 10 s");
        assert_eq!(body["input"].as_array().unwrap().len(), 3);
        assert_eq!(body["input"][2]["type"], "text");
        assert!(cost.unwrap() > 0.5 && words.contains("Gemini Omni Flash"));
        assert_eq!(provider_of("openai:gpt-image-2"), (Provider::OpenAi, "gpt-image-2"));
        assert_eq!(provider_of("google/veo-3.1"), (Provider::OpenRouter, "google/veo-3.1"));
        assert_eq!(openai_size("16:9"), "1536x1024");
        assert_eq!(openai_size("9:16"), "1024x1536");
        assert_eq!(openai_size("1:1"), "1024x1024");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn outputs_are_found_in_an_interaction() {
        let v = json!({ "id": "i1", "status": "completed", "input": [{ "type": "image", "data": "aW4=" }],
            "steps": [{ "type": "thought" }, { "type": "model_output", "content": [{ "type": "text", "text": "here" }, { "type": "video", "mime_type": "video/mp4", "uri": "https://x/files/abc" }] }] });
        assert_eq!(find_output(&v, "video").unwrap()["uri"], "https://x/files/abc");
        assert!(find_output(&v, "image").is_none(), "the input picture is not an output");
    }
}
