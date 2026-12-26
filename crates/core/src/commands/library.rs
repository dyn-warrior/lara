//! The library: folders (bins), search folders, notes about files, marks, and how the list is shown.

use super::*;
use crate::model::{Bin, Search, SearchRow};

pub static LIBRARY: &[Command] = &[
    cmd!("file.new-folder", "New folder in the library", "Library", "", true, new_bin, "Make a folder to keep files in.", [opt("name", "text", "Name. Default Folder."), opt("parent", "number", "The folder to put it in. Default the top."), opt("items", "text", "Files or folders to move into it (a list).")]),
    cmd!("file.new-folder-from-selection", "New folder from the chosen files", "Library", "", true, new_bin_from_selection, "Make a folder and put the chosen files in it.", [opt("name", "text", "Name.")]),
    cmd!("file.new-smart-folder", "New search folder", "Library", "", true, new_search_bin, "A folder that always shows the files that match what you ask for.", [
        opt("name", "text", "Name. Default Search."), opt("column", "text", "What to look at: Name, Type, Description, Scene, Shot, Log Note... Default Name."), opt("operator", "choice:contains|notContains|equals|startsWith|endsWith|isEmpty", "How to compare. Default contains."),
        opt("text", "text", "The words to look for."), opt("rows", "text", "Several conditions: a list of {column, operator, text}."), opt("matchAll", "bool", "All conditions must hold (default) or any of them."), opt("caseSensitive", "bool", "Care about capital letters."), opt("parent", "number", "The folder to put it in.")]),
    cmd!("project.rename-folder", "Rename a folder", "Library", "", true, rename_bin, "Give a library folder another name.", [req("bin", "number", "Which folder."), req("name", "text", "The new name.")]),
    cmd!("project.edit-smart-folder", "Change a search folder", "Library", "", true, edit_search, "Change what a search folder looks for.", [
        req("bin", "number", "Which search folder."), opt("name", "text", "New name."), opt("column", "text", "What to look at."), opt("operator", "choice:contains|notContains|equals|startsWith|endsWith|isEmpty", "How to compare."), opt("text", "text", "The words."),
        opt("rows", "text", "Several conditions: a list of {column, operator, text}."), opt("matchAll", "bool", "All conditions must hold, or any."), opt("caseSensitive", "bool", "Care about capital letters.")]),
    cmd!("project.delete-smart-folder", "Delete a search folder", "Library", "", true, delete_search, "Remove a search folder. The files stay where they are.", [req("bin", "number", "Which search folder.")]),
    cmd!("project.search-folder-items", "Files a search folder shows", "Library", "", false, search_items, "The files that match a search folder.", [req("bin", "number", "Which search folder.")]),
    cmd!("project.move-to-folder", "Move to a folder", "Library", "", true, move_to_bin, "Move files or folders into a folder, or back to the top.", [opt("items", "text", "Which files or folders (a list). Default the chosen ones."), opt("bin", "number", "The folder. Leave out for the top.")]),
    cmd!("project.delete", "Delete from the library", "Library", "", true, delete_items, "Remove files or folders from the project. A folder takes its files with it.", [opt("items", "text", "Which (a list). Default the chosen ones."), opt("force", "bool", "Also remove the clips that use them.")]),
    cmd!("project.select", "Choose library items", "Library", "", false, select, "Choose files and folders in the library.", [req("items", "text", "A list of numbers.")]),
    cmd!("project.select-all", "Choose everything in a folder", "Library", "", false, select_all, "Choose every file and folder in a folder.", [opt("bin", "number", "Which folder. Default the top."), opt("expanded", "text", "Folders whose contents count too (a list).")]),
    cmd!("project.deselect-all", "Choose nothing in the library", "Library", "", false, deselect_all, "Clear the choice in the library.", []),
    cmd!("project.items", "List the library", "Library", "", false, items, "The files and folders of a folder, in the order the library shows them.", [opt("bin", "number", "Which folder. Default the top."), opt("recursive", "bool", "Include everything inside the folders.")]),
    cmd!("project.set-marks", "Mark a part of a file", "Library", "", true, set_marks, "Mark the part of a library file that will be used when it is added to the timeline.", [req("item", "media", "Which file."), opt("in", "seconds", "Where it starts. Use null to clear."), opt("out", "seconds", "Where it ends. Use null to clear.")]),
    cmd!("project.notes", "Read the project notes", "Library", "", false, notes, "Notes kept with the project.", []),
    cmd!("project.set-notes", "Write the project notes", "Library", "", true, set_notes, "Replace the notes, or add to them.", [req("text", "text", "The text."), opt("merge", "choice:replace|append", "Default replace.")]),
    cmd!("project.inspect", "Describe the project", "Library", "", false, inspect, "Counts, folders, notes and settings of the project.", []),
    cmd!("project.sort", "Sort the library", "Library", "", true, sort, "Choose the column the library is ordered by.", [req("column", "text", "Which column."), opt("descending", "bool", "Largest first.")]),
    cmd!("columns.list", "List library columns", "Library", "", false, columns_list, "The columns shown, and the ones that could be.", []),
    cmd!("columns.set", "Choose library columns", "Library", "", true, columns_set, "Which columns the library shows, in order.", [req("columns", "text", "A list of names, or {name, width}.")]),
    cmd!("columns.resize", "Resize a library column", "Library", "", true, columns_resize, "Change how wide a column is.", [req("column", "text", "Which column."), req("width", "number", "Width in pixels, 40 to 800.")]),
    cmd!("view.get", "How the library is shown", "Library", "", false, view_get, "The view, picture size and other display settings of the library.", []),
    cmd!("view.set", "Change how the library is shown", "Library", "", true, view_set, "List or icons, picture size, text size and the other display settings.", [
        opt("view", "choice:list|icon|freeform", "How files are laid out."), opt("iconSize", "number", "Picture size, 0.5 to 3."), opt("fontSize", "choice:small|medium|large|extraLarge", "Text size."), opt("previewArea", "bool", "Show the preview above the list."),
        opt("thumbnails", "bool", "Show pictures."), opt("thumbnailsShowEffects", "bool", "Pictures show the effects."), opt("hoverScrub", "bool", "Move the pointer over a picture to look through the file."), opt("thumbnailControlsAllDevices", "bool", "Controls on every picture.")]),
    cmd!("metadata.get", "Read the notes about a file or clip", "Library", "", false, meta_get, "Name, label, description, scene, shot and the other notes.", [opt("item", "media", "A library file."), opt("clip", "clip", "Or a clip on the timeline.")]),
    cmd!("metadata.set", "Write notes about a file or clip", "Library", "", true, meta_set, "Set one note, or several at once.", [
        opt("item", "media", "A library file."), opt("clip", "clip", "Or a clip on the timeline."), opt("field", "text", "Which note: Name, Label, Description, Scene, Shot, Log Note, Comment, Tape Name, Client, Camera Angle or your own."), opt("value", "text", "What to write."), opt("fields", "text", "Several at once: {name: text}.")]),
    cmd!("media.color-info", "How a file's colours are stored", "Library", "", false, color_info, "The colour space of a file and whether Lara converts it to the project's.", [req("item", "media", "Which file."), opt("spaces", "text", "Filled in by Lara.")]),
];

