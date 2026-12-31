//! Add-ons: work by other people that a person can install into Lara with one click.
//!
//! Lara ships none of them and names none of them. The list of suggestions comes from Lara's website, signed (see
//! `catalog`). An entry points at the maker's own download, and the
//! maker's licence applies. Installing one puts it in `<data>/addons/<id>/`, with its own Python packages and models
//! when it has any. An entry can bring small helper files that make the maker's program do one of Lara's jobs (`SLOTS`).
//! Whatever skills an add-on holds are found by the chat like any other skill (`agent::skill_roots`).
//!
//! The catalog file:
//! ```json
//! { "version": 1, "addons": [ { "id": "...", "name": "...", "by": "...", "description": "...", "category": "...",
//!   "licence": "MIT", "homepage": "https://...", "download": "https://.../archive.zip", "recommended": true } ] }
//! ```

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The record Lara keeps inside each installed add-on's folder.
pub(crate) const RECORD: &str = "lara-addon.json";

pub(crate) fn quiet(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// Where add-ons are installed. Everything in here was put there by the person.
pub fn dir() -> PathBuf {
    crate::settings::data_dir().join("addons")
}

/// An add-on id is a plain folder name: lower-case letters, digits, '-' and '_'.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}


fn fetch_text(url: &str) -> Result<String, String> {
    if let Some(path) = url.strip_prefix("file:///").or_else(|| url.strip_prefix("file://")) {
        return std::fs::read_to_string(path).map_err(|e| format!("Could not read {path} ({e})."));
    }
    let out = quiet(Command::new("curl").args(["-sSL", "--fail", "--max-time", "20", url]))
        .output()
        .map_err(|e| format!("Lara could not start curl ({e})."))?;
    if !out.status.success() {
        return Err("Lara could not reach its website for the list of add-ons. Check the internet connection.".into());
    }
    String::from_utf8(out.stdout).map_err(|_| "The list of add-ons was not text.".into())
}

/// Keep only well-formed entries: a valid id, a name, and an https download or Python packages to install.
///
/// The list is written for Windows. An entry's `mac` holds what is different on a Mac (`mac.arm64` and `mac.x64` for one
/// kind of processor), and an entry whose download is a Windows program is left out there when it has none.
fn clean(list: &Value) -> Vec<Value> {
    if cfg!(target_os = "macos") {
        let a: Vec<Value> = list["addons"].as_array().into_iter().flatten().filter_map(|x| on_mac(x, if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" })).collect();
        return clean_entries(&json!({ "addons": a }));
    }
    clean_entries(list)
}

fn on_mac(entry: &Value, processor: &str) -> Option<Value> {
    let mut out = entry.as_object()?.clone();
    let own = out.remove("mac").unwrap_or(Value::Null);
    if !own.is_object() {
        let file = entry["download"].as_str().unwrap_or("").to_ascii_lowercase();
        let windows = file.ends_with(".exe") || file.ends_with(".msi") || ["win64", "win-x64", "win32", "windows"].iter().any(|w| file.rsplit('/').next().unwrap_or("").contains(w));
        return (!windows).then_some(Value::Object(out));
    }
    for part in [&own, &own[processor]] {
        for (k, v) in part.as_object().into_iter().flatten().filter(|(k, _)| !["id", "arm64", "x64"].contains(&k.as_str())) {
            out.insert(k.clone(), v.clone());
        }
    }
    Some(Value::Object(out))
}

fn clean_entries(list: &Value) -> Vec<Value> {
    let https = |v: &Value| v.as_str().filter(|s| s.starts_with("https://")).map(str::to_string);
    list["addons"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|x| x["id"].as_str().is_some_and(valid_id) && x["name"].as_str().is_some_and(|n| !n.trim().is_empty()) && (https(&x["download"]).is_some() || !strings(&x["setup"]["python"]).is_empty()))
                .map(|x| {
                    json!({
                        "id": x["id"], "name": x["name"], "by": x["by"].as_str().unwrap_or(""),
                        "description": x["description"].as_str().unwrap_or(""), "category": x["category"].as_str().unwrap_or("Other"),
                        "licence": x["licence"].as_str().unwrap_or("See the maker's page"),
                        "homepage": https(&x["homepage"]).unwrap_or_default(), "download": https(&x["download"]).unwrap_or_default(),
                        "terms": x["terms"].as_str().unwrap_or("").chars().take(200).collect::<String>(),
                        "files": helper_files(&x["files"]), "fetch": fetches(&x["fetch"]),
                        "recommended": x["recommended"].as_bool().unwrap_or(false),
                        "kind": x["kind"].as_str().filter(|k| ["skills", "workflow", "program", "reference"].contains(k)).unwrap_or(if x["setup"].is_object() || x["provides"].as_object().is_some_and(|o| !o.is_empty()) { "program" } else { "skills" }),
                        "size": x["size"].as_str().unwrap_or(""),
                        "essential": x["essential"].as_bool().unwrap_or(false),
                        "guide": x["guide"].as_str().unwrap_or("").chars().take(1500).collect::<String>(),
                        "setup": tool_setup(&x["setup"]), "mcp": tool_mcp(&x["mcp"]), "provides": tool_provides(&x["provides"]),
                        "env": strings_map(&x["env"]),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A program name an add-on runs: a plain name found in the add-on's own Python environment or folder.
fn valid_program(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && !s.contains("..")
}

/// Helper files that go into the add-on's folder.
fn helper_files(v: &Value) -> Vec<Value> {
    let good = |f: &&Value| f["name"].as_str().is_some_and(|n| valid_program(n) && n != RECORD) && f["text"].as_str().is_some_and(|t| t.len() <= 64 * 1024);
    v.as_array().map(|a| a.iter().filter(good).take(8).map(|f| json!({ "name": f["name"], "text": f["text"] })).collect()).unwrap_or_default()
}

/// Files to download into the add-on's folder, such as the model it runs. Each must match its SHA-256.
fn fetches(v: &Value) -> Vec<Value> {
    let good = |f: &&Value| {
        f["url"].as_str().is_some_and(|u| u.starts_with("https://"))
            && f["to"].as_str().is_some_and(|p| p.len() <= 120 && p.split('/').all(valid_program))
            && f["sha256"].as_str().is_some_and(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
    };
    v.as_array().map(|a| a.iter().filter(good).take(8).map(|f| json!({ "url": f["url"], "to": f["to"], "sha256": f["sha256"] })).collect()).unwrap_or_default()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

fn strings_map(v: &Value) -> Value {
    let m: serde_json::Map<String, Value> = v.as_object().map(|o| o.iter().filter(|(k, x)| x.is_string() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).map(|(k, x)| (k.clone(), x.clone())).collect()).unwrap_or_default();
    Value::Object(m)
}

/// A command line from the list: its first word must be a plain program name (see `valid_program`).
fn command_line(v: &Value) -> Option<Vec<String>> {
    let c = strings(v);
    (c.len() == v.as_array().map(Vec::len).unwrap_or(0) && c.first().is_some_and(|p| valid_program(p))).then_some(c)
}

/// What an add-on needs set up: Python packages put in its own environment, then commands run from it.
fn tool_setup(v: &Value) -> Value {
    if !v.is_object() {
        return Value::Null;
    }
    let after: Vec<Value> = v["after"].as_array().map(|a| a.iter().filter_map(command_line).map(|c| json!(c)).collect()).unwrap_or_default();
    json!({ "python": strings(&v["python"]), "after": after })
}

/// An MCP server the add-on brings for Lara's chat.
fn tool_mcp(v: &Value) -> Value {
    match command_line(&json!([v["command"]])) {
        Some(_) => json!({ "command": v["command"], "args": strings(&v["args"]), "hide": strings(&v["hide"]), "timeout": v["timeout"].as_f64().unwrap_or(120.0) }),
        None => Value::Null,
    }
}

/// The jobs an add-on can do for Lara, each a command line with {placeholders} (`{name?}` may be left out).
/// Lara has these places for add-ons: "listen" (an audio or video file to a listening timeline as JSON, {file}),
/// "sound-list" (designed sound effects, {kind?}), "sound-make" (render one: {id}, {out}, {seconds?}, {peak?}),
/// "cutout" (take the background away: {in}, {out}, {start?}, {seconds?}), "stems" (split sound into its parts: {in},
/// {folder}, {start?}, {seconds?}, {parts?}), "voice-list" (the voices it has, as JSON) and "voice-make" (read a text
/// file aloud: {text}, {out}, {voice}, {pace?}). Long jobs print "PROGRESS 0.25" as they go and end with a line of JSON.
fn tool_provides(v: &Value) -> Value {
    let m: serde_json::Map<String, Value> = v
        .as_object()
        .map(|o| o.iter().filter(|(k, _)| SLOTS.contains(&k.as_str())).filter_map(|(k, x)| command_line(x).map(|c| (k.clone(), json!(c)))).collect())
        .unwrap_or_default();
    Value::Object(m)
}

/// The places in Lara where an add-on can plug in a job.
pub const SLOTS: &[&str] = &["listen", "sound-list", "sound-make", "cutout", "stems", "voice-list", "voice-make"];

/// A program inside an add-on: its Python environment first, then its own folder.
fn program(id: &str, name: &str) -> Option<PathBuf> {
    if !valid_id(id) || !valid_program(name) {
        return None;
    }
    let home = dir().join(id);
    let venv = if cfg!(windows) { home.join("venv").join("Scripts") } else { home.join("venv").join("bin") };
    let exe = if cfg!(windows) && !name.contains('.') { format!("{name}.exe") } else { name.to_string() };
    [venv.join(&exe), home.join(&exe)].into_iter().find(|p| p.is_file())
}

/// A program that an installed add-on brought (FFmpeg, a downloader...): in its folder, its `bin`, or its
/// Python environment. Lara looks here for the programs it uses, after its own folder.
pub fn find_program(name: &str) -> Option<PathBuf> {
    if !valid_program(name) {
        return None;
    }
    let file = if cfg!(windows) && !name.contains('.') { format!("{name}.exe") } else { name.to_string() };
    installed().iter().filter_map(|r| r["id"].as_str().map(|id| dir().join(id))).find_map(|home| {
        [home.join(&file), home.join("bin").join(&file), home.join("venv").join(if cfg!(windows) { "Scripts" } else { "bin" }).join(&file)].into_iter().find(|p| p.is_file())
    })
}

/// The folders holding installed add-ons' programs: each add-on's own folder, its `bin`, its Python environment.
pub fn program_dirs() -> Vec<PathBuf> {
    let bin = if cfg!(windows) { "Scripts" } else { "bin" };
    installed()
        .iter()
        // One that only does jobs for Lara stays off the PATH, where its Python would hide the others'.
        .filter(|r| r["files"].as_array().is_none_or(Vec::is_empty))
        .filter_map(|r| r["id"].as_str().map(|id| dir().join(id)))
        .flat_map(|home| [home.join("venv").join(bin), home.join("bin"), home])
        .chain([crate::apps::git_dir()])
        .filter(|d| d.is_dir())
        .collect()
}

/// PATH with the add-ons' program folders in front, for programs Lara starts (None when there are none).
pub fn path_with_programs() -> Option<std::ffi::OsString> {
    let dirs = program_dirs();
    if dirs.is_empty() {
        return None;
    }
    let old = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths(dirs.into_iter().chain(std::env::split_paths(&old))).ok()
}

/// The installed add-on that does a job, with its record.
pub fn provider(slot: &str) -> Option<Value> {
    if std::env::var("LARA_NO_ADDONS").is_ok() {
        return None;
    }
    installed().into_iter().find(|r| r["provides"][slot].is_array() && r["id"].as_str().zip(r["provides"][slot][0].as_str()).is_some_and(|(id, p)| program(id, p).is_some()))
}

pub fn provides(slot: &str) -> bool {
    provider(slot).is_some()
}

/// The command for a job, with the placeholders filled in. A `{name?}` with no value is left out, together with
/// the flag just before it (`--kind {kind?}`).
pub fn job(slot: &str, vars: &[(&str, String)]) -> Option<Command> {
    let rec = provider(slot)?;
    let id = rec["id"].as_str()?.to_string();
    let line = strings(&rec["provides"][slot]);
    let exe = program(&id, &line[0])?;
    let mut args: Vec<String> = vec![];
    for w in &line[1..] {
        if let Some(name) = w.strip_prefix('{').and_then(|x| x.strip_suffix('}')) {
            let (name, optional) = name.strip_suffix('?').map(|n| (n, true)).unwrap_or((name, false));
            match vars.iter().find(|(k, _)| *k == name).map(|(_, v)| v.clone()).filter(|v| !v.is_empty()) {
                Some(v) => args.push(v),
                None if optional => {
                    if args.last().is_some_and(|a| a.starts_with("--")) {
                        args.pop();
                    }
                }
                None => return None,
            }
        } else {
            args.push(w.clone());
        }
    }
    let mut c = Command::new(exe);
    quiet(&mut c).args(&args).current_dir(dir().join(&id)).stdin(Stdio::null()).env("PYTHONUTF8", "1");
    c.env("LARA_FFMPEG", crate::ffmpeg::locate("ffmpeg")).env("LARA_FFPROBE", crate::ffmpeg::locate("ffprobe"));
    if let Some(env) = rec["env"].as_object() {
        for (k, v) in env {
            c.env(k, v.as_str().unwrap_or(""));
        }
    }
    Some(c)
}

/// Run a long job to its end and give its answer, the JSON on its last line. `progress` hears how far it is (0 to 1);
/// setting `cancel` stops it.
pub fn run_job(slot: &str, vars: &[(&str, String)], cancel: &AtomicBool, progress: &mut dyn FnMut(f64)) -> Result<Value, String> {
    let mut c = job(slot, vars).ok_or("No installed add-on does this job.")?;
    let mut child = c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("The add-on did not start ({e})."))?;
    let said = lines_of(child.stdout.take());
    let errors = lines_of(child.stderr.take());
    let mut last = String::new();
    loop {
        match said.recv_timeout(Duration::from_millis(200)) {
            Ok(l) => match l.strip_prefix("PROGRESS ").and_then(|n| n.trim().parse().ok()) {
                Some(n) => progress(n),
                None if !l.trim().is_empty() => last = l,
                None => {}
            },
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
        if cancel.load(Ordering::SeqCst) {
            crate::apps::kill(&mut child);
            return Err("Stopped.".into());
        }
    }
    let ok = child.wait().map_err(|e| e.to_string())?.success();
    match serde_json::from_str(&last) {
        Ok(v) if ok => Ok(v),
        _ => Err(errors.iter().filter(|l| !l.trim().is_empty()).last().unwrap_or_else(|| "The add-on gave no answer.".into())),
    }
}

/// What a program writes, line by line, read on a thread of its own so that the program is never held up.
fn lines_of<R: std::io::Read + Send + 'static>(from: Option<R>) -> std::sync::mpsc::Receiver<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use std::io::BufRead;
        let Some(from) = from else { return };
        let mut from = std::io::BufReader::new(from);
        let mut line = vec![];
        while from.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            if tx.send(String::from_utf8_lossy(&line).trim_end().to_string()).is_err() {
                break;
            }
            line.clear();
        }
    });
    rx
}

/// "listen": what is heard in a file, as JSON (slow the first time while the add-on loads its models).
pub fn listen(path: &str) -> Option<Value> {
    let o = job("listen", &[("file", path.to_string())])?.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).output().ok()?;
    if !o.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&o.stdout);
    let start = text.find('{')?;
    serde_json::from_str(&text[start..]).ok()
}

/// What the chat is told about the installed add-ons: each one's name, what it does and its maker's notes for the
/// AI (the catalog's `guide`). Empty when none is installed, so the prompt stays the same until something changes.
pub fn prompt_section() -> String {
    let recs = installed();
    if recs.is_empty() {
        return String::new();
    }
    let mut s = String::from("\n\n## Installed add-ons on this computer\n");
    for r in &recs {
        let id = r["id"].as_str().unwrap_or("");
        let mut line = format!("- {} ({id})", r["name"].as_str().unwrap_or(id));
        let d = r["description"].as_str().unwrap_or("");
        if !d.is_empty() {
            line.push_str(&format!(": {d}"));
        }
        if r["files"].as_array().is_none_or(Vec::is_empty) {
            line.push_str(&format!(" Folder: {} (its programs are on your PATH by name).", dir().join(id).display()));
        }
        if r["mcp"].is_object() {
            line.push_str(&format!(" Its tools are mcp__{id}__..."));
        }
        let jobs: Vec<&str> = r["provides"].as_object().map(|o| o.keys().map(String::as_str).collect()).unwrap_or_default();
        if !jobs.is_empty() {
            line.push_str(&format!(" It does Lara's {} job(s).", jobs.join(", ")));
        }
        s.push_str(&line);
        s.push('\n');
        let g = r["guide"].as_str().unwrap_or("").trim();
        if !g.is_empty() {
            s.push_str(&format!("  How to use it: {g}\n"));
        }
    }
    s
}

/// The MCP servers of installed add-ons, for Lara's chat.
pub fn mcp_servers() -> Vec<crate::mcp::ServerConfig> {
    if std::env::var("LARA_NO_ADDONS").is_ok() {
        return vec![];
    }
    installed()
        .into_iter()
        .filter_map(|r| {
            let id = r["id"].as_str()?.to_string();
            let m = &r["mcp"];
            let exe = program(&id, m["command"].as_str()?)?;
            Some(crate::mcp::ServerConfig {
                name: id.clone(),
                command: Some(exe.display().to_string()),
                args: strings(&m["args"]),
                env: r["env"].as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect()).unwrap_or_default(),
                url: None,
                headers: vec![],
                timeout: std::time::Duration::from_secs_f64(m["timeout"].as_f64().unwrap_or(120.0).clamp(1.0, 3600.0)),
                cwd: Some(dir().join(&id)),
                hide: strings(&m["hide"]),
            })
        })
        .collect()
}

/// The add-on list, from the website: the full list with a Lara account, otherwise the essentials. It travels encrypted
/// for this request alone (see `seal`), is checked against the list's Ed25519 public key, and the full list is kept,
/// encrypted, for when the website cannot be reached.
fn remote_list() -> Result<String, String> {
    let (site, key) = crate::account::catalog_source();
    if site.is_empty() || key.is_empty() {
        return Err("This copy of Lara is not set up to get the add-on list.".into());
    }
    let request = crate::seal::Request::new()?;
    let mut c = Command::new("curl");
    quiet(&mut c).args(["-sS", "--fail", "--max-time", "15", "-H", &format!("X-Lara-Key: {}", request.public_key()), "-K", "-", &format!("{site}/api/lc")]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut child = c.spawn().map_err(|e| format!("Lara could not start curl ({e})."))?;
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().ok_or("curl did not start.")?;
        if let Some(t) = crate::account::token() {
            let _ = stdin.write_all(format!("header = \"Authorization: Bearer {}\"\n", t.replace(['"', '\\', '\r', '\n'], "")).as_bytes());
        }
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("The add-on list could not be reached.".into());
    }
    let v: Value = serde_json::from_slice(&request.open(&out.stdout)?).map_err(|_| "The add-on list could not be read.".to_string())?;
    let payload = verified(&v, &key)?;
    if serde_json::from_str::<Value>(&payload).is_ok_and(|p| p["signIn"] == true) {
        return Ok(payload);
    }
    let _ = std::fs::create_dir_all(crate::settings::data_dir());
    if let Some(kept) = crate::seal::protect(v.to_string().as_bytes()) {
        let _ = std::fs::write(cached_list(), kept);
    }
    Ok(payload)
}

fn cached_list() -> PathBuf {
    crate::settings::data_dir().join("addons.dat")
}

/// The payload of a signed list `{payload, sig}`, when the signature is the key's.
fn verified(v: &Value, key_hex: &str) -> Result<String, String> {
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};
    let bad = || "The add-on list is not signed by Lara.".to_string();
    let payload = v["payload"].as_str().ok_or_else(bad)?;
    let sig = crate::genai::decode_base64(v["sig"].as_str().ok_or_else(bad)?).map_err(|_| bad())?;
    let key: Vec<u8> = (0..key_hex.len()).step_by(2).filter_map(|i| u8::from_str_radix(key_hex.get(i..i + 2)?, 16).ok()).collect();
    let key = VerifyingKey::from_bytes(&key.try_into().map_err(|_| bad())?).map_err(|_| bad())?;
    let sig = Signature::from_slice(&sig).map_err(|_| bad())?;
    key.verify(payload.as_bytes(), &sig).map_err(|_| bad())?;
    Ok(payload.to_string())
}

/// The suggestions, each marked with whether it is installed. `LARA_ADDONS_URL` points at a plain list (tests).
pub fn catalog() -> Result<Value, String> {
    let text = match std::env::var("LARA_ADDONS_URL").ok().filter(|u| !u.trim().is_empty()) {
        Some(u) => fetch_text(u.trim())?,
        None => match remote_list() {
            Ok(t) => t,
            Err(e) => {
                // The copy kept from the last time, checked again.
                let (_, key) = crate::account::catalog_source();
                std::fs::read(cached_list()).ok().and_then(|b| crate::seal::unprotect(&b)).and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| verified(&v, &key).ok()).ok_or(e)?
            }
        },
    };
    let list: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| "The list of add-ons could not be read.".to_string())?;
    let have = installed_ids();
    let items: Vec<Value> = clean(&list)
        .into_iter()
        .map(|mut x| {
            x["installed"] = json!(have.iter().any(|h| x["id"] == *h));
            x
        })
        .collect();
    Ok(json!({ "addons": items, "note": list["note"].as_str().unwrap_or(""), "signIn": list["signIn"] == true }))
}

