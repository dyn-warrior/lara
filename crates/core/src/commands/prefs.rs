//! Preferences and keyboard shortcuts. Both belong to the person, so they live outside the project;
//! the app and the command-line tool keep them in a file of their own.

use super::*;
use crate::prefs::{self, Binding, Map};

pub static PREFS: &[Command] = &[
    cmd!("settings.get", "Read the preferences", "Settings", "", false, get, "One preference, or all of them with their settings.", [opt("key", "text", "Which one. Leave out for all.")]),
    cmd!("settings.set", "Change a preference", "Settings", "", false, set, "Change one preference, or several at once.", [opt("key", "text", "Which one."), opt("value", "text", "The new value."), opt("values", "text", "Several at once: {key: value}.")]),
    cmd!("settings.reset", "Put preferences back", "Settings", "", false, reset, "Return preferences to how Lara starts.", [opt("category", "text", "Only this group, for example Timeline.")]),
    cmd!("settings.schema", "List what can be set", "Settings", "", false, schema, "Every preference with its kind, limits and what it does.", [opt("category", "text", "Only this group.")]),
    cmd!("shortcut.list", "List keyboard shortcuts", "Settings", "", false, list, "Every command and the keys that run it.", [opt("query", "text", "Search commands and keys."), opt("panel", "choice:global|timeline|library|viewer|mixer|captions|multicam", "Only keys that work in this panel."), opt("assigned", "bool", "Only commands with keys (true) or without (false)."), opt("platform", "choice:mac|windows|linux", "Write keys for this kind of computer.")]),
    cmd!("shortcut.get", "Keys of a command", "Settings", "", false, get_keys, "The keys that run one command.", [req("command", "text", "The command."), opt("platform", "choice:mac|windows|linux", "Write keys for this kind of computer.")]),
    cmd!("shortcut.set", "Give a command keys", "Settings", "", false, set_keys, "Make keys run a command. Other commands that had the same keys lose them unless asked to keep them.", [
        req("command", "text", "The command."), req("keys", "text", "For example Ctrl+Shift+K."), opt("panel", "choice:global|timeline|library|viewer|mixer|captions|multicam", "Where it works. Default everywhere."), opt("add", "bool", "Keep the keys it already has."), opt("keepConflicts", "bool", "Let other commands keep the same keys.")]),
    cmd!("shortcut.clear", "Take keys away from a command", "Settings", "", false, clear_keys, "Remove one set of keys from a command, or all of its keys.", [req("command", "text", "The command."), opt("keys", "text", "Which keys. Leave out for all."), opt("panel", "text", "Only in this panel.")]),
    cmd!("shortcut.undo", "Undo a shortcut change", "Settings", "", false, undo, "Go back one change of keys.", []),
    cmd!("shortcut.redo", "Redo a shortcut change", "Settings", "", false, redo, "Go forward again.", []),
    cmd!("shortcut.conflicts", "Keys used twice", "Settings", "", false, conflicts, "Keys that run more than one command where they would be pressed.", [opt("platform", "choice:mac|windows|linux", "Write keys for this kind of computer.")]),
    cmd!("shortcut.for-key", "What a key does", "Settings", "", false, for_key, "Every command that uses a key, with any combination of Ctrl, Alt and Shift.", [req("key", "text", "A key such as K."), opt("platform", "choice:mac|windows|linux", "Write keys for this kind of computer.")]),
    cmd!("shortcut.resolve", "What pressing keys would run", "Settings", "", false, resolve, "The command that runs when these keys are pressed in a panel.", [req("keys", "text", "The keys."), opt("panel", "choice:global|timeline|library|viewer|mixer|captions|multicam", "Which panel is in front. Default global."), opt("platform", "choice:mac|windows|linux", "How the keys are written.")]),
    cmd!("shortcut.presets", "List shortcut sets", "Settings", "", false, presets, "The built-in set and the ones you saved.", []),
    cmd!("shortcut.load-preset", "Use a shortcut set", "Settings", "", false, load_preset, "Switch to a saved set of keys.", [req("name", "text", "The set.")]),
    cmd!("shortcut.save-preset", "Save the shortcuts as a set", "Settings", "", false, save_preset, "Keep the keys as they are now under a name.", [req("name", "text", "The name.")]),
    cmd!("shortcut.delete-preset", "Delete a shortcut set", "Settings", "", false, delete_preset, "Remove a set you saved.", [req("name", "text", "The set.")]),
    cmd!("shortcut.export", "Save the shortcuts to a file", "Settings", "", false, export, "Write the keys that were changed to a file to share.", [req("path", "text", "Where to save it.")]),
    cmd!("shortcut.import", "Read shortcuts from a file", "Settings", "", false, import, "Bring in keys from a file, and use them or keep them as a set.", [req("path", "text", "The file."), opt("activate", "bool", "Use them now (default). Otherwise keep as a set."), opt("text", "text", "Filled in by Lara.")]),
    cmd!("shortcut.audit", "Check the shortcuts", "Settings", "", false, audit, "Keys used twice, keys that cannot be used, commands without keys and what you changed.", []),
];

