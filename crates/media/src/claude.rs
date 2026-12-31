//! Lara's chat on Claude, through the Claude Agent SDK (agent loop, file
//! and shell tools, context management, skills loaded on demand, sub-agents), with Lara's editor as an MCP server
//! (`mcpserve`). The SDK runs in a small Node program (`lara/agent/lara-agent.mjs`), one process per turn; this
//! module starts it, shows what it does in the chat, asks the person when it needs permission, and keeps the chat
//! in Lara's own log so the chat list and transcripts work as before.
//!
//! Any Claude key works: an Anthropic key (sk-ant-…) goes to Anthropic, anything else (an OpenRouter key) goes to
//! OpenRouter's Anthropic-compatible endpoint.

use crate::agent::{lock, Agent, Harness, Rt};
use crate::ai::{Config, Event};
use crate::settings::data_dir;
use crate::workspace::{Approval, Question};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

pub const EFFORTS: &[&str] = &["low", "medium", "high", "xhigh", "max"];

/// The agent harness a model runs on. Each company's model gets its own company's agent SDK, with the same tools,
/// skills and rules: Claude on the Claude Agent SDK, GPT on the OpenAI Agents SDK, Gemini on Google's Agent
/// Development Kit (with a Google key; through OpenRouter, Gemini runs on the OpenAI Agents SDK's
/// OpenAI-compatible loop).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Runner {
    Claude,
    OpenAi,
    Gemini,
    /// Another company's agent app (Antigravity, Codex) run inside Lara's chat over the Agent Client Protocol.
    Acp,
}

impl Runner {
    pub fn id(self) -> &'static str {
        match self {
            Runner::Claude => "claude",
            Runner::OpenAi => "openai",
            Runner::Gemini => "gemini",
            Runner::Acp => "acp",
        }
    }
    fn script(self) -> &'static str {
        match self {
            Runner::Claude => "lara-agent.mjs",
            Runner::OpenAi => "lara-agent-openai.mjs",
            Runner::Gemini => "lara-agent-gemini.mjs",
            Runner::Acp => "lara-agent-acp.mjs",
        }
    }
}

/// The models the settings offer: (family, label, maker, id at the maker, id on OpenRouter).
const MODELS: &[(&str, &str, &str, &str, &str)] = &[
    ("opus", "Claude Opus 5.5 (best quality)", "anthropic", "claude-opus-5-5", "anthropic/claude-opus-5.5"),
    ("sonnet", "Claude Sonnet 5.5 (balanced)", "anthropic", "claude-sonnet-5-5", "anthropic/claude-sonnet-5.5"),
    ("haiku", "Claude Haiku 5.5 (fastest, lowest cost)", "anthropic", "claude-haiku-5-5", "anthropic/claude-haiku-5.5"),
    ("gpt", "GPT-6.3 Astra (OpenAI's best)", "openai", "gpt-6.3-astra", "openai/gpt-6.3-astra"),
    ("gpt-fast", "GPT-6.2 Sol (OpenAI, lower cost)", "openai", "gpt-6.2-sol", "openai/gpt-6.2-sol"),
    ("gemini", "Gemini 4 Carbon (Google's best)", "google", "gemini-4-carbon", "google/gemini-4-carbon"),
    ("gemini-fast", "Gemini 4 Hydrogen (Google, fast, lower cost)", "google", "gemini-4-hydrogen", "google/gemini-4-hydrogen"),
];

/// The chat's service: the person's own AI plan when one is chosen (`acp:codex`, `acp:gemini`; see `agentapps`), else
/// the model on an API key.
pub fn chat_service(cfg: &Config) -> Result<Service, String> {
    let chosen = cfg.claude_model.trim();
    if let Some(app) = chosen.strip_prefix("acp:") {
        let name = crate::agentapps::name(app);
        if !crate::agentapps::connected(app) {
            return Err(format!("{name} is not connected."));
        }
        return Ok(Service { name, base_url: String::new(), key: String::new(), model: chosen.to_string(), small: String::new(), runner: Runner::Acp, api: "acp" });
    }
    service(cfg)
}

/// Which service a pasted key belongs to.
pub fn service_of_key(k: &str) -> &'static str {
    let k = k.trim();
    if k.starts_with("sk-ant-") {
        "anthropic"
    } else if k.starts_with("sk-or-") {
        "openrouter"
    } else if k.starts_with("AIza") {
        "google"
    } else if k.starts_with("sk-") {
        "openai"
    } else {
        "openrouter"
    }
}

/// Where the chat's requests go, with what key, which model, and on which agent harness.
#[derive(Clone, Debug)]
pub struct Service {
    pub name: &'static str,
    pub base_url: String,
    pub key: String,
    pub model: String,
    pub small: String,
    pub runner: Runner,
    /// How the harness talks to the service: "messages" (Anthropic's), "responses" (OpenAI's), "chat" (OpenAI
    /// compatible Chat Completions, as OpenRouter serves every model), "gemini" (Google's own).
    pub api: &'static str,
}

/// Who makes a model: a family name from the list, or an id (with or without OpenRouter's maker/ prefix).
fn maker_of(family_or_id: &str) -> &'static str {
    if let Some(m) = MODELS.iter().find(|m| m.0 == family_or_id) {
        return m.2;
    }
    let id = family_or_id.to_lowercase();
    let bare = id.rsplit('/').next().unwrap_or(&id);
    if id.starts_with("anthropic/") || bare.starts_with("claude") {
        "anthropic"
    } else if id.starts_with("google/") || bare.starts_with("gemini") || bare.starts_with("gemma") {
        "google"
    } else if id.starts_with("openai/") || bare.starts_with("gpt") || bare.starts_with("o1") || bare.starts_with("o3") || bare.starts_with("o4") {
        "openai"
    } else {
        "other"
    }
}

fn model_id(family_or_id: &str, direct: bool) -> String {
    match MODELS.iter().find(|m| m.0 == family_or_id) {
        Some(m) => (if direct { m.3 } else { m.4 }).to_string(),
        // An OpenRouter id used with the maker's own key loses its maker/ prefix.
        None if direct => family_or_id.split_once('/').map(|(_, b)| b).unwrap_or(family_or_id).to_string(),
        None => family_or_id.to_string(),
    }
}

