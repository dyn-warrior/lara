//! Style effects of the kind short-form editors offer (glitch, VHS, film grain, beat zooms, party particles,
//! colour filters). Lara's own code, written from the plain description of each look; the effect lists of
//! Lengths are given for a 1920-wide picture and scale with the picture; `secs` is the time since the clip began.

use crate::effects::{b, blur, f, hash, luma, px_len, rgb_param, sample, smooth, Img, Outcome};
use crate::effects2::fbm;
use std::f32::consts::PI;

type P<'a> = &'a dyn Fn(&str) -> f64;

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn screen(a: f32, b: f32) -> f32 {
    1.0 - (1.0 - a) * (1.0 - b)
}

/// A pulse that jumps to 1 on every beat and dies away: `decay` 0 (lasts the whole beat) to 100 (a blink).
fn beat(secs: f64, bpm: f64, offset: f64, decay: f64) -> f32 {
    let period = 60.0 / bpm.clamp(20.0, 400.0);
    let t = (secs - offset).rem_euclid(period) / period;
    let k = 1.0 + decay.clamp(0.0, 100.0) / 100.0 * 6.0;
    (-(t * k * 2.5)).exp() as f32
}

/// Read the picture through a moved, scaled and turned camera (scale > 1 zooms in). Edges repeat.
fn camera(img: &mut Img, dx: f32, dy: f32, scale: f32, turn: f32) {
    let (w, h) = (img.w, img.h);
    let src = img.px.clone();
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let (s, c) = (turn.sin(), turn.cos());
    let k = 1.0 / scale.max(0.05);
    for y in 0..h {
        for x in 0..w {
            let (ux, uy) = ((x as f32 + 0.5 - cx - dx) * k, (y as f32 + 0.5 - cy - dy) * k);
            let (sx, sy) = (ux * c + uy * s + cx, -ux * s + uy * c + cy);
            let o = sample(&src, w, h, sx, sy);
            let i = (y * w + x) * 4;
            for ch in 0..4 {
                img.px[i + ch] = b(o[ch]);
            }
        }
    }
}

fn each_px(img: &mut Img, op: impl Fn(usize, usize, [f32; 4]) -> [f32; 4]) {
    let w = img.w;
    for (i, p) in img.px.chunks_exact_mut(4).enumerate() {
        let o = op(i % w, i / w, [f(p[0]), f(p[1]), f(p[2]), f(p[3])]);
        for k in 0..4 {
            p[k] = b(o[k]);
        }
    }
}

// ---- glitch and retro ---------------------------------------------------------------------------------

fn glitch(img: &mut Img, p: P, secs: f64) {
    let (w, h) = (img.w, img.h);
    let amount = p("amount") as f32 / 100.0;
    let step = (secs * p("rate").max(0.1)).floor() as u32;
    let seed = p("seed") as u32 ^ step.wrapping_mul(7919);
    // Some moments are calm: the glitch comes in bursts, more of them the higher the amount.
    if hash(step, 3, p("seed") as u32) > amount * 0.9 + 0.1 {
        return;
    }
    let src = img.px.clone();
    let split = px_len(img, p("split") * 0.3) * (0.4 + hash(step, 5, seed));
    let bands = 3 + (p("blocks") / 100.0 * 14.0) as u32;
    // Horizontal tears: a few bands slide sideways.
    let mut shift = vec![0.0f32; h];
    for k in 0..bands {
        let y0 = (hash(k, 11, seed) * h as f32) as usize;
        let bh = ((0.01 + hash(k, 13, seed) * 0.08) * h as f32) as usize + 1;
        let dx = (hash(k, 17, seed) - 0.5) * 2.0 * px_len(img, 160.0) * amount;
        for y in y0..(y0 + bh).min(h) {
            shift[y] = dx;
        }
    }
    let block_seed = seed.wrapping_add(99);
    let bs = px_len(img, 48.0).max(4.0);
    for y in 0..h {
        for x in 0..w {
            let (mut sx, sy) = (x as f32 + 0.5 - shift[y], y as f32 + 0.5);
            // Square blocks that show a piece from elsewhere.
            let (bx, by) = ((x as f32 / bs) as u32, (y as f32 / bs) as u32);
            if hash(bx, by, block_seed) < 0.03 * amount * p("blocks") as f32 / 50.0 {
                sx += (hash(bx, by, block_seed + 1) - 0.5) * px_len(img, 300.0);
            }
            let r = sample(&src, w, h, sx - split, sy);
            let g = sample(&src, w, h, sx, sy);
            let bl = sample(&src, w, h, sx + split, sy);
            let i = (y * w + x) * 4;
            img.px[i] = b(r[0]);
            img.px[i + 1] = b(g[1]);
            img.px[i + 2] = b(bl[2]);
            img.px[i + 3] = b(g[3]);
        }
    }
}

fn vhs(img: &mut Img, p: P, secs: f64) {
    let (w, h) = (img.w, img.h);
    let (bleed, lines, noise, wobble) = (p("bleed") as f32 / 100.0, p("lines") as f32 / 100.0, p("noise") as f32 / 100.0, p("wobble") as f32 / 100.0);
    let sat = p("saturation") as f32 / 100.0;
    let t = secs as f32;
    // Wobble: rows drift a little, with a tracking band rolling up the picture.
    let src = img.px.clone();
    let band_y = (1.0 - (t * 0.13).fract()) * h as f32 * 1.2 - h as f32 * 0.1;
    let band_h = h as f32 * 0.05;
    for y in 0..h {
        let yf = y as f32;
        let mut dx = (yf * 0.031 + t * 2.3).sin() * px_len(img, 3.0) * wobble + (yf * 0.11 + t * 7.0).sin() * px_len(img, 1.0) * wobble;
        let in_band = smooth(band_h, 0.0, (yf - band_y).abs());
        dx += in_band * px_len(img, 14.0) * wobble * (hash(y as u32, (t * 30.0) as u32, 5) - 0.3);
        for x in 0..w {
            let o = sample(&src, w, h, x as f32 + 0.5 - dx, yf + 0.5);
            let i = (y * w + x) * 4;
            for c in 0..4 {
                img.px[i + c] = b(o[c]);
            }
        }
    }
    // Colour bleeds sideways while brightness stays sharp.
    let sharp = img.px.clone();
    let mut soft = img.px.clone();
    let r = (px_len(img, 10.0) * bleed).max(0.0) as usize;
    crate::effects::box_pass(&mut soft, w, h, r, true, [true, true, true, false]);
    crate::effects::box_pass(&mut soft, w, h, r, true, [true, true, true, false]);
    let period = px_len(img, 4.0).max(2.0);
    let frame = (t * 30.0) as u32;
    for i in 0..w * h {
        let (y, x) = (i / w, i % w);
        let j = i * 4;
        let (sr, sg, sb) = (f(sharp[j]), f(sharp[j + 1]), f(sharp[j + 2]));
        let (br, bg, bb) = (f(soft[j]), f(soft[j + 1]), f(soft[j + 2]));
        let (ys, yb) = (luma(sr, sg, sb), luma(br, bg, bb));
        let mut c = [br + ys - yb, bg + ys - yb, bb + ys - yb];
        let l = luma(c[0], c[1], c[2]);
        for v in c.iter_mut() {
            *v = l + (*v - l) * sat;
        }
        let line = 1.0 - lines * 0.35 * (0.5 + 0.5 * (y as f32 / period * PI).cos());
        let n = (hash(x as u32, y as u32, frame) - 0.5) * noise * 0.25;
        for k in 0..3 {
            soft[j + k] = b((c[k] * line + n) * 0.96 + 0.03);
        }
        soft[j + 3] = sharp[j + 3];
    }
    *img.px = soft;
}

