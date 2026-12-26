//! Builds the picture for one moment on the timeline.

use crate::ffmpeg::{self, FrameReader};
use crate::graphic::{self, rgba, Fonts};
use lara_core::model::{CaptionStyle, Clip, Id, Media, MediaKind, Project, Sequence, Track, TrackKind, Transition};
use lara_core::time::{secs, to_secs, Tick};
use lara_render::{apply_effect_with, EffectCtx, apply_grade, blend_transition, convert_space, parse_color, Bitmap, Canvas, Font, GradeCtx, Img, Layer, Lut};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// How many frames an unused video reader is kept before it is closed.
const KEEP: u64 = 90;

pub struct Picture {
    canvas: Canvas,
    font: Option<Font>,
    readers: HashMap<Id, (FrameReader, u64)>,
    /// Recent pictures of clips that have an Echo effect: (frame number in the file, picture).
    history: HashMap<Id, VecDeque<(i64, Vec<u8>)>>,
    stills: HashMap<(Id, u32, u32), Option<Vec<u8>>>,
    texts: HashMap<(String, u32, [u8; 3]), Bitmap>,
    luts: HashMap<String, Option<Arc<Lut>>>,
    fonts: Fonts,
    /// Whether each file is there: (yes or no, picture number when last looked).
    present: HashMap<Id, (bool, u64)>,
    /// Play small stand-in files where there are any (the preview does; exports never).
    pub use_proxies: bool,
    /// Draw the captions into the picture (on for the preview; an export can turn it off).
    pub captions: bool,
    /// Play rendered files where a good one covers the moment (the preview does; exports and renders never).
    pub use_render_cache: bool,
    cache_readers: HashMap<Id, (FrameReader, u64)>,
    count: u64,
}

/// A colour table by its name ("lib:<id>" or "builtin:<id>"), kept once loaded.
pub fn find_lut(cache: &mut HashMap<String, Option<Arc<Lut>>>, project: &Project, spec: &str) -> Option<Arc<Lut>> {
    cache
        .entry(spec.to_string())
        .or_insert_with(|| {
            let entry = match spec.split_once(':') {
                Some(("builtin", id)) => lara_core::grade::builtin_lut(id),
                Some(("lib", id)) => project.luts.iter().find(|l| l.id == id).cloned(),
                _ => None,
            }?;
            Some(Arc::new(Lut { size: entry.size, data: entry.data }))
        })
        .clone()
}

/// The colour controls of a clip as the picture maker reads them.
pub fn grade_of<'a>(g: &'a lara_core::model::Grade) -> (impl Fn(&str) -> f64 + 'a, impl Fn(&str) -> bool + 'a, impl Fn(&str) -> Vec<[f64; 2]> + 'a) {
    (move |k: &str| g.value(k), move |s: &str| g.on(s), move |n: &str| g.curves.get(n).cloned().unwrap_or_default())
}

/// Mix an earlier picture into the current one, `k` strong, by one of the echo ways of combining (0 add, 1 screen, 2 lightest, 3 darkest, 4 behind, 5 in front, 6 blend).
fn echo_mix(base: &mut [u8], echo: &[u8], k: f32, op: i32) {
    let f = |v: u8| v as f32 / 255.0;
    let u = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    for (q, e) in base.chunks_exact_mut(4).zip(echo.chunks_exact(4)) {
        let (ba, ea) = (f(q[3]), f(e[3]) * k);
        match op {
            0 | 1 | 2 | 3 => {
                for c in 0..3 {
                    let (b, x) = (f(q[c]), f(e[c]) * k);
                    q[c] = u(match op { 0 => b + x, 1 => 1.0 - (1.0 - b) * (1.0 - x), 2 => b.max(x), _ => b + (b.min(f(e[c])) - b) * k });
                }
                q[3] = u(ba.max(ea));
            }
            6 => {
                for c in 0..4 {
                    q[c] = u(f(q[c]) * (1.0 - k) + f(e[c]) * k);
                }
            }
            _ => {
                // Behind (4) or in front (5): ordinary layering with the echo made fainter.
                let cur = [q[0], q[1], q[2], q[3]];
                let (top, bot, ta, bta) = if op == 5 { (&e[..4], &cur[..], ea, ba) } else { (&cur[..], &e[..4], ba, ea) };
                let oa = ta + bta * (1.0 - ta);
                if oa > 0.0 {
                    let mut o = [0u8; 4];
                    for c in 0..3 {
                        o[c] = u((f(top[c]) * ta + f(bot[c]) * bta * (1.0 - ta)) / oa);
                    }
                    o[3] = u(oa);
                    q.copy_from_slice(&o);
                }
            }
        }
    }
}

/// Colour space and grade, which come before any effect.
fn colour(luts: &mut HashMap<String, Option<Arc<Lut>>>, project: &Project, c: &Clip, space: &str, convert: bool, img: &mut Img) {
    if convert {
        convert_space(img, space, &project.working_space);
    }
    if let Some(g) = c.grade.as_ref().filter(|g| !g.is_plain()) {
        if let Some(l) = g.input_lut.as_deref().and_then(|s| find_lut(luts, project, s)) {
            l.apply(img, 1.0);
        }
        let (value, on, curve) = grade_of(g);
        apply_grade(img, &GradeCtx { value: &value, on: &on, curve: &curve });
        if let Some(l) = g.look.as_deref().and_then(|s| find_lut(luts, project, s)) {
            l.apply(img, (g.look_amount / 100.0) as f32);
        }
    }
}

/// Run a list of effects on a picture, one after another. Returns whether any made parts see-through.
fn run_effects(list: &[&lara_core::model::Effect], c: &Clip, t: Tick, base: &EffectCtx, img: &mut Img, w: u32, h: u32, px_scale: f32) -> bool {
    let mut alpha = false;
    let src = c.look_time(t);
    let masks_for = |effect: Option<u64>| -> Vec<&lara_core::model::Mask> { c.masks.iter().filter(|m| m.effect == effect).collect() };
    for e in list {
        let get = |name: &str| e.value(name, src);
        let ctx = EffectCtx { text: &e.text, track: e.track.as_ref().map(|k| (&k.values[..], k.start, k.rate)), ..*base };
        let limit = masks_for(Some(e.id));
        if limit.is_empty() {
            let out = apply_effect_with(&e.kind, &get, img, ctx.clip_secs, &ctx);
            alpha |= out.alpha;
            continue;
        }
        // An effect limited to a mask: apply it to a copy, then bring the copy in only where the mask is.
        let mut copy = img.px.to_vec();
        let mut cimg = Img { w: w as usize, h: h as usize, px: &mut copy };
        let out = apply_effect_with(&e.kind, &get, &mut cimg, ctx.clip_secs, &ctx);
        alpha |= out.alpha;
        let cov = graphic::mask_coverage(&limit, src, w as usize, h as usize, px_scale);
        for (i, k) in cov.iter().enumerate() {
            let k = *k as u32;
            for ch in 0..4 {
                let (a, b) = (img.px[i * 4 + ch] as u32, copy[i * 4 + ch] as u32);
                img.px[i * 4 + ch] = ((a * (255 - k) + b * k + 127) / 255) as u8;
            }
        }
    }
    alpha
}

/// Everything that changes a clip's picture before it is placed: colour space, colour tables, grade, effects.
/// `echo` holds the earlier pictures of the clip that an Echo effect mixes in, nearest first.
/// Returns None when none of it applies, so the original can be used as it is.
fn finish(luts: &mut HashMap<String, Option<Arc<Lut>>>, font: Option<&Font>, project: &Project, seq_fps: f64, c: &Clip, space: &str, t: Tick, pixels: &[u8], w: u32, h: u32, px_scale: f32, echo: &[Vec<u8>]) -> Option<(Vec<u8>, bool)> {
    let graded = c.grade.as_ref().filter(|g| !g.is_plain());
    let convert = space != project.working_space && lara_render::find_space(space).is_some();
    let list: Vec<&lara_core::model::Effect> = c.effects.iter().filter(|e| e.enabled).collect();
    if graded.is_none() && !convert && list.is_empty() && c.masks.is_empty() {
        return None;
    }
    let src = c.look_time(t);
    let (media_name, media_start) = c
        .media
        .and_then(|m| project.media.iter().find(|x| x.id == m))
        .map(|m| (m.path.rsplit(['/', '\\']).next().unwrap_or("").to_string(), m.start.unwrap_or(0.0)))
        .unwrap_or_default();
    let ctx = EffectCtx {
        text: "",
        clip_name: &c.name,
        file_name: &media_name,
        source_secs: media_start + to_secs(src),
        clip_secs: to_secs(t - c.start),
        timeline_secs: to_secs(t),
        fps: seq_fps,
        font,
        file_secs: to_secs(src),
        track: None,
    };
    let mut px = pixels.to_vec();
    let mut alpha = false;
    let echo_at = list.iter().position(|e| e.kind == "echo");
    let (before, after): (&[&lara_core::model::Effect], &[&lara_core::model::Effect]) = match echo_at {
        Some(i) => (&list[..i], &list[i + 1..]),
        None => (&list[..], &[]),
    };
    {
        let mut img = Img { w: w as usize, h: h as usize, px: &mut px };
        colour(luts, project, c, space, convert, &mut img);
        alpha |= run_effects(before, c, t, &ctx, &mut img, w, h, px_scale);
    }
    if let (Some(i), false) = (echo_at, echo.is_empty()) {
        let e = list[i];
        let (start, decay, op) = (e.value("start", src) as f32 / 100.0, e.value("decay", src) as f32 / 100.0, e.value("combine", src).round() as i32);
        let mut k = start;
        for frame in echo {
            let mut old = frame.clone();
            {
                let mut img = Img { w: w as usize, h: h as usize, px: &mut old };
                colour(luts, project, c, space, convert, &mut img);
                alpha |= run_effects(before, c, t, &ctx, &mut img, w, h, px_scale);
            }
            echo_mix(&mut px, &old, k.clamp(0.0, 1.0), op);
            k *= decay;
        }
    }
    {
        let mut img = Img { w: w as usize, h: h as usize, px: &mut px };
        alpha |= run_effects(after, c, t, &ctx, &mut img, w, h, px_scale);
        let whole: Vec<&lara_core::model::Mask> = c.masks.iter().filter(|m| m.effect.is_none()).collect();
        if !whole.is_empty() {
            let cov = graphic::mask_coverage(&whole, src, w as usize, h as usize, px_scale);
            for (i, k) in cov.iter().enumerate() {
                img.px[i * 4 + 3] = (img.px[i * 4 + 3] as u32 * *k as u32 / 255) as u8;
            }
            alpha = true;
        }
    }
    Some((px, alpha))
}

