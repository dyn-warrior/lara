//! Draws graphics (titles, shapes) and masks. Core says what is in them; this turns it into pixels.

use lara_core::commands::masks::offset_at;
use lara_core::graphics::{author_time, content_bounds, install_measure, resolve, roll_offset};
use lara_core::model::{Clip, Layer as GLayer, Mask, Project};
use lara_core::time::Tick;
use lara_render::raster::{self, MaskIn, Poly};
use lara_render::{Canvas, Font, Layer};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// "#RRGGBB" or "#RRGGBBAA" to red, green, blue, alpha.
pub fn rgba(c: &str) -> [u8; 4] {
    let t = c.trim().trim_start_matches('#');
    let v = |i: usize| t.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok());
    match (v(0), v(2), v(4)) {
        (Some(r), Some(g), Some(b)) => [r, g, b, v(6).unwrap_or(255)],
        _ => [255, 255, 255, 255],
    }
}

// ---- fonts -----------------------------------------------------------------------------------

/// Font files that come with Windows: (family, regular, bold, italic, bold italic).
const FAMILIES: &[(&str, [&str; 4])] = &[
    ("segoe ui", ["segoeui.ttf", "segoeuib.ttf", "segoeuii.ttf", "segoeuiz.ttf"]),
    ("arial", ["arial.ttf", "arialbd.ttf", "ariali.ttf", "arialbi.ttf"]),
    ("calibri", ["calibri.ttf", "calibrib.ttf", "calibrii.ttf", "calibriz.ttf"]),
    ("times new roman", ["times.ttf", "timesbd.ttf", "timesi.ttf", "timesbi.ttf"]),
    ("georgia", ["georgia.ttf", "georgiab.ttf", "georgiai.ttf", "georgiaz.ttf"]),
    ("verdana", ["verdana.ttf", "verdanab.ttf", "verdanai.ttf", "verdanaz.ttf"]),
    ("tahoma", ["tahoma.ttf", "tahomabd.ttf", "tahoma.ttf", "tahomabd.ttf"]),
    ("trebuchet ms", ["trebuc.ttf", "trebucbd.ttf", "trebucit.ttf", "trebucbi.ttf"]),
    ("consolas", ["consola.ttf", "consolab.ttf", "consolai.ttf", "consolaz.ttf"]),
    ("courier new", ["cour.ttf", "courbd.ttf", "couri.ttf", "courbi.ttf"]),
    ("impact", ["impact.ttf", "impact.ttf", "impact.ttf", "impact.ttf"]),
    ("arial black", ["ariblk.ttf", "ariblk.ttf", "ariblk.ttf", "ariblk.ttf"]),
];

/// The families Lara can draw with, and the styles each one has.
pub fn drawable_families() -> Vec<(&'static str, Vec<&'static str>)> {
    FAMILIES.iter().map(|(f, files)| {
        let mut styles = vec!["Regular"];
        if files[1] != files[0] { styles.push("Bold"); }
        if files[2] != files[0] { styles.push("Italic"); }
        if files[3] != files[1] { styles.push("Bold Italic"); }
        (*f, styles)
    }).collect()
}

/// Fonts looked up by name and style, loaded once.
#[derive(Default)]
pub struct Fonts {
    cache: HashMap<(String, String), Option<Arc<Font>>>,
    fallback: Option<Option<Arc<Font>>>,
}

impl Fonts {
    pub fn get(&mut self, name: &str, style: &str) -> Option<Arc<Font>> {
        let key = (name.to_lowercase(), style.to_lowercase());
        if let Some(f) = self.cache.get(&key) {
            return f.clone();
        }
        let (bold, italic) = (key.1.contains("bold") || key.1.contains("black") || key.1.contains("heavy"), key.1.contains("italic") || key.1.contains("oblique"));
        let semi = key.1.contains("semibold") || key.1.contains("semi bold");
        let light = key.1.contains("light");
        let file: Option<String> = FAMILIES.iter().find(|f| f.0 == key.0).map(|f| {
            if key.0 == "segoe ui" && !italic && semi {
                "seguisb.ttf".to_string()
            } else if key.0 == "segoe ui" && !italic && light && !bold {
                "segoeuil.ttf".to_string()
            } else {
                f.1[(bold as usize) + 2 * (italic as usize)].to_string()
            }
        });
        let found = file.and_then(|f| Font::named(&f)).map(Arc::new);
        let font = found.or_else(|| self.fallback().clone());
        self.cache.insert(key, font.clone());
        font
    }

