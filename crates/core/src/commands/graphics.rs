//! Graphics: titles, shapes and pictures made of layers, laid out and animated on the timeline.

use super::*;
use crate::graphics::{self as g, classify, resolve, PropKind, Rect};
use crate::model::{CharStyle, Control, Graphic, GraphicTemplate, Key, Layer, Pin, Roll};
use std::collections::BTreeMap;

pub static GRAPHICS: &[Command] = &[
    cmd!("graphics.new-text", "Add a title", "Graphics", "", true, new_text, "Make a text graphic, or add a text layer to a graphic.", [
        opt("text", "text", "The words."), opt("position", "text", "Centre as [x, y] in picture pixels."), opt("box", "text", "[width, height] to wrap the words inside a box."), opt("clip", "clip", "Add to this graphic instead of making a new one."),
        opt("newClip", "bool", "Always make a new graphic."), opt("vertical", "bool", "Stack the letters top to bottom."), opt("size", "number", "Letter height in pixels. Default 100."), opt("font", "text", "Font name."), opt("fontStyle", "text", "Bold, Regular..."),
        opt("seconds", "seconds", "How long a new graphic lasts. Default 5."), opt("track", "number", "Which picture track, counting from the top (0)."), opt("time", "seconds", "Where a new graphic starts. Default the playhead.")]),
    cmd!("graphics.new-vertical-text", "Add a vertical title", "Graphics", "", true, new_vertical, "A title with the letters stacked top to bottom.", [
        opt("text", "text", "The words."), opt("position", "text", "Centre as [x, y]."), opt("clip", "clip", "Add to this graphic."), opt("size", "number", "Letter height."), opt("seconds", "seconds", "Length."), opt("time", "seconds", "Start.")]),
    cmd!("graphics.new-shape", "Add a shape", "Graphics", "", true, new_shape, "A rectangle, ellipse, polygon or path as a graphic layer.", [
        req("shape", "choice:rectangle|ellipse|polygon|path", "Which shape."), opt("position", "text", "Centre as [x, y]."), opt("size", "text", "[width, height]. Default [400, 200]."), opt("points", "text", "Corner points as [[x, y], ...] for a path."), opt("sides", "number", "Sides of a polygon. Default 6."),
        opt("clip", "clip", "Add to this graphic."), opt("seconds", "seconds", "Length."), opt("track", "number", "Picture track from the top (0)."), opt("time", "seconds", "Start.")]),
    cmd!("graphics.new-rectangle", "Add a rectangle", "Graphics", "", true, new_rectangle, "A rectangle layer.", [opt("position", "text", "Centre as [x, y]."), opt("size", "text", "[width, height]."), opt("clip", "clip", "Add to this graphic."), opt("seconds", "seconds", "Length."), opt("track", "number", "Track."), opt("time", "seconds", "Start.")]),
    cmd!("graphics.new-ellipse", "Add an ellipse", "Graphics", "", true, new_ellipse, "An ellipse layer.", [opt("position", "text", "Centre as [x, y]."), opt("size", "text", "[width, height]."), opt("clip", "clip", "Add to this graphic."), opt("seconds", "seconds", "Length."), opt("track", "number", "Track."), opt("time", "seconds", "Start.")]),
    cmd!("graphics.new-polygon", "Add a polygon", "Graphics", "", true, new_polygon, "A regular polygon layer.", [opt("position", "text", "Centre as [x, y]."), opt("size", "text", "[width, height]."), opt("sides", "number", "Number of sides."), opt("clip", "clip", "Add to this graphic."), opt("seconds", "seconds", "Length."), opt("track", "number", "Track."), opt("time", "seconds", "Start.")]),
    cmd!("graphics.new-from-file", "Add a picture from a file", "Graphics", "", true, new_from_file, "Bring in a picture or video file and put it above the clips at the playhead. Lara reads the file first.", [
        req("path", "text", "The file."), opt("time", "seconds", "Where it starts. Default the playhead."), opt("track", "number", "Picture track from the top (0)."), opt("info", "text", "Filled in by Lara.")]),
    cmd!("graphics.set-text", "Change a title's words", "Graphics", "", true, set_text, "Replace the words of a text layer.", [opt("clip", "clip", "Which graphic."), opt("layer", "text", "Layer number or name."), req("text", "text", "The words."), opt("merge", "bool", "Join with the previous text change in the undo list.")]),
    cmd!("graphics.set", "Change layer settings", "Graphics", "", true, set_props, "Change how a layer looks: font, size, colour, position, opacity, outline, shadow and so on. Use graphics.list to see the names.", [
        opt("clip", "clip", "Which graphic."), opt("layer", "text", "Layer number or name."), req("props", "text", "A set of {name: value}."), opt("time", "seconds", "Timeline time for animated settings. Default the playhead."), opt("keyframe", "bool", "Make every setting change over time, with a key at this moment."), opt("merge", "bool", "Join with the previous change in the undo list."), opt("begin", "bool", "Start a new undo step.")]),
    cmd!("graphics.set-text-type", "Point or paragraph text", "Graphics", "", true, set_text_type, "Point text has no box; paragraph text wraps inside a box.", [opt("clip", "clip", "Which graphic."), opt("layer", "text", "Layer number or name."), req("type", "choice:point|paragraph", "Which kind.")]),
    cmd!("graphics.set-char-style", "Style some of the letters", "Graphics", "", true, set_char_style, "Give part of a text layer its own look: colour, size, outline, underline, tracking, capitals.", [
        opt("clip", "clip", "Which graphic."), opt("layer", "text", "Layer number or name."), opt("start", "number", "First letter, from 0."), opt("end", "number", "After the last letter."), opt("style", "text", "{color, size, bold, italic, underline, strikethrough, tracking, baselineShift, caps, stroke, strokeColor, strokeWidth, font, fontStyle}"),
        opt("clear", "bool", "Remove the styles from this range."), opt("merge", "bool", "Join with the previous change in the undo list."), opt("begin", "bool", "Start a new undo step.")]),
    cmd!("graphics.move-layers", "Move layers", "Graphics", "", true, move_layers, "Move layers by a number of pixels.", [opt("clip", "clip", "Which graphic."), opt("layers", "text", "Layer numbers. Default the chosen ones."), req("delta", "text", "[across, down] in pixels.")]),
    cmd!("graphics.nudge", "Nudge layers", "Graphics", "", true, nudge, "Move the chosen layers a little.", [opt("clip", "clip", "Which graphic."), opt("dx", "number", "Pixels across."), opt("dy", "number", "Pixels down."), opt("times", "number", "Multiply by this. Default 1.")]),
    cmd!("graphics.select-layer", "Choose layers", "Graphics", "", false, select_layer, "Choose which layers the next action applies to.", [opt("clip", "clip", "Which graphic."), req("layers", "text", "Layer numbers or names.")]),
    cmd!("graphics.select-next-layer", "Choose the next layer", "Graphics", "", false, next_layer, "Move the choice to the layer above.", []),
    cmd!("graphics.select-previous-layer", "Choose the previous layer", "Graphics", "", false, prev_layer, "Move the choice to the layer below.", []),
    cmd!("graphics.select-next-graphic", "Choose the next graphic", "Graphics", "", false, next_graphic, "Select the next graphic on the timeline.", []),
    cmd!("graphics.select-previous-graphic", "Choose the previous graphic", "Graphics", "", false, prev_graphic, "Select the previous graphic on the timeline.", []),
    cmd!("graphics.delete-layer", "Delete a layer", "Graphics", "", true, delete_layer, "Remove a layer from a graphic.", [opt("clip", "clip", "Which graphic."), opt("layer", "text", "Layer number or name. Default the chosen one.")]),
    cmd!("graphics.arrange-layer", "Move a layer up or down the stack", "Graphics", "", true, arrange_layer, "Bring a layer to the front, send it to the back, or move it one step.", [opt("clip", "clip", "Which graphic."), opt("layer", "text", "Layer number or name."), req("to", "text", "front, back, forward, backward or a position number.")]),
    cmd!("graphics.align", "Line layers up", "Graphics", "", true, align, "Line layers up with the picture or with each other.", [
        opt("clip", "clip", "Which graphic."), opt("layers", "text", "Layer numbers. Default the chosen ones."), req("align", "choice:left|hcenter|right|top|vcenter|bottom", "Which edge or centre."), opt("to", "choice:frame|group|selection", "What to line up with. Default the picture.")]),
    cmd!("graphics.distribute", "Spread layers out evenly", "Graphics", "", true, distribute, "Space three or more layers evenly.", [
        opt("clip", "clip", "Which graphic."), opt("layers", "text", "Layer numbers. Default the chosen ones."), req("axis", "choice:horizontal|vertical", "Which way."), opt("space", "bool", "Equal gaps instead of equal centre spacing.")]),
    cmd!("graphics.list", "List the layers", "Graphics", "", false, list, "Every layer of a graphic with its settings and where it is.", [opt("clip", "clip", "Which graphic.")]),
    cmd!("graphics.reset-all-parameters", "Reset layer settings", "Graphics", "", true, reset_all, "Put the settings of layers back to how they started.", [opt("clip", "clip", "Which graphic."), opt("layers", "text", "Layer numbers. Default the chosen ones, or all.")]),
    cmd!("graphics.reset-duration", "Reset the graphic's length", "Graphics", "", true, reset_duration, "Make the graphic last the default time again, as far as the next clip allows.", [opt("clip", "clip", "Which graphic."), opt("seconds", "seconds", "Default 5.")]),
    cmd!("graphics.set-roll", "Scrolling credits or crawl", "Graphics", "", true, set_roll, "Make a graphic scroll up (roll) or along (crawl).", [
        opt("clip", "clip", "Which graphic."), opt("mode", "choice:off|roll|crawlLeft|crawlRight", "How it moves."), opt("startOffScreen", "bool", "Start outside the picture."), opt("endOffScreen", "bool", "End outside the picture."),
        opt("prerollSeconds", "seconds", "Hold still at the start."), opt("easeInSeconds", "seconds", "Speed up over this long."), opt("easeOutSeconds", "seconds", "Slow down over this long."), opt("postrollSeconds", "seconds", "Hold still at the end.")]),
    cmd!("graphics.set-responsive-time", "Keep the start and end when stretched", "Graphics", "", true, set_responsive, "When the graphic is made longer or shorter, only the middle stretches; the start and end keep their length.", [
        opt("clip", "clip", "Which graphic."), opt("introSeconds", "seconds", "Length of the start."), opt("outroSeconds", "seconds", "Length of the end.")]),
    cmd!("graphics.pin", "Pin a layer", "Graphics", "", true, pin, "Make a layer follow the picture's edges or another layer's edges.", [
        opt("clip", "clip", "Which graphic."), opt("layer", "text", "Layer number or name."), req("to", "text", "frame, none, or another layer's name or number."), opt("edges", "text", "A list of left, top, right, bottom, or all.")]),
    cmd!("graphics.font-size", "Change letter size", "Graphics", "", true, font_size, "Make the chosen text bigger or smaller.", [opt("clip", "clip", "Which graphic."), req("delta", "number", "Pixels to add (negative for smaller).")]),
    cmd!("graphics.leading", "Change line spacing", "Graphics", "", true, leading, "Open up or close the space between lines.", [opt("clip", "clip", "Which graphic."), req("delta", "number", "Pixels to add.")]),
    cmd!("graphics.align-text", "Align the words", "Graphics", "", true, align_text, "Left, centre or right inside the text layer.", [opt("clip", "clip", "Which graphic."), req("align", "choice:left|center|right", "Which way.")]),
    cmd!("graphics.fonts.used", "Fonts in use", "Graphics", "", false, fonts_used, "Every font the graphics and titles use.", []),
    cmd!("graphics.caption-to-title", "Turn captions into a graphic", "Graphics", "", true, upgrade_caption, "Replace captions with an editable graphic that looks the same.", [opt("captions", "text", "Which captions (a list). Default the chosen ones.")]),
    cmd!("graphics.make-reusable", "Turn a title clip into a graphic", "Graphics", "", true, upgrade_clip, "Change a simple text clip into a graphic with a text layer, so it can be styled further.", [opt("clip", "clip", "Which text clip.")]),
    cmd!("graphics.pack.list", "List graphic templates", "Graphics", "", false, tpl_list, "Ready-made graphics and the ones you saved.", [opt("query", "text", "Search names, categories and tags."), opt("category", "text", "Only this category."), opt("source", "choice:builtin|user", "Only built-in or your own.")]),
    cmd!("graphics.pack.apply", "Use a graphic template", "Graphics", "", true, tpl_apply, "Put a template on the timeline, optionally filling in its controls.", [
        req("template", "text", "Template id or name."), opt("values", "text", "{control: value}."), opt("time", "seconds", "Start. Default the playhead."), opt("track", "number", "Picture track from the top (0).")]),
    cmd!("graphics.pack.export", "Save a graphic as a template", "Graphics", "", true, tpl_export, "Keep a graphic as a template. Give a path to also write it to a file.", [
        opt("clip", "clip", "Which graphic."), req("name", "text", "Template name."), opt("category", "text", "Default My Templates."), opt("description", "text", "What it is."), opt("controls", "text", "A list of {layer, param, name, kind, min, max}. Default each text layer's words."),
        opt("path", "text", "Write a file here too."), opt("embedFonts", "bool", "Not available."), opt("fontLicense", "text", "Licence note kept with the template.")]),
    cmd!("graphics.pack.install", "Bring in a graphic template", "Graphics", "", true, tpl_install, "Read a template file. Files made by other programs are refused.", [req("path", "text", "The file."), opt("text", "text", "Filled in by Lara.")]),
    cmd!("graphics.pack.remove", "Delete a graphic template", "Graphics", "", true, tpl_remove, "Remove a template you saved.", [req("template", "text", "Template id or name.")]),
    cmd!("graphics.pack.set", "Change a template control", "Graphics", "", true, tpl_set, "Set one control, or several, of a graphic made from a template.", [opt("clip", "clip", "Which graphic."), opt("control", "text", "Control id or name."), opt("value", "text", "The value."), opt("values", "text", "{control: value}.")]),
    cmd!("graphics.pack.controls", "Show template controls", "Graphics", "", false, tpl_controls, "The controls of a graphic made from a template, with their current values.", [opt("clip", "clip", "Which graphic.")]),
    cmd!("graphics.pack.thumbnail", "Picture of a template", "Graphics", "", false, tpl_thumbnail, "Save a small picture of a template. Lara draws it first.", [req("template", "text", "Template id or name."), opt("width", "number", "Width in pixels."), req("path", "text", "Where to save the png."), opt("done", "bool", "Filled in by Lara.")]),
];