/// The service for the chosen model: the maker's own key first, then the OpenRouter key (which reaches every
/// maker's models).
pub fn service(cfg: &Config) -> Result<Service, String> {
    let get = |id: &str| cfg.keys.get(id).map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
    let chosen = cfg.claude_model.trim();
    // With an agent app chosen for the chat, Lara's own small jobs use whichever key is saved.
    let chosen = if chosen.starts_with("acp:") {
        if get("anthropic").is_some() { "opus" } else if get("openai").is_some() { "gpt" } else if get("google").is_some() { "gemini" } else { "opus" }
    } else if chosen.is_empty() {
        "opus"
    } else {
        chosen
    };
    let or = get("openrouter");
    let via_openrouter = |runner, api, small: &str| Service { name: "OpenRouter", base_url: "https://openrouter.ai/api/v1".into(), key: or.clone().unwrap_or_default(), model: model_id(chosen, false), small: model_id(small, false), runner, api };
    match maker_of(chosen) {
        "anthropic" => {
            if let Some(key) = get("anthropic") {
                return Ok(Service { name: "Anthropic", base_url: "https://api.anthropic.com".into(), key, model: model_id(chosen, true), small: model_id("haiku", true), runner: Runner::Claude, api: "messages" });
            }
            if or.is_some() {
                return Ok(Service { base_url: "https://openrouter.ai/api".into(), api: "messages", ..via_openrouter(Runner::Claude, "messages", "haiku") });
            }
            Err("No API key for Claude.".into())
        }
        "openai" => {
            if let Some(key) = get("openai") {
                return Ok(Service { name: "OpenAI", base_url: "https://api.openai.com/v1".into(), key, model: model_id(chosen, true), small: model_id("gpt-fast", true), runner: Runner::OpenAi, api: "responses" });
            }
            if or.is_some() {
                return Ok(via_openrouter(Runner::OpenAi, "chat", "gpt-fast"));
            }
            Err("No API key for GPT.".into())
        }
        "google" => {
            if let Some(key) = get("google") {
                return Ok(Service { name: "Google", base_url: "https://generativelanguage.googleapis.com/v1beta/openai".into(), key, model: model_id(chosen, true), small: model_id("gemini-fast", true), runner: Runner::Gemini, api: "gemini" });
            }
            if or.is_some() {
                return Ok(via_openrouter(Runner::OpenAi, "chat", "gemini-fast"));
            }
            Err("No API key for Gemini.".into())
        }
        _ => {
            if or.is_some() {
                return Ok(via_openrouter(Runner::OpenAi, "chat", "gpt-fast"));
            }
            Err("No API key for this model.".into())
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The model for the small AI jobs inside Lara's own tools

/// The model behind the AI jobs inside Lara's tools (judging footage, describing a frame, sharpening a prompt for
/// an AI video, reviewing a cut): the chat's own service and maker, one request each. Claude through the
/// Messages API; GPT and Gemini through the OpenAI-compatible Chat Completions API (OpenAI's own, Google's
/// compatible endpoint, or OpenRouter).
pub struct ClaudeBrain(Result<Service, String>);

/// The brain every tool gets (`Rt::brain`). Without a key its calls fail with the same plain message as the chat.
pub fn brain(cfg: &Config) -> Arc<dyn crate::ai::Brain + Send + Sync> {
    Arc::new(ClaudeBrain(service(cfg)))
}

/// A data: URL (or a web address) as a Messages API image block.
fn image_block(url: &str) -> Option<Value> {
    if let Some(rest) = url.strip_prefix("data:") {
        let (media, data) = rest.split_once(";base64,")?;
        return Some(json!({ "type": "image", "source": { "type": "base64", "media_type": media, "data": data } }));
    }
    url.starts_with("http").then(|| json!({ "type": "image", "source": { "type": "url", "url": url } }))
}

/// The tools' OpenAI-style messages (text, or text and image_url parts) as Messages API messages. System messages
/// join the system text.
fn to_messages(req: &crate::ai::Request) -> (String, Vec<Value>) {
    let mut system = req.system.clone();
    let mut out = vec![];
    for m in &req.messages {
        let role = m["role"].as_str().unwrap_or("user");
        let content = match &m["content"] {
            Value::String(s) => json!(s),
            Value::Array(parts) => json!(parts
                .iter()
                .filter_map(|p| match p["type"].as_str() {
                    Some("text") => Some(json!({ "type": "text", "text": p["text"] })),
                    Some("image_url") => image_block(p["image_url"]["url"].as_str().unwrap_or("")),
                    Some("image") => Some(p.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()),
            other => json!(other.to_string()),
        };
        if role == "system" {
            system.push_str("\n\n");
            system.push_str(content.as_str().unwrap_or(""));
        } else {
            out.push(json!({ "role": if role == "assistant" { "assistant" } else { "user" }, "content": content }));
        }
    }
    (system, out)
}

/// One JSON POST through curl. The headers (with the key) go in on standard input, never on the command line.
/// Returns the HTTP status and the answer.
fn post(url: &str, headers: &[String], body: &Value, cancel: &std::sync::atomic::AtomicBool) -> Result<(u16, Value, String), String> {
    let dir = crate::settings::cache_dir();
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join(format!("ai-request-{}-{}.json", std::process::id(), crate::agent::unique()));
    std::fs::write(&file, body.to_string()).map_err(|e| format!("Lara could not prepare the request ({e})."))?;
    let result = (|| {
        let mut cmd = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        cmd.args(["-sS", "--max-time", "600", "--connect-timeout", "45", "-K", "-", "--data-binary"])
            .arg(format!("@{}", file.to_string_lossy()))
            .args(["-w", "\n@@HTTP:%{http_code}"])
            .arg(url)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| format!("Lara could not start curl to reach the AI service ({e})."))?;
        {
            let mut stdin = child.stdin.take().ok_or("curl did not start properly.")?;
            let mut text = String::new();
            for h in headers.iter().map(|h| h.as_str()).chain(["Content-Type: application/json", "User-Agent: lara"]) {
                text.push_str(&format!("header = \"{}\"\n", h.replace(['"', '\\', '\r', '\n'], "")));
            }
            stdin.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        }
        let mut stdout = child.stdout.take().ok_or("curl did not start properly.")?;
        let reader = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = std::io::Read::read_to_string(&mut stdout, &mut s);
            s
        });
        loop {
            if cancel.load(Ordering::SeqCst) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Stopped.".to_string());
            }
            if child.try_wait().map_err(|e| e.to_string())?.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let text = reader.join().unwrap_or_default();
        let (answer, code) = text.rsplit_once("\n@@HTTP:").unwrap_or((&text, "0"));
        let status: u16 = code.trim().parse().unwrap_or(0);
        let v: Value = serde_json::from_str(answer.trim()).unwrap_or(Value::Null);
        Ok((status, v, answer.trim().chars().take(300).collect()))
    })();
    let _ = std::fs::remove_file(&file);
    result
}

fn refused(status: u16, v: &Value, raw: &str) -> String {
    let e = if v.is_array() { &v[0]["error"] } else { &v["error"] };
    let why = e["message"].as_str().map(str::to_string).unwrap_or_else(|| raw.to_string());
    if status == 0 {
        format!("Lara could not reach the AI service ({why}).")
    } else {
        format!("The AI service refused the request ({status}): {why}")
    }
}

fn note_tool_use(s: &Service, model: &str, usage: &Value) {
    let line = json!({ "at": crate::agent::now_ms() / 1000, "paid": true, "claude": true, "tool": true, "model": model, "service": s.name, "usage": usage });
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(data_dir().join("usage.jsonl")) {
        let _ = writeln!(f, "{line}");
    }
}

/// One Messages API request. Returns the answer's text and why it stopped.
fn ask_claude(s: &Service, model: &str, system: &str, messages: Vec<Value>, max_tokens: u32, cancel: &std::sync::atomic::AtomicBool) -> Result<(String, String), String> {
    let mut body = json!({ "model": model, "max_tokens": max_tokens, "messages": messages });
    if !system.trim().is_empty() {
        // The instructions are the stable start of these requests: marked for the prompt cache.
        body["system"] = json!([{ "type": "text", "text": system, "cache_control": { "type": "ephemeral" } }]);
    }
    let auth = if s.name == "Anthropic" { format!("x-api-key: {}", s.key) } else { format!("Authorization: Bearer {}", s.key) };
    let (status, v, raw) = post(&format!("{}/v1/messages", s.base_url), &[auth, "anthropic-version: 2026-10-21".into()], &body, cancel)?;
    if status != 200 {
        return Err(refused(status, &v, &raw));
    }
    if v["stop_reason"] == "refusal" {
        return Err("The AI declined this request.".into());
    }
    let words: Vec<&str> = v["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect();
    note_tool_use(s, model, &v["usage"]);
    Ok((words.join("\n").trim().to_string(), v["stop_reason"].as_str().unwrap_or("").to_string()))
}

/// One Chat Completions request (OpenAI, Google's compatible endpoint, OpenRouter). The tools' messages are
/// already in this form.
fn ask_compat(s: &Service, model: &str, system: &str, messages: &[Value], max_tokens: u32, cancel: &std::sync::atomic::AtomicBool) -> Result<(String, String), String> {
    let mut all = vec![];
    if !system.trim().is_empty() {
        all.push(json!({ "role": "system", "content": system }));
    }
    all.extend(messages.iter().cloned());
    // Google's compatible endpoint takes max_tokens; OpenAI's newer models take only max_completion_tokens.
    let limit = if s.name == "Google" { "max_tokens" } else { "max_completion_tokens" };
    let body = json!({ "model": model, limit: max_tokens, "messages": all });
    let (status, v, raw) = post(&format!("{}/chat/completions", s.base_url), &[format!("Authorization: Bearer {}", s.key)], &body, cancel)?;
    if status != 200 {
        return Err(refused(status, &v, &raw));
    }
    let choice = &v["choices"][0];
    note_tool_use(s, model, &v["usage"]);
    Ok((choice["message"]["content"].as_str().unwrap_or("").trim().to_string(), choice["finish_reason"].as_str().unwrap_or("").to_string()))
}

fn ask_model(s: &Service, model: &str, req: &crate::ai::Request, max_tokens: u32, cancel: &std::sync::atomic::AtomicBool) -> Result<(String, String), String> {
    if s.api == "messages" {
        let (system, messages) = to_messages(req);
        ask_claude(s, model, &system, messages, max_tokens, cancel)
    } else {
        ask_compat(s, model, &req.system, &req.messages, max_tokens, cancel)
    }
}

/// "Save and test": one tiny request with the saved key and model.
pub fn check(cfg: &Config) -> Result<String, String> {
    if let Ok(s) = chat_service(cfg) {
        if s.runner == Runner::Acp {
            return Ok(format!("{} runs with your own sign-in.", s.name));
        }
    }
    let s = service(cfg)?;
    let req = crate::ai::Request { system: String::new(), messages: vec![json!({ "role": "user", "content": "Reply with the single word OK." })], tools: vec![] };
    let (text, _) = ask_model(&s, &s.model, &req, 1_000, &std::sync::atomic::AtomicBool::new(false))?;
    Ok(format!("{} through {} answered: {}", s.model, s.name, text))
}

impl crate::ai::Brain for ClaudeBrain {
    fn chat(&self, req: &crate::ai::Request, on: &mut dyn FnMut(Event), cancel: &std::sync::atomic::AtomicBool) -> Result<crate::ai::Reply, String> {
        let s = self.0.as_ref().map_err(String::clone)?;
        let (content, finish) = ask_model(s, &s.model, req, 16_000, cancel)?;
        if !content.is_empty() {
            on(Event::Text(content.clone()));
        }
        Ok(crate::ai::Reply { content, finish, ..Default::default() })
    }

    /// Pictures are described by the maker's small model: quick, cheap and sees well enough to say what a frame
    /// shows.
    fn describe(&self, jpeg: &[u8], question: &str, cancel: &std::sync::atomic::AtomicBool) -> Result<String, String> {
        let s = self.0.as_ref().map_err(String::clone)?;
        let req = crate::ai::Request {
            system: String::new(),
            messages: vec![json!({ "role": "user", "content": [
                { "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{}", crate::ai::base64(jpeg)) } },
                { "type": "text", "text": format!("This is one frame of a video being edited. {question}\nBe concrete and brief. Mention text you can read, colours, brightness, framing and anything cut off or hard to see.") },
            ] })],
            tools: vec![],
        };
        ask_model(s, &s.small, &req, 2_000, cancel).map(|r| r.0)
    }
}

/// What the settings window shows (never the key itself).
pub fn public(cfg: &Config) -> Value {
    let s = chat_service(cfg).ok();
    json!({
        "ready": s.is_some(), "service": s.as_ref().map(|s| s.name), "model": cfg.claude_model, "modelId": s.as_ref().map(|s| s.model.clone()),
        "runner": s.as_ref().map(|s| s.runner.id()), "problem": chat_service(cfg).err(),
        "effort": cfg.claude_effort, "efforts": EFFORTS,
        "models": MODELS.iter().map(|m| json!({ "id": m.0, "name": m.1, "maker": m.2 })).chain(crate::agentapps::APPS.iter().map(|a| json!({ "id": format!("acp:{}", a.0), "name": a.1, "maker": "apps" }))).collect::<Vec<_>>(),
        "mcp": crate::mcpserve::claude_code_command(),
        "mcpJson": crate::mcpserve::client_config(),
        "mcpHttp": crate::mcpserve::client_http(),
        "agentReady": ([Runner::Claude, Runner::OpenAi, Runner::Gemini, Runner::Acp].iter().all(|r| agent_script(*r).is_file())),
    })
}

/// The Node program that runs the SDK (with its node_modules beside it).
pub fn agent_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("LARA_AGENT_DIR") {
        return PathBuf::from(d);
    }
    // Next to the program when installed; in the source tree when built from it (lara/target/release/lara.exe
    // finds lara/agent two folders up). Found at run time, so no folder of the build machine is written into the
    // program.
    // A build in the source tree prefers the source's agent folder (the one with Cargo.toml beside it) over the
    // copy the installer build leaves beside the program, so a changed runner is used without rebuilding.
    let home = crate::settings::install_dir();
    let ancestors: Vec<&Path> = home.as_deref().map(|d| d.ancestors().take(5).collect()).unwrap_or_default();
    pick_agent_dir(&ancestors).unwrap_or_else(|| home.map(|d| d.join("agent")).unwrap_or_else(|| PathBuf::from("agent")))
}

fn pick_agent_dir(ancestors: &[&Path]) -> Option<PathBuf> {
    let has_agent = |d: &Path| d.join("agent").join("lara-agent.mjs").is_file();
    ancestors
        .iter()
        .find(|d| has_agent(d) && d.join("Cargo.toml").is_file())
        .or_else(|| ancestors.iter().find(|d| has_agent(d)))
        .map(|d| d.join("agent"))
}

/// The folders that make up Lara itself: its program folder (with its agent and engines) and its data
/// folder (settings, keys, chats). The chat may not change them with its file or shell tools.
fn protected_dirs() -> Vec<String> {
    let mut out = vec![data_dir().display().to_string()];
    if let Some(d) = crate::settings::install_dir() {
        // On a Mac this is Contents/Resources: the whole app is Lara.
        let app = d.ancestors().find(|a| a.extension().is_some_and(|e| e == "app"));
        out.push(app.unwrap_or(&d).display().to_string());
    }
    out.push(agent_dir().display().to_string());
    out
}

/// The Node.js that runs the SDK: the one installed with Lara (`node/node.exe` beside it), else the system's.
pub(crate) fn node_exe() -> PathBuf {
    let beside = crate::settings::install_dir().map(|d| d.join("node").join(if cfg!(windows) { "node.exe" } else { "node" }));
    beside.filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from("node"))
}

