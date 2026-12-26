//! The picture-sized "freeform" view of the library, where cards are placed by hand, and the numbered
//! places that keep a way of showing the library.

use super::library::{bin_exists, cards_of, parent_of};
use super::*;
use crate::model::{Arrangement, FreeBin, ViewPreset};

pub static FREEFORM: &[Command] = &[
    cmd!("board.layout", "Lay the cards out", "Library", "", false, layout, "Give every card a place in the freeform view of a folder, keeping the ones that already have one. Returns where they are.", [opt("bin", "number", "The folder. Default the top level."), opt("width", "number", "Width of the view in pixels. Default 960.")]),
    cmd!("board.move", "Move cards", "Library", "", true, move_cards, "Put cards at places in the freeform view: the first at x, y and the others keeping their distance, or each at its own place in positions.", [
        opt("items", "text", "Which cards (a list). Default the chosen ones."), opt("x", "number", "Left edge in pixels."), opt("y", "number", "Top edge in pixels."), opt("positions", "text", "Or {id: [x, y]} for several."),
        opt("snap", "bool", "Snap to the grid. Default as in the options."), opt("width", "number", "Width of the view, to keep cards inside it.")]),
    cmd!("board.resize", "Change card size", "Library", "", true, resize, "Make cards bigger or smaller.", [
        opt("items", "text", "Which cards (a list). Default the chosen ones."), opt("size", "number", "Size from 0.5 to 4, where 1 is the usual."), opt("step", "number", "Or 1 for a step bigger, -1 for a step smaller."), opt("width", "number", "Width of the view.")]),
    cmd!("board.align-to-grid", "Snap cards to the grid", "Library", "", true, align, "Move every card of a folder to the nearest grid point.", [opt("bin", "number", "The folder. Default the top level."), opt("grid", "number", "New grid spacing in pixels."), opt("width", "number", "Width of the view.")]),
    cmd!("board.reset", "Put the cards back in a grid", "Library", "", true, reset, "Forget where cards were placed and sizes, and lay them out in order.", [opt("bin", "number", "The folder. Default the top level.")]),
    cmd!("board.stack", "Stack cards", "Library", "", true, stack, "Pile cards on top of each other at the first one's place.", [opt("items", "text", "Which cards (a list, at least two). Default the chosen ones."), opt("width", "number", "Width of the view.")]),
    cmd!("board.unstack", "Spread a stack out", "Library", "", true, unstack, "Lay cards out in a row from the first one's place.", [opt("items", "text", "Which cards (a list). Default the chosen ones."), opt("width", "number", "Width of the view, where the row wraps.")]),
    cmd!("board.save-arrangement", "Save the arrangement", "Library", "", true, save_arrangement, "Keep where the cards are, under a name, to come back to.", [req("name", "text", "Its name."), opt("bin", "number", "The folder. Default the top level."), opt("width", "number", "Width of the view.")]),
    cmd!("board.restore-arrangement", "Bring back an arrangement", "Library", "", true, restore_arrangement, "Put the cards where a saved arrangement had them.", [req("name", "text", "Its name."), opt("bin", "number", "The folder. Default the top level.")]),
    cmd!("board.delete-arrangement", "Delete an arrangement", "Library", "", true, delete_arrangement, "Throw away a saved arrangement.", [req("name", "text", "Its name."), opt("bin", "number", "The folder. Default the top level.")]),
    cmd!("board.arrangements", "List arrangements", "Library", "", false, arrangements, "The arrangements saved for a folder.", [opt("bin", "number", "The folder. Default the top level.")]),
    cmd!("board.options", "Freeform view options", "Library", "", true, options, "Grid spacing, snapping, names and lengths on cards, and the usual card width.", [
        opt("grid", "number", "Grid spacing in pixels, 2 to 200."), opt("snap", "bool", "Snap moved cards to the grid."), opt("showNames", "bool", "Show names on cards."), opt("showDurations", "bool", "Show lengths on cards."), opt("cardSize", "number", "Usual card width in pixels, 40 to 600.")]),
    // Numbered places for ways of showing the library
    cmd!("view-preset.list", "List saved views", "Library", "", false, preset_list, "The ways of showing the library kept in places 1 to 10.", []),
    cmd!("view-preset.save", "Save this view", "Library", "", true, preset_save, "Keep the way the library is shown now in a numbered place, replacing what was there.", [opt("slot", "number", "1 to 10. Default the first empty one."), opt("name", "text", "Its name.")]),
    cmd!("view-preset.save-as", "Save this view as a new one", "Library", "", true, preset_save_as, "Keep the way the library is shown now in an empty place.", [opt("name", "text", "Its name."), opt("slot", "number", "1 to 10. Default the first empty one.")]),
    cmd!("view-preset.restore", "Bring back a saved view", "Library", "", true, preset_restore, "Show the library the way it was saved.", [req("slot", "number", "1 to 10.")]),
    cmd!("view-preset.rename", "Rename a saved view", "Library", "", true, preset_rename, "Give a saved view another name.", [req("slot", "number", "1 to 10."), req("name", "text", "The new name.")]),
    cmd!("view-preset.delete", "Delete a saved view", "Library", "", true, preset_delete, "Empty a numbered place.", [req("slot", "number", "1 to 10.")]),
];