fn film_grain(img: &mut Img, p: P, secs: f64) {
    let amount = p("amount") as f32 / 100.0;
    let size = px_len(img, p("size")).max(0.6);
    let colour = p("color") as f32 / 100.0;
    let frame = (secs * 24.0) as u32;
    each_px(img, |x, y, c| {
        let (gx, gy) = ((x as f32 / size) as u32, (y as f32 / size) as u32);
        let mono = hash(gx, gy, frame) - 0.5;
        let l = luma(c[0], c[1], c[2]);
        // Grain shows most in the middle tones, as on film.
        let k = amount * 0.35 * (0.35 + 4.0 * l * (1.0 - l));
        let ch = |s: u32| mix(mono, hash(gx, gy, frame.wrapping_add(s)) - 0.5, colour);
        [c[0] + ch(1) * k, c[1] + ch(2) * k, c[2] + ch(3) * k, c[3]]
    });
}

fn scanlines(img: &mut Img, p: P, secs: f64) {
    let (w, h) = (img.w as f32, img.h as f32);
    let amount = p("amount") as f32 / 100.0;
    let period = px_len(img, p("spacing")).max(2.0);
    let curve = p("curvature") as f32 / 100.0;
    let flicker = 1.0 - p("flicker") as f32 / 100.0 * 0.12 * (0.5 + 0.5 * (secs as f32 * 60.0).sin());
    if curve > 0.0 {
        let k = curve * 0.25;
        crate::effects::remap(img, |x, y| {
            let (u, v) = (x / w * 2.0 - 1.0, y / h * 2.0 - 1.0);
            let r2 = u * u + v * v;
            ((u * (1.0 + k * r2) + 1.0) * 0.5 * w, (v * (1.0 + k * r2) + 1.0) * 0.5 * h)
        });
    }
    each_px(img, |x, y, c| {
        let line = 1.0 - amount * 0.5 * (0.5 + 0.5 * (y as f32 / period * 2.0 * PI).cos());
        let (u, v) = (x as f32 / w * 2.0 - 1.0, y as f32 / h * 2.0 - 1.0);
        let edge = 1.0 - curve * 0.6 * (u * u * v * v).sqrt();
        let k = line * flicker * edge;
        [c[0] * k, c[1] * k, c[2] * k, c[3]]
    });
}

fn tv_static(img: &mut Img, p: P, secs: f64) {
    let (amount, colour, roll) = (p("amount") as f32 / 100.0, p("color") > 0.5, p("roll") as f32 / 100.0);
    let frame = (secs * 30.0) as u32;
    let h = img.h as f32;
    let bar = ((secs as f32 * 0.7).fract()) * h;
    each_px(img, |x, y, c| {
        let n = hash(x as u32 / 2, y as u32 / 2, frame);
        let nc = if colour { [hash(x as u32, y as u32, frame + 1), hash(x as u32, y as u32, frame + 2), n] } else { [n, n, n] };
        let band = roll * 0.25 * smooth(h * 0.08, 0.0, (y as f32 - bar).abs());
        let k = (amount + band).min(1.0);
        [mix(c[0], nc[0], k), mix(c[1], nc[1], k), mix(c[2], nc[2], k), c[3]]
    });
}

fn old_film(img: &mut Img, p: P, secs: f64) {
    let (w, h) = (img.w, img.h);
    let amount = p("amount") as f32 / 100.0;
    let frame = (secs * 18.0) as u32;
    let jitter = p("jitter") as f32 / 100.0;
    if jitter > 0.0 {
        let dy = (hash(frame, 1, 9) - 0.5) * px_len(img, 8.0) * jitter;
        let dx = (hash(frame, 2, 9) - 0.5) * px_len(img, 3.0) * jitter;
        camera(img, dx, dy, 1.0 + 0.01 * jitter, 0.0);
    }
    let flicker = 1.0 + (hash(frame, 3, 9) - 0.5) * 0.3 * p("flicker") as f32 / 100.0;
    let (scr, dust, vig) = (p("scratches") as f32 / 100.0, p("dust") as f32 / 100.0, p("vignette") as f32 / 100.0);
    // A few vertical scratches that move between frames, and specks of dust.
    let lines: Vec<(f32, f32)> = (0..(1 + (scr * 4.0) as u32)).map(|k| (hash(k, frame / 3, 21) * w as f32, 0.3 + hash(k, frame, 22) * 0.7)).filter(|(_, s)| *s > 0.5).collect();
    let specks: Vec<(f32, f32, f32)> = (0..(dust * 18.0) as u32).map(|k| (hash(k, frame, 31) * w as f32, hash(k, frame, 32) * h as f32, px_len(img, (2.0 + hash(k, frame, 33) * 6.0) as f64))).collect();
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let lw = px_len(img, 1.5).max(0.7);
    each_px(img, |x, y, c| {
        let (xf, yf) = (x as f32, y as f32);
        let l = luma(c[0], c[1], c[2]);
        let sep = [l * 1.07 + 0.04, l * 0.95 + 0.02, l * 0.78];
        let mut o = [mix(c[0], sep[0], amount), mix(c[1], sep[1], amount), mix(c[2], sep[2], amount)];
        let mut k = flicker;
        for (lx, s) in &lines {
            if (xf - lx).abs() < lw {
                k *= 1.0 - 0.45 * s;
            }
        }
        for (sx, sy, r) in &specks {
            if (xf - sx).hypot(yf - sy) < *r {
                k *= 0.25;
            }
        }
        let d = ((xf - cx) / cx).hypot((yf - cy) / cy) / 1.414;
        k *= 1.0 - vig * smooth(0.45, 1.0, d) * 0.75;
        for v in o.iter_mut() {
            *v *= k;
        }
        [o[0], o[1], o[2], c[3]]
    });
}

