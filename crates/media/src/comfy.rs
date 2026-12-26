//! Open-source AI models (ComfyUI workflows) shown to people only as styles.
//!
//! A ComfyUI workflow is code: a graph of nodes. People never see it. A workflow becomes a style (kind `comfyui`)
//! with a name and a 10-second example; using the style asks only what a person would say: what to make, a
//! picture or video to start from, the shape and the length. Lara maps those onto the graph (prompt, negative,
//! load nodes, width and height, frame count) and runs it on a GPU service.
//!
//! GPU services (`<Lara data>/gpu.json`), any mix:
//! - **ComfyUI** itself on a machine (this computer, the studio, a rented box): `/system_stats`, `/queue`,
//!   `/object_info`, `/upload/image`, `/prompt`, `/history/{id}`, `/view`, `/interrupt`.
//! - **ComfyUI API** (SaladCloud's `comfyui-api` wrapper, as deployed on SaladCloud or anywhere): `GET /ready`,
//!   `POST /prompt` with `{prompt}` answering `{images: [base64 or URL], filenames}`. Pictures go inside the graph
//!   as base64; models may be given as URLs in the loader nodes and are downloaded and cached by the server.
//!   Behind SaladCloud's Container Gateway the key goes in a `Salad-Api-Key` header.
//! - **SaladCloud job queue** for long jobs (video): `POST {api}/organizations/{org}/projects/{project}/queues/
//!   {queue}/jobs` with `{input: {prompt}}`, then `GET …/jobs/{id}` until `succeeded`; `output` is the wrapper's
//!   answer. `{api}` defaults to `https://api.salad.com/api/public` and can point at Lara's own service instead
//!   (a commercial build must not ship a SaladCloud account key: its service holds that and checks each user).
//!
//! A job goes to a ComfyUI machine that has every node and model with the shortest queue, else a ready
//! ComfyUI API server, else a job queue. Several runs (`count`) spread over all of them at once.
//!
//! Authoring: when a workflow is added, Lara finds the custom node packs and model files it needs (from the
//! workflow's own model list and ComfyUI-Manager's public catalogues) and `manifest` writes the deploy list
//! (`custom_nodes`, `models.before_start`) for a ComfyUI API server, so one server image runs every style.

use crate::agent::{Cx, Kind, Out, Plugin, ToolDef, View};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const SALAD_API: &str = "https://api.salad.com/api/public";

// ---------------------------------------------------------------------------------------------
// The GPU services

#[derive(Clone, Debug, PartialEq)]
pub struct Worker {
    pub name: String,
    /// `comfyui`, `comfyui-api` or `salad-queue`.
    pub kind: String,
    pub url: String,
    pub token: String,
    pub enabled: bool,
    /// For a job queue: organisation, project and queue names.
    pub org: String,
    pub project: String,
    pub queue: String,
}

impl Worker {
    pub fn native(name: &str, url: &str) -> Worker {
        Worker { name: name.into(), kind: "comfyui".into(), url: url.into(), token: String::new(), enabled: true, org: String::new(), project: String::new(), queue: String::new() }
    }
    /// The header the key goes in: SaladCloud's own, or a bearer token.
    fn auth(&self) -> Option<String> {
        if self.token.is_empty() {
            return None;
        }
        let salad = self.kind == "salad-queue" || self.url.contains(".salad.cloud") || self.url.contains("api.salad.com");
        Some(if salad { format!("Salad-Api-Key: {}", self.token) } else { format!("Authorization: Bearer {}", self.token) })
    }
    fn jobs_url(&self) -> String {
        let base = if self.url.is_empty() { SALAD_API.to_string() } else { self.url.clone() };
        format!("{base}/organizations/{}/projects/{}/queues/{}/jobs", self.org, self.project, self.queue)
    }
}

fn config_file() -> PathBuf {
    crate::settings::data_dir().join("gpu.json")
}

pub fn workers() -> Vec<Worker> {
    let v: Value = std::fs::read_to_string(config_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(json!({}));
    v["workers"].as_array().into_iter().flatten().filter_map(|w| {
        let kind = w["kind"].as_str().filter(|k| ["comfyui", "comfyui-api", "salad-queue"].contains(k)).unwrap_or("comfyui").to_string();
        let url = match w["url"].as_str().filter(|u| !u.trim().is_empty()) {
            Some(u) => clean_url(u)?,
            None if kind == "salad-queue" => SALAD_API.to_string(),
            None => return None,
        };
        let s = |k: &str| w[k].as_str().unwrap_or("").trim().to_string();
        Some(Worker { name: w["name"].as_str().filter(|n| !n.trim().is_empty()).unwrap_or(&url).to_string(), kind, url, token: s("token"), enabled: w["enabled"].as_bool().unwrap_or(true), org: s("org"), project: s("project"), queue: s("queue") })
    }).collect()
}

/// The list for the window: keys are never sent back, only whether there is one.
pub fn workers_public() -> Value {
    json!(workers().iter().map(|w| json!({ "name": w.name, "kind": w.kind, "url": w.url, "hasToken": !w.token.is_empty(), "enabled": w.enabled, "org": w.org, "project": w.project, "queue": w.queue })).collect::<Vec<_>>())
}

/// Save the list from the window. One sent without a key keeps the key saved for the same address and queue.
pub fn save_workers(list: &Value) -> Result<(), String> {
    let old = workers();
    let mut out = vec![];
    for w in list.as_array().ok_or("A list of GPU services was expected.")? {
        let kind = w["kind"].as_str().filter(|k| ["comfyui", "comfyui-api", "salad-queue"].contains(k)).unwrap_or("comfyui");
        let s = |k: &str| w[k].as_str().unwrap_or("").trim().to_string();
        let url = match s("url") {
            u if u.is_empty() && kind == "salad-queue" => SALAD_API.to_string(),
            u => clean_url(&u).ok_or_else(|| format!("\"{u}\" is not a web address (like http://192.168.1.20:8188).", u = s("url")))?,
        };
        if kind == "salad-queue" && (s("org").is_empty() || s("project").is_empty() || s("queue").is_empty()) {
            return Err("A job queue needs its organisation, project and queue names (from the SaladCloud portal).".into());
        }
        let token = match w["token"].as_str() {
            Some(t) if !t.trim().is_empty() => t.trim().to_string(),
            _ if w["clearToken"].as_bool() == Some(true) => String::new(),
            _ => old.iter().find(|o| o.url == url && o.queue == s("queue")).map(|o| o.token.clone()).unwrap_or_default(),
        };
        out.push(json!({ "name": s("name"), "kind": kind, "url": url, "token": token, "enabled": w["enabled"].as_bool().unwrap_or(true), "org": s("org"), "project": s("project"), "queue": s("queue") }));
    }
    let f = config_file();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    std::fs::write(&f, serde_json::to_string_pretty(&json!({ "workers": out })).unwrap()).map_err(|e| format!("The GPU services could not be saved ({e})."))
}

/// `192.168.1.5:8188` → `http://192.168.1.5:8188`; no trailing slash. None when it is not an address.
pub fn clean_url(u: &str) -> Option<String> {
    let u = u.trim().trim_end_matches('/');
    if u.is_empty() || u.contains(char::is_whitespace) {
        return None;
    }
    let u = if u.starts_with("http://") || u.starts_with("https://") { u.to_string() } else { format!("http://{u}") };
    let host = u.split("://").nth(1)?.split('/').next()?;
    (!host.is_empty()).then_some(u)
}

// ---------------------------------------------------------------------------------------------
// HTTP (curl; the key goes through standard input as a header, never on the command line; bodies go in a file)

/// One request: the status and the body.
fn request(w: &Worker, method: &str, url: &str, body: Option<&Value>, extra: &[&str], max_secs: u32) -> Result<(u16, Vec<u8>), String> {
    let mut c = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let tmp = body.map(|_| crate::settings::cache_dir().join(format!("gpu-request-{}-{}.json", std::process::id(), crate::agent::unique())));
    if let (Some(t), Some(b)) = (&tmp, body) {
        let _ = std::fs::create_dir_all(t.parent().unwrap());
        std::fs::write(t, b.to_string()).map_err(|e| e.to_string())?;
    }
    c.args(["-sS", "-L", "-X", method, "--max-time", &max_secs.to_string(), "--connect-timeout", "8", "-w", "\n@@%{http_code}", "-K", "-"]).args(extra);
    if let Some(t) = &tmp {
        c.arg("-H").arg("Content-Type: application/json").arg("--data-binary").arg(format!("@{}", t.display()));
    }
    c.arg(url).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let out = (|| {
        let mut child = c.spawn().map_err(|e| format!("Lara could not start curl ({e})."))?;
        {
            use std::io::Write;
            let mut i = child.stdin.take().ok_or("curl did not start")?;
            if let Some(h) = w.auth() {
                let _ = writeln!(i, "header = \"{}\"", h.replace(['"', '\r', '\n'], ""));
            }
        }
        child.wait_with_output().map_err(|e| e.to_string())
    })();
    if let Some(t) = tmp {
        let _ = std::fs::remove_file(t);
    }
    let o = out?;
    let mut b = o.stdout;
    let at = b.windows(3).rposition(|x| x == b"\n@@").ok_or_else(|| format!("{} could not be reached ({}).", w.name, String::from_utf8_lossy(&o.stderr).trim()))?;
    let code: u16 = String::from_utf8_lossy(&b[at + 3..]).trim().parse().unwrap_or(0);
    b.truncate(at);
    if code == 0 {
        return Err(format!("{} could not be reached ({}).", w.name, String::from_utf8_lossy(&o.stderr).trim()));
    }
    Ok((code, b))
}

fn json_of(w: &Worker, what: &str, (code, b): (u16, Vec<u8>)) -> Result<Value, String> {
    let v: Value = serde_json::from_slice(&b).map_err(|_| format!("{} answered {what} with something unexpected (HTTP {code}): {}", w.name, String::from_utf8_lossy(&b).chars().take(200).collect::<String>()))?;
    if code >= 400 {
        let why = v["error"]["message"].as_str().or(v["error"].as_str()).or(v["message"].as_str()).or(v["detail"].as_str()).map(str::to_string).unwrap_or_else(|| v.to_string().chars().take(300).collect());
        return Err(match code {
            401 | 403 => format!("{} refused the key (HTTP {code}): check it in Settings → GPU services.", w.name),
            _ => format!("{} answered {what} with HTTP {code}: {why}", w.name),
        });
    }
    Ok(v)
}

fn get_json(w: &Worker, path: &str, max_secs: u32) -> Result<Value, String> {
    json_of(w, path, request(w, "GET", &format!("{}{path}", w.url), None, &[], max_secs)?)
}

fn post_json(w: &Worker, path: &str, body: &Value) -> Result<Value, String> {
    let r = request(w, "POST", &format!("{}{path}", w.url), Some(body), &[], 60)?;
    if r.1.iter().all(|c| c.is_ascii_whitespace()) && r.0 < 300 {
        return Ok(json!({}));
    }
    json_of(w, path, r)
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

// ---------------------------------------------------------------------------------------------
// What a service has

/// A service's state: reachable, its graphics card and memory, its queue.
pub fn probe(w: &Worker) -> Value {
    let started = Instant::now();
    let ms = || started.elapsed().as_millis() as u64;
    match w.kind.as_str() {
        "comfyui-api" => match request(w, "GET", &format!("{}/ready", w.url), None, &[], 10) {
            Ok((200, _)) => json!({ "name": w.name, "kind": w.kind, "url": w.url, "online": true, "ms": ms(), "gpu": "ComfyUI API server", "running": 0, "pending": 0, "inflight": inflight(&w.url) }),
            Ok((503, _)) => json!({ "name": w.name, "kind": w.kind, "url": w.url, "online": false, "error": format!("{} is starting or busy (not ready yet).", w.name) }),
            Ok((code, b)) => json!({ "name": w.name, "kind": w.kind, "url": w.url, "online": false, "error": json_of(w, "/ready", (code, b)).err().unwrap_or_else(|| format!("HTTP {code}")) }),
            Err(e) => json!({ "name": w.name, "kind": w.kind, "url": w.url, "online": false, "error": e }),
        },
        "salad-queue" => {
            let url = w.jobs_url();
            let queue_url = url.trim_end_matches("/jobs").to_string();
            match request(w, "GET", &queue_url, None, &[], 15).and_then(|r| json_of(w, "the queue", r)) {
                Ok(_) => json!({ "name": w.name, "kind": w.kind, "url": w.url, "online": true, "ms": ms(), "gpu": format!("Job queue {}", w.queue), "running": 0, "pending": 0, "inflight": inflight(&url) }),
                Err(e) => json!({ "name": w.name, "kind": w.kind, "url": w.url, "online": false, "error": e }),
            }
        }
        _ => match get_json(w, "/system_stats", 8) {
            Ok(stats) => {
                let dev = stats["devices"].as_array().and_then(|d| d.first()).cloned().unwrap_or_default();
                let q = get_json(w, "/queue", 8).unwrap_or_default();
                let n = |k: &str| q[k].as_array().map_or(0, |a| a.len());
                json!({ "name": w.name, "kind": w.kind, "url": w.url, "online": true, "ms": ms(),
                    "gpu": dev["name"].as_str().unwrap_or("").split(" : ").next().unwrap_or(""), "vramTotal": dev["vram_total"], "vramFree": dev["vram_free"],
                    "comfyui": stats["system"]["comfyui_version"], "running": n("queue_running"), "pending": n("queue_pending"), "inflight": inflight(&w.url) })
            }
            Err(e) => json!({ "name": w.name, "kind": w.kind, "url": w.url, "online": false, "error": e }),
        },
    }
}

/// The node list (`/object_info`) of a ComfyUI machine, kept for ten minutes.
fn object_info(w: &Worker) -> Result<Value, String> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, Value)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some((t, v)) = cache.lock().unwrap().get(&w.url) {
        if t.elapsed() < Duration::from_secs(600) {
            return Ok(v.clone());
        }
    }
    let v = get_json(w, "/object_info", 60)?;
    if !v.is_object() {
        return Err(format!("{} gave no node list.", w.name));
    }
    cache.lock().unwrap().insert(w.url.clone(), (Instant::now(), v.clone()));
    Ok(v)
}