// ---- reading arguments ---------------------------------------------------------------------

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
            _ => bail!("\"{k}\" must be two numbers, for example [960, 540]."),
        },
    }
}

fn frame(s: &Session) -> (f64, f64) {
    (s.project.seq.width as f64, s.project.seq.height as f64)
}

fn is_graphic(s: &Session, c: Id) -> bool {
    s.project.seq.clip(c).map_or(false, |c| c.graphic.is_some())
}

fn gclip(s: &Session, p: &Value) -> Result<Id> {
    if let Some(c) = id(p, "clip") {
        if !is_graphic(s, c) {
            bail!("That clip is not a graphic.");
        }
        let (ti, _) = s.project.seq.find(c).unwrap();
        unlocked(&s.project.seq, ti)?;
        return Ok(c);
    }
    let found = s.selection.iter().copied().find(|c| is_graphic(s, *c)).or_else(|| s.project.seq.clips().find(|c| c.graphic.is_some() && c.start <= s.playhead && s.playhead < c.end()).map(|c| c.id));
    match found {
        Some(c) => {
            let (ti, _) = s.project.seq.find(c).unwrap();
            unlocked(&s.project.seq, ti)?;
            Ok(c)
        }
        None => bail!("Select a graphic first, or make one with \"Add a title\"."),
    }
}

fn gfx(s: &Session, c: Id) -> &Graphic {
    s.project.seq.clip(c).unwrap().graphic.as_ref().unwrap()
}

fn gfx_mut(s: &mut Session, c: Id) -> &mut Graphic {
    s.project.seq.clip_mut(c).unwrap().graphic.as_mut().unwrap()
}

fn one_layer(g: &Graphic, sel: &[usize], v: Option<&Value>) -> Result<usize> {
    if g.layers.is_empty() {
        bail!("This graphic has no layers.");
    }
    match v {
        Some(Value::Number(n)) => {
            let i = n.as_u64().unwrap_or(u64::MAX) as usize;
            if i < g.layers.len() { Ok(i) } else { bail!("There is no layer {i}. This graphic has {}.", g.layers.len()) }
        }
        Some(Value::String(t)) => match t.parse::<usize>().ok().filter(|i| *i < g.layers.len()).or_else(|| g.layers.iter().position(|l| l.name == *t)) {
            Some(i) => Ok(i),
            None => bail!("There is no layer \"{t}\"."),
        },
        _ => Ok(sel.iter().copied().find(|i| *i < g.layers.len()).unwrap_or(g.layers.len() - 1)),
    }
}

