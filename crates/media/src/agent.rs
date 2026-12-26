//! Lara's agent harness, built on the design of DeepSeek Harness (dsh).
//!
//! The same ideas, in Lara's own Rust:
//! - **Everything is a plugin.** Tools, prompt sections, live context, policy checks and slash commands all come
//!   from `Plugin`s mounted on a `Harness`. Lara's editing tools are one plugin among many; a new capability is a
//!   new plugin, never a change to the loop (`Harness::with`).
//! - **The session log is the memory.** Every turn, step, message and tool result is appended to a durable,
//!   append-only JSONL log (`Log`). What the model sees is projected from it (`Log::messages`), so a chat can be
//!   closed, reopened, continued and compacted.
//! - **Turns and steps.** A turn is one request from the person; a step is one model request plus the tools it
//!   calls. A turn ends when the model answers without calling tools and nothing is owed (no background job
//!   still running).
//! - **Compaction.** When the history nears the model's budget, older turns are condensed into a summary that is
//!   logged too; `/compact` does it on demand. Old long tool results are trimmed in the projection.
//! - **Parallelism.** Tool calls that do not change the project run at the same time; edits run one by one, in the
//!   order the model asked for them. Helper agents (`delegate`) run in parallel and can run in the background as
//!   jobs (`job_wait`, `job_list`, `job_cancel`), with a notice when they finish.
//! - **Subagents** get their own logged session, a role (explorer: look and report; editor: may change the
//!   project) and a depth limit. Their edits land inside the main turn's single undo step.
//! - **Skills** are folders with a `SKILL.md` (front matter `name` and `description`), discovered from Lara's
//!   settings folder, the project's `.lara/skills` folder and the skills that ship with Lara. The catalogue is in
//!   the prompt; the `skill` tool loads one; `/name` runs one directly.
//! - **To-do list, plan mode and goal** are plugins with their own logged state, and **guards** watch for a model
//!   stuck repeating itself.

use crate::ai::{self, Brain, Event, Host};
use lara_core::ai as know;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub type SharedHost = Arc<Mutex<dyn Host + Send>>;
pub type SharedBrain = Arc<dyn Brain + Send + Sync>;
pub type Emit = Arc<dyn Fn(Event) + Send + Sync>;
/// Asks the person something (may Lara run this command?) and waits for the answer.
pub type Ask = Arc<dyn Fn(crate::workspace::Question) -> crate::workspace::Approval + Send + Sync>;

/// An `Ask` that answers the same every time (for tests and runs with no one to ask).
pub fn always(a: crate::workspace::Approval) -> Ask {
    Arc::new(move |_| a)
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub(crate) fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// The editor, held for one piece of work (for plugins in other files).
pub fn lock_host(h: &SharedHost) -> MutexGuard<'_, dyn Host + Send + 'static> {
    lock(h)
}

pub fn lock_log(m: &Mutex<Log>) -> MutexGuard<'_, Log> {
    lock(m)
}

pub fn lock_str(m: &Mutex<String>) -> String {
    lock(m).clone()
}

pub fn lock_set(m: &Mutex<std::collections::HashSet<String>>) -> MutexGuard<'_, std::collections::HashSet<String>> {
    lock(m)
}

/// A number no other call in this run has had, for temporary and output file names.
pub fn unique() -> u64 {
    static N: AtomicU64 = AtomicU64::new(0);
    now_ms() * 1000 + N.fetch_add(1, Ordering::SeqCst) % 1000
}