/// Lara's own jobs running on each service (its queue may not show them yet).
fn inflight_map() -> &'static Mutex<HashMap<String, usize>> {
    static M: OnceLock<Mutex<HashMap<String, usize>>> = OnceLock::new();
    M.get_or_init(Default::default)
}
fn inflight(url: &str) -> usize {
    *inflight_map().lock().unwrap().get(url).unwrap_or(&0)
}
struct Busy(String);
impl Busy {
    fn new(url: &str) -> Busy {
        *inflight_map().lock().unwrap().entry(url.to_string()).or_default() += 1;
        Busy(url.to_string())
    }
}
impl Drop for Busy {
    fn drop(&mut self) {
        if let Some(n) = inflight_map().lock().unwrap().get_mut(&self.0) {
            *n = n.saturating_sub(1);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Workflows

/// What a workflow needs from a machine: node types, and model files (node, field, file).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Needs {
    pub nodes: Vec<String>,
    pub models: Vec<(String, String, String)>,
}

const MODEL_EXT: &[&str] = &[".safetensors", ".ckpt", ".pt", ".pth", ".gguf", ".bin", ".sft", ".onnx"];

pub fn needs(api: &Value) -> Needs {
    let mut n = Needs::default();
    for (id, node) in api.as_object().into_iter().flatten() {
        if let Some(c) = node["class_type"].as_str() {
            if !n.nodes.iter().any(|x| x == c) {
                n.nodes.push(c.to_string());
            }
        }
        for (field, v) in node["inputs"].as_object().into_iter().flatten() {
            if let Some(s) = v.as_str() {
                if MODEL_EXT.iter().any(|e| s.to_lowercase().ends_with(e)) {
                    n.models.push((id.clone(), field.clone(), s.to_string()));
                }
            }
        }
    }
    n
}

/// What is missing on a machine for this workflow (empty: it can run it).
pub fn missing(api: &Value, info: &Value) -> Vec<String> {
    let n = needs(api);
    let mut out = vec![];
    for c in &n.nodes {
        if info.get(c).is_none() {
            out.push(format!("the node {c}"));
        }
    }
    for (id, field, file) in &n.models {
        let class = api[id]["class_type"].as_str().unwrap_or("");
        let spec = info[class]["input"]["required"].get(field).or_else(|| info[class]["input"]["optional"].get(field));
        let options: Vec<String> = spec.and_then(|s| s[0].as_array().or_else(|| s[1]["options"].as_array())).into_iter().flatten().filter_map(Value::as_str).map(|x| x.replace('\\', "/")).collect();
        if spec.is_some() && !options.is_empty() && !options.iter().any(|o| *o == file.replace('\\', "/")) {
            out.push(format!("the model {file}"));
        }
    }
    out
}

/// A workflow input the person (or the agent) fills in.
pub fn inputs(api: &Value) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    let obj = match api.as_object() {
        Some(o) => o,
        None => return out,
    };
    // Which text nodes feed a sampler's negative input.
    let mut negative_ids = vec![];
    for node in obj.values() {
        if let Some(neg) = node["inputs"]["negative"].as_array() {
            if let Some(id) = neg.first().and_then(|x| x.as_str().map(str::to_string).or_else(|| x.as_u64().map(|n| n.to_string()))) {
                negative_ids.push(id);
            }
        }
    }
    let mut ids: Vec<&String> = obj.keys().collect();
    ids.sort_by_key(|k| k.parse::<u64>().unwrap_or(u64::MAX));
    for id in ids {
        let node = &obj[id];
        let class = node["class_type"].as_str().unwrap_or("");
        let title = node["_meta"]["title"].as_str().unwrap_or(class);
        for (field, v) in node["inputs"].as_object().into_iter().flatten() {
            if v.is_array() {
                continue; // a link from another node
            }
            let f = field.as_str();
            let kind = if (f == "text" || f == "prompt" || f == "positive_prompt" || f == "text_g") && v.is_string() && !class.contains("Load") {
                if negative_ids.contains(id) || title.to_lowercase().contains("neg") || f.contains("negative") { "negative" } else { "text" }
            } else if f == "negative_prompt" && v.is_string() {
                "negative"
            } else if class.starts_with("LoadImage") && f == "image" {
                "image"
            } else if (class.contains("LoadVideo") || class.contains("Load Video")) && (f == "video" || f == "file") {
                "video"
            } else if class.contains("LoadAudio") && f == "audio" {
                "audio"
            } else if (f == "seed" || f == "noise_seed") && v.is_number() {
                "seed"
            } else if ["width", "height", "length", "num_frames", "frame_count", "frames", "batch_size", "steps", "cfg", "fps", "frame_rate", "denoise", "duration"].contains(&f) && v.is_number() {
                "number"
            } else {
                continue;
            };
            let key = match kind {
                "text" if !out.iter().any(|x| x["key"] == "prompt") => "prompt".to_string(),
                "negative" if !out.iter().any(|x| x["key"] == "negative") => "negative".to_string(),
                "image" if !out.iter().any(|x| x["key"] == "image") => "image".to_string(),
                "video" if !out.iter().any(|x| x["key"] == "video") => "video".to_string(),
                "audio" if !out.iter().any(|x| x["key"] == "audio") => "audio".to_string(),
                "seed" if !out.iter().any(|x| x["key"] == "seed") => "seed".to_string(),
                "number" if !out.iter().any(|x| x["key"] == f) => f.to_string(),
                _ => format!("{id}.{f}"),
            };
            out.push(json!({ "key": key, "kind": kind, "node": id, "field": f, "label": format!("{title}: {f}"), "default": v }));
        }
    }
    out
}

fn is_widget_type(t: &Value) -> bool {
    t.is_array() || matches!(t.as_str(), Some("INT" | "FLOAT" | "STRING" | "BOOLEAN" | "COMBO"))
}

const CONTROL: &[&str] = &["fixed", "increment", "decrement", "randomize"];

/// A workflow file → the API form. The API export is used as it is. A saved workflow (with `nodes` and `links`)
/// is converted: with a ComfyUI machine's node list when there is one (it gives the order of each node's
/// settings), else from the workflow itself (current ComfyUI saves every setting's name with the node), so
/// workflows can be added before any GPU is connected.
pub fn to_api(workflow: &Value, info: Option<&Value>) -> Result<Value, String> {
    if workflow.get("nodes").is_none() {
        let ok = workflow.as_object().map_or(false, |o| !o.is_empty() && o.values().all(|n| n["class_type"].is_string()));
        return if ok { Ok(workflow.clone()) } else { Err("This is not a ComfyUI workflow (expected the API export or a saved workflow).".into()) };
    }
    let nodes = workflow["nodes"].as_array().ok_or("The workflow has no nodes.")?;
    // link id → (from node, from slot)
    let mut links: HashMap<u64, (u64, u64)> = HashMap::new();
    for l in workflow["links"].as_array().into_iter().flatten() {
        if let Some(a) = l.as_array() {
            if a.len() >= 5 {
                links.insert(a[0].as_u64().unwrap_or(0), (a[1].as_u64().unwrap_or(0), a[2].as_u64().unwrap_or(0)));
            }
        } else if let (Some(id), Some(from), Some(slot)) = (l["id"].as_u64(), l["origin_id"].as_u64(), l["origin_slot"].as_u64()) {
            links.insert(id, (from, slot));
        }
    }
    let by_id: HashMap<u64, &Value> = nodes.iter().filter_map(|n| Some((n["id"].as_u64()?, n))).collect();
    let skip = |t: &str| matches!(t, "Note" | "MarkdownNote" | "PrimitiveNode" | "Reroute") || t.starts_with("Note");
    // Follow reroutes back to the real source.
    let source = |mut link: u64| -> Option<(u64, u64)> {
        for _ in 0..50 {
            let (from, slot) = *links.get(&link)?;
            let n = by_id.get(&from)?;
            let t = n["type"].as_str().unwrap_or("");
            if t == "Reroute" {
                link = n["inputs"][0]["link"].as_u64()?;
                continue;
            }
            if t == "PrimitiveNode" {
                return None; // its value is already in the target's settings
            }
            return Some((from, slot));
        }
        None
    };
    let mut api = Map::new();
    for n in nodes {
        let t = n["type"].as_str().unwrap_or("");
        if skip(t) {
            continue;
        }
        let mode = n["mode"].as_u64().unwrap_or(0);
        if mode == 2 || mode == 4 {
            continue; // muted or bypassed
        }
        let linked: HashMap<String, Option<u64>> = n["inputs"].as_array().into_iter().flatten().filter_map(|i| Some((i["name"].as_str()?.to_string(), i["link"].as_u64()))).collect();
        let mut inputs = Map::new();
        let link_or = |name: &str, v: Option<Value>, inputs: &mut Map<String, Value>| {
            if let Some(Some(l)) = linked.get(name) {
                if let Some((from, slot)) = source(*l) {
                    inputs.insert(name.to_string(), json!([from.to_string(), slot]));
                    return;
                }
            }
            if let Some(v) = v {
                inputs.insert(name.to_string(), v);
            }
        };
        // Links that are not settings (MODEL, IMAGE, …) always count.
        let mut names: Vec<(String, bool)> = vec![];
        match info.and_then(|i| i.get(t)) {
            Some(spec) => {
                let mut order: Vec<(String, Value)> = vec![];
                for part in ["required", "optional"] {
                    for (k, v) in spec["input"][part].as_object().into_iter().flatten() {
                        order.push((k.clone(), v.clone()));
                    }
                }
                if let Some(o) = spec["input_order"].as_object() {
                    let mut named = vec![];
                    for part in ["required", "optional"] {
                        for k in o.get(part).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                            if let Some(x) = order.iter().find(|(n, _)| n == k) {
                                named.push(x.clone());
                            }
                        }
                    }
                    if !named.is_empty() {
                        order = named;
                    }
                }
                names = order.iter().map(|(k, s)| (k.clone(), is_widget_type(&s[0]))).collect();
            }
            None => {
                // The workflow's own record: every input, settings marked with `widget`.
                for i in n["inputs"].as_array().into_iter().flatten() {
                    if let Some(name) = i["name"].as_str() {
                        names.push((name.to_string(), i.get("widget").is_some()));
                    }
                }
                let has_values = n["widgets_values"].as_array().map_or(false, |a| !a.is_empty());
                if has_values && !names.iter().any(|(_, w)| *w) && n["widgets_values"].is_array() {
                    return Err(format!("The node \"{t}\" does not say which setting is which in this saved workflow. Export it from ComfyUI with Workflow → Export (API), or connect a ComfyUI machine so Lara can read its node list."));
                }
            }
        }
        match &n["widgets_values"] {
            // Some nodes (Video Helper Suite) keep their settings by name.
            Value::Object(o) => {
                for (name, is_widget) in &names {
                    if *is_widget {
                        link_or(name, o.get(name).cloned(), &mut inputs);
                    } else {
                        link_or(name, None, &mut inputs);
                    }
                }
                for (k, v) in o {
                    if k != "videopreview" && !inputs.contains_key(k) && !v.is_object() {
                        inputs.insert(k.clone(), v.clone());
                    }
                }
            }
            other => {
                let values = other.as_array().cloned().unwrap_or_default();
                let mut wi = 0usize;
                for (name, is_widget) in &names {
                    if *is_widget {
                        let v = values.get(wi).cloned();
                        wi += 1;
                        // A seed's "randomize / fixed" choice takes the next slot.
                        if values.get(wi).and_then(Value::as_str).map_or(false, |x| CONTROL.contains(&x)) && v.as_ref().map_or(false, Value::is_number) {
                            wi += 1;
                        }
                        link_or(name, v, &mut inputs);
                    } else {
                        link_or(name, None, &mut inputs);
                    }
                }
            }
        }
        let title = n["title"].as_str().unwrap_or(t);
        api.insert(n["id"].as_u64().unwrap_or(0).to_string(), json!({ "class_type": t, "inputs": inputs, "_meta": { "title": title } }));
    }
    if api.is_empty() {
        return Err("The workflow has no nodes that run.".into());
    }
    Ok(Value::Object(api))
}

