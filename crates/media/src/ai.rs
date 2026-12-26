//! Lara's AI settings and the pieces its AI work shares: the keys (Claude through Anthropic or OpenRouter, AI
//! pictures and video through OpenRouter, stock media), the events the chat window shows, the editor as the AI sees
//! it (`Host`), the small brain the tools use for their own AI jobs (`Brain`, Claude: see `claude::ClaudeBrain`),
//! and the checks every command from an AI passes before it runs.

use crate::settings::data_dir;
use lara_core::ai as know;
use serde_json::{json, Value};
use std::sync::atomic::AtomicBool;

// ---------------------------------------------------------------------------------------------
// Settings

/// Keys for stock media (not AI services): (id, name, where to get one).
pub const STOCK_KEYS: &[(&str, &str, &str)] = &[("pexels", "Pexels (stock video and photos)", "https://www.pexels.com/api/"), ("pixabay", "Pixabay (stock video and pictures)", "https://pixabay.com/api/docs/"), ("freesound", "Freesound (sound effects)", "https://freesound.org/apiv2/apply/")];

/// Keys for AI services: (id, name, where to get one). OpenRouter also pays for AI pictures and video.
pub const AI_KEYS: &[(&str, &str, &str)] = &[
    ("anthropic", "Anthropic", "https://console.anthropic.com/settings/keys"),
    ("openrouter", "OpenRouter", "https://openrouter.ai/keys"),
    ("openai", "OpenAI", "https://platform.openai.com/api-keys"),
    ("google", "Google AI Studio", "https://aistudio.google.com/apikey"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Every key, by service id (anthropic, openrouter, pexels, pixabay, freesound). Keys of services Lara no
    /// longer uses are kept in the file untouched.
    pub keys: std::collections::BTreeMap<String, String>,
    /// The permission preset new chats start with: ask, auto-review, dont-ask, full-access or never.
    pub permission: String,
    /// What AI pictures and video are made with (OpenRouter).
    pub generation: Generation,
    /// The chat's model: a family from `claude::MODELS` (opus, sonnet, haiku, gpt, gpt-fast, gemini, gemini-fast)
    /// or a model id. Each maker's model runs on that maker's agent SDK (`claude::Runner`).
    pub claude_model: String,
    /// How hard Claude thinks: low, medium, high, xhigh or max.
    pub claude_effort: String,
}

/// The choices for AI-made pictures and video. An aspect of "auto" follows the sequence (16:9 or 9:16).
#[derive(Clone, Debug, PartialEq)]
pub struct Generation {
    pub image_model: String,
    /// low, medium, high or auto (for models that take it).
    pub image_quality: String,
    pub image_aspect: String,
    /// 1K, 2K, 4K... for models that take it; empty: the model's own.
    pub image_resolution: String,
    pub video_model: String,
    pub video_resolution: String,
    pub video_aspect: String,
    pub video_seconds: u32,
    /// The model's own sound (speech, effects, ambience), when it can make it.
    pub video_audio: bool,
}
impl Default for Generation {
    fn default() -> Generation {
        Generation {
            image_model: "openai/gpt-image-2".into(),
            image_quality: "low".into(),
            image_aspect: "auto".into(),
            image_resolution: String::new(),
            video_model: "google/veo-3.1-lite".into(),
            video_resolution: "720p".into(),
            video_aspect: "auto".into(),
            video_seconds: 4,
            video_audio: true,
        }
    }
}

impl Generation {
    pub fn json(&self) -> Value {
        json!({ "imageModel": self.image_model, "imageQuality": self.image_quality, "imageAspect": self.image_aspect, "imageResolution": self.image_resolution,
            "videoModel": self.video_model, "videoResolution": self.video_resolution, "videoAspect": self.video_aspect, "videoSeconds": self.video_seconds, "videoAudio": self.video_audio })
    }
    /// Change the fields present (an empty image resolution means the model's own).
    pub fn patch(&mut self, p: &Value) {
        let s = |k: &str| p.get(k).and_then(Value::as_str).map(str::trim).map(str::to_string);
        for (k, f) in [("imageModel", &mut self.image_model), ("imageQuality", &mut self.image_quality), ("imageAspect", &mut self.image_aspect), ("videoModel", &mut self.video_model), ("videoResolution", &mut self.video_resolution), ("videoAspect", &mut self.video_aspect)] {
            if let Some(x) = s(k).filter(|x| !x.is_empty()) {
                *f = x;
            }
        }
        if let Some(x) = s("imageResolution") {
            self.image_resolution = x;
        }
        if let Some(n) = p.get("videoSeconds").and_then(Value::as_u64) {
            self.video_seconds = n.clamp(1, 60) as u32;
        }
        if let Some(b) = p.get("videoAudio").and_then(Value::as_bool) {
            self.video_audio = b;
        }
    }
}

impl Default for Config {
    fn default() -> Config {
        Config { keys: Default::default(), permission: "ask".into(), generation: Generation::default(), claude_model: "opus".into(), claude_effort: "high".into() }
    }
}

fn config_file() -> std::path::PathBuf {
    data_dir().join("ai.json")
}

pub fn key_hint(k: &str) -> String {
    let n = k.chars().count();
    if n == 0 {
        String::new()
    } else if n <= 10 {
        "••••".to_string()
    } else {
        format!("{}…{}", k.chars().take(5).collect::<String>(), k.chars().skip(n - 4).collect::<String>())
    }
}

impl Config {
    /// The saved settings, with keys from the environment (ANTHROPIC_API_KEY, OPENROUTER_API_KEY) when none is saved.
    pub fn load() -> Config {
        let mut c = Config::default();
        if let Some(v) = std::fs::read_to_string(config_file()).ok().and_then(|t| serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok()) {
            let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::trim).filter(|x| !x.is_empty()).map(str::to_string);
            if let Some(k) = v.get("keys").and_then(Value::as_object) {
                for (id, key) in k {
                    if let Some(t) = key.as_str().map(str::trim).filter(|x| !x.is_empty()) {
                        c.keys.insert(id.clone(), t.to_string());
                    }
                }
            }
            if let Some(g) = v.get("generation") {
                c.generation.patch(g);
            }
            c.claude_model = s("claudeModel").unwrap_or(c.claude_model);
            c.claude_effort = s("claudeEffort").filter(|e| crate::claude::EFFORTS.contains(&e.as_str())).unwrap_or(c.claude_effort);
            c.permission = s("permission").filter(|p| crate::workspace::preset(p).is_some()).unwrap_or(c.permission);
        }
        for (id, var) in [("anthropic", "ANTHROPIC_API_KEY"), ("openrouter", "OPENROUTER_API_KEY"), ("openai", "OPENAI_API_KEY"), ("google", "GEMINI_API_KEY")] {
            if !c.keys.contains_key(id) {
                if let Some(k) = std::env::var(var).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty()) {
                    c.keys.insert(id.into(), k);
                }
            }
        }
        c
    }

    pub fn save(&self) -> Result<(), String> {
        let _ = std::fs::create_dir_all(data_dir());
        let v = json!({ "keys": self.keys, "permission": self.permission, "generation": self.generation.json(), "claudeModel": self.claude_model, "claudeEffort": self.claude_effort });
        std::fs::write(config_file(), serde_json::to_string_pretty(&v).unwrap_or_default()).map_err(|e| format!("Lara could not save the AI settings ({e})."))
    }

    /// What the window may see: never a key itself.
    pub fn public(&self) -> Value {
        let key = |id: &str| -> Value {
            let k = self.keys.get(id).map(String::as_str).unwrap_or("");
            json!({ "hasKey": !k.is_empty(), "keyHint": key_hint(k) })
        };
        json!({
            "permission": self.permission, "generation": self.generation.json(),
            "permissions": crate::workspace::PRESETS.iter().map(|p| json!({ "id": p.id, "name": p.name, "about": p.about })).collect::<Vec<_>>(),
            "claude": crate::claude::public(self),
            "ai": AI_KEYS.iter().map(|(id, name, url)| { let mut k = key(id); k["id"] = json!(id); k["name"] = json!(name); k["keyUrl"] = json!(url); k }).collect::<Vec<_>>(),
            "stock": STOCK_KEYS.iter().map(|(id, name, url)| { let mut k = key(id); k["id"] = json!(id); k["name"] = json!(name); k["keyUrl"] = json!(url); k }).collect::<Vec<_>>(),
        })
    }

    /// Change settings from the window: only the fields present change; an empty key keeps the old one.
    /// `keys` is `{ id: key }` for the AI and stock services; `claudeKey` goes to the service it belongs to;
    /// `clearKey` forgets one.
    pub fn patch(&mut self, p: &Value) {
        let s = |k: &str| p.get(k).and_then(Value::as_str).map(str::trim).filter(|x| !x.is_empty()).map(str::to_string);
        if let Some(o) = p.get("keys").and_then(Value::as_object) {
            for (id, key) in o {
                let known = AI_KEYS.iter().chain(STOCK_KEYS).any(|(s, _, _)| s == id);
                if let (true, Some(k)) = (known, key.as_str().map(str::trim).filter(|x| !x.is_empty())) {
                    self.keys.insert(id.clone(), k.to_string());
                }
            }
        }
        if let Some(id) = s("clearKey") {
            self.keys.remove(&id);
        }
        // Claude: any key pasted (Anthropic or OpenRouter) goes where it belongs.
        if let Some(k) = s("claudeKey") {
            self.keys.insert(crate::claude::service_of_key(&k).into(), k);
        }
        if let Some(x) = s("claudeModel") {
            self.claude_model = x;
        }
        if let Some(x) = s("claudeEffort").filter(|e| crate::claude::EFFORTS.contains(&e.as_str())) {
            self.claude_effort = x;
        }
        if let Some(g) = p.get("generation") {
            self.generation.patch(g);
        }
        // A key that is the only way to reach any model picks its maker's model, so the chat works at once.
        if crate::claude::chat_service(self).is_err() && p.get("claudeModel").is_none() {
            for (id, family) in [("anthropic", "opus"), ("openai", "gpt"), ("google", "gemini")] {
                if self.keys.get(id).is_some_and(|k| !k.trim().is_empty()) {
                    self.claude_model = family.into();
                    break;
                }
            }
        }
        if let Some(x) = s("permission").filter(|x| crate::workspace::preset(x).is_some()) {
            self.permission = x;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// What happens during a turn, as the window sees it

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The model's reasoning, as it arrives.
    Thinking(String),
    /// Its answer, as it arrives.
    Text(String),
    /// It started a call. `args` is what it asked for.
    Tool { id: String, name: String, args: Value },
    /// The call finished.
    ToolDone { id: String, ok: bool, note: String },
    /// A new round with the model begins (after tools ran).
    Round(usize),
    /// Something a helper agent did; `agent` is its id (for example "main/1").
    Agent { agent: String, inner: Box<Event> },
    /// A helper agent started or finished.
    SubStart { agent: String, task: String, role: String, background: bool },
    SubDone { agent: String, ok: bool, text: String },
    /// The agent's to-do list changed.
    Todo(Vec<Value>),
    /// A plan is ready for the person to approve.
    Plan(String),
    /// Something worth a line in the chat (older messages summarised, a background job finished).
    Notice(String),
    /// How far a long job is; each one replaces the one before.
    Progress(String),
    /// The creative director's storyboard, with a picture per beat (data URLs).
    Storyboard(Value),
    /// An AI video storyboard to open beside the chat: { id, title }.
    Board(Value),
    /// A page to open in Lara's browser window.
    OpenWeb(String),
}

impl Event {
    pub fn json(&self) -> Value {
        match self {
            Event::Thinking(t) => json!({ "kind": "thinking", "text": t }),
            Event::Text(t) => json!({ "kind": "text", "text": t }),
            Event::Tool { id, name, args } => json!({ "kind": "tool", "id": id, "name": name, "args": args, "label": tool_label(name, args) }),
            Event::ToolDone { id, ok, note } => json!({ "kind": "toolDone", "id": id, "ok": ok, "note": note }),
            Event::Round(n) => json!({ "kind": "round", "n": n }),
            Event::Agent { agent, inner } => {
                let mut v = inner.json();
                v["agent"] = json!(agent);
                v
            }
            Event::SubStart { agent, task, role, background } => json!({ "kind": "subStart", "agent": agent, "task": task, "role": role, "background": background }),
            Event::SubDone { agent, ok, text } => json!({ "kind": "subDone", "agent": agent, "ok": ok, "text": text }),
            Event::Todo(items) => json!({ "kind": "todo", "items": items }),
            Event::Plan(t) => json!({ "kind": "plan", "text": t }),
            Event::Notice(t) => json!({ "kind": "notice", "text": t }),
            Event::Progress(t) => json!({ "kind": "progress", "text": t }),
            Event::Storyboard(v) => {
                let mut o = v.clone();
                o["kind"] = json!("storyboard");
                o
            }
            Event::Board(v) => {
                let mut o = v.clone();
                o["kind"] = json!("board");
                o
            }
            Event::OpenWeb(u) => json!({ "kind": "openWeb", "url": u }),
        }
    }
}

/// A few plain words about a call, for the chat.
fn file_name(p: &str) -> String {
    p.rsplit(['/', '\\']).next().unwrap_or(p).to_string()
}

pub fn tool_label(name: &str, args: &Value) -> String {
    let cmd_title = |id: &str| lara_core::commands::find(id).map(|c| c.title.to_string()).unwrap_or_else(|| id.to_string());
    match name {
        "run_command" | "read_command" => cmd_title(args["id"].as_str().unwrap_or("?")),
        "run_commands" => {
            let steps = args["steps"].as_array().map(|a| a.iter().map(|s| cmd_title(s["id"].as_str().unwrap_or("?"))).collect::<Vec<_>>()).unwrap_or_default();
            match args["label"].as_str().filter(|l| !l.is_empty()) {
                Some(l) => format!("{l} ({} steps)", steps.len()),
                None => steps.join(", "),
            }
        }
        "find_commands" => format!("Looking for: {}", args["query"].as_str().unwrap_or("")),
        "command_info" => format!("Reading how {} works", args["id"].as_str().unwrap_or("?")),
        "list_effects" => format!("Looking through the {} effects", args["type"].as_str().unwrap_or("")),
        "project_state" => "Checking the project".into(),
        "look" => match args["time"].as_f64() {
            Some(t) => format!("Looking at the picture at {t}s"),
            None => "Looking at the picture".into(),
        },
        "delegate" => format!("Asking a helper: {}", args["task"].as_str().unwrap_or("").chars().take(70).collect::<String>()),
        "job_wait" => "Waiting for a helper to finish".into(),
        "job_list" => "Checking on helpers".into(),
        "job_cancel" => "Stopping a helper".into(),
        "todo_write" => "Updating the to-do list".into(),
        "skill" => format!("Reading the skill {}", args["name"].as_str().unwrap_or("")),
        "exit_plan_mode" => "Presenting the plan".into(),
        "see_image" => "Looking at your picture".into(),
        "motion_guide" => "Reading how to make motion graphics".into(),
        "motion_preview" => "Checking the design frame by frame".into(),
        "motion_create" => format!("Rendering the motion graphic {}", args["name"].as_str().unwrap_or("")),
        "read_file" => format!("Reading {}", short_path(args["path"].as_str().unwrap_or(""))),
        "write_file" => format!("Writing {}", short_path(args["path"].as_str().unwrap_or(""))),
        "edit_file" => format!("Editing {}", short_path(args["path"].as_str().unwrap_or(""))),
        "list_files" => "Looking through the files".into(),
        "search_files" => format!("Searching the files for \"{}\"", args["text"].as_str().unwrap_or("")),
        "shell" => format!("Running: {}", args["command"].as_str().unwrap_or("").chars().take(80).collect::<String>()),
        "import_render" => format!("Bringing {} into the edit", short_path(args["path"].as_str().unwrap_or(""))),
        "update_goal" => "Updating the goal".into(),
        "storyboard" => "Laying out the storyboard".into(),
        "build_video" => "Building the video with the specialists".into(),
        "skill_search" => format!("Looking up: {}", args["query"].as_str().unwrap_or("")),
        "skill_map" => format!("Opening the {} skill", args["skill"].as_str().unwrap_or("")),
        "skill_read" => format!("Reading {}", args["ref"].as_str().or_else(|| args["file"].as_str()).unwrap_or("a skill section")),
        "analyze_footage" => "Watching and listening to the footage".into(),
        "footage_log" => match args["media"].as_u64() { Some(m) => format!("Reading the notes on clip {m}"), None => "Reading the footage notes".into() },
        // Claude Code's own tools, when the chat runs on Claude.
        "Bash" | "PowerShell" => format!("Running: {}", args["description"].as_str().or_else(|| args["command"].as_str()).unwrap_or("").chars().take(70).collect::<String>()),
        "Read" => format!("Reading {}", file_name(args["file_path"].as_str().unwrap_or("a file"))),
        "Write" => format!("Writing {}", file_name(args["file_path"].as_str().unwrap_or("a file"))),
        "Edit" | "MultiEdit" => format!("Changing {}", file_name(args["file_path"].as_str().unwrap_or("a file"))),
        "Glob" | "Grep" => "Searching files".into(),
        "Skill" => format!("Loading the {} skill", args["skill"].as_str().or_else(|| args["name"].as_str()).unwrap_or("")),
        "Task" | "Agent" => format!("Sub-agent: {}", args["description"].as_str().unwrap_or("")),
        "TodoWrite" => "Updating the to-do list".into(),
        "ToolSearch" => "Getting tools ready".into(),
        "WebSearch" => format!("Searching the web: {}", args["query"].as_str().unwrap_or("")),
        "WebFetch" => "Reading a web page".into(),
        "timeline_inspect" => "Looking at the timeline".into(),
        "project_inspect" => "Reading the project".into(),
        "clip_inspect" => format!("Looking at clip {}", args["clip"]),
        "render_frame" => "Looking at the picture".into(),
        "import_media" => "Bringing in files".into(),
        "remove_background" => "Removing the background".into(),
        "split_sound" => "Splitting the sound".into(),
        "find_addons" => format!("Looking for an add-on: {}", args["need"].as_str().unwrap_or("")),
        "install_addon" => format!("Installing an add-on: {}", args["id"].as_str().unwrap_or("")),
        other => match crate::mcpserve::command_of(other) {
            Some(id) => cmd_title(id),
            None => other.to_string(),
        },
    }
}

fn short_path(p: &str) -> String {
    let parts: Vec<&str> = p.split(['/', '\\']).filter(|x| !x.is_empty()).collect();
    if parts.len() <= 2 { p.to_string() } else { format!("…/{}", parts[parts.len() - 2..].join("/")) }
}

/// What the model said in one round.
#[derive(Clone, Debug, Default)]
pub struct Reply {
    pub content: String,
    pub calls: Vec<Call>,
    pub finish: String,
    /// The model's thinking as the service hands it back (OpenRouter's reasoning_details, signed), sent back with
    /// the answer on the next step so the model keeps its line of thought between tool calls.
    pub reasoning: Vec<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub args: String,
}

/// One request to the model: the system text, the conversation, and the tools it may call.
#[derive(Clone, Debug, Default)]
pub struct Request {
    pub system: String,
    pub messages: Vec<Value>,
    /// OpenAI-style function specs; empty means the model may only answer in words.
    pub tools: Vec<Value>,
}

// ---------------------------------------------------------------------------------------------
// The model

/// Something that can answer: the real service, or a script in a test.
pub trait Brain {
    fn chat(&self, req: &Request, on: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<Reply, String>;
    /// Describe a picture (JPEG) and answer a question about it.
    fn describe(&self, jpeg: &[u8], question: &str, cancel: &AtomicBool) -> Result<String, String>;
    /// The brain helpers use, when it differs from this one (a faster model for the many small steps).
    fn for_helpers(&self) -> Option<std::sync::Arc<dyn Brain + Send + Sync>> {
        None
    }
    /// The model plan mode runs on, when Auto models is on (the advisor's model). None: this brain plans too.
    fn for_planning(&self) -> Option<std::sync::Arc<dyn Brain + Send + Sync>> {
        None
    }
    /// The advisor: a stronger model for the few calls that decide quality. None: ask this brain instead.
    fn for_advisor(&self) -> Option<std::sync::Arc<dyn Brain + Send + Sync>> {
        None
    }
}

/// The hands: what the editor does when the model asks.
pub trait Host {
    /// The account of the project to send with the person's message.
    fn state(&mut self) -> String;
    /// Run one command and say what it returned.
    fn run(&mut self, id: &str, params: &Value) -> Result<Value, String>;
    /// Several changes that should undo as one.
    fn begin(&mut self, label: &str);
    fn end(&mut self);
    /// The picture at a moment as JPEG bytes.
    fn frame(&mut self, at: Option<f64>) -> Result<Vec<u8>, String>;
    /// The folder the project file is in, where project skills and LARA.md instructions live.
    fn project_dir(&mut self) -> Option<std::path::PathBuf> {
        None
    }
    /// The library's files: id, name, path, kind (video/sound/picture) and length in seconds.
    fn library(&mut self) -> Vec<Value> {
        vec![]
    }
    /// The timeline as plain data (seconds, every track and clip) for scripts; see `timeline::timeline_of`.
    fn timeline(&mut self) -> Value {
        Value::Null
    }
    /// Write part of the timeline (from `from` to `to` seconds) to a small video file (an example, a preview).
    fn export_part(&mut self, _from: f64, _to: f64, _path: &std::path::Path) -> Result<(), String> {
        Err("This editor cannot write part of the timeline to a file.".into())
    }
}

/// The library of a session, as `Host::library` gives it.
pub fn library_of(s: &lara_core::Session) -> Vec<Value> {
    use lara_core::model::MediaKind;
    s.project
        .media
        .iter()
        .filter(|m| m.seq.is_none())
        .map(|m| {
            let kind = match m.kind {
                MediaKind::Video => "video",
                MediaKind::Audio => "sound",
                MediaKind::Image => "picture",
            };
            json!({ "id": m.id, "name": m.name, "path": m.path, "kind": kind, "seconds": lara_core::time::to_secs(m.duration), "fps": m.fps.num as f64 / m.fps.den.max(1) as f64, "hasAudio": m.has_audio, "hasVideo": m.has_video })
        })
        .collect()
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len() / 3 * 4 + 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Rules about what the model may do on its own

/// Commands that would throw the open project away or cannot be taken back.
const PERSON_ONLY: &[&str] = &[
    "project.new", "file.close", "file.close-project", "file.close-all-projects", "file.close-all-other-projects", "file.revert", "file.recover", "file.discard-recovery",
    "file.open-sample-project", "file.new-project-from-template", "history.clear",
];

/// Commands that change Lara itself rather than the project: its preferences and keyboard shortcuts. The AI (the
/// chat, or any AI client connected through Lara's MCP server) works on the video only, the way an AI connected to a
/// professional editor edits documents and does not reconfigure the application. Reading them is fine.
pub fn changes_lara(id: &str) -> bool {
    matches!(id, "settings.set" | "settings.reset")
        || (id.starts_with("shortcut.") && !matches!(id, "shortcut.list" | "shortcut.get" | "shortcut.conflicts" | "shortcut.for-key" | "shortcut.resolve" | "shortcut.presets" | "shortcut.export" | "shortcut.audit"))
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(|t| t.trim().trim_end_matches('%').parse().ok()))
}

/// Why a call is not allowed, in words for the model.
pub fn refused(id: &str, params: &Value) -> Option<String> {
    if changes_lara(id) {
        return Some(format!("{id} would change Lara itself (its preferences or keyboard shortcuts), not the project. An AI working on the video cannot do that; the person can, in Lara's own menus. Tell them."));
    }
    if PERSON_ONLY.contains(&id) {
        return Some(format!("{id} would replace the open project or cannot be undone, so only the person can do it, from the File menu. Tell them."));
    }
    // The colour page stops a slider at its end. A model that asked for "-8 saturation" meant a change, not the end.
    if id == "grade.set" {
        if let (Some(gp), Some(v)) = (params["key"].as_str().and_then(lara_core::grade::param), number(&params["value"])) {
            if v < gp.min || v > gp.max {
                return Some(format!("{} goes from {} to {}, and {} leaves the picture unchanged. The value is absolute, not a change. Nothing was set.", gp.key, gp.min, gp.max, gp.default));
            }
        }
    }
    if id.starts_with("file.save") || id.starts_with("file.export") || id.starts_with("exchange.export") || id.starts_with("export.") || id.contains("render") {
        if let Some(p) = params["path"].as_str().or_else(|| params["folder"].as_str()) {
            if std::path::Path::new(p).exists() {
                return Some(format!("{p} already exists. Lara's helper never overwrites a file; pick a new name or ask the person."));
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Running the model's calls

pub(crate) fn parse_args(text: &str) -> Result<Value, String> {
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str::<Value>(text).map_err(|e| {
        if e.is_eof() {
            format!("Your call was cut off before it ended: the answer reached its length limit ({} characters of arguments arrived). Nothing was written. Write big files in parts of at most about 300 lines: several smaller files (one per scene), or write_file the first part and add the rest with edit_file.", text.len())
        } else {
            format!("The arguments were not valid JSON ({e}). Send a JSON object.")
        }
    })
}

/// Models sometimes send an object as a string; accept both.
pub(crate) fn object(v: &Value) -> Value {
    match v {
        Value::String(s) => serde_json::from_str(s).unwrap_or(json!({})),
        Value::Null => json!({}),
        other => other.clone(),
    }
}

/// "clip 7", "#7" and "7" all mean the number 7.
fn as_id(v: &Value) -> Option<Value> {
    match v {
        Value::Number(_) => Some(v.clone()),
        Value::String(t) => {
            let digits: String = t.trim().trim_start_matches(|c: char| c.is_alphabetic() || c == '#' || c == ' ' || c == '_' || c == '=' || c == ':').to_string();
            let named = t.trim().chars().next().map_or(false, |c| c.is_alphabetic() || c == '#');
            if (named || digits == t.trim()) && !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                digits.parse::<u64>().ok().map(|n| json!(n))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Models copy ids the way they were written to them. Where a command expects an id, turn what they sent into one.
pub(crate) fn tidy_params(id: &str, params: &Value) -> Value {
    let mut out = params.clone();
    let Some(cmd) = lara_core::commands::find(id) else { return out };
    // `clips` for a command that takes one `clip` (and the other way round) is what the model meant: one is the
    // other. Without this, grade.inspect quietly read the selected clip instead of the one asked about.
    let has = |n: &str| cmd.params.iter().any(|p| p.name == n);
    if let Some(o) = out.as_object_mut() {
        if !has("clips") && has("clip") && !o.contains_key("clip") {
            if let Some(v) = o.remove("clips") {
                o.insert("clip".into(), v.as_array().and_then(|a| a.first().cloned()).unwrap_or(v));
            }
        }
        if !has("clip") && has("clips") && !o.contains_key("clips") {
            if let Some(v) = o.remove("clip") {
                o.insert("clips".into(), if v.is_array() { v } else { json!([v]) });
            }
        }
    }
    for p in cmd.params {
        let Some(v) = out.get(p.name).cloned() else { continue };
        let fixed = match p.kind {
            "clip" | "track" | "media" | "marker" => as_id(&v),
            "clips" => match &v {
                Value::Array(a) => Some(json!(a.iter().filter_map(as_id).collect::<Vec<_>>())),
                one => as_id(one).map(|n| json!([n])),
            },
            "number" | "seconds" => v.as_str().and_then(|t| t.trim().trim_end_matches('s').trim().parse::<f64>().ok()).map(|n| json!(n)),
            "bool" => v.as_str().and_then(|t| match t.trim().to_lowercase().as_str() { "true" | "yes" | "on" => Some(json!(true)), "false" | "no" | "off" => Some(json!(false)), _ => None }),
            _ => None,
        };
        if let Some(f) = fixed {
            out[p.name] = f;
        }
    }
    out
}

/// A hint for the model about what a failure usually means.
pub(crate) fn hint(error: &str) -> Option<&'static str> {
    if error.contains("Select a clip first") {
        Some("That command acts on clips. Pass them in `clips` (numbers from the project state) or select them first with edit.select.")
    } else if error.contains("This needs") {
        Some("A required parameter is missing. See how_it_works for the exact names.")
    } else {
        None
    }
}

/// A command the model asked for: as run_one, but a setting the command does not have is refused with the settings
/// it does have, so the model never takes an ignored setting for a completed edit.
pub(crate) fn run_asked(host: &mut dyn Host, id: &str, params: &Value) -> Result<Value, String> {
    let tidy = tidy_params(id, params);
    if let (Some(cmd), Some(o)) = (lara_core::commands::find(id), tidy.as_object()) {
        let unknown: Vec<&String> = o.keys().filter(|k| !cmd.params.iter().any(|p| p.name == k.as_str())).collect();
        if !unknown.is_empty() {
            let names: Vec<&str> = cmd.params.iter().filter(|p| !p.help.starts_with("Filled in by Lara")).map(|p| p.name).collect();
            return Err(format!("{id} has no setting called {}. Its settings are: {}.", unknown.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(", "), if names.is_empty() { "none".to_string() } else { names.join(", ") }));
        }
    }
    run_one(host, id, params)
}

pub(crate) fn run_one(host: &mut dyn Host, id: &str, params: &Value) -> Result<Value, String> {
    if let Some(why) = refused(id, params) {
        return Err(why);
    }
    if lara_core::commands::find(id).is_none() {
        return Err(format!("There is no command called \"{id}\". {}", know::command_info(id)));
    }
    host.run(id, &tidy_params(id, params)).map_err(|e| match hint(&e) {
        Some(h) => format!("{e} ({h})"),
        None => e,
    })
}

// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn ids_written_as_words_are_understood() {
        let p = tidy_params("clip.split", &json!({"at": "4s", "clips": ["clip 7", "#9", 11, "12"]}));
        assert_eq!(p["clips"], json!([7, 9, 11, 12]));
        assert_eq!(p["at"], json!(4.0));
        let p = tidy_params("grade.set", &json!({"clips": "clip 7", "key": "temperature", "value": "20"}));
        assert_eq!(p["clips"], json!([7]));
        assert_eq!(p["value"], json!(20.0));
        // Text stays text, even when it looks like a number.
        let p = tidy_params("text.add", &json!({"text": "2024", "track": "track 3"}));
        assert_eq!(p["text"], json!("2024"));
        assert_eq!(p["track"], json!(3));
        assert!(hint("Select a clip first.").is_some());
    }

    #[test]
    fn colour_values_outside_their_range_are_refused_with_the_range() {
        let e = refused("grade.set", &json!({"key": "saturation", "value": -8})).unwrap();
        assert!(e.contains("from 0 to 200") && e.contains("100 leaves"), "{e}");
        assert!(refused("grade.set", &json!({"key": "saturation", "value": "92"})).is_none());
        assert!(refused("grade.set", &json!({"key": "contrast", "value": -8})).is_none());
    }

    /// An AI works on the project, not on Lara: preferences and shortcuts cannot be changed through the tools (the
    /// chat's or any MCP client's), but can be read.
    #[test]
    fn ai_cannot_change_lara_itself() {
        for id in ["settings.set", "settings.reset", "shortcut.set", "shortcut.clear", "shortcut.load-preset", "shortcut.import", "shortcut.delete-preset"] {
            assert!(refused(id, &json!({})).is_some_and(|r| r.contains("Lara itself")), "{id}");
        }
        for id in ["settings.get", "shortcut.list", "shortcut.for-key", "clip.split", "grade.set"] {
            assert!(refused(id, &json!({})).is_none(), "{id}");
        }
    }

    #[test]
    fn existing_files_are_never_overwritten() {
        let f = std::env::temp_dir().join("lara_ai_exists.aaf");
        std::fs::write(&f, b"x").unwrap();
        let r = refused("exchange.export-aaf", &json!({ "path": f.to_string_lossy() }));
        assert!(r.unwrap().contains("never overwrites"));
        assert!(refused("exchange.export-aaf", &json!({ "path": "C:/nope/never.aaf" })).is_none());
        assert!(refused("clip.split", &json!({})).is_none());
        let _ = std::fs::remove_file(&f);
    }
}