// ---- finding things ----------------------------------------------------------------------------

fn json_list(p: &Value, k: &str) -> Option<Vec<Id>> {
    match p.get(k)? {
        Value::Array(a) => Some(a.iter().filter_map(Value::as_u64).collect()),
        Value::String(t) => serde_json::from_str::<Vec<Id>>(t).ok(),
        Value::Number(n) => n.as_u64().map(|x| vec![x]),
        _ => None,
    }
}

fn bin_idx(s: &Session, b: Id) -> Result<usize> {
    s.project.bins.iter().position(|x| x.id == b).ok_or_else(|| EditError(format!("There is no library folder {b}.")))
}

fn folder_arg(s: &Session, p: &Value, k: &str) -> Result<Option<Id>> {
    match id(p, k) {
        None => Ok(None),
        Some(b) => {
            let i = bin_idx(s, b)?;
            if s.project.bins[i].search.is_some() {
                bail!("\"{}\" is a search folder. It shows files; it cannot hold them.", s.project.bins[i].name);
            }
            Ok(Some(b))
        }
    }
}

fn is_inside(s: &Session, mut b: Option<Id>, ancestor: Id) -> bool {
    while let Some(x) = b {
        if x == ancestor {
            return true;
        }
        b = s.project.bins.iter().find(|y| y.id == x).and_then(|y| y.parent);
    }
    false
}

/// Every file in a folder and the folders inside it.
fn media_in(s: &Session, b: Option<Id>, recursive: bool) -> Vec<Id> {
    let mut out: Vec<Id> = s.project.media.iter().filter(|m| m.bin == b).map(|m| m.id).collect();
    if recursive {
        for child in s.project.bins.iter().filter(|x| x.parent == b && x.search.is_none()) {
            out.extend(media_in(s, Some(child.id), true));
        }
    }
    out
}