/// The time to show a clip's picture at: "choppy motion" holds each picture for a while.
fn shown_time(c: &Clip, t: Tick) -> Tick {
    match c.effects.iter().find(|e| e.enabled && e.kind == "choppy_motion") {
        Some(e) => {
            let fps = e.value("fps", c.src_time(t)).max(1.0);
            let step = secs(1.0 / fps).max(1);
            c.start + ((t - c.start) / step) * step
        }
        None => t,
    }
}

fn place<'a>(c: &Clip, t: Tick, size: (f32, f32), fade: f32, pixels: &'a [u8], w: u32, h: u32, scale: f32, opaque: bool) -> Layer<'a> {
    Layer {
        pixels,
        w,
        h,
        cx: size.0 / 2.0 + c.at("x", t) as f32 * size.0,
        cy: size.1 / 2.0 + c.at("y", t) as f32 * size.1,
        sx: scale * c.at("scale", t) as f32,
        sy: scale * c.at("scale", t) as f32,
        rotation: c.at("rotation", t) as f32,
        opacity: c.at("opacity", t) as f32 * fade,
        opaque,
    }
}

/// The change-over (if any) that is under way on a track at time `t`:
/// the clip before, the clip after, the start and end of the window, and the transition.
fn change_over(tr: &Track, t: Tick) -> Option<(Option<&Clip>, &Clip, Tick, Tick, &Transition)> {
    tr.clips.iter().enumerate().find_map(|(i, b)| {
        let x = b.transition.as_ref().filter(|_| b.enabled)?;
        let a = i.checked_sub(1).map(|j| &tr.clips[j]).filter(|a| a.end() == b.start && a.enabled);
        let (t0, t1) = if a.is_some() { (b.start - x.dur / 2, b.start + x.dur / 2) } else { (b.start, b.start + x.dur) };
        (t >= t0 && t < t1 && t1 > t0).then_some((a, b, t0, t1, x))
    })
}

/// Break text into lines no wider than `max` pixels, keeping the lines it already has.
fn wrap(font: &Font, text: &str, px: f32, max: f32) -> String {
    let mut out: Vec<String> = vec![];
    for line in text.lines() {
        let mut cur = String::new();
        for word in line.split_whitespace() {
            let next = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if !cur.is_empty() && font.width(&next, px) > max {
                out.push(std::mem::take(&mut cur));
                cur = word.to_string();
            } else {
                cur = next;
            }
        }
        out.push(cur);
    }
    out.join("\n")
}

/// The picture of one caption: its words, outline and box, ready to place.
fn caption_layer(font: &Font, text: &str, st: &CaptionStyle, frame_w: f32, frame_h: f32) -> Option<(Vec<u8>, u32, u32)> {
    if text.trim().is_empty() {
        return None;
    }
    let px = (st.size * frame_h as f64) as f32;
    let wrapped = wrap(font, text, px, frame_w * 0.9);
    let align = match st.align.as_str() { "left" => 0.0, "right" => 1.0, _ => 0.5 };
    let color = rgba(&st.color);
    let body = font.draw_aligned(&wrapped, px, [color[0], color[1], color[2]], align, st.line_spacing as f32);
    let t = (st.outline * px as f64).round().max(0.0) as i64;
    let pad = (px * 0.35) as i64 + t;
    let (w, h) = (body.w as i64 + pad * 2, body.h as i64 + pad * 2);
    let mut out = vec![0u8; (w * h * 4) as usize];
    if st.background {
        let bg = rgba(&st.background_color);
        for p in out.chunks_exact_mut(4) {
            p.copy_from_slice(&bg);
        }
    }
    let over = |out: &mut [u8], i: usize, c: [u8; 3], a: u32| {
        if a == 0 {
            return;
        }
        let da = out[i + 3] as u32;
        let oa = a + da * (255 - a) / 255;
        for k in 0..3 {
            out[i + k] = if oa == 0 { 0 } else { ((c[k] as u32 * a + out[i + k] as u32 * da * (255 - a) / 255) / oa) as u8 };
        }
        out[i + 3] = oa as u8;
    };
    if t > 0 {
        let oc = rgba(&st.outline_color);
        for y in 0..body.h as i64 {
            for x in 0..body.w as i64 {
                let a = body.pixels[((y * body.w as i64 + x) * 4 + 3) as usize] as u32;
                if a < 8 {
                    continue;
                }
                for dy in -t..=t {
                    for dx in -t..=t {
                        if dx * dx + dy * dy <= t * t {
                            let (ox, oy) = (x + dx + pad, y + dy + pad);
                            over(&mut out, ((oy * w + ox) * 4) as usize, [oc[0], oc[1], oc[2]], a * oc[3] as u32 / 255);
                        }
                    }
                }
            }
        }
    }
    for y in 0..body.h as i64 {
        for x in 0..body.w as i64 {
            let j = ((y * body.w as i64 + x) * 4) as usize;
            let a = body.pixels[j + 3] as u32 * color[3] as u32 / 255;
            over(&mut out, (((y + pad) * w + x + pad) * 4) as usize, [body.pixels[j], body.pixels[j + 1], body.pixels[j + 2]], a);
        }
    }
    Some((out, w as u32, h as u32))
}

/// A grey picture saying the file is not there.
fn offline_slate(font: Option<&Font>, name: &str, w: u32, h: u32, on_purpose: bool) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let mut px = vec![0u8; w * h * 4];
    for y in 0..h {
        let g = 34 + (y * 18 / h.max(1)) as u8;
        for x in 0..w {
            let i = (y * w + x) * 4;
            // Diagonal stripes, so it cannot be mistaken for a picture.
            let stripe = ((x + y) / 24) % 2 == 0;
            let v = if stripe { g } else { g.saturating_sub(8) };
            px[i..i + 4].copy_from_slice(&[v + 14, v, v, 255]);
        }
    }
    if let Some(f) = font {
        let big = f.draw(if on_purpose { "Media offline" } else { "Media not found" }, (h as f32 * 0.09).clamp(14.0, 90.0), [255, 120, 110]);
        let small = f.draw(name, (h as f32 * 0.045).clamp(10.0, 40.0), [220, 220, 220]);
        for (b, cy) in [(&big, h / 2 - h / 14), (&small, h / 2 + h / 14)] {
            let (ox, oy) = (w.saturating_sub(b.w as usize) / 2, cy.saturating_sub(b.h as usize / 2));
            for y in 0..b.h as usize {
                for x in 0..(b.w as usize).min(w) {
                    let a = b.pixels[(y * b.w as usize + x) * 4 + 3] as u32;
                    if a > 0 && oy + y < h && ox + x < w {
                        let i = ((oy + y) * w + ox + x) * 4;
                        for k in 0..3 {
                            px[i + k] = ((b.pixels[(y * b.w as usize + x) * 4 + k] as u32 * a + px[i + k] as u32 * (255 - a)) / 255) as u8;
                        }
                    }
                }
            }
        }
    }
    px
}