const GAP: f64 = 16.0;

fn bin_arg(s: &Session, p: &Value) -> Result<Option<Id>> {
    match id(p, "bin") {
        None => Ok(None),
        Some(b) if bin_exists(s, b) => Ok(Some(b)),
        Some(_) => bail!("That library folder is not there."),
    }
}

fn key(bin: Option<Id>) -> String {
    bin.map_or("root".to_string(), |b| b.to_string())
}

fn width_of(p: &Value) -> f64 {
    num(p, "width").unwrap_or(960.0).clamp(200.0, 20000.0)
}

fn items_arg(s: &Session, p: &Value) -> Result<Vec<Id>> {
    let list = super::footage::list_arg(p, "items").unwrap_or_else(|| s.lib_sel.clone());
    if list.is_empty() {
        bail!("Choose cards first, or name them in items.");
    }
    for i in &list {
        if parent_of(s, *i).is_none() {
            bail!("A card you named is not in the library.");
        }
    }
    Ok(list)
}

fn size_of(f: &FreeBin, item: Id) -> f64 {
    f.now.sizes.get(&item).copied().unwrap_or(1.0)
}

/// A card's width and height in pixels.
fn card_dims(s: &Session, f: &FreeBin, item: Id) -> (f64, f64) {
    let o = &s.project.freeform.options;
    let w = o.card_size * size_of(f, item);
    (w, w * 0.6 + if o.show_names { 24.0 } else { 0.0 })
}

fn overlaps(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
    a.0 < b.0 + b.2 + GAP / 2.0 && b.0 < a.0 + a.2 + GAP / 2.0 && a.1 < b.1 + b.3 + GAP / 2.0 && b.1 < a.1 + a.3 + GAP / 2.0
}

/// Give every card of the folder a place: the ones that have one keep it, the others go to the first free spot, reading left to right.
fn fill(s: &mut Session, bin: Option<Id>, width: f64) {
    let cards = cards_of(s, bin);
    let k = key(bin);
    let mut f = s.project.freeform.bins.remove(&k).unwrap_or_default();
    f.now.positions.retain(|i, _| cards.contains(i));
    f.now.sizes.retain(|i, _| cards.contains(i));
    let step = s.project.freeform.options.grid.max(2.0);
    let mut taken: Vec<(f64, f64, f64, f64)> = f.now.positions.iter().map(|(i, p)| { let d = card_dims(s, &f, *i); (p[0], p[1], d.0, d.1) }).collect();
    for c in cards {
        if f.now.positions.contains_key(&c) {
            continue;
        }
        let (w, h) = card_dims(s, &f, c);
        let mut y = GAP;
        let spot = 'search: loop {
            let mut x = GAP;
            while x + w <= width.max(w + 2.0 * GAP) {
                let r = (x, y, w, h);
                if !taken.iter().any(|t| overlaps(r, *t)) {
                    break 'search r;
                }
                x += step;
            }
            y += step;
        };
        taken.push(spot);
        f.now.positions.insert(c, [spot.0, spot.1]);
    }
    s.project.freeform.bins.insert(k, f);
}

fn positions_json(s: &Session, bin: Option<Id>) -> Value {
    let f = s.project.freeform.bins.get(&key(bin)).cloned().unwrap_or_default();
    let cards: Vec<Value> = cards_of(s, bin).into_iter().filter_map(|c| {
        let p = f.now.positions.get(&c)?;
        let (w, h) = card_dims(s, &f, c);
        Some(json!({ "id": c, "x": p[0], "y": p[1], "width": w, "height": h, "size": size_of(&f, c) }))
    }).collect();
    json!({ "bin": bin, "cards": cards, "options": s.project.freeform.options })
}

fn snap_to(v: f64, grid: f64) -> f64 {
    (v / grid).round() * grid
}

