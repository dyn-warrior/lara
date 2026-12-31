//! The person's own AI plan in Lara's chat: ChatGPT (through Codex) and Google (through the Antigravity CLI), each
//! spoken to by `lara-agent-acp.mjs` over the Agent Client Protocol, the way their makers offer it to other apps.
//! Claude plans are not offered here: Anthropic does not let other companies' apps use them (its models run in Lara's
//! chat with an API key).
//!
//! Connecting is one button: install what is missing, sign in on the maker's own page, and open a session. Only when
//! that session really opened is the app remembered as connected. Lara never sees or stores the sign-in itself.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

const ADAPTER: &str = "@agentclientprotocol/codex-acp";

/// (id, name in the chat, what it runs on)
pub const APPS: &[(&str, &str, &str)] = &[("codex", "ChatGPT", "Your ChatGPT plan"), ("gemini", "Gemini", "Your Google account")];

pub fn name(app: &str) -> &'static str {
    APPS.iter().find(|a| a.0 == app).map(|a| a.1).unwrap_or("The AI app")
}

fn record() -> PathBuf {
    crate::settings::data_dir().join("agent-apps.json")
}

fn records() -> Value {
    std::fs::read_to_string(record()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(json!({}))
}

fn set_record(app: &str, on: bool) {
    let mut r = records();
    r[app] = json!(on);
    let _ = std::fs::create_dir_all(crate::settings::data_dir());
    let _ = std::fs::write(record(), r.to_string());
}

/// The Antigravity command: where Google's installer puts it, where the Antigravity app keeps it, or the PATH.
fn agy() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "agy.exe" } else { "agy" };
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    let mut places: Vec<PathBuf> = vec![];
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        places.push(PathBuf::from(l).join("agy").join("bin").join(exe));
    }
    if let Some(h) = home {
        places.push(h.join(".local").join("bin").join(exe));
        places.push(h.join(".gemini").join("bin").join(exe));
    }
    places.extend(std::env::var_os("PATH").map(|p| std::env::split_paths(&p).map(|d| d.join(exe)).collect::<Vec<_>>()).unwrap_or_default());
    places.into_iter().find(|p| p.is_file())
}

fn adapter_dir() -> PathBuf {
    crate::settings::data_dir().join("tools").join("codex-acp")
}

/// The Codex adapter's program (it brings its own copy of Codex).
fn adapter() -> Option<PathBuf> {
    let dir = adapter_dir().join("node_modules").join("@agentclientprotocol").join("codex-acp");
    let pkg: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("package.json")).ok()?).ok()?;
    let bin = pkg["bin"].as_str().or_else(|| pkg["bin"]["codex-acp"].as_str())?;
    Some(dir.join(bin)).filter(|p| p.is_file())
}

/// How the app is started, when it is installed.
pub fn command(app: &str) -> Option<Vec<String>> {
    match app {
        "gemini" => agy().map(|p| vec![p.display().to_string(), "acp".into()]),
        "codex" => {
            let entry = adapter()?;
            let node = crate::apps::node(None).map(|(d, _)| d.join(if cfg!(windows) { "node.exe" } else { "node" })).filter(|p| p.is_file()).unwrap_or_else(crate::claude::node_exe);
            Some(vec![node.display().to_string(), entry.display().to_string()])
        }
        _ => None,
    }
}

fn installed(app: &str) -> bool {
    match app {
        "gemini" => agy().is_some(),
        "codex" => adapter().is_some(),
        _ => false,
    }
}

/// Connected: installed, and a session opened with the person's sign-in the last time it was tried.
pub fn connected(app: &str) -> bool {
    records()[app] == true && installed(app)
}

pub fn status() -> Value {
    json!(APPS.iter().map(|(id, name, on)| json!({ "id": id, "name": name, "on": on, "installed": installed(id), "connected": connected(id) })).collect::<Vec<_>>())
}

/// The sign-in ended (a chat turn was refused), or the person pressed Disconnect.
pub fn forget(app: &str) {
    set_record(app, false);
}

fn run(c: &mut Command, what: &str, cancel: &AtomicBool) -> Result<(), String> {
    let log = std::env::temp_dir().join(format!("lara-install-{}.log", std::process::id()));
    let f = std::fs::File::create(&log).map_err(|e| e.to_string())?;
    let mut child = crate::addons::quiet(c).stdin(Stdio::null()).stdout(Stdio::null()).stderr(f).spawn().map_err(|e| format!("{what} could not be installed ({e})."))?;
    let ok = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s.success();
        }
        if cancel.load(Ordering::SeqCst) {
            crate::apps::kill(&mut child);
            let _ = std::fs::remove_file(&log);
            return Err("Stopped.".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    };
    let said = std::fs::read_to_string(&log).unwrap_or_default();
    let _ = std::fs::remove_file(&log);
    if ok {
        return Ok(());
    }
    let last = said.lines().rev().find(|l| !l.trim().is_empty() && !l.contains("npm notice") && !l.contains("complete log")).unwrap_or("").chars().take(240).collect::<String>();
    Err(format!("{what} could not be installed. {last}"))
}

