//! Settings that belong to the person, not to a project: preferences and keyboard shortcuts.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// One preference: (key, category, kind, default, smallest, largest, plain description).
pub struct Pref {
    pub key: &'static str,
    pub category: &'static str,
    /// bool, number or text.
    pub kind: &'static str,
    pub default: fn() -> Value,
    pub min: f64,
    pub max: f64,
    pub help: &'static str,
}

fn t() -> Value { json!(true) }
fn f() -> Value { json!(false) }
fn youtube() -> Value { json!("youtube") }
fn fifteen() -> Value { json!(15) }
fn twenty() -> Value { json!(20) }

pub static PREFS: &[Pref] = &[
    Pref { key: "timeline.snapping", category: "Timeline", kind: "bool", default: t, min: 0.0, max: 0.0, help: "Edges stick to cuts, markers and the playhead while dragging." },
    Pref { key: "timeline.clipsSnapTogether", category: "Timeline", kind: "bool", default: t, min: 0.0, max: 0.0, help: "In new projects, removing a clip closes the hole it leaves." },
    Pref { key: "playback.scrubSound", category: "Playback", kind: "bool", default: f, min: 0.0, max: 0.0, help: "Hear the sound while dragging the playhead." },
    Pref { key: "export.defaultPreset", category: "Export", kind: "text", default: youtube, min: 0.0, max: 0.0, help: "The preset the export window starts with: youtube, social, friend or best." },
    Pref { key: "autosave.enabled", category: "Files", kind: "bool", default: t, min: 0.0, max: 0.0, help: "Keep a copy of the project every few minutes while it has unsaved changes." },
    Pref { key: "autosave.minutes", category: "Files", kind: "number", default: fifteen, min: 1.0, max: 120.0, help: "Minutes between automatic copies." },
    Pref { key: "autosave.keep", category: "Files", kind: "number", default: twenty, min: 1.0, max: 200.0, help: "How many automatic copies of each project to keep." },
    Pref { key: "media.proxiesOnInNewProjects", category: "Media", kind: "bool", default: f, min: 0.0, max: 0.0, help: "In new projects, play small stand-in files instead of the originals when there are any." },
    Pref { key: "updates.check", category: "Updates", kind: "bool", default: t, min: 0.0, max: 0.0, help: "Look for new versions of Lara automatically." },
];

pub fn find(key: &str) -> Option<&'static Pref> {
    PREFS.iter().find(|p| p.key.eq_ignore_ascii_case(key))
}

/// Check a value against what a preference allows and return it in its proper form.
pub fn check(p: &Pref, v: &Value) -> Result<Value, String> {
    match p.kind {
        "bool" => v.as_bool().map(Value::Bool).ok_or_else(|| format!("{} takes true or false.", p.key)),
        "number" => {
            let x = v.as_f64().ok_or_else(|| format!("{} takes a number.", p.key))?;
            if x < p.min || x > p.max {
                return Err(format!("{} is between {} and {}.", p.key, p.min, p.max));
            }
            Ok(json!(x))
        }
        _ => {
            let t = v.as_str().ok_or_else(|| format!("{} takes text.", p.key))?;
            if p.key == "export.defaultPreset" && !["youtube", "social", "friend", "best"].contains(&t) {
                return Err("The export preset must be youtube, social, friend or best.".into());
            }
            Ok(json!(t))
        }
    }
}

// ---- keys ------------------------------------------------------------------------------------------

pub const PANELS: &[&str] = &["global", "timeline", "library", "viewer", "mixer", "captions", "multicam"];

/// Keys the app handles itself, so they cannot be given to anything else.
pub const RESERVED: &[(&str, &str, &str)] = &[("Ctrl+K", "Search every tool", ""), ("Ctrl+S", "Save", ""), ("Ctrl+Shift+S", "Save as", ""), ("Ctrl+O", "Open", ""), ("Ctrl+N", "New project", "project.new"), ("Ctrl+E", "Export", ""), ("Ctrl+I", "Add files", ""), ("Ctrl+Y", "Redo", "edit.redo"), ("Space", "Play or pause", ""), ("Backspace", "Delete clips", "clip.delete"), ("Left", "Step back one frame", "playhead.step"), ("Right", "Step forward one frame", "playhead.step")];