fn cut(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

// =============================================================================================
// The session log: the durable memory

/// One conversation, as an append-only list of events. The first event is the header.
#[derive(Clone, Debug)]
pub struct Log {
    pub id: String,
    pub events: Vec<Value>,
    file: Option<PathBuf>,
}

fn file_name(id: &str) -> String {
    format!("{}.jsonl", id.replace(['/', '\\', ':'], "~"))
}

const SUMMARY_HEAD: &str = "This conversation is being continued after it grew too long. The summary below covers the earlier part of it.\n\n";
/// Follows the summary: continue the work without a recap or a restart.
const CONTINUE: &str = "\n\nContinue from where the work left off, without asking the person further questions. Do not recap and do not start the job over: the steps after this summary are the most recent ones, and what they show done is done.";
/// Notes from Lara (live notes, checkpoints, finished helpers) are system reminders attached to the newest message,
/// never separate messages, which would read as a new request.
pub const REMINDER_OPEN: &str = "<system-reminder>\n";

pub fn reminder(text: &str) -> String {
    format!("{REMINDER_OPEN}{}\n</system-reminder>", text.trim_end())
}

/// Attach a reminder to the newest message when that is the person's message or a tool result; otherwise it goes
/// alone in a message of its own.
pub fn attach_reminder(out: &mut Vec<Value>, text: &str) {
    let note = reminder(text);
    if let Some(m) = out.last_mut().filter(|m| matches!(m["role"].as_str(), Some("user") | Some("tool"))) {
        match &mut m["content"] {
            Value::String(c) => {
                c.push_str("\n\n");
                c.push_str(&note);
                return;
            }
            Value::Array(parts) => {
                parts.push(json!({ "type": "text", "text": note }));
                return;
            }
            _ => {}
        }
    }
    out.push(json!({ "role": "user", "content": note }));
}
/// The head of the message that loads the skills picked for a request into the conversation.
pub const SKILLS_HEAD: &str = "[Skills loaded by Lara for this request; not from the person]\n";

impl Log {
    /// A new log, saved in `dir` when given (otherwise kept in memory only).
    pub fn new(dir: Option<&Path>, id: &str, parent: Option<&str>) -> Log {
        let mut l = Log { id: id.to_string(), events: vec![], file: dir.map(|d| d.join(file_name(id))) };
        l.push(json!({ "t": "session", "id": id, "parent": parent, "created": now_ms() }));
        l
    }

    pub fn open(dir: &Path, id: &str) -> Result<Log, String> {
        let file = dir.join(file_name(id));
        let text = std::fs::read_to_string(&file).map_err(|e| format!("Lara could not open that chat ({e})."))?;
        let events: Vec<Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        if events.first().map(|h| h["t"] != "session").unwrap_or(true) {
            return Err("That chat file is damaged.".into());
        }
        Ok(Log { id: id.to_string(), events, file: Some(file) })
    }

    /// Add an event; it is written to disk straight away.
    pub fn push(&mut self, mut ev: Value) {
        ev["at"] = json!(now_ms());
        if let Some(f) = &self.file {
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
                let _ = writeln!(out, "{ev}");
            }
        }
        self.events.push(ev);
    }

    pub fn parent(&self) -> Option<String> {
        self.events.first().and_then(|h| h["parent"].as_str()).map(str::to_string)
    }

    /// The chat's name: the first thing the person asked.
    pub fn title(&self) -> String {
        self.events.iter().find(|e| e["t"] == "user").and_then(|e| e.get("shown").unwrap_or(&e["text"]).as_str()).map(|t| cut(t.lines().next().unwrap_or(""), 60)).unwrap_or_else(|| "New chat".into())
    }

    fn latest(&self, t: &str) -> Option<&Value> {
        self.events.iter().rev().find(|e| e["t"] == t)
    }

    pub fn todo(&self) -> Vec<Value> {
        self.latest("todo").and_then(|e| e["items"].as_array().cloned()).unwrap_or_default()
    }

    pub fn goal(&self) -> Option<Value> {
        self.latest("goal").map(|e| e["goal"].clone()).filter(|g| !g.is_null())
    }

    /// Whether the coding tools are open for the current request: the gate passed it as video work that needs code.
    pub fn coding_allowed(&self) -> bool {
        self.latest("gate").map(|g| g["allow"] == true && g["coding"] == true).unwrap_or(false)
    }

    /// The permission preset this chat switched to, if it did.
    pub fn permission(&self) -> Option<String> {
        self.latest("permission").and_then(|e| e["preset"].as_str()).map(str::to_string)
    }

    /// The kept-back tools this agent has loaded so far.
    pub fn loaded_tools(&self) -> std::collections::HashSet<String> {
        self.events.iter().filter(|e| e["t"] == "tools_loaded").flat_map(|e| e["names"].as_array().cloned().unwrap_or_default()).filter_map(|n| n.as_str().map(str::to_string)).collect()
    }

    pub fn plan_mode(&self) -> bool {
        self.latest("plan").and_then(|e| e["on"].as_bool()).unwrap_or(false)
    }

    /// The calls made since the current turn started, as (name, arguments).
    pub fn turn_calls(&self) -> Vec<(String, String)> {
        let start = self.events.iter().rposition(|e| e["t"] == "turn" && e["phase"] == "start").unwrap_or(0);
        self.events[start..].iter().filter(|e| e["t"] == "assistant").flat_map(|e| e["calls"].as_array().cloned().unwrap_or_default()).map(|c| (c["name"].as_str().unwrap_or("").to_string(), c["args"].as_str().unwrap_or("").to_string())).collect()
    }

    fn compaction(&self) -> Option<(usize, String)> {
        self.latest("compaction").map(|e| (e["upto"].as_u64().unwrap_or(0) as usize, e["summary"].as_str().unwrap_or("").to_string()))
    }

    /// The conversation cut into blocks the model can fold: a message from the person (or a note), or one model
    /// step with its tool results. Each is (number, first event, last event).
    pub fn blocks(&self) -> Vec<(usize, usize, usize)> {
        let start = self.compaction().map(|c| c.0).unwrap_or(0).max(1);
        let mut out: Vec<(usize, usize, usize)> = vec![];
        for (i, e) in self.events.iter().enumerate().skip(start) {
            match e["t"].as_str().unwrap_or("") {
                "user" | "context" | "assistant" => out.push((out.len() + 1, i, i)),
                _ => {
                    if let Some(b) = out.last_mut() {
                        b.2 = i;
                    }
                }
            }
        }
        out
    }

    /// The folds in force: (id, first event, last event, summary). A later "unfold" lifts one.
    pub fn folds(&self) -> Vec<(String, usize, usize, String)> {
        let start = self.compaction().map(|c| c.0).unwrap_or(0);
        let lifted: std::collections::HashSet<&str> = self.events.iter().filter(|e| e["t"] == "unfold").filter_map(|e| e["id"].as_str()).collect();
        self.events
            .iter()
            .filter(|e| e["t"] == "fold")
            .filter_map(|e| Some((e["id"].as_str()?.to_string(), e["from"].as_u64()? as usize, e["to"].as_u64()? as usize, e["summary"].as_str().unwrap_or("").to_string())))
            .filter(|f| !lifted.contains(f.0.as_str()) && f.1 >= start)
            .collect()
    }

    /// What the model sees: the conversation projected from the log.
    /// - After a compaction, the summary stands in for everything before its cut.
    /// - Only the latest message from the person carries the live account of the project.
    /// - Long tool results from earlier requests are trimmed.
    /// - A step that was cut off (Lara closed mid-step) gets its missing tool results filled in.
    pub fn messages(&self) -> Vec<Value> {
        let (start, summary) = self.compaction().unwrap_or((0, String::new()));
        let mut out = vec![];
        if !summary.is_empty() {
            // A summary made in the middle of a request keeps that request word for word.
            let request = self.latest("compaction").and_then(|e| e["request"].as_str().map(str::to_string)).filter(|r| !r.is_empty());
            let request = request.map(|r| format!("\n\nThe person's request in progress, word for word:\n{r}")).unwrap_or_default();
            out.push(json!({ "role": "user", "content": format!("{SUMMARY_HEAD}{summary}{request}{CONTINUE}") }));
            // Skills loaded before the summary come back after it.
            for e in self.events[..start.min(self.events.len())].iter().filter(|e| e["t"] == "skills_full") {
                if let Some(t) = e["text"].as_str().filter(|t| !t.is_empty()) {
                    out.push(json!({ "role": "user", "content": format!("{SKILLS_HEAD}{t}") }));
                }
            }
        }
        let mut owed: Vec<String> = vec![];
        let settle = |out: &mut Vec<Value>, owed: &mut Vec<String>| {
            for id in owed.drain(..) {
                out.push(json!({ "role": "tool", "tool_call_id": id, "content": "{\"ok\":false,\"error\":\"No result: this step was interrupted.\"}" }));
            }
        };
        // A note logged while a step's tool results are still coming in (a loop warning made before the calls ran)
        // waits until the last of them: a tool call's results must follow it directly, and filling them in early
        // would send each result twice, which the services refuse.
        let mut held: Vec<String> = vec![];
        let flush = |out: &mut Vec<Value>, held: &mut Vec<String>| {
            for n in held.drain(..) {
                attach_reminder(out, &n);
            }
        };
        let folds = self.folds();
        for (i, e) in self.events.iter().enumerate().skip(start.max(1)) {
            // A folded stretch is one short summary in place of its messages; the messages stay in the log.
            if let Some(f) = folds.iter().find(|f| i >= f.1 && i <= f.2) {
                if i == f.1 {
                    settle(&mut out, &mut owed);
                    flush(&mut out, &mut held);
                    out.push(json!({ "role": "user", "content": format!("[Folded by Lara ({}): earlier steps, summarised. unfold {} brings back the exact messages.]
{}", f.0, f.0, f.3) }));
                }
                continue;
            }
            let t = e["t"].as_str().unwrap_or("");
            if !owed.is_empty() && matches!(t, "context" | "live") {
                let text = e["text"].as_str().unwrap_or("");
                held.push(if t == "context" { format!("Note from Lara, not from the person:\n{text}") } else { text.to_string() });
                continue;
            }
            if matches!(t, "user" | "assistant") {
                settle(&mut out, &mut owed);
                flush(&mut out, &mut held);
            }
            // Nothing earlier is ever rewritten (no state taken off an older message, no older result shortened): the
            // services reuse the unchanged beginning of a request from their cache, so a rewrite would make every
            // step pay full price for the whole conversation again. Size is kept down by summarising, not trimming.
            match t {
                "user" => {
                    let text = e["text"].as_str().unwrap_or("");
                    let content = match e["state"].as_str() {
                        Some(state) => format!("{text}{}{state}", know::STATE_MARK),
                        None => text.to_string(),
                    };
                    out.push(json!({ "role": "user", "content": content }));
                }
                // The skills picked for a request join the conversation when they are loaded, so the
                // instructions stay the same from request to request.
                "skills_full" => {
                    if let Some(t) = e["text"].as_str().filter(|t| !t.is_empty()) {
                        out.push(json!({ "role": "user", "content": format!("{SKILLS_HEAD}{t}") }));
                    }
                }
                "context" => attach_reminder(&mut out, &format!("Note from Lara, not from the person:\n{}", e["text"].as_str().unwrap_or(""))),
                "live" => attach_reminder(&mut out, e["text"].as_str().unwrap_or("")),
                "assistant" => {
                    let calls = e["calls"].as_array().cloned().unwrap_or_default();
                    let content = e["content"].as_str().filter(|c| !c.is_empty());
                    let mut m = json!({ "role": "assistant", "content": content });
                    // The model's own thinking goes back with its answer, so it keeps its line of thought.
                    if e["reasoning"].is_array() {
                        m["reasoning_details"] = e["reasoning"].clone();
                    }
                    if !calls.is_empty() {
                        m["tool_calls"] = json!(calls.iter().map(|c| json!({ "id": c["id"], "type": "function", "function": { "name": c["name"], "arguments": c["args"] } })).collect::<Vec<_>>());
                        owed = calls.iter().filter_map(|c| c["id"].as_str().map(str::to_string)).collect();
                    }
                    out.push(m);
                }
                "tool" => {
                    let id = e["id"].as_str().unwrap_or("");
                    owed.retain(|x| x != id);
                    let content = e["out"].as_str().unwrap_or("").to_string();
                    out.push(json!({ "role": "tool", "tool_call_id": id, "content": content }));
                    if owed.is_empty() {
                        flush(&mut out, &mut held);
                    }
                }
                _ => {}
            }
        }
        settle(&mut out, &mut owed);
        flush(&mut out, &mut held);
        out
    }

    /// A rough count of the tokens the projected history takes.
    pub fn tokens(&self) -> usize {
        self.messages().iter().map(|m| m.to_string().len()).sum::<usize>() / 4
    }

    /// The chat as the window shows it: the person's messages and Lara's answers with their steps.
    pub fn transcript(&self) -> Vec<Value> {
        let mut out: Vec<Value> = vec![];
        let mut results = std::collections::HashMap::new();
        for e in &self.events {
            if e["t"] == "tool" {
                results.insert(e["id"].as_str().unwrap_or("").to_string(), e.clone());
            }
        }
        let lara = |out: &mut Vec<Value>| -> usize {
            if out.last().map(|m| m["me"] == false).unwrap_or(false) {
                out.len() - 1
            } else {
                out.push(json!({ "me": false, "segs": [] }));
                out.len() - 1
            }
        };
        for e in &self.events {
            match e["t"].as_str().unwrap_or("") {
                "user" => out.push(json!({ "me": true, "text": e.get("shown").unwrap_or(&e["text"]), "files": e["files"] })),
                "command" => {
                    out.push(json!({ "me": true, "text": e["text"] }));
                    out.push(json!({ "me": false, "segs": [{ "t": "text", "text": e["reply"] }] }));
                }
                "assistant" => {
                    let i = lara(&mut out);
                    let segs = out[i]["segs"].as_array_mut().unwrap();
                    if let Some(c) = e["content"].as_str().filter(|c| !c.trim().is_empty()) {
                        segs.push(json!({ "t": "text", "text": c }));
                    }
                    for c in e["calls"].as_array().into_iter().flatten() {
                        let id = c["id"].as_str().unwrap_or("");
                        let args = ai::parse_args(c["args"].as_str().unwrap_or("")).unwrap_or(json!({}));
                        let (state, note) = match results.get(id) {
                            Some(r) if r["ok"] == true => ("ok", String::new()),
                            Some(r) => ("bad", r["note"].as_str().unwrap_or("").to_string()),
                            None => ("bad", "Did not finish.".to_string()),
                        };
                        segs.push(json!({ "t": "tool", "id": id, "label": ai::tool_label(c["name"].as_str().unwrap_or(""), &args), "state": state, "note": note }));
                    }
                }
                "aiboard" => {
                    let i = lara(&mut out);
                    out[i]["segs"].as_array_mut().unwrap().push(json!({ "t": "aiboard", "id": e["id"], "title": e["title"] }));
                }
                "storyboard" => {
                    let i = lara(&mut out);
                    out[i]["segs"].as_array_mut().unwrap().push(json!({ "t": "storyboard", "board": e["board"], "pictures": e["pictures"], "mode": e["mode"] }));
                }
                "plan_proposed" => {
                    let i = lara(&mut out);
                    out[i]["segs"].as_array_mut().unwrap().push(json!({ "t": "plan", "text": e["plan"] }));
                }
                "notice" => {
                    let i = lara(&mut out);
                    out[i]["segs"].as_array_mut().unwrap().push(json!({ "t": "notice", "text": e["text"] }));
                }
                "turn" if e["phase"] == "end" => {
                    if let Some(err) = e["error"].as_str().filter(|x| *x != "Stopped.") {
                        let i = lara(&mut out);
                        out[i]["error"] = json!(err);
                    }
                }
                _ => {}
            }
        }
        out
    }
}

/// The saved chats in a folder, newest first. Helper agents' logs are left out.
pub fn list_sessions(dir: &Path) -> Vec<Value> {
    let mut out = vec![];
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = f.path();
        if p.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        let mut lines = text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok());
        let Some(head) = lines.next() else { continue };
        if head["t"] != "session" || !head["parent"].is_null() {
            continue;
        }
        let rest: Vec<Value> = lines.collect();
        let asks = rest.iter().filter(|e| e["t"] == "user" || e["t"] == "command").count();
        if asks == 0 {
            continue;
        }
        let title = rest.iter().find(|e| e["t"] == "user").or_else(|| rest.iter().find(|e| e["t"] == "command")).and_then(|e| e["text"].as_str()).map(|t| cut(t.lines().next().unwrap_or(""), 60)).unwrap_or_default();
        let updated = rest.last().and_then(|e| e["at"].as_u64()).unwrap_or(0);
        out.push(json!({ "id": head["id"], "title": title, "updated": updated, "asks": asks }));
    }
    out.sort_by(|a, b| b["updated"].as_u64().cmp(&a["updated"].as_u64()));
    out
}

// =============================================================================================
// Plugins: everything the agent can do comes from one

/// How a tool may be run alongside others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Does not change the project: runs in parallel with other such calls.
    Read,
    /// Changes the project: runs alone, in the order asked.
    Edit,
    /// Starts helper agents: runs in parallel.
    Agent,
}

#[derive(Clone, Debug)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    /// JSON Schema of the arguments.
    pub params: Value,
    pub kind: Kind,
    /// The longest a call may take; past it the model is told it timed out (the guard's time limit).
    pub timeout: Option<Duration>,
    /// Listed by name only until loaded (load_tools, or the first call to it), so the many tools Lara has do
    /// not all ride along on every request.
    pub deferred: bool,
}