    fn fallback(&mut self) -> &Option<Arc<Font>> {
        self.fallback.get_or_insert_with(|| Font::system().map(Arc::new))
    }
}

fn measure_font() -> &'static Option<Font> {
    static F: OnceLock<Option<Font>> = OnceLock::new();
    F.get_or_init(Font::system)
}

fn measure(text: &str, size: f64) -> f64 {
    match measure_font() {
        Some(f) => f.width(text, size as f32) as f64,
        None => text.chars().count() as f64 * size * 0.56,
    }
}

/// Let the engine measure text with the real font, so alignment and pins are exact.
pub fn install() {
    install_measure(measure);
}

// ---- pictures with see-through parts ----------------------------------------------------------

struct Bmp {
    w: usize,
    h: usize,
    px: Vec<u8>,
    /// Where anything was painted, for the shadow.
    ink: Vec<u8>,
}

impl Bmp {
    fn new(w: usize, h: usize) -> Bmp {
        Bmp { w, h, px: vec![0; w * h * 4], ink: vec![0; w * h] }
    }

    /// Lay a colour through a coverage picture whose top left is at (ox, oy).
    fn paint(&mut self, cov: &[u8], cw: usize, ch: usize, ox: i64, oy: i64, color: [u8; 4]) {
        if color[3] == 0 {
            return;
        }
        for y in 0..ch as i64 {
            let dy = y + oy;
            if dy < 0 || dy >= self.h as i64 {
                continue;
            }
            for x in 0..cw as i64 {
                let c = cov[y as usize * cw + x as usize] as u32;
                if c == 0 {
                    continue;
                }
                let dx = x + ox;
                if dx < 0 || dx >= self.w as i64 {
                    continue;
                }
                let di = dy as usize * self.w + dx as usize;
                let ink = &mut self.ink[di];
                *ink = (*ink).max((c * color[3] as u32 / 255) as u8);
                over(&mut self.px[di * 4..di * 4 + 4], [color[0], color[1], color[2]], c * color[3] as u32 / 255);
            }
        }
    }

    fn paint_full(&mut self, cov: &[u8], color: [u8; 4]) {
        let (w, h) = (self.w, self.h);
        self.paint(cov, w, h, 0, 0, color);
    }

    fn rect(&mut self, x0: i64, y0: i64, x1: i64, y1: i64, color: [u8; 4]) {
        let (w, h) = ((x1 - x0).max(0) as usize, (y1 - y0).max(0) as usize);
        if w == 0 || h == 0 {
            return;
        }
        self.paint(&vec![255; w * h], w, h, x0, y0, color);
    }
}

/// Source-over of one colour with coverage `a` (0 to 255) onto a pixel that may itself be see-through.
fn over(dst: &mut [u8], c: [u8; 3], a: u32) {
    let da = dst[3] as u32;
    let oa = a + da * (255 - a) / 255;
    if oa == 0 {
        return;
    }
    for k in 0..3 {
        dst[k] = ((c[k] as u32 * a * 255 + dst[k] as u32 * da * (255 - a)) / (oa * 255)) as u8;
    }
    dst[3] = oa as u8;
}

/// Stack `top` over `base` (same size).
fn compose(base: &mut Bmp, top: &Bmp) {
    for (i, p) in top.px.chunks_exact(4).enumerate() {
        if p[3] > 0 {
            over(&mut base.px[i * 4..i * 4 + 4], [p[0], p[1], p[2]], p[3] as u32);
        }
    }
}

/// The soft shadow of everything painted, behind the picture itself.
fn with_shadow(body: Bmp, l: &GLayer, t: Tick, ks: f32) -> Bmp {
    if !l.flag("shadow") {
        return body;
    }
    let (dx, dy) = ((l.at("shadow_x", t) as f32 * ks).round() as i64, (l.at("shadow_y", t) as f32 * ks).round() as i64);
    let mut cov = vec![0u8; body.w * body.h];
    for y in 0..body.h as i64 {
        for x in 0..body.w as i64 {
            let (sx, sy) = (x - dx, y - dy);
            if sx >= 0 && sy >= 0 && sx < body.w as i64 && sy < body.h as i64 {
                cov[y as usize * body.w + x as usize] = body.ink[sy as usize * body.w + sx as usize];
            }
        }
    }
    raster::blur(&mut cov, body.w, body.h, l.at("shadow_blur", t) as f32 * ks);
    let mut c = rgba(&l.color("shadow_color"));
    c[3] = (c[3] as f32 * l.at("shadow_opacity", t) as f32 / 100.0) as u8;
    let mut out = Bmp::new(body.w, body.h);
    out.paint_full(&cov, c);
    compose(&mut out, &body);
    out
}

