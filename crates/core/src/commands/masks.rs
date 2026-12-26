//! Masks: outlines that show or hide part of a clip's picture, or limit one effect to a region.
//! Points are fractions of the clip's own picture: (0, 0) is the top left, (1, 1) the bottom right.

use super::*;
use crate::model::{Mask, Vertex};

pub static MASKS: &[Command] = &[
    cmd!("mask.add", "Add a mask", "Masks", "", true, add, "Draw a mask on a picture clip: a rectangle, an ellipse, a polygon or any outline.", [
        opt("clip", "clip", "Which clip."), opt("shape", "choice:rectangle|ellipse|polygon|free", "Which shape. Default rectangle."), opt("position", "text", "Centre as [x, y], 0 to 1. Default the middle."), opt("size", "text", "[width, height], 0 to 1. Default [0.5, 0.5]."),
        opt("sides", "number", "Sides of a polygon. Default 6."), opt("points", "text", "Corner points [[x, y], ...] for a free outline."), opt("name", "text", "Name."), opt("effect", "text", "Limit this effect (its number on the clip) to the mask."),
        opt("mode", "choice:add|subtract|intersect|lighten|darken|difference|none", "How it combines with the masks before it. Default add."), opt("feather", "number", "Soft edge, in pixels of the picture. Default 0.")]),
    cmd!("mask.remove", "Delete a mask", "Masks", "", true, remove, "Take a mask off a clip.", [opt("clip", "clip", "Which clip."), opt("mask", "text", "Mask number, name or id. Default the chosen one.")]),
    cmd!("mask.set", "Change a mask", "Masks", "", true, set, "Change how a mask works: soft edge, strength, grow or shrink, inversion, combining.", [
        opt("clip", "clip", "Which clip."), opt("mask", "text", "Which mask."), opt("name", "text", "Name."), opt("inverted", "bool", "Show what is outside instead."), opt("mode", "choice:add|subtract|intersect|lighten|darken|difference|none", "How it combines."),
        opt("feather", "number", "Soft edge in pixels, 0 to 500."), opt("opacity", "number", "Strength, 0 to 100."), opt("expansion", "number", "Grow (positive) or shrink (negative) in pixels."), opt("trackMethod", "choice:none|position", "What it follows."),
        opt("effect", "text", "Limit this effect, or \"none\" for the whole clip."), opt("merge", "bool", "Join with the previous change in the undo list."), opt("begin", "bool", "Start a new undo step.")]),
    cmd!("mask.move-vertex", "Move a mask point", "Masks", "", true, move_vertex, "Move one corner of the outline.", [
        opt("clip", "clip", "Which clip."), opt("mask", "text", "Which mask."), req("vertex", "number", "Point number from 0."), req("to", "text", "[x, y], 0 to 1."), opt("handles", "bool", "Take its curve handles along. Default true."), opt("merge", "bool", "Join with the previous change in the undo list."), opt("begin", "bool", "Start a new undo step.")]),
    cmd!("mask.translate", "Move a whole mask", "Masks", "", true, translate, "Slide the whole outline.", [opt("clip", "clip", "Which clip."), opt("mask", "text", "Which mask."), req("delta", "text", "[across, down] as fractions of the picture."), opt("merge", "bool", "Join with the previous change in the undo list."), opt("begin", "bool", "Start a new undo step.")]),
    cmd!("mask.add-vertex", "Add a mask point", "Masks", "", true, add_vertex, "Put a new point on the outline, near the place given.", [opt("clip", "clip", "Which clip."), opt("mask", "text", "Which mask."), req("at", "text", "[x, y], 0 to 1.")]),
    cmd!("mask.remove-vertex", "Delete a mask point", "Masks", "", true, remove_vertex, "Take a point off the outline. An outline needs at least three.", [opt("clip", "clip", "Which clip."), opt("mask", "text", "Which mask."), req("vertex", "number", "Point number from 0.")]),
    cmd!("mask.toggle-vertex-smooth", "Make a point smooth or sharp", "Masks", "", true, toggle_smooth, "Switch a corner between a sharp point and a smooth curve.", [opt("clip", "clip", "Which clip."), opt("mask", "text", "Which mask."), req("vertex", "number", "Point number from 0.")]),
    cmd!("mask.round-corners", "Round the corners", "Masks", "", true, round_corners, "Turn every corner into a curve. 0 leaves sharp corners; 1 is the roundest.", [opt("clip", "clip", "Which clip."), opt("mask", "text", "Which mask."), opt("amount", "number", "0 to 1. Default 1.")]),
    cmd!("mask.track", "Make the mask follow the picture", "Masks", "", true, track, "Follow what is inside the mask from frame to frame, so the mask moves with it. Lara watches the clip first.", [
        opt("clip", "clip", "Which clip."), opt("mask", "text", "Which mask."), opt("method", "choice:position", "What to follow. Default position."), opt("from", "seconds", "Where in the clip to start. Default its start."), opt("to", "seconds", "Where to stop. Default its end."), opt("clear", "bool", "Forget the tracking instead."), opt("points", "text", "Filled in by Lara.")]),
    cmd!("mask.select", "Choose a mask", "Masks", "", false, select, "Choose which mask the next action applies to.", [opt("clip", "clip", "Which clip."), opt("mask", "text", "Which mask. Leave out to choose none.")]),
    cmd!("mask.list", "List the masks", "Masks", "", false, list, "Every mask of a clip, with its points and settings.", [opt("clip", "clip", "Which clip.")]),
];

