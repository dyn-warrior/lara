//! One-click "use your own Claude": add Lara as an MCP server to Claude Desktop or Claude Code, so a person with a
//! Claude subscription chats in Claude's own app and Claude edits the open Lara project with Lara's tools (the way
//! Adobe apps connect to Claude). Lara never signs in to claude.ai itself: the person's own Claude app does.
//!
//! Both apps get the stdio form (`lara-cli mcp`), which needs no token in their files: lara-cli reads this computer's
//! token itself and talks to the running Lara.
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

const NAME: &str = "lara";

pub(crate) fn cli() -> PathBuf {
    crate::settings::install_dir().map(|d| d.join(if cfg!(windows) { "lara-cli.exe" } else { "lara-cli" })).unwrap_or_else(|| "lara-cli".into())
}

fn entry() -> Value {
    json!({ "command": cli().display().to_string(), "args": ["mcp"] })
}

fn env_dir(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).map(PathBuf::from)
}

/// Every place Claude Desktop may read its settings from. The Microsoft Store build keeps its own copy of the
/// roaming folder under Packages\Claude_*\LocalCache\Roaming.
fn desktop_configs() -> Vec<PathBuf> {
    let mut out = vec![];
    if cfg!(windows) {
        if let Some(local) = env_dir("LOCALAPPDATA") {
            if let Ok(rd) = std::fs::read_dir(local.join("Packages")) {
                for e in rd.flatten() {
                    if e.file_name().to_string_lossy().starts_with("Claude_") {
                        out.push(e.path().join("LocalCache").join("Roaming").join("Claude").join("claude_desktop_config.json"));
                    }
                }
            }
        }
        if let Some(r) = env_dir("APPDATA") {
            out.push(r.join("Claude").join("claude_desktop_config.json"));
        }
    } else if cfg!(target_os = "macos") {
        if let Some(h) = env_dir("HOME") {
            out.push(h.join("Library/Application Support/Claude/claude_desktop_config.json"));
        }
    } else if let Some(h) = env_dir("HOME") {
        out.push(h.join(".config/Claude/claude_desktop_config.json"));
    }
    out
}

fn desktop_installed() -> bool {
    if cfg!(windows) {
        let pkg = env_dir("LOCALAPPDATA").and_then(|l| std::fs::read_dir(l.join("Packages")).ok()).map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().starts_with("Claude_"))).unwrap_or(false);
        pkg || env_dir("LOCALAPPDATA").map(|l| l.join("AnthropicClaude").is_dir()).unwrap_or(false) || env_dir("APPDATA").map(|r| r.join("Claude").is_dir()).unwrap_or(false)
    } else {
        desktop_configs().iter().any(|p| p.parent().map(Path::is_dir).unwrap_or(false))
    }
}

fn code_config() -> Option<PathBuf> {
    env_dir(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(|h| h.join(".claude.json"))
}

fn quiet(p: &Path) -> std::process::Command {
    #[allow(unused_mut)]
    let mut c = std::process::Command::new(p);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    c
}

/// The `claude` command: the terminal's, else the one inside the newest Claude Code extension of VS Code.
fn claude_cmd() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd"] } else { &["claude"] };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if let Some(h) = env_dir(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        dirs.push(h.join(".local").join("bin"));
    }
    dirs.iter().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file()).or_else(|| {
        let ext = env_dir(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?.join(".vscode").join("extensions");
        let version = |p: &Path| -> Vec<u32> {
            let n = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            n.trim_start_matches("anthropic.claude-code-").split(['.', '-']).map_while(|x| x.parse().ok()).collect()
        };
        let mut found: Vec<PathBuf> = std::fs::read_dir(ext).ok()?.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("anthropic.claude-code-"))).collect();
        found.sort_by_key(|p| std::cmp::Reverse(version(p)));
        found.into_iter().map(|p| p.join("resources").join("native-binary").join(names[0])).find(|p| p.is_file())
    })
}