/// An entry as it is shown when an add-on is offered.
fn brief(x: &Value) -> Value {
    let mut b = json!({});
    for k in ["id", "name", "by", "description", "category", "size", "licence", "terms", "homepage", "installed"] {
        b[k] = x[k].clone();
    }
    b
}

/// The suggestion that does a job for Lara, to offer when nothing installed does it.
pub fn offer(slot: &str) -> Result<Value, String> {
    let list = catalog()?;
    list["addons"].as_array().into_iter().flatten().find(|a| a["provides"][slot].is_array()).cloned().ok_or_else(|| "There is no add-on for this yet.".into())
}

/// The entry with this id on the list.
pub fn entry(id: &str) -> Result<Value, String> {
    catalog()?["addons"].as_array().into_iter().flatten().find(|a| a["id"] == id).cloned().ok_or_else(|| format!("There is no add-on called {id} on the list."))
}

/// Suggestions that fit a need given in words, best first (all of them when nothing is asked).
pub fn find(need: &str) -> Result<Vec<Value>, String> {
    // Words are compared by how they start, so that "removing" finds "removes".
    let split = |t: &str| -> Vec<String> { t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(|w| w.chars().take(5).collect()).collect() };
    let words: Vec<String> = split(need).into_iter().filter(|w| !["the", "and", "for", "with", "from", "into", "that", "this", "need", "make", "video"].contains(&w.as_str())).collect();
    let list = catalog()?;
    let mut found: Vec<(usize, Value)> = list["addons"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| {
            let has = |k: &str, w: &str| a[k].as_str().is_some_and(|t| split(t).iter().any(|x| x == w));
            let score = words.iter().map(|w| 3 * has("name", w) as usize + 2 * has("description", w) as usize + has("category", w) as usize + has("guide", w) as usize).sum();
            (score, brief(a))
        })
        .filter(|(score, _)| words.is_empty() || *score > 0)
        .collect();
    found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    Ok(found.into_iter().map(|(_, a)| a).take(if words.is_empty() { 60 } else { 6 }).collect())
}