impl Picture {
    pub fn new(w: u32, h: u32) -> Picture {
        graphic::install();
        Picture {
            canvas: Canvas::new(w.max(2), h.max(2)),
            font: Font::system(),
            readers: HashMap::new(),
            history: HashMap::new(),
            stills: HashMap::new(),
            texts: HashMap::new(),
            luts: HashMap::new(),
            fonts: Fonts::default(),
            present: HashMap::new(),
            use_proxies: false,
            captions: true,
            use_render_cache: false,
            cache_readers: HashMap::new(),
            count: 0,
        }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.canvas.w, self.canvas.h)
    }

    /// The size a file is decoded at so that it just fits inside the frame.
    fn fitted(&self, m: &Media, size: (u32, u32)) -> (u32, u32) {
        let (cw, ch) = (size.0 as f64, size.1 as f64);
        let (mw, mh) = (m.width.max(1) as f64, m.height.max(1) as f64);
        let k = (cw / mw).min(ch / mh);
        (((mw * k).round() as u32).max(2), ((mh * k).round() as u32).max(2))
    }

    /// Draw one clip as it looks at time `t` onto `dst`.
    fn draw_clip(&mut self, project: &Project, seq: &Sequence, c: &Clip, t: Tick, dst: &mut Canvas) {
        let size = (dst.w as f32, dst.h as f32);
        let fps = seq.fps.as_f64();
        if c.multicam.is_some() {
            // Draw the stretch between cuts that is on air now.
            if let Some(piece) = lara_core::multicam::video_pieces(c, project).into_iter().find(|p| p.start <= t && t < p.end()) {
                self.draw_clip(project, seq, &piece, t, dst);
            }
            return;
        }
        let fade = c.fade_at(t) as f32;
        let scale_px = dst.w as f32 / seq.width.max(1) as f32;
        // A nested sequence: its own tracks drawn at the moment of it that this clip shows.
        if let Some(inner_id) = c.media.and_then(|m| project.media(m)).and_then(|m| m.seq) {
            let Some(inner) = project.sequence(inner_id) else { return };
            let k = (dst.w as f32 / inner.width.max(1) as f32).min(dst.h as f32 / inner.height.max(1) as f32);
            let (w, h) = (((inner.width as f32 * k).round() as u32).max(2), ((inner.height as f32 * k).round() as u32).max(2));
            let mut sub = Canvas::transparent(w, h);
            self.draw_tracks(project, inner, c.src_time(t), &mut sub);
            let inner_scale = w as f32 / inner.width.max(1) as f32;
            match finish(&mut self.luts, self.font.as_ref(), project, fps, c, &project.working_space, t, &sub.pixels, w, h, inner_scale, &[]) {
                Some((fx, _)) => dst.draw(&place(c, t, size, fade, &fx, w, h, 1.0, false)),
                None => dst.draw(&place(c, t, size, fade, &sub.pixels, w, h, 1.0, false)),
            }
            return;
        }
        if c.graphic.is_some() {
            let mut gc = Canvas::transparent(dst.w, dst.h);
            graphic::draw_graphic(&mut self.fonts, project, c, t, &mut gc);
            match finish(&mut self.luts, self.font.as_ref(), project, fps, c, &project.working_space, t, &gc.pixels, dst.w, dst.h, scale_px, &[]) {
                Some((fx, _)) => dst.draw(&place(c, t, size, fade, &fx, dst.w, dst.h, 1.0, false)),
                None => dst.draw(&place(c, t, size, fade, &gc.pixels, dst.w, dst.h, 1.0, false)),
            }
            return;
        }
        if let Some(body) = &c.text {
            let Some(font) = &self.font else { return };
            let px = (body.size * c.at("scale", t) * size.1 as f64).round().max(4.0) as u32;
            let key = (body.content.clone(), px, parse_color(&body.color));
            if self.texts.len() > 64 && !self.texts.contains_key(&key) {
                self.texts.clear();
            }
            let b = self.texts.entry(key).or_insert_with_key(|k| font.draw(&k.0, k.1 as f32, k.2));
            match finish(&mut self.luts, self.font.as_ref(), project, fps, c, &project.working_space, t, &b.pixels, b.w, b.h, scale_px, &[]) {
                Some((fx, _)) => dst.draw(&place(c, t, size, fade, &fx, b.w, b.h, 1.0, false)),
                None => dst.draw(&place(c, t, size, fade, &b.pixels, b.w, b.h, 1.0, false)),
            }
            return;
        }
        let Some(m) = c.media.and_then(|id| project.media(id)) else { return };
        match m.generated.as_deref() {
            // Nothing to show: the clip is only there for what sits on it.
            Some("transparent") => return,
            // An adjustment layer shows nothing itself: its effects change what the tracks below have made.
            Some("adjustment") => {
                let below = dst.pixels.clone();
                if let Some((fx, _)) = finish(&mut self.luts, self.font.as_ref(), project, fps, c, &project.working_space, t, &below, dst.w, dst.h, scale_px, &[]) {
                    let amount = (c.at("opacity", t) as f32 * fade).clamp(0.0, 1.0);
                    for (d, (a, b)) in dst.pixels.iter_mut().zip(below.iter().zip(fx.iter())) {
                        *d = (*a as f32 * (1.0 - amount) + *b as f32 * amount).round() as u8;
                    }
                }
                return;
            }
            _ => {}
        }
        let (w, h) = self.fitted(m, (dst.w, dst.h));
        // A file that is set aside, or not where it was, shows a slate instead.
        let now = self.count;
        let there = match self.present.get(&m.id) {
            Some((yes, at)) if now.saturating_sub(*at) < 45 => *yes,
            _ => {
                let yes = crate::files::stat(&m.path).is_some();
                self.present.insert(m.id, (yes, now));
                yes
            }
        };
        if m.offline || !there {
            let slate = offline_slate(self.font.as_ref(), &m.name, w, h, m.offline);
            dst.draw(&place(c, t, size, fade, &slate, w, h, 1.0, true));
            return;
        }
        // While proxies are on, a file that has one is read from it.
        let proxy = if self.use_proxies { m.proxy.as_ref().filter(|p| std::path::Path::new(p.as_str()).is_file()).cloned() } else { None };
        let path: &str = proxy.as_deref().unwrap_or(&m.path);
        if m.kind == MediaKind::Image {
            let pixels = self.stills.entry((m.id, w, h)).or_insert_with(|| ffmpeg::still(path, w, h).ok());
            if let Some(p) = pixels {
                match finish(&mut self.luts, self.font.as_ref(), project, fps, c, &m.color_space, t, p, w, h, scale_px, &[]) {
                    Some((fx, _)) => dst.draw(&place(c, t, size, fade, &fx, w, h, 1.0, false)),
                    None => dst.draw(&place(c, t, size, fade, p, w, h, 1.0, false)),
                }
            }
            return;
        }
        // Interlaced footage, and slow motion made by following the movement, need the file read through a filter.
        let mut filters: Vec<String> = vec![];
        if let Some(f) = c.field.as_ref().filter(|f| f.processing != "none") {
            let parity = if f.reverse { 1 } else { -1 };
            filters.push(format!("yadif=mode=0:parity={parity}"));
            if f.processing == "flickerRemoval" {
                filters.push("gblur=sigma=0.01:sigmaV=0.8:steps=1".into());
            }
        }
        let mut read_fps = fps;
        if c.interp == "opticalFlow" && c.hold.is_none() && c.speed.abs() < 0.999 && c.speed.abs() > 0.01 {
            read_fps = (fps / c.speed.abs()).clamp(fps, 240.0);
            filters.push(format!("minterpolate=fps={read_fps}:mi_mode=mci:mc_mode=aobmc:vsbmc=1"));
        }
        let filter = if filters.is_empty() { None } else { Some(filters.join(",")) };
        let fresh = self.readers.get(&c.id).map_or(true, |(r, _)| r.w != w || r.h != h || r.path() != path || r.filter() != filter.as_deref() || r.fps() != read_fps);
        if fresh {
            self.readers.insert(c.id, (FrameReader::with_filter(path, w, h, read_fps, filter.clone()), self.count));
        }
        let (reader, used) = self.readers.get_mut(&c.id).unwrap();
        *used = self.count;
        // Past the end of the file (a transition reaching beyond the clip) the last picture stays.
        let last = (to_secs(m.duration) - 1.0 / m.fps.as_f64()).max(0.0);
        let want = match (c.hold, c.remapped_src(t)) {
            (None, Some(r)) => to_secs(r).clamp(0.0, last),
            _ => to_secs(c.picture_time(shown_time(c, t))).clamp(0.0, last),
        };
        // Slow motion made of two pictures mixed, when asked for: the frames either side of the moment.
        let mixed: Option<Vec<u8>> = if c.interp == "frameBlending" && c.hold.is_none() && (c.speed - 1.0).abs() > 1e-9 {
            let f = m.fps.as_f64().max(1.0);
            let pos = want * f;
            let lo = pos.floor();
            let frac = (pos - lo) as f32;
            if frac > 0.02 && (lo + 1.0) / f <= last + 1e-9 {
                let a = reader.frame_at(lo / f).to_vec();
                let b = reader.frame_at((lo + 1.0) / f);
                Some(a.iter().zip(b.iter()).map(|(x, y)| (*x as f32 * (1.0 - frac) + *y as f32 * frac).round() as u8).collect())
            } else {
                None
            }
        } else {
            None
        };
        let pixels: &[u8] = match &mixed {
            Some(m) => m,
            None => reader.frame_at(want),
        };
        // Earlier pictures for an Echo effect.
        let mut echo_frames: Vec<Vec<u8>> = vec![];
        if let Some(e) = c.effects.iter().find(|e| e.enabled && e.kind == "echo") {
            let look = c.look_time(t);
            let n = e.value("echoes", look).round().clamp(1.0, 32.0) as i64;
            let fps_m = m.fps.as_f64().max(1.0);
            let step = ((e.value("echo_time", look).max(0.01) * c.speed.abs().max(0.01) * fps_m).round() as i64).max(1);
            let idx = (want * fps_m).round() as i64;
            let need: Vec<i64> = (1..=n).map(|j| (idx - j * step).max(0)).collect();
            let hist = self.history.entry(c.id).or_default();
            if need.iter().any(|i| !hist.iter().any(|(k, _)| k == i)) {
                // A jump, or the start of playing: read the stretch before this picture in one go.
                hist.clear();
                let mut wanted: Vec<i64> = if idx - need.iter().copied().min().unwrap_or(idx) <= 64 { (need.iter().copied().min().unwrap_or(idx)..idx).collect() } else { need.clone() };
                wanted.sort_unstable();
                wanted.dedup();
                let mut r = FrameReader::new(path, w, h, fps);
                for i in wanted {
                    let frame = r.frame_at(i as f64 / fps_m).to_vec();
                    hist.push_back((i, frame));
                }
            }
            if hist.back().map_or(true, |(k, _)| *k != idx) {
                hist.push_back((idx, pixels.to_vec()));
            }
            let oldest = idx - n * step - 2;
            while hist.len() > 80 || hist.front().map_or(false, |(k, _)| *k < oldest && hist.len() > 1) {
                hist.pop_front();
            }
            echo_frames = need.iter().filter_map(|i| hist.iter().find(|(k, _)| k == i).map(|(_, f)| f.clone())).collect();
        }
        // A file can be see-through by itself (a ProRes 4444 or WebM overlay): then what is below must show.
        let see_through = pixels.chunks_exact(4).step_by(5).any(|p| p[3] < 255);
        match finish(&mut self.luts, self.font.as_ref(), project, fps, c, &m.color_space, t, pixels, w, h, scale_px, &echo_frames) {
            Some((fx, alpha)) => dst.draw(&place(c, t, size, fade, &fx, w, h, 1.0, !(alpha || see_through))),
            None => dst.draw(&place(c, t, size, fade, pixels, w, h, 1.0, !see_through)),
        }
    }

    /// A clip cut out by what is on another picture track: where that track is solid (or bright) the clip shows.
    fn draw_matted(&mut self, project: &Project, seq: &Sequence, c: &Clip, e: &lara_core::model::Effect, t: Tick, dst: &mut Canvas) {
        let look = c.look_time(t);
        let n = e.value("matte_track", look).round().max(1.0) as usize;
        let by_brightness = e.value("use", look) > 0.5;
        let reverse = e.value("reverse", look) > 0.5;
        // Track 1 is the lowest picture track.
        let matte_track = seq.tracks.iter().filter(|tr| tr.kind == TrackKind::Video).rev().nth(n - 1);
        let (cw, ch) = (dst.w, dst.h);
        let mut layer = Canvas::transparent(cw, ch);
        self.draw_clip(project, seq, c, t, &mut layer);
        let mut matte = Canvas::transparent(cw, ch);
        if let Some(mc) = matte_track.and_then(|tr| tr.clips.iter().find(|x| x.enabled && x.start <= t && t < x.end() && x.id != c.id)) {
            self.draw_clip(project, seq, mc, t, &mut matte);
        }
        for (q, m) in layer.pixels.chunks_exact_mut(4).zip(matte.pixels.chunks_exact(4)) {
            let a = m[3] as f32 / 255.0;
            let mut k = if by_brightness { (0.2126 * m[0] as f32 + 0.7152 * m[1] as f32 + 0.0722 * m[2] as f32) / 255.0 * a } else { a };
            if reverse {
                k = 1.0 - k;
            }
            q[3] = (q[3] as f32 * k.clamp(0.0, 1.0)).round() as u8;
        }
        dst.draw(&Layer { pixels: &layer.pixels, w: cw, h: ch, cx: cw as f32 / 2.0, cy: ch as f32 / 2.0, sx: 1.0, sy: 1.0, rotation: 0.0, opacity: 1.0, opaque: false });
    }

    /// Draw the picture tracks of a sequence, bottom first, onto `canvas` at its own moment `t`.
    fn draw_tracks(&mut self, project: &Project, seq: &Sequence, t: Tick, canvas: &mut Canvas) {
        let (cw, ch) = (canvas.w, canvas.h);
        // Bottom track first, so higher tracks cover it.
        for tr in seq.tracks.iter().rev().filter(|tr| tr.kind == TrackKind::Video && !tr.hidden) {
            if let Some((a, b, t0, t1, x)) = change_over(tr, t) {
                let p = (t - t0) as f32 / (t1 - t0) as f32;
                let mut ca = Canvas::transparent(cw, ch);
                let mut cb = Canvas::transparent(cw, ch);
                if let Some(a) = a {
                    self.draw_clip(project, seq, a, t, &mut ca);
                }
                self.draw_clip(project, seq, b, t, &mut cb);
                let get = |n: &str| x.params.get(n).copied().unwrap_or(0.0);
                let mut out = vec![];
                blend_transition(&x.kind, p, &ca.pixels, &cb.pixels, cw as usize, ch as usize, &get, &mut out);
                canvas.draw(&Layer { pixels: &out, w: cw, h: ch, cx: cw as f32 / 2.0, cy: ch as f32 / 2.0, sx: 1.0, sy: 1.0, rotation: 0.0, opacity: 1.0, opaque: false });
                continue;
            }
            let Some(c) = tr.clips.iter().find(|c| c.enabled && c.start <= t && t < c.end()) else { continue };
            match c.effects.iter().find(|e| e.enabled && e.kind == "track_cutout") {
                Some(e) => self.draw_matted(project, seq, c, e, t, canvas),
                None => self.draw_clip(project, seq, c, t, canvas),
            }
        }
    }

    /// The frame at time `t`: red, green, blue, alpha for each pixel.
    pub fn frame(&mut self, project: &Project, t: Tick) -> &[u8] {
        self.count += 1;
        let mut canvas = std::mem::take(&mut self.canvas);
        canvas.clear();
        let (cw, ch) = (canvas.w, canvas.h);
        // A good rendered file for this moment stands in for drawing the tracks.
        let mut from_cache = false;
        if self.use_render_cache {
            if let Some(e) = lara_core::render_cache::video_at(project, t) {
                let alive = match self.present.get(&e.id) {
                    Some((yes, at)) if self.count.saturating_sub(*at) < 45 => *yes,
                    _ => {
                        let yes = crate::files::stat(&e.file).is_some();
                        self.present.insert(e.id, (yes, self.count));
                        yes
                    }
                };
                if alive {
                    let fps = project.seq.fps.as_f64();
                    let fresh = self.cache_readers.get(&e.id).map_or(true, |(r, _)| r.w != cw || r.h != ch || r.path() != e.file);
                    if fresh {
                        self.cache_readers.insert(e.id, (FrameReader::new(&e.file, cw, ch, fps), self.count));
                    }
                    let (r, used) = self.cache_readers.get_mut(&e.id).unwrap();
                    *used = self.count;
                    let px = r.frame_at(to_secs(t - e.start));
                    if px.len() == canvas.pixels.len() {
                        canvas.pixels.copy_from_slice(px);
                        from_cache = true;
                    }
                }
            }
        }
        if !from_cache {
            self.draw_tracks(project, &project.seq, t, &mut canvas);
        }
        // Captions go on top of everything.
        if let (true, Some(font)) = (self.captions, &self.font) {
            let (fw, fh) = (cw as f32, ch as f32);
            for ct in project.seq.captions.iter().filter(|c| c.enabled) {
                for cap in ct.captions.iter().filter(|c| c.start <= t && t < c.end) {
                    let Some((px, w, h)) = caption_layer(font, &cap.text, &ct.style, fw, fh) else { continue };
                    let margin_x = fw * 0.04;
                    let cx = match ct.style.align.as_str() { "left" => margin_x + w as f32 / 2.0, "right" => fw - margin_x - w as f32 / 2.0, _ => fw / 2.0 };
                    let m = (ct.style.margin as f32) * fh;
                    let cy = match ct.style.anchor.as_str() { "top" => m + h as f32 / 2.0, "middle" => fh / 2.0, _ => fh - m - h as f32 / 2.0 };
                    canvas.draw(&Layer { pixels: &px, w, h, cx, cy, sx: 1.0, sy: 1.0, rotation: 0.0, opacity: 1.0, opaque: false });
                }
            }
        }
        let now = self.count;
        self.readers.retain(|_, (_, used)| now - *used < KEEP);
        let alive: Vec<Id> = self.readers.keys().copied().collect();
        self.history.retain(|id, _| alive.contains(id));
        self.cache_readers.retain(|_, (_, used)| now - *used < KEEP);
        self.canvas = canvas;
        &self.canvas.pixels
    }
}