const DEFAULT_SET: &str = "Lara default";

// ---- preferences -------------------------------------------------------------------------------

/// Put the preferences to work in the session. A new project also takes the preferences meant for new projects.
pub fn apply(s: &mut Session, new_project: bool) {
    s.snapping = s.prefs.flag("timeline.snapping");
    s.scrubbing = s.prefs.flag("playback.scrubSound");
    if new_project {
        s.project.snap_together = s.prefs.flag("timeline.clipsSnapTogether");
        s.project.proxies_on = s.prefs.flag("media.proxiesOnInNewProjects");
    }
}

fn pref_json(p: &prefs::Pref, v: &Value) -> Value {
    json!({ "key": p.key, "category": p.category, "kind": p.kind, "value": v, "default": (p.default)(), "changed": *v != (p.default)(), "help": p.help, "min": p.min, "max": p.max })
}

fn get(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(k) = text(p, "key") {
        let Some(def) = prefs::find(k) else { bail!("There is no preference called \"{k}\". Use settings.schema to see them.") };
        return Ok(pref_json(def, &s.prefs.get(def.key)));
    }
    Ok(json!({ "preferences": prefs::PREFS.iter().map(|d| pref_json(d, &s.prefs.get(d.key))).collect::<Vec<_>>() }))
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let mut list: Vec<(String, Value)> = vec![];
    match p.get("values") {
        Some(Value::Object(o)) => list.extend(o.iter().map(|(k, v)| (k.clone(), v.clone()))),
        Some(Value::String(t)) => list.extend(serde_json::from_str::<serde_json::Map<String, Value>>(t).map_err(|_| EditError("values is {key: value}.".into()))?),
        _ => {}
    }
    if let (Some(k), Some(v)) = (text(p, "key"), p.get("value")) {
        list.push((k.to_string(), v.clone()));
    }
    if list.is_empty() {
        bail!("Say which preference and its value, or values.");
    }
    // Check everything first so nothing is half done.
    let mut checked = vec![];
    for (k, v) in &list {
        let Some(def) = prefs::find(k) else { bail!("There is no preference called \"{k}\". Use settings.schema to see them.") };
        let v = match (def.kind, v) {
            // A value typed in a text box arrives as text.
            ("bool", Value::String(t)) if t == "true" || t == "false" => json!(t == "true"),
            ("number", Value::String(t)) => t.parse::<f64>().map(|x| json!(x)).unwrap_or(v.clone()),
            _ => v.clone(),
        };
        checked.push((def, prefs::check(def, &v).map_err(EditError)?));
    }
    for (def, v) in checked {
        if v == (def.default)() {
            s.prefs.values.remove(def.key);
        } else {
            s.prefs.values.insert(def.key.to_string(), v);
        }
    }
    apply(s, false);
    Ok(json!({ "set": list.len() }))
}