fn installed_ids() -> Vec<String> {
    installed().iter().filter_map(|x| x["id"].as_str().map(str::to_string)).collect()
}

/// What is installed: the record of each add-on folder.
pub fn installed() -> Vec<Value> {
    let Ok(rd) = std::fs::read_dir(dir()) else { return vec![] };
    let mut v: Vec<Value> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let rec = std::fs::read_to_string(e.path().join(RECORD)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
            let id = e.file_name().to_string_lossy().to_string();
            valid_id(&id).then(|| rec.unwrap_or_else(|| json!({ "id": id, "name": id })))
        })
        .collect();
    v.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    v
}

/// Set to stop the install under way.
static STOP: AtomicBool = AtomicBool::new(false);

pub fn stop_install() {
    STOP.store(true, Ordering::SeqCst);
}

fn stopped() -> Result<(), String> {
    if STOP.load(Ordering::SeqCst) { Err("Stopped.".into()) } else { Ok(()) }
}

/// Download a file and say how far it is. A dropped connection is picked up where it stopped.
fn download(url: &str, to: &Path, label: &str, say: &dyn Fn(&str)) -> Result<(), String> {
    let head = quiet(Command::new("curl").args(["-sIL", "--max-time", "20", url])).stdin(Stdio::null()).output().map_err(|e| format!("Lara could not start curl ({e})."))?;
    let head = String::from_utf8_lossy(&head.stdout).to_lowercase();
    let total = head.lines().filter_map(|l| l.strip_prefix("content-length:")?.trim().parse::<u64>().ok()).last().filter(|n| *n > 0);
    let mut resume = to.is_file();
    let mut shown = String::new();
    for _ in 0..6 {
        let mut c = Command::new("curl");
        quiet(&mut c).args(["-sSL", "--fail", "--connect-timeout", "30", "--speed-limit", "1000", "--speed-time", "60"]);
        if resume {
            c.args(["-C", "-"]);
        }
        let mut child = c.arg("-o").arg(to).arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("Lara could not start curl ({e})."))?;
        let done = loop {
            if let Some(done) = child.try_wait().map_err(|e| e.to_string())? {
                break done;
            }
            if let Err(e) = stopped() {
                crate::apps::kill(&mut child);
                return Err(e);
            }
            std::thread::sleep(Duration::from_millis(300));
            let have = std::fs::metadata(to).map(|m| m.len()).unwrap_or(0);
            let now = match total {
                Some(t) => format!("{label}: {}% of {} MB", (have * 100 / t).min(100), t.div_ceil(1_000_000)),
                None => format!("{label}: {} MB", have / 1_000_000),
            };
            if now != shown {
                say(&now);
                shown = now;
            }
        };
        match done.code() {
            Some(0) => return Ok(()),
            // The address does not exist or refuses: trying again changes nothing.
            Some(22) if !resume => break,
            // The server cannot resume, or the file here is not the start of the one there.
            Some(22 | 33 | 36) => {
                let _ = std::fs::remove_file(to);
                resume = false;
            }
            _ => resume = to.is_file(),
        }
    }
    Err(format!("{label}: the download failed. Check the internet connection and try again."))
}