fn layer_of(s: &Session, c: Id, p: &Value) -> Result<usize> {
    one_layer(gfx(s, c), &s.gfx_sel, p.get("layer"))
}

fn many(s: &Session, c: Id, p: &Value, all_if_none: bool) -> Result<Vec<usize>> {
    let g = gfx(s, c);
    let named = json_arg(p, "layers");
    let list: Vec<usize> = match named {
        Some(Value::Array(a)) => {
            let mut out = vec![];
            for v in a {
                out.push(one_layer(g, &[], Some(&v))?);
            }
            out
        }
        Some(v) if v.is_number() || v.is_string() => vec![one_layer(g, &[], Some(&v))?],
        _ => {
            let chosen: Vec<usize> = s.gfx_sel.iter().copied().filter(|i| *i < g.layers.len()).collect();
            if chosen.is_empty() && all_if_none { (0..g.layers.len()).collect() } else { chosen }
        }
    };
    if list.is_empty() {
        bail!("Choose a layer first.");
    }
    Ok(list)
}

fn layer_label(g: &Graphic, base: &str) -> String {
    let n = g.layers.iter().filter(|l| l.name.starts_with(base)).count();
    if n == 0 { base.to_string() } else { format!("{base} {}", n + 1) }
}

// ---- making graphics -----------------------------------------------------------------------

/// A new, empty graphic clip at `at` lasting `dur`, on the track counted from the top, or the first free one.
fn make_clip(s: &mut Session, at: Tick, dur: Tick, track: Option<usize>) -> Result<Id> {
    let fps = s.project.seq.fps;
    let (at, dur) = (fps.snap(at.max(0)), fps.snap(dur).max(fps.frame()));
    let seq = &s.project.seq;
    let video: Vec<usize> = kind_tracks(seq, TrackKind::Video);
    let ti = match track {
        Some(n) => *video.get(n).ok_or_else(|| EditError(format!("There is no picture track {n}.")))?,
        None => match video.iter().copied().find(|i| !seq.tracks[*i].locked && seq.tracks[*i].is_free(at, at + dur)) {
            Some(i) => i,
            None => {
                let tid = s.project.new_id();
                s.project.seq.tracks.insert(0, new_track(tid, TrackKind::Video, "Graphics"));
                0
            }
        },
    };
    unlocked(&s.project.seq, ti)?;
    let cid = s.project.new_id();
    let mut c = blank_clip(cid, "Graphic", at, dur);
    c.graphic = Some(Graphic::default());
    let Project { seq, next_id, .. } = &mut s.project;
    seq.tracks[ti].clear(at, at + dur, next_id);
    seq.tracks[ti].insert(c);
    Ok(cid)
}

/// The graphic a new layer goes into: the named one, or a new clip.
fn target(s: &mut Session, p: &Value, name: &str) -> Result<Id> {
    if let (Some(c), false) = (id(p, "clip"), flag(p, "newClip") == Some(true)) {
        return gclip(s, &json!({ "clip": c }));
    }
    let at = time(s, p, "time").unwrap_or(s.playhead);
    let dur = secs(num(p, "seconds").unwrap_or(5.0).max(0.1));
    let c = make_clip(s, at, dur, whole(p, "track").map(|t| t.max(0) as usize))?;
    s.project.seq.clip_mut(c).unwrap().name = name.to_string();
    Ok(c)
}

fn push_layer(s: &mut Session, c: Id, mut l: Layer) -> usize {
    let (fw, fh) = frame(s);
    if l.nums.get("x").is_none() {
        l.nums.insert("x".into(), fw / 2.0);
        l.nums.insert("y".into(), fh / 2.0);
    }
    let gr = gfx_mut(s, c);
    gr.layers.push(l);
    let i = gr.layers.len() - 1;
    s.gfx_sel = vec![i];
    s.selection = vec![c];
    i
}

fn text_layer(s: &mut Session, c: Id, p: &Value, vertical: bool) -> Result<Value> {
    let (fw, fh) = frame(s);
    let lid = s.project.new_id();
    let name = layer_label(gfx(s, c), "Text");
    let [x, y] = pair(p, "position")?.unwrap_or([fw / 2.0, fh / 2.0]);
    let mut l = Layer::new(lid, &name, "text", x, y);
    let words = text(p, "text").unwrap_or("New Text").to_string();
    l.texts.insert("content".into(), words);
    l.nums.insert("size".into(), num(p, "size").unwrap_or(100.0).clamp(4.0, 2000.0));
    if let Some(f) = text(p, "font") { l.texts.insert("font".into(), f.to_string()); }
    if let Some(f) = text(p, "fontStyle") { l.texts.insert("font_style".into(), f.to_string()); }
    if vertical || flag(p, "vertical") == Some(true) { l.flags.insert("vertical".into(), true); }
    if let Some([w, h]) = pair(p, "box")? {
        l.nums.insert("width".into(), w.max(1.0));
        l.nums.insert("height".into(), h.max(0.0));
    }
    let i = push_layer(s, c, l);
    Ok(json!({ "clip": c, "layer": i }))
}

fn new_text(s: &mut Session, p: &Value) -> Result<Value> {
    let c = target(s, p, "Title")?;
    text_layer(s, c, p, false)
}

fn new_vertical(s: &mut Session, p: &Value) -> Result<Value> {
    let c = target(s, p, "Vertical title")?;
    text_layer(s, c, p, true)
}

fn shape_layer(s: &mut Session, c: Id, p: &Value, kind: &str) -> Result<Value> {
    let (fw, fh) = frame(s);
    let lid = s.project.new_id();
    let name = layer_label(gfx(s, c), match kind { "rectangle" => "Rectangle", "ellipse" => "Ellipse", "polygon" => "Polygon", _ => "Path" });
    let [mut x, mut y] = pair(p, "position")?.unwrap_or([fw / 2.0, fh / 2.0]);
    let [mut w, mut h] = pair(p, "size")?.unwrap_or(if kind == "polygon" { [300.0, 300.0] } else { [400.0, 200.0] });
    let mut points: Vec<[f64; 2]> = vec![];
    if kind == "polygon" {
        let n = whole(p, "sides").unwrap_or(6).clamp(3, 64) as usize;
        points = (0..n).map(|i| { let a = std::f64::consts::TAU * i as f64 / n as f64 - std::f64::consts::FRAC_PI_2; [a.cos() * 0.5, a.sin() * 0.5] }).collect();
    }
    if kind == "path" {
        let Some(Value::Array(list)) = json_arg(p, "points") else { bail!("A path needs points: [[x, y], ...].") };
        let pts: Vec<[f64; 2]> = list.iter().filter_map(|q| Some([q.get(0)?.as_f64()?, q.get(1)?.as_f64()?])).collect();
        if pts.len() < 3 {
            bail!("A path needs at least three points.");
        }
        let (x0, x1) = (pts.iter().map(|q| q[0]).fold(f64::MAX, f64::min), pts.iter().map(|q| q[0]).fold(f64::MIN, f64::max));
        let (y0, y1) = (pts.iter().map(|q| q[1]).fold(f64::MAX, f64::min), pts.iter().map(|q| q[1]).fold(f64::MIN, f64::max));
        (x, y, w, h) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, (x1 - x0).max(1.0), (y1 - y0).max(1.0));
        points = pts.iter().map(|q| [(q[0] - x) / w, (q[1] - y) / h]).collect();
    }
    let mut l = Layer::new(lid, &name, kind, x, y);
    l.nums.insert("width".into(), w.max(1.0));
    l.nums.insert("height".into(), h.max(1.0));
    l.points = points;
    let i = push_layer(s, c, l);
    Ok(json!({ "clip": c, "layer": i }))
}

fn new_shape(s: &mut Session, p: &Value) -> Result<Value> {
    let kind = need(text(p, "shape"), "which shape")?.to_string();
    if !["rectangle", "ellipse", "polygon", "path"].contains(&kind.as_str()) {
        bail!("The shape must be rectangle, ellipse, polygon or path.");
    }
    let c = target(s, p, "Shape")?;
    shape_layer(s, c, p, &kind)
}

fn quick_shape(s: &mut Session, p: &Value, kind: &str) -> Result<Value> {
    let c = target(s, p, "Shape")?;
    shape_layer(s, c, p, kind)
}
fn new_rectangle(s: &mut Session, p: &Value) -> Result<Value> { quick_shape(s, p, "rectangle") }
fn new_ellipse(s: &mut Session, p: &Value) -> Result<Value> { quick_shape(s, p, "ellipse") }
fn new_polygon(s: &mut Session, p: &Value) -> Result<Value> { quick_shape(s, p, "polygon") }