#[cfg(test)]
mod transition_catalog_tests {
    /// Every picture change-over in the catalog is drawn by the renderer: none quietly falls back to a plain dissolve.
    #[test]
    fn every_catalogued_change_over_has_its_own_look() {
        let (w, h) = (64usize, 36usize);
        let mut a = vec![0u8; w * h * 4];
        let mut b = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                a[i..i + 4].copy_from_slice(&[(x * 4) as u8, 200, (y * 6) as u8, 255]);
                b[i..i + 4].copy_from_slice(&[30, (x * 4) as u8, 220 - (y * 4) as u8, 255]);
            }
        }
        let get_with = |def: &lara_core::effects::EffectDef| {
            let defaults: std::collections::HashMap<&str, f64> = def.params.iter().map(|p| (p.name, p.default)).collect();
            move |n: &str| defaults.get(n).copied().unwrap_or(0.0)
        };
        let mut plain = vec![];
        lara_render::blend_transition("cross_dissolve", 0.4, &a, &b, w, h, &|_: &str| 0.0, &mut plain);
        let mut same = vec![];
        for def in lara_core::effects::TRANSITIONS {
            if def.kind == "cross_dissolve" {
                continue;
            }
            let mut out = vec![];
            let get = get_with(def);
            lara_render::blend_transition(def.kind, 0.4, &a, &b, w, h, &get, &mut out);
            if out == plain {
                same.push(def.kind);
            }
        }
        // A few are really dissolves at some moments; those listed here must still differ at 0.4 from a plain dissolve.
        assert!(same.is_empty(), "these look exactly like a cross dissolve: {same:?}");
    }
}

