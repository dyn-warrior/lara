//! Where Lara keeps the person's own settings (preferences and keyboard shortcuts), outside any project.

use lara_core::prefs::Prefs;
use std::path::PathBuf;

/// The folder for Lara's own files. `LARA_DATA_DIR` overrides it (tests and portable installs use that).
pub fn data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("LARA_DATA_DIR") {
        return PathBuf::from(d);
    }
    let home = if cfg!(target_os = "macos") { "Library/Application Support" } else { ".config" };
    let base = std::env::var("APPDATA").or_else(|_| std::env::var("HOME").map(|h| format!("{h}/{home}"))).unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("Lara")
}

/// The folder of the files installed with Lara: beside the program, or `Contents/Resources` in a Mac app.
pub fn install_dir() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    if cfg!(target_os = "macos") && dir.ends_with("Contents/MacOS") {
        return Some(dir.with_file_name("Resources"));
    }
    Some(dir)
}

/// Mac apps start with a short PATH. Adds the folders where people's own programs usually are. Call it first in `main`.
pub fn widen_path() {
    if !cfg!(target_os = "macos") {
        return;
    }
    let old = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&old).collect();
    let own = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/bin"));
    for d in ["/opt/homebrew/bin", "/usr/local/bin"].iter().map(PathBuf::from).chain(own) {
        if !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    if let Ok(path) = std::env::join_paths(dirs) {
        std::env::set_var("PATH", path);
    }
}

/// Whether a program can be tried. On a Mac without Apple's developer tools, `git` and `python3` in /usr/bin only open
/// a window that offers to install them.
pub(crate) fn can_try(name: &str) -> bool {
    if !cfg!(target_os = "macos") {
        return true;
    }
    static TOOLS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let first = std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|f| f.is_file()));
    first.is_some_and(|f| !f.starts_with("/usr/bin"))
        || *TOOLS.get_or_init(|| std::process::Command::new("xcode-select").arg("-p").output().is_ok_and(|o| o.status.success()))
}

/// Tests that point LARA_DATA_DIR (or LARA_CACHE_DIR) somewhere else hold this, so they take turns: the
/// variables belong to the whole test process.
#[cfg(test)]
pub(crate) static TEST_DIRS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Files Lara makes for its own use (stand-in files, spoken text) live here.
pub fn cache_dir() -> PathBuf {
    if let Ok(d) = std::env::var("LARA_CACHE_DIR") {
        return PathBuf::from(d);
    }
    let home = if cfg!(target_os = "macos") { "Library/Caches" } else { ".cache" };
    let base = std::env::var("LOCALAPPDATA").or_else(|_| std::env::var("HOME").map(|h| format!("{h}/{home}"))).unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("Lara").join("cache")
}

/// The fonts installed on this computer, and which of them Lara can draw with.
pub fn fonts_report() -> serde_json::Value {
    static REPORT: std::sync::OnceLock<serde_json::Value> = std::sync::OnceLock::new();
    REPORT.get_or_init(scan_fonts).clone()
}

fn scan_fonts() -> serde_json::Value {
    use std::collections::BTreeMap;
    let dirs = lara_render::font_dirs();
    let drawable: Vec<(&str, Vec<&str>)> = crate::graphic::drawable_families();
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for f in rd.flatten() {
            let path = f.path();
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            if ext != "ttf" && ext != "otf" {
                continue;
            }
            let file = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
            let name = std::fs::read(&path).ok().and_then(|data| lara_render::Font::from_bytes(&data)).and_then(|f| f.name()).unwrap_or_else(|| file.clone());
            found.entry(name).or_default().push(file);
        }
    }
    serde_json::json!({
        "installed": found.iter().map(|(n, files)| serde_json::json!({ "name": n, "files": files })).collect::<Vec<_>>(),
        "drawable": drawable.iter().map(|(f, st)| serde_json::json!({ "family": f, "styles": st })).collect::<Vec<_>>(),
    })
}

fn prefs_file() -> PathBuf {
    data_dir().join("preferences.json")
}

/// The saved settings, or the starting ones when there are none or the file is damaged.
pub fn load_prefs() -> Prefs {
    std::fs::read_to_string(prefs_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_prefs(p: &Prefs) -> Result<(), String> {
    let dir = data_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Lara could not make the folder {} for your settings ({e}).", dir.display()))?;
    let text = serde_json::to_string_pretty(p).map_err(|e| e.to_string())?;
    // Written beside the real file first, so a failure cannot leave half a file behind.
    let tmp = dir.join("preferences.json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("Lara could not save your settings ({e})."))?;
    std::fs::rename(&tmp, prefs_file()).map_err(|e| format!("Lara could not save your settings ({e})."))
}

/// Settings commands change what is kept on disk.
pub fn changes_settings(id: &str) -> bool {
    id.starts_with("settings.") || id.starts_with("shortcut.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use lara_core::Session;
    use serde_json::json;

    #[test]
    fn settings_are_kept_between_runs_and_a_damaged_file_is_ignored() {
        let _turn = super::TEST_DIRS.lock().unwrap_or_else(|p| p.into_inner());
        let dir = std::env::temp_dir().join("lara_settings_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::env::set_var("LARA_DATA_DIR", &dir);
        assert!(load_prefs().values.is_empty(), "nothing saved yet");
        let mut s = Session::new("x");
        s.prefs = load_prefs();
        s.run("settings.set", &json!({"key": "export.defaultPreset", "value": "best"})).unwrap();
        s.run("shortcut.set", &json!({"command": "grade.reset", "keys": "F6"})).unwrap();
        save_prefs(&s.prefs).unwrap();
        let again = load_prefs();
        assert_eq!(again.get("export.defaultPreset"), json!("best"));
        assert_eq!(again.shortcuts["grade.reset"][0].keys, "F6");
        std::fs::write(dir.join("preferences.json"), "{ not json").unwrap();
        assert!(load_prefs().values.is_empty());
        assert!(changes_settings("settings.set") && changes_settings("shortcut.clear") && !changes_settings("clip.split"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