fn layout(s: &mut Session, p: &Value) -> Result<Value> {
    let bin = bin_arg(s, p)?;
    fill(s, bin, width_of(p));
    Ok(positions_json(s, bin))
}

fn move_cards(s: &mut Session, p: &Value) -> Result<Value> {
    let width = num(p, "width");
    let grid = s.project.freeform.options.grid.max(2.0);
    let snap = flag(p, "snap").unwrap_or(s.project.freeform.options.snap);
    // What to do, as (card, new left, new top).
    let mut wanted: Vec<(Id, f64, f64)> = vec![];
    match p.get("positions") {
        Some(v) if !v.is_null() => {
            let map: serde_json::Map<String, Value> = match v {
                Value::Object(o) => o.clone(),
                Value::String(t) => serde_json::from_str(t).map_err(|_| EditError("positions is {id: [x, y]}.".into()))?,
                _ => bail!("positions is {{id: [x, y]}}."),
            };
            for (k, xy) in map {
                let (Ok(item), Some(a)) = (k.parse::<Id>(), xy.as_array()) else { bail!("positions is {{id: [x, y]}}.") };
                let (Some(x), Some(y)) = (a.first().and_then(Value::as_f64), a.get(1).and_then(Value::as_f64)) else { bail!("positions is {{id: [x, y]}}.") };
                if parent_of(s, item).is_none() {
                    bail!("A card you named is not in the library.");
                }
                wanted.push((item, x, y));
            }
        }
        _ => {
            let list = items_arg(s, p)?;
            let (Some(x), Some(y)) = (num(p, "x"), num(p, "y")) else { bail!("Say where to put them (x and y), or give positions.") };
            // The first goes to x, y and the rest keep their distance from it.
            let first = list[0];
            let b = parent_of(s, first).unwrap();
            fill(s, b, width_of(p));
            let anchor = s.project.freeform.bins[&key(b)].now.positions.get(&first).copied().unwrap_or([0.0, 0.0]);
            for i in &list {
                let pb = parent_of(s, *i).unwrap();
                fill(s, pb, width_of(p));
                let at = s.project.freeform.bins[&key(pb)].now.positions.get(i).copied().unwrap_or([0.0, 0.0]);
                wanted.push((*i, x + (at[0] - anchor[0]), y + (at[1] - anchor[1])));
            }
        }
    }
    let mut moved = vec![];
    for (item, x, y) in wanted {
        let b = parent_of(s, item).unwrap();
        fill(s, b, width.unwrap_or(960.0));
        let k = key(b);
        let (w, _) = card_dims(s, &s.project.freeform.bins[&k], item);
        let mut nx = if snap { snap_to(x, grid) } else { x };
        let ny = if snap { snap_to(y, grid) } else { y };
        if let Some(wd) = width {
            nx = nx.min((wd - w).max(0.0));
        }
        let (nx, ny) = (nx.max(0.0), ny.max(0.0));
        s.project.freeform.bins.get_mut(&k).unwrap().now.positions.insert(item, [nx, ny]);
        moved.push(json!({ "id": item, "x": nx, "y": ny }));
    }
    Ok(json!({ "moved": moved }))
}

fn resize(s: &mut Session, p: &Value) -> Result<Value> {
    let list = items_arg(s, p)?;
    let (size, step) = (num(p, "size"), whole(p, "step"));
    if size.is_none() && step.is_none() {
        bail!("Say the size (size) or a step (1 or -1).");
    }
    if let Some(x) = size {
        if !(0.5..=4.0).contains(&x) {
            bail!("The size goes from 0.5 to 4.");
        }
    }
    let mut out = vec![];
    for i in list {
        let b = parent_of(s, i).unwrap();
        fill(s, b, width_of(p));
        let f = s.project.freeform.bins.get_mut(&key(b)).unwrap();
        let now = size_of(f, i);
        let next = match (size, step) {
            (Some(x), _) => x,
            (None, Some(st)) => (now + 0.25 * st.signum() as f64).clamp(0.5, 4.0),
            _ => now,
        };
        f.now.sizes.insert(i, next);
        out.push(json!({ "id": i, "size": next }));
    }
    Ok(json!({ "sizes": out }))
}