fn rgb_shake(img: &mut Img, p: P, secs: f64) {
    let (w, h) = (img.w, img.h);
    let step = (secs * p("speed").max(0.1)) as u32;
    let a = px_len(img, p("amount"));
    let off = |k: u32| ((hash(step, k, 41) - 0.5) * 2.0 * a, (hash(step, k + 7, 41) - 0.5) * 2.0 * a);
    let (r, bl) = (off(1), off(2));
    let src = img.px.clone();
    for y in 0..h {
        for x in 0..w {
            let (xf, yf) = (x as f32 + 0.5, y as f32 + 0.5);
            let i = (y * w + x) * 4;
            img.px[i] = b(sample(&src, w, h, xf + r.0, yf + r.1)[0]);
            img.px[i + 2] = b(sample(&src, w, h, xf + bl.0, yf + bl.1)[2]);
        }
    }
}

fn halftone(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let cell = px_len(img, p("size")).max(3.0);
    let ang = (p("angle") as f32).to_radians();
    let (s, c) = (ang.sin(), ang.cos());
    let colour = p("color") > 0.5;
    let amount = p("amount") as f32 / 100.0;
    let src = img.px.clone();
    for y in 0..h {
        for x in 0..w {
            let (xf, yf) = (x as f32 + 0.5, y as f32 + 0.5);
            // Position in the turned grid of dots, and the middle of this dot's cell.
            let (u, v) = (xf * c + yf * s, -xf * s + yf * c);
            let (cu, cv) = (((u / cell).floor() + 0.5) * cell, ((v / cell).floor() + 0.5) * cell);
            let (mx, my) = (cu * c - cv * s, cu * s + cv * c);
            let m = sample(&src, w, h, mx, my);
            let i = (y * w + x) * 4;
            let d = (u - cu).hypot(v - cv) / (cell * 0.5);
            let o = if colour {
                let mut o = [1.0f32; 3];
                for k in 0..3 {
                    let r = (1.0 - m[k]).sqrt() * 1.05;
                    o[k] = 1.0 - smooth(r - 0.08, r + 0.08, -d + 2.0 * r) * 0.0 - (1.0 - smooth(r - 0.08, r + 0.08, d));
                }
                o
            } else {
                let r = (1.0 - luma(m[0], m[1], m[2])).sqrt() * 1.05;
                let ink = 1.0 - smooth(r - 0.08, r + 0.08, d);
                [1.0 - ink, 1.0 - ink, 1.0 - ink]
            };
            let orig = [f(src[i]), f(src[i + 1]), f(src[i + 2])];
            for k in 0..3 {
                img.px[i + k] = b(mix(orig[k], o[k], amount));
            }
        }
    }
}

fn duotone(img: &mut Img, p: P) {
    let (lo, hi, k) = (rgb_param(p, "shadow"), rgb_param(p, "highlight"), p("amount") as f32 / 100.0);
    each_px(img, |_, _, c| {
        let l = smooth(0.02, 0.98, luma(c[0], c[1], c[2]));
        [mix(c[0], mix(lo[0], hi[0], l), k), mix(c[1], mix(lo[1], hi[1], l), k), mix(c[2], mix(lo[2], hi[2], l), k), c[3]]
    });
}

fn cartoon(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let levels = p("levels").clamp(2.0, 16.0) as f32;
    let edge = p("edges") as f32 / 100.0;
    let mut soft = img.px.clone();
    blur(&mut soft, w, h, px_len(img, p("smooth")), [true, true, true, false]);
    let lum: Vec<f32> = soft.chunks_exact(4).map(|q| luma(f(q[0]), f(q[1]), f(q[2]))).collect();
    let at = |x: usize, y: usize| lum[y.min(h - 1) * w + x.min(w - 1)];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let gx = at(x + 1, y) - at(x.saturating_sub(1), y);
            let gy = at(x, y + 1) - at(x, y.saturating_sub(1));
            let ink = smooth(0.06, 0.2, gx.hypot(gy)) * edge;
            for k in 0..3 {
                let v = (f(soft[i + k]) * levels).round() / levels;
                img.px[i + k] = b(v * (1.0 - ink));
            }
        }
    }
}

fn thermal(img: &mut Img, p: P) {
    let k = p("amount") as f32 / 100.0;
    let ramp = [[0.0, 0.0, 0.2], [0.3, 0.0, 0.6], [0.85, 0.0, 0.45], [1.0, 0.45, 0.0], [1.0, 0.9, 0.1], [1.0, 1.0, 1.0]];
    each_px(img, |_, _, c| {
        let l = luma(c[0], c[1], c[2]).clamp(0.0, 1.0) * 4.999;
        let (i, t) = (l as usize, l.fract());
        let col = |j: usize| mix(ramp[i][j], ramp[i + 1][j], t);
        [mix(c[0], col(0), k), mix(c[1], col(1), k), mix(c[2], col(2), k), c[3]]
    });
}

fn night_vision(img: &mut Img, p: P, secs: f64) {
    let (k, noise) = (p("amount") as f32 / 100.0, p("noise") as f32 / 100.0);
    let frame = (secs * 30.0) as u32;
    let (w, h) = (img.w as f32, img.h as f32);
    each_px(img, |x, y, c| {
        let l = (luma(c[0], c[1], c[2]) * 1.6).min(1.0);
        let n = (hash(x as u32, y as u32, frame) - 0.5) * noise * 0.3;
        let d = ((x as f32 - w / 2.0) / (w / 2.0)).hypot((y as f32 - h / 2.0) / (h / 2.0));
        let v = (l + n) * (1.0 - smooth(0.7, 1.15, d));
        [mix(c[0], v * 0.25, k), mix(c[1], v, k), mix(c[2], v * 0.3, k), c[3]]
    });
}

fn xray(img: &mut Img, p: P, secs: f64) {
    let k = p("amount") as f32 / 100.0;
    let tint = rgb_param(p, "color");
    let flick = p("flicker") as f32 / 100.0;
    let frame = (secs * 12.0) as u32;
    let on = 1.0 - flick * 0.5 * (hash(frame, 1, 77) > 0.6) as u32 as f32;
    each_px(img, |_, _, c| {
        let inv = 1.0 - luma(c[0], c[1], c[2]);
        let v = smooth(0.15, 0.95, inv) * on;
        let o = [screen(tint[0] * 0.6, v), screen(tint[1] * 0.6, v), screen(tint[2] * 0.6, v)];
        [mix(c[0], o[0], k), mix(c[1], o[1], k), mix(c[2], o[2], k), c[3]]
    });
}

// ---- lens and light -----------------------------------------------------------------------------------