/// The cards of a folder in the order they are listed: folders by name, then files as sorted.
pub(super) fn cards_of(s: &Session, bin: Option<Id>) -> Vec<Id> {
    let mut folders: Vec<&Bin> = bins_in(s, bin, false).into_iter().filter_map(|b| s.project.bins.iter().find(|x| x.id == b)).collect();
    folders.sort_by_key(|b| b.name.to_lowercase());
    let files = match bin.and_then(|b| s.project.bins.iter().find(|x| x.id == b)).and_then(|b| b.search.as_ref()) {
        Some(search) => search_matches(s, search),
        None => media_in(s, bin, false),
    };
    let mut out: Vec<Id> = folders.iter().map(|b| b.id).collect();
    out.extend(sorted(s, files));
    out
}

/// The folder an item is in: None for the top level.
pub(super) fn parent_of(s: &Session, item: Id) -> Option<Option<Id>> {
    if let Some(m) = s.project.media(item) {
        return Some(m.bin);
    }
    s.project.bins.iter().find(|b| b.id == item).map(|b| b.parent)
}

pub(super) fn bin_exists(s: &Session, b: Id) -> bool {
    s.project.bins.iter().any(|x| x.id == b)
}

fn bins_in(s: &Session, b: Option<Id>, recursive: bool) -> Vec<Id> {
    let mut out: Vec<Id> = s.project.bins.iter().filter(|x| x.parent == b).map(|x| x.id).collect();
    if recursive {
        let kids = out.clone();
        for k in kids {
            out.extend(bins_in(s, Some(k), true));
        }
    }
    out
}

// ---- searching ---------------------------------------------------------------------------------

pub const COLUMNS: &[&str] = &["Name", "Type", "Duration", "Size", "Frame rate", "Path", "Label", "Description", "Scene", "Shot", "Log Note", "Comment", "Tape Name", "Client", "Camera Angle", "Status"];

/// What a column says about a file, as text.
pub fn cell(m: &Media, column: &str) -> String {
    match column.to_lowercase().as_str() {
        "name" => m.name.clone(),
        "type" => match m.kind { MediaKind::Video => "Video", MediaKind::Audio => "Sound", MediaKind::Image => "Picture" }.to_string(),
        "duration" => if m.kind == MediaKind::Image { String::new() } else { format!("{:.3}", to_secs(m.duration)) },
        "size" => if m.width > 0 { format!("{} x {}", m.width, m.height) } else { String::new() },
        "frame rate" => if m.has_video && m.kind != MediaKind::Image { format!("{:.3}", m.fps.as_f64()) } else { String::new() },
        "path" => m.path.clone(),
        "status" => if m.offline { "Offline".into() } else { String::new() },
        other => m.fields.iter().find(|(k, _)| k.to_lowercase() == other).map(|(_, v)| v.clone()).unwrap_or_default(),
    }
}

fn row_matches(m: &Media, r: &SearchRow, case: bool) -> bool {
    let (mut have, mut want) = (cell(m, &r.column), r.text.clone());
    if !case {
        have = have.to_lowercase();
        want = want.to_lowercase();
    }
    match r.operator.as_str() {
        "contains" => have.contains(&want),
        "notContains" => !have.contains(&want),
        "equals" => have == want,
        "startsWith" => have.starts_with(&want),
        "endsWith" => have.ends_with(&want),
        "isEmpty" => have.is_empty(),
        _ => false,
    }
}

pub fn search_matches(s: &Session, search: &Search) -> Vec<Id> {
    s.project.media.iter().filter(|m| {
        !search.rows.is_empty() && if search.match_all { search.rows.iter().all(|r| row_matches(m, r, search.case_sensitive)) } else { search.rows.iter().any(|r| row_matches(m, r, search.case_sensitive)) }
    }).map(|m| m.id).collect()
}

fn known_column(c: &str) -> Option<String> {
    COLUMNS.iter().find(|x| x.eq_ignore_ascii_case(c)).map(|x| x.to_string())
}

fn search_from(p: &Value, base: Option<&Search>) -> Result<Search> {
    let mut sr = base.cloned().unwrap_or(Search { rows: vec![], match_all: true, case_sensitive: false });
    let ops = ["contains", "notContains", "equals", "startsWith", "endsWith", "isEmpty"];
    let make = |column: Option<&str>, op: Option<&str>, t: Option<&str>| -> Result<SearchRow> {
        let column = known_column(column.unwrap_or("Name")).ok_or_else(|| EditError(format!("\"{}\" is not a column. Use one of: {}.", column.unwrap_or(""), COLUMNS.join(", "))))?;
        let op = op.unwrap_or("contains");
        if !ops.contains(&op) {
            bail!("The operator must be one of: {}.", ops.join(", "));
        }
        Ok(SearchRow { column, operator: op.to_string(), text: t.unwrap_or("").to_string() })
    };
    let rows = match p.get("rows") {
        Some(Value::String(t)) => serde_json::from_str::<Vec<Value>>(t).ok(),
        Some(Value::Array(a)) => Some(a.clone()),
        _ => None,
    };
    if let Some(list) = rows {
        let mut out = vec![];
        for r in list {
            out.push(make(r.get("column").and_then(Value::as_str), r.get("operator").and_then(Value::as_str), r.get("text").and_then(Value::as_str))?);
        }
        sr.rows = out;
    } else if text(p, "column").is_some() || text(p, "operator").is_some() || text(p, "text").is_some() {
        let cur = sr.rows.first().cloned();
        let row = make(text(p, "column").or(cur.as_ref().map(|r| r.column.as_str())), text(p, "operator").or(cur.as_ref().map(|r| r.operator.as_str())), text(p, "text").or(cur.as_ref().map(|r| r.text.as_str())))?;
        sr.rows = vec![row];
    }
    if let Some(b) = flag(p, "matchAll") { sr.match_all = b; }
    if let Some(b) = flag(p, "caseSensitive") { sr.case_sensitive = b; }
    Ok(sr)
}