fn sha256_of(file: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    std::io::copy(&mut std::fs::File::open(file).ok()?, &mut h).ok()?;
    Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Install one add-on: its maker's download, Lara's helper files for it, its models, and its own Python packages.
pub fn install(entry: &Value, say: &dyn Fn(&str)) -> Result<Value, String> {
    let entry = clean(&json!({ "addons": [entry] })).pop().ok_or("That add-on's details are not complete.")?;
    STOP.store(false, Ordering::SeqCst);
    let id = entry["id"].as_str().unwrap_or_default().to_string();
    let name = entry["name"].as_str().unwrap_or(&id).to_string();
    let url = entry["download"].as_str().unwrap_or_default().to_string();
    let root = dir();
    std::fs::create_dir_all(&root).map_err(|e| format!("Lara could not make its add-ons folder ({e})."))?;
    let target = root.join(&id);
    let work = root.join(format!(".{id}.download"));
    // Models already downloaded are kept here when an install is stopped, so that the next one goes on from there.
    let parts = root.join(format!(".{id}.parts"));
    let mut models = vec![];
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let result = (|| {
        let file = url.split('?').next().unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
        let content = work.join("files");
        std::fs::create_dir_all(&content).map_err(|e| e.to_string())?;
        // A single program (an .exe) is put in place as it is; anything else is a zip to unpack.
        let content = if url.is_empty() {
            content
        } else if file.to_ascii_lowercase().ends_with(".exe") {
            if !valid_program(&file) {
                return Err("That download has an odd file name.".into());
            }
            download(&url, &content.join(&file), &format!("Downloading {name}"), say)?;
            content
        } else {
            let zip = work.join("addon.zip");
            download(&url, &zip, &format!("Downloading {name}"), say)?;
            unpack(&zip, &content)?;
            // A repository archive holds one top folder: use what is inside it.
            let top: Vec<PathBuf> = std::fs::read_dir(&content).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
            if top.len() == 1 && top[0].is_dir() { top[0].clone() } else { content }
        };
        let _ = std::fs::remove_dir_all(&target);
        std::fs::rename(&content, &target).map_err(|e| format!("Lara could not put the add-on in place ({e})."))?;
        let helpers = entry["files"].as_array().cloned().unwrap_or_default();
        for f in &helpers {
            std::fs::write(target.join(f["name"].as_str().unwrap_or_default()), f["text"].as_str().unwrap_or_default()).map_err(|e| e.to_string())?;
        }
        for f in entry["fetch"].as_array().into_iter().flatten() {
            let (to, sum) = (target.join(f["to"].as_str().unwrap_or_default()), f["sha256"].as_str().unwrap_or_default().to_lowercase());
            std::fs::create_dir_all(&parts).map_err(|e| e.to_string())?;
            let part = parts.join(&sum);
            if sha256_of(&part).as_deref() != Some(&sum) {
                download(f["url"].as_str().unwrap_or_default(), &part, "Downloading its model", say)?;
                if sha256_of(&part).as_deref() != Some(&sum) {
                    let _ = std::fs::remove_file(&part);
                    return Err(format!("A file for {name} is not the one Lara expects, so it was not installed."));
                }
            }
            models.push((part, to));
        }
        setup(&target, &entry["setup"], &entry["env"], say)?;
        for (part, to) in &models {
            std::fs::create_dir_all(to.parent().unwrap_or(&target)).and_then(|_| std::fs::rename(part, to)).map_err(|e| e.to_string())?;
        }
        let program = entry["setup"].is_object() || !helpers.is_empty() || file.to_ascii_lowercase().ends_with(".exe") || entry["provides"].as_object().is_some_and(|o| !o.is_empty());
        let mut rec = entry.clone();
        rec["installed"] = json!(true);
        rec["files"] = json!(helpers.iter().map(|f| f["name"].clone()).collect::<Vec<_>>());
        rec["kind"] = json!(if program { "program" } else { kind_of(&target) });
        rec["installedAt"] = json!(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
        std::fs::write(target.join(RECORD), serde_json::to_string_pretty(&rec).unwrap_or_default()).map_err(|e| e.to_string())?;
        Ok(rec)
    })();
    let _ = std::fs::remove_dir_all(&work);
    if result.is_ok() {
        let _ = std::fs::remove_dir_all(&parts);
    } else if !target.join(RECORD).is_file() {
        // Half an add-on would look installed.
        let _ = std::fs::remove_dir_all(&target);
    }
    result
}

/// Unpack a zip. tar (bsdtar, in Windows 10 and later, macOS and most Linux) reads zip files and refuses paths that
/// leave the folder. On Windows it is the tar that comes with Windows, not another one that may be on the PATH.
fn unpack(zip: &Path, to: &Path) -> Result<(), String> {
    let tar = std::env::var("SystemRoot").ok().map(|r| PathBuf::from(r).join("System32").join("tar.exe")).filter(|p| cfg!(windows) && p.is_file()).unwrap_or_else(|| PathBuf::from("tar"));
    let ok = quiet(Command::new(tar).arg("-xf").arg(zip).arg("-C").arg(to)).status().map_err(|e| format!("Lara could not start tar ({e})."))?;
    // A repository can hold links Windows cannot make; what could be unpacked is kept.
    let some = std::fs::read_dir(to).map(|mut rd| rd.next().is_some()).unwrap_or(false);
    if ok.success() || some { Ok(()) } else { Err("The download could not be unpacked.".into()) }
}

/// Set up an add-on that is a program: a private Python environment inside its folder, its packages, then its own
/// set-up commands. Runs only when the person installs it.
fn setup(home: &Path, s: &Value, env: &Value, say: &dyn Fn(&str)) -> Result<(), String> {
    let python = strings(&s["python"]);
    let after = s["after"].as_array().cloned().unwrap_or_default();
    if python.is_empty() && after.is_empty() {
        return Ok(());
    }
    // `hear` gets each line the program writes and says what to show for it.
    let run = |label: &str, c: &mut Command, hear: &mut dyn FnMut(&str) -> Option<String>| -> Result<(), String> {
        say(label);
        if let Some(e) = env.as_object() {
            for (k, v) in e {
                c.env(k, v.as_str().unwrap_or(""));
            }
        }
        let mut child = quiet(c).current_dir(home).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{label}: could not start ({e})."))?;
        let lines = lines_of(child.stderr.take());
        let mut last = String::new();
        loop {
            match lines.recv_timeout(Duration::from_millis(300)) {
                Ok(l) if !l.trim().is_empty() => {
                    if let Some(show) = hear(l.trim()) {
                        say(&show);
                    }
                    last = l;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
            if let Err(e) = stopped() {
                crate::apps::kill(&mut child);
                return Err(e);
            }
        }
        if child.wait().map_err(|e| e.to_string())?.success() { Ok(()) } else { Err(format!("{label} failed: {}", last.trim())) }
    };
    let venv = home.join("venv");
    let py = if cfg!(windows) { venv.join("Scripts").join("python.exe") } else { venv.join("bin").join("python") };
    if !python.is_empty() {
        let uv = crate::apps::uv(say)?;
        crate::apps::git_for(&python.join("\n"), say)?;
        if !py.is_file() {
            // uv brings its own Python when the computer has none.
            run("Preparing", Command::new(&uv).args(["venv", "--python", "3.12"]).arg(&venv), &mut |_| None)?;
        }
        let mut c = Command::new(&uv);
        c.args(["pip", "install", "--no-progress", "--python"]).arg(&py).args(&python);
        if let Some(path) = path_with_programs() {
            c.env("PATH", path);
        }
        let (mut all, mut have) = (0, 0);
        run("Installing its packages", &mut c, &mut |l| {
            all += l.starts_with("Downloading ") as usize;
            have += l.starts_with("Downloaded ") as usize;
            if l.starts_with("Prepared ") {
                return Some("Installing its packages: unpacking".into());
            }
            (all > 0 && have < all).then(|| format!("Installing its packages: {have} of {all} downloaded"))
        })?;
    }
    let id = home.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    for c in after {
        let line = strings(&c);
        let exe = program(&id, &line[0]).ok_or(format!("The add-on has no program called {}.", line[0]))?;
        run("Finishing set-up", Command::new(exe).args(&line[1..]), &mut |_| None)?;
    }
    Ok(())
}

/// Remove an installed add-on and its folder.
pub fn remove(id: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err("That is not an add-on name.".into());
    }
    let p = dir().join(id);
    if !p.is_dir() {
        return Err("That add-on is not installed.".into());
    }
    std::fs::remove_dir_all(&p).map_err(|e| format!("Lara could not remove it ({e})."))
}

/// Whether the person has already been offered the suggestions (they are offered once, before the first AI request).
pub fn offered() -> bool {
    dir().join(".offered").exists()
}

pub fn mark_offered() -> Result<(), String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    std::fs::write(dir().join(".offered"), b"1").map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------------------------
// Discover: searching GitHub for skills and workflows, reading a README, installing a repository, and
// workflows (ICM workspaces: numbered stage folders, each with a CONTEXT.md contract).

pub(crate) fn cache_file(kind: &str, key: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    crate::settings::cache_dir().join("discover").join(format!("{kind}-{:016x}.json", h.finish()))
}

pub(crate) fn cached(file: &std::path::Path, hours: u64) -> Option<Value> {
    let young = std::fs::metadata(file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map(|a| a.as_secs() < hours * 3600).unwrap_or(false);
    young.then(|| std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok())).flatten()
}

pub(crate) fn keep(file: &std::path::Path, v: &Value) {
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(file, v.to_string());
}

/// A GitHub sign-in for GitHub's API (5,000 requests an hour instead of 60): `LARA_GITHUB_TOKEN`, else the GitHub
/// CLI's own sign-in when the person has one. It is sent only to api.github.com.
fn github_token() -> Option<String> {
    static T: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        std::env::var("LARA_GITHUB_TOKEN").ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).or_else(|| {
            let o = quiet(Command::new("gh").args(["auth", "token"])).stdin(std::process::Stdio::null()).output().ok()?;
            let t = String::from_utf8_lossy(&o.stdout).trim().to_string();
            (o.status.success() && !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then_some(t)
        })
    })
    .clone()
}

pub(crate) fn github_get(url: &str, raw: bool) -> Result<String, String> {
    let mut c = Command::new("curl");
    c.args(["-sSL", "--max-time", "25", "-H", "User-Agent: Lara", "-H"]).arg(if raw { "Accept: application/vnd.github.raw" } else { "Accept: application/vnd.github+json" });
    // The sign-in goes to curl on its input, not on the command line where other programs could read it.
    c.args(["-K", "-", "-w", "\n%{http_code}"]).arg(url).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let mut child = quiet(&mut c).spawn().map_err(|e| format!("Lara could not start curl ({e})."))?;
    if let Some(mut i) = child.stdin.take() {
        use std::io::Write;
        if let Some(t) = github_token() {
            let _ = i.write_all(format!("header = \"Authorization: Bearer {t}\"\n").as_bytes());
        }
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let (body, code) = text.rsplit_once('\n').unwrap_or((&text, "0"));
    match code.trim() {
        "200" => Ok(body.to_string()),
        "403" | "429" => Err("GitHub asks Lara to slow down. Wait a minute and try again.".into()),
        "404" => Err("GitHub has no such page.".into()),
        _ => Err("Lara could not reach GitHub. Check the internet connection.".into()),
    }
}

fn enc_q(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.:".contains(&b) { (b as char).to_string() } else if b == b' ' { "+".into() } else { format!("%{b:02X}") }).collect()
}

/// A GitHub repository named in a search: a link (`https://github.com/owner/name`, `.git` or not) or `owner/name`.
pub fn repo_in(q: &str) -> Option<String> {
    let q = q.trim().trim_end_matches('/');
    let rest = q.split("github.com/").nth(1).unwrap_or(q);
    let mut parts = rest.split(['/', '?', '#']);
    let (owner, name) = (parts.next()?, parts.next()?.trim_end_matches(".git"));
    let repo = format!("{owner}/{name}");
    (q.contains("github.com/") || (!q.contains(' ') && q.matches('/').count() == 1)).then_some(repo).filter(|r| valid_repo(r))
}

fn repo_item(x: &Value, have: &[Value]) -> Value {
    let full = x["full_name"].as_str().unwrap_or("");
    json!({
        "repo": full, "name": x["name"], "by": x["owner"]["login"], "description": x["description"].as_str().unwrap_or(""),
        "stars": x["stargazers_count"], "licence": x["license"]["spdx_id"].as_str().filter(|l| *l != "NOASSERTION").unwrap_or(""),
        "updated": x["pushed_at"], "homepage": x["html_url"], "topics": x["topics"],
        "installed": have.iter().any(|r| r["repo"] == full),
    })
}

/// Search all of GitHub for repositories (`scope` "skills" keeps to repositories tagged as agent skills). A pasted
/// link or `owner/name` finds that repository. Answers are kept for an hour.
pub fn github_search(q: &str, scope: &str) -> Result<Value, String> {
    let have = installed();
    if let Some(repo) = repo_in(q) {
        let text = github_get(&format!("https://api.github.com/repos/{repo}"), false)?;
        let x: Value = serde_json::from_str(&text).map_err(|_| "GitHub's answer could not be read.".to_string())?;
        return Ok(json!({ "total": 1, "items": [repo_item(&x, &have)] }));
    }
    let words: String = q.chars().filter(|c| c.is_alphanumeric() || " -_.".contains(*c)).take(120).collect();
    let words = words.trim();
    let query = match (scope, words.is_empty()) {
        ("skills", true) => "topic:agent-skills".to_string(),
        ("skills", false) => format!("{words} topic:agent-skills"),
        (_, true) => return Err("Type what you are looking for.".into()),
        (_, false) => words.to_string(),
    };
    let file = cache_file("search", &query);
    if let Some(v) = cached(&file, 1) {
        return Ok(v);
    }
    let text = github_get(&format!("https://api.github.com/search/repositories?q={}&sort=stars&order=desc&per_page=30", enc_q(&query)), false)?;
    let raw: Value = serde_json::from_str(&text).map_err(|_| "GitHub's answer could not be read.".to_string())?;
    let items: Vec<Value> = raw["items"].as_array().map(|a| a.iter().map(|x| repo_item(x, &have)).collect()).unwrap_or_default();
    let v = json!({ "total": raw["total_count"], "items": items });
    keep(&file, &v);
    Ok(v)
}

/// A repository's README as text (kept for a day), for reading inside Lara before installing.
pub fn github_readme(repo: &str) -> Result<String, String> {
    if !valid_repo(repo) {
        return Err("That is not a GitHub repository name.".into());
    }
    let file = cache_file("readme", repo);
    if let Some(v) = cached(&file, 24) {
        return Ok(v.as_str().unwrap_or("").to_string());
    }
    let text = github_get(&format!("https://api.github.com/repos/{repo}/readme"), true)?;
    let text: String = text.chars().take(120_000).collect();
    keep(&file, &json!(text));
    Ok(text)
}

pub(crate) fn valid_repo(repo: &str) -> bool {
    let mut parts = repo.split('/');
    let ok = |s: Option<&str>| s.is_some_and(|s| !s.is_empty() && s.len() <= 100 && s != "." && s != ".." && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)));
    ok(parts.next()) && ok(parts.next()) && parts.next().is_none()
}