/// A key combination in one written form: modifiers in the order Ctrl, Alt, Shift, then the key.
pub fn canonical(text: &str) -> Result<String, String> {
    let parts: Vec<&str> = if text.trim() == "+" { vec!["+"] } else { text.split('+').map(str::trim).collect() };
    let (key, mods) = parts.split_last().ok_or("Say which keys.")?;
    let (mut ctrl, mut alt, mut shift) = (false, false, false);
    for m in mods {
        match m.to_lowercase().as_str() {
            "ctrl" | "control" | "cmd" | "command" | "meta" | "win" => ctrl = true,
            "alt" | "option" | "opt" => alt = true,
            "shift" => shift = true,
            "" => return Err(format!("\"{text}\" is not a key combination.")),
            other => return Err(format!("\"{other}\" is not a modifier. Use Ctrl, Alt or Shift.")),
        }
    }
    let k = key.to_lowercase();
    let name = match k.as_str() {
        "space" | "spacebar" | " " => "Space".to_string(),
        "enter" | "return" => "Enter".into(),
        "tab" => "Tab".into(),
        "backspace" => "Backspace".into(),
        "delete" | "del" => "Delete".into(),
        "escape" | "esc" => "Escape".into(),
        "left" | "arrowleft" => "Left".into(),
        "right" | "arrowright" => "Right".into(),
        "up" | "arrowup" => "Up".into(),
        "down" | "arrowdown" => "Down".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "pageup" => "PageUp".into(),
        "pagedown" => "PageDown".into(),
        x if x.len() == 1 && (x.chars().next().unwrap().is_ascii_alphanumeric() || ",./;'[]-=`\\+".contains(x)) => x.to_uppercase(),
        x if x.starts_with('f') && x[1..].parse::<u32>().map_or(false, |n| (1..=12).contains(&n)) => format!("F{}", &x[1..]),
        "" => return Err("Say which key.".into()),
        _ => return Err(format!("\"{key}\" is not a key Lara knows.")),
    };
    let mut out = String::new();
    if ctrl { out.push_str("Ctrl+"); }
    if alt { out.push_str("Alt+"); }
    if shift { out.push_str("Shift+"); }
    out.push_str(&name);
    Ok(out)
}

/// How a combination is written on a given kind of computer.
pub fn display(keys: &str, platform: &str) -> String {
    if platform == "mac" {
        keys.replace("Ctrl+", "Cmd+").replace("Alt+", "Option+")
    } else {
        keys.to_string()
    }
}

/// The key part of a combination, and its modifiers.
pub fn split(keys: &str) -> (Vec<&str>, &str) {
    let mut parts: Vec<&str> = keys.split('+').collect();
    if keys.ends_with("++") || keys == "+" {
        // The key is plus itself.
        parts = keys.trim_end_matches('+').split('+').collect();
        return (parts.into_iter().filter(|x| !x.is_empty()).collect(), "+");
    }
    let key = parts.pop().unwrap_or("");
    (parts, key)
}

/// The keys a command has by default (some have two, written "Left / Right").
pub fn defaults(written: &str) -> Vec<String> {
    if written.trim().is_empty() {
        return vec![];
    }
    written.split(" / ").filter_map(|k| canonical(k).ok()).collect()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    pub keys: String,
    pub panel: String,
}

pub type Map = BTreeMap<String, Vec<Binding>>;

/// How the file browser looks and what it shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSettings {
    /// all, video, audio, image, project, caption or a file ending.
    pub file_types: String,
    /// list or thumbnails.
    pub view: String,
    pub columns: Vec<String>,
    pub column_widths: BTreeMap<String, f64>,
    pub import_as_image_sequence: bool,
    pub hover_scrub: bool,
    pub thumbnail_size: f64,
}