/// How much room around the content a layer's shadow, outline and box need.
fn margin(l: &GLayer, t: Tick, ks: f32, extra_stroke: f32) -> usize {
    let mut m = 2.0 + extra_stroke;
    if l.flag("background") {
        m += l.at("bg_padding", t) as f32 * ks;
    }
    if l.flag("stroke") {
        m += l.at("stroke_width", t) as f32 * ks;
    }
    if l.flag("shadow") {
        m += l.at("shadow_x", t).abs().max(l.at("shadow_y", t).abs()) as f32 * ks + l.at("shadow_blur", t) as f32 * ks * 1.6;
    }
    (m.ceil() as usize).min(800)
}

// ---- shapes ------------------------------------------------------------------------------------

fn shape_bitmap(l: &GLayer, t: Tick, w: f32, h: f32, ks: f32) -> Bmp {
    let m = margin(l, t, ks, 0.0);
    let (bw, bh) = ((w.ceil() as usize + m * 2).max(1), (h.ceil() as usize + m * 2).max(1));
    let (cx, cy) = (bw as f32 / 2.0, bh as f32 / 2.0);
    let outline: Poly = match l.kind.as_str() {
        "ellipse" => raster::ellipse(cx, cy, w / 2.0, h / 2.0),
        "polygon" | "path" if l.points.len() >= 3 => l.points.iter().map(|p| [cx + p[0] as f32 * w, cy + p[1] as f32 * h]).collect(),
        _ => raster::round_rect(cx, cy, w, h, l.at("corner_radius", t) as f32 * ks),
    };
    let mut body = Bmp::new(bw, bh);
    body.paint_full(&raster::fill(&[raster::positive(outline.clone())], bw, bh), rgba(&l.color("fill_color")));
    if l.flag("stroke") {
        let sw = (l.at("stroke_width", t) as f32 * ks).max(0.5);
        body.paint_full(&raster::fill(&raster::stroke(&outline, true, sw), bw, bh), rgba(&l.color("stroke_color")));
    }
    with_shadow(body, l, t, ks)
}

// ---- text --------------------------------------------------------------------------------------

struct Ch {
    c: char,
    px: f32,
    color: [u8; 4],
    font: Arc<Font>,
    /// Extra space after the letter, in pixels.
    track: f32,
    shift: f32,
    underline: bool,
    strike: bool,
    stroke: Option<(f32, [u8; 4])>,
}