/// Install a repository found on GitHub: its newest files, from GitHub, into Lara's add-ons. Nothing in it is run.
pub fn install_repo(repo: &str, licence: &str, description: &str, say: &dyn Fn(&str)) -> Result<Value, String> {
    if !valid_repo(repo) {
        return Err("That is not a GitHub repository name.".into());
    }
    let (owner, name) = repo.split_once('/').unwrap_or(("", repo));
    let base: String = name.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect::<String>().trim_matches('-').chars().take(50).collect();
    let mut id = if base.is_empty() { "addon".to_string() } else { base };
    if installed().iter().any(|r| r["id"] == id.as_str() && r["repo"] != repo) {
        id = format!("{id}-{}", owner.to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).take(12).collect::<String>());
    }
    let entry = json!({
        "id": id, "name": name, "by": owner, "description": description, "category": "From GitHub",
        "licence": if licence.is_empty() { "No licence given (ask the maker before using it in paid work)" } else { licence },
        "homepage": format!("https://github.com/{repo}"), "download": format!("https://github.com/{repo}/archive/HEAD.zip"),
    });
    let mut rec = install(&entry, say)?;
    rec["repo"] = json!(repo);
    std::fs::write(dir().join(&id).join(RECORD), serde_json::to_string_pretty(&rec).unwrap_or_default()).map_err(|e| e.to_string())?;
    Ok(rec)
}