const MODES: &[&str] = &["add", "subtract", "intersect", "lighten", "darken", "difference", "none"];

fn json_arg(p: &Value, k: &str) -> Option<Value> {
    let v = p.get(k)?;
    Some(match v.as_str() {
        Some(t) => serde_json::from_str(t).unwrap_or_else(|_| v.clone()),
        None => v.clone(),
    })
}

fn pair(p: &Value, k: &str) -> Result<Option<[f64; 2]>> {
    match json_arg(p, k) {
        None => Ok(None),
        Some(v) => match v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()) {
            Some(a) if a.len() == 2 => Ok(Some([a[0], a[1]])),
            _ => bail!("\"{k}\" must be two numbers, for example [0.5, 0.5]."),
        },
    }
}

pub fn picture_clip(s: &Session, p: &Value) -> Result<Id> {
    let first = || s.selection.iter().copied().find(|c| s.project.seq.find(*c).map_or(false, |(ti, _)| s.project.seq.tracks[ti].kind == TrackKind::Video));
    let c = id(p, "clip").or_else(first).ok_or_else(|| EditError("Select a picture clip first.".into()))?;
    match s.project.seq.find(c) {
        Some((ti, _)) if s.project.seq.tracks[ti].kind == TrackKind::Video => {
            unlocked(&s.project.seq, ti)?;
            Ok(c)
        }
        Some(_) => bail!("Masks are for picture clips."),
        None => bail!("That clip is no longer on the timeline."),
    }
}

fn masks_of(s: &Session, c: Id) -> &Vec<Mask> {
    &s.project.seq.clip(c).unwrap().masks
}

pub fn mask_index(s: &Session, c: Id, p: &Value) -> Result<usize> {
    let list = masks_of(s, c);
    if list.is_empty() {
        bail!("This clip has no masks. Add one with \"Add a mask\".");
    }
    match p.get("mask") {
        Some(Value::Number(n)) => {
            let n = n.as_u64().unwrap_or(u64::MAX);
            // A number is a position first, then an id.
            if (n as usize) < list.len() && !list.iter().any(|m| m.id == n) { Ok(n as usize) } else { list.iter().position(|m| m.id == n).ok_or_else(|| EditError(format!("There is no mask {n}."))) }
        }
        Some(Value::String(t)) => t.parse::<u64>().ok().and_then(|n| if (n as usize) < list.len() { Some(n as usize) } else { list.iter().position(|m| m.id == n) })
            .or_else(|| list.iter().position(|m| m.name == *t)).ok_or_else(|| EditError(format!("There is no mask \"{t}\"."))),
        _ => match s.mask_sel {
            Some((sc, mid)) if sc == c => list.iter().position(|m| m.id == mid).ok_or_else(|| EditError("Choose a mask first.".into())),
            _ => Ok(list.len() - 1),
        },
    }
}