fn new_from_file(s: &mut Session, p: &Value) -> Result<Value> {
    let path = need(text(p, "path"), "the file")?;
    let Some(info) = json_arg(p, "info") else { bail!("Lara has to read that file first. Use this from the app or the command-line tool.") };
    let mut params = info.clone();
    params["path"] = json!(path);
    let m = super::media_add(s, &params)?;
    let mid = m["media"].as_u64().unwrap();
    let at = time(s, p, "time").unwrap_or(s.playhead).max(0);
    let seq = &s.project.seq;
    let video = kind_tracks(seq, TrackKind::Video);
    let track = video.get(whole(p, "track").unwrap_or(0).max(0) as usize).map(|i| seq.tracks[*i].id);
    let mut cp = json!({ "media": mid, "at": to_secs(at), "mode": "overwrite" });
    if let Some(t) = track { cp["track"] = json!(t); }
    super::clip_add(s, &cp)
}

// ---- layer settings ------------------------------------------------------------------------

fn set_text(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let i = layer_of(s, c, p)?;
    let t = need(text(p, "text"), "the words")?.to_string();
    let l = &mut gfx_mut(s, c).layers[i];
    if l.kind != "text" {
        bail!("Layer \"{}\" is not a text layer.", l.name);
    }
    l.texts.insert("content".into(), t);
    Ok(json!({}))
}

fn author_now(s: &Session, c: Id, p: &Value) -> Tick {
    let clip = s.project.seq.clip(c).unwrap();
    let at = time(s, p, "time").unwrap_or(s.playhead).clamp(clip.start, clip.end());
    g::author_time(clip.graphic.as_ref().unwrap(), at - clip.start, clip.dur)
}

fn put_num(l: &mut Layer, key: &str, v: f64, at: Tick, force_key: bool) {
    let animated = l.keys.get(key).map_or(false, |k| !k.is_empty());
    if animated || force_key {
        let keys = l.keys.entry(key.to_string()).or_default();
        if force_key && keys.is_empty() {
            // Keep the value it had until now, so the change starts from there.
            let before = l.nums.get(key).copied().unwrap_or_else(|| g::num_info(key).map_or(0.0, |n| n.3));
            if at > 0 { keys.push(Key { t: 0, v: before, ease: "linear".into() }); }
        }
        match keys.iter_mut().find(|k| k.t == at) {
            Some(k) => k.v = v,
            None => { keys.push(Key { t: at, v, ease: "linear".into() }); keys.sort_by_key(|k| k.t); }
        }
    } else {
        l.nums.insert(key.to_string(), v);
    }
}

fn set_props(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let i = layer_of(s, c, p)?;
    let Some(Value::Object(props)) = json_arg(p, "props") else { bail!("Say what to change, for example {{\"size\": 120}}.") };
    if props.is_empty() {
        bail!("Say what to change.");
    }
    let at = author_now(s, c, p);
    let force = flag(p, "keyframe") == Some(true);
    let mut keys_made = serde_json::Map::new();
    let l = &mut gfx_mut(s, c).layers[i];
    for (k, v) in &props {
        // A few friendly spellings.
        let key = match k.as_str() { "fill" | "color" | "colour" | "fill_colour" => "fill_color", "stroke_colour" => "stroke_color", "font-style" | "fontStyle" => "font_style", "text" => "content", other => other };
        if key == "position" {
            let Some(a) = v.as_array().filter(|a| a.len() == 2) else { bail!("position must be [x, y].") };
            for (n, name) in ["x", "y"].iter().enumerate() {
                put_num(l, name, a[n].as_f64().ok_or_else(|| EditError("position must be two numbers.".into()))?, at, force);
            }
            continue;
        }
        match classify(key) {
            Some(PropKind::Num) => {
                let Some(x) = v.as_f64() else { bail!("\"{key}\" must be a number.") };
                let (_, lo, hi, _) = *g::num_info(key).unwrap();
                put_num(l, key, x.clamp(lo, hi), at, force);
                if force || l.keys.get(key).map_or(false, |k| !k.is_empty()) {
                    keys_made.insert(key.to_string(), json!(l.keys.get(key).map_or(0, Vec::len)));
                }
            }
            Some(PropKind::Color) => {
                let Some(t) = v.as_str().filter(|t| g::valid_color(t)) else { bail!("\"{key}\" must be a colour such as #FFCC00.") };
                l.colors.insert(key.to_string(), t.to_string());
            }
            Some(PropKind::Flag) => {
                let Some(b) = v.as_bool() else { bail!("\"{key}\" must be true or false.") };
                l.flags.insert(key.to_string(), b);
            }
            Some(PropKind::Text) => {
                let Some(t) = v.as_str() else { bail!("\"{key}\" must be text.") };
                if key == "align" && !["left", "center", "right"].contains(&t) {
                    bail!("align must be left, center or right.");
                }
                l.texts.insert(key.to_string(), t.to_string());
            }
            None => bail!("\"{k}\" is not a layer setting. Use graphics.list to see them."),
        }
    }
    Ok(json!({ "keyframes": keys_made }))
}

fn set_text_type(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let i = layer_of(s, c, p)?;
    let kind = need(text(p, "type"), "point or paragraph")?;
    let (fw, _) = frame(s);
    let natural = g::size_of(&gfx(s, c).layers[i], 0).0;
    let l = &mut gfx_mut(s, c).layers[i];
    if l.kind != "text" {
        bail!("Layer \"{}\" is not a text layer.", l.name);
    }
    match kind {
        "point" => { l.nums.insert("width".into(), 0.0); l.nums.insert("height".into(), 0.0); }
        "paragraph" => { l.nums.insert("width".into(), natural.clamp(100.0, fw * 0.8).round()); l.nums.insert("height".into(), 0.0); }
        _ => bail!("The type must be point or paragraph."),
    }
    Ok(json!({}))
}

fn set_char_style(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let i = layer_of(s, c, p)?;
    let len = gfx(s, c).layers[i].text("content").chars().count();
    let (a, b) = (whole(p, "start").unwrap_or(0).max(0) as usize, whole(p, "end").map_or(len, |x| x.max(0) as usize).min(len));
    if a >= b {
        bail!("Choose some letters: start has to be before end, and inside the text ({len} letters).");
    }
    let l = &mut gfx_mut(s, c).layers[i];
    if l.kind != "text" {
        bail!("Layer \"{}\" is not a text layer.", l.name);
    }
    // Cut the new range out of the styles already there.
    let mut kept: Vec<CharStyle> = vec![];
    for st in l.styles.drain(..) {
        if st.end <= a || st.start >= b {
            kept.push(st);
            continue;
        }
        if st.start < a { kept.push(CharStyle { start: st.start, end: a, values: st.values.clone() }); }
        if st.end > b { kept.push(CharStyle { start: b, end: st.end, values: st.values.clone() }); }
        if flag(p, "clear") != Some(true) {
            // What was there below keeps showing through where the new style says nothing.
            let mut v = st.values.clone();
            if let Some(Value::Object(n)) = json_arg(p, "style") { for (k, x) in n { v.insert(k, x); } }
            kept.push(CharStyle { start: st.start.max(a), end: st.end.min(b), values: v });
        }
    }
    if flag(p, "clear") != Some(true) {
        let Some(Value::Object(style)) = json_arg(p, "style") else { bail!("Say what to change, for example {{\"color\": \"#FF0000\"}}.") };
        const KEYS: &[&str] = &["font", "fontStyle", "size", "color", "stroke", "strokeColor", "strokeWidth", "bold", "italic", "underline", "strikethrough", "tracking", "baselineShift", "caps"];
        for (k, v) in &style {
            if !KEYS.contains(&k.as_str()) {
                bail!("\"{k}\" is not a letter style. Use one of: {}.", KEYS.join(", "));
            }
            if k.to_lowercase().contains("color") && !v.as_str().map_or(false, g::valid_color) {
                bail!("\"{k}\" must be a colour such as #FF0000.");
            }
            if k == "caps" && !["normal", "all caps", "small caps"].contains(&v.as_str().unwrap_or("")) {
                bail!("caps must be normal, all caps or small caps.");
            }
        }
        // Only the ranges not already covered get a fresh entry; the covered parts were rewritten above.
        let covered: Vec<(usize, usize)> = kept.iter().filter(|st| st.start >= a && st.end <= b).map(|st| (st.start, st.end)).collect();
        let mut at = a;
        let mut gaps = vec![];
        let mut cov = covered.clone();
        cov.sort_unstable();
        for (x, y) in cov {
            if x > at { gaps.push((at, x)); }
            at = at.max(y);
        }
        if at < b { gaps.push((at, b)); }
        for (x, y) in gaps {
            kept.push(CharStyle { start: x, end: y, values: style.iter().map(|(k, v)| (k.clone(), v.clone())).collect() });
        }
        for st in kept.iter_mut().filter(|st| st.start >= a && st.end <= b) {
            for (k, v) in &style { st.values.insert(k.clone(), v.clone()); }
        }
    }
    kept.sort_by_key(|st| st.start);
    l.styles = kept;
    Ok(json!({ "styles": l.styles.len() }))
}