/// What an installed folder is: a workflow (an ICM workspace: an entry file plus stage folders), skills (it holds
/// SKILL.md files) or reference material.
pub fn kind_of(home: &std::path::Path) -> &'static str {
    let has = |n: &str| home.join(n).is_file();
    let stages = home.join("stages").is_dir()
        || std::fs::read_dir(home).map(|rd| rd.flatten().any(|e| e.path().is_dir() && e.file_name().to_string_lossy().chars().take(2).all(|c| c.is_ascii_digit()))).unwrap_or(false);
    if (has("AGENTS.md") || has("CONTEXT.md")) && stages {
        return "workflow";
    }
    let mut found = vec![];
    crate::agent::skill_dirs_in(home, 0, &mut found);
    if !found.is_empty() {
        "skills"
    } else if has("lara-addon.json") && home.read_dir().map(|rd| rd.flatten().any(|e| e.path().extension().is_some_and(|x| x == "exe"))).unwrap_or(false) {
        "program"
    } else {
        "reference"
    }
}

/// Lara's own workflows: `workflows` beside Lara (or in the source tree, a few folders up).
fn builtin_dir() -> Option<PathBuf> {
    let me = crate::settings::install_dir()?;
    let mut d = Some(me.as_path());
    // Cargo keeps test programs up to six folders below the source tree.
    for _ in 0..7 {
        let here = d?;
        let w = here.join("workflows");
        if w.join("README.md").is_file() {
            return Some(w);
        }
        d = here.parent();
    }
    None
}

fn builtin_workflows() -> Vec<Value> {
    let Some(root) = builtin_dir() else { return vec![] };
    let Ok(rd) = std::fs::read_dir(&root) else { return vec![] };
    let mut v: Vec<Value> = rd
        .flatten()
        .filter(|e| e.path().join("AGENTS.md").is_file())
        .map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let text = std::fs::read_to_string(e.path().join("AGENTS.md")).unwrap_or_default();
            let title = text.lines().find_map(|l| l.strip_prefix("# ")).unwrap_or(&name).replace(" (Lara workflow)", "");
            let about = text.lines().skip_while(|l| !l.trim().is_empty()).skip(1).take_while(|l| !l.trim().is_empty()).collect::<Vec<_>>().join(" ");
            // Only what is said to people: the paragraph's instructions to the AI ("You are Lara's AI...") stay out.
            let about = about.split("You are ").next().unwrap_or("").trim().to_string();
            json!({ "id": format!("lara-{name}"), "name": title.trim(), "by": "Lara", "description": about, "category": "Lara's own",
                "licence": "Part of Lara", "kind": "workflow", "installed": true, "builtin": true })
        })
        .collect();
    v.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    v
}

/// Workflows: Lara's own, then installed ones.
pub fn workflows() -> Vec<Value> {
    let mut v = builtin_workflows();
    v.extend(installed().into_iter().filter(|r| r["kind"] == "workflow"));
    v
}