fn align(s: &mut Session, p: &Value) -> Result<Value> {
    let bin = bin_arg(s, p)?;
    if let Some(g) = num(p, "grid") {
        if !(2.0..=200.0).contains(&g) {
            bail!("The grid goes from 2 to 200 pixels.");
        }
        s.project.freeform.options.grid = g;
    }
    fill(s, bin, width_of(p));
    let grid = s.project.freeform.options.grid.max(2.0);
    for pos in s.project.freeform.bins.get_mut(&key(bin)).unwrap().now.positions.values_mut() {
        *pos = [snap_to(pos[0], grid).max(0.0), snap_to(pos[1], grid).max(0.0)];
    }
    Ok(positions_json(s, bin))
}

fn reset(s: &mut Session, p: &Value) -> Result<Value> {
    let bin = bin_arg(s, p)?;
    if let Some(f) = s.project.freeform.bins.get_mut(&key(bin)) {
        f.now = Arrangement::default();
    }
    fill(s, bin, width_of(p));
    Ok(positions_json(s, bin))
}

fn stack(s: &mut Session, p: &Value) -> Result<Value> {
    let list = items_arg(s, p)?;
    if list.len() < 2 {
        bail!("Choose at least two cards to stack.");
    }
    let first = list[0];
    let fb = parent_of(s, first).unwrap();
    if list.iter().any(|i| parent_of(s, *i) != Some(fb)) {
        bail!("Cards in different folders cannot be stacked.");
    }
    fill(s, fb, width_of(p));
    let f = s.project.freeform.bins.get_mut(&key(fb)).unwrap();
    let at = f.now.positions[&first];
    for i in &list {
        f.now.positions.insert(*i, at);
    }
    Ok(json!({ "stacked": list.len(), "at": at }))
}

fn unstack(s: &mut Session, p: &Value) -> Result<Value> {
    let list = items_arg(s, p)?;
    let first = list[0];
    let fb = parent_of(s, first).unwrap();
    if list.iter().any(|i| parent_of(s, *i) != Some(fb)) {
        bail!("Cards in different folders cannot be spread out together.");
    }
    let width = width_of(p);
    fill(s, fb, width);
    let k = key(fb);
    let start = s.project.freeform.bins[&k].now.positions[&first];
    let (mut x, mut y, mut row_h) = (start[0], start[1], 0.0f64);
    let mut out = vec![];
    for i in &list {
        let (w, h) = card_dims(s, &s.project.freeform.bins[&k], *i);
        if x + w > width && x > start[0] {
            x = start[0];
            y += row_h + GAP;
            row_h = 0.0;
        }
        s.project.freeform.bins.get_mut(&k).unwrap().now.positions.insert(*i, [x, y]);
        out.push(json!({ "id": i, "x": x, "y": y }));
        x += w + GAP;
        row_h = row_h.max(h);
    }
    Ok(json!({ "spread": out }))
}

fn arrangement_name(p: &Value) -> Result<String> {
    let n = need(text(p, "name"), "a name")?.trim().to_string();
    if n.is_empty() {
        bail!("An arrangement needs a name.");
    }
    Ok(n)
}

fn save_arrangement(s: &mut Session, p: &Value) -> Result<Value> {
    let name = arrangement_name(p)?;
    let bin = bin_arg(s, p)?;
    fill(s, bin, width_of(p));
    let f = s.project.freeform.bins.get_mut(&key(bin)).unwrap();
    let a = f.now.clone();
    let replaced = f.saved.insert(name.clone(), a).is_some();
    Ok(json!({ "name": name, "replaced": replaced }))
}

fn restore_arrangement(s: &mut Session, p: &Value) -> Result<Value> {
    let name = arrangement_name(p)?;
    let bin = bin_arg(s, p)?;
    let Some(a) = s.project.freeform.bins.get(&key(bin)).and_then(|f| f.saved.get(&name)).cloned() else { bail!("There is no arrangement called \"{name}\" for this folder.") };
    s.project.freeform.bins.get_mut(&key(bin)).unwrap().now = a;
    // Files added since then still need a place.
    fill(s, bin, width_of(p));
    Ok(positions_json(s, bin))
}

fn delete_arrangement(s: &mut Session, p: &Value) -> Result<Value> {
    let name = arrangement_name(p)?;
    let bin = bin_arg(s, p)?;
    let gone = s.project.freeform.bins.get_mut(&key(bin)).and_then(|f| f.saved.remove(&name));
    if gone.is_none() {
        bail!("There is no arrangement called \"{name}\" for this folder.");
    }
    Ok(json!({}))
}