impl ToolDef {
    pub fn new(name: &str, description: &str, params: Value, kind: Kind) -> ToolDef {
        ToolDef { name: name.into(), description: description.into(), params, kind, timeout: None, deferred: false }
    }
    /// Declare a time limit for calls to this tool.
    pub fn limit(mut self, d: Duration) -> ToolDef {
        self.timeout = Some(d);
        self
    }
    /// Keep this tool out of requests until it is needed.
    pub fn deferred(mut self) -> ToolDef {
        self.deferred = true;
        self
    }
}

/// What a tool hands back. `stop` ends the turn after this step, with these words.
#[derive(Clone, Debug)]
pub struct Out {
    pub ok: bool,
    pub value: Value,
    pub stop: Option<String>,
}

impl Out {
    pub fn ok(value: Value) -> Out {
        Out { ok: true, value, stop: None }
    }
    pub fn fail(message: impl Into<String>) -> Out {
        Out { ok: false, value: json!({ "ok": false, "error": message.into() }), stop: None }
    }
}

/// What an agent may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Main,
    /// Looks and reports; cannot change the project.
    Explorer,
    /// May change the project.
    Editor,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Role::Main => "main",
            Role::Explorer => "explorer",
            Role::Editor => "editor",
        }
    }
    pub fn may(self, k: Kind) -> bool {
        !(self == Role::Explorer && k == Kind::Edit)
    }
}