// ---- folders -----------------------------------------------------------------------------------

fn put_bin(s: &mut Session, name: &str, parent: Option<Id>, search: Option<Search>) -> Id {
    let bid = s.project.new_id();
    s.project.bins.push(Bin { id: bid, name: name.to_string(), parent, search });
    bid
}

fn move_into(s: &mut Session, list: &[Id], target: Option<Id>) -> Result<usize> {
    let mut moved = 0;
    for it in list {
        if let Some(m) = s.project.media.iter_mut().find(|m| m.id == *it) {
            m.bin = target;
            moved += 1;
        } else if let Some(i) = s.project.bins.iter().position(|b| b.id == *it) {
            if is_inside(s, target, *it) {
                bail!("A folder cannot be put inside itself.");
            }
            s.project.bins[i].parent = target;
            moved += 1;
        } else {
            bail!("There is nothing in the library numbered {it}.");
        }
    }
    Ok(moved)
}

fn new_bin(s: &mut Session, p: &Value) -> Result<Value> {
    let parent = folder_arg(s, p, "parent")?;
    let name = text(p, "name").unwrap_or("Folder").trim().to_string();
    if name.is_empty() {
        bail!("Give the folder a name.");
    }
    let b = put_bin(s, &name, parent, None);
    if let Some(list) = json_list(p, "items") {
        move_into(s, &list, Some(b))?;
    }
    s.lib_sel = vec![b];
    Ok(json!({ "bin": b }))
}

fn new_bin_from_selection(s: &mut Session, p: &Value) -> Result<Value> {
    let chosen: Vec<Id> = s.lib_sel.iter().copied().filter(|i| s.project.media.iter().any(|m| m.id == *i)).collect();
    if chosen.is_empty() {
        bail!("Choose some files in the library first.");
    }
    let parent = s.project.media.iter().find(|m| m.id == chosen[0]).and_then(|m| m.bin);
    let b = put_bin(s, text(p, "name").unwrap_or("Folder"), parent, None);
    move_into(s, &chosen, Some(b))?;
    s.lib_sel = vec![b];
    Ok(json!({ "bin": b, "files": chosen.len() }))
}

fn new_search_bin(s: &mut Session, p: &Value) -> Result<Value> {
    let parent = folder_arg(s, p, "parent")?;
    let mut search = search_from(p, None)?;
    if search.rows.is_empty() {
        search.rows = vec![SearchRow { column: "Name".into(), operator: "contains".into(), text: String::new() }];
    }
    let b = put_bin(s, text(p, "name").unwrap_or("Search"), parent, Some(search));
    Ok(json!({ "bin": b, "matches": search_matches(s, s.project.bins.last().unwrap().search.as_ref().unwrap()).len() }))
}

fn search_bin(s: &Session, p: &Value) -> Result<usize> {
    let b = need(id(p, "bin"), "which search folder")?;
    let i = bin_idx(s, b)?;
    if s.project.bins[i].search.is_none() {
        bail!("\"{}\" is an ordinary folder, not a search folder.", s.project.bins[i].name);
    }
    Ok(i)
}

fn rename_bin(s: &mut Session, p: &Value) -> Result<Value> {
    let i = bin_idx(s, need(id(p, "bin"), "which folder")?)?;
    let n = need(text(p, "name"), "the new name")?.trim().to_string();
    if n.is_empty() {
        bail!("Give the folder a name.");
    }
    s.project.bins[i].name = n;
    Ok(json!({}))
}

fn edit_search(s: &mut Session, p: &Value) -> Result<Value> {
    let i = search_bin(s, p)?;
    let sr = search_from(p, s.project.bins[i].search.as_ref())?;
    if let Some(n) = text(p, "name") {
        s.project.bins[i].name = n.to_string();
    }
    s.project.bins[i].search = Some(sr.clone());
    Ok(json!({ "matches": search_matches(s, &sr).len() }))
}