/// Claude on the phone: Claude Code's own Remote Control, started in a window of its own with Lara's tools added. The
/// Claude app (Code tab) or claude.ai/code then drives it. Claude Code asks for what it needs (a claude.ai sign-in,
/// trust in Lara's folder) in that window, and closing the window ends it.
pub fn phone() -> Result<String, String> {
    let claude = claude_cmd().ok_or("Install Claude Code first.")?;
    set("code", true)?;
    let work = crate::settings::data_dir().join("workspace");
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("cmd");
        c.raw_arg(format!("/K \"\"{}\" remote-control --name Lara\"", claude.display())).current_dir(&work).creation_flags(0x0000_0010); // its own console window
        c.spawn().map_err(|e| format!("Claude Code could not start ({e})."))?;
        Ok("Follow the window that opened. Then open Claude on your phone, go to Code and choose Lara.".into())
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::PermissionsExt;
        // Terminal opens a .command file in a window of its own.
        let quoted = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "'\\''"));
        let file = crate::settings::data_dir().join("Claude on your phone.command");
        std::fs::write(&file, format!("#!/bin/bash\ncd {} && exec {} remote-control --name Lara\n", quoted(&work), quoted(&claude))).map_err(|e| e.to_string())?;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
        std::process::Command::new("open").arg(&file).spawn().map_err(|e| format!("Claude Code could not start ({e})."))?;
        Ok("Follow the window that opened. Then open Claude on your phone, go to Code and choose Lara.".into())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    Err(format!("In a terminal, run: cd \"{}\" && \"{}\" remote-control --name Lara", work.display(), claude.display()))
}

fn read_obj(p: &Path) -> Result<Map<String, Value>, String> {
    match std::fs::read_to_string(p) {
        Err(_) => Ok(Map::new()),
        Ok(t) if t.trim().is_empty() => Ok(Map::new()),
        Ok(t) => match serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')) {
            Ok(Value::Object(m)) => Ok(m),
            _ => Err(format!("{} is not valid JSON, so Lara left it alone. Fix or remove it, then try again.", p.display())),
        },
    }
}

/// Put `lara` into the file's `mcpServers`, keeping everything else. A copy of the old file is kept beside it.
fn add_to(p: &Path, value: Value) -> Result<(), String> {
    let mut obj = read_obj(p)?;
    if p.is_file() {
        let _ = std::fs::copy(p, p.with_extension("json.before-lara"));
    }
    let servers = obj.entry("mcpServers").or_insert_with(|| json!({}));
    if !servers.is_object() {
        *servers = json!({});
    }
    servers.as_object_mut().unwrap().insert(NAME.into(), value);
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&Value::Object(obj)).map_err(|e| e.to_string())?;
    let tmp = p.with_extension("json.lara-tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("Could not write {}: {e}", p.display()))?;
    std::fs::rename(&tmp, p).map_err(|e| format!("Could not write {}: {e}", p.display()))
}

fn remove_from(p: &Path) -> Result<bool, String> {
    if !p.is_file() {
        return Ok(false);
    }
    let mut obj = read_obj(p)?;
    let had = obj.get_mut("mcpServers").and_then(Value::as_object_mut).map(|s| s.remove(NAME).is_some()).unwrap_or(false);
    if had {
        let tmp = p.with_extension("json.lara-tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(&Value::Object(obj)).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, p).map_err(|e| e.to_string())?;
    }
    Ok(had)
}

fn has(p: &Path) -> bool {
    read_obj(p).ok().and_then(|o| o.get("mcpServers").and_then(|s| s.get(NAME)).cloned()).is_some()
}

fn home() -> Option<PathBuf> {
    env_dir("USERPROFILE").or_else(|| env_dir("HOME"))
}

/// Gemini CLI's user settings (`mcpServers`, the same shape as Claude's).
fn gemini_config() -> Option<PathBuf> {
    home().map(|h| h.join(".gemini").join("settings.json"))
}

/// Antigravity's MCP settings: `~/.gemini/config/mcp_config.json` now, `~/.gemini/antigravity/mcp_config.json` before.
fn antigravity_configs() -> Vec<PathBuf> {
    let Some(g) = home().map(|h| h.join(".gemini")) else { return vec![] };
    let mut v = vec![g.join("config").join("mcp_config.json")];
    if g.join("antigravity").is_dir() {
        v.push(g.join("antigravity").join("mcp_config.json"));
    }
    v
}

/// Codex's settings: `~/.codex/config.toml`, with a `[mcp_servers.lara]` table.
fn codex_config() -> Option<PathBuf> {
    home().map(|h| h.join(".codex").join("config.toml"))
}

const CODEX_HEAD: &str = "[mcp_servers.lara]";

/// The file without Lara's table (from its header to the next table).
fn toml_without_lara(text: &str) -> String {
    let mut out = vec![];
    let mut skipping = false;
    for line in text.lines() {
        let l = line.trim();
        if l == CODEX_HEAD || l.starts_with("[mcp_servers.lara.") {
            skipping = true;
            continue;
        }
        if skipping && l.starts_with('[') {
            skipping = false;
        }
        if !skipping {
            out.push(line);
        }
    }
    let mut s = out.join("\n");
    while s.ends_with("\n\n") {
        s.pop();
    }
    s
}

fn codex_set(on: bool) -> Result<(), String> {
    let p = codex_config().ok_or("Could not find your home folder.")?;
    let old = std::fs::read_to_string(&p).unwrap_or_default();
    if p.is_file() {
        let _ = std::fs::copy(&p, p.with_extension("toml.before-lara"));
    }
    let mut text = toml_without_lara(&old);
    if on {
        // A literal string ('...') keeps Windows back-slashes as they are.
        let cmd = cli().display().to_string().replace('\'', "");
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&format!("{CODEX_HEAD}\ncommand = '{cmd}'\nargs = [\"mcp\"]\nstartup_timeout_sec = 20\n"));
    } else if !text.is_empty() {
        text.push('\n');
    }
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&p, text).map_err(|e| format!("Could not write {}: {e}", p.display()))
}