/// One agent: the main one the person talks to, or a helper it started.
pub struct Agent {
    pub id: String,
    pub depth: usize,
    pub role: Role,
    pub log: Mutex<Log>,
}

impl Agent {
    pub fn new(log: Log) -> Arc<Agent> {
        Arc::new(Agent { id: log.id.clone(), depth: 0, role: Role::Main, log: Mutex::new(log) })
    }
}

/// What a plugin may read while the prompt and tools are put together.
pub struct View<'a> {
    pub agent: &'a Agent,
    pub log: &'a Log,
    pub project_dir: Option<&'a Path>,
    pub harness: &'a Harness,
}

/// The live parts of a turn: the model, the editor, the stop button and the window.
#[derive(Clone)]
pub struct Rt {
    pub brain: SharedBrain,
    pub host: SharedHost,
    pub cancel: Arc<AtomicBool>,
    pub emit: Emit,
    pub ask: Ask,
}

/// What a plugin gets when one of its tools or commands runs.
pub struct Cx<'a> {
    pub harness: &'a Arc<Harness>,
    pub agent: &'a Arc<Agent>,
    pub rt: &'a Rt,
    pub project_dir: Option<&'a Path>,
}

/// A slash command's outcome: words for the person, a message to send to the model (checked by the purpose
/// gate like anything the person types), or Lara's own follow-up to work already under way (an approved plan
/// or storyboard), which is not checked again.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Reply(String),
    Send(String),
    Continue(String),
}

/// A capability. Every method has a default, so a plugin implements only what it adds.
pub trait Plugin: Send + Sync {
    fn name(&self) -> &str;
    /// Tools the model may call.
    fn tools(&self, _v: &View) -> Vec<ToolDef> {
        vec![]
    }
    /// A stable section of the system prompt.
    fn prompt(&self, _v: &View) -> Option<String> {
        None
    }
    /// Live facts for this step (the to-do list, the goal).
    fn context(&self, _v: &View) -> Option<String> {
        None
    }
    /// Run one of this plugin's tools. `None` means it is not this plugin's.
    fn call(&self, _name: &str, _args: &Value, _cx: &Cx) -> Option<Out> {
        None
    }
    /// Refuse a call before it runs (any plugin's tool), with the reason for the model.
    fn check(&self, _name: &str, _args: &Value, _kind: Kind, _v: &View) -> Option<String> {
        None
    }
    /// Look at or amend a result after it ran.
    fn after(&self, _name: &str, _args: &Value, _out: &mut Out, _v: &View) {}
    /// The model is about to end its turn: something still owed (a check not run), said to it once per turn.
    fn before_end(&self, _v: &View) -> Option<String> {
        None
    }
    /// A slash command typed by the person (`name` without the slash).
    fn command(&self, _name: &str, _rest: &str, _cx: &Cx) -> Option<Command> {
        None
    }
    /// Lines for /help: (command, what it does).
    fn help(&self) -> Vec<(String, String)> {
        vec![]
    }
}

pub struct Limits {
    /// A checkpoint for the main agent (it summarises and carries on; it is never stopped there) and the most a
    /// helper's step budget may be.
    pub max_steps: usize,
    /// The main agent's real ceiling: a runaway guard far beyond any real job, so a long film never stops part way.
    pub hard_steps: usize,
    /// Condense older turns when the history passes this many tokens.
    pub compact_tokens: usize,
    /// How many tools or helpers run at the same time.
    pub parallel: usize,
    /// How deep helpers may start helpers.
    pub max_depth: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        // A whole edit from raw footage takes many steps; compaction keeps long turns within the model's memory.
        Limits { max_steps: 150, hard_steps: 3000, compact_tokens: 100_000, parallel: 4, max_depth: 3 }
    }
}

// =============================================================================================
// The harness

pub struct Harness {
    pub plugins: Vec<Arc<dyn Plugin>>,
    pub limits: Limits,
    /// Lara's settings folder: saved chats (`sessions/`), skills (`skills/`) and LARA.md live here.
    pub home: Option<PathBuf>,
    /// The permission preset new chats start with (see `workspace::PRESETS`); a chat can switch with /permission.
    pub permission: Mutex<String>,
}

impl Harness {
    /// A harness with no plugins at all.
    pub fn bare(home: Option<PathBuf>) -> Harness {
        Harness { plugins: vec![], limits: Limits::default(), home, permission: Mutex::new("ask".into()) }
    }

    /// What Lara's chat on Claude uses besides the SDK's own harness: Lara's media tools (served to Claude through
    /// Lara's MCP server and to the panel buttons), plan mode, and the chat's permission and workspace commands.
    pub fn standard(home: Option<PathBuf>) -> Harness {
        Harness::bare(home)
            .with(PlanMode)
            .with(crate::workspace::Workspace)
            .with(crate::motion::MotionGraphics)
            .with(crate::insight::Footage)
            .with(crate::breakdown::Breakdown)
            .with(crate::stock::Stock)
            .with(crate::relight::Relight)
            .with(crate::addon_jobs::AddonJobs)
            .with(crate::genai::AiMedia)
            .with(crate::aiboard::AiBoard)
            .with(crate::styles::StyleLibrary)
            .with(crate::comfy::GpuWorkers)
            .with(crate::studio3d::Studio3d)
            .with(crate::browse::Browser)
    }
    /// Mount another plugin.
    pub fn with(mut self, p: impl Plugin + 'static) -> Harness {
        self.plugins.push(Arc::new(p));
        self
    }

    pub fn sessions_dir(&self) -> Option<PathBuf> {
        self.home.as_ref().map(|h| h.join("sessions"))
    }

    pub fn new_session(&self) -> Arc<Agent> {
        // Never the same id twice, even for chats started in the same millisecond (helpers' scopes and the saved
        // files are keyed by it).
        static LAST: AtomicU64 = AtomicU64::new(0);
        let now = now_ms() as u64;
        let n = loop {
            let prev = LAST.load(Ordering::SeqCst);
            let next = (prev + 1).max(now);
            if LAST.compare_exchange(prev, next, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                break next;
            }
        };
        let id = format!("chat-{n}");
        Agent::new(Log::new(self.sessions_dir().as_deref(), &id, None))
    }

    pub fn open_session(&self, id: &str) -> Result<Arc<Agent>, String> {
        let dir = self.sessions_dir().ok_or("Chats are not saved in this mode.")?;
        Ok(Agent::new(Log::open(&dir, id)?))
    }

    pub fn sessions(&self) -> Vec<Value> {
        self.sessions_dir().map(|d| list_sessions(&d)).unwrap_or_default()
    }