fn reset(s: &mut Session, p: &Value) -> Result<Value> {
    let cat = text(p, "category");
    if let Some(c) = cat {
        if !prefs::PREFS.iter().any(|d| d.category.eq_ignore_ascii_case(c)) {
            bail!("There is no group of preferences called \"{c}\". The groups are: {}.", { let mut g: Vec<&str> = prefs::PREFS.iter().map(|d| d.category).collect(); g.dedup(); g.join(", ") });
        }
    }
    let keys: Vec<String> = prefs::PREFS.iter().filter(|d| cat.map_or(true, |c| d.category.eq_ignore_ascii_case(c))).map(|d| d.key.to_string()).collect();
    for k in &keys {
        s.prefs.values.remove(k);
    }
    apply(s, false);
    Ok(json!({ "reset": keys.len() }))
}

fn schema(s: &mut Session, p: &Value) -> Result<Value> {
    let cat = text(p, "category");
    let list: Vec<Value> = prefs::PREFS.iter().filter(|d| cat.map_or(true, |c| d.category.eq_ignore_ascii_case(c))).map(|d| {
        let mut v = pref_json(d, &s.prefs.get(d.key));
        if d.kind == "number" { v["min"] = json!(d.min); v["max"] = json!(d.max); }
        v
    }).collect();
    if list.is_empty() {
        bail!("There is no group of preferences called \"{}\".", cat.unwrap_or(""));
    }
    Ok(json!({ "preferences": list }))
}

// ---- shortcuts ---------------------------------------------------------------------------------

fn command_of(id_: &str) -> Result<&'static Command> {
    find(id_).ok_or_else(|| EditError(format!("Lara has no command called \"{id_}\". Use shortcut.list to see them.")))
}

fn platform(p: &Value) -> Result<&str> {
    let pl = text(p, "platform").unwrap_or("windows");
    if !["mac", "windows", "linux"].contains(&pl) {
        bail!("The platform must be mac, windows or linux.");
    }
    Ok(pl)
}

fn panel_of(p: &Value) -> Result<String> {
    let panel = text(p, "panel").unwrap_or("global");
    if !prefs::PANELS.contains(&panel) {
        bail!("The panel must be one of: {}.", prefs::PANELS.join(", "));
    }
    Ok(panel.to_string())
}

fn effective(s: &Session, c: &Command) -> Vec<Binding> {
    s.prefs.bindings(c.id, c.keys)
}

fn row(s: &Session, c: &Command, pl: &str) -> Value {
    let b = effective(s, c);
    json!({
        "command": c.id, "title": c.title, "group": c.group, "custom": s.prefs.shortcuts.contains_key(c.id),
        "keys": b.iter().map(|x| prefs::display(&x.keys, pl)).collect::<Vec<_>>(), "bindings": b.iter().map(|x| json!({ "keys": prefs::display(&x.keys, pl), "panel": x.panel })).collect::<Vec<_>>(),
    })
}

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    let pl = platform(p)?;
    let q = text(p, "query").map(str::to_lowercase);
    let panel = match text(p, "panel") { Some(_) => Some(panel_of(p)?), None => None };
    let assigned = flag(p, "assigned");
    let rows: Vec<Value> = all().filter(|c| {
        let b = effective(s, c);
        q.as_ref().map_or(true, |q| c.id.to_lowercase().contains(q) || c.title.to_lowercase().contains(q) || c.group.to_lowercase().contains(q) || b.iter().any(|x| prefs::display(&x.keys, pl).to_lowercase().contains(q)))
            && panel.as_ref().map_or(true, |pn| b.iter().any(|x| x.panel == *pn))
            && assigned.map_or(true, |a| a == !b.is_empty())
    }).map(|c| row(s, c, pl)).collect();
    Ok(json!({ "count": rows.len(), "shortcuts": rows }))
}

fn get_keys(s: &mut Session, p: &Value) -> Result<Value> {
    let c = command_of(need(text(p, "command"), "the command")?)?;
    Ok(row(s, c, platform(p)?))
}