fn install(app: &str, say: &dyn Fn(&str), cancel: &AtomicBool) -> Result<(), String> {
    match app {
        "codex" => {
            let node_dir = match crate::apps::node(Some((20, 0))) {
                Some((d, _)) => d,
                None => {
                    say("Installing Node.js…");
                    let list = crate::addons::catalog()?;
                    let entry = list["addons"].as_array().and_then(|a| a.iter().find(|x| x["id"] == "nodejs").cloned()).ok_or("This needs Node.js. Install it from nodejs.org and press Connect again.")?;
                    crate::addons::install(&entry, &|_| {})?;
                    crate::apps::node(Some((20, 0))).map(|(d, _)| d).ok_or("Node.js was installed but could not be started.")?
                }
            };
            say("Installing Codex, OpenAI's app for ChatGPT plans…");
            let dir = adapter_dir();
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let mut c = Command::new(node_dir.join(if cfg!(windows) { "npm.cmd" } else { "npm" }));
            c.args(["install", "--no-audit", "--no-fund", "--prefix"]).arg(&dir).arg(format!("{ADAPTER}@latest")).current_dir(&dir).env("PATH", crate::apps::path_env(&[node_dir.clone()]));
            run(&mut c, "Codex", cancel)
        }
        "gemini" => {
            // Google's own installer, from its website.
            say("Installing Antigravity, Google's app for its AI plans…");
            #[cfg(windows)]
            {
                let ps1 = std::env::temp_dir().join(format!("antigravity-install-{}.ps1", std::process::id()));
                let mut get = Command::new("curl");
                get.args(["-fsSL", "--max-time", "60", "-o"]).arg(&ps1).arg("https://antigravity.google/cli/install.ps1");
                run(&mut get, "Antigravity", cancel)?;
                let mut c = Command::new("powershell");
                c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]).arg(&ps1);
                let r = run(&mut c, "Antigravity", cancel);
                let _ = std::fs::remove_file(&ps1);
                r
            }
            #[cfg(not(windows))]
            {
                let sh = std::env::temp_dir().join(format!("antigravity-install-{}.sh", std::process::id()));
                let mut get = Command::new("curl");
                get.args(["-fsSL", "--max-time", "60", "-o"]).arg(&sh).arg("https://antigravity.google/cli/install.sh");
                run(&mut get, "Antigravity", cancel)?;
                let r = run(Command::new("bash").arg(&sh), "Antigravity", cancel);
                let _ = std::fs::remove_file(&sh);
                r
            }
        }
        _ => Err("Lara does not know that app.".into()),
    }
}

/// Install what is missing, sign in, and prove it by opening a session. `say` gets a line for each step.
pub fn connect(app: &str, say: &dyn Fn(&str), cancel: &AtomicBool) -> Result<String, String> {
    if !APPS.iter().any(|a| a.0 == app) {
        return Err("Lara does not know that app.".into());
    }
    if !installed(app) {
        install(app, say, cancel)?;
    }
    let line = command(app).ok_or_else(|| format!("{} was installed but could not be found.", name(app)))?;
    say(&format!("Connecting to {}…", name(app)));
    set_record(app, false);
    let text = session(app, &line, say, cancel)?;
    set_record(app, true);
    Ok(text)
}

fn session(app: &str, line: &[String], say: &dyn Fn(&str), cancel: &AtomicBool) -> Result<String, String> {
    let work = crate::settings::data_dir().join("workspace");
    let _ = std::fs::create_dir_all(&work);
    let mut c = Command::new(crate::claude::node_exe());
    let dir: &Path = &crate::claude::agent_dir();
    let mut child = crate::addons::quiet(&mut c)
        .arg(dir.join("lara-agent-acp.mjs"))
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Lara could not start its helper ({e}). Reinstall Lara."))?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let ask = json!({ "type": "ask", "connect": true, "text": "", "cwd": work.display().to_string(), "settings": { "agent": app, "command": line, "sessionsDir": crate::settings::data_dir().join("ai-sessions").join("acp").display().to_string() } });
    let _ = writeln!(stdin, "{ask}");
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let (tx, rx) = std::sync::mpsc::channel::<Value>();
    std::thread::spawn(move || {
        for l in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str(&l) {
                let _ = tx.send(v);
            }
        }
    });
    let mut asked_to_stop = false;
    let result = loop {
        if cancel.load(Ordering::SeqCst) && !asked_to_stop {
            asked_to_stop = true;
            let _ = writeln!(stdin, "{}", json!({ "type": "stop" }));
        }
        match rx.recv_timeout(std::time::Duration::from_millis(150)) {
            Ok(v) if v["kind"] == "signin" => say(v["text"].as_str().unwrap_or("")),
            Ok(v) if v["kind"] == "done" => {
                break match v["error"].as_str().filter(|e| !e.is_empty()) {
                    Some(e) => Err(e.to_string()),
                    None => Ok(v["text"].as_str().unwrap_or("Connected.").to_string()),
                }
            }
            Ok(_) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => break Err(format!("{} stopped without an answer.", name(app))),
        }
    };
    let _ = child.wait();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Connected" needs both: a session that opened, and the app still on this computer.
    #[test]
    fn connected_means_installed_and_proven() {
        let _turn = crate::settings::TEST_DIRS.lock().unwrap_or_else(|p| p.into_inner());
        let dir = std::env::temp_dir().join(format!("lara-agentapps-{}", std::process::id()));
        std::env::set_var("LARA_DATA_DIR", &dir);
        assert!(!connected("codex"));
        set_record("codex", true);
        assert!(!connected("codex"), "a note alone is not a connection");
        let pkg = adapter_dir().join("node_modules/@agentclientprotocol/codex-acp");
        std::fs::create_dir_all(pkg.join("dist")).unwrap();
        std::fs::write(pkg.join("package.json"), r#"{"bin":{"codex-acp":"dist/index.js"}}"#).unwrap();
        std::fs::write(pkg.join("dist/index.js"), "").unwrap();
        assert!(connected("codex"));
        assert!(command("codex").unwrap()[1].ends_with("index.js"));
        forget("codex");
        assert!(!connected("codex"));
        std::env::remove_var("LARA_DATA_DIR");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