/// Fill a workflow's inputs: `values` by input key (prompt, negative, image, seed, width…) or by "node.field".
/// Files (image, video, audio) are given as they should reach the service (a name on the machine, a URL or
/// base64).
pub fn fill(api: &Value, values: &Map<String, Value>) -> Result<Value, String> {
    let mut out = api.clone();
    let list = inputs(api);
    for (k, v) in values {
        if v.is_null() {
            continue;
        }
        let target = list.iter().find(|i| i["key"] == k.as_str()).map(|i| (i["node"].as_str().unwrap_or("").to_string(), i["field"].as_str().unwrap_or("").to_string())).or_else(|| k.split_once('.').map(|(a, b)| (a.to_string(), b.to_string())));
        let (node, field) = target.ok_or_else(|| format!("The workflow has no input called {k}. Its inputs: {}", list.iter().filter_map(|i| i["key"].as_str()).collect::<Vec<_>>().join(", ")))?;
        if out.get(&node).is_none() {
            return Err(format!("The workflow has no node {node}."));
        }
        out[&node]["inputs"][&field] = v.clone();
    }
    // A seed not given is new each time, so repeated runs differ.
    if !values.contains_key("seed") {
        for i in list.iter().filter(|i| i["kind"] == "seed") {
            let seed = (crate::agent::unique().wrapping_mul(6364136223846793005) >> 16) % 1_000_000_000_000;
            out[i["node"].as_str().unwrap_or("")]["inputs"][i["field"].as_str().unwrap_or("")] = json!(seed);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// What people are asked: the style's simple inputs

/// The family of models a workflow runs (for prompt writing and frame-count rules).
pub fn family(api: &Value) -> &'static str {
    let mut text = String::new();
    for node in api.as_object().into_iter().flatten().map(|(_, n)| n) {
        text.push_str(&node["class_type"].as_str().unwrap_or("").to_lowercase());
        text.push(' ');
        for v in node["inputs"].as_object().into_iter().flatten().map(|(_, v)| v) {
            if let Some(s) = v.as_str() {
                if MODEL_EXT.iter().any(|e| s.to_lowercase().ends_with(e)) || s.starts_with("http") {
                    text.push_str(&s.to_lowercase());
                    text.push(' ');
                }
            }
        }
    }
    for (needle, name) in [("wan", "Wan"), ("ltx", "LTX-Video"), ("hunyuan", "HunyuanVideo"), ("cogvideo", "CogVideoX"), ("mochi", "Mochi"), ("flux", "Flux"), ("sd3", "Stable Diffusion 3"), ("sdxl", "SDXL"), ("qwen", "Qwen-Image"), ("hidream", "HiDream"), ("stable_audio", "Stable Audio"), ("ace", "ACE-Step")] {
        if text.contains(needle) {
            return name;
        }
    }
    "Stable Diffusion"
}

/// What the workflow makes: "video", "audio" or "image".
pub fn makes(api: &Value) -> &'static str {
    let classes: Vec<String> = api.as_object().into_iter().flatten().filter_map(|(_, n)| n["class_type"].as_str().map(str::to_lowercase)).collect();
    if classes.iter().any(|c| c.contains("videocombine") || c.contains("savevideo") || c.contains("createvideo") || c.contains("saveanimated") || c.contains("savewebm")) {
        "video"
    } else if classes.iter().any(|c| c.contains("saveaudio")) {
        "audio"
    } else {
        "image"
    }
}

/// The questions a style asks: always what to make; a picture, video or sound to start from when the workflow
/// loads one; the shape when it has a size; the length when it makes video.
pub fn simple_inputs(api: &Value) -> Vec<Value> {
    let ins = inputs(api);
    let has = |k: &str| ins.iter().any(|i| i["key"] == k);
    let mut out = vec![json!({ "key": "prompt", "kind": "text", "label": "What to make" })];
    for (k, label) in [("image", "Picture to start from"), ("video", "Video to start from"), ("audio", "Sound to use")] {
        if has(k) {
            out.push(json!({ "key": k, "kind": k, "label": label }));
        }
    }
    if has("width") && has("height") {
        out.push(json!({ "key": "shape", "kind": "shape", "label": "Shape" }));
    }
    if makes(api) == "video" && ["length", "num_frames", "frame_count", "frames", "duration"].iter().any(|k| has(k)) {
        out.push(json!({ "key": "seconds", "kind": "seconds", "label": "Length" }));
    }
    out
}

fn round_to(x: f64, m: u32) -> u32 {
    (((x / m as f64).round() as u32).max(1)) * m
}

/// The simple answers (what to make, a picture, shape, length) turned into the workflow's own inputs.
/// `shape` is "16:9", "9:16", "1:1"… (the workflow's size is kept in pixels area, only its shape changes).
pub fn simple_values(api: &Value, prompt: Option<&str>, negative: Option<&str>, files: &[(&str, &str)], shape: Option<(u32, u32)>, seconds: Option<f64>) -> Map<String, Value> {
    let ins = inputs(api);
    let get = |k: &str| ins.iter().find(|i| i["key"] == k).map(|i| i["default"].clone());
    let mut v = Map::new();
    if let Some(p) = prompt.filter(|p| !p.trim().is_empty()) {
        if get("prompt").is_some() {
            v.insert("prompt".into(), json!(p));
        }
    }
    if let Some(n) = negative.filter(|p| !p.trim().is_empty()) {
        if get("negative").is_some() {
            v.insert("negative".into(), json!(n));
        }
    }
    for (k, path) in files {
        if get(k).is_some() && !path.trim().is_empty() {
            v.insert(k.to_string(), json!(path));
        }
    }
    let fam = family(api);
    if let (Some((sw, sh)), Some(w), Some(h)) = (shape, get("width").and_then(|x| x.as_f64()), get("height").and_then(|x| x.as_f64())) {
        let area = w * h;
        let ratio = sw as f64 / sh.max(1) as f64;
        let step = if fam == "LTX-Video" { 32 } else { 16 };
        let nw = round_to((area * ratio).sqrt(), step);
        let nh = round_to(area / (area * ratio).sqrt(), step);
        v.insert("width".into(), json!(nw));
        v.insert("height".into(), json!(nh));
    }
    if let Some(secs) = seconds.filter(|s| *s > 0.0) {
        if get("duration").is_some() {
            v.insert("duration".into(), json!(secs));
        } else if let Some(key) = ["length", "num_frames", "frame_count", "frames"].into_iter().find(|k| get(k).is_some()) {
            let fps = get("fps").or_else(|| get("frame_rate")).and_then(|x| x.as_f64()).unwrap_or(match fam { "LTX-Video" => 24.0, "HunyuanVideo" => 24.0, _ => 16.0 });
            let raw = (secs * fps).round().max(1.0) as u32;
            // Wan and Hunyuan take 4n+1 frames, LTX 8n+1.
            let frames = match fam {
                "Wan" | "HunyuanVideo" => (raw / 4) * 4 + 1,
                "LTX-Video" => (raw / 8) * 8 + 1,
                _ => raw,
            };
            v.insert(key.into(), json!(frames));
        }
    }
    v
}

// ---------------------------------------------------------------------------------------------
// Authoring: which node packs and model files a workflow needs (ComfyUI-Manager's public catalogues)

/// A JSON catalogue from ComfyUI-Manager's repository, kept for a week.
fn catalogue(name: &str) -> Option<Value> {
    let f = crate::settings::cache_dir().join(format!("comfy-{name}"));
    let fresh = std::fs::metadata(&f).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map_or(false, |a| a < Duration::from_secs(7 * 86400));
    if !fresh {
        if let Ok(v) = crate::stock::get_json(&format!("https://raw.githubusercontent.com/ltdrdata/ComfyUI-Manager/main/{name}"), None) {
            let _ = std::fs::create_dir_all(f.parent().unwrap());
            let _ = std::fs::write(&f, v.to_string());
            return Some(v);
        }
    }
    std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str(&t).ok())
}