/// Start a workflow for a project: a copy of it (the factory stays as installed) in the project's Lara workspace,
/// where each run's stage outputs are written. Answers the folder and the message that starts the chat on it.
pub fn start_workflow(id: &str, work: &std::path::Path) -> Result<Value, String> {
    if !valid_id(id) {
        return Err("That is not a workflow name.".into());
    }
    let rec = workflows().into_iter().find(|r| r["id"] == id).ok_or("That workflow is not installed.")?;
    let src = match (rec["builtin"].as_bool(), id.strip_prefix("lara-"), builtin_dir()) {
        (Some(true), Some(name), Some(root)) => root.join(name),
        _ => dir().join(id),
    };
    if rec["kind"] != "workflow" {
        return Err("That add-on is not a workflow.".into());
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let run = work.join("workflows").join(format!("{id}-{stamp}"));
    copy_tree(&src, &run)?;
    let entry = if run.join("AGENTS.md").is_file() { "AGENTS.md" } else { "CONTEXT.md" };
    let name = rec["name"].as_str().unwrap_or(id);
    let message = format!(
        "Run the workflow \"{name}\" in {}. Read {entry} there first and follow it stage by stage: read only the files each stage's CONTEXT.md names, write each stage's output into its output folder, stop at every check and show me the result before going on. Edit the video with Lara's tools.",
        run.display()
    );
    Ok(json!({ "folder": run.display().to_string(), "message": message }))
}

fn copy_tree(from: &std::path::Path, to: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("Lara could not make {} ({e}).", to.display()))?;
    for e in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let name = e.file_name();
        let n = name.to_string_lossy();
        if n == ".git" || n == "node_modules" || n == "venv" || n == RECORD {
            continue;
        }
        let p = e.path();
        if p.is_dir() {
            copy_tree(&p, &to.join(&name))?;
        } else {
            std::fs::copy(&p, to.join(&name)).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against a running website (LARA_WEBSITE, LARA_CATALOG_KEY set): the signed list arrives
    /// and is kept for later. `cargo test -p lara-media live_signed_catalog -- --ignored --nocapture`
    #[test]
    fn a_mac_gets_its_own_downloads_and_no_windows_programs() {
        let e = json!({ "id": "tool", "download": "https://e.com/tool-win64.zip", "size": "9 MB", "mac": { "size": "5 MB", "arm64": { "download": "https://e.com/arm.tar.xz" }, "x64": { "download": "https://e.com/x64.tar.xz" } } });
        let m = on_mac(&e, "arm64").unwrap();
        assert_eq!((m["download"].as_str(), m["size"].as_str(), m["id"].as_str()), (Some("https://e.com/arm.tar.xz"), Some("5 MB"), Some("tool")));
        assert_eq!(on_mac(&e, "x64").unwrap()["download"], "https://e.com/x64.tar.xz");
        assert!(on_mac(&json!({ "id": "t", "download": "https://e.com/a/tool.exe" }), "arm64").is_none());
        assert!(on_mac(&json!({ "id": "t", "download": "https://github.com/me/windows-skills/archive/HEAD.zip" }), "arm64").is_some());
    }

    #[test]
    #[ignore]
    fn live_signed_catalog() {
        let _g = crate::settings::TEST_DIRS.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("lara-cat-{}", std::process::id()));
        std::env::set_var("LARA_DATA_DIR", &d);
        let c = catalog().unwrap();
        let list = c["addons"].as_array().unwrap();
        eprintln!("{} add-ons; ffmpeg: {}", list.len(), list.iter().find(|a| a["id"] == "ffmpeg").unwrap()["description"]);
        assert!(list.len() > 5);
        // Only the full list, for someone signed in, is kept.
        assert_eq!(cached_list().is_file(), c["signIn"] == false);
        if c["signIn"] == false {
            // The website away: the kept copy is used.
            std::env::set_var("LARA_WEBSITE", "http://127.0.0.1:9");
            assert_eq!(catalog().unwrap()["addons"].as_array().unwrap().len(), list.len());
        }
        std::env::remove_var("LARA_DATA_DIR");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_a_list_signed_with_the_key_is_taken() {
        use ed25519_dalek::{Signer, SigningKey};
        let sk = SigningKey::from_bytes(&[7u8; 32]);
        let key: String = sk.verifying_key().to_bytes().iter().map(|b| format!("{b:02x}")).collect();
        let payload = r#"{"version":1,"addons":[{"id":"demo","name":"Demo"}]}"#;
        let sig = crate::ai::base64(&sk.sign(payload.as_bytes()).to_bytes());
        assert_eq!(verified(&json!({ "payload": payload, "sig": sig }), &key).unwrap(), payload);
        let tampered = payload.replace("Demo", "Evil");
        assert!(verified(&json!({ "payload": tampered, "sig": sig }), &key).is_err());
        let other: String = SigningKey::from_bytes(&[9u8; 32]).verifying_key().to_bytes().iter().map(|b| format!("{b:02x}")).collect();
        assert!(verified(&json!({ "payload": payload, "sig": sig }), &other).is_err());
        assert!(verified(&json!({ "payload": payload }), &key).is_err());
    }

    /// An entry made of helper files, models and packages needs no download of its own. What could write outside its
    /// folder, or bring an unchecked file, is left out.
    #[test]
    fn helper_files_and_models_are_checked() {
        let sum = "a".repeat(64);
        let c = clean(&json!({ "addons": [
            { "id": "tool", "name": "Tool", "setup": { "python": ["numpy"] }, "terms": "Free for any use.",
              "files": [{ "name": "run.py", "text": "print(1)" }, { "name": "../run.py", "text": "x" }, { "name": "a/b.py", "text": "x" }, { "name": RECORD, "text": "{}" }],
              "fetch": [
                { "url": "https://example.com/m", "to": "models/m.onnx", "sha256": sum },
                { "url": "https://example.com/m", "to": "../m.onnx", "sha256": sum },
                { "url": "https://example.com/m", "to": "m.onnx" },
                { "url": "http://example.com/m", "to": "m.onnx", "sha256": sum },
              ],
              "provides": { "cutout": ["python", "run.py", "{in}"], "unknown": ["python"], "stems": ["C:/bad.exe"] } },
            { "id": "nothing", "name": "Nothing to install" },
        ]}));
        assert_eq!(c.len(), 1);
        assert_eq!(c[0]["kind"], "program");
        assert_eq!(c[0]["terms"], "Free for any use.");
        assert_eq!(c[0]["files"].as_array().unwrap().len(), 1);
        assert_eq!(c[0]["fetch"].as_array().unwrap().len(), 1);
        assert_eq!(c[0]["provides"].as_object().unwrap().keys().collect::<Vec<_>>(), ["cutout"]);
    }

    /// The suggestion for a job is found by the job, and for a need by its words.
    #[test]
    fn the_right_suggestion_is_offered() {
        let _g = crate::settings::TEST_DIRS.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("lara-offer-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let list = d.join("list.json");
        std::fs::write(&list, json!({ "addons": [
            { "id": "charts", "name": "Charts", "description": "Animated charts", "download": "https://example.com/c.zip" },
            { "id": "cut", "name": "Background remover", "description": "Cuts people out", "setup": { "python": ["numpy"] }, "provides": { "cutout": ["python", "c.py"] } },
        ]}).to_string()).unwrap();
        std::env::set_var("LARA_DATA_DIR", &d);
        std::env::set_var("LARA_ADDONS_URL", format!("file:///{}", list.display().to_string().replace('\\', "/")));
        let (job, none, need, all) = (offer("cutout"), offer("stems"), find("remove the background"), find(""));
        std::env::remove_var("LARA_ADDONS_URL");
        std::env::remove_var("LARA_DATA_DIR");
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(job.unwrap()["id"], "cut");
        assert!(none.is_err());
        let need = need.unwrap();
        assert_eq!((need.len(), &need[0]["id"]), (1, &json!("cut")));
        assert_eq!(all.unwrap().len(), 2);
    }

    #[test]
    fn ids_are_plain_folder_names() {
        assert!(valid_id("motion-pack_2"));
        for bad in ["", "..", "a/b", "A", "x y", "a\\b", &"a".repeat(65)] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn the_catalog_keeps_only_complete_safe_entries() {
        let list = json!({ "addons": [
            { "id": "good", "name": "Good", "download": "https://example.com/a.zip", "homepage": "https://example.com" },
            { "id": "../evil", "name": "Evil", "download": "https://example.com/a.zip" },
            { "id": "plain", "name": "Plain", "download": "http://example.com/a.zip" },
            { "id": "noname", "download": "https://example.com/a.zip" },
            { "id": "badhome", "name": "B", "download": "https://example.com/b.zip", "homepage": "javascript:alert(1)" },
        ]});
        let c = clean(&list);
        let ids: Vec<&str> = c.iter().map(|x| x["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["good", "badhome"]);
        assert_eq!(c[1]["homepage"], "");
        assert_eq!(c[0]["licence"], "See the maker's page");
    }

    #[test]
    fn tool_parts_are_kept_only_when_safe() {
        let e = json!({ "addons": [{ "id": "ears", "name": "Ears", "download": "https://example.com/a.zip",
            "setup": { "python": ["ears[mcp]"], "after": [["ears", "fetch"], ["../evil", "x"], ["C:/bin/sh"]] },
            "mcp": { "command": "ears", "args": ["mcp"], "hide": ["upload"] },
            "provides": { "listen": ["ears", "timeline", "{file}", "--json"], "format-disk": ["ears", "x"], "sound-list": ["/bin/sh", "-c"] },
            "env": { "EARS_THREADS": "3", "bad key": "x" } }] });
        let c = &clean(&e)[0];
        assert_eq!(c["setup"]["after"], json!([["ears", "fetch"]]));
        assert_eq!(c["mcp"]["hide"], json!(["upload"]));
        assert_eq!(c["provides"], json!({ "listen": ["ears", "timeline", "{file}", "--json"] }));
        assert_eq!(c["env"], json!({ "EARS_THREADS": "3" }));
        let none = &clean(&json!({ "addons": [{ "id": "x", "name": "X", "download": "https://e.com/a.zip", "mcp": { "command": "C:/x.exe" } }] }))[0];
        assert!(none["mcp"].is_null() && none["setup"].is_null());
    }

    /// A job's command line: placeholders filled, an optional one left out with its flag.
    #[test]
    fn jobs_fill_their_placeholders() {
        let _g = crate::settings::TEST_DIRS.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("lara-addon-job-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::env::set_var("LARA_DATA_DIR", &d);
        let home = dir().join("tone");
        std::fs::create_dir_all(&home).unwrap();
        let exe = if cfg!(windows) { "tone.exe" } else { "tone" };
        std::fs::write(home.join(exe), b"").unwrap();
        let rec = json!({ "id": "tone", "name": "Tone", "provides": { "sound-list": ["tone", "sfx", "list", "--kind", "{kind?}"], "sound-make": ["tone", "render", "{id}", "-o", "{out}"] } });
        std::fs::write(home.join(RECORD), rec.to_string()).unwrap();
        let args = |c: Command| c.get_args().map(|a| a.to_string_lossy().to_string()).collect::<Vec<_>>();
        assert_eq!(args(job("sound-list", &[]).unwrap()), ["sfx", "list"]);
        assert_eq!(args(job("sound-list", &[("kind", "whoosh".into())]).unwrap()), ["sfx", "list", "--kind", "whoosh"]);
        assert!(job("sound-make", &[("id", "a".into())]).is_none(), "a required value is missing");
        assert!(job("listen", &[]).is_none());
        std::env::remove_var("LARA_DATA_DIR");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The jobs and MCP servers of the add-ons installed on this computer (real programs).
    #[test]
    #[ignore]
    fn live_installed_jobs() {
        for slot in SLOTS {
            eprintln!("{slot}: {:?}", provider(slot).map(|r| r["id"].clone()));
        }
        if let Some(mut c) = job("sound-list", &[("kind", "whoosh".into())]) {
            let o = c.output().unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            eprintln!("{}", String::from_utf8_lossy(&o.stdout).chars().take(300).collect::<String>());
        }
        eprintln!("mcp: {:?}", mcp_servers().iter().map(|s| (&s.name, &s.command, &s.hide)).collect::<Vec<_>>());
        eprintln!("ffmpeg: {:?}  yt-dlp: {:?}  npx: {:?}", find_program("ffmpeg"), find_program("yt-dlp"), find_program("npx.cmd"));
        eprintln!("{}", prompt_section());
    }

    /// Lara's own workflows are found in the source tree and start as a copy in the project's workspace.
    #[test]
    fn a_workflow_starts_as_a_copy() {
        let list = workflows();
        let ex = list.iter().find(|w| w["id"] == "lara-explainer-video").expect("built-in workflow");
        assert_eq!(ex["kind"], "workflow");
        assert!(ex["description"].as_str().unwrap().contains("explainer"), "{ex}");
        let work = std::env::temp_dir().join(format!("lara-wf-{}", std::process::id()));
        let r = start_workflow("lara-explainer-video", &work).unwrap();
        let folder = std::path::PathBuf::from(r["folder"].as_str().unwrap());
        assert!(folder.join("AGENTS.md").is_file() && folder.join("stages/03-storyboard/CONTEXT.md").is_file());
        assert!(r["message"].as_str().unwrap().contains("AGENTS.md"));
        assert_eq!(kind_of(&folder), "workflow");
        let _ = std::fs::remove_dir_all(&work);
    }

    /// A real download: set LARA_ADDON_TEST_ZIP to an https zip.
    #[test]
    #[ignore]
    fn live_fresh_earshot() {
        // A fresh install of earshot from the live catalog into an empty data folder, as a new person gets it:
        // download, its own Python environment, its models, then its jobs and its MCP server.
        let _g = crate::settings::TEST_DIRS.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::var("LARA_EARSHOT_TEST_DIR").map(std::path::PathBuf::from).unwrap_or_else(|_| std::env::temp_dir().join("lara-earshot-fresh"));
        let _ = std::fs::remove_dir_all(&d);
        std::env::set_var("LARA_DATA_DIR", &d);
        let entry = catalog().unwrap()["addons"].as_array().unwrap().iter().find(|a| a["id"] == "earshot").cloned().expect("earshot in the catalog");
        let t = std::time::Instant::now();
        let rec = install(&entry, &|s| eprintln!("[{:>5.0}s] {s}", t.elapsed().as_secs_f32())).unwrap();
        eprintln!("installed in {:.0} s: {rec}", t.elapsed().as_secs_f32());
        assert_eq!(provider("sound-list").map(|r| r["id"].clone()), Some(json!("earshot")));
        let o = job("sound-list", &[("kind", "whoosh".into())]).unwrap().output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        eprintln!("sound-list: {}", String::from_utf8_lossy(&o.stdout).chars().take(300).collect::<String>());
        let wav = d.join("whoosh-test.wav");
        let o = job("sound-make", &[("id", "pro_whoosh_big/long".into()), ("out", wav.display().to_string()), ("seconds", "1.2".into())]).unwrap().output().unwrap();
        assert!(o.status.success() && wav.is_file(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        let heard = listen(&wav.display().to_string());
        eprintln!("listen: {}", heard.as_ref().map(|v| v.to_string().chars().take(400).collect::<String>()).unwrap_or_default());
        assert!(heard.is_some(), "earshot's listening gave no answer");
        let servers = mcp_servers();
        assert!(servers.iter().any(|s| s.name == "earshot" && s.hide.contains(&"llm_critique".to_string())));
        std::env::remove_var("LARA_DATA_DIR");
    }

    #[test]
    #[ignore]
    fn live_install_and_remove() {
        let _g = crate::settings::TEST_DIRS.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join("lara-addons-live");
        let _ = std::fs::remove_dir_all(&d);
        std::env::set_var("LARA_DATA_DIR", &d);
        let rec = install(&json!({ "id": "sample", "name": "Sample", "download": std::env::var("LARA_ADDON_TEST_ZIP").unwrap() }), &|s| eprintln!("{s}")).unwrap();
        assert_eq!(rec["id"], "sample");
        assert!(installed().iter().any(|x| x["id"] == "sample"));
        remove("sample").unwrap();
        assert!(installed().is_empty());
        std::env::remove_var("LARA_DATA_DIR");
    }
}