fn delete_search(s: &mut Session, p: &Value) -> Result<Value> {
    let i = search_bin(s, p)?;
    let b = s.project.bins.remove(i).id;
    s.lib_sel.retain(|x| *x != b);
    Ok(json!({}))
}

fn search_items(s: &mut Session, p: &Value) -> Result<Value> {
    let i = search_bin(s, p)?;
    let ids = sorted(s, search_matches(s, s.project.bins[i].search.as_ref().unwrap()));
    Ok(json!({ "items": ids.iter().filter_map(|m| s.project.media(*m)).map(|m| item_json(m)).collect::<Vec<_>>() }))
}

fn chosen(s: &Session, p: &Value) -> Result<Vec<Id>> {
    let list = json_list(p, "items").unwrap_or_else(|| s.lib_sel.clone());
    if list.is_empty() {
        bail!("Choose something in the library first, or say which items.");
    }
    Ok(list)
}

fn move_to_bin(s: &mut Session, p: &Value) -> Result<Value> {
    let list = chosen(s, p)?;
    let target = folder_arg(s, p, "bin")?;
    let n = move_into(s, &list, target)?;
    Ok(json!({ "moved": n }))
}

fn delete_items(s: &mut Session, p: &Value) -> Result<Value> {
    let list = chosen(s, p)?;
    let mut files: Vec<Id> = vec![];
    let mut folders: Vec<Id> = vec![];
    for it in &list {
        if s.project.media.iter().any(|m| m.id == *it) {
            files.push(*it);
        } else if s.project.bins.iter().any(|b| b.id == *it) {
            folders.push(*it);
            files.extend(media_in(s, Some(*it), true));
            folders.extend(bins_in(s, Some(*it), true));
        } else {
            bail!("There is nothing in the library numbered {it}.");
        }
    }
    files.sort_unstable();
    files.dedup();
    let force = flag(p, "force");
    for f in &files {
        media_remove(s, &json!({ "media": f, "force": force }))?;
    }
    s.project.bins.retain(|b| !folders.contains(&b.id));
    s.lib_sel.clear();
    Ok(json!({ "files": files.len(), "folders": folders.len() }))
}

fn select(s: &mut Session, p: &Value) -> Result<Value> {
    let list = need(json_list(p, "items"), "a list of numbers")?;
    for it in &list {
        if !s.project.media.iter().any(|m| m.id == *it) && !s.project.bins.iter().any(|b| b.id == *it) {
            bail!("There is nothing in the library numbered {it}.");
        }
    }
    s.lib_sel = list.clone();
    Ok(json!({ "selected": list.len() }))
}

fn select_all(s: &mut Session, p: &Value) -> Result<Value> {
    let bin = folder_arg(s, p, "bin")?;
    let open = json_list(p, "expanded").unwrap_or_default();
    let mut out: Vec<Id> = vec![];
    fn walk(s: &Session, at: Option<Id>, open: &[Id], out: &mut Vec<Id>) {
        for b in s.project.bins.iter().filter(|x| x.parent == at) {
            out.push(b.id);
            if open.contains(&b.id) {
                walk(s, Some(b.id), open, out);
            }
        }
        out.extend(s.project.media.iter().filter(|m| m.bin == at).map(|m| m.id));
    }
    walk(s, bin, &open, &mut out);
    s.lib_sel = out.clone();
    Ok(json!({ "selected": out.len() }))
}

fn deselect_all(s: &mut Session, _: &Value) -> Result<Value> {
    s.lib_sel.clear();
    Ok(json!({}))
}

// ---- listing -----------------------------------------------------------------------------------

fn item_json(m: &Media) -> Value {
    json!({
        "id": m.id, "type": "media", "name": m.name, "kind": m.kind, "bin": m.bin, "path": m.path, "duration": to_secs(m.duration), "width": m.width, "height": m.height,
        "fps": m.fps.as_f64(), "hasVideo": m.has_video, "hasAudio": m.has_audio, "offline": m.offline, "proxy": m.proxy, "fields": m.fields,
        "markIn": m.mark_in.map(to_secs), "markOut": m.mark_out.map(to_secs),
    })
}

fn sort_key(m: &Media, column: &str) -> (f64, String) {
    let t = cell(m, column);
    match column.to_lowercase().as_str() {
        "duration" | "frame rate" => (t.parse().unwrap_or(0.0), String::new()),
        "size" => ((m.width as f64) * (m.height as f64), String::new()),
        _ => (0.0, t.to_lowercase()),
    }
}

