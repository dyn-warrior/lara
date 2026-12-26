//! Graphics: titles, shapes and pictures built from layers. This file holds what the layers are made of,
//! where they end up on the picture, how credits scroll, and the ready-made templates.

use crate::model::*;
use crate::time::{to_secs, Tick};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// (key, smallest, largest, starting value) of every number a layer can have.
pub const NUMS: &[(&str, f64, f64, f64)] = &[
    ("x", -50000.0, 50000.0, 960.0),
    ("y", -50000.0, 50000.0, 540.0),
    ("scale", 1.0, 2000.0, 100.0),
    ("rotation", -3600.0, 3600.0, 0.0),
    ("opacity", 0.0, 100.0, 100.0),
    ("size", 4.0, 2000.0, 100.0),
    ("tracking", -1000.0, 5000.0, 0.0),
    ("leading", -500.0, 2000.0, 0.0),
    ("width", 0.0, 50000.0, 0.0),
    ("height", 0.0, 50000.0, 0.0),
    ("corner_radius", 0.0, 5000.0, 0.0),
    ("stroke_width", 0.0, 400.0, 6.0),
    ("shadow_x", -1000.0, 1000.0, 6.0),
    ("shadow_y", -1000.0, 1000.0, 6.0),
    ("shadow_blur", 0.0, 400.0, 8.0),
    ("shadow_opacity", 0.0, 100.0, 60.0),
    ("bg_padding", 0.0, 600.0, 16.0),
];
pub const COLORS: &[(&str, &str)] = &[("fill_color", "#FFFFFF"), ("stroke_color", "#000000"), ("bg_color", "#000000B3"), ("shadow_color", "#000000")];
pub const FLAGS: &[(&str, bool)] = &[("stroke", false), ("background", false), ("shadow", false), ("visible", true), ("vertical", false)];
pub const TEXTS: &[&str] = &["content", "font", "font_style", "align"];
pub const KINDS: &[&str] = &["text", "rectangle", "ellipse", "polygon", "path", "image"];

pub fn num_info(key: &str) -> Option<&'static (&'static str, f64, f64, f64)> {
    NUMS.iter().find(|n| n.0 == key)
}

/// What a name refers to.
#[derive(PartialEq, Debug)]
pub enum PropKind {
    Num,
    Color,
    Flag,
    Text,
}

pub fn classify(key: &str) -> Option<PropKind> {
    if num_info(key).is_some() {
        Some(PropKind::Num)
    } else if COLORS.iter().any(|c| c.0 == key) {
        Some(PropKind::Color)
    } else if FLAGS.iter().any(|c| c.0 == key) {
        Some(PropKind::Flag)
    } else if TEXTS.contains(&key) {
        Some(PropKind::Text)
    } else {
        None
    }
}

pub fn valid_color(c: &str) -> bool {
    let t = c.trim_start_matches('#');
    (t.len() == 6 || t.len() == 8) && t.chars().all(|x| x.is_ascii_hexdigit())
}

impl Layer {
    pub fn new(id: Id, name: &str, kind: &str, cx: f64, cy: f64) -> Layer {
        let mut l = Layer {
            id,
            name: name.to_string(),
            kind: kind.to_string(),
            nums: BTreeMap::new(),
            colors: BTreeMap::new(),
            flags: BTreeMap::new(),
            texts: BTreeMap::new(),
            styles: vec![],
            points: vec![],
            pin: None,
            keys: BTreeMap::new(),
        };
        l.nums.insert("x".into(), cx);
        l.nums.insert("y".into(), cy);
        if kind == "text" {
            l.texts.insert("content".into(), "New Text".into());
            l.texts.insert("font".into(), "Segoe UI".into());
            l.texts.insert("font_style".into(), "Bold".into());
            l.texts.insert("align".into(), "center".into());
        } else {
            l.colors.insert("fill_color".into(), "#FFC83D".into());
        }
        l
    }

    pub fn num(&self, key: &str) -> f64 {
        self.nums.get(key).copied().unwrap_or_else(|| num_info(key).map_or(0.0, |n| n.3))
    }