fn style_chars(fonts: &mut Fonts, l: &GLayer, t: Tick, ks: f32) -> Vec<Ch> {
    let base_px = l.at("size", t) as f32 * ks;
    let stroke_on = l.flag("stroke");
    let mut out = vec![];
    for (i, c) in l.text("content").chars().enumerate() {
        let (mut family, mut style) = (l.text("font").to_string(), l.text("font_style").to_string());
        let (mut px, mut color) = (base_px, rgba(&l.color("fill_color")));
        let (mut track, mut shift) = (l.at("tracking", t) as f32, 0.0f32);
        let (mut bold, mut italic, mut underline, mut strike) = (false, false, false, false);
        let mut stroke = (stroke_on, l.at("stroke_width", t) as f32 * ks, rgba(&l.color("stroke_color")));
        let mut caps = "normal".to_string();
        for st in l.styles.iter().filter(|s| s.start <= i && i < s.end) {
            for (k, v) in &st.values {
                match (k.as_str(), v) {
                    ("font", v) => family = v.as_str().unwrap_or(&family).to_string(),
                    ("fontStyle", v) => style = v.as_str().unwrap_or(&style).to_string(),
                    ("size", v) => px = v.as_f64().map_or(px, |x| x as f32 * ks),
                    ("color", v) => color = v.as_str().map_or(color, rgba),
                    ("stroke", v) => stroke.0 = v.as_bool().unwrap_or(stroke.0),
                    ("strokeColor", v) => stroke.2 = v.as_str().map_or(stroke.2, rgba),
                    ("strokeWidth", v) => stroke.1 = v.as_f64().map_or(stroke.1, |x| x as f32 * ks),
                    ("bold", v) => bold = v.as_bool().unwrap_or(false),
                    ("italic", v) => italic = v.as_bool().unwrap_or(false),
                    ("underline", v) => underline = v.as_bool().unwrap_or(false),
                    ("strikethrough", v) => strike = v.as_bool().unwrap_or(false),
                    ("tracking", v) => track = v.as_f64().map_or(track, |x| x as f32),
                    ("baselineShift", v) => shift = v.as_f64().map_or(shift, |x| x as f32 * ks),
                    ("caps", v) => caps = v.as_str().unwrap_or("normal").to_string(),
                    _ => {}
                }
            }
        }
        if bold && !style.to_lowercase().contains("bold") {
            style = format!("{style} Bold");
        }
        if italic && !style.to_lowercase().contains("italic") {
            style = format!("{style} Italic");
        }
        let mut ch = c;
        match caps.as_str() {
            "all caps" => ch = c.to_uppercase().next().unwrap_or(c),
            "small caps" if c.is_lowercase() => {
                ch = c.to_uppercase().next().unwrap_or(c);
                px *= 0.8;
            }
            _ => {}
        }
        let Some(font) = fonts.get(&family, &style) else { continue };
        out.push(Ch { c: ch, px: px.max(2.0), color, font, track: track / 1000.0 * px, shift, underline, strike, stroke: stroke.0.then_some((stroke.1.min(40.0), stroke.2)) });
    }
    out
}

/// Grow glyph coverage outwards by `r` pixels.
fn dilate(src: &[u8], w: usize, h: usize, r: usize) -> (Vec<u8>, usize, usize) {
    let (nw, nh) = (w + 2 * r, h + 2 * r);
    let mut out = vec![0u8; nw * nh];
    let ri = r as i64;
    let disk: Vec<(i64, i64)> = (-ri..=ri).flat_map(|dy| (-ri..=ri).map(move |dx| (dx, dy))).filter(|(dx, dy)| dx * dx + dy * dy <= ri * ri).collect();
    for y in 0..h {
        for x in 0..w {
            let a = src[y * w + x];
            if a < 8 {
                continue;
            }
            for (dx, dy) in &disk {
                let i = (y as i64 + ri + dy) as usize * nw + (x as i64 + ri + dx) as usize;
                out[i] = out[i].max(a);
            }
        }
    }
    (out, nw, nh)
}

struct Line {
    chars: Vec<usize>,
    width: f32,
    ascent: f32,
    step: f32,
}

fn layout(chars: &[Ch], l: &GLayer, t: Tick, ks: f32, box_w: f32) -> Vec<Line> {
    let adv = |i: usize| chars[i].font.advance(chars[i].c, chars[i].px) + chars[i].track;
    let mut lines: Vec<Vec<usize>> = vec![];
    if l.flag("vertical") {
        lines = (0..chars.len()).filter(|i| chars[*i].c != '\n').map(|i| vec![i]).collect();
    } else {
        let (mut cur, mut sum, mut last_space): (Vec<usize>, f32, Option<usize>) = (vec![], 0.0, None);
        for i in 0..chars.len() {
            if chars[i].c == '\n' {
                lines.push(std::mem::take(&mut cur));
                sum = 0.0;
                last_space = None;
                continue;
            }
            if box_w > 0.0 && sum + adv(i) > box_w && !cur.is_empty() && chars[i].c != ' ' {
                if let Some(sp) = last_space {
                    let rest = cur.split_off(sp + 1);
                    lines.push(std::mem::take(&mut cur));
                    sum = rest.iter().map(|j| adv(*j)).sum();
                    cur = rest;
                } else {
                    lines.push(std::mem::take(&mut cur));
                    sum = 0.0;
                }
                last_space = None;
            }
            cur.push(i);
            sum += adv(i);
            if chars[i].c == ' ' {
                last_space = Some(cur.len() - 1);
            }
        }
        lines.push(cur);
    }
    let leading = l.at("leading", t) as f32 * ks;
    lines.into_iter().map(|c| {
        let used: Vec<usize> = { let mut u = c.clone(); while u.last().map_or(false, |j| chars[*j].c == ' ') { u.pop(); } u };
        let width = used.iter().map(|j| adv(*j)).sum::<f32>();
        let px = c.iter().map(|j| chars[*j].px).fold(0.0, f32::max).max(l.at("size", t) as f32 * ks * if c.is_empty() { 1.0 } else { 0.0 });
        let ascent = c.iter().map(|j| chars[*j].font.ascent(chars[*j].px)).fold(0.0, f32::max);
        Line { chars: c, width, ascent: if ascent > 0.0 { ascent } else { px * 0.8 }, step: px * 1.2 + leading }
    }).collect()
}