/// Files in the order the library is sorted by.
fn sorted(s: &Session, mut ids: Vec<Id>) -> Vec<Id> {
    let lib = &s.project.lib;
    ids.sort_by(|a, b| {
        let (ma, mb) = (s.project.media(*a).unwrap(), s.project.media(*b).unwrap());
        let (ka, kb) = (sort_key(ma, &lib.sort_column), sort_key(mb, &lib.sort_column));
        let o = ka.0.partial_cmp(&kb.0).unwrap_or(std::cmp::Ordering::Equal).then(ka.1.cmp(&kb.1)).then(ma.id.cmp(&mb.id));
        if lib.descending { o.reverse() } else { o }
    });
    ids
}

fn items(s: &mut Session, p: &Value) -> Result<Value> {
    let bin = match id(p, "bin") { Some(b) => { bin_idx(s, b)?; Some(b) } None => None };
    let recursive = flag(p, "recursive") == Some(true);
    let mut ids: Vec<Id> = match bin.and_then(|b| s.project.bins.iter().find(|x| x.id == b)).and_then(|b| b.search.as_ref()) {
        Some(search) => search_matches(s, search),
        None => media_in(s, bin, recursive),
    };
    let lib = &s.project.lib;
    ids = sorted(s, ids);
    let mut out: Vec<Value> = vec![];
    let folders = if bin.map_or(true, |b| s.project.bins.iter().any(|x| x.id == b && x.search.is_none())) { bins_in(s, bin, recursive) } else { vec![] };
    let mut named: Vec<&Bin> = folders.iter().filter_map(|b| s.project.bins.iter().find(|x| x.id == *b)).collect();
    named.sort_by_key(|b| b.name.to_lowercase());
    for b in named {
        out.push(json!({ "id": b.id, "type": if b.search.is_some() { "searchBin" } else { "bin" }, "name": b.name, "parent": b.parent, "files": if let Some(sr) = &b.search { search_matches(s, sr).len() } else { media_in(s, Some(b.id), true).len() } }));
    }
    out.extend(ids.iter().filter_map(|m| s.project.media(*m)).map(item_json));
    Ok(json!({ "bin": bin, "items": out, "sort": lib.sort_column, "descending": lib.descending }))
}

fn set_marks(s: &mut Session, p: &Value) -> Result<Value> {
    let mid = need(id(p, "item"), "which file")?;
    let fps = s.project.seq.fps;
    let Some(m) = s.project.media.iter_mut().find(|m| m.id == mid) else { bail!("That file is not in the library.") };
    if m.kind == MediaKind::Image {
        bail!("A picture has no length to mark.");
    }
    let get = |k: &str| -> Option<Option<Tick>> {
        match p.get(k) {
            Some(Value::Null) => Some(None),
            Some(v) => v.as_f64().map(|x| Some(fps.snap(secs(x).clamp(0, m.duration)))),
            None => None,
        }
    };
    let (a, b) = (get("in"), get("out"));
    if a.is_none() && b.is_none() {
        bail!("Say where it starts (in) and/or ends (out), or null to clear.");
    }
    let (mut mi, mut mo) = (m.mark_in, m.mark_out);
    if let Some(x) = a { mi = x; }
    if let Some(x) = b { mo = x; }
    if let (Some(x), Some(y)) = (mi, mo) {
        if x >= y {
            bail!("The start has to come before the end.");
        }
    }
    (m.mark_in, m.mark_out) = (mi, mo);
    Ok(json!({ "in": mi.map(to_secs), "out": mo.map(to_secs) }))
}

fn notes(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({ "text": s.project.notes }))
}

fn set_notes(s: &mut Session, p: &Value) -> Result<Value> {
    let t = need(text(p, "text"), "the text")?;
    match text(p, "merge").unwrap_or("replace") {
        "append" => {
            if !s.project.notes.is_empty() && !s.project.notes.ends_with('\n') {
                s.project.notes.push('\n');
            }
            s.project.notes.push_str(t);
        }
        "replace" => s.project.notes = t.to_string(),
        other => bail!("merge must be replace or append, not \"{other}\"."),
    }
    Ok(json!({ "length": s.project.notes.chars().count() }))
}