/// The node pack (git address) each custom node type comes from. Built-in nodes are in no pack.
pub fn node_packs(api: &Value, map: Option<&Value>) -> (Vec<String>, Vec<String>) {
    let mut packs = vec![];
    let mut unknown = vec![];
    let Some(map) = map.and_then(Value::as_object) else { return (packs, unknown) };
    for c in needs(api).nodes {
        let found = map.iter().find(|(_, v)| v[0].as_array().map_or(false, |a| a.iter().any(|x| x == c.as_str())) || v[1]["nodename_pattern"].as_str().map_or(false, |p| simple_match(p, &c)));
        match found {
            Some((repo, _)) if repo.contains("comfyanonymous/ComfyUI") && !repo.contains("ComfyUI_") => {}
            Some((repo, _)) => {
                if !packs.contains(repo) {
                    packs.push(repo.clone());
                }
            }
            None => unknown.push(c),
        }
    }
    (packs, unknown)
}

/// The few regular expressions ComfyUI-Manager uses for node names: prefixes and suffixes.
fn simple_match(pattern: &str, name: &str) -> bool {
    let p = pattern.trim_start_matches('^').trim_end_matches('$');
    if let Some(rest) = p.strip_suffix(".*") {
        return !rest.contains(['(', '[', '|', '\\']) && name.starts_with(rest);
    }
    if let Some(rest) = p.strip_prefix(".*") {
        return !rest.contains(['(', '[', '|', '\\']) && name.ends_with(rest);
    }
    false
}

/// The models folder a loader setting reads from.
pub fn model_dir(class: &str, field: &str) -> &'static str {
    let c = class.to_lowercase();
    match field {
        "ckpt_name" => "checkpoints",
        "vae_name" => "vae",
        "lora_name" | "lora" => "loras",
        "unet_name" => if c.contains("gguf") { "unet" } else { "diffusion_models" },
        "clip_name" | "clip_name1" | "clip_name2" | "clip_name3" | "clip_name4" => if c.contains("vision") { "clip_vision" } else { "text_encoders" },
        "control_net_name" => "controlnet",
        "model_name" if c.contains("upscale") => "upscale_models",
        "style_model_name" => "style_models",
        "ipadapter_file" => "ipadapter",
        "audio_model" => "checkpoints",
        _ => if c.contains("lora") { "loras" } else if c.contains("vae") { "vae" } else { "diffusion_models" },
    }
}

/// Every model file the workflow loads, with where it goes and (when known) where to download it: from the
/// saved workflow's own model list (ComfyUI templates carry one), else ComfyUI-Manager's model list.
pub fn model_sources(api: &Value, workflow: &Value, list: Option<&Value>) -> Vec<Value> {
    let mut own: HashMap<String, (String, String)> = HashMap::new();
    for n in workflow["nodes"].as_array().into_iter().flatten() {
        for m in n["properties"]["models"].as_array().into_iter().flatten() {
            if let (Some(name), Some(url)) = (m["name"].as_str(), m["url"].as_str()) {
                own.insert(name.to_string(), (url.to_string(), m["directory"].as_str().unwrap_or("").to_string()));
            }
        }
    }
    for m in workflow["models"].as_array().into_iter().flatten() {
        if let (Some(name), Some(url)) = (m["name"].as_str(), m["url"].as_str()) {
            own.insert(name.to_string(), (url.to_string(), m["directory"].as_str().unwrap_or("").to_string()));
        }
    }
    let catalogue: Vec<&Value> = list.and_then(|l| l["models"].as_array()).map(|a| a.iter().collect()).unwrap_or_default();
    needs(api).models.into_iter().map(|(node, field, file)| {
        let class = api[&node]["class_type"].as_str().unwrap_or("");
        let base = file.rsplit(['/', '\\']).next().unwrap_or(&file).to_string();
        let (url, dir) = match own.get(&file).or_else(|| own.get(&base)) {
            Some((u, d)) => (Some(u.clone()), if d.is_empty() { model_dir(class, &field).to_string() } else { d.clone() }),
            None => (catalogue.iter().find(|m| m["filename"].as_str() == Some(base.as_str())).and_then(|m| m["url"].as_str()).map(str::to_string), model_dir(class, &field).to_string()),
        };
        json!({ "node": node, "field": field, "file": file, "url": url, "dir": dir })
    }).collect()
}

/// The deploy list for a ComfyUI API server that runs every workflow style: node packs and models
/// (`MANIFEST_JSON` for SaladCloud's comfyui-api), and what is still missing a download address.
pub fn manifest() -> Value {
    let mut packs: Vec<String> = vec![];
    let mut models: Vec<Value> = vec![];
    let mut missing: Vec<Value> = vec![];
    for v in crate::styles::all().into_iter().filter(|v| v["kind"] == "comfyui") {
        for p in v["recipe"]["custom_nodes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !packs.iter().any(|x| x == p) {
                packs.push(p.to_string());
            }
        }
        for m in v["recipe"]["models"].as_array().into_iter().flatten() {
            let file = m["file"].as_str().unwrap_or("");
            match m["url"].as_str() {
                Some(url) => {
                    let local = format!("/opt/ComfyUI/models/{}/{}", m["dir"].as_str().unwrap_or("checkpoints"), file.replace('\\', "/"));
                    if !models.iter().any(|x| x["local_path"] == local.as_str()) {
                        models.push(json!({ "url": url, "local_path": local }));
                    }
                }
                None => missing.push(json!({ "style": v["name"], "file": file, "dir": m["dir"] })),
            }
        }
    }
    json!({ "manifest": { "custom_nodes": packs, "models": { "before_start": models } }, "missing_urls": missing })
}

// ---------------------------------------------------------------------------------------------
// Running

/// The best service for a workflow, and why the others were not used: a ComfyUI machine with every node and
/// model and the shortest queue, else a ready ComfyUI API server, else a job queue.
pub fn choose(api: &Value) -> Result<Worker, String> {
    let mut notes = vec![];
    let mut best: Option<(usize, usize, i64, Worker)> = None;
    let all: Vec<Worker> = workers().into_iter().filter(|w| w.enabled).collect();
    let probes: Vec<Value> = std::thread::scope(|s| {
        let hs: Vec<_> = all.iter().map(|w| s.spawn(move || probe(w))).collect();
        hs.into_iter().map(|h| h.join().unwrap_or_default()).collect()
    });
    for (w, p) in all.into_iter().zip(probes) {
        if p["online"] != true {
            notes.push(p["error"].as_str().map(str::to_string).unwrap_or_else(|| format!("{} is offline", w.name)));
            continue;
        }
        let rank = match w.kind.as_str() {
            "comfyui" => {
                match object_info(&w) {
                    Ok(info) => {
                        let miss = missing(api, &info);
                        if !miss.is_empty() {
                            notes.push(format!("{} lacks {}", w.name, miss.join(", ")));
                            continue;
                        }
                    }
                    Err(e) => {
                        notes.push(e);
                        continue;
                    }
                }
                0
            }
            "comfyui-api" => 1,
            _ => 2,
        };
        let queue = p["running"].as_u64().unwrap_or(0) as usize + p["pending"].as_u64().unwrap_or(0) as usize + if w.kind == "salad-queue" { 0 } else { inflight(&w.url) };
        let free = p["vramFree"].as_i64().unwrap_or(0);
        if best.as_ref().map_or(true, |(r, q, f, _)| rank < *r || (rank == *r && (queue < *q || (queue == *q && free > *f)))) {
            best = Some((rank, queue, free, w));
        }
    }
    match best {
        Some((_, _, _, w)) => Ok(w),
        None if workers().is_empty() => Err("No GPU service is connected yet, so open-model styles cannot run. Connect one in Settings → GPU services (a ComfyUI machine, a ComfyUI API server, or a SaladCloud job queue).".into()),
        None => Err(format!("No GPU service can run this now: {}.", notes.join("; "))),
    }
}