fn others_with(s: &Session, keys: &str, panel: &str, except: &str) -> Vec<(&'static Command, Binding)> {
    let mut out = vec![];
    for c in all().filter(|c| c.id != except) {
        for b in effective(s, c) {
            if b.keys == keys && prefs::overlap(&b.panel, panel) {
                out.push((c, b));
            }
        }
    }
    out
}

fn set_keys(s: &mut Session, p: &Value) -> Result<Value> {
    let c = command_of(need(text(p, "command"), "the command")?)?;
    let keys = prefs::canonical(need(text(p, "keys"), "the keys")?).map_err(EditError)?;
    let panel = panel_of(p)?;
    if let Some((_, what, owner)) = prefs::RESERVED.iter().find(|(k, _, _)| *k == keys) {
        if *owner != c.id {
            bail!("{keys} belongs to \"{what}\" and cannot be given to another command.");
        }
    }
    let clash = others_with(s, &keys, &panel, c.id);
    let keep = flag(p, "keepConflicts") == Some(true);
    s.prefs.remember();
    let mut removed = vec![];
    if !keep {
        for (other, binding) in &clash {
            let mut now = effective(s, other);
            now.retain(|b| b != binding);
            s.prefs.shortcuts.insert(other.id.to_string(), now);
            removed.push(other.id);
        }
    }
    let mut mine = if flag(p, "add") == Some(true) { effective(s, c) } else { vec![] };
    if !mine.iter().any(|b| b.keys == keys && b.panel == panel) {
        mine.push(Binding { keys: keys.clone(), panel });
    }
    s.prefs.shortcuts.insert(c.id.to_string(), mine);
    Ok(json!({ "command": c.id, "keys": keys, "tookFrom": removed, "stillShared": if keep { clash.iter().map(|(o, _)| o.id).collect::<Vec<_>>() } else { vec![] } }))
}

fn clear_keys(s: &mut Session, p: &Value) -> Result<Value> {
    let c = command_of(need(text(p, "command"), "the command")?)?;
    let keys = match text(p, "keys") { Some(k) => Some(prefs::canonical(k).map_err(EditError)?), None => None };
    let panel = text(p, "panel");
    let mut now = effective(s, c);
    let before = now.len();
    now.retain(|b| !(keys.as_ref().map_or(true, |k| *k == b.keys) && panel.map_or(true, |pn| pn == b.panel)));
    if now.len() == before {
        bail!("\"{}\" has no such keys to take away.", c.title);
    }
    s.prefs.remember();
    s.prefs.shortcuts.insert(c.id.to_string(), now);
    Ok(json!({ "removed": before - effective(s, c).len() }))
}

fn undo(s: &mut Session, _: &Value) -> Result<Value> {
    let Some(prev) = s.prefs.history.pop() else { bail!("There is no shortcut change to undo.") };
    let now = std::mem::replace(&mut s.prefs.shortcuts, prev);
    s.prefs.future.push(now);
    Ok(json!({}))
}

fn redo(s: &mut Session, _: &Value) -> Result<Value> {
    let Some(next) = s.prefs.future.pop() else { bail!("There is no shortcut change to redo.") };
    let now = std::mem::replace(&mut s.prefs.shortcuts, next);
    s.prefs.history.push(now);
    Ok(json!({}))
}