    pub fn delete_session(&self, id: &str) -> Result<(), String> {
        let dir = self.sessions_dir().ok_or("Chats are not saved in this mode.")?;
        std::fs::remove_file(dir.join(file_name(id))).map_err(|e| e.to_string())
    }

}

// =============================================================================================
// The loop

/// One turn: the person (or the parent agent) says something; the model answers, calling tools as often as it
/// needs to. Everything it does is one undo step. Returns its final words.
/// The editor's own panels use the same tools as the agent (stock music and sounds, stock video, clips, sound
/// effects, AI pictures and video, relighting), so everything the agent can bring in, a person can too.
pub const PANEL_TOOLS: &[&str] = &["find_music", "get_music", "find_sound", "find_broll", "get_broll", "find_clips", "get_clip", "list_sfx", "make_sfx", "generate_image", "generate_video", "relight_clip", "run_workflow", "gpu_status", "enhance_prompt", "model3d_video", "model3d_picture", "remove_background", "split_sound"];

/// Run one of PANEL_TOOLS for a button in the window (the person clicked it, so it is theirs to run).
/// The plugins whose tools are Lara's own media work (stock music, sounds and video, footage search, AI pictures
/// and video, the AI storyboard, motion graphics, styles, relighting, GPU workers, production), offered to other
/// harnesses through Lara's MCP server. Files, shell, skills, sub-agents and to-do lists come from the harness.
pub const MEDIA_PLUGINS: &[&str] = &["motion-graphics", "footage", "breakdown", "stock", "relight", "addon-jobs", "ai-media", "ai-storyboard", "styles", "gpu", "studio-3d", "browser"];

/// Every tool of the media plugins, with its full description.
pub fn media_tools(h: &Arc<Harness>) -> Vec<ToolDef> {
    let agent = Agent::new(Log::new(None, "mcp", None));
    let log = lock(&agent.log);
    let v = View { agent: &agent, log: &log, project_dir: None, harness: h };
    let mut out: Vec<ToolDef> = vec![];
    for p in h.plugins.iter().filter(|p| MEDIA_PLUGINS.contains(&p.name())) {
        for mut t in p.tools(&v) {
            t.deferred = false;
            if !out.iter().any(|x| x.name == t.name) {
                out.push(t);
            }
        }
    }
    out
}

/// Run one media tool outside a chat turn (for the MCP server). None when no media plugin has that tool.
pub fn media_call(h: &Arc<Harness>, rt: &Rt, name: &str, args: &Value) -> Option<Result<Value, String>> {
    let agent = Agent::new(Log::new(None, "mcp", None));
    let project_dir = lock_host(&rt.host).project_dir();
    let cx = Cx { harness: h, agent: &agent, rt, project_dir: project_dir.as_deref() };
    for p in h.plugins.iter().filter(|p| MEDIA_PLUGINS.contains(&p.name())) {
        if let Some(out) = p.call(name, args, &cx) {
            return Some(if out.ok { Ok(out.value) } else { Err(out.value["error"].as_str().map(str::to_string).unwrap_or_else(|| out.value.to_string())) });
        }
    }
    None
}

pub fn panel_tool(h: &Arc<Harness>, rt: &Rt, name: &str, args: &Value) -> Result<Value, String> {
    if !PANEL_TOOLS.contains(&name) {
        return Err(format!("{name} is not a panel tool."));
    }
    let agent = Agent::new(Log::new(None, "panel", None));
    let project_dir = lock_host(&rt.host).project_dir();
    let cx = Cx { harness: h, agent: &agent, rt, project_dir: project_dir.as_deref() };
    for p in &h.plugins {
        if let Some(out) = p.call(name, args, &cx) {
            return if out.ok { Ok(out.value) } else { Err(out.value["error"].as_str().map(str::to_string).unwrap_or_else(|| out.value.to_string())) };
        }
    }
    Err(format!("No plugin offers {name}."))
}

/// Run a line that starts with `/`. `None` when the line is not a command.
pub fn command(h: &Arc<Harness>, agent: &Arc<Agent>, rt: &Rt, line: &str) -> Option<Command> {
    let line = line.trim();
    let body = line.strip_prefix('/')?;
    let (name, rest) = body.split_once(char::is_whitespace).map(|(a, b)| (a, b.trim())).unwrap_or((body, ""));
    let project_dir = lock(&rt.host).project_dir();
    let cx = Cx { harness: h, agent, rt, project_dir: project_dir.as_deref() };
    let out = match name {
        "help" => {
            let mut lines = vec![("/help".to_string(), "This list.".to_string()), ("/compact".into(), "Summarise the conversation so far to free the model's memory.".into()), ("/todo".into(), "Show the to-do list.".into())];
            for p in &h.plugins {
                lines.extend(p.help());
            }
            Command::Reply(lines.iter().map(|(c, d)| format!("- **{c}**: {d}")).collect::<Vec<_>>().join("\n"))
        }
        "compact" => Command::Reply("Claude summarises the earlier part of a long chat by itself when it gets full.".into()),
        "todo" => {
            let items = lock(&agent.log).todo();
            Command::Reply(if items.is_empty() { "The to-do list is empty.".into() } else { todo_text(&items) })
        }
        _ => match h.plugins.iter().find_map(|p| p.command(name, rest, &cx)) {
            Some(c) => c,
            None => Command::Reply(format!("There is no command /{name}. Type /help for the list.")),
        },
    };
    // Kept in the chat for the person to see when it is reopened; the model never sees it.
    if let Command::Reply(r) = &out {
        lock(&agent.log).push(json!({ "t": "command", "text": line, "reply": r }));
    }
    Some(out)
}

// =============================================================================================
// The plugins Lara ships

/// A command that only reports: it does not change the project and its name says it lists or inspects.
pub fn only_reads(id: &str) -> bool {
    let last = id.rsplit('.').next().unwrap_or("");
    lara_core::commands::find(id).is_some_and(|c| !c.edits) && matches!(last, "list" | "inspect" | "info" | "get" | "stats" | "colorInfo" | "findMissing" | "voices")
}

// ---------------------------------------------------------------------------------------------
// Skills

#[derive(Clone, Debug, PartialEq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub body: String,
    /// The folder it came from (None for the ones built into Lara).
    pub dir: Option<PathBuf>,
}

const BUILT_IN_SKILLS: &[&str] = &[
    include_str!("../../../skills/make-a-short/SKILL.md"),
    include_str!("../../../skills/write-a-skill/SKILL.md"),
    include_str!("../../../skills/motion-titles/SKILL.md"),
    include_str!("../../../skills/video-prompts/SKILL.md"),
    include_str!("../../../skills/3d-studio/SKILL.md"),
    include_str!("../../../skills/blockout-to-ai-video/SKILL.md"),
    include_str!("../../../skills/explainer-video/SKILL.md"),
    include_str!("../../../skills/talking-head-video/SKILL.md"),
    include_str!("../../../skills/stylised-film/SKILL.md"),
    include_str!("../../../skills/reference-breakdown/SKILL.md"),
    include_str!("../../../skills/video-breakdown/SKILL.md"),
    include_str!("../../../skills/production-pipeline/SKILL.md"),
    include_str!("../../../skills/camera-language/SKILL.md"),
    include_str!("../../../skills/lara-editing/SKILL.md"),
    include_str!("../../../skills/colour-grading/SKILL.md"),
    include_str!("../../../skills/sound-mix/SKILL.md"),
    include_str!("../../../skills/captions-and-titles/SKILL.md"),
    include_str!("../../../skills/pacing-and-transitions/SKILL.md"),
];