/// Send a file to a ComfyUI machine's input folder; its name there is what the workflow loads.
fn upload(w: &Worker, file: &Path) -> Result<String, String> {
    if !file.is_file() {
        return Err(format!("{} does not exist.", file.display()));
    }
    let form = format!("image=@{}", file.display());
    let (code, b) = request(w, "POST", &format!("{}/upload/image", w.url), None, &["-F", &form, "-F", "overwrite=true"], 600)?;
    let v = json_of(w, "the upload", (code, b))?;
    let name = v["name"].as_str().ok_or("The machine did not say where it put the file.")?;
    Ok(match v["subfolder"].as_str().filter(|s| !s.is_empty()) {
        Some(sub) => format!("{sub}/{name}"),
        None => name.to_string(),
    })
}

fn safe_name(name: &str) -> String {
    name.rsplit(['/', '\\']).next().unwrap_or(name).chars().map(|c| if c.is_alphanumeric() || ".-_".contains(c) { c } else { '-' }).collect()
}

/// A finished ComfyUI machine job → its files downloaded into `out_dir`.
fn run_native(w: &Worker, api: &Value, out_dir: &Path, stop: &dyn Fn() -> bool, progress: &dyn Fn(&str)) -> Result<Vec<PathBuf>, String> {
    let _busy = Busy::new(&w.url);
    let client = format!("lara-{}", crate::agent::unique());
    let r = post_json(w, "/prompt", &json!({ "prompt": api, "client_id": client }))?;
    let id = match r["prompt_id"].as_str() {
        Some(id) => id.to_string(),
        None => {
            let why = r["error"]["message"].as_str().unwrap_or("");
            let nodes: Vec<String> = r["node_errors"].as_object().into_iter().flatten().flat_map(|(n, e)| e["errors"].as_array().into_iter().flatten().map(move |x| format!("node {n}: {} {}", x["message"].as_str().unwrap_or(""), x["details"].as_str().unwrap_or("")))).collect();
            return Err(format!("{} refused the workflow: {why} {}", w.name, nodes.join("; ")).trim().to_string());
        }
    };
    progress(&format!("Running on {}.", w.name));
    let started = Instant::now();
    let done = loop {
        if stop() {
            let _ = post_json(w, "/interrupt", &json!({}));
            let _ = post_json(w, "/queue", &json!({ "delete": [id] }));
            return Err("Stopped.".into());
        }
        let h = get_json(w, &format!("/history/{id}"), 30).unwrap_or_default();
        if let Some(entry) = h.get(&id) {
            let status = entry["status"]["status_str"].as_str().unwrap_or("");
            if status == "error" {
                let msg = entry["status"]["messages"].as_array().into_iter().flatten().filter(|m| m[0] == "execution_error").map(|m| format!("{} ({})", m[1]["exception_message"].as_str().unwrap_or("").trim(), m[1]["node_type"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("; ");
                return Err(format!("The workflow failed on {}: {msg}", w.name));
            }
            if entry["status"]["completed"] == true || !entry["outputs"].as_object().map_or(true, |o| o.is_empty()) {
                break entry.clone();
            }
        }
        if started.elapsed() > Duration::from_secs(3 * 3600) {
            return Err(format!("The job ran over three hours on {}; it was left there.", w.name));
        }
        std::thread::sleep(Duration::from_millis(1500));
    };
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let mut files = vec![];
    for (_, out) in done["outputs"].as_object().into_iter().flatten() {
        for key in ["images", "gifs", "videos", "audio", "video"] {
            for f in out[key].as_array().into_iter().flatten() {
                let (Some(name), sub, kind) = (f["filename"].as_str(), f["subfolder"].as_str().unwrap_or(""), f["type"].as_str().unwrap_or("output")) else { continue };
                if kind == "temp" && key == "images" && out.as_object().map_or(false, |o| o.len() > 1) {
                    continue; // previews beside real outputs
                }
                let to = out_dir.join(format!("{}-{}", crate::agent::unique() % 100_000, safe_name(name)));
                let url = format!("{}/view?filename={}&subfolder={}&type={}", w.url, enc(name), enc(sub), enc(kind));
                let (code, bytes) = request(w, "GET", &url, None, &[], 900)?;
                if code != 200 || bytes.len() < 100 {
                    continue;
                }
                std::fs::write(&to, bytes).map_err(|e| e.to_string())?;
                files.push(to);
            }
        }
    }
    if files.is_empty() {
        return Err(format!("The workflow ran on {} but saved nothing (add a Save Image or Video Combine node).", w.name));
    }
    progress(&format!("Done on {} in {:.0} s.", w.name, started.elapsed().as_secs_f64()));
    Ok(files)
}

/// The wrapper's answer (`images`: base64 or URLs, `filenames`) → files in `out_dir`.
fn save_outputs(w: &Worker, answer: &Value, out_dir: &Path) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let names: Vec<String> = answer["filenames"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    let mut files = vec![];
    for (i, img) in answer["images"].as_array().into_iter().flatten().filter_map(Value::as_str).enumerate() {
        let name = names.get(i).cloned().unwrap_or_else(|| format!("output-{i}.png"));
        let to = out_dir.join(format!("{}-{}", crate::agent::unique() % 100_000, safe_name(&name)));
        if img.starts_with("http://") || img.starts_with("https://") {
            let (code, bytes) = request(&Worker { token: String::new(), ..w.clone() }, "GET", img, None, &[], 900)?;
            if code != 200 {
                return Err(format!("An output could not be downloaded (HTTP {code})."));
            }
            std::fs::write(&to, bytes).map_err(|e| e.to_string())?;
        } else {
            let b64 = img.split_once("base64,").map_or(img, |(_, b)| b);
            let bytes = crate::genai::decode_base64(b64).map_err(|_| "An output was not readable.".to_string())?;
            std::fs::write(&to, bytes).map_err(|e| e.to_string())?;
        }
        files.push(to);
    }
    if files.is_empty() {
        return Err(format!("The workflow ran on {} but sent nothing back (add a Save Image or Video Combine node).", w.name));
    }
    Ok(files)
}

/// A ComfyUI API server: one request that answers with the outputs.
fn run_wrapper(w: &Worker, api: &Value, out_dir: &Path, progress: &dyn Fn(&str)) -> Result<Vec<PathBuf>, String> {
    let _busy = Busy::new(&w.url);
    progress(&format!("Running on {}.", w.name));
    let started = Instant::now();
    let (code, b) = request(w, "POST", &format!("{}/prompt", w.url), Some(&json!({ "prompt": api })), &[], 3600)?;
    if code == 504 || code == 524 {
        return Err(format!("{} took longer than its gateway allows (about 100 s). Use a job queue for long jobs such as video.", w.name));
    }
    let answer = json_of(w, "the job", (code, b))?;
    let files = save_outputs(w, &answer, out_dir)?;
    progress(&format!("Done on {} in {:.0} s.", w.name, started.elapsed().as_secs_f64()));
    Ok(files)
}

/// A SaladCloud (or compatible) job queue: submit, then wait for the result.
fn run_queue(w: &Worker, api: &Value, out_dir: &Path, stop: &dyn Fn() -> bool, progress: &dyn Fn(&str)) -> Result<Vec<PathBuf>, String> {
    let url = w.jobs_url();
    let _busy = Busy::new(&url);
    let job = json_of(w, "the job", request(w, "POST", &url, Some(&json!({ "input": { "prompt": api }, "metadata": { "from": "lara" } })), &[], 120)?)?;
    let id = job["id"].as_str().ok_or_else(|| format!("{} gave no job id.", w.name))?.to_string();
    progress(&format!("Queued on {} (job {}).", w.name, &id[..8.min(id.len())]));
    let started = Instant::now();
    let mut said_running = false;
    loop {
        if stop() {
            let _ = request(w, "DELETE", &format!("{url}/{id}"), None, &[], 30);
            return Err("Stopped (a job already running on the GPU may still finish).".into());
        }
        std::thread::sleep(Duration::from_secs(3));
        let Ok(j) = request(w, "GET", &format!("{url}/{id}"), None, &[], 60).and_then(|r| json_of(w, "the job", r)) else { continue };
        match j["status"].as_str().unwrap_or("") {
            "running" if !said_running => {
                said_running = true;
                progress(&format!("Running on {}.", w.name));
            }
            "succeeded" => {
                let out = if j["output"].is_string() { serde_json::from_str(j["output"].as_str().unwrap()).unwrap_or_default() } else { j["output"].clone() };
                let files = save_outputs(w, &out, out_dir)?;
                progress(&format!("Done on {} in {:.0} s.", w.name, started.elapsed().as_secs_f64()));
                return Ok(files);
            }
            "failed" => return Err(format!("The job failed on {}: {}", w.name, j["output"].to_string().chars().take(400).collect::<String>())),
            "cancelled" => return Err(format!("The job was cancelled on {}.", w.name)),
            _ => {}
        }
        if started.elapsed() > Duration::from_secs(3 * 3600) {
            return Err(format!("The job waited over three hours on {}.", w.name));
        }
    }
}

/// Run a filled workflow on a service.
pub fn run_on(w: &Worker, api: &Value, out_dir: &Path, stop: &dyn Fn() -> bool, progress: &dyn Fn(&str)) -> Result<Vec<PathBuf>, String> {
    match w.kind.as_str() {
        "comfyui-api" => run_wrapper(w, api, out_dir, progress),
        "salad-queue" => run_queue(w, api, out_dir, stop, progress),
        _ => run_native(w, api, out_dir, stop, progress),
    }
}

/// Model files as the service should be told: ComfyUI API servers download a model given as a URL in the
/// loader node (and keep it), so the style's known download addresses go in; ComfyUI machines keep file names.
fn with_model_urls(api: &Value, models: &[Value]) -> Value {
    let mut out = api.clone();
    for m in models {
        if let (Some(node), Some(field), Some(url)) = (m["node"].as_str(), m["field"].as_str(), m["url"].as_str()) {
            if out.get(node).is_some() {
                out[node]["inputs"][field] = json!(url);
            }
        }
    }
    out
}

/// Fill and run a workflow `count` times, spread over the services. File inputs (image, video, audio paths)
/// are uploaded to a ComfyUI machine, or sent inside the request (base64) to a ComfyUI API server or queue.
/// Returns the files made, and the failures.
pub fn run(api: &Value, values: &Map<String, Value>, models: &[Value], count: usize, out_dir: &Path, stop: &(dyn Fn() -> bool + Sync), progress: &(dyn Fn(&str) + Sync)) -> (Vec<PathBuf>, Vec<String>) {
    let count = count.clamp(1, 32);
    let files = Mutex::new(vec![]);
    let errors = Mutex::new(vec![]);
    std::thread::scope(|scope| {
        for n in 0..count {
            let (files, errors) = (&files, &errors);
            scope.spawn(move || {
                // Starts are staggered a little so each job sees the others' places in the queues.
                std::thread::sleep(Duration::from_millis(300 * n as u64));
                let outcome = (|| -> Result<Vec<PathBuf>, String> {
                    let w = choose(api)?;
                    let mut vals = values.clone();
                    let list = inputs(api);
                    for (k, v) in values {
                        let is_file = list.iter().any(|i| i["key"] == k.as_str() && ["image", "video", "audio"].contains(&i["kind"].as_str().unwrap_or("")));
                        if let (true, Some(p)) = (is_file, v.as_str()) {
                            if Path::new(p).is_file() {
                                let sent = if w.kind == "comfyui" {
                                    upload(&w, Path::new(p))?
                                } else {
                                    let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
                                    if bytes.len() > 90_000_000 {
                                        return Err(format!("{} is too big to send to the GPU service (over 90 MB).", p));
                                    }
                                    crate::ai::base64(&bytes)
                                };
                                vals.insert(k.clone(), json!(sent));
                            }
                        }
                    }
                    let base = if w.kind == "comfyui" { api.clone() } else { with_model_urls(api, models) };
                    let filled = fill(&base, &vals)?;
                    run_on(&w, &filled, out_dir, stop, progress)
                })();
                match outcome {
                    Ok(f) => files.lock().unwrap().extend(f),
                    Err(e) => errors.lock().unwrap().push(e),
                }
            });
        }
    });
    (files.into_inner().unwrap(), errors.into_inner().unwrap())
}

// ---------------------------------------------------------------------------------------------
// Workflows as styles

/// Make a style from a workflow file. The workflow is kept beside it as `workflow.json` (API form); the recipe
/// records what it makes, its family, the node packs and models it needs (with download addresses when known).
pub fn import_workflow(path: &Path, name: &str, category: &str, tags: &[String], about: &str) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|_| format!("{} could not be read.", path.display()))?;
    let wf: Value = serde_json::from_str(&text).map_err(|_| "That file is not a ComfyUI workflow (JSON).".to_string())?;
    let info = if wf.get("nodes").is_some() { workers().into_iter().filter(|w| w.enabled && w.kind == "comfyui").find_map(|w| object_info(&w).ok()) } else { None };
    let api = to_api(&wf, info.as_ref())?;
    let (packs, unknown) = node_packs(&api, catalogue("extension-node-map.json").as_ref());
    let models = model_sources(&api, &wf, catalogue("model-list.json").as_ref());
    let name = if name.trim().is_empty() { path.file_stem().and_then(|s| s.to_str()).unwrap_or("Workflow").replace(['_', '-'], " ") } else { name.trim().to_string() };
    let made = makes(&api);
    let recipe = json!({
        "summary": if about.trim().is_empty() { format!("{} {made} from the open model {}", name, family(&api)) } else { about.trim().to_string() },
        "makes": made, "family": family(&api),
        "inputs": simple_inputs(&api),
        "custom_nodes": packs, "unknown_nodes": unknown, "models": models,
    });
    let mut tags = tags.to_vec();
    tags.push(made.to_string());
    tags.push(family(&api).to_lowercase());
    let v = crate::styles::create(&name, if category.trim().is_empty() { "AI generated" } else { category }, &tags, "comfyui", recipe, None, false)?;
    let slug = v["slug"].as_str().unwrap_or("").to_string();
    std::fs::write(crate::styles::root().join(&slug).join("workflow.json"), serde_json::to_string_pretty(&api).unwrap()).map_err(|e| e.to_string())?;
    crate::styles::update(&slug, &json!({ "inputs": simple_inputs(&api), "makes": made }))?;
    Ok(crate::styles::get(&slug).unwrap_or(v))
}

/// A style's workflow (API form).
pub fn style_workflow(slug: &str) -> Result<Value, String> {
    let f = crate::styles::root().join(slug).join("workflow.json");
    serde_json::from_str(&std::fs::read_to_string(&f).map_err(|_| "That style has no workflow.".to_string())?).map_err(|_| "Its workflow.json could not be read.".to_string())
}

fn shape_of(s: &str, seq: (u32, u32)) -> Option<(u32, u32)> {
    match s.trim() {
        "" | "auto" => Some(seq),
        t => {
            let (a, b) = t.split_once(':')?;
            Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The plugin

pub struct GpuWorkers;

impl Plugin for GpuWorkers {
    fn name(&self) -> &str {
        "gpu"
    }
    fn tools(&self, _v: &View) -> Vec<ToolDef> {
        let str = json!({ "type": "string" });
        vec![
            ToolDef::new("gpu_status", "The GPU services that run open-model styles (ComfyUI machines, ComfyUI API servers, SaladCloud job queues): which are online, their graphics card and queue.", json!({ "type": "object", "properties": {} }), Kind::Read).limit(Duration::from_secs(60)).deferred(),
            ToolDef::new(
                "run_workflow",
                "Make pictures, video or sound with an open-model style (a style of kind comfyui; list_styles), on the GPU services. Give what a person would: `prompt` (what to make; it is rewritten in detail for the style's model unless enhance is false), `image` / `video` / `audio` (a file to start from, when the style takes one), `shape` (\"16:9\", \"9:16\", \"1:1\"; default the sequence's), `seconds` (for video). `count`: several versions at once, spread over the services. Only for exact technical changes: `inputs` by key or \"node.field\". What it makes goes into the library (the first also on the timeline at `at`).",
                json!({ "type": "object", "properties": { "style": str, "workflow": str, "prompt": str, "image": str, "video": str, "audio": str, "shape": str, "seconds": { "type": "number" },
                    "enhance": { "type": "boolean" }, "inputs": { "type": "object" }, "count": { "type": "integer" }, "name": str, "at": { "type": "number" }, "track": { "type": "integer" } } }),
                Kind::Edit,
            )
            .limit(Duration::from_secs(4 * 3600))
            .deferred(),
        ]
    }
    fn call(&self, name: &str, args: &Value, cx: &Cx) -> Option<Out> {
        match name {
            "gpu_status" => {
                let ws = workers();
                if ws.is_empty() {
                    return Some(Out::ok(json!({ "ok": true, "services": [], "note": "No GPU service is connected; open-model styles cannot run until one is added in Settings → GPU services." })));
                }
                let found: Vec<Value> = std::thread::scope(|s| {
                    let hs: Vec<_> = ws.iter().map(|w| s.spawn(move || { let mut p = probe(w); p["enabled"] = json!(w.enabled); p })).collect();
                    hs.into_iter().filter_map(|h| h.join().ok()).collect()
                });
                Some(Out::ok(json!({ "ok": true, "services": found })))
            }
            "run_workflow" => {
                let style = args["style"].as_str().unwrap_or("").trim();
                let (api, label, models) = if !style.is_empty() {
                    let Some(v) = crate::styles::find(style) else { return Some(Out::fail("There is no style by that name (list_styles).")) };
                    let slug = v["slug"].as_str().unwrap_or("").to_string();
                    crate::styles::used(&slug);
                    match style_workflow(&slug) {
                        Ok(a) => (a, v["name"].as_str().unwrap_or("style").to_string(), v["recipe"]["models"].as_array().cloned().unwrap_or_default()),
                        Err(e) => return Some(Out::fail(e)),
                    }
                } else {
                    let p = args["workflow"].as_str().unwrap_or("");
                    let text = match std::fs::read_to_string(p) {
                        Ok(t) => t,
                        Err(_) => return Some(Out::fail("Give `style` (an open-model style) or `workflow` (a workflow .json file).")),
                    };
                    let wf: Value = match serde_json::from_str(&text) {
                        Ok(v) => v,
                        Err(_) => return Some(Out::fail("That file is not JSON.")),
                    };
                    let info = workers().into_iter().filter(|w| w.enabled && w.kind == "comfyui").find_map(|w| object_info(&w).ok());
                    match to_api(&wf, info.as_ref()) {
                        Ok(a) => {
                            let models = model_sources(&a, &wf, catalogue("model-list.json").as_ref());
                            (a, Path::new(p).file_stem().and_then(|s| s.to_str()).unwrap_or("workflow").to_string(), models)
                        }
                        Err(e) => return Some(Out::fail(e)),
                    }
                };
                // What a person says, turned into the workflow's own inputs; the prompt is written for its model.
                let s = |k: &str| args[k].as_str().map(str::trim).filter(|x| !x.is_empty());
                let mut prompt = s("prompt").map(str::to_string);
                let mut negative = None;
                if let Some(p) = prompt.clone() {
                    if args["enhance"].as_bool() != Some(false) {
                        let first = s("image").is_some();
                        if let Ok(e) = crate::genai::enhance(cx.rt.brain.as_ref(), &p, &format!("{} (open model in ComfyUI)", family(&api)), if makes(&api) == "video" { "video" } else { "image" }, first, &cx.rt.cancel) {
                            prompt = Some(e.prompt);
                            negative = e.negative;
                        }
                    }
                }
                let seq = {
                    let state = crate::agent::lock_host(&cx.rt.host).state();
                    let (w, h, _, _) = crate::motion::sequence_from_state(&state);
                    (w, h)
                };
                let files: Vec<(&str, &str)> = ["image", "video", "audio"].into_iter().filter_map(|k| s(k).map(|p| (k, p))).collect();
                let mut values = simple_values(&api, prompt.as_deref(), negative.as_deref(), &files, s("shape").map_or(Some(seq), |x| shape_of(x, seq)), args["seconds"].as_f64());
                for (k, v) in args["inputs"].as_object().cloned().unwrap_or_default() {
                    values.insert(k, v);
                }
                let count = args["count"].as_u64().unwrap_or(1) as usize;
                let dir = match cx.project_dir {
                    Some(d) => d.join("Lara AI"),
                    None => crate::settings::data_dir().join("ai-made"),
                };
                let cancel = cx.rt.cancel.clone();
                let emit = cx.rt.emit.clone();
                (cx.rt.emit)(crate::ai::Event::Notice(format!("Making it with the style \"{label}\" ({count} version{}).", if count == 1 { "" } else { "s" })));
                let (files, errors) = run(&api, &values, &models, count, &dir, &|| cancel.load(std::sync::atomic::Ordering::SeqCst), &|s| emit(crate::ai::Event::Notice(s.to_string())));
                if files.is_empty() {
                    return Some(Out::fail(errors.join(" ")));
                }
                let mut added = vec![];
                for (i, f) in files.iter().enumerate() {
                    let at = if i == 0 { args["at"].as_f64() } else { None };
                    let lbl = args["name"].as_str().filter(|n| !n.trim().is_empty()).unwrap_or(&label).to_string();
                    match crate::motion::add_and_place(&cx.rt.host, f, &lbl, at, args["track"].as_u64(), None) {
                        Ok(v) => added.push(v),
                        Err(e) => added.push(json!({ "file": f.display().to_string(), "error": e })),
                    }
                }
                Some(Out::ok(json!({ "ok": true, "files": files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>(), "added": added, "failed": errors, "prompt_used": prompt })))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    fn api() -> Value {
        json!({
            "3": { "class_type": "KSampler", "inputs": { "seed": 5, "steps": 20, "cfg": 7.0, "model": ["4", 0], "positive": ["6", 0], "negative": ["7", 0], "latent_image": ["5", 0] } },
            "4": { "class_type": "CheckpointLoaderSimple", "inputs": { "ckpt_name": "sdxl.safetensors" } },
            "5": { "class_type": "EmptyLatentImage", "inputs": { "width": 1024, "height": 1024, "batch_size": 1 } },
            "6": { "class_type": "CLIPTextEncode", "inputs": { "text": "a cat", "clip": ["4", 1] } },
            "7": { "class_type": "CLIPTextEncode", "inputs": { "text": "blurry", "clip": ["4", 1] } },
            "8": { "class_type": "VAEDecode", "inputs": { "samples": ["3", 0], "vae": ["4", 2] } },
            "9": { "class_type": "SaveImage", "inputs": { "images": ["8", 0], "filename_prefix": "lara" } },
            "10": { "class_type": "LoadImage", "inputs": { "image": "start.png" } }
        })
    }

    fn info() -> Value {
        json!({
            "KSampler": { "input": { "required": { "model": ["MODEL"], "seed": ["INT", { "control_after_generate": true }], "steps": ["INT"], "cfg": ["FLOAT"], "positive": ["CONDITIONING"], "negative": ["CONDITIONING"], "latent_image": ["LATENT"] } }, "input_order": { "required": ["model", "seed", "steps", "cfg", "positive", "negative", "latent_image"] } },
            "CheckpointLoaderSimple": { "input": { "required": { "ckpt_name": [["sdxl.safetensors", "flux.safetensors"]] } } },
            "EmptyLatentImage": { "input": { "required": { "width": ["INT"], "height": ["INT"], "batch_size": ["INT"] } } },
            "CLIPTextEncode": { "input": { "required": { "text": ["STRING", { "multiline": true }], "clip": ["CLIP"] } } },
            "VAEDecode": { "input": { "required": { "samples": ["LATENT"], "vae": ["VAE"] } } },
            "SaveImage": { "input": { "required": { "images": ["IMAGE"], "filename_prefix": ["STRING"] } } },
            "LoadImage": { "input": { "required": { "image": [["start.png"]] } } }
        })
    }

    #[test]
    fn inputs_and_needs_are_found_in_a_workflow() {
        let ins = inputs(&api());
        let key = |k: &str| ins.iter().find(|i| i["key"] == k).cloned().unwrap_or_else(|| panic!("no {k}: {ins:?}"));
        assert_eq!(key("prompt")["node"], "6");
        assert_eq!(key("negative")["node"], "7", "the text feeding the sampler's negative input");
        assert_eq!(key("seed")["field"], "seed");
        assert_eq!(key("width")["default"], 1024);
        assert_eq!(key("image")["node"], "10");
        let n = needs(&api());
        assert!(n.nodes.contains(&"KSampler".to_string()));
        assert_eq!(n.models, vec![("4".to_string(), "ckpt_name".to_string(), "sdxl.safetensors".to_string())]);
        assert!(missing(&api(), &info()).is_empty());
        let mut poor = info();
        poor["CheckpointLoaderSimple"]["input"]["required"]["ckpt_name"] = json!([["other.safetensors"]]);
        poor.as_object_mut().unwrap().remove("SaveImage");
        let m = missing(&api(), &poor);
        assert!(m.contains(&"the node SaveImage".to_string()) && m.contains(&"the model sdxl.safetensors".to_string()), "{m:?}");
        let mut v = Map::new();
        v.insert("prompt".into(), json!("a dog"));
        v.insert("width".into(), json!(768));
        v.insert("3.cfg".into(), json!(4.5));
        let f = fill(&api(), &v).unwrap();
        assert_eq!(f["6"]["inputs"]["text"], "a dog");
        assert_eq!(f["5"]["inputs"]["width"], 768);
        assert_eq!(f["3"]["inputs"]["cfg"], 4.5);
        assert_ne!(f["3"]["inputs"]["seed"], 5, "a new seed each run");
        assert!(fill(&api(), &[("nope".to_string(), json!(1))].into_iter().collect()).is_err());
        assert_eq!(clean_url("192.168.1.5:8188/"), Some("http://192.168.1.5:8188".into()));
        assert_eq!(clean_url("https://x.example"), Some("https://x.example".into()));
        assert_eq!(clean_url("not an address"), None);
    }

    #[test]
    fn a_saved_workflow_converts_to_the_api_form() {
        let ui = json!({
            "nodes": [
                { "id": 4, "type": "CheckpointLoaderSimple", "mode": 0, "inputs": [], "widgets_values": ["sdxl.safetensors"] },
                { "id": 6, "type": "CLIPTextEncode", "mode": 0, "title": "Positive", "inputs": [{ "name": "clip", "link": 1 }], "widgets_values": ["a cat"] },
                { "id": 7, "type": "CLIPTextEncode", "mode": 0, "inputs": [{ "name": "clip", "link": 2 }], "widgets_values": ["blurry"] },
                { "id": 5, "type": "EmptyLatentImage", "mode": 0, "inputs": [], "widgets_values": [512, 768, 1] },
                { "id": 3, "type": "KSampler", "mode": 0, "inputs": [{ "name": "model", "link": 3 }, { "name": "positive", "link": 4 }, { "name": "negative", "link": 5 }, { "name": "latent_image", "link": 6 }], "widgets_values": [42, "randomize", 25, 6.5] },
                { "id": 11, "type": "Reroute", "mode": 0, "inputs": [{ "name": "", "link": 7 }] },
                { "id": 12, "type": "Note", "mode": 0, "widgets_values": ["hello"] },
                { "id": 13, "type": "SaveImage", "mode": 4, "inputs": [], "widgets_values": ["x"] }
            ],
            "links": [[1, 4, 1, 6, 0, "CLIP"], [2, 4, 1, 7, 0, "CLIP"], [3, 11, 0, 3, 0, "MODEL"], [7, 4, 0, 11, 0, "MODEL"], [4, 6, 0, 3, 1, "CONDITIONING"], [5, 7, 0, 3, 2, "CONDITIONING"], [6, 5, 0, 3, 3, "LATENT"]]
        });
        assert!(to_api(&ui, None).unwrap_err().contains("Export (API)"));
        let a = to_api(&ui, Some(&info())).unwrap();
        assert_eq!(a["3"]["inputs"]["seed"], 42);
        assert_eq!(a["3"]["inputs"]["steps"], 25, "the randomize choice after the seed is skipped");
        assert_eq!(a["3"]["inputs"]["cfg"], 6.5);
        assert_eq!(a["3"]["inputs"]["model"], json!(["4", 0]), "through the reroute");
        assert_eq!(a["3"]["inputs"]["negative"], json!(["7", 0]));
        assert_eq!(a["5"]["inputs"]["height"], 768);
        assert_eq!(a["6"]["_meta"]["title"], "Positive");
        assert!(a.get("11").is_none() && a.get("12").is_none() && a.get("13").is_none(), "reroutes, notes and bypassed nodes are left out");
        assert_eq!(to_api(&api(), None).unwrap(), api(), "the API export is used as it is");
    }

    /// A pretend ComfyUI on this computer: it answers the calls Lara makes, makes a "picture" and serves it.
    fn fake_comfyui() -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            let mut prompts = 0;
            for s in l.incoming().flatten() {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                if r.read_line(&mut line).is_err() {
                    continue;
                }
                let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).is_err() || h.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = h.to_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; len];
                let _ = r.read_exact(&mut body);
                let (ctype, out): (&str, Vec<u8>) = if path.starts_with("/ready") {
                    ("application/json", b"{}".to_vec())
                } else if path.starts_with("/api/prompt") {
                    // A ComfyUI API server (SaladCloud's wrapper): answers with the outputs as base64.
                    let sent: Value = serde_json::from_slice(&body).unwrap_or_default();
                    let ok = sent["prompt"]["6"]["inputs"]["text"] == "a red fox" && sent["prompt"]["4"]["inputs"]["ckpt_name"] == "https://models.example/sdxl.safetensors" && sent["prompt"]["10"]["inputs"]["image"] == crate::ai::base64(&[1u8; 200]).as_str();
                    if ok { ("application/json", json!({ "id": "x", "images": [crate::ai::base64(&[7u8; 3000])], "filenames": ["x_ComfyUI_0.png"] }).to_string().into_bytes()) } else { ("application/json", json!({ "error": "bad" }).to_string().into_bytes()) }
                } else if path.contains("/queues/q1/jobs/") {
                    ("application/json", json!({ "id": "job1", "status": "succeeded", "output": { "images": [crate::ai::base64(&[9u8; 5000])], "filenames": ["clip_00001.mp4"] } }).to_string().into_bytes())
                } else if path.contains("/queues/q1/jobs") {
                    let sent: Value = serde_json::from_slice(&body).unwrap_or_default();
                    if sent["input"]["prompt"]["6"].is_object() { ("application/json", json!({ "id": "job1", "status": "pending" }).to_string().into_bytes()) } else { ("application/json", json!({ "error": "no input" }).to_string().into_bytes()) }
                } else if path.contains("/queues/q1") {
                    ("application/json", json!({ "name": "q1" }).to_string().into_bytes())
                } else if path.starts_with("/system_stats") {
                    ("application/json", json!({ "system": { "comfyui_version": "0.3.60" }, "devices": [{ "name": "cuda:0 NVIDIA Test : cudaMallocAsync", "vram_total": 8_000_000_000u64, "vram_free": 6_000_000_000u64 }] }).to_string().into_bytes())
                } else if path.starts_with("/queue") {
                    ("application/json", json!({ "queue_running": [], "queue_pending": [] }).to_string().into_bytes())
                } else if path.starts_with("/object_info") {
                    ("application/json", info().to_string().into_bytes())
                } else if path.starts_with("/upload/image") {
                    ("application/json", json!({ "name": "uploaded.png", "subfolder": "", "type": "input" }).to_string().into_bytes())
                } else if path.starts_with("/prompt") {
                    prompts += 1;
                    let sent: Value = serde_json::from_slice(&body).unwrap_or_default();
                    let ok = sent["prompt"]["6"]["inputs"]["text"] == "a red fox" && sent["prompt"]["10"]["inputs"]["image"] == "uploaded.png";
                    if ok { ("application/json", json!({ "prompt_id": format!("p{prompts}") }).to_string().into_bytes()) } else { ("application/json", json!({ "error": { "message": "bad inputs" }, "node_errors": {} }).to_string().into_bytes()) }
                } else if path.starts_with("/history/") {
                    let id = path.trim_start_matches("/history/").to_string();
                    ("application/json", json!({ id: { "status": { "status_str": "success", "completed": true }, "outputs": { "9": { "images": [{ "filename": "lara_00001_.png", "subfolder": "", "type": "output" }] } } } }).to_string().into_bytes())
                } else if path.starts_with("/view") {
                    ("image/png", vec![137u8; 4000])
                } else {
                    ("text/plain", b"not found".to_vec())
                };
                let mut s = s;
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", out.len());
                let _ = s.write_all(&out);
            }
        });
        addr
    }

    #[test]
    fn a_workflow_runs_on_a_machine_and_its_output_comes_back() {
        let url = fake_comfyui();
        let mut w = Worker::native("test box", &url);
        w.token = "secret".into();
        let p = probe(&w);
        assert_eq!(p["online"], true, "{p}");
        assert_eq!(p["gpu"], "cuda:0 NVIDIA Test");
        assert!(missing(&api(), &object_info(&w).unwrap()).is_empty());
        let dir = std::env::temp_dir().join(format!("lara-comfy-test-{}", crate::agent::unique()));
        let pic = dir.join("in.png");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&pic, [1u8; 200]).unwrap();
        let uploaded = upload(&w, &pic).unwrap();
        let mut v = Map::new();
        v.insert("prompt".into(), json!("a red fox"));
        v.insert("image".into(), json!(uploaded));
        let filled = fill(&api(), &v).unwrap();
        let files = run_on(&w, &filled, &dir, &|| false, &|_| {}).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(std::fs::metadata(&files[0]).unwrap().len(), 4000);
        assert!(files[0].to_string_lossy().ends_with("lara_00001_.png"));
        let bad = fill(&api(), &[("prompt".to_string(), json!("something else"))].into_iter().collect()).unwrap();
        assert!(run_on(&w, &bad, &dir, &|| false, &|_| {}).unwrap_err().contains("refused"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_wrapper_server_and_a_job_queue_run_workflows_too() {
        let url = fake_comfyui();
        let dir = std::env::temp_dir().join(format!("lara-comfy-wrap-{}", crate::agent::unique()));
        // A ComfyUI API server (the fake one answers under /api).
        let w = Worker { name: "salad box".into(), kind: "comfyui-api".into(), url: format!("{url}/api"), token: "k".into(), enabled: true, org: String::new(), project: String::new(), queue: String::new() };
        assert_eq!(w.auth(), Some("Authorization: Bearer k".into()));
        assert_eq!(Worker { url: "https://words-123.salad.cloud".into(), ..w.clone() }.auth(), Some("Salad-Api-Key: k".into()));
        let models = vec![json!({ "node": "4", "field": "ckpt_name", "file": "sdxl.safetensors", "url": "https://models.example/sdxl.safetensors", "dir": "checkpoints" })];
        let mut v = Map::new();
        v.insert("prompt".into(), json!("a red fox"));
        v.insert("image".into(), json!(crate::ai::base64(&[1u8; 200])));
        let filled = fill(&with_model_urls(&api(), &models), &v).unwrap();
        let files = run_on(&w, &filled, &dir, &|| false, &|_| {}).unwrap();
        assert_eq!(std::fs::read(&files[0]).unwrap(), vec![7u8; 3000]);
        assert!(files[0].to_string_lossy().ends_with("x_ComfyUI_0.png"));
        // A job queue: submitted, then collected.
        let q = Worker { name: "queue".into(), kind: "salad-queue".into(), url: url.clone(), token: "k".into(), enabled: true, org: "acme".into(), project: "p".into(), queue: "q1".into() };
        assert_eq!(q.jobs_url(), format!("{url}/organizations/acme/projects/p/queues/q1/jobs"));
        assert_eq!(q.auth(), Some("Salad-Api-Key: k".into()));
        assert_eq!(probe(&q)["online"], true);
        let files = run_on(&q, &api(), &dir, &|| false, &|_| {}).unwrap();
        assert_eq!(std::fs::metadata(&files[0]).unwrap().len(), 5000);
        assert!(files[0].to_string_lossy().ends_with(".mp4"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_saved_workflow_converts_without_any_gpu_and_settings_kept_by_name_too() {
        let ui = json!({
            "nodes": [
                { "id": 1, "type": "CheckpointLoaderSimple", "mode": 0, "inputs": [{ "name": "ckpt_name", "widget": { "name": "ckpt_name" }, "link": null }], "widgets_values": ["wan2.1_t2v_1.3B.safetensors"],
                  "properties": { "models": [{ "name": "wan2.1_t2v_1.3B.safetensors", "url": "https://hf.example/wan.safetensors", "directory": "diffusion_models" }] } },
                { "id": 2, "type": "KSampler", "mode": 0, "inputs": [{ "name": "model", "link": 1 }, { "name": "seed", "widget": { "name": "seed" }, "link": null }, { "name": "steps", "widget": { "name": "steps" }, "link": null }], "widgets_values": [7, "randomize", 30] },
                { "id": 3, "type": "EmptyHunyuanLatentVideo", "mode": 0, "inputs": [{ "name": "width", "widget": { "name": "width" } }, { "name": "height", "widget": { "name": "height" } }, { "name": "length", "widget": { "name": "length" } }], "widgets_values": [832, 480, 33] },
                { "id": 4, "type": "VHS_VideoCombine", "mode": 0, "inputs": [{ "name": "images", "link": 2 }], "widgets_values": { "frame_rate": 16, "format": "video/h264-mp4", "videopreview": { "hidden": false } } },
                { "id": 5, "type": "CLIPTextEncode", "mode": 0, "inputs": [{ "name": "text", "widget": { "name": "text" } }], "widgets_values": ["a fox"] }
            ],
            "links": [[1, 1, 0, 2, 0, "MODEL"], [2, 2, 0, 4, 0, "IMAGE"]]
        });
        let a = to_api(&ui, None).unwrap();
        assert_eq!(a["2"]["inputs"]["seed"], 7);
        assert_eq!(a["2"]["inputs"]["steps"], 30);
        assert_eq!(a["2"]["inputs"]["model"], json!(["1", 0]));
        assert_eq!(a["4"]["inputs"]["frame_rate"], 16);
        assert!(a["4"]["inputs"].get("videopreview").is_none());
        assert_eq!(family(&a), "Wan");
        assert_eq!(makes(&a), "video");
        let asks: Vec<String> = simple_inputs(&a).iter().map(|i| i["key"].as_str().unwrap().to_string()).collect();
        assert_eq!(asks, vec!["prompt", "shape", "seconds"]);
        // 9:16 keeps the pixel count; 5 seconds at Wan's 16 fps is 81 frames (4n+1).
        let v = simple_values(&a, Some("a dog"), None, &[], Some((9, 16)), Some(5.0));
        assert_eq!(v["prompt"], "a dog");
        assert_eq!(v["length"], 81);
        let (w, h) = (v["width"].as_u64().unwrap(), v["height"].as_u64().unwrap());
        assert!(w < h && w % 16 == 0 && h % 16 == 0 && ((w * h) as f64 / (832.0 * 480.0) - 1.0).abs() < 0.08, "{w}x{h}");
        let m = model_sources(&a, &ui, None);
        assert_eq!(m[0]["url"], "https://hf.example/wan.safetensors");
        assert_eq!(m[0]["dir"], "diffusion_models");
        let map = json!({ "https://github.com/Kosinkadink/ComfyUI-VideoHelperSuite": [["VHS_VideoCombine", "VHS_LoadVideo"], {}], "https://github.com/x/prefix-pack": [[], { "nodename_pattern": "^Fancy.*" }] });
        let (packs, unknown) = node_packs(&a, Some(&map));
        assert_eq!(packs, vec!["https://github.com/Kosinkadink/ComfyUI-VideoHelperSuite".to_string()]);
        assert!(unknown.contains(&"KSampler".to_string()), "built-in nodes are in no pack");
        assert!(simple_match("^Fancy.*", "FancyNode") && !simple_match("^Fancy.*", "Plain"));
        assert_eq!(model_dir("UnetLoaderGGUF", "unet_name"), "unet");
        assert_eq!(model_dir("DualCLIPLoader", "clip_name2"), "text_encoders");
    }
}