fn shift(l: &mut Layer, dx: f64, dy: f64) {
    for (k, d) in [("x", dx), ("y", dy)] {
        if d == 0.0 { continue; }
        l.nums.insert(k.into(), l.num(k) + d);
        if let Some(keys) = l.keys.get_mut(k) {
            keys.iter_mut().for_each(|key| key.v += d);
        }
    }
}

fn move_layers(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let ids = many(s, c, p, false)?;
    let Some([dx, dy]) = pair(p, "delta")? else { bail!("Say how far: delta as [across, down].") };
    for i in ids {
        shift(&mut gfx_mut(s, c).layers[i], dx, dy);
    }
    Ok(json!({}))
}

fn nudge(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let ids = many(s, c, p, false)?;
    let k = num(p, "times").unwrap_or(1.0);
    let (dx, dy) = (num(p, "dx").unwrap_or(0.0) * k, num(p, "dy").unwrap_or(0.0) * k);
    if dx == 0.0 && dy == 0.0 {
        bail!("Say which way: dx and/or dy.");
    }
    for i in ids {
        shift(&mut gfx_mut(s, c).layers[i], dx, dy);
    }
    Ok(json!({}))
}

// ---- choosing ------------------------------------------------------------------------------

fn select_layer(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let list = match json_arg(p, "layers") { Some(Value::Array(a)) => a, Some(v) => vec![v], None => bail!("Say which layers.") };
    let mut out = vec![];
    for v in list {
        out.push(one_layer(gfx(s, c), &[], Some(&v))?);
    }
    s.gfx_sel = out.clone();
    s.selection = vec![c];
    Ok(json!({ "layers": out }))
}

fn step_layer(s: &mut Session, up: bool) -> Result<Value> {
    let c = gclip(s, &json!({}))?;
    let n = gfx(s, c).layers.len();
    if n == 0 {
        bail!("This graphic has no layers.");
    }
    let cur = s.gfx_sel.first().copied();
    let next = match (cur, up) {
        (None, _) => if up { 0 } else { n - 1 },
        (Some(i), true) => (i + 1).min(n - 1),
        (Some(i), false) => i.saturating_sub(1),
    };
    s.gfx_sel = vec![next];
    Ok(json!({ "layer": next }))
}

fn next_layer(s: &mut Session, _: &Value) -> Result<Value> { step_layer(s, true) }
fn prev_layer(s: &mut Session, _: &Value) -> Result<Value> { step_layer(s, false) }

fn step_graphic(s: &mut Session, forward: bool) -> Result<Value> {
    let mut all: Vec<(Tick, Id)> = s.project.seq.clips().filter(|c| c.graphic.is_some()).map(|c| (c.start, c.id)).collect();
    all.sort_unstable();
    let from = s.selection.iter().filter_map(|c| s.project.seq.clip(*c)).filter(|c| c.graphic.is_some()).map(|c| c.start).next().unwrap_or(s.playhead);
    let pick = if forward { all.iter().find(|(t, _)| *t > from) } else { all.iter().rev().find(|(t, _)| *t < from) };
    let Some((t, c)) = pick.copied() else { bail!("There is no {} graphic.", if forward { "next" } else { "previous" }) };
    s.selection = vec![c];
    s.playhead = t;
    s.gfx_sel = vec![];
    Ok(json!({ "clip": c }))
}

fn next_graphic(s: &mut Session, _: &Value) -> Result<Value> { step_graphic(s, true) }
fn prev_graphic(s: &mut Session, _: &Value) -> Result<Value> { step_graphic(s, false) }

fn delete_layer(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let i = layer_of(s, c, p)?;
    let gr = gfx_mut(s, c);
    let gone = gr.layers.remove(i).name;
    // Pins to a layer that is gone are let go.
    for l in &mut gr.layers {
        if l.pin.as_ref().map_or(false, |x| x.to == gone) { l.pin = None; }
    }
    s.gfx_sel.clear();
    Ok(json!({}))
}

fn arrange_layer(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let i = layer_of(s, c, p)?;
    let n = gfx(s, c).layers.len();
    let to = match p.get("to") {
        Some(Value::String(t)) => match t.as_str() {
            "front" => n - 1,
            "back" => 0,
            "forward" => (i + 1).min(n - 1),
            "backward" => i.saturating_sub(1),
            other => other.parse::<usize>().map_err(|_| EditError("Say front, back, forward, backward or a position number.".into()))?.min(n - 1),
        },
        Some(Value::Number(x)) => (x.as_u64().unwrap_or(0) as usize).min(n - 1),
        _ => bail!("Say where to move it: front, back, forward, backward or a position."),
    };
    let gr = gfx_mut(s, c);
    let l = gr.layers.remove(i);
    gr.layers.insert(to, l);
    s.gfx_sel = vec![to];
    Ok(json!({ "layer": to }))
}

// ---- layout --------------------------------------------------------------------------------

fn rects(s: &Session, c: Id) -> Vec<Rect> {
    let (fw, fh) = frame(s);
    resolve(gfx(s, c), fw, fh, 0)
}

fn align(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let ids = many(s, c, p, false)?;
    let how = need(text(p, "align"), "which edge or centre")?.to_string();
    if !["left", "hcenter", "right", "top", "vcenter", "bottom"].contains(&how.as_str()) {
        bail!("align must be left, hcenter, right, top, vcenter or bottom.");
    }
    let (fw, fh) = frame(s);
    let all = rects(s, c);
    let to = text(p, "to").unwrap_or("frame");
    let boxed = if ids.len() == 1 || to == "frame" {
        Rect { cx: fw / 2.0, cy: fh / 2.0, w: fw, h: fh }
    } else {
        let (l, r) = (ids.iter().map(|i| all[*i].left()).fold(f64::MAX, f64::min), ids.iter().map(|i| all[*i].right()).fold(f64::MIN, f64::max));
        let (t, b) = (ids.iter().map(|i| all[*i].top()).fold(f64::MAX, f64::min), ids.iter().map(|i| all[*i].bottom()).fold(f64::MIN, f64::max));
        Rect { cx: (l + r) / 2.0, cy: (t + b) / 2.0, w: r - l, h: b - t }
    };
    for i in ids {
        let r = all[i];
        let (dx, dy) = match how.as_str() {
            "left" => (boxed.left() - r.left(), 0.0),
            "right" => (boxed.right() - r.right(), 0.0),
            "hcenter" => (boxed.cx - r.cx, 0.0),
            "top" => (0.0, boxed.top() - r.top()),
            "bottom" => (0.0, boxed.bottom() - r.bottom()),
            _ => (0.0, boxed.cy - r.cy),
        };
        shift(&mut gfx_mut(s, c).layers[i], dx, dy);
    }
    Ok(json!({}))
}

fn distribute(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let ids = many(s, c, p, false)?;
    if ids.len() < 3 {
        bail!("Choose three or more layers to spread out.");
    }
    let horizontal = match text(p, "axis") { Some("horizontal") => true, Some("vertical") => false, _ => bail!("Say which way: horizontal or vertical.") };
    let all = rects(s, c);
    let pos = |r: &Rect| if horizontal { r.cx } else { r.cy };
    let mut order = ids.clone();
    order.sort_by(|a, b| pos(&all[*a]).partial_cmp(&pos(&all[*b])).unwrap());
    let n = order.len();
    let moves: Vec<(usize, f64)> = if flag(p, "space") == Some(true) {
        let (lo, hi): (f64, f64) = if horizontal { (all[order[0]].right(), all[order[n - 1]].left()) } else { (all[order[0]].bottom(), all[order[n - 1]].top()) };
        let total: f64 = order[1..n - 1].iter().map(|i| if horizontal { all[*i].w } else { all[*i].h }).sum();
        let gap = (hi - lo - total) / (n - 1) as f64;
        let mut at = lo + gap;
        order[1..n - 1].iter().map(|i| {
            let size = if horizontal { all[*i].w } else { all[*i].h };
            let centre = at + size / 2.0;
            at += size + gap;
            (*i, centre - pos(&all[*i]))
        }).collect()
    } else {
        let (a, b) = (pos(&all[order[0]]), pos(&all[order[n - 1]]));
        order[1..n - 1].iter().enumerate().map(|(k, i)| (*i, a + (b - a) * (k + 1) as f64 / (n - 1) as f64 - pos(&all[*i]))).collect()
    };
    for (i, d) in moves {
        let (dx, dy) = if horizontal { (d, 0.0) } else { (0.0, d) };
        shift(&mut gfx_mut(s, c).layers[i], dx, dy);
    }
    Ok(json!({}))
}