fn codex_has() -> bool {
    codex_config().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| t.lines().any(|l| l.trim() == CODEX_HEAD)).unwrap_or(false)
}

/// What Settings shows: is each Claude app on this computer, and is Lara connected to it.
/// Whether a program is on this computer: its command on the PATH (`where` / `which`).
fn on_path(name: &str) -> bool {
    quiet(Path::new(if cfg!(windows) { "where" } else { "which" })).arg(name).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

fn antigravity_installed() -> bool {
    let local = env_dir("LOCALAPPDATA").map(|d| d.join("Programs").join("Antigravity").join("Antigravity.exe").is_file()).unwrap_or(false);
    local || on_path("antigravity")
}

/// Whether each agent app is really installed (its program, not just a settings folder) and has Lara in its settings.
pub fn status() -> Value {
    let code = code_config();
    json!({
        "desktop": { "installed": desktop_installed(), "connected": desktop_configs().iter().any(|p| has(p)) },
        "code": { "installed": claude_cmd().is_some(), "connected": claude_cmd().is_some() && code.as_ref().map(|p| has(p)).unwrap_or(false) },
        "codex": { "installed": on_path("codex"), "connected": on_path("codex") && codex_has() },
        "gemini": { "installed": on_path("gemini"), "connected": on_path("gemini") && gemini_config().map(|p| has(&p)).unwrap_or(false) },
        "antigravity": { "installed": antigravity_installed(), "connected": antigravity_installed() && antigravity_configs().iter().any(|p| has(p)) },
        "cli": cli().display().to_string(),
        "cliFound": cli().is_file(),
    })
}

/// Connect (`on`) or disconnect Lara from "desktop" (Claude Desktop) or "code" (Claude Code: terminal, VS Code and
/// JetBrains share one user settings file). Returns a sentence for the person.
pub fn set(app: &str, on: bool) -> Result<String, String> {
    let missing = match app {
        "codex" => !on_path("codex"),
        "gemini" => !on_path("gemini"),
        "antigravity" => !antigravity_installed(),
        _ => false,
    };
    if on && missing {
        return Err("Install it first.".into());
    }
    if on && !cli().is_file() {
        return Err(format!("lara-cli was not found next to Lara ({}). Reinstall Lara.", cli().display()));
    }
    match (app, on) {
        ("desktop", true) => {
            for p in desktop_configs() {
                add_to(&p, entry())?;
            }
            let quit = if cfg!(target_os = "macos") { "Quit Claude Desktop (Cmd+Q)" } else { "Quit Claude Desktop fully (right-click its icon in the taskbar tray, then Quit)" };
            Ok(format!("Lara is added to Claude Desktop. {quit} and open it again; Lara's tools then appear under the tools button in a chat. Keep Lara open while Claude edits."))
        }
        ("desktop", false) => {
            for p in desktop_configs() {
                remove_from(&p)?;
            }
            Ok("Lara is removed from Claude Desktop. Restart Claude Desktop to finish.".into())
        }
        ("code", true) => {
            // Claude Code rewrites its own settings file while it runs, so its own command is the safe way in.
            if let Some(c) = claude_cmd() {
                let _ = quiet(&c).args(["mcp", "remove", "-s", "user", NAME]).output();
                let out = quiet(&c).args(["mcp", "add", "-s", "user", NAME, "--"]).arg(cli()).arg("mcp").output();
                if out.as_ref().map(|o| o.status.success()).unwrap_or(false) {
                    return Ok("Lara is added to Claude Code for every folder (terminal, VS Code and JetBrains). Start a new Claude Code session and type /mcp to see Lara. Keep Lara open while Claude edits.".into());
                }
            }
            let p = code_config().ok_or("Could not find your home folder.")?;
            let mut e = entry();
            e["type"] = json!("stdio");
            e["env"] = json!({});
            add_to(&p, e)?;
            Ok("Lara is added to Claude Code for every folder (terminal, VS Code and JetBrains). Start a new Claude Code session and type /mcp to see Lara. Keep Lara open while Claude edits.".into())
        }
        ("code", false) => {
            if let Some(c) = claude_cmd() {
                let _ = quiet(&c).args(["mcp", "remove", "-s", "user", NAME]).output();
            }
            let p = code_config().ok_or("Could not find your home folder.")?;
            remove_from(&p)?;
            Ok("Lara is removed from Claude Code.".into())
        }
        ("codex", on) => {
            codex_set(on)?;
            Ok(if on { "Lara is added to Codex (its terminal app and IDE extension share ~/.codex/config.toml). Start a new Codex session; Lara's tools are there. Codex runs on your own ChatGPT plan or OpenAI key. Keep Lara open while it edits." } else { "Lara is removed from Codex." }.into())
        }
        ("gemini", true) => {
            let p = gemini_config().ok_or("Could not find your home folder.")?;
            add_to(&p, entry())?;
            Ok("Lara is added to Gemini CLI. Start a new gemini session and type /mcp to see Lara. It runs on your own Google account or key. Keep Lara open while it edits.".into())
        }
        ("gemini", false) => {
            let p = gemini_config().ok_or("Could not find your home folder.")?;
            remove_from(&p)?;
            Ok("Lara is removed from Gemini CLI.".into())
        }
        ("antigravity", true) => {
            for p in antigravity_configs() {
                add_to(&p, entry())?;
            }
            Ok("Lara is added to Antigravity. Restart Antigravity (or refresh its MCP servers in the Agent panel); Lara's tools then appear. Keep Lara open while it edits.".into())
        }
        ("antigravity", false) => {
            for p in antigravity_configs() {
                remove_from(&p)?;
            }
            Ok("Lara is removed from Antigravity.".into())
        }
        _ => Err(format!("Unknown app: {app}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_table_is_added_and_removed_alone() {
        let before = "model = \"gpt-5\"\n\n[mcp_servers.lara]\ncommand = 'old'\nargs = [\"mcp\"]\n\n[mcp_servers.other]\ncommand = \"x\"\n";
        let out = toml_without_lara(before);
        assert!(!out.contains("mcp_servers.lara") && out.contains("[mcp_servers.other]") && out.contains("model = \"gpt-5\""), "{out}");
    }

    #[test]
    fn add_keeps_other_settings_and_remove_undoes_it() {
        let dir = std::env::temp_dir().join(format!("lara-connect-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("claude_desktop_config.json");
        std::fs::write(&f, r#"{"mcpServers":{"other":{"command":"x"}},"theme":"dark"}"#).unwrap();
        add_to(&f, entry()).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(v["theme"], "dark");
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
        assert_eq!(v["mcpServers"]["lara"]["args"][0], "mcp");
        assert!(has(&f));
        assert!(dir.join("claude_desktop_config.json.before-lara").is_file());
        assert!(remove_from(&f).unwrap());
        assert!(!has(&f));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
        // A broken file is never overwritten.
        std::fs::write(&f, "{ not json").unwrap();
        assert!(add_to(&f, entry()).is_err());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "{ not json");
        // A missing file is created.
        let g = dir.join("new").join("c.json");
        add_to(&g, entry()).unwrap();
        assert!(has(&g));
        let _ = std::fs::remove_file(&f);
        let _ = std::fs::remove_file(dir.join("claude_desktop_config.json.before-lara"));
        let _ = std::fs::remove_file(&g);
        let _ = std::fs::remove_dir(dir.join("new"));
        let _ = std::fs::remove_dir(&dir);
    }

    /// Whole flow against fake home folders (run alone: it changes this process's environment).
    #[test]
    #[ignore]
    fn connect_both_apps_in_fake_home() {
        let t = std::env::temp_dir().join(format!("lara-connect-e2e-{}", std::process::id()));
        let msix = t.join("local/Packages/Claude_test/LocalCache/Roaming/Claude");
        std::fs::create_dir_all(&msix).unwrap();
        std::fs::create_dir_all(t.join("home")).unwrap();
        std::fs::create_dir_all(t.join("roaming")).unwrap();
        std::fs::write(t.join("home/.claude.json"), r#"{"numStartups":5,"mcpServers":{"other":{"command":"x"}}}"#).unwrap();
        std::env::set_var("USERPROFILE", t.join("home"));
        std::env::set_var("HOME", t.join("home"));
        std::env::set_var("LOCALAPPDATA", t.join("local"));
        std::env::set_var("APPDATA", t.join("roaming"));
        std::env::set_var("PATH", "");
        let exe = std::env::current_exe().unwrap();
        let cli = exe.parent().unwrap().join(if cfg!(windows) { "lara-cli.exe" } else { "lara-cli" });
        let made = !cli.is_file();
        if made { std::fs::write(&cli, b"").unwrap(); }
        let s = status();
        println!("{s}");
        assert_eq!(s["desktop"]["installed"], true);
        assert_eq!(s["desktop"]["connected"], false);
        println!("{}", set("desktop", true).unwrap());
        println!("{}", set("code", true).unwrap());
        let s = status();
        assert_eq!(s["desktop"]["connected"], true);
        assert_eq!(s["code"]["connected"], true);
        let code: Value = serde_json::from_str(&std::fs::read_to_string(t.join("home/.claude.json")).unwrap()).unwrap();
        assert_eq!(code["numStartups"], 5);
        assert_eq!(code["mcpServers"]["lara"]["type"], "stdio");
        assert!(msix.join("claude_desktop_config.json").is_file());
        assert!(t.join("roaming/Claude/claude_desktop_config.json").is_file());
        // The other assistants: Codex, Gemini CLI, Antigravity.
        std::fs::create_dir_all(t.join("home/.codex")).unwrap();
        std::fs::write(t.join("home/.codex/config.toml"), "model = \"x\"
").unwrap();
        std::fs::create_dir_all(t.join("home/.gemini/config")).unwrap();
        for app in ["codex", "gemini", "antigravity"] {
            println!("{}", set(app, true).unwrap());
            assert_eq!(status()[app]["connected"], true, "{app}");
        }
        let toml = std::fs::read_to_string(t.join("home/.codex/config.toml")).unwrap();
        assert!(toml.starts_with("model = \"x\"") && toml.contains("[mcp_servers.lara]") && toml.contains("args = [\"mcp\"]"), "{toml}");
        for app in ["codex", "gemini", "antigravity"] {
            set(app, false).unwrap();
            assert_eq!(status()[app]["connected"], false, "{app}");
        }
        assert!(std::fs::read_to_string(t.join("home/.codex/config.toml")).unwrap().contains("model = \"x\""));
        set("desktop", false).unwrap();
        set("code", false).unwrap();
        let s = status();
        assert_eq!(s["desktop"]["connected"], false);
        assert_eq!(s["code"]["connected"], false);
        if made { let _ = std::fs::remove_file(&cli); }
        let _ = std::fs::remove_dir_all(&t);
    }
}

/// Install an agent app's command with npm (Codex, Gemini CLI), using Node.js on this computer or Lara's Node.js add-on.
pub fn install(app: &str) -> Result<String, String> {
    let (pkg, name) = match app {
        "codex" => ("@openai/codex", "Codex"),
        "gemini" => ("@google/gemini-cli", "Gemini CLI"),
        _ => return Err("Lara can't install that one. Open its website to get it.".into()),
    };
    let (dir, _) = crate::apps::node(Some((20, 0))).ok_or("This needs Node.js 20 or later. Install the Node.js add-on in Discover, then try again.")?;
    let npm = dir.join(if cfg!(windows) { "npm.cmd" } else { "npm" });
    let out = quiet(&npm).args(["install", "-g", pkg]).stdin(std::process::Stdio::null()).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("{name} could not be installed: {}", err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("")));
    }
    Ok(format!("{name} is installed."))
}