/// Read a SKILL.md: front matter between `---` lines (name, description), then the instructions.
pub fn parse_skill(text: &str, dir: Option<PathBuf>) -> Option<Skill> {
    let t = text.trim_start_matches('\u{feff}').trim_start();
    let rest = t.strip_prefix("---")?;
    let end = rest.find("\n---")?;
    let (head, body) = (&rest[..end], &rest[end + 4..]);
    let field = |k: &str| {
        head.lines().find_map(|l| l.trim().strip_prefix(k).and_then(|x| x.trim_start().strip_prefix(':')).map(|v| v.trim().trim_matches('"').trim_matches('\'').to_string()))
    };
    let name = field("name").filter(|n| !n.is_empty())?;
    Some(Skill { name, description: field("description").unwrap_or_default(), body: body.trim_start_matches(['-', '\r', '\n']).trim().to_string(), dir })
}

/// The folders skills are found in, lowest priority first.
pub fn skill_roots(home: Option<&Path>, project_dir: Option<&Path>) -> Vec<PathBuf> {
    // Add-ons the person installed come first, so the person's own skills and the project's (later roots) win over a
    // skill of the same name.
    let addons = crate::addons::dir();
    [addons.is_dir().then_some(addons), home.map(|h| h.join("skills")), project_dir.map(|p| p.join(".lara").join("skills"))].into_iter().flatten().collect()
}

/// Folders never searched for skills (tooling, builds, packages).
pub const SKIP_DIRS: &[&str] = &["node_modules", "__pycache__", "dist", "build", "out", "target", "venv", ".venv", "site-packages", "vendor"];

/// Every folder under `dir` (itself included) that holds a SKILL.md, a few levels deep.
pub fn skill_dirs_in(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if dir.join("SKILL.md").is_file() {
        out.push(dir.to_path_buf());
    }
    if depth >= 6 {
        return;
    }
    let mut subs: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    subs.sort();
    for d in subs {
        let n = d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !n.starts_with('.') && !SKIP_DIRS.contains(&n.as_str()) {
            skill_dirs_in(&d, depth + 1, out);
        }
    }
}

/// A folder of reference material with no SKILL.md (a library's or tool's repository): its README is the entry.
fn reference_skill(dir: &Path) -> Option<Skill> {
    let readme = ["README.md", "readme.md", "Readme.md", "README.MD", "INDEX.md", "index.md"].iter().map(|n| dir.join(n)).find(|p| p.is_file())?;
    let text = std::fs::read_to_string(&readme).ok()?;
    let name = dir.file_name()?.to_string_lossy().to_string();
    // The first paragraph of plain prose says what it is.
    let text = text.replace("\r\n", "\n");
    let about = text
        .split("\n\n")
        .map(|p| p.trim())
        .find(|p| !p.is_empty() && !p.starts_with('#') && !p.starts_with('<') && !p.starts_with('[') && !p.starts_with('!') && !p.starts_with("```") && !p.starts_with('|') && p.len() > 30)
        .unwrap_or("")
        .replace('\n', " ");
    let about: String = about.chars().take(300).collect();
    Some(Skill { name, description: format!("Reference (library or tool docs): {about}"), body: text, dir: Some(dir.to_path_buf()) })
}

pub fn skills(home: Option<&Path>, project_dir: Option<&Path>) -> Vec<Skill> {
    // Finding skills walks whole repositories, so the answer is kept for a few seconds; adding or removing a skill
    // folder changes its root's modified time and is seen at once.
    static CACHE: std::sync::LazyLock<Mutex<std::collections::HashMap<String, (Instant, Vec<Skill>)>>> = std::sync::LazyLock::new(Default::default);
    let key = skill_roots(home, project_dir)
        .iter()
        .map(|r| format!("{}@{:?}", r.display(), std::fs::metadata(r).and_then(|m| m.modified()).ok()))
        .collect::<Vec<_>>()
        .join("|");
    if let Some((at, v)) = lock(&CACHE).get(&key) {
        if at.elapsed() < Duration::from_secs(20) {
            return v.clone();
        }
    }
    let v = find_skills(home, project_dir);
    lock(&CACHE).insert(key, (Instant::now(), v.clone()));
    v
}

fn find_skills(home: Option<&Path>, project_dir: Option<&Path>) -> Vec<Skill> {
    let mut out: Vec<Skill> = BUILT_IN_SKILLS.iter().filter_map(|t| parse_skill(t, None)).collect();
    let dirs = skill_roots(home, project_dir);
    for root in dirs.into_iter() {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(&root).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        entries.sort();
        let mut here: Vec<Skill> = vec![];
        for entry in entries {
            let pack = entry.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if pack.starts_with('.') {
                continue;
            }
            let mut found = vec![];
            skill_dirs_in(&entry, 0, &mut found);
            let mut got: Vec<Skill> = found.iter().filter_map(|d| std::fs::read_to_string(d.join("SKILL.md")).ok().and_then(|t| parse_skill(&t, Some(d.clone())))).collect();
            if got.is_empty() {
                got.extend(reference_skill(&entry));
            }
            for mut s in got {
                // The same skill bundled again in another pack (word for word) is kept once.
                if here.iter().any(|x| x.name == s.name && x.body == s.body) {
                    continue;
                }
                if here.iter().any(|x| x.name == s.name) {
                    s.name = format!("{pack}:{}", s.name);
                }
                here.push(s);
            }
        }
        for s in here {
            out.retain(|x| x.name != s.name);
            out.push(s);
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Files the person attaches in the chat

const MEDIA_EXT: &[&str] = &[
    "mp4", "mov", "mkv", "avi", "webm", "m4v", "mxf", "mts", "m2ts", "wmv", "flv", "3gp", "mpg", "mpeg", "wav", "mp3", "aac", "m4a", "flac", "ogg", "opus", "aif", "aiff", "wma", "png", "jpg",
    "jpeg", "gif", "bmp", "tif", "tiff", "webp", "heic", "exr", "dpx", "tga", "psd",
];
const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "webp", "heic", "tga", "psd", "exr", "dpx"];
const TEXT_LIMIT: usize = 60_000;

/// Where attached files are kept (named by their contents), so a chat can be reopened and its pictures looked at again.
pub fn attachments_dir(home: &Path) -> PathBuf {
    home.join("attachments")
}

/// Keep a copy of an attached file in the attachments folder. The same contents are stored once.
pub fn store_attachment(home: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    use std::hash::{Hash, Hasher};
    let mut hsh = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hsh);
    let e = Path::new(name).extension().and_then(|x| x.to_str()).unwrap_or("bin").to_ascii_lowercase();
    let dir = attachments_dir(home);
    std::fs::create_dir_all(&dir).map_err(|x| x.to_string())?;
    let path = dir.join(format!("{:016x}.{e}", hsh.finish()));
    if !path.is_file() {
        std::fs::write(&path, bytes).map_err(|x| format!("Lara could not keep a copy of {name} ({x})."))?;
    }
    Ok(path)
}

/// A picture as JPEG, at most `max` pixels on its longer side (what the vision model is sent).
pub fn image_jpeg(path: &Path, max: u32) -> Result<Vec<u8>, String> {
    let scale = format!("scale='if(gt(iw,ih),min({max},iw),-2)':'if(gt(iw,ih),-2,min({max},ih))'");
    let out = crate::ffmpeg::tool("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", &scale, "-q:v", "3", "-f", "image2pipe", "-vcodec", "mjpeg", "-"])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("Lara could not start FFmpeg to read the picture ({e})."))?;
    if !out.status.success() || out.stdout.len() < 100 {
        return Err("Lara could not read that picture.".into());
    }
    Ok(out.stdout)
}