fn layer_json(i: usize, l: &Layer, r: &Rect) -> Value {
    json!({
        "index": i, "id": l.id, "name": l.name, "kind": l.kind, "nums": l.nums, "colors": l.colors, "flags": l.flags, "texts": l.texts,
        "styles": l.styles.len(), "points": l.points, "pin": l.pin, "animated": l.keys.keys().collect::<Vec<_>>(),
        "rect": { "left": r.left(), "top": r.top(), "right": r.right(), "bottom": r.bottom(), "width": r.w, "height": r.h },
    })
}

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let r = rects(s, c);
    let gr = gfx(s, c);
    Ok(json!({
        "clip": c, "layers": gr.layers.iter().enumerate().map(|(i, l)| layer_json(i, l, &r[i])).collect::<Vec<_>>(), "chosen": s.gfx_sel,
        "roll": gr.roll.mode, "intro": to_secs(gr.intro), "outro": to_secs(gr.outro), "template": gr.template,
        "settings": g::NUMS.iter().map(|n| json!({"key": n.0, "min": n.1, "max": n.2, "default": n.3})).collect::<Vec<_>>(),
    }))
}

fn reset_all(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let ids = many(s, c, p, true)?;
    let (fw, fh) = frame(s);
    for i in ids {
        let l = &mut gfx_mut(s, c).layers[i];
        let (content, font, style, kind) = (l.texts.get("content").cloned(), l.texts.get("font").cloned(), l.texts.get("font_style").cloned(), l.kind.clone());
        let (w, h) = (l.num("width"), l.num("height"));
        let fresh = Layer::new(l.id, &l.name, &kind, fw / 2.0, fh / 2.0);
        let points = l.points.clone();
        *l = fresh;
        l.points = points;
        if kind == "text" {
            if let Some(t) = content { l.texts.insert("content".into(), t); }
            if let Some(t) = font { l.texts.insert("font".into(), t); }
            if let Some(t) = style { l.texts.insert("font_style".into(), t); }
        } else {
            l.nums.insert("width".into(), w);
            l.nums.insert("height".into(), h);
        }
    }
    Ok(json!({}))
}

fn reset_duration(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let want = s.project.seq.fps.snap(secs(num(p, "seconds").unwrap_or(5.0).max(0.1)));
    let (ti, ci) = s.project.seq.find(c).unwrap();
    let tr = &s.project.seq.tracks[ti];
    let limit = tr.clips.get(ci + 1).map_or(Tick::MAX / 4, |n| n.start - tr.clips[ci].start);
    let dur = want.min(limit).max(s.project.seq.fps.frame());
    s.project.seq.clip_mut(c).unwrap().dur = dur;
    Ok(json!({ "duration": to_secs(dur) }))
}

fn set_roll(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let fps = s.project.seq.fps;
    let sec = |k: &str| num(p, k).map(|x| fps.snap(secs(x.max(0.0))));
    let r: &mut Roll = &mut gfx_mut(s, c).roll;
    if let Some(m) = text(p, "mode") {
        if !["off", "roll", "crawlLeft", "crawlRight"].contains(&m) {
            bail!("The mode must be off, roll, crawlLeft or crawlRight.");
        }
        r.mode = m.to_string();
    }
    if let Some(v) = flag(p, "startOffScreen") { r.start_off = v; }
    if let Some(v) = flag(p, "endOffScreen") { r.end_off = v; }
    if let Some(v) = sec("prerollSeconds") { r.preroll = v; }
    if let Some(v) = sec("easeInSeconds") { r.ease_in = v; }
    if let Some(v) = sec("easeOutSeconds") { r.ease_out = v; }
    if let Some(v) = sec("postrollSeconds") { r.postroll = v; }
    Ok(json!({ "mode": r.mode }))
}

fn set_responsive(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let fps = s.project.seq.fps;
    let dur = s.project.seq.clip(c).unwrap().dur;
    let (intro, outro) = (num(p, "introSeconds").map(|x| fps.snap(secs(x.max(0.0)))), num(p, "outroSeconds").map(|x| fps.snap(secs(x.max(0.0)))));
    let gr = gfx_mut(s, c);
    if let Some(v) = intro { gr.intro = v; }
    if let Some(v) = outro { gr.outro = v; }
    if gr.intro + gr.outro > dur {
        bail!("The start and the end together are longer than the graphic.");
    }
    gr.authored = dur;
    Ok(json!({ "intro": to_secs(gr.intro), "outro": to_secs(gr.outro) }))
}

fn pin(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let i = layer_of(s, c, p)?;
    let to = match p.get("to") {
        Some(Value::String(t)) => t.clone(),
        Some(Value::Number(n)) => gfx(s, c).layers.get(n.as_u64().unwrap_or(u64::MAX) as usize).map(|l| l.name.clone()).ok_or_else(|| EditError("There is no such layer.".into()))?,
        _ => bail!("Say what to pin to: frame, none, or another layer."),
    };
    if to == "none" {
        gfx_mut(s, c).layers[i].pin = None;
        return Ok(json!({}));
    }
    let (fw, fh) = frame(s);
    let all = rects(s, c);
    let target = if to == "frame" {
        Rect { cx: fw / 2.0, cy: fh / 2.0, w: fw, h: fh }
    } else {
        match gfx(s, c).layers.iter().position(|l| l.name == to).filter(|j| *j != i) {
            Some(j) => all[j],
            None => bail!("There is no other layer called \"{to}\"."),
        }
    };
    let edges: Vec<String> = match json_arg(p, "edges") {
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        Some(Value::String(t)) if t != "all" => vec![t],
        _ => ["left", "top", "right", "bottom"].iter().map(|x| x.to_string()).collect(),
    };
    if edges.iter().any(|e| !["left", "top", "right", "bottom"].contains(&e.as_str())) {
        bail!("Edges are left, top, right and bottom.");
    }
    let r = all[i];
    let mut offsets = BTreeMap::new();
    for e in &edges {
        let v = match e.as_str() { "left" => r.left() - target.left(), "right" => r.right() - target.right(), "top" => r.top() - target.top(), _ => r.bottom() - target.bottom() };
        offsets.insert(e.clone(), v);
    }
    gfx_mut(s, c).layers[i].pin = Some(Pin { to, edges, offsets });
    Ok(json!({}))
}

fn text_layers(s: &Session, c: Id, p: &Value) -> Result<Vec<usize>> {
    let ids: Vec<usize> = many(s, c, p, false).or_else(|_| layer_of(s, c, p).map(|i| vec![i]))?;
    let t: Vec<usize> = ids.into_iter().filter(|i| gfx(s, c).layers[*i].kind == "text").collect();
    if t.is_empty() {
        bail!("Choose a text layer first.");
    }
    Ok(t)
}

fn font_size(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let d = need(num(p, "delta"), "how much to change it")?;
    for i in text_layers(s, c, p)? {
        let l = &mut gfx_mut(s, c).layers[i];
        l.nums.insert("size".into(), (l.num("size") + d).clamp(4.0, 2000.0));
    }
    Ok(json!({}))
}

fn leading(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let d = need(num(p, "delta"), "how much to change it")?;
    for i in text_layers(s, c, p)? {
        let l = &mut gfx_mut(s, c).layers[i];
        l.nums.insert("leading".into(), (l.num("leading") + d).clamp(-500.0, 2000.0));
    }
    Ok(json!({}))
}

fn align_text(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let a = need(text(p, "align"), "left, center or right")?;
    if !["left", "center", "right"].contains(&a) {
        bail!("align must be left, center or right.");
    }
    for i in text_layers(s, c, p)? {
        gfx_mut(s, c).layers[i].texts.insert("align".into(), a.to_string());
    }
    Ok(json!({}))
}