fn film_burn(img: &mut Img, p: P, secs: f64) {
    let (w, h) = (img.w as f32, img.h as f32);
    let k = p("amount") as f32 / 100.0;
    let t = secs as f32 * p("speed") as f32;
    let seed = p("seed") as u32;
    let scale = w / 5.0;
    each_px(img, |x, y, c| {
        let (xf, yf) = (x as f32, y as f32);
        // Burning comes in from one side and the corners, with a moving edge.
        let side = (xf / w).min(1.0 - xf / w).min(yf / h * 0.6).min((1.0 - yf / h) * 0.6);
        let n = fbm(xf / scale + t * 0.35, yf / scale - t * 0.2, 4, seed) * 0.5 + 0.5;
        let heat = (smooth(0.62, 0.95, n + (0.25 - side) * 1.2 + (t * 0.9).sin() * 0.08) * k).clamp(0.0, 1.0);
        let col = if heat < 0.5 { [heat * 2.0, heat * 0.7, heat * 0.15] } else { [1.0, 0.35 + (heat - 0.5) * 1.3, 0.08 + (heat - 0.5) * 1.6] };
        [screen(c[0], col[0]), screen(c[1], col[1]), screen(c[2], col[2]), c[3]]
    });
}

fn halation(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let (k, thr) = (p("amount") as f32 / 100.0, p("threshold") as f32 / 100.0);
    let tint = rgb_param(p, "color");
    let mut glow: Vec<u8> = img.px.chunks_exact(4).flat_map(|q| {
        let l = luma(f(q[0]), f(q[1]), f(q[2]));
        let v = smooth(thr, (thr + 0.2).min(1.0), l);
        [b(v * tint[0]), b(v * tint[1]), b(v * tint[2]), 255]
    }).collect();
    blur(&mut glow, w, h, px_len(img, p("radius")), [true, true, true, false]);
    for (q, g) in img.px.chunks_exact_mut(4).zip(glow.chunks_exact(4)) {
        for c in 0..3 {
            q[c] = b(screen(f(q[c]), f(g[c]) * k * 1.6));
        }
    }
}

fn dreamy(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let k = p("amount") as f32 / 100.0;
    let lift = p("lift") as f32 / 100.0;
    let mut soft = img.px.clone();
    blur(&mut soft, w, h, px_len(img, p("radius")), [true, true, true, false]);
    for (q, s) in img.px.chunks_exact_mut(4).zip(soft.chunks_exact(4)) {
        for c in 0..3 {
            let v = screen(f(q[c]), f(s[c]) * 0.7 * k);
            q[c] = b(v * (1.0 - lift * 0.25) + lift * 0.25);
        }
    }
}

fn lens_fringe(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let a = px_len(img, p("amount"));
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let src = img.px.clone();
    let rmax = cx.hypot(cy);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let r = dx.hypot(dy) / rmax;
            let k = a * r * r / dx.hypot(dy).max(1.0);
            let i = (y * w + x) * 4;
            img.px[i] = b(sample(&src, w, h, cx + dx * (1.0 + k * 0.0) + dx * k, cy + dy + dy * k)[0]);
            img.px[i + 2] = b(sample(&src, w, h, cx + dx - dx * k, cy + dy - dy * k)[2]);
        }
    }
}

fn zoom_blur(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let amount = p("amount") as f32 / 100.0 * 0.25;
    let (cx, cy) = (p("center_x") as f32 / 100.0 * w as f32, p("center_y") as f32 / 100.0 * h as f32);
    let src = img.px.clone();
    let taps = 14;
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let mut sum = [0.0f32; 4];
            for t in 0..taps {
                let s = 1.0 - amount * t as f32 / taps as f32;
                let o = sample(&src, w, h, cx + dx * s, cy + dy * s);
                for c in 0..4 {
                    sum[c] += o[c];
                }
            }
            let i = (y * w + x) * 4;
            for c in 0..4 {
                img.px[i + c] = b(sum[c] / taps as f32);
            }
        }
    }
}

fn shine(img: &mut Img, p: P, secs: f64) {
    let (w, h) = (img.w as f32, img.h as f32);
    let every = p("every").max(0.2);
    let t = ((secs / every).fract()) as f32;
    let ang = (p("angle") as f32).to_radians();
    let (dx, dy) = (ang.cos(), ang.sin());
    let span = w * dx.abs() + h * dy.abs();
    let pos = -0.3 * span + t * 1.6 * span;
    let width = p("width") as f32 / 100.0 * w;
    let k = p("intensity") as f32 / 100.0;
    let (ox, oy) = (if dx < 0.0 { w } else { 0.0 }, if dy < 0.0 { h } else { 0.0 });
    each_px(img, |x, y, c| {
        let d = (x as f32 - ox) * dx + (y as f32 - oy) * dy;
        let s = (-(((d - pos) / width.max(1.0)).powi(2)) * 3.0).exp() * k;
        [screen(c[0], s), screen(c[1], s), screen(c[2], s * 0.95), c[3]]
    });
}

fn letterbox(img: &mut Img, p: P) {
    let (w, h) = (img.w as f32, img.h as f32);
    let ratio = p("ratio").clamp(0.3, 4.0) as f32;
    let col = rgb_param(p, "color");
    let k = p("opacity") as f32 / 100.0;
    let (bar_y, bar_x) = if ratio > w / h { ((h - w / ratio) / 2.0, 0.0) } else { (0.0, (w - h * ratio) / 2.0) };
    each_px(img, |x, y, c| {
        let (xf, yf) = (x as f32 + 0.5, y as f32 + 0.5);
        if yf < bar_y || yf > h - bar_y || xf < bar_x || xf > w - bar_x {
            [mix(c[0], col[0], k), mix(c[1], col[1], k), mix(c[2], col[2], k), mix(c[3], 1.0, k)]
        } else {
            c
        }
    });
}

fn speed_lines(img: &mut Img, p: P, secs: f64) {
    let (w, h) = (img.w as f32, img.h as f32);
    let k = p("amount") as f32 / 100.0;
    let n = p("lines").clamp(8.0, 400.0) as f32;
    let inner = p("inner") as f32 / 100.0;
    let col = rgb_param(p, "color");
    let step = (secs * p("speed").max(0.1)) as u32;
    let (cx, cy) = (w / 2.0, h / 2.0);
    let rmax = cx.hypot(cy);
    each_px(img, |x, y, c| {
        let (dx, dy) = (x as f32 - cx, y as f32 - cy);
        let a = (dy.atan2(dx) / (2.0 * PI) + 0.5) * n;
        let slot = a.floor() as u32;
        let on = hash(slot, step, 51) < 0.45;
        let thin = 1.0 - smooth(0.0, 0.5 * hash(slot, step, 52), (a.fract() - 0.5).abs());
        let start = inner + hash(slot, step, 53) * 0.25;
        let r = dx.hypot(dy) / rmax;
        let v = if on { thin * smooth(start, start + 0.15, r) * k } else { 0.0 };
        [mix(c[0], col[0], v), mix(c[1], col[1], v), mix(c[2], col[2], v), c[3]]
    });
}