fn text_bitmap(fonts: &mut Fonts, l: &GLayer, t: Tick, ks: f32) -> Option<Bmp> {
    let chars = style_chars(fonts, l, t, ks);
    if chars.is_empty() {
        return None;
    }
    let box_w = l.at("width", t) as f32 * ks;
    let lines = layout(&chars, l, t, ks, box_w);
    let natural_w = lines.iter().map(|x| x.width).fold(0.0, f32::max);
    let lw = if box_w > 0.0 { box_w } else if l.flag("vertical") { chars.iter().map(|c| c.px).fold(0.0, f32::max) } else { natural_w };
    let leading = l.at("leading", t) as f32 * ks;
    let natural_h = lines.iter().map(|x| x.step).sum::<f32>() - leading;
    let lh = if l.at("height", t) > 0.0 { l.at("height", t) as f32 * ks } else { natural_h };
    let max_stroke = chars.iter().filter_map(|c| c.stroke.map(|s| s.0)).fold(0.0, f32::max);
    let m = margin(l, t, ks, max_stroke);
    let (bw, bh) = ((lw.ceil() as usize + 2 * m).max(1), (lh.ceil() as usize + 2 * m).max(1));
    let mut body = Bmp::new(bw, bh);
    let (ox, oy) = (m as f32, m as f32);
    if l.flag("background") {
        let pad = (l.at("bg_padding", t) as f32 * ks).round();
        let r = l.at("corner_radius", t) as f32 * ks;
        let (w, h) = ((lw + 2.0 * pad).max(1.0), (lh + 2.0 * pad).max(1.0));
        let poly = raster::round_rect(ox + lw / 2.0, oy + lh / 2.0, w, h, r);
        body.paint_full(&raster::fill(&[raster::positive(poly)], bw, bh), rgba(&l.color("bg_color")));
    }
    let align = match l.text("align") { "left" => 0.0, "right" => 1.0, _ => 0.5 };
    let vertical = l.flag("vertical");
    // Place every letter: strokes first (so no outline covers a neighbour's face), then faces, then lines.
    struct Put { i: usize, x: f32, base: f32 }
    let mut puts = vec![];
    let mut top = 0.0;
    for line in &lines {
        let mut pen = ox + (lw - line.width) * if vertical { 0.5 } else { align };
        let base = oy + top + line.ascent;
        for &i in &line.chars {
            puts.push(Put { i, x: pen, base });
            pen += chars[i].font.advance(chars[i].c, chars[i].px) + chars[i].track;
        }
        top += line.step;
    }
    for p in &puts {
        let ch = &chars[p.i];
        let Some((sw, color)) = ch.stroke else { continue };
        let g = ch.font.glyph(ch.c, ch.px);
        if g.w == 0 || g.h == 0 {
            continue;
        }
        let r = sw.round().max(1.0) as usize;
        let (cov, cw, chh) = dilate(&g.cover, g.w, g.h, r);
        let (gx, gy) = ((p.x + g.xmin as f32).round() as i64 - r as i64, (p.base - ch.shift - g.h as f32 - g.ymin as f32).round() as i64 - r as i64);
        body.paint(&cov, cw, chh, gx, gy, color);
    }
    for p in &puts {
        let ch = &chars[p.i];
        let g = ch.font.glyph(ch.c, ch.px);
        let (gx, gy) = ((p.x + g.xmin as f32).round() as i64, (p.base - ch.shift - g.h as f32 - g.ymin as f32).round() as i64);
        if g.w > 0 && g.h > 0 {
            body.paint(&g.cover, g.w, g.h, gx, gy, ch.color);
        }
        let (x0, x1) = (p.x.round() as i64, (p.x + ch.font.advance(ch.c, ch.px) + ch.track).round() as i64);
        let thick = (ch.px * 0.06).round().max(1.0) as i64;
        if ch.underline {
            let y = (p.base - ch.shift + ch.px * 0.12).round() as i64;
            body.rect(x0, y, x1, y + thick, ch.color);
        }
        if ch.strike {
            let y = (p.base - ch.shift - ch.px * 0.3).round() as i64;
            body.rect(x0, y, x1, y + thick, ch.color);
        }
    }
    Some(with_shadow(body, l, t, ks))
}