fn fonts_used(s: &mut Session, _: &Value) -> Result<Value> {
    let mut seen: Vec<(String, String)> = vec![];
    let mut add = |f: &str, st: &str| {
        let key = (f.to_string(), st.to_string());
        if !seen.contains(&key) { seen.push(key); }
    };
    for c in s.project.seq.clips() {
        if let Some(gr) = &c.graphic {
            for l in gr.layers.iter().filter(|l| l.kind == "text") {
                add(l.text("font"), l.text("font_style"));
                for st in &l.styles {
                    if let Some(f) = st.values.get("font").and_then(Value::as_str) { add(f, st.values.get("fontStyle").and_then(Value::as_str).unwrap_or(l.text("font_style"))); }
                }
            }
        }
        if c.text.is_some() {
            add("Segoe UI", "Bold");
        }
    }
    for t in s.project.seq.captions.iter() {
        if !t.captions.is_empty() { add(&t.style.font, &t.style.font_style); }
    }
    Ok(json!({ "fonts": seen.iter().map(|(f, st)| json!({"font": f, "style": st})).collect::<Vec<_>>() }))
}

fn upgrade_caption(s: &mut Session, p: &Value) -> Result<Value> {
    let list = match json_arg(p, "captions") { Some(Value::Array(a)) => a.iter().filter_map(Value::as_u64).collect::<Vec<Id>>(), Some(v) => v.as_u64().into_iter().collect(), None => s.caption_sel.clone() };
    if list.is_empty() {
        bail!("Choose the captions to turn into a graphic.");
    }
    let (fw, fh) = frame(s);
    let mut made = vec![];
    for cid in list {
        let Some((ti, ci)) = s.project.seq.captions.iter().enumerate().find_map(|(ti, t)| t.captions.iter().position(|c| c.id == cid).map(|ci| (ti, ci))) else { bail!("That caption is no longer there.") };
        let (cap, st) = (s.project.seq.captions[ti].captions[ci].clone(), s.project.seq.captions[ti].style.clone());
        let clip = make_clip(s, cap.start, cap.end - cap.start, None)?;
        let lid = s.project.new_id();
        let y = match st.anchor.as_str() { "top" => st.margin * fh + st.size * fh, "middle" => fh / 2.0, _ => fh - st.margin * fh - st.size * fh };
        let x = match st.align.as_str() { "left" => fw * 0.2, "right" => fw * 0.8, _ => fw / 2.0 };
        let mut l = Layer::new(lid, "Caption", "text", x, y);
        l.texts.insert("content".into(), cap.text.clone());
        l.texts.insert("align".into(), st.align.clone());
        l.texts.insert("font".into(), st.font.clone());
        l.texts.insert("font_style".into(), st.font_style.clone());
        l.nums.insert("size".into(), st.size * fh);
        l.colors.insert("fill_color".into(), st.color.clone());
        if st.background {
            l.flags.insert("background".into(), true);
            l.colors.insert("bg_color".into(), st.background_color.clone());
        }
        if st.outline > 0.0 {
            l.flags.insert("stroke".into(), true);
            l.nums.insert("stroke_width".into(), st.outline * st.size * fh);
            l.colors.insert("stroke_color".into(), st.outline_color.clone());
        }
        let c = s.project.seq.clip_mut(clip).unwrap();
        c.name = cap.text.chars().take(30).collect();
        c.graphic.as_mut().unwrap().layers.push(l);
        s.project.seq.captions[ti].captions.retain(|x| x.id != cid);
        made.push(clip);
    }
    s.caption_sel.clear();
    Ok(json!({ "clips": made }))
}

fn upgrade_clip(s: &mut Session, p: &Value) -> Result<Value> {
    let c = id(p, "clip").or_else(|| s.selection.first().copied()).ok_or_else(|| EditError("Select a title clip first.".into()))?;
    let (fw, fh) = frame(s);
    let Some(clip) = s.project.seq.clip(c) else { bail!("That clip is no longer on the timeline.") };
    let Some(t) = clip.text.clone() else { bail!("That is not a simple title clip.") };
    let (x, y, scale, rot, name) = (clip.at("x", clip.start), clip.at("y", clip.start), clip.at("scale", clip.start), clip.rotation, clip.name.clone());
    let lid = s.project.new_id();
    let mut l = Layer::new(lid, "Text", "text", fw / 2.0 + x * fw, fh / 2.0 + y * fh);
    l.texts.insert("content".into(), t.content);
    l.nums.insert("size".into(), t.size * fh);
    l.nums.insert("scale".into(), scale * 100.0);
    l.nums.insert("rotation".into(), rot);
    l.colors.insert("fill_color".into(), t.color);
    let clip = s.project.seq.clip_mut(c).unwrap();
    clip.text = None;
    clip.name = name;
    clip.x = 0.0;
    clip.y = 0.0;
    clip.scale = 1.0;
    clip.rotation = 0.0;
    clip.graphic = Some(Graphic { layers: vec![l], ..Graphic::default() });
    s.gfx_sel = vec![0];
    Ok(json!({ "clip": c }))
}

// ---- templates -----------------------------------------------------------------------------

fn all_templates(s: &Session) -> Vec<GraphicTemplate> {
    let mut v = g::builtin_templates();
    v.extend(s.project.templates.values().cloned());
    v
}

fn find_template(s: &Session, which: &str) -> Result<GraphicTemplate> {
    let all = all_templates(s);
    all.iter().find(|t| t.id == which).or_else(|| all.iter().find(|t| t.name.eq_ignore_ascii_case(which))).cloned()
        .ok_or_else(|| EditError(format!("There is no graphic template called \"{which}\". Use \"List graphic templates\".")))
}

fn tpl_list(s: &mut Session, p: &Value) -> Result<Value> {
    let (q, cat, src) = (text(p, "query").map(str::to_lowercase), text(p, "category").map(str::to_lowercase), text(p, "source"));
    let list: Vec<Value> = all_templates(s).into_iter().filter(|t| {
        let user = t.id.starts_with("user:");
        q.as_ref().map_or(true, |q| format!("{} {} {} {}", t.name, t.category, t.description, t.tags.join(" ")).to_lowercase().contains(q))
            && cat.as_ref().map_or(true, |c| t.category.to_lowercase() == *c)
            && match src { Some("builtin") => !user, Some("user") => user, _ => true }
    }).map(|t| json!({ "id": t.id, "name": t.name, "category": t.category, "description": t.description, "tags": t.tags, "source": if t.id.starts_with("user:") { "user" } else { "builtin" }, "seconds": t.duration, "controls": t.graphic.controls.iter().map(|c| json!({"id": c.id, "name": c.name, "kind": c.kind})).collect::<Vec<_>>() })).collect();
    Ok(json!({ "templates": list }))
}

fn control_for<'a>(gr: &'a Graphic, which: &str) -> Result<&'a Control> {
    gr.controls.iter().find(|c| c.id == which).or_else(|| gr.controls.iter().find(|c| c.name.eq_ignore_ascii_case(which)))
        .ok_or_else(|| EditError(format!("This graphic has no control called \"{which}\".")))
}

fn set_control(gr: &mut Graphic, which: &str, v: &Value) -> Result<()> {
    let ctl = control_for(gr, which)?.clone();
    let Some(l) = gr.layers.iter_mut().find(|l| l.name == ctl.layer) else { bail!("The layer \"{}\" for this control is gone.", ctl.layer) };
    match ctl.kind.as_str() {
        "text" | "font" => {
            let Some(t) = v.as_str() else { bail!("\"{}\" takes text.", ctl.name) };
            l.texts.insert(if ctl.param == "font" { "font".into() } else { ctl.param.clone() }, t.to_string());
        }
        "color" => {
            let Some(t) = v.as_str().filter(|t| g::valid_color(t)) else { bail!("\"{}\" takes a colour such as #FFCC00.", ctl.name) };
            l.colors.insert(ctl.param.clone(), t.to_string());
        }
        "slider" => {
            let Some(x) = v.as_f64() else { bail!("\"{}\" takes a number.", ctl.name) };
            let x = if ctl.max > ctl.min { x.clamp(ctl.min, ctl.max) } else { x };
            l.nums.insert(ctl.param.clone(), x);
        }
        "checkbox" => {
            let Some(b) = v.as_bool() else { bail!("\"{}\" takes true or false.", ctl.name) };
            l.flags.insert(ctl.param.clone(), b);
        }
        "position" => {
            let Some(a) = v.as_array().filter(|a| a.len() == 2) else { bail!("\"{}\" takes [x, y].", ctl.name) };
            l.nums.insert("x".into(), a[0].as_f64().unwrap_or(0.0));
            l.nums.insert("y".into(), a[1].as_f64().unwrap_or(0.0));
        }
        other => bail!("Unknown control kind \"{other}\"."),
    }
    Ok(())
}