fn arrangements(s: &mut Session, p: &Value) -> Result<Value> {
    let bin = bin_arg(s, p)?;
    let list: Vec<Value> = s.project.freeform.bins.get(&key(bin)).map(|f| f.saved.iter().map(|(n, a)| json!({ "name": n, "cards": a.positions.len() })).collect()).unwrap_or_default();
    Ok(json!({ "bin": bin, "arrangements": list }))
}

fn options(s: &mut Session, p: &Value) -> Result<Value> {
    let o = &mut s.project.freeform.options;
    if let Some(g) = num(p, "grid") {
        if !(2.0..=200.0).contains(&g) {
            bail!("The grid goes from 2 to 200 pixels.");
        }
        o.grid = g;
    }
    if let Some(c) = num(p, "cardSize") {
        if !(40.0..=600.0).contains(&c) {
            bail!("The card width goes from 40 to 600 pixels.");
        }
        o.card_size = c;
    }
    for (k, slot) in [("snap", &mut o.snap), ("showNames", &mut o.show_names), ("showDurations", &mut o.show_durations)] {
        if let Some(b) = flag(p, k) {
            *slot = b;
        }
    }
    Ok(json!({ "options": o }))
}

// ---- numbered places for views -------------------------------------------------------------------

fn slot_of(p: &Value) -> Result<u32> {
    let n = need(whole(p, "slot"), "a place from 1 to 10")?;
    if !(1..=10).contains(&n) {
        bail!("The places are numbered 1 to 10.");
    }
    Ok(n as u32)
}

fn first_free(s: &Session) -> Result<u32> {
    (1..=10u32).find(|n| !s.project.view_presets.contains_key(n)).ok_or_else(|| EditError("All ten places are used. Delete one first, or save over one with its number.".into()))
}

fn current(s: &Session, name: String) -> ViewPreset {
    ViewPreset { name, view: s.project.lib.clone(), options: s.project.freeform.options.clone() }
}

fn preset_list(s: &mut Session, _: &Value) -> Result<Value> {
    let list: Vec<Value> = s.project.view_presets.iter().map(|(n, v)| json!({ "slot": n, "name": v.name, "view": v.view.view, "sortColumn": v.view.sort_column })).collect();
    Ok(json!({ "presets": list, "free": (1..=10u32).filter(|n| !s.project.view_presets.contains_key(n)).collect::<Vec<_>>() }))
}

fn preset_save(s: &mut Session, p: &Value) -> Result<Value> {
    let slot = if p.get("slot").map_or(true, Value::is_null) { first_free(s)? } else { slot_of(p)? };
    let name = text(p, "name").map(str::to_string).or_else(|| s.project.view_presets.get(&slot).map(|v| v.name.clone())).unwrap_or_else(|| format!("View {slot}"));
    let replaced = s.project.view_presets.contains_key(&slot);
    let v = current(s, name.clone());
    s.project.view_presets.insert(slot, v);
    Ok(json!({ "slot": slot, "name": name, "replaced": replaced }))
}

fn preset_save_as(s: &mut Session, p: &Value) -> Result<Value> {
    let slot = if p.get("slot").map_or(true, Value::is_null) { first_free(s)? } else { slot_of(p)? };
    if s.project.view_presets.contains_key(&slot) {
        bail!("Place {slot} is already used. Choose another, or use \"Save this view\" to replace it.");
    }
    let name = text(p, "name").map(str::to_string).unwrap_or_else(|| format!("View {slot}"));
    let v = current(s, name.clone());
    s.project.view_presets.insert(slot, v);
    Ok(json!({ "slot": slot, "name": name }))
}

fn preset_restore(s: &mut Session, p: &Value) -> Result<Value> {
    let slot = slot_of(p)?;
    let Some(v) = s.project.view_presets.get(&slot).cloned() else { bail!("Place {slot} is empty.") };
    s.project.lib = v.view;
    s.project.freeform.options = v.options;
    Ok(json!({ "slot": slot, "name": v.name, "view": s.project.lib.view }))
}

fn preset_rename(s: &mut Session, p: &Value) -> Result<Value> {
    let slot = slot_of(p)?;
    let name = need(text(p, "name"), "a name")?.trim().to_string();
    if name.is_empty() {
        bail!("A saved view needs a name.");
    }
    let Some(v) = s.project.view_presets.get_mut(&slot) else { bail!("Place {slot} is empty.") };
    v.name = name.clone();
    Ok(json!({ "slot": slot, "name": name }))
}

fn preset_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let slot = slot_of(p)?;
    if s.project.view_presets.remove(&slot).is_none() {
        bail!("Place {slot} is empty.");
    }
    Ok(json!({ "slot": slot }))
}