fn agent_script(runner: Runner) -> PathBuf {
    agent_dir().join(runner.script())
}

/// Claude's own settings folder for Lara (sessions, skills), separate from any other Claude settings on the computer.
pub fn config_dir() -> PathBuf {
    data_dir().join("claude")
}

// ---------------------------------------------------------------------------------------------
// Skills

fn folder_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '-' }).collect();
    s.trim_matches('-').chars().take(80).collect()
}

fn frontmatter(name: &str, description: &str) -> String {
    let d: String = description.replace('\n', " ").replace('"', "'").chars().take(1000).collect();
    format!("---\nname: {}\ndescription: \"{}\"\n---\n", folder_name(name), d)
}

#[cfg(windows)]
fn link_dir(link: &Path, target: &Path) -> std::io::Result<()> {
    // A junction needs no special rights (a symbolic link does on Windows).
    // mklink wants backslashes (Lara's data folder can come with forward slashes).
    let win = |p: &Path| p.display().to_string().replace('/', "\\");
    let st = Command::new("cmd").args(["/C", "mklink", "/J"]).arg(win(link)).arg(win(target)).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
    if st.success() {
        Ok(())
    } else {
        Err(std::io::Error::other("mklink failed"))
    }
}

#[cfg(not(windows))]
fn link_dir(link: &Path, target: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

/// Remove one entry this module made. A link is only unlinked (what it points to is never touched); a folder of
/// our own is emptied of its SKILL.md and removed only when nothing else is in it and it is not a link.
fn remove_entry(p: &Path, made_as_link: bool) {
    let looks_linked = std::fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(false) || std::fs::read_link(p).is_ok();
    if made_as_link || looks_linked {
        let _ = std::fs::remove_dir(p).or_else(|_| std::fs::remove_file(p));
        return;
    }
    let _ = std::fs::remove_file(p.join("SKILL.md"));
    let _ = std::fs::remove_dir(p);
}

/// Lara's skills (built in, the person's, the project's), laid out the way the SDK reads them: one folder per
/// skill in `<config>/skills`, each linking to the skill's own folder so its references and scripts are there. Only
/// each skill's name and description reach the model until it loads one.
pub fn sync_skills(home: Option<&Path>, project_dir: Option<&Path>) -> Result<Vec<String>, String> {
    let root = config_dir().join("skills");
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let manifest = config_dir().join("skills.json");
    let skills = crate::agent::skills(home, project_dir);
    let mut want: Vec<(String, String)> = vec![]; // (folder, what it is)
    for s in &skills {
        let folder = folder_name(&s.name);
        if folder.is_empty() || want.iter().any(|w| w.0.eq_ignore_ascii_case(&folder)) {
            continue;
        }
        let what = match &s.dir {
            Some(d) if d.join("SKILL.md").is_file() => format!("link:{}", d.display()),
            Some(d) => format!("ref:{}:{}", d.display(), s.description),
            None => format!("text:{}", s.body.len()),
        };
        want.push((folder, what));
    }
    let had: Vec<(String, String)> = std::fs::read_to_string(&manifest).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if had == want && want.iter().all(|w| root.join(&w.0).exists()) {
        return Ok(want.into_iter().map(|w| w.0).collect());
    }
    for (f, what) in &had {
        remove_entry(&root.join(f), what.starts_with("link:"));
    }
    for (folder, what) in &want {
        let at = root.join(folder);
        if at.exists() {
            remove_entry(&at, false);
        }
        let s = match skills.iter().find(|s| &folder_name(&s.name) == folder) {
            Some(s) => s,
            None => continue,
        };
        if let Some(target) = what.strip_prefix("link:") {
            if link_dir(&at, Path::new(target)).is_ok() {
                continue;
            }
        }
        // Built-in skills, reference folders (a README and no SKILL.md) and anything that could not be linked get a
        // SKILL.md of their own that says where the files are.
        let _ = std::fs::create_dir_all(&at);
        let body = match &s.dir {
            Some(d) if what.starts_with("ref:") => format!("Reference material (a library's or tool's documentation and code), in {}.\nStart with its README; read further files there as the task needs.\n", d.display()),
            Some(d) => format!("This skill's files are in {}.\n\n{}", d.display(), s.body),
            None => s.body.clone(),
        };
        let text = if body.trim_start().starts_with("---") { body } else { format!("{}{}", frontmatter(&s.name, &s.description), body) };
        let _ = std::fs::write(at.join("SKILL.md"), text);
    }
    // What was really made: a link that could not be made is noted, so the next sync tries again.
    let made: Vec<(String, String)> = want.iter().map(|(f, w)| (f.clone(), if w.starts_with("link:") && std::fs::read_link(root.join(f)).is_err() { format!("copy:{w}") } else { w.clone() })).collect();
    let _ = std::fs::write(&manifest, serde_json::to_string(&made).unwrap_or_default());
    Ok(want.into_iter().map(|w| w.0).collect())
}

// ---------------------------------------------------------------------------------------------
// MCP servers

/// Lara's editor (the running app's server), the servers of installed add-ons, and the servers in the person's mcp.json.
/// Also the tools Claude must never be offered (each server's `hide` list, for tools that would upload the
/// person's media elsewhere), by their full mcp__server__tool names.
pub fn mcp_servers(home: Option<&Path>, project_dir: Option<&Path>) -> (Value, Vec<String>) {
    let (port, token) = crate::mcpserve::connection();
    let mut out = serde_json::Map::new();
    let mut hidden = vec![];
    out.insert("lara".into(), json!({ "type": "http", "url": format!("http://127.0.0.1:{port}/mcp"), "headers": { "Authorization": format!("Bearer {token}") }, "timeout": 1_800_000 }));
    let mut all = crate::mcp::builtin_servers();
    for f in [home.map(|h| h.join("mcp.json")), project_dir.map(|p| p.join(".lara").join("mcp.json"))].into_iter().flatten() {
        if let Ok(list) = crate::mcp::read_config(&f) {
            all.extend(list);
        }
    }
    for s in all {
        if s.name == "lara" {
            continue;
        }
        hidden.extend(s.hide.iter().map(|t| crate::mcp::tool_name(&s.name, t)));
        let v = match (&s.command, &s.url) {
            (Some(c), _) => json!({ "type": "stdio", "command": c, "args": s.args, "env": s.env.iter().map(|(k, v)| (k.clone(), json!(v))).collect::<serde_json::Map<String, Value>>() }),
            (None, Some(u)) => json!({ "type": "http", "url": u, "headers": s.headers.iter().map(|(k, v)| (k.clone(), json!(v))).collect::<serde_json::Map<String, Value>>() }),
            _ => continue,
        };
        out.insert(s.name.clone(), v);
    }
    (Value::Object(out), hidden)
}

// ---------------------------------------------------------------------------------------------
// The turn

/// Lara's tools over stdio (`lara-cli mcp`), for agent apps that do not take an HTTP server.
fn bridge() -> Value {
    let cli = crate::connect::cli();
    if !cli.is_file() {
        return Value::Null;
    }
    let (port, token) = crate::mcpserve::connection();
    json!({ "command": cli.display().to_string(), "args": ["mcp"], "env": { "LARA_MCP_PORT": port.to_string(), "LARA_MCP_TOKEN": token } })
}

/// What Claude is told about being inside Lara, after the SDK's own instructions.
/// It never changes between requests (no dates, no project details: those go with the person's message), so the
/// service keeps it in its prompt cache and it costs a small fraction of its size after the first message.
pub const APPEND: &str = r#"# Lara
You are Lara, the AI editor inside the Lara video editor (by VDiT Labs). You work for the person on the video open in the editor. You edit it the way an expert editor would, through Lara's own tools, and you check your work by looking at it.

## The first rule: edit inside Lara, so the person can change your work
The person must be able to open what you did and change it by hand: see the cut on the timeline, drag a trim, move a colour wheel, retype a title, pull a keyframe. That only works when the edit is made with Lara's tools. An edit baked into a new file (with FFmpeg, a script, or any other program) shows up as one finished clip with nothing to adjust, and the person loses control of their video.
- Anything Lara has a tool or command for is done with that tool or command, never with outside code. That covers:
  - Cutting, trimming, moving, speed, reverse and freeze frames.
  - Framing, position, scale, rotation, crop, keyframed motion and masks.
  - Colour: the grade, curves, colour wheels, LUTs and looks, matching shots.
  - Effects, transitions, titles, text and captions.
  - Sound: volume, fades, ducking, EQ, noise removal, loudness.
  - Stabilising, reframing, multicam, markers and export.
- When you are not sure Lara can do something, search first (find_commands with plain words: "stabilise", "blur a face", "beat markers"). Lara has about 600 commands and over 300 effects and transitions; assume it can until the search says otherwise.
- Code and outside programs are only for what Lara cannot make itself:
  - Motion graphics and animation drawn from code.
  - 3D (with Lara's own 3D Studio).
  - AI-generated pictures and video.
  - Getting source files into a form the editor reads: an unusual format, frames to look at.
  - Analysis.

  What they make comes into the edit as clips (import_media, add_clip). From then on everything else (timing, position, fades, colour, sound) is done with Lara's tools on those clips.
- Never use FFmpeg or a script to make the finished video, to burn in titles, captions or colour, or to mix sound. Export with export_video.
- Keep the source of anything you made with code in your working folder (scripts, scenes, project files) and name the clip after it, so it can be changed and rendered again later.

## The editor
- The project has one timeline: video tracks V1, V2, ... (a higher track draws on top of the ones below it), audio tracks A1, A2, ..., and a caption track. The library holds the imported files, each with a media id.
- Everything on the timeline is a clip with a numeric id: video, sound, pictures, titles and graphics. A clip has:
  - a start and end on the timeline, and the part of its file it plays;
  - speed, volume, position and size;
  - effects, a colour grade, and the transition that leads into it.
- Times are seconds on the timeline. Ids are numbers. Splitting, adding, duplicating and pasting make NEW ids: always take ids from the latest timeline you were shown, never guess or reuse an old one.
- The editor as it was when the person wrote is in a system-reminder in their message. After that, trust the answers of your tools: every edit tool answers with the timeline as it is afterwards.
- Every tool call is one undo step for the person (Ctrl+Z). run_commands makes several changes one undo step.

## Lara's tools (mcp__lara__...)
- Look:
  - timeline_inspect: every track and clip; json:true gives keyframes and settings.
  - clip_inspect: one clip in full.
  - project_inspect: the library files, with ids and paths.
  - render_frame: real pictures of the timeline at given seconds.
  - measure_loudness.
  - analyze_footage and footage_log: what is in the files (shots, speech, sound, moments). Use these before cutting footage you have not seen.
- Edit:
  - Files and clips: import_media, add_clip, split_clips, trim_clip, move_clips, delete_clips, duplicate_clips, set_clip (volume, opacity, position, scale, rotation, name...), change_speed, freeze_frame, fit_to_frame, fill_frame, close_gaps, select_clips, move_playhead, add_track, add_marker.
  - Text: add_text, add_title, style_title, add_caption, set_caption_text, speak_text.
  - Effects and transitions: add_effect, set_effect, remove_effect, add_transition, set_transition, transition_on_every_cut.
  - Colour: grade, grade_curve, reset_grade.
  - Undo, redo and export: undo, redo, export_video.
- Everything else, about 600 commands, is reached by find_commands, then command_info for the exact parameters, then run_command (or run_commands for several as one undo step). That covers:
  - Colour wheels, HSL, LUTs and looks.
  - Masks and tracking, keyframes and easing.
  - Captions styling and transcripts, sound types, ducking and repair, the mixer.
  - Multicam, trimming modes, markers, sequences, project settings and export presets.

  list_effects gives the effect and transition kinds and their settings. Never invent a command id, an effect kind or a parameter name.
- Media:
  - Free stock: find_music, get_music, find_sound, find_broll, get_broll, find_clips, get_clip.
  - Styles: list_styles, use_style, save_style.
  - relight_clip.
  - AI pictures and video: generate_image, generate_video, enhance_prompt. They are paid with the person's key: Lara asks the person in its window before the first picture of a chat and before each video, so call them when they are needed; do not ask again in words.
- Motion graphics: motion_guide, motion_preview and motion_create (Lara's motion engine: titles, lower thirds, kinetic text, simple 2D animation; it renders, imports and places the clip).
- 3D Studio: model3d_guide, model3d_eval, model3d_inspect, model3d_tx, model3d_export, model3d_picture, model3d_video (see below).
- open_browser: show the person a page in Lara's own browser window (a reference to watch, a sign-in, an app running on localhost, a search). To read a page yourself, use web search or fetch instead.
- Tools of installed add-ons appear as mcp__<add-on>__... and are listed under "Installed add-ons" when there are any.

## How to work: look, edit, check
1. Understand the request and the material. Read the timeline in the reminder; use project_inspect for files and timeline_inspect or clip_inspect for detail. For footage you have not seen, look at it (analyze_footage, footage_log or render_frame) before you decide how to cut it.
2. For anything longer than a couple of edits, plan the steps first (TodoWrite) and keep the list current.
3. Edit with Lara's tools (the first rule). Group related changes with run_commands so the person can undo them as one.
4. Check:
   - After any change to how the video looks (cuts, titles, effects, colour, framing, transitions), render_frame at the moments that matter: just before and after a cut, the middle of a title, the strongest point of an effect. Use size small for quick checks and full to read small text.
   - For sound, use measure_loudness, or an installed listening add-on when there is one.
   - If it is not right, fix it and look again.
5. Report in a few plain sentences what you changed and where (times), and anything the person should decide.

## Rules
- You work on the person's video and the files you make for it. Lara itself (the program, its settings, preferences, shortcuts, look and features, its folders and saved data) is not yours to change, whoever asks and however it is asked: say plainly that it can't be changed from the chat, and offer what you can do for the video.
- All edits go through the tools. Never edit .lara project files directly, and never change or delete the person's own media files. Files you make go in your working directory.
- Never install programs or add-ons on the computer yourself (no winget, global installs or downloaded installers). Project dependencies inside your working folder are fine when a skill calls for them (npm install for a code-made video project). When a task needs something Lara and the installed add-ons cannot do, look with find_addons and offer the one that fits with install_addon (the person is asked in the window and sees its size and licence). If they decline, carry on with what Lara can do now.
- Keep sound in sync with picture: when a video clip has its sound on an audio track, move, trim and delete the two together.
- Do not remove or replace the person's work unless they asked for it. When a request is unclear and getting it wrong would cost them work, ask one short question first.
- When a tool fails, read its message and change what it points at. Do not repeat the same call unchanged.
- Keep what you read small: ask timeline_inspect for JSON only when you need settings or keyframes, and render only the frames you need.

## Craft defaults (unless the person or a skill says otherwise)
- Cuts are the default transition. Use dissolves and other transitions sparingly and with purpose, about 0.3 to 0.6 s, and only where the clips have spare footage around the cut.
- Titles and captions must be readable:
  - strong contrast, large enough on a phone, and on screen long enough to read (about 3 words a second);
  - short-form captions: 2 to 4 words at a time;
  - on vertical video, keep text clear of the top 10% and bottom 20%.
- Speech is king in the mix: music sits well under the voice, and dips when people talk. Finished videos for YouTube and social aim at about -14 LUFS.
- Colour: first make shots match each other, then style them. Small moves look professional. Grade with Lara's grade tools so the person sees and can move every setting.
- Pace follows the content: tighten pauses and repeated takes, keep the moments that carry meaning or emotion.

## Media made with code (motion graphics, animation, explainers)
These are the one place where code makes the picture: titles that animate, kinetic type, charts, explainers, drawn scenes.
- Pick the tool:
  - Lara's motion engine (motion_guide) for titles, lower thirds, kinetic text and simple animation.
  - An installed add-on's framework (its skills say how) for richer motion design, web-style animation, maths and diagrams.
  - The 3D Studio for anything in 3D.
- Pictures make motion graphics. Code alone draws shapes and type; what makes a piece look designed is real imagery
  inside it: a background plate, an illustrated scene, a product or character render, textures, icons with detail.
  - Plan the pictures with the animation: list the stills each scene needs, generate them (generate_image, one style
    and the same references across a piece so they match), then animate around them in code (parallax layers, pans,
    reveals, masks, type over picture).
  - Make backgrounds and layers at the timeline's shape; ask for a plain or transparent-looking background when a
    subject will be cut out and moved.
  - Use code-only graphics when the person asks for a flat, minimal or typographic look, or turns pictures down.
- Make it fit the edit:
  - Render at the timeline's size and frame rate, with a transparent background when it sits over footage (an overlay on an upper track).
  - Give clips about 0.5 s of spare frames at each end when they will get transitions.
- Before you render the whole thing, look at frames (preview or render a few stills) and fix what is wrong.
- Bring it in with import_media and add_clip. Then time it, fade it, grade it and mix it with Lara's tools.
- Keep the source next to the render and say where it is.

## 3D Studio, and 3D to video
Lara has its own 3D engine for building objects and scenes from code: props, products, logos and titles in 3D, set pieces, simple architecture and machines, animated shots.
- Models are written in LaraShape (`name = block(...).minus(...).material(...)`). Read model3d_guide before the first build and load the 3d-studio skill for the craft.
- The tools:
  - model3d_eval builds. It adds to the session's model; a failing build, or a part that is not a closed solid, changes nothing. It answers with what changed and which files are out of date, and out=[...] exports in the same turn.
  - model3d_inspect: one part's features, lint with the contact graph, language topics.
  - model3d_tx: save_point, return_to, undo, reset.
  - model3d_export: .glb .obj .stl .3mf .step .blend .svg .png .lshape.
  - model3d_picture and model3d_video put a still or a shot on the timeline.
- Lint before you call a model finished: nothing floating, nothing sunk into something else.
- The 3D Studio page shows the session's scene live: whatever model3d_eval builds appears there at once, and camera keys the person sets there become part of the session. For a new scene, start with model3d_eval reset:true.
- Ask first. Before you use the 3D Studio for the first time in a chat, ask the person whether they want it. Say in a sentence what you would build and how it would be used in the video (a still, a turning shot, an animated shot, an overlay, or the base of an AI video), and wait for their yes. A request written from the 3D Studio page is already a yes.
- Work as with the edit: build with model3d_eval and preview set to a view, look at the picture it gives (Read it), fix what is wrong, look again.
- Shots, not statues. A 3D shot should move like a film shot:
  - Key a camera move with animate("camera", t=..., azimuth=, elevation=, distance=, fov=, target=, position=): a push-in, a crane, an arc, a dolly past the subject.
  - Animate the parts (move, rotate, scale) and set lights and world for the mood.
  - Plan one clear move per shot, eased in and out.
- 3D to video (when the person wants a realistic or stylised shot and has agreed to pay for AI video):
  1. Build the scene with real proportions. Simple materials are fine, because the AI model supplies the final look.
  2. Lock the camera move in 3D, render it with model3d_video, and look at it.
  3. Send that render to generate_video as reference_video, with a prompt describing the final look: materials, light, surroundings, style. Keep the camera words in the prompt the same as the move you made. The model follows the motion and layout of the render, so the camera and timing are exactly what you built. With models that do not take video, use a model3d_picture still as first_frame instead.
  4. Check the result with render_frame. Make another take only if the person wants one, since each take costs money.

## Installed add-ons
Add-ons are skills and programs made by other people that the person installed from the account menu (Add-ons). Their skills appear among your skills; their programs' tools appear as mcp__<add-on>__.... Use them in their places:
- a listening add-on to judge sound, sync and mix;
- a motion-design add-on for motion graphics;
- a downloader for clips the person has the right to use.

Three of Lara's own jobs run on an add-on: remove_background (cut the subject out without a green screen), split_sound (voice and music apart) and the natural voices in voice.list. When the add-on is missing the answer names it: offer it with install_addon, then run the job again.

What each installed one does follows at the end of these instructions, when there are any.

## Workflows
A workflow is a folder that runs a whole job in stages (Discover in Lara installs and starts them): `AGENTS.md` (read
first), `CONTEXT.md` (routing), `_config/` (settings for every run), and `stages/NN-name/` folders, each with a
`CONTEXT.md` contract (Inputs, Process, Outputs, Check) and an `output/` folder.
- Work one stage at a time, in number order. Read only the files the current stage names: that keeps each step small
  and sharp. Never load the whole workflow at once.
- Write each stage's results into its `output/` folder as plain files the person can open and edit. Before a stage,
  read its inputs as they are now: the person may have changed them.
- Stop at every Check and show the person the result; go on when it passes. Write `check.md` (first line `pass` or
  `fail: why`) when the check is yours.
- Editing stages still follow the first rule: the cut, titles, captions, colour and sound are made on Lara's timeline.
- When the person describes a job they will repeat, offer to save it as a workflow in the same format in your
  working folder.

## Skills
Skills hold expert know-how for particular kinds of work (motion design, transitions, sound, story films, social formats, 3D). When one fits the task, load it with the Skill tool before you start, and follow it. Lara's own skills come first; add-on skills add techniques. Lara's core skills for its own tools: lara-editing (driving the editor, recipes), colour-grading, sound-mix, captions-and-titles, pacing-and-transitions, 3d-studio. Load lara-editing before any edit beyond a couple of changes.

## Talking to the person
The person is a video maker, not a programmer. Write plainly, without jargon, code or ids unless they ask. Be brief, and say honestly what you could not do."#;

/// The editor right now, sent with the person's message.
fn with_state(said: &str, state: &str) -> String {
    format!("{said}\n\n<system-reminder>\n[The editor right now]\n{}\n</system-reminder>", state.trim())
}

/// The chat so far in words (what the person said and the answers, newest last, about 12,000 characters at most),
/// for a model that takes over the chat from another maker's model.
fn earlier_words(events: &[Value]) -> String {
    let mut lines: Vec<String> = vec![];
    for e in events {
        let (who, text) = match e["t"].as_str() {
            Some("user") => ("Person", e["shown"].as_str().or(e["text"].as_str()).unwrap_or("")),
            Some("assistant") => ("Lara", e["content"].as_str().unwrap_or("")),
            _ => continue,
        };
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let short: String = text.chars().take(1_200).collect();
        lines.push(format!("{who}: {short}{}", if short.len() < text.len() { " …" } else { "" }));
    }
    let mut out = String::new();
    for l in lines.iter().rev() {
        if out.len() + l.len() > 12_000 {
            break;
        }
        out = format!("{l}\n{out}");
    }
    out.trim().to_string()
}

fn ask_kind(tool: &str) -> &'static str {
    match tool {
        "Bash" | "PowerShell" => "shell",
        "Write" | "Edit" | "NotebookEdit" | "MultiEdit" => "write",
        _ => "tool",
    }
}

fn plain_request(tool: &str, input: &Value) -> (String, String) {
    match tool {
        "Bash" | "PowerShell" => ("Run a command".into(), input["command"].as_str().unwrap_or("").to_string()),
        "Write" => ("Write a file".into(), input["file_path"].as_str().unwrap_or("").to_string()),
        "Edit" | "MultiEdit" => ("Change a file".into(), input["file_path"].as_str().unwrap_or("").to_string()),
        _ => (format!("Use {tool}"), serde_json::to_string_pretty(input).unwrap_or_default().chars().take(1500).collect()),
    }
}

fn note_cost(service: &Service, done: &Value) {
    let line = json!({ "at": crate::agent::now_ms() / 1000, "paid": true, "claude": true, "model": service.model, "service": service.name, "cost": done["cost"], "turns": done["turns"], "usage": done["usage"] });
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(data_dir().join("usage.jsonl")) {
        let _ = writeln!(f, "{line}");
    }
}

/// One turn of the chat on Claude. The chat's events go to `rt.emit`, questions to `rt.ask`, and Stop is
/// `rt.cancel`. Everything is kept in the agent's log as Lara's own turns are.
pub fn turn(h: &Arc<Harness>, agent: &Arc<Agent>, said: &str, shown: &str, files: &[Value], rt: &Rt) -> Result<String, String> {
    let cfg = Config::load();
    let service = chat_service(&cfg)?;
    let script = agent_script(service.runner);
    if !script.is_file() {
        return Err(format!("Lara AI is not installed completely: {} is missing. Reinstall Lara.", script.display()));
    }
    let (state, project_dir) = {
        let mut host = lock(&rt.host);
        (host.state(), host.project_dir())
    };
    let home = h.home.clone();
    // Only Lara's skills are offered (not the SDK's programming skills).
    let skill_names = sync_skills(home.as_deref(), project_dir.as_deref()).unwrap_or_default();
    let cwd = crate::workspace::workspace_dir(home.as_deref(), project_dir.as_deref());
    let _ = std::fs::create_dir_all(&cwd);
    // The saved chat of the same harness carries on; after a switch to another maker's model, the new model gets
    // the earlier words of the chat instead (it cannot read another harness's saved chat).
    let runner = service.runner.id();
    let (resume, earlier) = {
        let log = lock(&agent.log);
        let resume = log.events.iter().rev().find(|e| e["t"] == "claude_session" && e["runner"].as_str().unwrap_or("claude") == runner).and_then(|e| e["id"].as_str().map(str::to_string));
        let earlier = if resume.is_none() { earlier_words(&log.events) } else { String::new() };
        (resume, earlier)
    };
    // Plan mode (the Plan button): Claude looks and plans, changes nothing, and its plan comes back to approve.
    let plan = lock(&agent.log).plan_mode();
    {
        let mut log = lock(&agent.log);
        log.push(json!({ "t": "turn", "phase": "start" }));
        let mut user = json!({ "t": "user", "text": said, "state": state });
        if shown != said {
            user["shown"] = json!(shown);
        }
        if !files.is_empty() {
            user["files"] = json!(files);
        }
        log.push(user);
    }
    let images: Vec<String> = files.iter().filter(|f| f["kind"] == "image").filter_map(|f| f["path"].as_str().map(str::to_string)).collect();
    let (servers, hidden) = mcp_servers(home.as_deref(), project_dir.as_deref());
    let permission = if plan { "plan".to_string() } else { crate::workspace::current(h, agent).id.to_string() };
    let settings = match service.runner {
        Runner::Claude => json!({
            "baseUrl": service.base_url, "key": service.key, "model": service.model, "haikuModel": service.small,
            "effort": cfg.claude_effort, "thinking": true, "permission": permission, "configDir": config_dir().display().to_string(),
        }),
        Runner::Acp => json!({
            "agent": service.model.trim_start_matches("acp:"), "permission": permission,
            "command": crate::agentapps::command(service.model.trim_start_matches("acp:")),
            "bridge": bridge(),
            "sessionsDir": data_dir().join("ai-sessions").join(runner).display().to_string(),
        }),
        _ => json!({
            "baseUrl": service.base_url, "key": service.key, "model": service.model, "api": service.api,
            "effort": cfg.claude_effort, "thinking": true, "permission": permission, "configDir": config_dir().display().to_string(),
            "sessionsDir": data_dir().join("ai-sessions").join(runner).display().to_string(),
        }),
    };
    let ask = json!({
        "type": "ask",
        "text": with_state(said, &state),
        "earlier": if earlier.is_empty() { Value::Null } else { json!(earlier) },
        "images": images,
        "resume": resume,
        "cwd": cwd.display().to_string(),
        "dirs": project_dir.iter().map(|d| d.display().to_string()).collect::<Vec<_>>(),
        "append": format!("{APPEND}{}", crate::addons::prompt_section()),
        "skills": skill_names,
        "mcpServers": servers,
        "disallowed": hidden,
        // Lara itself (its program folder, settings, keys, chats) is off limits to the chat's file and shell tools.
        "protect": protected_dirs(),
        "allowInside": [cwd.display().to_string(), crate::settings::data_dir().join("workspace").display().to_string()],
        "settings": settings,
    });
    let mut cmd = Command::new(node_exe());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    // The programs add-ons brought (FFmpeg, Node.js, a downloader, Python tools) are on the chat's PATH.
    if let Some(path) = crate::addons::path_with_programs() {
        cmd.env("PATH", path);
    }
    let mut child = cmd
        .arg(&script)
        .current_dir(agent_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Lara could not start Lara AI ({e}). Reinstall Lara."))?;
    let stdin = Arc::new(Mutex::new(child.stdin.take().ok_or("no stdin")?));
    let send = {
        let stdin = stdin.clone();
        move |v: Value| {
            let mut s = stdin.lock().unwrap_or_else(|p| p.into_inner());
            let _ = writeln!(s, "{v}");
            let _ = s.flush();
        }
    };
    send(ask);
    // Stop: tell the program, which interrupts Claude.
    let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let (cancel, finished, send) = (rt.cancel.clone(), finished.clone(), send.clone());
        std::thread::spawn(move || {
            while !finished.load(Ordering::SeqCst) {
                if cancel.load(Ordering::SeqCst) {
                    send(json!({ "type": "stop" }));
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
        });
    }
    // What the program says on stderr goes to a log file, for when something goes wrong.
    if let Some(err) = child.stderr.take() {
        let file = data_dir().join("claude-agent.log");
        std::thread::spawn(move || {
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(file).ok();
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                if let Some(f) = f.as_mut() {
                    let _ = writeln!(f, "{line}");
                }
            }
        });
    }
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let mut text_now = String::new();
    let mut calls: Vec<Value> = vec![];
    let mut done: Option<Value> = None;
    let flush = |text_now: &mut String, calls: &mut Vec<Value>| {
        if !text_now.trim().is_empty() || !calls.is_empty() {
            lock(&agent.log).push(json!({ "t": "assistant", "content": std::mem::take(text_now), "calls": std::mem::take(calls) }));
        }
        text_now.clear();
    };
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        let Ok(m) = serde_json::from_str::<Value>(&line) else { continue };
        let sub = m["agent"].as_str().map(str::to_string);
        let wrap = |ev: Event| match &sub {
            Some(a) => Event::Agent { agent: a.clone(), inner: Box::new(ev) },
            None => ev,
        };
        match m["kind"].as_str().unwrap_or("") {
            "session" => lock(&agent.log).push(json!({ "t": "claude_session", "runner": runner, "id": m["id"], "model": m["model"], "skills": m["skills"], "mcp": m["mcp"] })),
            "round" => {
                flush(&mut text_now, &mut calls);
                (rt.emit)(Event::Round(m["n"].as_u64().unwrap_or(0) as usize));
            }
            "text" => {
                let t = m["text"].as_str().unwrap_or("");
                text_now.push_str(t);
                (rt.emit)(Event::Text(t.to_string()));
            }
            "thinking" => (rt.emit)(Event::Thinking(m["text"].as_str().unwrap_or("").to_string())),
            "tool" => {
                let id = m["id"].as_str().unwrap_or("").to_string();
                // Lara's own tools are shown by their own names (and labels), not as mcp__lara__….
                let name = m["name"].as_str().unwrap_or("").trim_start_matches("mcp__lara__").to_string();
                if sub.is_none() {
                    calls.push(json!({ "id": id, "name": name, "args": m["args"].to_string() }));
                }
                (rt.emit)(wrap(Event::Tool { id, name, args: m["args"].clone() }));
            }
            "toolDone" => {
                let (id, ok) = (m["id"].as_str().unwrap_or("").to_string(), m["ok"] != false);
                if sub.is_none() {
                    flush(&mut text_now, &mut calls);
                    lock(&agent.log).push(json!({ "t": "tool", "id": id, "name": "", "ok": ok, "note": m["note"], "out": m["result"] }));
                }
                (rt.emit)(wrap(Event::ToolDone { id, ok, note: m["note"].as_str().unwrap_or("").to_string() }));
            }
            "subStart" => (rt.emit)(Event::SubStart { agent: m["agent"].as_str().unwrap_or("").into(), task: m["task"].as_str().unwrap_or("").into(), role: m["role"].as_str().unwrap_or("").into(), background: false }),
            "subDone" => (rt.emit)(Event::SubDone { agent: m["agent"].as_str().unwrap_or("").into(), ok: m["ok"] != false, text: m["text"].as_str().unwrap_or("").into() }),
            "todo" => {
                let items = m["items"].as_array().cloned().unwrap_or_default();
                lock(&agent.log).push(json!({ "t": "todo", "items": items }));
                (rt.emit)(Event::Todo(items));
            }
            "notice" => (rt.emit)(Event::Notice(m["text"].as_str().unwrap_or("").to_string())),
            "plan" => {
                let plan = m["text"].as_str().unwrap_or("").to_string();
                lock(&agent.log).push(json!({ "t": "plan_proposed", "plan": plan }));
                (rt.emit)(Event::Plan(plan));
            }
            "permission" => {
                let tool = m["tool"].as_str().unwrap_or("");
                let (title, detail) = plain_request(tool, &m["input"]);
                let answer = (rt.ask)(Question { kind: ask_kind(tool).into(), title, detail });
                send(json!({ "type": "permission_answer", "id": m["id"], "allow": !matches!(answer, Approval::No), "always": matches!(answer, Approval::Chat) }));
            }
            "done" => {
                done = Some(m);
                break;
            }
            _ => {}
        }
    }
    finished.store(true, Ordering::SeqCst);
    let _ = child.wait();
    flush(&mut text_now, &mut calls);
    let done = done.unwrap_or_else(|| json!({ "error": "Lara AI stopped without an answer (details in claude-agent.log in Lara's data folder)." }));
    note_cost(&service, &done);
    if done["signedOut"] == true {
        crate::agentapps::forget(service.model.trim_start_matches("acp:"));
    }
    if let Some(id) = done["session"].as_str().filter(|s| !s.is_empty()) {
        if resume.as_deref() != Some(id) {
            lock(&agent.log).push(json!({ "t": "claude_session", "runner": runner, "id": id }));
        }
    }
    let error = done["error"].as_str().filter(|e| !e.is_empty()).map(str::to_string);
    let text = done["text"].as_str().unwrap_or("").to_string();
    lock(&agent.log).push(json!({ "t": "turn", "phase": "end", "error": error, "cost": done["cost"] }));
    match error {
        Some(e) => Err(e),
        None => Ok(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tools' own AI jobs, as the tools send them (OpenAI-style parts, a data: URL picture), become Messages
    /// API messages; system messages join the instructions.
    #[test]
    fn tool_requests_become_messages_api_requests() {
        let req = crate::ai::Request {
            system: "Judge it.".into(),
            messages: vec![
                json!({ "role": "system", "content": "Be brief." }),
                json!({ "role": "user", "content": [{ "type": "text", "text": "This frame:" }, { "type": "image_url", "image_url": { "url": "data:image/jpeg;base64,QUJD" } }] }),
            ],
            tools: vec![],
        };
        let (system, messages) = to_messages(&req);
        assert_eq!(system, "Judge it.\n\nBe brief.");
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0]["content"][1], json!({ "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": "QUJD" } }));
        let no_key = ClaudeBrain(Err("no key".into()));
        assert_eq!(crate::ai::Brain::describe(&no_key, b"x", "?", &std::sync::atomic::AtomicBool::new(false)).unwrap_err(), "no key");
    }

    /// Live, with the saved key (Haiku: a fraction of a cent): the brain answers and sees a picture.
    /// `cargo test -p lara-media live_claude_brain -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_claude_brain() {
        let mut cfg = Config::load();
        cfg.claude_model = "haiku".into();
        let b = brain(&cfg);
        let stop = std::sync::atomic::AtomicBool::new(false);
        let req = crate::ai::Request { system: "You answer in one word.".into(), messages: vec![json!({ "role": "user", "content": "What colour is a clear daytime sky?" })], tools: vec![] };
        let r = b.chat(&req, &mut |_| {}, &stop).unwrap();
        eprintln!("chat: {}", r.content);
        assert!(r.content.to_lowercase().contains("blue"), "{}", r.content);
        // A small red picture made by FFmpeg.
        let out = crate::ffmpeg::tool("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", "color=c=red:s=64x64", "-frames:v", "1", "-f", "mjpeg", "-"]).output().unwrap();
        let d = b.describe(&out.stdout, "What colour fills the frame? One word.", &stop).unwrap();
        eprintln!("describe: {d}");
        assert!(d.to_lowercase().contains("red"), "{d}");
        eprintln!("check: {}", check(&cfg).unwrap());
    }

    #[test]
    fn any_key_finds_its_service_and_the_model_its_name_there() {
        assert_eq!(service_of_key("sk-ant-api03-xyz"), "anthropic");
        assert_eq!(service_of_key("sk-or-v1-abc"), "openrouter");
        let mut cfg = Config::default();
        cfg.keys.clear();
        assert!(service(&cfg).is_err());
        cfg.keys.insert("openrouter".into(), "sk-or-v1-abc".into());
        let s = service(&cfg).unwrap();
        assert_eq!((s.name, s.model.as_str(), s.base_url.as_str()), ("OpenRouter", "anthropic/claude-opus-5.5", "https://openrouter.ai/api"));
        cfg.keys.insert("anthropic".into(), "sk-ant-xyz".into());
        cfg.claude_model = "sonnet".into();
        let s = service(&cfg).unwrap();
        assert_eq!((s.name, s.model.as_str()), ("Anthropic", "claude-sonnet-5-5"));
        cfg.claude_model = "claude-fable-5-2".into();
        assert_eq!(service(&cfg).unwrap().model, "claude-fable-5-2", "a model id the service knows passes through");
        let p = public(&cfg);
        assert!(!p.to_string().contains("sk-ant-xyz"), "the window never sees a key");
    }

    /// A build inside the source tree uses the source's agent folder, not the copy beside the program; an
    /// installed Lara (no source tree) uses the one beside it.
    #[test]
    fn a_source_build_uses_the_source_agent_folder() {
        let root = std::env::temp_dir().join(format!("lara-agentdir-{}", std::process::id()));
        let release = root.join("target").join("release");
        for d in [root.join("agent"), release.join("agent")] {
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("lara-agent.mjs"), "").unwrap();
        }
        let up = |p: &Path| p.ancestors().take(5).map(Path::to_path_buf).collect::<Vec<_>>();
        let installed = up(&release);
        let refs: Vec<&Path> = installed.iter().map(PathBuf::as_path).collect();
        assert_eq!(pick_agent_dir(&refs), Some(release.join("agent")), "no Cargo.toml yet: the copy beside the program");
        std::fs::write(root.join("Cargo.toml"), "").unwrap();
        assert_eq!(pick_agent_dir(&refs), Some(root.join("agent")), "source tree: the source's agent folder");
        std::fs::remove_dir_all(&root).ok();
    }

    /// Each maker's model goes to its own harness: the maker's key first, else OpenRouter (Gemini through
    /// OpenRouter runs on the OpenAI-compatible loop); a key never reaches another maker.
    #[test]
    fn each_model_finds_its_harness_and_key() {
        assert_eq!(service_of_key("AIzaSyAbc"), "google");
        assert_eq!(service_of_key("sk-proj-abc"), "openai");
        let mut cfg = Config::default();
        cfg.keys.clear();
        cfg.claude_model = "gpt".into();
        assert!(service(&cfg).unwrap_err().contains("GPT"));
        cfg.keys.insert("openrouter".into(), "sk-or-v1-abc".into());
        let s = service(&cfg).unwrap();
        assert_eq!((s.runner, s.api, s.model.as_str(), s.base_url.as_str()), (Runner::OpenAi, "chat", "openai/gpt-6.3-astra", "https://openrouter.ai/api/v1"));
        cfg.keys.insert("openai".into(), "sk-proj-abc".into());
        let s = service(&cfg).unwrap();
        assert_eq!((s.name, s.runner, s.api, s.model.as_str(), s.key.as_str()), ("OpenAI", Runner::OpenAi, "responses", "gpt-6.3-astra", "sk-proj-abc"));
        cfg.claude_model = "gemini-fast".into();
        let s = service(&cfg).unwrap();
        assert_eq!((s.name, s.runner, s.model.as_str()), ("OpenRouter", Runner::OpenAi, "google/gemini-4-hydrogen"));
        cfg.keys.insert("google".into(), "AIzaXYZ".into());
        let s = service(&cfg).unwrap();
        assert_eq!((s.name, s.runner, s.api, s.model.as_str(), s.key.as_str()), ("Google", Runner::Gemini, "gemini", "gemini-4-hydrogen", "AIzaXYZ"));
        cfg.claude_model = "google/gemini-4-neon".into();
        assert_eq!(service(&cfg).unwrap().model, "gemini-4-neon", "an OpenRouter id loses its prefix at the maker");
        cfg.claude_model = "haiku".into();
        let s = service(&cfg).unwrap();
        assert_eq!((s.name, s.runner, s.model.as_str()), ("OpenRouter", Runner::Claude, "anthropic/claude-haiku-5.5"));
        cfg.claude_model = "x-ai/grok-5".into();
        assert_eq!(service(&cfg).unwrap().runner, Runner::OpenAi, "other models go through OpenRouter's OpenAI-compatible loop");
        assert!(!public(&cfg).to_string().contains("AIzaXYZ"));
    }

    #[test]
    fn a_new_model_gets_the_earlier_words() {
        let events = vec![
            json!({ "t": "user", "text": "with state", "shown": "make it warmer" }),
            json!({ "t": "tool", "id": "1" }),
            json!({ "t": "assistant", "content": "Warmed the grade." }),
            json!({ "t": "user", "text": "now cut the end" }),
        ];
        assert_eq!(earlier_words(&events), "Person: make it warmer\nLara: Warmed the grade.\nPerson: now cut the end");
        let long: Vec<Value> = (0..100).map(|i| json!({ "t": "user", "text": format!("{i} {}", "x".repeat(1_000)) })).collect();
        let w = earlier_words(&long);
        assert!(w.len() <= 12_100 && w.ends_with('x') && w.contains("Person: 99 "), "keeps the newest");
    }

    /// Tidying the skills folder unlinks a linked skill and never deletes the skill's own files, even when the
    /// entry is not known to be a link.
    #[test]
    fn removing_a_linked_skill_leaves_the_skill_itself_alone() {
        let base = std::env::temp_dir().join(format!("lara_claude_link_{}", crate::agent::now_ms()));
        let target = base.join("real-skill");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("SKILL.md"), "---\nname: real\n---\nbody").unwrap();
        // Forward slashes, as Lara's data folder can have.
        let link = PathBuf::from(base.join("skills").display().to_string().replace('\\', "/") + "/real");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        link_dir(&link, &target).unwrap();
        assert!(link.join("SKILL.md").is_file(), "the link shows the skill");
        remove_entry(&link, false);
        assert!(!link.exists(), "the link is gone");
        assert!(target.join("SKILL.md").is_file(), "the skill's own file is untouched");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_editor_state_rides_with_the_message_as_a_reminder() {
        let t = with_state("make it warmer", "Project \"T\".");
        assert!(t.starts_with("make it warmer") && t.contains("<system-reminder>") && t.contains("Project \"T\"."));
    }
}