fn inspect(s: &mut Session, _: &Value) -> Result<Value> {
    let p = &s.project;
    let used: Vec<Id> = p.seq.clips().filter_map(|c| c.media).collect();
    Ok(json!({
        "name": p.name, "notes": p.notes, "width": p.seq.width, "height": p.seq.height, "fps": p.seq.fps.as_f64(), "workingSpace": p.working_space,
        "files": p.media.len(), "video": p.media.iter().filter(|m| m.kind == MediaKind::Video).count(), "sound": p.media.iter().filter(|m| m.kind == MediaKind::Audio).count(), "pictures": p.media.iter().filter(|m| m.kind == MediaKind::Image).count(),
        "unused": p.media.iter().filter(|m| !used.contains(&m.id)).count(), "offline": p.media.iter().filter(|m| m.offline).count(), "withProxies": p.media.iter().filter(|m| m.proxy.is_some()).count(), "proxiesOn": p.proxies_on,
        "folders": p.bins.iter().map(|b| json!({ "id": b.id, "name": b.name, "parent": b.parent, "search": b.search.is_some() })).collect::<Vec<_>>(),
        "clips": p.seq.clips().count(), "tracks": p.seq.tracks.len(), "duration": to_secs(p.seq.duration()), "markers": p.seq.markers.len(), "captionTracks": p.seq.captions.len(), "ingest": p.ingest,
    }))
}

// ---- how the library looks ---------------------------------------------------------------------

fn sort(s: &mut Session, p: &Value) -> Result<Value> {
    let c = need(text(p, "column"), "which column")?;
    let Some(col) = known_column(c) else { bail!("\"{c}\" is not a column. Use one of: {}.", COLUMNS.join(", ")) };
    s.project.lib.sort_column = col;
    s.project.lib.descending = flag(p, "descending").unwrap_or(false);
    Ok(json!({}))
}

fn columns_list(s: &mut Session, _: &Value) -> Result<Value> {
    Ok(json!({ "columns": s.project.lib.columns.iter().map(|(n, w)| json!({ "name": n, "width": w })).collect::<Vec<_>>(), "available": COLUMNS }))
}

fn columns_set(s: &mut Session, p: &Value) -> Result<Value> {
    let raw: Vec<Value> = match p.get("columns") {
        Some(Value::String(t)) => serde_json::from_str(t).map_err(|_| EditError("columns is a list of names.".into()))?,
        Some(Value::Array(a)) => a.clone(),
        _ => bail!("Say which columns."),
    };
    let mut out: Vec<(String, f64)> = vec![];
    for c in raw {
        let (name, width) = match &c {
            Value::String(n) => (n.clone(), None),
            v => (v.get("name").and_then(Value::as_str).unwrap_or("").to_string(), v.get("width").and_then(Value::as_f64)),
        };
        let Some(col) = known_column(&name) else { bail!("\"{name}\" is not a column. Use one of: {}.", COLUMNS.join(", ")) };
        if out.iter().any(|(n, _)| *n == col) {
            bail!("The column {col} is listed twice.");
        }
        let keep = s.project.lib.columns.iter().find(|(n, _)| *n == col).map(|x| x.1).unwrap_or(120.0);
        out.push((col, width.unwrap_or(keep).clamp(40.0, 800.0)));
    }
    if out.is_empty() {
        bail!("Keep at least one column.");
    }
    s.project.lib.columns = out;
    Ok(json!({}))
}

fn columns_resize(s: &mut Session, p: &Value) -> Result<Value> {
    let c = need(text(p, "column"), "which column")?;
    let w = need(num(p, "width"), "a width")?;
    let Some(col) = s.project.lib.columns.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(c)) else { bail!("\"{c}\" is not one of the columns shown.") };
    col.1 = w.clamp(40.0, 800.0);
    Ok(json!({ "width": col.1 }))
}

fn view_get(s: &mut Session, _: &Value) -> Result<Value> {
    let l = &s.project.lib;
    Ok(json!({ "view": l.view, "iconSize": l.icon_size, "fontSize": l.font_size, "previewArea": l.preview_area, "thumbnails": l.thumbnails, "thumbnailsShowEffects": l.thumbnails_show_effects, "hoverScrub": l.hover_scrub, "thumbnailControlsAllDevices": l.thumbnail_controls_all_devices, "sort": l.sort_column, "descending": l.descending }))
}

fn view_set(s: &mut Session, p: &Value) -> Result<Value> {
    if let Some(v) = text(p, "view") {
        if !["list", "icon", "freeform"].contains(&v) {
            bail!("The view must be list, icon or freeform.");
        }
        s.project.lib.view = v.to_string();
    }
    if let Some(v) = num(p, "iconSize") {
        s.project.lib.icon_size = v.clamp(0.5, 3.0);
    }
    if let Some(v) = text(p, "fontSize") {
        if !["small", "medium", "large", "extraLarge"].contains(&v) {
            bail!("The text size must be small, medium, large or extraLarge.");
        }
        s.project.lib.font_size = v.to_string();
    }
    let l = &mut s.project.lib;
    for (k, slot) in [("previewArea", &mut l.preview_area), ("thumbnails", &mut l.thumbnails), ("thumbnailsShowEffects", &mut l.thumbnails_show_effects), ("hoverScrub", &mut l.hover_scrub), ("thumbnailControlsAllDevices", &mut l.thumbnail_controls_all_devices)] {
        if let Some(b) = flag(p, k) {
            *slot = b;
        }
    }
    view_get(s, p)
}