    /// A number at `t` (time since the clip began, before responsive stretching), following its keys.
    pub fn at(&self, key: &str, t: Tick) -> f64 {
        match self.keys.get(key) {
            Some(k) if !k.is_empty() => glide(k, t, self.num(key)),
            _ => self.num(key),
        }
    }

    pub fn color(&self, key: &str) -> String {
        self.colors.get(key).cloned().unwrap_or_else(|| COLORS.iter().find(|c| c.0 == key).map_or("#FFFFFF", |c| c.1).to_string())
    }

    pub fn flag(&self, key: &str) -> bool {
        self.flags.get(key).copied().unwrap_or_else(|| FLAGS.iter().find(|c| c.0 == key).map_or(false, |c| c.1))
    }

    pub fn text(&self, key: &str) -> &str {
        self.texts.get(key).map(String::as_str).unwrap_or("")
    }
}

// ---- measuring and placing ----------------------------------------------------------------

/// Something that tells how wide a line of text is: (text, size in pixels) -> pixels.
static MEASURE: OnceLock<fn(&str, f64) -> f64> = OnceLock::new();

/// Lara's picture maker installs its real font measurements here, so alignment of text is exact.
pub fn install_measure(f: fn(&str, f64) -> f64) {
    let _ = MEASURE.set(f);
}

fn line_width(text: &str, size: f64) -> f64 {
    match MEASURE.get() {
        Some(f) => f(text, size),
        None => text.chars().count() as f64 * size * 0.56,
    }
}

/// A layer's outline on the picture: (centre across, centre down, width, height), before it is turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub cx: f64,
    pub cy: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn left(&self) -> f64 { self.cx - self.w / 2.0 }
    pub fn right(&self) -> f64 { self.cx + self.w / 2.0 }
    pub fn top(&self) -> f64 { self.cy - self.h / 2.0 }
    pub fn bottom(&self) -> f64 { self.cy + self.h / 2.0 }
}

/// The size a layer takes up at `t`, with its scale applied.
pub fn size_of(l: &Layer, t: Tick) -> (f64, f64) {
    let k = l.at("scale", t) / 100.0;
    let (w, h) = match l.kind.as_str() {
        "text" => {
            let size = l.at("size", t);
            let content = l.text("content");
            let lines: Vec<&str> = if l.flag("vertical") { vec![""; content.chars().count().max(1)] } else { content.split('\n').collect() };
            let boxed = l.num("width") > 0.0;
            let natural_w = if l.flag("vertical") { size } else { lines.iter().map(|x| line_width(x, size)).fold(0.0, f64::max) };
            let natural_h = lines.len().max(1) as f64 * size * 1.2 + (lines.len().saturating_sub(1)) as f64 * l.at("leading", t);
            (if boxed { l.num("width") } else { natural_w }, if l.num("height") > 0.0 { l.num("height") } else { natural_h })
        }
        "polygon" | "path" | "rectangle" | "ellipse" | "image" => (l.at("width", t).max(1.0), l.at("height", t).max(1.0)),
        _ => (1.0, 1.0),
    };
    (w * k, h * k)
}

/// Where every layer is at `t`, after pins are followed. Hidden layers are still placed.
pub fn resolve(g: &Graphic, frame_w: f64, frame_h: f64, t: Tick) -> Vec<Rect> {
    let base: Vec<Rect> = g.layers.iter().map(|l| { let (w, h) = size_of(l, t); Rect { cx: l.at("x", t), cy: l.at("y", t), w, h } }).collect();
    let mut out = base.clone();
    for _ in 0..4 {
        let prev = out.clone();
        for (i, l) in g.layers.iter().enumerate() {
            let Some(pin) = &l.pin else { continue };
            let target = if pin.to == "frame" {
                Rect { cx: frame_w / 2.0, cy: frame_h / 2.0, w: frame_w, h: frame_h }
            } else {
                match g.layers.iter().position(|o| o.name == pin.to).filter(|j| *j != i) {
                    Some(j) => prev[j],
                    None => continue,
                }
            };
            let has = |e: &str| pin.edges.iter().any(|x| x == e);
            let off = |e: &str| pin.offsets.get(e).copied().unwrap_or(0.0);
            let mut r = base[i];
            let (l_edge, r_edge) = (target.left() + off("left"), target.right() + off("right"));
            if has("left") && has("right") {
                r.w = (r_edge - l_edge).max(1.0);
                r.cx = (l_edge + r_edge) / 2.0;
            } else if has("left") {
                r.cx = l_edge + r.w / 2.0;
            } else if has("right") {
                r.cx = r_edge - r.w / 2.0;
            }
            let (t_edge, b_edge) = (target.top() + off("top"), target.bottom() + off("bottom"));
            if has("top") && has("bottom") {
                r.h = (b_edge - t_edge).max(1.0);
                r.cy = (t_edge + b_edge) / 2.0;
            } else if has("top") {
                r.cy = t_edge + r.h / 2.0;
            } else if has("bottom") {
                r.cy = b_edge - r.h / 2.0;
            }
            out[i] = r;
        }
    }
    out
}