/// A small preview of a picture for the chat, as a data: URL.
pub fn image_thumb(path: &Path) -> Result<String, String> {
    Ok(format!("data:image/jpeg;base64,{}", ai::base64(&image_jpeg(path, 360)?)))
}

/// The question the vision model is asked about a reference picture.
pub fn reference_question(said: &str) -> String {
    format!("The person editing a video attached this picture as a reference, with the message: \"{}\". Describe everything in it that could matter for the edit: what it shows, the layout and framing, any text word for word (with its position, size and style of lettering), the colours (with rough hex values), the lighting and the overall look or mood. If it is a screenshot of software, say what is on screen.", cut(said, 400))
}

/// What an attached file is, and so what Lara does with it.
#[derive(Clone, Debug, PartialEq)]
pub enum Attached {
    /// A skill: a SKILL.md (or any .md with skill front matter), a folder holding one, or a .zip/.skill of one.
    Skill,
    /// Video or sound: it goes into the library.
    Media,
    /// A picture: kept as a reference the model looks at (through the vision model); it can also go into the library.
    Image,
    /// Something readable as text: its contents go with the message.
    Text,
    /// Anything else: the model is told it exists.
    Other,
}

fn ext(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Read a file as text if it is text (UTF-8, no zero bytes, not too big).
fn as_text(p: &Path) -> Option<String> {
    let meta = std::fs::metadata(p).ok()?;
    if !meta.is_file() || meta.len() > 2_000_000 {
        return None;
    }
    let bytes = std::fs::read(p).ok()?;
    if bytes.iter().take(8192).any(|b| *b == 0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

pub fn classify(p: &Path) -> Attached {
    if p.is_dir() {
        return if find_skill_file(p).is_some() { Attached::Skill } else { Attached::Other };
    }
    let e = ext(p);
    if e == "zip" || e == "skill" {
        return Attached::Skill;
    }
    if IMAGE_EXT.contains(&e.as_str()) {
        return Attached::Image;
    }
    if MEDIA_EXT.contains(&e.as_str()) {
        return Attached::Media;
    }
    match as_text(p) {
        Some(t) if e == "md" && parse_skill(&t, None).is_some() => Attached::Skill,
        Some(_) => Attached::Text,
        None => Attached::Other,
    }
}

fn find_skill_file(dir: &Path) -> Option<PathBuf> {
    if dir.join("SKILL.md").is_file() {
        return Some(dir.join("SKILL.md"));
    }
    // One level down too: a zip usually holds a folder named after the skill.
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).find_map(|d| d.join("SKILL.md").is_file().then(|| d.join("SKILL.md")))
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_dir(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

/// Install a skill into `<home>/skills/<name>/`, from a SKILL.md, a folder holding one, or a .zip/.skill file.
/// A skill already there by that name is moved to `skills/.replaced/` first, never thrown away.
pub fn install_skill(home: &Path, src: &Path) -> Result<Skill, String> {
    let root = home.join("skills");
    let unpacked;
    let (text, folder) = if src.is_dir() {
        let f = find_skill_file(src).ok_or("That folder has no SKILL.md in it.")?;
        (std::fs::read_to_string(&f).map_err(|e| e.to_string())?, f.parent().map(Path::to_path_buf))
    } else if matches!(ext(src).as_str(), "zip" | "skill") {
        unpacked = std::env::temp_dir().join(format!("lara-skill-{}", now_ms()));
        std::fs::create_dir_all(&unpacked).map_err(|e| e.to_string())?;
        let mut tar = std::process::Command::new(if cfg!(windows) { "tar.exe" } else { "tar" });
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            tar.creation_flags(0x0800_0000);
        }
        let ok = tar.arg("-xf").arg(src).arg("-C").arg(&unpacked).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            return Err("Lara could not unpack that file.".into());
        }
        let f = find_skill_file(&unpacked).ok_or("There is no SKILL.md inside that file.")?;
        (std::fs::read_to_string(&f).map_err(|e| e.to_string())?, f.parent().map(Path::to_path_buf))
    } else {
        (as_text(src).ok_or("That file is not text.")?, None)
    };
    let skill = parse_skill(&text, None).ok_or("That is not a skill: it needs front matter with a name and a description between --- lines at the top.")?;
    let safe: String = skill.name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    let dest = root.join(&safe);
    if dest.exists() {
        let keep = root.join(".replaced").join(format!("{safe}-{}", now_ms()));
        std::fs::create_dir_all(keep.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::rename(&dest, &keep).map_err(|e| format!("Lara could not move the old {safe} aside ({e})."))?;
    }
    match folder {
        Some(f) => copy_dir(&f, &dest).map_err(|e| format!("Lara could not copy the skill ({e})."))?,
        None => {
            std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            std::fs::write(dest.join("SKILL.md"), &text).map_err(|e| e.to_string())?;
        }
    }
    Ok(Skill { dir: Some(dest), ..skill })
}

/// The words that go with the message for one attachment the window already handled (`info` is what
/// `ai_attach` returned for it: kind, name, path, and the media id or skill name).
pub fn attachment_text(info: &Value) -> String {
    let name = info["name"].as_str().unwrap_or("file");
    let path = info["path"].as_str().unwrap_or("");
    match info["kind"].as_str().unwrap_or("") {
        "skill" => format!("[I added the skill \"{}\" ({}). It is in your skills list now; load it with the skill tool when it fits.]", info["skill"].as_str().unwrap_or(name), info["description"].as_str().unwrap_or("")),
        "media" => format!("[I added {name} to the library as media id={} (file: {path}).]", info["media"]),
        "image" => {
            let mut t = format!("[Reference picture {name}, kept at {path}.", );
            if let Some(id) = info["media"].as_u64() {
                t.push_str(&format!(" It is also in the library as media id={id}."));
            }
            match info["description"].as_str() {
                Some(d) => t.push_str(&format!(" What it shows (as described by the vision model): {d}")),
                None => t.push_str(" It could not be described yet."),
            }
            t.push_str(" Use see_image with this path to ask anything more about it.]");
            t
        }
        "text" => match as_text(Path::new(path)) {
            Some(t) => {
                let body = if t.chars().count() > TEXT_LIMIT { format!("{}\n… [the rest of the file is cut: it is {} characters long]", t.chars().take(TEXT_LIMIT).collect::<String>(), t.chars().count()) } else { t };
                format!("[Attached file {name}]\n<file name=\"{name}\">\n{body}\n</file>")
            }
            None => format!("[I attached {name}, but it could not be read.]"),
        },
        "error" => format!("[{name} could not be added: {}]", info["error"].as_str().unwrap_or("")),
        // Marks drawn on the preview: the window already wrote out where, when and what (see Annotate.tsx).
        "marks" => info["text"].as_str().unwrap_or("").to_string(),
        "style" => match crate::styles::find(info["style"].as_str().or(info["name"].as_str()).unwrap_or("")) {
            Some(v) => {
                crate::styles::used(v["slug"].as_str().unwrap_or(""));
                crate::styles::instructions(&v)
            }
            None => format!("[The person picked the style \"{name}\", but it is no longer in the style library.]"),
        },
        _ => format!("[I attached {name} ({path}). Lara cannot read this kind of file; ask me what to do with it if it matters.]"),
    }
}

// ---------------------------------------------------------------------------------------------
// The to-do list (/todo shows the one Claude keeps)

fn todo_text(items: &[Value]) -> String {
    items
        .iter()
        .map(|i| {
            let mark = match i["status"].as_str().unwrap_or("pending") {
                "done" => "[x]",
                "doing" => "[>]",
                _ => "[ ]",
            };
            format!("{mark} {}", i["text"].as_str().unwrap_or(""))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// ---------------------------------------------------------------------------------------------
// Plan mode: the Plan button and /approve. Claude plans in the SDK's own plan mode (claude::turn reads the log's
// plan flag); its plan comes back as a card, and /approve carries it out.

pub struct PlanMode;

impl Plugin for PlanMode {
    fn name(&self) -> &str {
        "plan-mode"
    }
    fn command(&self, name: &str, _rest: &str, cx: &Cx) -> Option<Command> {
        let mut log = lock(&cx.agent.log);
        match name {
            "plan" => {
                let on = !log.plan_mode();
                log.push(json!({ "t": "plan", "on": on }));
                Some(Command::Reply(if on { "Plan mode is on: I will look and plan, and change nothing until you approve.".into() } else { "Plan mode is off.".into() }))
            }
            "approve" => {
                if log.latest("plan_proposed").is_none() || !log.plan_mode() {
                    return Some(Command::Reply("There is nothing to approve yet.".into()));
                }
                log.push(json!({ "t": "plan", "on": false }));
                Some(Command::Continue("I approve the plan. Carry it out now.".into()))
            }
            _ => None,
        }
    }
    fn help(&self) -> Vec<(String, String)> {
        vec![("/plan".into(), "Plan mode on or off: Lara plans first and changes nothing until you approve.".into()), ("/approve".into(), "Approve the plan and carry it out.".into())]
    }
}

// =============================================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn home(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lara-agent-test-{name}-{}", unique()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// What Claude's chat gets from Lara's harness: the media tools (for the MCP server and the panel buttons) and
    /// the chat commands, and none of the old agent loop's own tools.
    #[test]
    fn the_harness_offers_lara_media_tools_and_chat_commands() {
        let _g = crate::settings::TEST_DIRS.lock().unwrap_or_else(|e| e.into_inner());
        let h = Arc::new(Harness::standard(Some(home("harness"))));
        let names: Vec<String> = media_tools(&h).into_iter().map(|t| t.name).collect();
        for want in ["find_music", "get_broll", "generate_image", "relight_clip", "list_styles", "gpu_status"] {
            assert!(names.iter().any(|n| n == want), "{want} missing from {names:?}");
        }
        for gone in ["delegate", "job_wait", "skill", "find_commands", "run_command", "fold", "update_goal", "ask_advisor"] {
            assert!(!names.iter().any(|n| n == gone), "{gone} should be gone");
        }
        // The designed-sound tools are there only when an add-on does that job.
        for p in PANEL_TOOLS.iter().filter(|p| !p.ends_with("_sfx") || crate::addons::provides("sound-list")) {
            assert!(h.plugins.iter().any(|pl| { let a = Agent::new(Log::new(None, "t", None)); let log = lock(&a.log); pl.tools(&View { agent: &a, log: &log, project_dir: None, harness: &h }).iter().any(|t| t.name == *p) }), "panel tool {p} has no plugin");
        }
    }

    #[test]
    fn whole_repositories_install_as_packs_of_skills_or_reference() {
        let home = home("packs");
        let sk = home.join("skills");
        let w = |p: &str, text: &str| {
            let f = sk.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, text).unwrap();
        };
        w("pack-a/skills/draw/SKILL.md", "---\nname: draw\ndescription: Drawing from pack A.\n---\n# A\n");
        w("pack-a/skills/draw/node_modules/x/SKILL.md", "---\nname: junk\n---\nno\n");
        w("pack-b/SKILL.md", "---\nname: draw\ndescription: Drawing from pack B.\n---\n# B\n");
        w("pack-b/extra/SKILL.md", "---\nname: draw-extra\ndescription: Extra.\n---\n# Extra only\n");
        w("p5brush/README.md", "# p5.brush\n\n![badge](x)\n\nUnlock custom brushes, natural fill effects and hatching in p5.js.\n\n## Use\nbrush.fill()\n");
        let all = skills(Some(&home), None);
        let names: Vec<&str> = all.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"draw") && names.contains(&"pack-b:draw") && names.contains(&"draw-extra"), "{names:?}");
        assert!(!names.contains(&"junk"), "package folders are not searched");
        let p5 = all.iter().find(|s| s.name == "p5brush").expect("a README-only repository is reference material");
        assert!(p5.description.contains("custom brushes"), "{}", p5.description);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn attached_files_are_sorted_and_skills_install_from_a_file_or_a_folder() {
        let home = home("attach");
        let src = home.join("incoming");
        std::fs::create_dir_all(&src).unwrap();
        let md = src.join("cinematic.md");
        std::fs::write(&md, "---\nname: cinematic\ndescription: Letterbox and a teal-orange grade.\n---\nAdd 2.39 bars.\n").unwrap();
        let notes = src.join("notes.txt");
        std::fs::write(&notes, "Client wants it under 30 seconds.").unwrap();
        let clip = src.join("shot.MP4");
        std::fs::write(&clip, b"\0\0").unwrap();
        let blob = src.join("data.bin");
        std::fs::write(&blob, [0u8, 1, 2, 0, 9]).unwrap();
        assert_eq!(classify(&md), Attached::Skill);
        assert_eq!(classify(&notes), Attached::Text);
        assert_eq!(classify(&clip), Attached::Media);
        assert_eq!(classify(&blob), Attached::Other);
        assert_eq!(install_skill(&home, &md).unwrap().name, "cinematic");
        std::fs::write(&md, "---\nname: cinematic\ndescription: v2\n---\nAdd 2.35 bars.\n").unwrap();
        install_skill(&home, &md).unwrap();
        assert!(std::fs::read_to_string(home.join("skills/cinematic/SKILL.md")).unwrap().contains("2.35"));
        assert_eq!(std::fs::read_dir(home.join("skills/.replaced")).unwrap().count(), 1);
        let folder = src.join("titles");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("SKILL.md"), "---\nname: titles\ndescription: Lower thirds.\n---\nUse Inter.\n").unwrap();
        std::fs::write(folder.join("ref.txt"), "x").unwrap();
        install_skill(&home, &folder).unwrap();
        assert!(home.join("skills/titles/ref.txt").is_file());
        assert!(install_skill(&home, &notes).unwrap_err().contains("not a skill"));
        assert!(skills(Some(&home), None).iter().any(|s| s.name == "cinematic"));
        let txt = attachment_text(&json!({ "kind": "text", "name": "notes.txt", "path": notes.to_string_lossy() }));
        assert!(txt.contains("under 30 seconds") && txt.contains("<file name=\"notes.txt\">"));
        assert!(attachment_text(&json!({ "kind": "media", "name": "shot.MP4", "media": 4 })).contains("media id=4"));
        let _ = std::fs::remove_dir_all(&home);
    }
}