// ---- a whole graphic --------------------------------------------------------------------------

/// Draw every layer of a graphic clip, as it looks at time `t`, onto a see-through canvas.
pub fn draw_graphic(fonts: &mut Fonts, project: &Project, c: &Clip, t: Tick, canvas: &mut Canvas) {
    let Some(g) = &c.graphic else { return };
    let (sw, sh) = (project.seq.width as f64, project.seq.height as f64);
    let kf = canvas.w as f32 / sw as f32;
    let t_in = (t - c.start).max(0);
    let ta = author_time(g, t_in, c.dur);
    let rects = resolve(g, sw, sh, ta);
    let (ox, oy) = roll_offset(g, t_in, c.dur, sw, sh, content_bounds(g, &rects));
    for (l, r) in g.layers.iter().zip(&rects) {
        if !l.flag("visible") {
            continue;
        }
        let opacity = (l.at("opacity", ta) / 100.0) as f32;
        let ks = (l.at("scale", ta) / 100.0) as f32 * kf;
        let bmp = match l.kind.as_str() {
            "text" => text_bitmap(fonts, l, ta, ks),
            "rectangle" | "ellipse" | "polygon" | "path" => Some(shape_bitmap(l, ta, (r.w as f32 * kf).max(1.0), (r.h as f32 * kf).max(1.0), ks)),
            _ => None,
        };
        let Some(b) = bmp else { continue };
        let (mut cx, mut cy) = (((r.cx + ox) as f32) * kf, ((r.cy + oy) as f32) * kf);
        let rotation = l.at("rotation", ta) as f32;
        if rotation.rem_euclid(360.0) == 0.0 {
            // Whole pixels keep letters crisp.
            cx = (cx - b.w as f32 / 2.0).round() + b.w as f32 / 2.0;
            cy = (cy - b.h as f32 / 2.0).round() + b.h as f32 / 2.0;
        }
        canvas.draw(&Layer { pixels: &b.px, w: b.w as u32, h: b.h as u32, cx, cy, sx: 1.0, sy: 1.0, rotation, opacity, opaque: false });
    }
}

// ---- masks -------------------------------------------------------------------------------------

/// The outline of a mask in pixels of a `w` x `h` picture, with its curves flattened.
fn outline(m: &Mask, src_t: Tick, w: f32, h: f32, px_scale: f32) -> Poly {
    let (tx, ty) = offset_at(m, src_t);
    let n = m.vertices.len();
    let at = |p: [f64; 2]| [(p[0] + tx) as f32 * w, (p[1] + ty) as f32 * h];
    let mut out: Poly = vec![];
    for i in 0..n {
        let (a, b) = (&m.vertices[i], &m.vertices[(i + 1) % n]);
        let curved = a.handle_out != [0.0, 0.0] || b.handle_in != [0.0, 0.0];
        out.push(at(a.p));
        if curved {
            let (p0, p1) = (at(a.p), at(b.p));
            let c1 = at([a.p[0] + a.handle_out[0], a.p[1] + a.handle_out[1]]);
            let c2 = at([b.p[0] + b.handle_in[0], b.p[1] + b.handle_in[1]]);
            let steps = ((((p1[0] - p0[0]).abs() + (p1[1] - p0[1]).abs()) / 8.0).ceil() as usize).clamp(6, 64);
            for s in 1..steps {
                let u = s as f32 / steps as f32;
                let v = 1.0 - u;
                out.push([v * v * v * p0[0] + 3.0 * v * v * u * c1[0] + 3.0 * v * u * u * c2[0] + u * u * u * p1[0], v * v * v * p0[1] + 3.0 * v * v * u * c1[1] + 3.0 * v * u * u * c2[1] + u * u * u * p1[1]]);
            }
        }
    }
    if m.expansion != 0.0 {
        out = raster::offset(&out, m.expansion as f32 * px_scale);
    }
    out
}