fn prism(img: &mut Img, p: P, secs: f64) {
    let (w, h) = (img.w, img.h);
    let spread = px_len(img, p("spread"));
    let turn = secs as f32 * p("spin") as f32 * 0.5;
    let copies = p("copies").clamp(2.0, 6.0) as usize;
    let k = p("amount") as f32 / 100.0;
    let src = img.px.clone();
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let mut o = [f(src[i]), f(src[i + 1]), f(src[i + 2])];
            for j in 0..copies {
                let a = turn + j as f32 / copies as f32 * 2.0 * PI;
                let s = sample(&src, w, h, x as f32 + 0.5 + a.cos() * spread, y as f32 + 0.5 + a.sin() * spread);
                let hue = j % 3;
                o[hue] = screen(o[hue], s[hue] * 0.55 * k);
            }
            for c in 0..3 {
                img.px[i + c] = b(o[c]);
            }
        }
    }
}

fn viewfinder(img: &mut Img, p: P, secs: f64) {
    let (w, h) = (img.w as f32, img.h as f32);
    let k = p("opacity") as f32 / 100.0;
    let m = px_len(img, 70.0);
    let arm = px_len(img, 110.0);
    let th = px_len(img, 5.0).max(1.0);
    let dot_on = (secs * 1.0).fract() < 0.6;
    let (dot_x, dot_y, dot_r) = (m + px_len(img, 40.0), m + px_len(img, 45.0), px_len(img, 16.0));
    let cross = px_len(img, 36.0);
    each_px(img, |x, y, c| {
        let (xf, yf) = (x as f32, y as f32);
        let near = |v: f32, edge: f32| (v - edge).abs() < th;
        let corner = |cx: f32, cy: f32, sx: f32, sy: f32| {
            let (u, v) = ((xf - cx) * sx, (yf - cy) * sy);
            (u >= -th && u < arm && v.abs() < th) || (v >= -th && v < arm && u.abs() < th)
        };
        let mut white = corner(m, m, 1.0, 1.0) || corner(w - m, m, -1.0, 1.0) || corner(m, h - m, 1.0, -1.0) || corner(w - m, h - m, -1.0, -1.0);
        white |= (near(xf, w / 2.0) && (yf - h / 2.0).abs() < cross) || (near(yf, h / 2.0) && (xf - w / 2.0).abs() < cross);
        let red = dot_on && (xf - dot_x).hypot(yf - dot_y) < dot_r;
        if red {
            [mix(c[0], 0.95, k), mix(c[1], 0.1, k), mix(c[2], 0.1, k), c[3]]
        } else if white {
            [mix(c[0], 1.0, k * 0.9), mix(c[1], 1.0, k * 0.9), mix(c[2], 1.0, k * 0.9), c[3]]
        } else {
            c
        }
    });
}

// ---- beat and motion ----------------------------------------------------------------------------------

fn beat_zoom(img: &mut Img, p: P, secs: f64) {
    let pulse = beat(secs, p("bpm"), p("offset"), p("decay"));
    camera(img, 0.0, 0.0, 1.0 + pulse * p("amount") as f32 / 100.0, 0.0);
}

fn beat_shake(img: &mut Img, p: P, secs: f64) {
    let pulse = beat(secs, p("bpm"), p("offset"), p("decay"));
    let a = px_len(img, p("amount")) * pulse;
    let s = (secs * 40.0) as u32;
    let (dx, dy) = ((hash(s, 1, 61) - 0.5) * 2.0 * a, (hash(s, 2, 61) - 0.5) * 2.0 * a);
    camera(img, dx, dy, 1.0 + 0.04 * pulse * (p("amount") as f32 / 20.0).min(1.0), (hash(s, 3, 61) - 0.5) * 0.02 * pulse);
}

fn beat_flash(img: &mut Img, p: P, secs: f64) {
    let v = beat(secs, p("bpm"), p("offset"), p("decay")) * p("amount") as f32 / 100.0;
    let col = rgb_param(p, "color");
    each_px(img, |_, _, c| [mix(c[0], col[0], v), mix(c[1], col[1], v), mix(c[2], col[2], v), c[3]]);
}

fn impact(img: &mut Img, p: P, secs: f64) {
    let t = (secs - p("at")) as f32;
    if !(0.0..1.2).contains(&t) {
        return;
    }
    let k = p("amount") as f32 / 100.0;
    let e = (-t * 7.0).exp();
    let s = (secs * 50.0) as u32;
    let a = px_len(img, 30.0) * e * k;
    camera(img, (hash(s, 1, 71) - 0.5) * 2.0 * a, (hash(s, 2, 71) - 0.5) * 2.0 * a, 1.0 + 0.12 * e * k, 0.0);
    let flash = (-t * 14.0).exp() * 0.8 * k;
    each_px(img, |_, _, c| [mix(c[0], 1.0, flash), mix(c[1], 1.0, flash), mix(c[2], 1.0, flash), c[3]]);
}

fn slow_zoom(img: &mut Img, p: P, secs: f64) {
    let rate = p("speed") as f32 / 100.0;
    let z = (1.0 + rate * secs as f32).max(0.2);
    let z = if p("direction") < 0.0 { 1.0 / z } else { z }.max(1.0 / (1.0 + rate * 30.0));
    let (cx, cy) = ((p("center_x") as f32 / 100.0 - 0.5) * img.w as f32, (p("center_y") as f32 / 100.0 - 0.5) * img.h as f32);
    camera(img, -cx * (z - 1.0), -cy * (z - 1.0), z.max(1.0), 0.0);
}

// ---- particles ----------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Disc,
    Glow,
    Confetti,
    Streak,
    Star,
    Heart,
    Ring,
}