/// The graphic's own time for a moment in the clip: the intro and the outro keep their length when the
/// clip is made longer or shorter, and only the middle stretches.
pub fn author_time(g: &Graphic, t: Tick, dur: Tick) -> Tick {
    let d0 = g.authored;
    if d0 <= 0 || (g.intro <= 0 && g.outro <= 0) || d0 == dur {
        return t;
    }
    let (intro, outro) = (g.intro.min(d0), g.outro.min(d0 - g.intro.min(d0)));
    if t < intro {
        t
    } else if t > dur - outro {
        d0 - (dur - t)
    } else {
        let (mid0, mid) = ((d0 - intro - outro).max(1), (dur - intro - outro).max(1));
        intro + ((t - intro) as f64 * mid0 as f64 / mid as f64).round() as Tick
    }
}

/// How far the content has scrolled at `t`, in picture pixels, for roll and crawl graphics.
pub fn roll_offset(g: &Graphic, t: Tick, dur: Tick, frame_w: f64, frame_h: f64, content: Rect) -> (f64, f64) {
    let r = &g.roll;
    if r.mode == "off" {
        return (0.0, 0.0);
    }
    let run = (dur - r.preroll - r.postroll).max(1) as f64;
    let x = ((t - r.preroll) as f64).clamp(0.0, run);
    // Speed rises over the ease-in, holds, and falls over the ease-out; the distance covered is the area under that.
    let (ei, eo) = ((r.ease_in as f64).min(run / 2.0), (r.ease_out as f64).min(run / 2.0));
    let total = run - ei / 2.0 - eo / 2.0;
    let dist = if ei > 0.0 && x < ei {
        x * x / (2.0 * ei)
    } else if eo > 0.0 && x > run - eo {
        total - (run - x) * (run - x) / (2.0 * eo)
    } else {
        x - ei / 2.0
    };
    let p = (dist / total.max(1.0)).clamp(0.0, 1.0);
    let vertical = r.mode == "roll";
    let (start, end) = if vertical {
        (if r.start_off { frame_h - content.top() } else { 0.0 }, if r.end_off { -content.bottom() } else { (frame_h - content.bottom()).min(0.0) })
    } else if r.mode == "crawlLeft" {
        (if r.start_off { frame_w - content.left() } else { 0.0 }, if r.end_off { -content.right() } else { (frame_w - content.right()).min(0.0) })
    } else {
        (if r.start_off { -content.right() } else { 0.0 }, if r.end_off { frame_w - content.left() } else { (frame_w - content.right()).max(0.0) })
    };
    let d = start + (end - start) * p;
    if vertical { (0.0, d) } else { (d, 0.0) }
}

/// The union of all visible layers.
pub fn content_bounds(g: &Graphic, rects: &[Rect]) -> Rect {
    let vis: Vec<&Rect> = g.layers.iter().zip(rects).filter(|(l, _)| l.flag("visible")).map(|(_, r)| r).collect();
    if vis.is_empty() {
        return Rect { cx: 0.0, cy: 0.0, w: 0.0, h: 0.0 };
    }
    let (l, r) = (vis.iter().map(|r| r.left()).fold(f64::MAX, f64::min), vis.iter().map(|r| r.right()).fold(f64::MIN, f64::max));
    let (t, b) = (vis.iter().map(|r| r.top()).fold(f64::MAX, f64::min), vis.iter().map(|r| r.bottom()).fold(f64::MIN, f64::max));
    Rect { cx: (l + r) / 2.0, cy: (t + b) / 2.0, w: r - l, h: b - t }
}