fn conflict_list(s: &Session) -> Vec<(String, Vec<(&'static str, String)>)> {
    let mut by_key: std::collections::BTreeMap<String, Vec<(&'static str, String)>> = Default::default();
    for c in all() {
        for b in effective(s, c) {
            by_key.entry(b.keys.clone()).or_default().push((c.id, b.panel));
        }
    }
    by_key.into_iter().filter_map(|(k, v)| {
        let clash = v.iter().enumerate().any(|(i, a)| v.iter().skip(i + 1).any(|b| prefs::overlap(&a.1, &b.1)));
        clash.then_some((k, v))
    }).collect()
}

fn conflicts(s: &mut Session, p: &Value) -> Result<Value> {
    let pl = platform(p)?;
    let list = conflict_list(s);
    Ok(json!({ "count": list.len(), "conflicts": list.iter().map(|(k, v)| json!({ "keys": prefs::display(k, pl), "commands": v.iter().map(|(c, pn)| json!({ "command": c, "title": find(c).map(|x| x.title), "panel": pn })).collect::<Vec<_>>() })).collect::<Vec<_>>() }))
}

/// The key itself, without modifiers.
fn key_part(keys: &str) -> &str {
    if keys.ends_with('+') && keys.len() > 1 { "+" } else { keys.rsplit('+').next().unwrap_or(keys) }
}

fn for_key(s: &mut Session, p: &Value) -> Result<Value> {
    let pl = platform(p)?;
    let k = prefs::canonical(need(text(p, "key"), "a key")?).map_err(EditError)?;
    let k = key_part(&k).to_string();
    let mut out = vec![];
    for c in all() {
        for b in effective(s, c) {
            if key_part(&b.keys) == k {
                out.push(json!({ "command": c.id, "title": c.title, "keys": prefs::display(&b.keys, pl), "panel": b.panel }));
            }
        }
    }
    Ok(json!({ "key": k, "count": out.len(), "commands": out }))
}

fn resolve(s: &mut Session, p: &Value) -> Result<Value> {
    let pl = platform(p)?;
    let keys = prefs::canonical(need(text(p, "keys"), "the keys")?).map_err(EditError)?;
    let panel = panel_of(p)?;
    let mut hits: Vec<(&Command, Binding)> = vec![];
    for c in all() {
        for b in effective(s, c) {
            if b.keys == keys && (b.panel == panel || b.panel == "global") {
                hits.push((c, b));
            }
        }
    }
    // A key made for the panel in front beats one that works everywhere.
    hits.sort_by_key(|(_, b)| (b.panel == "global") as u8);
    let reserved = prefs::RESERVED.iter().find(|(k, _, _)| *k == keys).map(|(_, w, _)| *w);
    Ok(json!({
        "keys": prefs::display(&keys, pl), "panel": panel, "command": hits.first().map(|(c, _)| c.id), "title": hits.first().map(|(c, _)| c.title), "builtIn": reserved,
        "alsoBound": hits.iter().skip(1).map(|(c, _)| c.id).collect::<Vec<_>>(),
    }))
}

fn presets(s: &mut Session, _: &Value) -> Result<Value> {
    let mut v = vec![json!({ "name": DEFAULT_SET, "builtIn": true, "changes": 0 })];
    v.extend(s.prefs.presets.iter().map(|(n, m)| json!({ "name": n, "builtIn": false, "changes": m.len() })));
    Ok(json!({ "presets": v, "current": if s.prefs.shortcuts.is_empty() { json!(DEFAULT_SET) } else { Value::Null } }))
}

fn load_preset(s: &mut Session, p: &Value) -> Result<Value> {
    let n = need(text(p, "name"), "the set")?;
    let map: Map = if n.eq_ignore_ascii_case(DEFAULT_SET) {
        Map::new()
    } else {
        match s.prefs.presets.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)) {
            Some((_, m)) => m.clone(),
            None => bail!("There is no shortcut set called \"{n}\"."),
        }
    };
    s.prefs.remember();
    s.prefs.shortcuts = map;
    Ok(json!({}))
}

fn save_preset(s: &mut Session, p: &Value) -> Result<Value> {
    let n = need(text(p, "name"), "a name")?.trim().to_string();
    if n.is_empty() || n.eq_ignore_ascii_case(DEFAULT_SET) {
        bail!("Choose another name; \"{DEFAULT_SET}\" is the built-in set.");
    }
    s.prefs.presets.insert(n, s.prefs.shortcuts.clone());
    Ok(json!({}))
}