fn control_value(gr: &Graphic, c: &Control) -> Value {
    let Some(l) = gr.layers.iter().find(|l| l.name == c.layer) else { return Value::Null };
    match c.kind.as_str() {
        "text" | "font" => json!(l.text(&c.param)),
        "color" => json!(l.color(&c.param)),
        "slider" => json!(l.num(&c.param)),
        "checkbox" => json!(l.flag(&c.param)),
        _ => json!([l.num("x"), l.num("y")]),
    }
}

fn tpl_apply(s: &mut Session, p: &Value) -> Result<Value> {
    let t = match (text(p, "text"), text(p, "template")) {
        (Some(body), _) => serde_json::from_str::<GraphicTemplate>(body).map_err(|_| EditError("This is not a Lara graphic template file.".into()))?,
        (None, Some(w)) => find_template(s, w)?,
        _ => bail!("Say which template."),
    };
    let at = time(s, p, "time").unwrap_or(s.playhead);
    let c = make_clip(s, at, secs(t.duration), whole(p, "track").map(|x| x.max(0) as usize))?;
    let (fw, fh) = frame(s);
    let (kx, ky) = (fw / 1920.0, fh / 1080.0);
    let mut gr = t.graphic.clone();
    for l in &mut gr.layers {
        l.id = s.project.new_id();
        for (k, f) in [("x", kx), ("y", ky), ("width", kx), ("height", ky), ("size", ky), ("corner_radius", ky)] {
            if let Some(v) = l.nums.get_mut(k) { *v *= f; }
        }
    }
    gr.template = Some(t.id.clone());
    if let Some(Value::Object(vals)) = json_arg(p, "values") {
        for (k, v) in &vals { set_control(&mut gr, k, v)?; }
    }
    let clip = s.project.seq.clip_mut(c).unwrap();
    clip.name = t.name.clone();
    clip.graphic = Some(gr);
    s.selection = vec![c];
    s.gfx_sel = vec![];
    Ok(json!({ "clip": c }))
}

fn tpl_export(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let name = need(text(p, "name"), "a name")?.trim().to_string();
    if name.is_empty() {
        bail!("Give the template a name.");
    }
    if flag(p, "embedFonts") == Some(true) {
        bail!("Embedding fonts is not available. Leave that option off.");
    }
    let mut gr = gfx(s, c).clone();
    let (fw, fh) = frame(s);
    for l in &mut gr.layers {
        for (k, f) in [("x", 1920.0 / fw), ("y", 1080.0 / fh), ("width", 1920.0 / fw), ("height", 1080.0 / fh), ("size", 1080.0 / fh), ("corner_radius", 1080.0 / fh)] {
            if let Some(v) = l.nums.get_mut(k) { *v *= f; }
        }
    }
    let controls: Vec<Control> = match json_arg(p, "controls") {
        Some(Value::Array(a)) => {
            let mut out = vec![];
            for (i, x) in a.iter().enumerate() {
                let (Some(layer), Some(param)) = (x.get("layer").map(|l| match l { Value::Number(n) => gr.layers.get(n.as_u64().unwrap_or(u64::MAX) as usize).map(|l| l.name.clone()).unwrap_or_default(), v => v.as_str().unwrap_or("").to_string() }), x.get("param").and_then(Value::as_str)) else { bail!("Each control needs a layer and a param.") };
                if !gr.layers.iter().any(|l| l.name == layer) {
                    bail!("There is no layer \"{layer}\".");
                }
                let kind = x.get("kind").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| match classify(param) { Some(PropKind::Color) => "color".into(), Some(PropKind::Flag) => "checkbox".into(), Some(PropKind::Num) => "slider".into(), _ => "text".into() });
                out.push(Control { id: x.get("id").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("c{}", i + 1)), name: x.get("name").and_then(Value::as_str).unwrap_or(param).to_string(), kind, layer, param: param.to_string(), min: x.get("min").and_then(Value::as_f64).unwrap_or(0.0), max: x.get("max").and_then(Value::as_f64).unwrap_or(0.0) });
            }
            out
        }
        _ => gr.layers.iter().filter(|l| l.kind == "text").map(|l| Control { id: l.name.to_lowercase().replace(' ', "-"), name: l.name.clone(), kind: "text".into(), layer: l.name.clone(), param: "content".into(), min: 0.0, max: 0.0 }).collect(),
    };
    gr.controls = controls;
    gr.template = None;
    let slug: String = name.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    let tid = format!("user:{slug}");
    let dur = to_secs(s.project.seq.clip(c).unwrap().dur);
    let tpl = GraphicTemplate { id: tid.clone(), name, category: text(p, "category").unwrap_or("My Templates").to_string(), description: text(p, "description").unwrap_or("").to_string(), tags: vec![], graphic: gr, duration: dur };
    let body = serde_json::to_string_pretty(&json!({ "lara": "graphic-template", "fontLicense": text(p, "fontLicense"), "template": tpl })).unwrap_or_default();
    s.project.templates.insert(tid.clone(), tpl);
    let mut out = json!({ "id": tid });
    if let Some(path) = text(p, "path") {
        out["path"] = json!(path);
        out["text"] = json!(body);
    }
    Ok(out)
}

fn tpl_install(s: &mut Session, p: &Value) -> Result<Value> {
    let path = need(text(p, "path"), "the file")?;
    if path.to_lowercase().ends_with(".mogrt") {
        bail!("Template files made by other programs (.mogrt) cannot be used. Lara reads its own template files.");
    }
    let Some(body) = text(p, "text") else { bail!("Lara has to read that file first. Use this from the app or the command-line tool.") };
    let v: Value = serde_json::from_str(body).map_err(|_| EditError("This is not a Lara graphic template file.".into()))?;
    let Some(t) = v.get("template").and_then(|t| serde_json::from_value::<GraphicTemplate>(t.clone()).ok()) else { bail!("This is not a Lara graphic template file.") };
    let id = if t.id.starts_with("user:") { t.id.clone() } else { format!("user:{}", t.id.trim_start_matches("builtin:")) };
    let mut t = t;
    t.id = id.clone();
    s.project.templates.insert(id.clone(), t);
    Ok(json!({ "id": id }))
}

fn tpl_remove(s: &mut Session, p: &Value) -> Result<Value> {
    let which = need(text(p, "template"), "which template")?;
    let key = s.project.templates.iter().find(|(id, t)| *id == which || t.name.eq_ignore_ascii_case(which)).map(|(k, _)| k.clone());
    match key {
        Some(k) => { s.project.templates.remove(&k); Ok(json!({})) }
        None if g::builtin_templates().iter().any(|t| t.id == which || t.name.eq_ignore_ascii_case(which)) => bail!("Built-in templates cannot be removed; only the ones you saved."),
        None => bail!("You have no template called \"{which}\"."),
    }
}

fn tpl_set(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let mut list: Vec<(String, Value)> = vec![];
    if let Some(Value::Object(m)) = json_arg(p, "values") { list.extend(m); }
    if let (Some(k), Some(v)) = (text(p, "control"), p.get("value")) { list.push((k.to_string(), v.clone())); }
    if list.is_empty() {
        bail!("Say which control and its value, or a set of values.");
    }
    let gr = gfx_mut(s, c);
    if gr.controls.is_empty() {
        bail!("This graphic was not made from a template, so it has no controls.");
    }
    for (k, v) in &list {
        let v = match v.as_str() { Some(t) if matches!(serde_json::from_str::<Value>(t), Ok(Value::Array(_)) | Ok(Value::Bool(_)) | Ok(Value::Number(_))) => serde_json::from_str(t).unwrap(), _ => v.clone() };
        set_control(gr, k, &v)?;
    }
    Ok(json!({ "set": list.len() }))
}

fn tpl_controls(s: &mut Session, p: &Value) -> Result<Value> {
    let c = gclip(s, p)?;
    let gr = gfx(s, c);
    Ok(json!({ "template": gr.template, "controls": gr.controls.iter().map(|c| json!({"id": c.id, "name": c.name, "kind": c.kind, "layer": c.layer, "param": c.param, "min": c.min, "max": c.max, "value": control_value(gr, c)})).collect::<Vec<_>>() }))
}

fn tpl_thumbnail(s: &mut Session, p: &Value) -> Result<Value> {
    find_template(s, need(text(p, "template"), "which template")?)?;
    if flag(p, "done") != Some(true) {
        bail!("Lara has to draw the template first. Use this from the app or the command-line tool.");
    }
    Ok(json!({ "path": text(p, "path") }))
}