/// One kind of falling, rising or drifting particles drawn over the picture.
fn particles(img: &mut Img, p: P, secs: f64, kind: &str) {
    let (w, h) = (img.w as f32, img.h as f32);
    let t = secs as f32 * p("speed") as f32;
    let seed = p("seed") as u32;
    let count = p("count").clamp(1.0, 2000.0) as u32;
    let size = px_len(img, p("size")).max(1.0);
    let k = p("opacity") as f32 / 100.0;
    let tint = rgb_param(p, "color");
    let (shape, vy, drift): (Shape, f32, f32) = match kind {
        "snow" => (Shape::Disc, 0.08, 0.04),
        "rain" => (Shape::Streak, 0.9, 0.0),
        "confetti" => (Shape::Confetti, 0.16, 0.05),
        "sparkles" => (Shape::Star, 0.0, 0.0),
        "hearts" => (Shape::Heart, -0.1, 0.03),
        "bubbles" => (Shape::Ring, -0.07, 0.03),
        "fireflies" => (Shape::Glow, 0.0, 0.05),
        "embers" => (Shape::Glow, -0.12, 0.05),
        _ => (Shape::Disc, 0.01, 0.03), // dust
    };
    let wind = p("wind") as f32 / 100.0 * 0.15;
    let confetti_cols = [[1.0, 0.25, 0.35], [1.0, 0.8, 0.1], [0.2, 0.75, 1.0], [0.4, 0.9, 0.3], [0.85, 0.35, 1.0], [1.0, 0.55, 0.1]];
    let src_len = img.px.len();
    for i in 0..count {
        let r = |j: u32| hash(i, j, seed);
        let speed = 0.6 + r(1) * 0.8;
        let s = size * (0.45 + r(2) * 0.9);
        // Position: start anywhere, move with time, wrap round the picture.
        let mut x = r(3) + (t * (drift * (r(4) - 0.5) * 2.0 + wind)) + (t * (0.5 + r(5)) + r(6) * 6.0).sin() * drift * 0.3;
        let mut y = r(7) + t * vy * speed;
        if shape == Shape::Glow && vy == 0.0 {
            x += (t * 0.3 + r(8) * 9.0).sin() * 0.03;
            y += (t * 0.27 + r(9) * 9.0).cos() * 0.03;
        }
        let (px_, py_) = (x.rem_euclid(1.0) * (w + 4.0 * s) - 2.0 * s, y.rem_euclid(1.0) * (h + 4.0 * s) - 2.0 * s);
        let mut alpha = k;
        if shape == Shape::Star {
            alpha *= (0.5 + 0.5 * (t * 4.0 * (0.5 + r(10)) + r(11) * 6.28).sin()).powi(3);
        }
        if shape == Shape::Glow {
            alpha *= 0.4 + 0.6 * (0.5 + 0.5 * (t * 2.0 * (0.5 + r(12)) + r(13) * 6.28).sin());
        }
        if alpha < 0.01 {
            continue;
        }
        let col = match kind {
            "confetti" => confetti_cols[(r(14) * 6.0) as usize % 6],
            "embers" => [1.0, 0.45 + r(15) * 0.3, 0.1],
            _ => tint,
        };
        let turn = t * (r(16) - 0.5) * 6.0 + r(17) * 6.28;
        let (sn, cs) = (turn.sin(), turn.cos());
        let reach = match shape {
            Shape::Streak => s * 6.0,
            Shape::Glow | Shape::Star => s * 2.5,
            _ => s * 1.4,
        };
        let (x0, x1) = ((px_ - reach).max(0.0) as usize, ((px_ + reach).min(w - 1.0)).max(0.0) as usize);
        let (y0, y1) = ((py_ - reach).max(0.0) as usize, ((py_ + reach).min(h - 1.0)).max(0.0) as usize);
        for yy in y0..=y1 {
            for xx in x0..=x1 {
                let (dx, dy) = (xx as f32 + 0.5 - px_, yy as f32 + 0.5 - py_);
                let cover = match shape {
                    Shape::Disc => 1.0 - smooth(s * 0.35, s * 0.5, dx.hypot(dy)),
                    Shape::Glow => (-(dx.hypot(dy) / (s * 0.6)).powi(2)).exp(),
                    Shape::Ring => {
                        let d = dx.hypot(dy);
                        (1.0 - smooth(s * 0.04, s * 0.09, (d - s * 0.45).abs())) * 0.9 + (1.0 - smooth(0.0, s * 0.5, d)) * 0.12
                    }
                    Shape::Confetti => {
                        let (u, v) = (dx * cs + dy * sn, -dx * sn + dy * cs);
                        let flip = (t * 3.0 + r(18) * 6.0).sin().abs().max(0.15);
                        (1.0 - smooth(s * 0.35, s * 0.42, u.abs())) * (1.0 - smooth(s * 0.18 * flip, s * 0.24 * flip, v.abs()))
                    }
                    Shape::Streak => {
                        let along = dy + dx * 0.15;
                        let across = dx - dy * 0.15;
                        (1.0 - smooth(s * 0.05, s * 0.12, across.abs())) * (1.0 - smooth(s * 2.5, s * 3.5, along.abs())) * 0.6
                    }
                    Shape::Star => {
                        let core = (-(dx.hypot(dy) / (s * 0.18)).powi(2)).exp();
                        let ray = (-(dx / (s * 0.05)).powi(2)).exp() * (-(dy / (s * 1.6)).powi(2)).exp() + (-(dy / (s * 0.05)).powi(2)).exp() * (-(dx / (s * 1.6)).powi(2)).exp();
                        (core + ray).min(1.0)
                    }
                    Shape::Heart => {
                        let (u, v) = (dx / (s * 0.5), -dy / (s * 0.5) + 0.25);
                        let q = u * u + v * v - 1.0;
                        let inside = q * q * q - u * u * v * v * v;
                        1.0 - smooth(-0.02, 0.02, inside)
                    }
                };
                let a = (cover * alpha).clamp(0.0, 1.0);
                if a <= 0.003 {
                    continue;
                }
                let idx = (yy * img.w + xx) * 4;
                if idx + 3 >= src_len {
                    continue;
                }
                for c in 0..3 {
                    let v = f(img.px[idx + c]);
                    let o = if matches!(shape, Shape::Glow | Shape::Star) { screen(v, col[c] * a) } else { mix(v, col[c], a) };
                    img.px[idx + c] = b(o);
                }
            }
        }
    }
}

// ---- colour filters -----------------------------------------------------------------------------------

/// A filter is a small recipe: warmth, tint, colour strength, contrast, faded blacks, colour in the shadows and
/// highlights, and an optional black-and-white base. Its `amount` blends it with the picture.
struct Look {
    warm: f32,
    tint: f32,
    sat: f32,
    contrast: f32,
    fade: f32,
    shadows: [f32; 3],
    highlights: [f32; 3],
    mono: bool,
    gamma: f32,
}

const N: [f32; 3] = [0.0, 0.0, 0.0];