fn mask_mut(s: &mut Session, c: Id, i: usize) -> &mut Mask {
    &mut s.project.seq.clip_mut(c).unwrap().masks[i]
}

fn sharp(x: f64, y: f64) -> Vertex {
    Vertex { p: [x, y], handle_in: [0.0, 0.0], handle_out: [0.0, 0.0], smooth: false }
}

fn point_in(v: [f64; 2]) -> Result<[f64; 2]> {
    if !(-0.5..=1.5).contains(&v[0]) || !(-0.5..=1.5).contains(&v[1]) {
        bail!("Points are fractions of the picture: 0 to 1 (a little outside is fine).");
    }
    Ok(v)
}

/// Handles that make a smooth curve through the point, from its two neighbours.
fn smooth_handles(prev: [f64; 2], next: [f64; 2], amount: f64) -> ([f64; 2], [f64; 2]) {
    let d = [(next[0] - prev[0]) * amount / 6.0, (next[1] - prev[1]) * amount / 6.0];
    ([-d[0], -d[1]], d)
}

fn make_shape(shape: &str, c: [f64; 2], size: [f64; 2], sides: usize, free: Option<Vec<[f64; 2]>>) -> Result<Vec<Vertex>> {
    let (hw, hh) = (size[0] / 2.0, size[1] / 2.0);
    Ok(match shape {
        "rectangle" => vec![sharp(c[0] - hw, c[1] - hh), sharp(c[0] + hw, c[1] - hh), sharp(c[0] + hw, c[1] + hh), sharp(c[0] - hw, c[1] + hh)],
        "ellipse" => {
            const K: f64 = 0.552_284_75;
            // Four smooth points; each handle runs a quarter of the way round.
            let pts = [([c[0], c[1] - hh], [-hw * K, 0.0], [hw * K, 0.0]), ([c[0] + hw, c[1]], [0.0, -hh * K], [0.0, hh * K]), ([c[0], c[1] + hh], [hw * K, 0.0], [-hw * K, 0.0]), ([c[0] - hw, c[1]], [0.0, hh * K], [0.0, -hh * K])];
            pts.iter().map(|(p, i, o)| Vertex { p: *p, handle_in: *i, handle_out: *o, smooth: true }).collect()
        }
        "polygon" => (0..sides).map(|i| { let a = std::f64::consts::TAU * i as f64 / sides as f64 - std::f64::consts::FRAC_PI_2; sharp(c[0] + a.cos() * hw, c[1] + a.sin() * hh) }).collect(),
        "free" => {
            let pts = free.ok_or_else(|| EditError("A free outline needs points: [[x, y], ...].".into()))?;
            if pts.len() < 3 {
                bail!("An outline needs at least three points.");
            }
            pts.iter().map(|p| sharp(p[0], p[1])).collect()
        }
        _ => bail!("The shape must be rectangle, ellipse, polygon or free."),
    })
}

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    let c = picture_clip(s, p)?;
    let shape = text(p, "shape").unwrap_or("rectangle");
    let centre = pair(p, "position")?.unwrap_or([0.5, 0.5]);
    let size = pair(p, "size")?.unwrap_or([0.5, 0.5]);
    if size[0] <= 0.0 || size[1] <= 0.0 {
        bail!("The size must be more than 0.");
    }
    let free = match json_arg(p, "points") {
        Some(Value::Array(a)) => Some(a.iter().filter_map(|q| Some([q.get(0)?.as_f64()?, q.get(1)?.as_f64()?])).collect::<Vec<_>>()),
        _ => None,
    };
    let sides = whole(p, "sides").unwrap_or(6).clamp(3, 64) as usize;
    let vertices = make_shape(shape, centre, size, sides, free)?;
    let mode = text(p, "mode").unwrap_or("add");
    if !MODES.contains(&mode) {
        bail!("The mode must be one of: {}.", MODES.join(", "));
    }
    let effect = match whole(p, "effect") {
        None => None,
        Some(n) => {
            let clip = s.project.seq.clip(c).unwrap();
            match clip.effects.get(n.max(0) as usize) {
                Some(e) => Some(e.id),
                None => bail!("This clip has no effect {n}."),
            }
        }
    };
    let mid = s.project.new_id();
    let n = masks_of(s, c).len() + 1;
    let m = Mask {
        id: mid,
        name: text(p, "name").map(str::to_string).unwrap_or_else(|| format!("Mask {n}")),
        vertices,
        inverted: false,
        mode: mode.to_string(),
        feather: num(p, "feather").unwrap_or(0.0).clamp(0.0, 500.0),
        opacity: 100.0,
        expansion: 0.0,
        track_method: "none".into(),
        track: vec![],
        effect,
    };
    s.project.seq.clip_mut(c).unwrap().masks.push(m);
    s.mask_sel = Some((c, mid));
    Ok(json!({ "clip": c, "mask": mid, "index": n - 1 }))
}

fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    let c = picture_clip(s, p)?;
    let i = mask_index(s, c, p)?;
    let m = s.project.seq.clip_mut(c).unwrap().masks.remove(i);
    if s.mask_sel == Some((c, m.id)) {
        s.mask_sel = None;
    }
    Ok(json!({}))
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    let c = picture_clip(s, p)?;
    let i = mask_index(s, c, p)?;
    let effect = match text(p, "effect") {
        None => None,
        Some("none") | Some("") => Some(None),
        Some(t) => {
            let n: i64 = t.parse().map_err(|_| EditError("effect is a number, or \"none\".".into()))?;
            let clip = s.project.seq.clip(c).unwrap();
            match clip.effects.get(n.max(0) as usize) {
                Some(e) => Some(Some(e.id)),
                None => bail!("This clip has no effect {n}."),
            }
        }
    };
    if let Some(m) = text(p, "mode") {
        if !MODES.contains(&m) {
            bail!("The mode must be one of: {}.", MODES.join(", "));
        }
    }
    if let Some(m) = text(p, "trackMethod") {
        if !["none", "position"].contains(&m) {
            bail!("Lara can follow the position of what is inside a mask (position). Other methods are not available.");
        }
    }
    let nothing = ["name", "inverted", "mode", "feather", "opacity", "expansion", "trackMethod", "effect"].iter().all(|k| p.get(*k).is_none());
    if nothing {
        bail!("Say what to change.");
    }
    let m = mask_mut(s, c, i);
    if let Some(t) = text(p, "name") { m.name = t.to_string(); }
    if let Some(b) = flag(p, "inverted") { m.inverted = b; }
    if let Some(t) = text(p, "mode") { m.mode = t.to_string(); }
    if let Some(x) = num(p, "feather") { m.feather = x.clamp(0.0, 500.0); }
    if let Some(x) = num(p, "opacity") { m.opacity = x.clamp(0.0, 100.0); }
    if let Some(x) = num(p, "expansion") { m.expansion = x.clamp(-500.0, 500.0); }
    if let Some(t) = text(p, "trackMethod") {
        m.track_method = t.to_string();
        if t == "none" { m.track.clear(); }
    }
    if let Some(e) = effect { m.effect = e; }
    Ok(json!({}))
}

fn vertex_index(s: &Session, c: Id, i: usize, p: &Value) -> Result<usize> {
    let n = masks_of(s, c)[i].vertices.len();
    let v = need(whole(p, "vertex"), "which point")?;
    if v < 0 || v as usize >= n {
        bail!("There is no point {v}. This mask has {n} (numbered from 0).");
    }
    Ok(v as usize)
}

fn move_vertex(s: &mut Session, p: &Value) -> Result<Value> {
    let c = picture_clip(s, p)?;
    let i = mask_index(s, c, p)?;
    let v = vertex_index(s, c, i, p)?;
    let to = point_in(pair(p, "to")?.ok_or_else(|| EditError("Say where to: to as [x, y].".into()))?)?;
    let m = mask_mut(s, c, i);
    // Handles are relative to their point, so they travel with it.
    m.vertices[v].p = to;
    if flag(p, "handles") == Some(false) {
        m.vertices[v].handle_in = [0.0, 0.0];
        m.vertices[v].handle_out = [0.0, 0.0];
        m.vertices[v].smooth = false;
    }
    Ok(json!({}))
}