/// How much of a `w` x `h` picture these masks let through, 0 to 255. `px_scale` turns the soft edge and growth
/// (given in sequence pixels) into pixels of this picture.
pub fn mask_coverage(masks: &[&Mask], src_t: Tick, w: usize, h: usize, px_scale: f32) -> Vec<u8> {
    let list: Vec<MaskIn> = masks.iter().map(|m| MaskIn {
        poly: outline(m, src_t, w as f32, h as f32, px_scale),
        inverted: m.inverted,
        mode: m.mode.clone(),
        feather: m.feather as f32 * px_scale,
        opacity: (m.opacity / 100.0) as f32,
    }).collect();
    raster::combine(&list, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::Picture;
    use lara_core::time::secs;
    use lara_core::Session;
    use serde_json::{json, Value};

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.run(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    fn px(frame: &[u8], w: usize, x: usize, y: usize) -> [u8; 3] {
        let i = (y * w + x) * 4;
        [frame[i], frame[i + 1], frame[i + 2]]
    }

    /// A white full-picture graphic and its clip id.
    fn white() -> (Session, u64) {
        let mut s = Session::new("g");
        let c = run(&mut s, "graphics.new-rectangle", json!({"position": [960, 540], "size": [1920, 1080], "seconds": 4, "time": 0}))["clip"].as_u64().unwrap();
        run(&mut s, "graphics.set", json!({"clip": c, "layer": 0, "props": {"fill": "#FFFFFF"}}));
        (s, c)
    }

    #[test]
    fn shapes_land_where_the_engine_put_them_at_any_preview_size() {
        let mut s = Session::new("g");
        let c = run(&mut s, "graphics.new-rectangle", json!({"position": [960, 540], "size": [400, 200], "seconds": 4, "time": 0}))["clip"].as_u64().unwrap();
        run(&mut s, "graphics.set", json!({"clip": c, "layer": 0, "props": {"fill": "#FF0000"}}));
        for (w, h) in [(960usize, 540usize), (480, 270)] {
            let mut pic = Picture::new(w as u32, h as u32);
            let f = pic.frame(&s.project, secs(1.0)).to_vec();
            assert_eq!(px(&f, w, w / 2, h / 2), [255, 0, 0]);
            let edge = w / 2 + 200 * w / 1920;
            assert_eq!(px(&f, w, edge - 3, h / 2), [255, 0, 0], "inside, 200 px from the middle");
            assert_eq!(px(&f, w, edge + 3, h / 2), [0, 0, 0], "just outside");
            assert_eq!(px(&f, w, 5, 5), [0, 0, 0]);
        }
    }

    #[test]
    fn a_title_is_drawn_around_its_centre_and_boxes_wrap() {
        if Font::system().is_none() {
            return;
        }
        let mut s = Session::new("g");
        let c = run(&mut s, "graphics.new-text", json!({"text": "HELLO", "position": [960, 540], "size": 200, "seconds": 4, "time": 0}))["clip"].as_u64().unwrap();
        let (w, h) = (960usize, 540usize);
        let bounds = |s: &Session| {
            let mut pic = Picture::new(w as u32, h as u32);
            let f = pic.frame(&s.project, secs(1.0)).to_vec();
            let (mut x0, mut x1, mut y0, mut y1) = (w, 0, h, 0);
            for y in 0..h {
                for x in 0..w {
                    if px(&f, w, x, y)[0] > 128 {
                        (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
                    }
                }
            }
            (x0, x1, y0, y1)
        };
        let (x0, x1, y0, y1) = bounds(&s);
        assert!(x1 > x0 + 100 && y1 > y0 + 30, "{x0} {x1} {y0} {y1}");
        assert!(((x0 + x1) as i64 / 2 - 480).abs() < 12, "centred across: {x0}..{x1}");
        assert!(((y0 + y1) as i64 / 2 - 270).abs() < 40, "centred down: {y0}..{y1}");
        // The same words in a narrow box wrap onto more lines, so the picture gets taller than it is wide.
        run(&mut s, "graphics.set-text", json!({"clip": c, "layer": 0, "text": "HELLO WORLD AGAIN"}));
        run(&mut s, "graphics.set", json!({"clip": c, "layer": 0, "props": {"width": 500, "size": 150}}));
        let (a, b, d, e) = bounds(&s);
        assert!(e - d > b - a, "wrapped text is taller than wide: {a}..{b} {d}..{e}");
    }

    #[test]
    fn a_mask_shows_only_its_inside_and_inversion_flips_it() {
        let (mut s, c) = white();
        run(&mut s, "mask.add", json!({"clip": c, "shape": "rectangle", "position": [0.5, 0.5], "size": [0.5, 0.5]}));
        let (w, h) = (400usize, 225usize);
        let mut pic = Picture::new(w as u32, h as u32);
        let f = pic.frame(&s.project, secs(1.0)).to_vec();
        assert_eq!(px(&f, w, w / 2, h / 2), [255, 255, 255]);
        assert_eq!(px(&f, w, 10, 10), [0, 0, 0]);
        run(&mut s, "mask.set", json!({"clip": c, "mask": 0, "inverted": true}));
        let f = pic.frame(&s.project, secs(1.0)).to_vec();
        assert_eq!(px(&f, w, w / 2, h / 2), [0, 0, 0]);
        assert_eq!(px(&f, w, 10, 10), [255, 255, 255]);
        // A soft edge gives in-between values right at the outline.
        run(&mut s, "mask.set", json!({"clip": c, "mask": 0, "inverted": false, "feather": 60}));
        let f = pic.frame(&s.project, secs(1.0)).to_vec();
        let edge = px(&f, w, w / 4, h / 2)[0];
        assert!(edge > 40 && edge < 215, "edge is half-covered: {edge}");
    }

    #[test]
    fn an_effect_limited_to_a_mask_changes_only_the_inside() {
        let (mut s, c) = white();
        run(&mut s, "effect.add", json!({"clips": [c], "kind": "invert"}));
        run(&mut s, "mask.add", json!({"clip": c, "shape": "ellipse", "position": [0.5, 0.5], "size": [0.4, 0.6], "effect": 0}));
        let (w, h) = (400usize, 225usize);
        let mut pic = Picture::new(w as u32, h as u32);
        let f = pic.frame(&s.project, secs(1.0)).to_vec();
        assert_eq!(px(&f, w, w / 2, h / 2), [0, 0, 0], "inverted inside");
        assert_eq!(px(&f, w, 10, 10), [255, 255, 255], "untouched outside");
    }

    #[test]
    fn credits_scroll_through_the_picture() {
        if Font::system().is_none() {
            return;
        }
        let mut s = Session::new("g");
        let c = run(&mut s, "graphics.pack.apply", json!({"template": "Credits roll"}))["clip"].as_u64().unwrap();
        let lit = |s: &Session, t: f64| {
            let mut pic = Picture::new(480, 270);
            let f = pic.frame(&s.project, secs(t)).to_vec();
            f.chunks_exact(4).filter(|p| p[0] > 128).count()
        };
        assert_eq!(lit(&s, 0.0), 0, "starts below the picture");
        assert!(lit(&s, 6.0) > 300, "in view half way");
        assert!(lit(&s, 11.99) < 60, "almost gone at the end");
        run(&mut s, "graphics.set-roll", json!({"clip": c, "mode": "off"}));
        assert!(lit(&s, 0.0) > 300, "no roll: it just sits there");
    }

    #[test]
    fn styled_letters_draw_in_their_own_colour() {
        if Font::system().is_none() {
            return;
        }
        let mut s = Session::new("g");
        let c = run(&mut s, "graphics.new-text", json!({"text": "AB", "position": [960, 540], "size": 300, "seconds": 4, "time": 0}))["clip"].as_u64().unwrap();
        run(&mut s, "graphics.set", json!({"clip": c, "layer": 0, "props": {"fill": "#FFFFFF"}}));
        run(&mut s, "graphics.set-char-style", json!({"clip": c, "layer": 0, "start": 1, "end": 2, "style": {"color": "#FF0000"}}));
        let (w, h) = (960usize, 540usize);
        let mut pic = Picture::new(w as u32, h as u32);
        let f = pic.frame(&s.project, secs(1.0)).to_vec();
        let (mut reds, mut whites, mut rx, mut wx) = (0usize, 0usize, 0usize, 0usize);
        for y in 0..h {
            for x in 0..w {
                let p = px(&f, w, x, y);
                if p[0] > 200 && p[1] < 60 {
                    reds += 1;
                    rx += x;
                } else if p[0] > 200 && p[1] > 200 && p[2] > 200 {
                    whites += 1;
                    wx += x;
                }
            }
        }
        assert!(reds > 500 && whites > 500, "red {reds} white {whites}");
        assert!(rx / reds > wx / whites, "the red letter is the right-hand one");
    }
}