fn look(kind: &str) -> Option<Look> {
    let l = |warm, tint, sat, contrast, fade, shadows, highlights, mono, gamma| Look { warm, tint, sat, contrast, fade, shadows, highlights, mono, gamma };
    Some(match kind {
        "filter_teal_orange" => l(0.04, 0.0, 1.15, 0.15, 0.0, [-0.06, 0.03, 0.08], [0.08, 0.02, -0.06], false, 1.0),
        "filter_cyberpunk" => l(-0.05, 0.08, 1.3, 0.2, 0.02, [0.02, -0.04, 0.12], [0.1, -0.02, 0.1], false, 0.95),
        "filter_vintage" => l(0.08, 0.0, 0.75, -0.05, 0.08, [0.04, 0.02, -0.03], [0.05, 0.03, -0.04], false, 1.05),
        "filter_retro_70s" => l(0.12, 0.02, 0.85, 0.05, 0.06, [0.06, 0.02, -0.06], [0.06, 0.04, -0.08], false, 1.0),
        "filter_noir" => l(0.0, 0.0, 0.0, 0.35, 0.0, N, N, true, 1.05),
        "filter_moody" => l(-0.03, 0.0, 0.75, 0.12, 0.03, [-0.02, 0.01, 0.04], [0.02, 0.0, -0.02], false, 1.12),
        "filter_golden_hour" => l(0.15, 0.02, 1.1, 0.06, 0.0, [0.03, 0.0, -0.04], [0.1, 0.05, -0.06], false, 0.96),
        "filter_winter" => l(-0.12, 0.0, 0.85, 0.05, 0.02, [-0.02, 0.01, 0.06], [-0.03, 0.01, 0.05], false, 0.98),
        "filter_pastel" => l(0.02, 0.02, 0.7, -0.15, 0.12, [0.03, 0.02, 0.05], [0.02, 0.0, 0.03], false, 0.9),
        "filter_vivid" => l(0.02, 0.0, 1.45, 0.15, 0.0, N, N, false, 1.0),
        "filter_faded" => l(0.0, 0.0, 0.8, -0.12, 0.14, [0.01, 0.01, 0.03], N, false, 1.0),
        "filter_bleach_bypass" => l(0.0, 0.0, 0.45, 0.3, 0.0, N, N, false, 1.05),
        "filter_sepia" => l(0.0, 0.0, 0.0, 0.05, 0.04, [0.08, 0.04, -0.02], [0.1, 0.05, -0.04], true, 1.0),
        "filter_cinematic" => l(0.02, 0.0, 0.9, 0.12, 0.03, [-0.03, 0.02, 0.05], [0.05, 0.02, -0.03], false, 1.04),
        "filter_lomo" => l(0.03, 0.0, 1.35, 0.3, 0.0, [-0.02, 0.0, 0.05], [0.05, 0.04, -0.06], false, 1.05),
        "filter_cross_process" => l(0.0, -0.05, 1.2, 0.18, 0.0, [0.0, 0.05, 0.12], [0.1, 0.08, -0.12], false, 1.0),
        "filter_vaporwave" => l(-0.02, 0.1, 1.25, 0.0, 0.06, [0.08, -0.02, 0.14], [0.06, -0.04, 0.12], false, 0.95),
        "filter_matte" => l(0.0, 0.0, 0.9, -0.05, 0.12, [0.01, 0.01, 0.02], N, false, 1.02),
        "filter_rosy" => l(0.05, 0.08, 1.0, 0.0, 0.04, [0.05, 0.0, 0.03], [0.06, 0.0, 0.03], false, 0.96),
        "filter_mint" => l(-0.05, -0.06, 0.95, 0.0, 0.05, [-0.02, 0.05, 0.03], [-0.02, 0.04, 0.02], false, 0.97),
        "filter_instant" => l(0.06, 0.02, 0.85, 0.05, 0.1, [0.0, 0.03, 0.06], [0.06, 0.04, -0.03], false, 0.98),
        "filter_night_city" => l(-0.06, 0.04, 1.2, 0.2, 0.0, [0.0, 0.0, 0.08], [0.1, 0.03, 0.0], false, 1.08),
        "filter_desert" => l(0.18, 0.0, 0.9, 0.08, 0.03, [0.05, 0.02, -0.04], [0.08, 0.04, -0.08], false, 0.97),
        "filter_forest" => l(-0.03, -0.08, 1.05, 0.1, 0.02, [-0.02, 0.04, 0.0], [0.0, 0.03, -0.03], false, 1.04),
        "filter_mono_contrast" => l(0.0, 0.0, 0.0, 0.55, 0.0, N, N, true, 1.0),
        "filter_tropical" => l(0.05, -0.03, 1.35, 0.1, 0.0, [-0.02, 0.04, 0.06], [0.06, 0.04, -0.04], false, 0.97),
        "filter_autumn" => l(0.12, 0.0, 1.1, 0.08, 0.02, [0.04, 0.0, -0.04], [0.08, 0.02, -0.08], false, 1.0),
        "filter_food" => l(0.08, 0.0, 1.25, 0.08, 0.0, N, [0.04, 0.02, -0.02], false, 0.95),
        "filter_soft_portrait" => l(0.04, 0.03, 0.92, -0.08, 0.04, [0.03, 0.01, 0.0], [0.04, 0.02, 0.0], false, 0.93),
        _ => return None,
    })
}

#[cfg(test)]
pub(crate) fn filter_kinds() -> &'static [&'static str] {
    &["filter_teal_orange", "filter_cyberpunk", "filter_vintage", "filter_retro_70s", "filter_noir", "filter_moody", "filter_golden_hour", "filter_winter", "filter_pastel", "filter_vivid", "filter_faded", "filter_bleach_bypass", "filter_sepia", "filter_cinematic", "filter_lomo", "filter_cross_process", "filter_vaporwave", "filter_matte", "filter_rosy", "filter_mint", "filter_instant", "filter_night_city", "filter_desert", "filter_forest", "filter_mono_contrast", "filter_tropical", "filter_autumn", "filter_food", "filter_soft_portrait"]
}

fn apply_look(img: &mut Img, lk: &Look, amount: f32, lomo_vignette: bool) {
    let (w, h) = (img.w as f32, img.h as f32);
    each_px(img, |x, y, c| {
        let mut o = [c[0], c[1], c[2]];
        if lk.mono {
            let l = luma(o[0], o[1], o[2]);
            o = [l, l, l];
        }
        o[0] += lk.warm * 0.5;
        o[2] -= lk.warm * 0.5;
        o[1] -= lk.tint * 0.3;
        o[0] += lk.tint * 0.15;
        o[2] += lk.tint * 0.15;
        let l = luma(o[0], o[1], o[2]);
        for v in o.iter_mut() {
            *v = l + (*v - l) * lk.sat;
        }
        let ct = 1.0 + lk.contrast * 1.5;
        for (i, v) in o.iter_mut().enumerate() {
            let mut q = ((*v - 0.5) * ct + 0.5).clamp(0.0, 1.0);
            q = q.powf(lk.gamma);
            let lw = 1.0 - smooth(0.0, 0.55, l);
            let hi = smooth(0.45, 1.0, l);
            q += lk.shadows[i] * lw + lk.highlights[i] * hi;
            q = lk.fade + q * (1.0 - lk.fade);
            *v = q;
        }
        if lomo_vignette {
            let d = ((x as f32 / w - 0.5) * 2.0).hypot((y as f32 / h - 0.5) * 2.0) / 1.414;
            let k = 1.0 - smooth(0.4, 1.0, d) * 0.55;
            for v in o.iter_mut() {
                *v *= k;
            }
        }
        [mix(c[0], o[0], amount), mix(c[1], o[1], amount), mix(c[2], o[2], amount), c[3]]
    });
}