// ---- notes about files and clips ---------------------------------------------------------------

fn meta_fields<'a>(s: &'a Session, p: &Value) -> Result<(Option<Id>, Option<Id>)> {
    let (item, clip) = (id(p, "item"), id(p, "clip"));
    match (item, clip) {
        (Some(m), None) if s.project.media(m).is_some() => Ok((Some(m), None)),
        (None, Some(c)) if s.project.seq.clip(c).is_some() => Ok((None, Some(c))),
        (Some(_), None) => bail!("That file is not in the library."),
        (None, Some(_)) => bail!("That clip is not on the timeline."),
        (None, None) => {
            // Default to the selected clip.
            match s.selection.first() {
                Some(c) => Ok((None, Some(*c))),
                None => bail!("Say which file (item) or clip."),
            }
        }
        _ => bail!("Say a file (item) or a clip, not both."),
    }
}

fn meta_get(s: &mut Session, p: &Value) -> Result<Value> {
    let (item, clip) = meta_fields(s, p)?;
    if let Some(m) = item.and_then(|m| s.project.media(m)) {
        let mut f = serde_json::Map::new();
        f.insert("Name".into(), json!(m.name));
        for (k, v) in &m.fields {
            f.insert(k.clone(), json!(v));
        }
        return Ok(json!({ "item": m.id, "fields": f }));
    }
    let c = s.project.seq.clip(clip.unwrap()).unwrap();
    let mut f = serde_json::Map::new();
    f.insert("Name".into(), json!(c.name));
    f.insert("Label".into(), json!(c.label));
    for (k, v) in &c.fields {
        f.insert(k.clone(), json!(v));
    }
    Ok(json!({ "clip": c.id, "fields": f }))
}

fn meta_set(s: &mut Session, p: &Value) -> Result<Value> {
    let (item, clip) = meta_fields(s, p)?;
    let mut list: Vec<(String, String)> = vec![];
    match p.get("fields") {
        Some(Value::Object(o)) => list.extend(o.iter().map(|(k, v)| (k.clone(), v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())))),
        Some(Value::String(t)) => list.extend(serde_json::from_str::<std::collections::BTreeMap<String, String>>(t).map_err(|_| EditError("fields is {name: text}.".into()))?),
        _ => {}
    }
    if let (Some(f), Some(v)) = (text(p, "field"), text(p, "value")) {
        list.push((f.to_string(), v.to_string()));
    }
    if list.is_empty() {
        bail!("Say which note and what to write: field and value, or fields.");
    }
    for (k, v) in &list {
        let k = k.trim();
        if k.is_empty() || k.chars().count() > 40 {
            bail!("A note's name is 1 to 40 letters.");
        }
        let lower = k.to_lowercase();
        if let Some(mid) = item {
            let m = s.project.media.iter_mut().find(|m| m.id == mid).unwrap();
            if lower == "name" {
                if v.trim().is_empty() {
                    bail!("A file needs a name.");
                }
                m.name = v.clone();
            } else if v.is_empty() {
                m.fields.retain(|x, _| x.to_lowercase() != lower);
            } else {
                m.fields.retain(|x, _| x.to_lowercase() != lower);
                m.fields.insert(k.to_string(), v.clone());
            }
        } else {
            let c = s.project.seq.clip_mut(clip.unwrap()).unwrap();
            match lower.as_str() {
                "name" => c.name = v.clone(),
                "label" => c.label = if v.is_empty() { None } else { Some(v.clone()) },
                _ => {
                    c.fields.retain(|x, _| x.to_lowercase() != lower);
                    if !v.is_empty() {
                        c.fields.insert(k.to_string(), v.clone());
                    }
                }
            }
        }
    }
    Ok(json!({ "set": list.len() }))
}

fn color_info(s: &mut Session, p: &Value) -> Result<Value> {
    let mid = need(id(p, "item"), "which file")?;
    let Some(m) = s.project.media(mid) else { bail!("That file is not in the library.") };
    if !m.has_video {
        bail!("\"{}\" has no picture, so it has no colour space.", m.name);
    }
    let label = p.get("spaces").and_then(|v| v.as_array()).and_then(|a| a.iter().find(|x| x["id"] == m.color_space.as_str())).cloned();
    Ok(json!({ "item": m.id, "space": m.color_space, "label": label.as_ref().and_then(|x| x["label"].as_str()), "hdr": label.as_ref().and_then(|x| x["hdr"].as_bool()),
        "curveOnly": label.as_ref().and_then(|x| x["curveOnly"].as_bool()), "projectSpace": s.project.working_space, "converted": m.color_space != s.project.working_space }))
}