// ---- ready-made templates -------------------------------------------------------------------

fn text_layer(id: Id, name: &str, text: &str, x: f64, y: f64, size: f64, color: &str, align: &str) -> Layer {
    let mut l = Layer::new(id, name, "text", x, y);
    l.texts.insert("content".into(), text.into());
    l.texts.insert("align".into(), align.into());
    l.nums.insert("size".into(), size);
    l.colors.insert("fill_color".into(), color.into());
    l
}

/// A text layer that wraps inside a box of the given width, so left and right alignment have an edge to line up with.
fn boxed(mut l: Layer, width: f64) -> Layer {
    l.nums.insert("width".into(), width);
    l
}

fn shape_layer(id: Id, name: &str, kind: &str, x: f64, y: f64, w: f64, h: f64, color: &str, radius: f64) -> Layer {
    let mut l = Layer::new(id, name, kind, x, y);
    l.nums.insert("width".into(), w);
    l.nums.insert("height".into(), h);
    l.nums.insert("corner_radius".into(), radius);
    l.colors.insert("fill_color".into(), color.into());
    l
}

fn ctl(id: &str, name: &str, kind: &str, layer: &str, param: &str, min: f64, max: f64) -> Control {
    Control { id: id.into(), name: name.into(), kind: kind.into(), layer: layer.into(), param: param.into(), min, max }
}