fn translate(s: &mut Session, p: &Value) -> Result<Value> {
    let c = picture_clip(s, p)?;
    let i = mask_index(s, c, p)?;
    let d = pair(p, "delta")?.ok_or_else(|| EditError("Say how far: delta as [across, down].".into()))?;
    let m = mask_mut(s, c, i);
    for v in &mut m.vertices {
        v.p = [v.p[0] + d[0], v.p[1] + d[1]];
    }
    Ok(json!({}))
}

/// Where the outline passes, flattened to straight pieces: for each piece, its start and end.
pub fn chords(m: &Mask) -> Vec<([f64; 2], [f64; 2])> {
    let n = m.vertices.len();
    (0..n).map(|i| (m.vertices[i].p, m.vertices[(i + 1) % n].p)).collect()
}

fn add_vertex(s: &mut Session, p: &Value) -> Result<Value> {
    let c = picture_clip(s, p)?;
    let i = mask_index(s, c, p)?;
    let at = point_in(pair(p, "at")?.ok_or_else(|| EditError("Say where: at as [x, y].".into()))?)?;
    let m = mask_mut(s, c, i);
    // The nearest piece of outline, and the closest spot on it.
    let mut best = (f64::MAX, 0usize, [0.0, 0.0]);
    for (k, (a, b)) in chords(m).into_iter().enumerate() {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len2 = (dx * dx + dy * dy).max(1e-12);
        let t = (((at[0] - a[0]) * dx + (at[1] - a[1]) * dy) / len2).clamp(0.0, 1.0);
        let q = [a[0] + dx * t, a[1] + dy * t];
        let d = (q[0] - at[0]).powi(2) + (q[1] - at[1]).powi(2);
        if d < best.0 {
            best = (d, k, q);
        }
    }
    let n = m.vertices.len();
    let (prev, next) = (m.vertices[best.1].p, m.vertices[(best.1 + 1) % n].p);
    let smooth = m.vertices[best.1].smooth && m.vertices[(best.1 + 1) % n].smooth;
    let mut v = sharp(best.2[0], best.2[1]);
    if smooth {
        let (hi, ho) = smooth_handles(prev, next, 1.0);
        v = Vertex { p: best.2, handle_in: hi, handle_out: ho, smooth: true };
    }
    m.vertices.insert(best.1 + 1, v);
    Ok(json!({ "vertex": best.1 + 1 }))
}

fn remove_vertex(s: &mut Session, p: &Value) -> Result<Value> {
    let c = picture_clip(s, p)?;
    let i = mask_index(s, c, p)?;
    let v = vertex_index(s, c, i, p)?;
    if masks_of(s, c)[i].vertices.len() <= 3 {
        bail!("An outline needs at least three points.");
    }
    mask_mut(s, c, i).vertices.remove(v);
    Ok(json!({}))
}

fn toggle_smooth(s: &mut Session, p: &Value) -> Result<Value> {
    let c = picture_clip(s, p)?;
    let i = mask_index(s, c, p)?;
    let v = vertex_index(s, c, i, p)?;
    let m = mask_mut(s, c, i);
    let n = m.vertices.len();
    if m.vertices[v].smooth {
        let x = &mut m.vertices[v];
        x.smooth = false;
        x.handle_in = [0.0, 0.0];
        x.handle_out = [0.0, 0.0];
    } else {
        let (a, b) = (m.vertices[(v + n - 1) % n].p, m.vertices[(v + 1) % n].p);
        let (hi, ho) = smooth_handles(a, b, 1.0);
        let x = &mut m.vertices[v];
        x.smooth = true;
        x.handle_in = hi;
        x.handle_out = ho;
    }
    Ok(json!({ "smooth": m.vertices[v].smooth }))
}