#[cfg(test)]
mod engine_effect_tests {
    use super::*;
    use lara_core::Session;
    use serde_json::json;

    fn make(out: &std::path::Path, args: &[&str]) -> bool {
        ffmpeg::tool("ffmpeg").args(["-y", "-v", "error"]).args(args).arg(out).status().map(|s| s.success()).unwrap_or(false)
    }

    fn add(s: &mut Session, f: &std::path::Path, track: Option<u64>) -> u64 {
        let m = s.run("media.add", &ffmpeg::probe(&f.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        let mut p = json!({"media": m, "at": 0.0, "mode": "overwrite"});
        if let Some(t) = track {
            p["track"] = json!(t);
        }
        s.run("clip.add", &p).unwrap();
        s.project.seq.clips().filter(|c| c.media == Some(m)).map(|c| c.id).next().unwrap()
    }

    fn effect(s: &mut Session, clip: u64, kind: &str, params: &[(&str, f64)]) -> u64 {
        let r = s.run("effect.add", &json!({"clips": [clip], "kind": kind})).unwrap();
        let eid = s.project.seq.clip(clip).unwrap().effects.last().unwrap().id;
        let _ = r;
        for (k, v) in params {
            s.run("effect.set", &json!({"clip": clip, "effect": eid, "param": k, "value": v})).unwrap();
        }
        eid
    }

    fn px(pic: &mut Picture, s: &Session, at: f64, x: usize, y: usize) -> [u8; 3] {
        let f = pic.frame(&s.project, secs(at)).to_vec();
        let w = pic.size().0 as usize;
        let i = (y * w + x) * 4;
        [f[i], f[i + 1], f[i + 2]]
    }

    #[test]
    fn time_remap_changes_which_moment_of_the_file_shows() {
        let d = std::env::temp_dir().join("lara_remap");
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("rgb.mp4");
        // Red for 2 seconds, then green for 2, then blue for 2.
        if !make(&f, &["-f", "lavfi", "-i", "color=c=black:s=160x90:r=30:d=6", "-vf", "geq=r='255*lt(T,2)':g='255*gt(T,2)*lt(T,4)':b='255*gt(T,4)':a=255", "-pix_fmt", "yuv420p"]) {
            return;
        }
        let mut s = Session::new("remap");
        let c = add(&mut s, &f, None);
        let mut pic = Picture::new(160, 90);
        let plain = px(&mut pic, &s, 1.5, 80, 45);
        assert!(plain[0] > 180 && plain[1] < 80, "red at 1.5 s: {plain:?}");
        // Double speed: at 1.5 s the file is at 3 s, which is green.
        effect(&mut s, c, "time_remap", &[("speed", 200.0)]);
        let fast = px(&mut pic, &s, 1.5, 80, 45);
        assert!(fast[1] > 180 && fast[0] < 80, "green at 1.5 s when twice as fast: {fast:?}");
        // Half speed: at 3.0 s the file is at 1.5 s, which is red.
        let c2 = c;
        let eid = s.project.seq.clip(c2).unwrap().effects[0].id;
        s.run("effect.set", &json!({"clip": c2, "effect": eid, "param": "speed", "value": 50.0})).unwrap();
        let slow = px(&mut pic, &s, 3.0, 80, 45);
        assert!(slow[0] > 180 && slow[1] < 80, "red at 3 s when half as fast: {slow:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn echo_leaves_a_trail_of_earlier_pictures() {
        let d = std::env::temp_dir().join("lara_echo");
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("sq.mp4");
        // A white square, 20 wide, moving 40 pixels a second to the right on black.
        if !make(&f, &["-f", "lavfi", "-i", "color=c=black:s=160x90:r=30:d=4", "-f", "lavfi", "-i", "color=c=white:s=20x20:r=30:d=4", "-filter_complex", "[0:v][1:v]overlay=x='10+40*t':y=35", "-pix_fmt", "yuv420p"]) {
            return;
        }
        let mut s = Session::new("echo");
        let c = add(&mut s, &f, None);
        let mut pic = Picture::new(160, 90);
        // At 2.0 s the square covers x = 90 to 110. Half a second earlier it covered 70 to 90, and a second earlier 50 to 70.
        assert!(px(&mut pic, &s, 2.0, 60, 45)[0] < 40, "nothing there without the effect");
        effect(&mut s, c, "echo", &[("echo_time", 0.5), ("echoes", 2.0), ("start", 100.0), ("decay", 100.0), ("combine", 0.0)]);
        let jumped = px(&mut pic, &s, 2.0, 60, 45);
        assert!(jumped[0] > 150, "the echo from a second ago shows after a jump: {jumped:?}");
        let near = px(&mut pic, &s, 2.0, 80, 45);
        assert!(near[0] > 150, "and the one from half a second ago: {near:?}");
        // Playing on frame by frame keeps working from the kept pictures.
        let next = px(&mut pic, &s, 2.0 + 1.0 / 30.0, 60, 45);
        assert!(next[0] > 150, "{next:?}");
        // Fading echoes are fainter.
        let eid = s.project.seq.clip(c).unwrap().effects[0].id;
        s.run("effect.set", &json!({"clip": c, "effect": eid, "param": "decay", "value": 30.0})).unwrap();
        let faint = px(&mut pic, &s, 2.0, 60, 45);
        assert!(faint[0] < jumped[0] && faint[0] > 20, "{faint:?} vs {jumped:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_track_matte_shows_the_clip_only_where_the_other_track_is_solid_or_bright() {
        let d = std::env::temp_dir().join("lara_matte");
        std::fs::create_dir_all(&d).unwrap();
        let (red, matte) = (d.join("red.mp4"), d.join("matte.mp4"));
        // The stencil: white on the left half, black on the right half.
        if !make(&red, &["-f", "lavfi", "-i", "color=c=red:s=160x90:r=30:d=2", "-pix_fmt", "yuv420p"])
            || !make(&matte, &["-f", "lavfi", "-i", "color=c=black:s=160x90:r=30:d=2", "-vf", "drawbox=x=0:y=0:w=80:h=90:color=white:t=fill", "-pix_fmt", "yuv420p"])
        {
            return;
        }
        let mut s = Session::new("matte");
        let video: Vec<u64> = s.project.seq.tracks.iter().filter(|t| t.kind == lara_core::model::TrackKind::Video).map(|t| t.id).collect();
        // Lowest picture track is last in the list.
        let (low, high) = (*video.last().unwrap(), video[0]);
        assert_ne!(low, high);
        add(&mut s, &matte, Some(low));
        let c = add(&mut s, &red, Some(high));
        let mut pic = Picture::new(160, 90);
        let before = px(&mut pic, &s, 0.5, 120, 45);
        assert!(before[0] > 180, "the red clip covers everything at first: {before:?}");
        // Track 1 (the lowest) is the matte; by brightness, the white half lets red through.
        effect(&mut s, c, "track_cutout", &[("matte_track", 1.0), ("use", 1.0)]);
        let (left, right) = (px(&mut pic, &s, 0.5, 40, 45), px(&mut pic, &s, 0.5, 120, 45));
        assert!(left[0] > 180 && left[1] < 80, "red where the stencil is white: {left:?}");
        assert!(right[0] < 80, "nothing red where the stencil is black: {right:?}");
        let eid = s.project.seq.clip(c).unwrap().effects[0].id;
        s.run("effect.set", &json!({"clip": c, "effect": eid, "param": "reverse", "value": 1.0})).unwrap();
        let (left, right) = (px(&mut pic, &s, 0.5, 40, 45), px(&mut pic, &s, 0.5, 120, 45));
        assert!(right[0] > 180, "swapped: red on the right now {right:?}");
        assert!(left[0] < 120 || left[1] > 100 || left[2] > 100, "and the left is the matte clip: {left:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_video_with_its_own_transparency_shows_the_footage_below() {
        let d = std::env::temp_dir().join(format!("lara_alpha_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (red, over) = (d.join("red.mp4"), d.join("over.mov"));
        // The overlay: see-through on the left half, solid blue on the right half (ProRes 4444 with alpha).
        if !make(&red, &["-f", "lavfi", "-i", "color=c=red:s=160x90:r=30:d=2", "-pix_fmt", "yuv420p"])
            || !make(&over, &["-f", "lavfi", "-i", "color=c=black@0.0:s=160x90:r=30:d=2,format=rgba,drawbox=x=80:y=0:w=80:h=90:color=blue@1.0:t=fill:replace=1", "-c:v", "prores_ks", "-profile:v", "4444", "-pix_fmt", "yuva444p10le"])
        {
            return;
        }
        let mut s = Session::new("alpha");
        let video: Vec<u64> = s.project.seq.tracks.iter().filter(|t| t.kind == lara_core::model::TrackKind::Video).map(|t| t.id).collect();
        let (low, high) = (*video.last().unwrap(), video[0]);
        add(&mut s, &red, Some(low));
        add(&mut s, &over, Some(high));
        let mut pic = Picture::new(160, 90);
        let (left, right) = (px(&mut pic, &s, 0.5, 40, 45), px(&mut pic, &s, 0.5, 120, 45));
        assert!(left[0] > 180 && left[2] < 80, "the footage shows through the clear half: {left:?}");
        assert!(right[2] > 180 && right[0] < 80, "the overlay's solid half covers it: {right:?}");
    }

    fn analyse(s: &mut Session, clip: u64, eid: u64) -> serde_json::Value {
        let p = crate::bridge::before(s, &crate::sound::Sounds::default(), "effect.analyze", &json!({"clip": clip, "effect": eid})).unwrap();
        s.run("effect.analyze", &p).unwrap()
    }

    fn grey_at(pic: &mut Picture, s: &Session, at: f64) -> (Vec<u8>, usize, usize) {
        let f = pic.frame(&s.project, secs(at)).to_vec();
        let (w, h) = (pic.size().0 as usize, pic.size().1 as usize);
        (f.chunks_exact(4).map(|p| ((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8) as u8).collect(), w, h)
    }

    /// How much the picture jitters: the spread of its position, found by comparing pictures a tenth of a second apart.
    fn jitter(pic: &mut Picture, s: &Session) -> f32 {
        let mut prev: Option<(Vec<u8>, usize, usize)> = None;
        let mut pos = 0.0f32;
        let mut path = vec![];
        for i in 0..30 {
            let g = grey_at(pic, s, 0.2 + i as f64 * 0.1);
            if let Some(p) = &prev {
                let (dx, _) = crate::watch::global_shift(&p.0, &g.0, g.1, g.2, 6);
                pos += dx;
            }
            path.push(pos);
            prev = Some(g);
        }
        let mean = path.iter().sum::<f32>() / path.len() as f32;
        (path.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / path.len() as f32).sqrt()
    }

    #[test]
    fn the_stabiliser_steadies_a_shaky_clip() {
        let d = std::env::temp_dir().join("lara_stab");
        std::fs::create_dir_all(&d).unwrap();
        let (still, f) = (d.join("still.png"), d.join("shaky.mp4"));
        if !make(&still, &["-f", "lavfi", "-i", "testsrc2=s=640x360:r=30", "-frames:v", "1"]) {
            return;
        }
        let still_s = still.to_string_lossy().to_string();
        if !make(&f, &["-loop", "1", "-framerate", "30", "-i", &still_s, "-t", "4", "-vf", "crop=560:300:'40+30*sin(2*PI*t*0.7)':'30+12*sin(2*PI*t*1.1)'", "-pix_fmt", "yuv420p"]) {
            return;
        }
        let mut s = Session::new("stab");
        let c = add(&mut s, &f, None);
        let mut pic = Picture::new(320, 180);
        let shaky = jitter(&mut pic, &s);
        let eid = effect(&mut s, c, "steady_shot", &[("smoothness", 100.0), ("strength", 100.0), ("crop", 15.0)]);
        // Before it has watched the clip it does nothing.
        let untouched = jitter(&mut pic, &s);
        assert!((untouched - shaky).abs() < 0.3, "{untouched} vs {shaky}");
        let found = analyse(&mut s, c, eid);
        assert!(found["samples"].as_u64().unwrap() >= 100);
        let steady = jitter(&mut pic, &s);
        assert!(steady < shaky * 0.5, "steadier: {steady} against {shaky}");
        // Reducing the correction brings the shake back.
        s.run("effect.set", &json!({"clip": c, "effect": eid, "param": "strength", "value": 20.0})).unwrap();
        assert!(jitter(&mut pic, &s) > steady, "less correction, more shake");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn auto_reframe_keeps_the_moving_subject_in_the_new_shape() {
        let d = std::env::temp_dir().join("lara_reframe");
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("sq.mp4");
        // A white square slides from the left to the right on dark grey: x = 10 + 110 t / 3.8.
        if !make(&f, &["-f", "lavfi", "-i", "color=c=0x202020:s=160x90:r=30:d=4", "-f", "lavfi", "-i", "color=c=white:s=20x20:r=30:d=4", "-filter_complex", "[0:v][1:v]overlay=x='10+110*t/3.8':y=35", "-pix_fmt", "yuv420p"]) {
            return;
        }
        let mut s = Session::new("reframe");
        let c = add(&mut s, &f, None);
        let mut pic = Picture::new(160, 90);
        let centroid = |pic: &mut Picture, s: &Session, at: f64| -> f32 {
            let (g, w, h) = grey_at(pic, s, at);
            let (mut sx, mut n) = (0.0f32, 0.0f32);
            for y in 0..h {
                for x in 0..w {
                    if g[y * w + x] > 200 {
                        sx += x as f32;
                        n += 1.0;
                    }
                }
            }
            if n < 4.0 { -1.0 } else { sx / n }
        };
        let plain = centroid(&mut pic, &s, 3.3);
        assert!(plain > 100.0, "the square is on the right: {plain}");
        let eid = effect(&mut s, c, "follow_action", &[("aspect_w", 1.0), ("aspect_h", 1.0), ("tracking", 20.0), ("zoom", 100.0)]);
        analyse(&mut s, c, eid);
        // A 1:1 window follows the square, so it ends up in the middle of the frame.
        let framed = centroid(&mut pic, &s, 3.3);
        assert!((framed - 80.0).abs() < 14.0, "centred: {framed}");
        let early = centroid(&mut pic, &s, 0.5);
        assert!(early > 0.0 && early < 80.0, "near the left at the start, where the window stops at the edge: {early}");
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod clip_more_tests {
    use super::*;
    use crate::sound::{graph, Sounds, Want, RATE};
    use lara_core::Session;
    use serde_json::json;

    fn make(out: &std::path::Path, args: &[&str]) -> bool {
        ffmpeg::tool("ffmpeg").args(["-y", "-v", "error"]).args(args).arg(out).status().map(|s| s.success()).unwrap_or(false)
    }

    /// Drum-like kicks (a fading low thump) every half second for `secs` seconds: 120 beats a minute, the first at 0.1 s.
    fn kicks(secs: f64) -> Vec<i16> {
        let n = (secs * RATE as f64) as usize;
        let mut out = vec![0i16; n * 2];
        let mut t = 0.1;
        while t < secs - 0.3 {
            let s = (t * RATE as f64) as usize;
            for i in 0..(0.25 * RATE as f64) as usize {
                let x = i as f64 / RATE as f64;
                let v = ((2.0 * std::f64::consts::PI * 70.0 * x).sin() * (-x * 18.0).exp() * 20000.0) as i16;
                if s + i < n {
                    out[(s + i) * 2] = v;
                    out[(s + i) * 2 + 1] = v;
                }
            }
            t += 0.5;
        }
        out
    }

    #[test]
    fn the_beat_of_music_is_found() {
        let data = kicks(30.0);
        let beats = crate::analysis::beat_times(&data, 0.0, 30.0);
        assert!(beats.len() > 50, "{}", beats.len());
        let gaps: Vec<f64> = beats.windows(2).map(|w| w[1] - w[0]).collect();
        let mean = gaps.iter().sum::<f64>() / gaps.len() as f64;
        assert!((mean - 0.5).abs() < 0.01, "about 120 a minute: {mean}");
        // Each found beat sits on a kick (kicks are at 0.1 + 0.5 k, the growth is seen up to 30 ms after it).
        let off = beats.iter().map(|b| ((b - 0.1) / 0.5).fract().abs()).map(|f| f.min(1.0 - f)).fold(0.0f64, f64::max);
        assert!(off < 0.12, "beats are within 60 ms of a kick: {off}");
    }

    fn audio_session(samples: Vec<i16>, secs: f64) -> (Session, Sounds, u64, u64) {
        let mut s = Session::new("m");
        let m = s.run("media.add", &json!({"path": "music.wav", "kind": "audio", "duration": secs})).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m})).unwrap();
        let c = s.project.seq.clips().find(|c| c.media == Some(m)).unwrap().id;
        let mut sounds = Sounds::default();
        sounds.put(m, Some(samples));
        (s, sounds, m, c)
    }

    #[test]
    fn remix_makes_music_last_the_new_length_with_the_beat_kept() {
        let (mut s, sounds, _m, c) = audio_session(kicks(60.0), 60.0);
        let before = |s: &Session, id: &str, p: serde_json::Value| crate::bridge::before(s, &sounds, id, &p).unwrap();
        // No length asked for yet: nothing happens but the settings are kept.
        let p = before(&s, "clip.fit-music.settings", json!({"clip": c, "segments": 60}));
        let r = s.run("clip.fit-music.settings", &p).unwrap();
        assert_eq!(r["planned"], false);
        // Longer.
        let p = before(&s, "clip.fit-music", json!({"clip": c, "seconds": 90.0, "variations": 30}));
        assert!(p["beats"].as_array().map_or(0, |a| a.len()) > 100);
        let r = s.run("clip.fit-music", &p).unwrap();
        let len = r["seconds"].as_f64().unwrap();
        assert!((len - 90.0).abs() < 5.0, "{len}");
        let clip = s.project.seq.clip(c).unwrap();
        assert!((to_secs(clip.dur) - len).abs() < 1e-6);
        // The rearranged sound still has a steady beat all through, joins included.
        let frames = (len * RATE as f64) as usize;
        let mix = graph(&s.project, &sounds.bank, 0.0, RATE, frames, Want::Output);
        let mono: Vec<i16> = mix.iter().map(|v| (v * 32767.0) as i16).collect();
        let beats = crate::analysis::beat_times(&mono, 0.0, len);
        let gaps: Vec<f64> = beats.windows(2).map(|w| w[1] - w[0]).collect();
        let off_beat = gaps.iter().filter(|g| (**g - 0.5).abs() > 0.06).count();
        assert!(off_beat * 20 < gaps.len(), "the beat stays steady: {off_beat} of {} gaps are off", gaps.len());
        // Shorter, from the original (not from the already remixed one).
        let p = before(&s, "clip.fit-music", json!({"clip": c, "seconds": 30.0}));
        let r = s.run("clip.fit-music", &p).unwrap();
        assert!((r["seconds"].as_f64().unwrap() - 30.0).abs() < 5.0);
        // Revert.
        let r = s.run("clip.fit-music.undo", &json!({"clip": c})).unwrap();
        assert!((r["seconds"].as_f64().unwrap() - 60.0).abs() < 1e-6);
        assert!(s.run("clip.fit-music.undo", &json!({"clip": c})).is_err());
    }

    #[test]
    fn channels_can_be_chosen_mixed_or_swapped() {
        // Left carries a loud low tone, right a quiet one.
        let n = RATE as usize;
        let mut d = vec![0i16; n * 2];
        for i in 0..n {
            let x = i as f64 / RATE as f64;
            d[i * 2] = ((2.0 * std::f64::consts::PI * 300.0 * x).sin() * 20000.0) as i16;
            d[i * 2 + 1] = ((2.0 * std::f64::consts::PI * 300.0 * x).sin() * 4000.0) as i16;
        }
        let (mut s, sounds, m, c) = audio_session(d, 1.0);
        let level = |s: &Session| -> (f32, f32) {
            let mix = graph(&s.project, &sounds.bank, 0.0, RATE, 24000, Want::Output);
            let (mut l, mut r) = (0f32, 0f32);
            for f in mix.chunks_exact(2) {
                l = l.max(f[0].abs());
                r = r.max(f[1].abs());
            }
            (l, r)
        };
        let (l0, r0) = level(&s);
        assert!(l0 > r0 * 3.0, "{l0} {r0}");
        s.run("clip.audio-channels", &json!({"items": [m], "format": "stereo", "clips": [[1], [0]]})).unwrap();
        let (l, r) = level(&s);
        assert!(r > l * 3.0, "swapped: {l} {r}");
        s.run("clip.audio-channels", &json!({"items": [m], "format": "mono"})).unwrap();
        let (l, r) = level(&s);
        assert!((l - r).abs() < 0.01 && l > r0 * 1.5 && l < l0, "mixed to one: {l} {r}");
        s.run("clip.audio-channels", &json!({"items": [m], "format": "mono", "channels": [1]})).unwrap();
        let (l, r) = level(&s);
        assert!((l - r).abs() < 0.01 && (l - r0).abs() < 0.05, "only the right channel: {l} {r}");
        s.run("clip.audio-channels", &json!({"items": [m], "format": "adaptive"})).unwrap();
        assert!(s.project.seq.clip(c).unwrap().audio_map.is_none());
        assert!(s.run("clip.audio-channels", &json!({"items": [m], "format": "5.1"})).is_err());
    }

    #[test]
    fn captions_inside_a_file_come_back_on_the_timeline() {
        let d = std::env::temp_dir().join("lara_subs");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (vid, srt, out) = (d.join("v.mp4"), d.join("s.srt"), d.join("with.mp4"));
        if !make(&vid, &["-f", "lavfi", "-i", "color=c=blue:s=160x90:r=30:d=10", "-pix_fmt", "yuv420p"]) {
            return;
        }
        std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:03,000\nHello there\n\n2\n00:00:05,000 --> 00:00:07,000\nSecond line\n").unwrap();
        let ok = ffmpeg::tool("ffmpeg").args(["-y", "-v", "error", "-i"]).arg(&vid).arg("-i").arg(&srt).args(["-c", "copy", "-c:s", "mov_text"]).arg(&out).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            return;
        }
        let mut s = Session::new("subs");
        let m = s.run("media.add", &ffmpeg::probe(&out.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        // The clip plays from 4 s of the file and sits at 10 s on the timeline.
        s.run("clip.add", &json!({"media": m, "at": 10.0, "mode": "overwrite", "sourceIn": 4.0})).unwrap();
        let c = s.project.seq.clips().find(|c| c.media == Some(m)).unwrap().id;
        let sounds = Sounds::default();
        let p = crate::bridge::before(&s, &sounds, "clip.restore-captions-from-source", &json!({"clip": c})).unwrap();
        let r = s.run("clip.restore-captions-from-source", &p).unwrap();
        assert_eq!(r["count"], 1, "only the second line falls in the part the clip plays");
        let cap = &s.project.seq.captions.last().unwrap().captions[0];
        assert_eq!(cap.text, "Second line");
        // It was at 5 s in the file; the clip starts 4 s in at 10 s, so it is at 11 s.
        assert!((to_secs(cap.start) - 11.0).abs() < 0.1 && (to_secs(cap.end) - 13.0).abs() < 0.1, "{} {}", to_secs(cap.start), to_secs(cap.end));
        // A file with none says so.
        let m2 = s.run("media.add", &ffmpeg::probe(&vid.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m2, "at": 30.0, "mode": "overwrite"})).unwrap();
        let c2 = s.project.seq.clips().find(|c| c.media == Some(m2)).unwrap().id;
        assert!(crate::bridge::before(&s, &sounds, "clip.restore-captions-from-source", &json!({"clip": c2})).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    fn video_session(f: &std::path::Path) -> (Session, u64) {
        let mut s = Session::new("v");
        let m = s.run("media.add", &ffmpeg::probe(&f.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m, "at": 0.0, "mode": "overwrite"})).unwrap();
        let c = s.project.seq.clips().find(|c| c.media == Some(m) && s.project.seq.find(c.id).map_or(false, |(ti, _)| s.project.seq.tracks[ti].kind == lara_core::model::TrackKind::Video)).unwrap().id;
        (s, c)
    }

    #[test]
    fn optical_flow_makes_new_in_between_pictures_for_slow_motion() {
        let d = std::env::temp_dir().join("lara_flow");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("sq.mp4");
        // A textured picture panning to the right, 30 pictures a second.
        if !make(&f, &["-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=4", "-vf", "crop=320:180:'20+60*t':10", "-pix_fmt", "yuv420p"]) {
            return;
        }
        let (mut s, c) = video_session(&f);
        s.project.seq.clip_mut(c).unwrap().speed = 0.25;
        let mut pic = Picture::new(160, 90);
        let diff_between = |pic: &mut Picture, s: &Session, t: f64| -> u64 {
            let a = pic.frame(&s.project, secs(t)).to_vec();
            let b = pic.frame(&s.project, secs(t + 1.0 / 30.0)).to_vec();
            a.iter().zip(&b).map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as u64).sum()
        };
        // Nearest frame: at a quarter speed, several timeline pictures in a row show the same file picture.
        let same = (0..8).map(|i| diff_between(&mut pic, &s, 0.5 + i as f64 / 30.0)).filter(|d| *d == 0).count();
        assert!(same >= 4, "pictures repeat without optical flow: {same} of 8");
        s.run("clip.time-interpolation.optical-flow", &json!({"clips": [c]})).unwrap();
        assert_eq!(s.project.seq.clip(c).unwrap().interp, "opticalFlow");
        let moving = (0..8).map(|i| diff_between(&mut pic, &s, 0.5 + i as f64 / 30.0)).filter(|d| *d > 0).count();
        assert!(moving >= 7, "every picture is new with optical flow: {moving} of 8");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn deinterlacing_removes_combing_from_interlaced_footage() {
        let d = std::env::temp_dir().join("lara_field");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("inter.mp4");
        // A white bar moving fast sideways: every picture weaves two moments together, even rows from one and odd rows from a moment later.
        let mut raw = vec![];
        for n in 0..60 {
            for y in 0..90usize {
                let x0 = 10.0 + (n as f64 * 2.0 + (y % 2) as f64) * 1.5;
                for x in 0..160usize {
                    raw.push(if (x as f64) >= x0 && (x as f64) < x0 + 30.0 { 255u8 } else { 0 });
                }
            }
        }
        let mut child = match ffmpeg::tool("ffmpeg").args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "gray", "-s", "160x90", "-r", "30", "-i", "-", "-pix_fmt", "yuv420p"]).arg(&f).stdin(std::process::Stdio::piped()).spawn() {
            Ok(c) => c,
            Err(_) => return,
        };
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), &raw).unwrap();
        if !child.wait().map(|s| s.success()).unwrap_or(false) {
            return;
        }
        let (mut s, c) = video_session(&f);
        let mut pic = Picture::new(160, 90);
        // Combing: the edge of the bar is a zig-zag, so neighbouring rows differ a lot along it.
        let comb = |pic: &mut Picture, s: &Session| -> u64 {
            let fr = pic.frame(&s.project, secs(1.0)).to_vec();
            let mut sum = 0u64;
            for y in 0..89usize {
                for x in 0..160usize {
                    let (a, b) = (fr[(y * 160 + x) * 4] as i32, fr[((y + 1) * 160 + x) * 4] as i32);
                    sum += (a - b).unsigned_abs() as u64;
                }
            }
            sum
        };
        let before = comb(&mut pic, &s);
        s.run("clip.field-options", &json!({"clips": [c], "processing": "alwaysDeinterlace"})).unwrap();
        let after = comb(&mut pic, &s);
        assert!(before > 3000, "combed footage has zig-zag edges: {before}");
        assert!(after * 2 < before, "deinterlaced: {after} against {before}");
        s.run("clip.field-options", &json!({"clips": [c], "processing": "none", "reverseFieldDominance": false})).unwrap();
        assert!(s.project.seq.clip(c).unwrap().field.is_none(), "back to plain");
        assert!(s.run("clip.field-options", &json!({"clips": [c], "processing": "bogus"})).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod nested_sequence_tests {
    use super::*;
    use crate::sound::{graph, Sounds, Want, RATE};
    use lara_core::Session;
    use serde_json::json;

    fn make(out: &std::path::Path, args: &[&str]) -> bool {
        ffmpeg::tool("ffmpeg").args(["-y", "-v", "error"]).args(args).arg(out).status().map(|s| s.success()).unwrap_or(false)
    }

    fn centre(pic: &mut Picture, s: &Session, t: f64) -> [u8; 3] {
        let f = pic.frame(&s.project, secs(t)).to_vec();
        let w = pic.size().0 as usize;
        let h = pic.size().1 as usize;
        let i = ((h / 2) * w + w / 2) * 4;
        [f[i], f[i + 1], f[i + 2]]
    }

    #[test]
    fn a_nested_sequence_plays_its_picture_and_sound_inside_the_outer_one_and_follows_edits() {
        let d = std::env::temp_dir().join("lara_nest");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (red, blue) = (d.join("red.mp4"), d.join("blue.mp4"));
        if !make(&red, &["-f", "lavfi", "-i", "color=c=red:s=160x90:r=30:d=2", "-f", "lavfi", "-i", "sine=frequency=440:d=2", "-pix_fmt", "yuv420p", "-shortest"])
            || !make(&blue, &["-f", "lavfi", "-i", "color=c=blue:s=160x90:r=30:d=2", "-f", "lavfi", "-i", "sine=frequency=880:d=2", "-pix_fmt", "yuv420p", "-shortest"])
        {
            return;
        }
        let mut s = Session::new("nest");
        s.run("project.settings", &json!({"width": 320, "height": 180, "fps": 30})).ok();
        let r = s.run("media.add", &ffmpeg::probe(&red.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        let b = s.run("media.add", &ffmpeg::probe(&blue.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": r})).unwrap();
        s.run("clip.add", &json!({"media": b})).unwrap();
        // Nest both clips: 4 seconds, red then blue.
        s.selection = s.project.seq.clips().map(|c| c.id).collect();
        let n = s.run("clip.nest", &json!({"name": "Pair"})).unwrap();
        let inner = n["sequence"].as_u64().unwrap();
        assert_eq!(s.project.seq.clips().count(), 2, "one nest, picture and sound");
        let mut pic = Picture::new(320, 180);
        let (a, c) = (centre(&mut pic, &s, 1.0), centre(&mut pic, &s, 3.0));
        assert!(a[0] > 180 && a[2] < 80, "red first: {a:?}");
        assert!(c[2] > 180 && c[0] < 80, "then blue: {c:?}");
        // The sound is mixed through: a tone at 1 s and at 3 s, and nothing after the nest.
        let mut sounds = Sounds::default();
        for m in [r, b] {
            sounds.put(m, Some(ffmpeg::sound(&s.project.media(m).unwrap().path, RATE).unwrap()));
        }
        let level = |s: &Session, sounds: &Sounds, at: f64| -> f32 {
            let mix = graph(&s.project, &sounds.bank, at, RATE, 4800, Want::Output);
            mix.iter().fold(0f32, |m, v| m.max(v.abs()))
        };
        assert!(level(&s, &sounds, 1.0) > 0.05 && level(&s, &sounds, 3.0) > 0.05, "heard through the nest");
        assert!(level(&s, &sounds, 5.0) < 0.001, "and silent after it");
        // Edit inside the nest: open it, invert the first clip, go back: the outer picture follows.
        s.run("sequence.open", &json!({"item": inner})).unwrap();
        let first = s.project.seq.tracks.iter().flat_map(|t| t.clips.iter()).filter(|c| c.start == 0 && c.media == Some(r)).map(|c| c.id).next().unwrap();
        s.run("effect.add", &json!({"clips": [first], "kind": "invert"})).unwrap();
        let outer = s.project.others[0].id;
        s.run("sequence.open", &json!({"item": outer})).unwrap();
        let inv = centre(&mut pic, &s, 1.0);
        assert!(inv[0] < 80 && inv[1] > 180, "red inverted is cyan: {inv:?}");
        // The nest can be made smaller like any clip.
        let nest_clip = s.project.seq.tracks.iter().flat_map(|t| t.clips.iter()).find(|c| c.media.and_then(|m| s.project.media(m)).map_or(false, |m| m.seq.is_some()) && s.project.seq.find(c.id).map_or(false, |(ti, _)| s.project.seq.tracks[ti].kind == lara_core::model::TrackKind::Video)).unwrap().id;
        s.project.seq.clip_mut(nest_clip).unwrap().scale = 0.5;
        let f = pic.frame(&s.project, secs(1.0)).to_vec();
        let corner = f[(5 * 320 + 5) * 4..(5 * 320 + 5) * 4 + 3].to_vec();
        assert!(corner.iter().all(|v| *v < 30), "a smaller nest leaves the corner empty: {corner:?}");
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod style_effect_sheet {
    /// Renders every style effect and filter on a picture (640x360 RGBA raw in LARA_FX_IN) into numbered PNGs in
    /// LARA_FX_OUT, to look at. `cargo test -p lara-media style_effect_sheet -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn style_effect_sheet() {
        let (inp, out) = (std::env::var("LARA_FX_IN").unwrap(), std::env::var("LARA_FX_OUT").unwrap());
        let src = std::fs::read(&inp).unwrap();
        let (w, h) = (640usize, 360usize);
        std::fs::create_dir_all(&out).unwrap();
        let kinds: Vec<&lara_core::effects::EffectDef> = lara_core::effects::EFFECTS.iter().filter(|e| e.group.starts_with("Style") || e.group == "Filters" || e.group == "Party and particles").collect();
        for (n, e) in kinds.iter().enumerate() {
            let mut px = src.clone();
            let p = |name: &str| e.params.iter().find(|q| q.name == name).map(|q| q.default).unwrap_or(0.0);
            let secs = match e.kind { "impact" | "beat_zoom" | "beat_shake" | "beat_flash" => 0.04, "glitch_fx" => 0.0, "slow_zoom" => 5.0, _ => 1.3 };
            let pp = |name: &str| if e.kind == "glitch_fx" && name == "amount" { 100.0 } else { p(name) };
            lara_render::apply_effect(e.kind, &pp, &mut lara_render::Img { w, h, px: &mut px }, secs);
            let raw = std::path::Path::new(&out).join(format!("{n:02}.rgba"));
            std::fs::write(&raw, &px).unwrap();
            let png = std::path::Path::new(&out).join(format!("{n:02}.png"));
            eprintln!("{n:02} {}", e.kind);
            let ok = crate::ffmpeg::tool("ffmpeg").args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", "640x360", "-i"]).arg(&raw).arg(&png).status().unwrap().success();
            assert!(ok);
            let _ = std::fs::remove_file(&raw);
        }
        eprintln!("{} effects drawn into {out}", kinds.len());
    }
}

#[cfg(test)]
mod style_transition_sheet {
    /// The new change-overs at 30, 50 and 70 % between a picture and its colour-inverted copy (LARA_FX_IN /
    /// LARA_FX_OUT as in style_effect_sheet). `cargo test -p lara-media style_transition_sheet -- --ignored`
    #[test]
    #[ignore]
    fn style_transition_sheet() {
        let (inp, out) = (std::env::var("LARA_FX_IN").unwrap(), std::env::var("LARA_FX_OUT").unwrap());
        let a = std::fs::read(&inp).unwrap();
        let b: Vec<u8> = a.chunks_exact(4).flat_map(|q| [q[2], q[0], q[1], q[3]]).collect();
        std::fs::create_dir_all(&out).unwrap();
        let mut n = 0;
        for kind in ["zoom_spin", "shake_flash", "burn_cut", "swirl", "rgb_slide", "heart_iris"] {
            let d = lara_core::effects::find_transition(kind).unwrap().0;
            let par = |name: &str| d.params.iter().find(|q| q.name == name).map(|q| q.default).unwrap_or(0.0);
            for p in [0.3f32, 0.5, 0.7] {
                let mut px = vec![0u8; a.len()];
                lara_render::blend_transition(kind, p, &a, &b, 640, 360, &par, &mut px);
                let raw = std::path::Path::new(&out).join("t.rgba");
                std::fs::write(&raw, &px).unwrap();
                let png = std::path::Path::new(&out).join(format!("t{n:02}.png"));
                assert!(crate::ffmpeg::tool("ffmpeg").args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", "640x360", "-i"]).arg(&raw).arg(&png).status().unwrap().success());
                n += 1;
            }
        }
    }
}