/// The templates that come with Lara. Positions are for a 1920 x 1080 picture.
pub fn builtin_templates() -> Vec<GraphicTemplate> {
    let t = |id: &str, name: &str, cat: &str, desc: &str, tags: &[&str], layers: Vec<Layer>, controls: Vec<Control>, dur: f64, roll: Option<Roll>| GraphicTemplate {
        id: format!("builtin:{id}"),
        name: name.into(),
        category: cat.into(),
        description: desc.into(),
        tags: tags.iter().map(|x| x.to_string()).collect(),
        graphic: Graphic { layers, controls, roll: roll.unwrap_or_default(), ..Graphic::default() },
        duration: dur,
    };
    let mut shadowed = text_layer(1, "Title", "Your Title", 960.0, 540.0, 170.0, "#FFFFFF", "center");
    shadowed.flags.insert("shadow".into(), true);
    let mut dim = shape_layer(1, "Dim", "rectangle", 960.0, 540.0, 1920.0, 1080.0, "#000000B3", 0.0);
    dim.colors.insert("fill_color".into(), "#000000B3".into());
    let mut credits = text_layer(1, "Credits", "Directed by\nA. Person\n\nMusic by\nB. Composer\n\nThank you for watching", 960.0, 540.0, 64.0, "#FFFFFF", "center");
    credits.nums.insert("leading".into(), 18.0);
    let mut live = text_layer(2, "Label", "LIVE", 1780.0, 90.0, 40.0, "#FFFFFF", "center");
    live.flags.insert("visible".into(), true);
    vec![
        t("lower-third", "Lower third", "Titles", "A name and a line of detail on a coloured bar, low on the picture.", &["name", "caption", "interview"],
            vec![shape_layer(1, "Bar", "rectangle", 560.0, 900.0, 800.0, 150.0, "#FFC83D", 0.0), boxed(text_layer(2, "Name", "Name Surname", 560.0, 880.0, 60.0, "#1B1403", "left"), 720.0), boxed(text_layer(3, "Detail", "What they do", 560.0, 935.0, 36.0, "#1B1403", "left"), 720.0)],
            vec![ctl("name", "Name", "text", "Name", "content", 0.0, 0.0), ctl("detail", "Detail", "text", "Detail", "content", 0.0, 0.0), ctl("bar", "Bar colour", "color", "Bar", "fill_color", 0.0, 0.0), ctl("text", "Text colour", "color", "Name", "fill_color", 0.0, 0.0)], 5.0, None),
        t("big-title", "Big title", "Titles", "One large title in the middle with a soft shadow.", &["title", "opening"], vec![shadowed],
            vec![ctl("title", "Title", "text", "Title", "content", 0.0, 0.0), ctl("color", "Colour", "color", "Title", "fill_color", 0.0, 0.0), ctl("size", "Size", "slider", "Title", "size", 40.0, 400.0)], 4.0, None),
        t("quote-card", "Quote card", "Titles", "A quotation and its author over a darkened picture.", &["quote", "text"],
            vec![dim, text_layer(2, "Quote", "\"Say something worth remembering.\"", 960.0, 500.0, 78.0, "#FFFFFF", "center"), text_layer(3, "Author", "Someone Wise", 960.0, 700.0, 40.0, "#FFC83D", "center")],
            vec![ctl("quote", "Quote", "text", "Quote", "content", 0.0, 0.0), ctl("author", "Author", "text", "Author", "content", 0.0, 0.0), ctl("accent", "Accent colour", "color", "Author", "fill_color", 0.0, 0.0)], 6.0, None),
        t("corner-bug", "Corner label", "Labels", "A small rounded label in the top corner, such as LIVE.", &["live", "bug", "logo"],
            vec![shape_layer(1, "Badge", "rectangle", 1780.0, 90.0, 220.0, 70.0, "#E5372B", 18.0), live],
            vec![ctl("label", "Label", "text", "Label", "content", 0.0, 0.0), ctl("badge", "Badge colour", "color", "Badge", "fill_color", 0.0, 0.0), ctl("show", "Show", "checkbox", "Badge", "visible", 0.0, 1.0)], 8.0, None),
        t("name-tag", "Name tag", "Labels", "A round badge with a short word inside.", &["badge", "tag"],
            vec![shape_layer(1, "Badge", "ellipse", 960.0, 540.0, 420.0, 420.0, "#FFC83D", 0.0), text_layer(2, "Word", "NEW", 960.0, 540.0, 130.0, "#1B1403", "center")],
            vec![ctl("word", "Word", "text", "Word", "content", 0.0, 0.0), ctl("badge", "Badge colour", "color", "Badge", "fill_color", 0.0, 0.0)], 4.0, None),
        t("credits-roll", "Credits roll", "Rolls", "Credits that scroll up from the bottom of the picture.", &["credits", "roll", "end"], vec![credits],
            vec![ctl("credits", "Credits", "text", "Credits", "content", 0.0, 0.0), ctl("size", "Size", "slider", "Credits", "size", 24.0, 160.0)], 12.0,
            Some(Roll { mode: "roll".into(), start_off: true, end_off: true, ease_in: 0, ease_out: 0, preroll: 0, postroll: 0 })),
    ]
}