/// Apply one of the style effects; None when `kind` is not one of them.
pub(crate) fn apply(kind: &str, p: P, img: &mut Img, secs: f64) -> Option<Outcome> {
    let out = Outcome::default();
    match kind {
        "glitch_fx" => glitch(img, p, secs),
        "vhs" => vhs(img, p, secs),
        "film_grain" => film_grain(img, p, secs),
        "scanlines" => scanlines(img, p, secs),
        "tv_static" => tv_static(img, p, secs),
        "old_film" => old_film(img, p, secs),
        "rgb_shake" => rgb_shake(img, p, secs),
        "halftone" => halftone(img, p),
        "duotone" => duotone(img, p),
        "cartoon" => cartoon(img, p),
        "thermal" => thermal(img, p),
        "night_vision" => night_vision(img, p, secs),
        "xray" => xray(img, p, secs),
        "film_burn" => film_burn(img, p, secs),
        "halation" => halation(img, p),
        "dreamy" => dreamy(img, p),
        "lens_fringe" => lens_fringe(img, p),
        "zoom_blur" => zoom_blur(img, p),
        "shine" => shine(img, p, secs),
        "letterbox" => letterbox(img, p),
        "speed_lines" => speed_lines(img, p, secs),
        "prism" => prism(img, p, secs),
        "viewfinder" => viewfinder(img, p, secs),
        "beat_zoom" => beat_zoom(img, p, secs),
        "beat_shake" => beat_shake(img, p, secs),
        "beat_flash" => beat_flash(img, p, secs),
        "impact" => impact(img, p, secs),
        "slow_zoom" => slow_zoom(img, p, secs),
        "snow" | "rain" | "confetti" | "sparkles" | "hearts" | "bubbles" | "fireflies" | "embers" | "dust" => particles(img, p, secs, kind),
        other => {
            let lk = look(other)?;
            apply_look(img, &lk, p("amount") as f32 / 100.0, other == "filter_lomo");
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 96;
    const H: usize = 64;

    /// A test picture: a left-to-right ramp in red, top-to-bottom in green, blue in a square.
    fn picture() -> Vec<u8> {
        let mut px = vec![0u8; W * H * 4];
        for y in 0..H {
            for x in 0..W {
                let i = (y * W + x) * 4;
                px[i] = (x * 255 / (W - 1)) as u8;
                px[i + 1] = (y * 255 / (H - 1)) as u8;
                px[i + 2] = if (30..60).contains(&x) && (20..44).contains(&y) { 220 } else { 40 };
                px[i + 3] = 255;
            }
        }
        px
    }

    fn defaults(kind: &str) -> Vec<(String, f64)> {
        lara_core::effects::find(kind).unwrap_or_else(|| panic!("{kind} is in the catalogue")).params.iter().map(|q| (q.name.to_string(), q.default)).collect()
    }

    fn run(kind: &str, extra: &[(&str, f64)], secs: f64) -> Vec<u8> {
        let mut px = picture();
        let d = defaults(kind);
        let p = |n: &str| extra.iter().find(|(k, _)| *k == n).map(|(_, v)| *v).or_else(|| d.iter().find(|(k, _)| k == n).map(|(_, v)| *v)).unwrap_or(0.0);
        apply(kind, &p, &mut Img { w: W, h: H, px: &mut px }, secs).unwrap_or_else(|| panic!("{kind} is known"));
        px
    }

    fn diff(a: &[u8], b: &[u8]) -> f64 {
        a.iter().zip(b).map(|(x, y)| (*x as f64 - *y as f64).abs()).sum::<f64>() / a.len() as f64
    }

    #[test]
    fn every_style_effect_changes_the_picture_and_keeps_its_size() {
        let base = picture();
        for kind in lara_core::effects::EFFECTS.iter().filter(|e| e.group.starts_with("Style") || e.group == "Filters" || e.group == "Party and particles").map(|e| e.kind.to_string()) {
            // Effects that happen at a moment are looked at at that moment.
            let secs = match kind.as_str() {
                "impact" | "beat_zoom" | "beat_shake" | "beat_flash" => 0.05,
                "glitch_fx" => 0.0,
                "slow_zoom" => 4.0,
                _ => 0.7,
            };
            let extra: &[(&str, f64)] = match kind.as_str() {
                "glitch_fx" => &[("amount", 100.0)],
                _ => &[],
            };
            let out = run(&kind, extra, secs);
            assert_eq!(out.len(), base.len(), "{kind}");
            assert!(diff(&out, &base) > 0.05, "{kind} left the picture unchanged");
        }
    }

    #[test]
    fn filters_at_zero_amount_do_nothing_and_noir_is_grey() {
        let base = picture();
        for k in filter_kinds() {
            assert!(diff(&run(k, &[("amount", 0.0)], 0.0), &base) < 0.01, "{k}");
        }
        let noir = run("filter_noir", &[], 0.0);
        for q in noir.chunks_exact(4) {
            assert!((q[0] as i32 - q[1] as i32).abs() <= 1 && (q[1] as i32 - q[2] as i32).abs() <= 1);
        }
        let warm = run("filter_golden_hour", &[], 0.0);
        let red = |px: &[u8]| px.chunks_exact(4).map(|q| q[0] as f64 - q[2] as f64).sum::<f64>();
        assert!(red(&warm) > red(&base), "golden hour is warmer");
    }

    #[test]
    fn beats_land_on_the_beat() {
        assert!(beat(0.0, 120.0, 0.0, 60.0) > 0.99);
        assert!(beat(0.5, 120.0, 0.0, 60.0) > 0.99, "120 a minute is every half second");
        assert!(beat(0.25, 120.0, 0.0, 60.0) < 0.2);
        // The flash is bright on the beat and gone between beats.
        let on = run("beat_flash", &[], 0.0);
        let off = run("beat_flash", &[], 0.3);
        let bright = |px: &[u8]| px.chunks_exact(4).map(|q| q[0] as f64 + q[1] as f64 + q[2] as f64).sum::<f64>();
        assert!(bright(&on) > bright(&off) * 1.3);
    }

    #[test]
    fn letterbox_paints_bars_only_at_top_and_bottom() {
        let out = run("letterbox", &[("ratio", 2.39)], 0.0);
        let at = |x: usize, y: usize| { let i = (y * W + x) * 4; [out[i], out[i + 1], out[i + 2]] };
        assert_eq!(at(10, 1), [0, 0, 0]);
        assert_eq!(at(10, H - 2), [0, 0, 0]);
        let mid = picture();
        let i = ((H / 2) * W + 10) * 4;
        assert_eq!(at(10, H / 2), [mid[i], mid[i + 1], mid[i + 2]]);
    }

    #[test]
    fn particles_move_with_time() {
        for k in ["snow", "rain", "confetti", "hearts", "embers"] {
            let (a, b) = (run(k, &[], 0.5), run(k, &[], 1.5));
            assert!(diff(&a, &b) > 0.05, "{k} does not move");
        }
    }
}