fn delete_preset(s: &mut Session, p: &Value) -> Result<Value> {
    let n = need(text(p, "name"), "the set")?;
    if n.eq_ignore_ascii_case(DEFAULT_SET) {
        bail!("The built-in set cannot be deleted.");
    }
    let key = s.prefs.presets.keys().find(|k| k.eq_ignore_ascii_case(n)).cloned();
    match key {
        Some(k) => { s.prefs.presets.remove(&k); Ok(json!({})) }
        None => bail!("You have no shortcut set called \"{n}\"."),
    }
}

fn export(s: &mut Session, p: &Value) -> Result<Value> {
    let path = need(text(p, "path"), "where to save it")?;
    let body = json!({ "lara": "shortcuts", "bindings": s.prefs.shortcuts });
    Ok(json!({ "path": path, "text": serde_json::to_string_pretty(&body).unwrap_or_default(), "commands": s.prefs.shortcuts.len() }))
}

fn import(s: &mut Session, p: &Value) -> Result<Value> {
    let path = need(text(p, "path"), "the file")?;
    let Some(body) = text(p, "text") else { bail!("Lara has to read that file first. Use this from the app or the command-line tool.") };
    let v: Value = serde_json::from_str(body).map_err(|_| EditError("This is not a Lara shortcuts file.".into()))?;
    if v.get("lara").and_then(Value::as_str) != Some("shortcuts") {
        bail!("This is not a Lara shortcuts file.");
    }
    let raw: std::collections::BTreeMap<String, Vec<Binding>> = serde_json::from_value(v["bindings"].clone()).map_err(|_| EditError("The shortcuts in this file are not understood.".into()))?;
    let mut map = Map::new();
    for (cmd, list) in raw {
        command_of(&cmd).map_err(|_| EditError(format!("The file names a command Lara does not have: {cmd}.")))?;
        let mut out = vec![];
        for b in list {
            let keys = prefs::canonical(&b.keys).map_err(EditError)?;
            if !prefs::PANELS.contains(&b.panel.as_str()) {
                bail!("The file uses a panel Lara does not have: {}.", b.panel);
            }
            if prefs::RESERVED.iter().any(|(k, _, owner)| *k == keys && *owner != cmd) {
                bail!("The file gives {keys} to {cmd}, but that key belongs to the app.");
            }
            out.push(Binding { keys, panel: b.panel });
        }
        map.insert(cmd, out);
    }
    if flag(p, "activate") == Some(false) {
        let stem = path.rsplit(['/', '\\']).next().unwrap_or(path).rsplit_once('.').map_or(path, |(a, _)| a).to_string();
        s.prefs.presets.insert(stem.clone(), map);
        return Ok(json!({ "preset": stem }));
    }
    s.prefs.remember();
    s.prefs.shortcuts = map;
    Ok(json!({ "commands": s.prefs.shortcuts.len() }))
}

fn audit(s: &mut Session, _: &Value) -> Result<Value> {
    let clashes = conflict_list(s);
    let without: Vec<&str> = all().filter(|c| effective(s, c).is_empty()).map(|c| c.id).collect();
    let reserved_misuse: Vec<Value> = all().flat_map(|c| effective(s, c).into_iter().filter_map(move |b| prefs::RESERVED.iter().find(|(k, _, owner)| *k == b.keys && *owner != c.id).map(|(_, w, _)| json!({ "command": c.id, "keys": b.keys, "belongsTo": w }))).collect::<Vec<_>>()).collect();
    let unknown: Vec<&String> = s.prefs.shortcuts.keys().filter(|k| find(k).is_none()).collect();
    Ok(json!({
        "commands": all().count(), "withKeys": all().count() - without.len(), "withoutKeys": without.len(), "changed": s.prefs.shortcuts.len(),
        "conflicts": clashes.iter().map(|(k, v)| json!({ "keys": k, "commands": v.iter().map(|x| x.0).collect::<Vec<_>>() })).collect::<Vec<_>>(),
        "keysTheAppKeeps": reserved_misuse, "unknownCommands": unknown,
        "problems": clashes.len() + reserved_misuse.len() + unknown.len(),
    }))
}