pub fn secs_of(t: Tick) -> f64 {
    to_secs(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::{secs, TPS};

    fn two_boxes() -> Graphic {
        let mut g = Graphic::default();
        g.layers.push(shape_layer(1, "A", "rectangle", 300.0, 300.0, 200.0, 100.0, "#FFFFFF", 0.0));
        g.layers.push(shape_layer(2, "B", "rectangle", 1000.0, 700.0, 400.0, 200.0, "#FFFFFF", 0.0));
        g
    }

    #[test]
    fn layers_know_their_size_and_place() {
        let g = two_boxes();
        let r = resolve(&g, 1920.0, 1080.0, 0);
        assert_eq!((r[1].left(), r[1].right(), r[1].top(), r[1].bottom()), (800.0, 1200.0, 600.0, 800.0));
        let mut big = g.layers[0].clone();
        big.nums.insert("scale".into(), 200.0);
        assert_eq!(size_of(&big, 0), (400.0, 200.0));
        let words = text_layer(3, "T", "ab\ncdef", 0.0, 0.0, 100.0, "#fff", "left");
        let (w, h) = size_of(&words, 0);
        assert!(w > 200.0 && h > 200.0 && h < 260.0, "{w} {h}");
    }

    #[test]
    fn pinned_layers_follow_their_target() {
        let mut g = two_boxes();
        // B follows the right and bottom edges of the frame as they were: 720 from the right, 280 from the bottom.
        g.layers[1].pin = Some(Pin { to: "frame".into(), edges: vec!["right".into(), "bottom".into()], offsets: [("right".to_string(), -720.0), ("bottom".to_string(), -280.0)].into() });
        let r = resolve(&g, 2560.0, 1440.0, 0);
        assert_eq!((r[1].right(), r[1].bottom()), (2560.0 - 720.0, 1440.0 - 280.0));
        // Pinned to another layer, it moves when that one does.
        g.layers[1].pin = Some(Pin { to: "A".into(), edges: vec!["left".into(), "top".into()], offsets: [("left".to_string(), 700.0), ("top".to_string(), 450.0)].into() });
        g.layers[0].nums.insert("x".into(), 400.0);
        let r = resolve(&g, 1920.0, 1080.0, 0);
        assert_eq!(r[1].left(), 400.0 - 100.0 + 700.0);
        // Both sides pinned stretches the layer.
        g.layers[1].pin = Some(Pin { to: "frame".into(), edges: vec!["left".into(), "right".into()], offsets: [("left".to_string(), 100.0), ("right".to_string(), -100.0)].into() });
        let r = resolve(&g, 2000.0, 1000.0, 0);
        assert_eq!((r[1].left(), r[1].w), (100.0, 1800.0));
    }

    #[test]
    fn responsive_time_keeps_the_ends_and_stretches_the_middle() {
        let g = Graphic { authored: 10 * TPS, intro: 2 * TPS, outro: 2 * TPS, ..Graphic::default() };
        let dur = 20 * TPS;
        assert_eq!(author_time(&g, secs(1.0), dur), secs(1.0));
        assert_eq!(author_time(&g, secs(19.0), dur), secs(9.0));
        assert_eq!(author_time(&g, secs(10.0), dur), secs(5.0));
        assert_eq!(author_time(&g, secs(3.0), 10 * TPS), secs(3.0), "same length changes nothing");
    }

    #[test]
    fn credits_scroll_from_below_to_above_and_ease() {
        let mut g = two_boxes();
        g.roll = Roll { mode: "roll".into(), ..Roll::default() };
        let rects = resolve(&g, 1920.0, 1080.0, 0);
        let c = content_bounds(&g, &rects);
        let dur = secs(10.0);
        let (_, start) = roll_offset(&g, 0, dur, 1920.0, 1080.0, c);
        let (_, end) = roll_offset(&g, dur, dur, 1920.0, 1080.0, c);
        assert!((c.top() + start - 1080.0).abs() < 1e-6, "starts just below the picture");
        assert!((c.bottom() + end).abs() < 1e-6, "ends just above it");
        let (_, mid) = roll_offset(&g, dur / 2, dur, 1920.0, 1080.0, c);
        assert!((mid - (start + end) / 2.0).abs() < 1.0, "even speed without easing");
        g.roll.ease_in = secs(4.0);
        let (_, early) = roll_offset(&g, secs(1.0), dur, 1920.0, 1080.0, c);
        assert!((start - early).abs() < (start - end).abs() * 0.05, "slow to begin with");
        g.roll.mode = "off".into();
        assert_eq!(roll_offset(&g, secs(3.0), dur, 1920.0, 1080.0, c), (0.0, 0.0));
    }

    #[test]
    fn built_in_templates_use_real_layers_and_controls() {
        let all = builtin_templates();
        assert!(all.len() >= 6);
        for t in &all {
            for c in &t.graphic.controls {
                let l = t.graphic.layers.iter().find(|l| l.name == c.layer).unwrap_or_else(|| panic!("{} control {} has no layer", t.name, c.id));
                assert!(classify(&c.param).is_some() || c.param == "content", "{} {}", t.name, c.param);
                let _ = l;
            }
            for l in &t.graphic.layers {
                assert!(KINDS.contains(&l.kind.as_str()));
            }
        }
    }
}