impl Default for BrowserSettings {
    fn default() -> BrowserSettings {
        BrowserSettings { file_types: "all".into(), view: "list".into(), columns: ["Name", "Type", "Size", "Modified"].iter().map(|s| s.to_string()).collect(), column_widths: BTreeMap::new(), import_as_image_sequence: false, hover_scrub: true, thumbnail_size: 1.0 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Prefs {
    /// Export choices you saved, and the names (of these or ready-made ones) marked as favourites.
    #[serde(default)]
    pub export_presets: Vec<crate::exporting::UserPreset>,
    #[serde(default)]
    pub export_favorites: Vec<String>,
    /// Folders kept in the browser's list of favourites.
    #[serde(default)]
    pub favorites: Vec<String>,
    /// Folders looked at lately, newest first.
    #[serde(default)]
    pub recent: Vec<String>,
    #[serde(default)]
    pub browser: BrowserSettings,
    #[serde(default)]
    pub values: BTreeMap<String, Value>,
    /// Commands whose keys were changed: what they have now (an empty list means none).
    #[serde(default)]
    pub shortcuts: Map,
    #[serde(default)]
    pub presets: BTreeMap<String, Map>,
    #[serde(skip)]
    pub history: Vec<Map>,
    #[serde(skip)]
    pub future: Vec<Map>,
}

impl Prefs {
    pub fn get(&self, key: &str) -> Value {
        match find(key) {
            Some(p) => self.values.get(p.key).cloned().unwrap_or_else(|| (p.default)()),
            None => Value::Null,
        }
    }
    pub fn flag(&self, key: &str) -> bool {
        self.get(key).as_bool().unwrap_or(false)
    }

    /// What a command is bound to now.
    pub fn bindings(&self, command: &str, written_default: &str) -> Vec<Binding> {
        match self.shortcuts.get(command) {
            Some(b) => b.clone(),
            None => defaults(written_default).into_iter().map(|keys| Binding { keys, panel: "global".into() }).collect(),
        }
    }

    pub fn remember(&mut self) {
        self.history.push(self.shortcuts.clone());
        if self.history.len() > 50 {
            self.history.remove(0);
        }
        self.future.clear();
    }
}

/// Do two panels ever share a key press? The global panel is under all of them.
pub fn overlap(a: &str, b: &str) -> bool {
    a == b || a == "global" || b == "global"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_written_one_way() {
        assert_eq!(canonical("shift+ctrl+k").unwrap(), "Ctrl+Shift+K");
        assert_eq!(canonical("Cmd+Option+Del").unwrap(), "Ctrl+Alt+Delete");
        assert_eq!(canonical("ArrowLeft").unwrap(), "Left");
        assert_eq!(canonical("f5").unwrap(), "F5");
        assert_eq!(canonical("Ctrl+,").unwrap(), "Ctrl+,");
        assert_eq!(canonical(" space ").unwrap(), "Space");
        for bad in ["", "Ctrl+", "Hyper+K", "Ctrl+Banana", "F13", "Ctrl++K"] {
            assert!(canonical(bad).is_err(), "{bad:?}");
        }
        assert_eq!(display("Ctrl+Alt+K", "mac"), "Cmd+Option+K");
        assert_eq!(display("Ctrl+Alt+K", "windows"), "Ctrl+Alt+K");
        assert_eq!(defaults("Left / Right"), vec!["Left", "Right"]);
        assert!(defaults("").is_empty());
    }

    #[test]
    fn preferences_check_their_values() {
        let p = find("timeline.snapping").unwrap();
        assert!(check(p, &json!("yes")).is_err());
        assert_eq!(check(p, &json!(false)).unwrap(), json!(false));
        let e = find("EXPORT.defaultpreset").unwrap();
        assert!(check(e, &json!("gif")).is_err());
        assert_eq!(Prefs::default().get("export.defaultPreset"), json!("youtube"));
    }
}