fn round_corners(s: &mut Session, p: &Value) -> Result<Value> {
    let c = picture_clip(s, p)?;
    let i = mask_index(s, c, p)?;
    let amount = num(p, "amount").unwrap_or(1.0).clamp(0.0, 1.0);
    let m = mask_mut(s, c, i);
    let n = m.vertices.len();
    let pts: Vec<[f64; 2]> = m.vertices.iter().map(|v| v.p).collect();
    for k in 0..n {
        let (hi, ho) = smooth_handles(pts[(k + n - 1) % n], pts[(k + 1) % n], amount);
        let v = &mut m.vertices[k];
        v.smooth = amount > 0.0;
        v.handle_in = hi;
        v.handle_out = ho;
    }
    Ok(json!({}))
}

fn track(s: &mut Session, p: &Value) -> Result<Value> {
    let c = picture_clip(s, p)?;
    let i = mask_index(s, c, p)?;
    if flag(p, "clear") == Some(true) {
        let m = mask_mut(s, c, i);
        m.track.clear();
        m.track_method = "none".into();
        return Ok(json!({}));
    }
    let method = text(p, "method").unwrap_or("position");
    if method != "position" {
        bail!("Lara can follow the position of what is inside a mask (position). Other methods are not available.");
    }
    let Some(Value::Array(list)) = json_arg(p, "points") else { bail!("Lara has to watch the clip first. Use this from the app or the command-line tool.") };
    let mut pts: Vec<(Tick, f64, f64)> = vec![];
    for q in list {
        let (Some(t), Some(dx), Some(dy)) = (q.get(0).and_then(Value::as_f64), q.get(1).and_then(Value::as_f64), q.get(2).and_then(Value::as_f64)) else { bail!("The tracking result is not understood.") };
        pts.push((secs(t), dx, dy));
    }
    if pts.len() < 2 {
        bail!("The clip is too short to follow anything.");
    }
    pts.sort_by_key(|x| x.0);
    let m = mask_mut(s, c, i);
    m.track = pts;
    m.track_method = "position".into();
    Ok(json!({ "points": m.track.len() }))
}

/// How far the mask has moved by source time `t`, as fractions of the picture.
pub fn offset_at(m: &Mask, t: Tick) -> (f64, f64) {
    let (Some(first), Some(last)) = (m.track.first(), m.track.last()) else { return (0.0, 0.0) };
    if t <= first.0 { return (first.1, first.2); }
    if t >= last.0 { return (last.1, last.2); }
    let k = m.track.iter().rposition(|x| x.0 <= t).unwrap_or(0);
    let (a, b) = (m.track[k], m.track[k + 1]);
    let x = (t - a.0) as f64 / (b.0 - a.0).max(1) as f64;
    (a.1 + (b.1 - a.1) * x, a.2 + (b.2 - a.2) * x)
}

fn select(s: &mut Session, p: &Value) -> Result<Value> {
    let c = id(p, "clip").or_else(|| s.selection.first().copied()).ok_or_else(|| EditError("Select a clip first.".into()))?;
    if s.project.seq.clip(c).is_none() {
        bail!("That clip is no longer on the timeline.");
    }
    if p.get("mask").is_none() {
        s.mask_sel = None;
        return Ok(json!({}));
    }
    let i = mask_index(s, c, p)?;
    let mid = masks_of(s, c)[i].id;
    s.mask_sel = Some((c, mid));
    s.selection = vec![c];
    Ok(json!({ "mask": mid }))
}

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    let c = id(p, "clip").or_else(|| s.selection.first().copied()).ok_or_else(|| EditError("Select a clip first.".into()))?;
    let Some(clip) = s.project.seq.clip(c) else { bail!("That clip is no longer on the timeline.") };
    Ok(json!({ "clip": c, "masks": clip.masks.iter().enumerate().map(|(i, m)| json!({
        "index": i, "id": m.id, "name": m.name, "inverted": m.inverted, "mode": m.mode, "feather": m.feather, "opacity": m.opacity, "expansion": m.expansion,
        "trackMethod": m.track_method, "tracked": m.track.len(), "effect": m.effect, "vertices": m.vertices,
    })).collect::<Vec<_>>(), "chosen": s.mask_sel.map(|x| x.1) }))
}
