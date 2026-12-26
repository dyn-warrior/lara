//! Picture effects. Each one changes the pixels of a single clip's picture before it is
//! placed on the frame. Written for Lara from the plain description of what each effect does.

use std::f32::consts::PI;

/// A picture being worked on: red, green, blue, alpha for each pixel, row by row.
pub struct Img<'a> {
    pub w: usize,
    pub h: usize,
    pub px: &'a mut Vec<u8>,
}

/// What `apply` tells the caller.
#[derive(Default, Clone, Copy)]
pub struct Outcome {
    /// Some pixels may now be see-through.
    pub alpha: bool,
}

type P<'a> = &'a dyn Fn(&str) -> f64;

pub(crate) fn f(v: u8) -> f32 {
    v as f32 / 255.0
}
pub(crate) fn b(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}
pub(crate) fn luma(r: f32, g: f32, bl: f32) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * bl
}
pub(crate) fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    if e1 <= e0 {
        return if x >= e1 { 1.0 } else { 0.0 };
    }
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn rgb_to_hsv(r: f32, g: f32, bl: f32) -> (f32, f32, f32) {
    let mx = r.max(g).max(bl);
    let mn = r.min(g).min(bl);
    let d = mx - mn;
    let h = if d == 0.0 {
        0.0
    } else if mx == r {
        60.0 * (((g - bl) / d).rem_euclid(6.0))
    } else if mx == g {
        60.0 * ((bl - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, if mx == 0.0 { 0.0 } else { d / mx }, mx)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let c = v * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, bl) = match hp as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    (r + m, g + m, bl + m)
}

fn hue_gap(a: f32, b: f32) -> f32 {
    let d = (a - b).abs() % 360.0;
    d.min(360.0 - d)
}

/// Change every pixel's colour with `op`, which works on values from 0 to 1.
pub(crate) fn each(img: &mut Img, op: impl Fn(f32, f32, f32) -> (f32, f32, f32)) {
    for p in img.px.chunks_exact_mut(4) {
        let (r, g, bl) = op(f(p[0]), f(p[1]), f(p[2]));
        p[0] = b(r);
        p[1] = b(g);
        p[2] = b(bl);
    }
}

/// Change every pixel by its position as well.
pub(crate) fn each_at(img: &mut Img, op: impl Fn(usize, usize, [f32; 4]) -> [f32; 4]) {
    let w = img.w;
    for (i, p) in img.px.chunks_exact_mut(4).enumerate() {
        let o = op(i % w, i / w, [f(p[0]), f(p[1]), f(p[2]), f(p[3])]);
        for k in 0..4 {
            p[k] = b(o[k]);
        }
    }
}

pub(crate) fn sample(src: &[u8], w: usize, h: usize, x: f32, y: f32) -> [f32; 4] {
    let x = (x - 0.5).clamp(0.0, (w - 1) as f32);
    let y = (y - 0.5).clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (tx, ty) = (x - x0 as f32, y - y0 as f32);
    let at = |x: usize, y: usize, c: usize| src[(y * w + x) * 4 + c] as f32 / 255.0;
    let mut o = [0.0; 4];
    for c in 0..4 {
        let top = at(x0, y0, c) * (1.0 - tx) + at(x1, y0, c) * tx;
        let bottom = at(x0, y1, c) * (1.0 - tx) + at(x1, y1, c) * tx;
        o[c] = top * (1.0 - ty) + bottom * ty;
    }
    o
}

/// Move pixels: each output pixel is read from the place `from` says.
pub(crate) fn remap(img: &mut Img, from: impl Fn(f32, f32) -> (f32, f32)) {
    let (w, h) = (img.w, img.h);
    let src = img.px.clone();
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = from(x as f32 + 0.5, y as f32 + 0.5);
            let o = sample(&src, w, h, sx, sy);
            let i = (y * w + x) * 4;
            for c in 0..4 {
                img.px[i + c] = b(o[c]);
            }
        }
    }
}

/// One pass of a box blur along rows (`horizontal`) or columns, on the channels in `mask`.
pub(crate) fn box_pass(px: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool, mask: [bool; 4]) {
    if r == 0 {
        return;
    }
    let (len, lines) = if horizontal { (w, h) } else { (h, w) };
    let stride = if horizontal { 4 } else { w * 4 };
    let mut line = vec![0u8; len];
    for c in 0..4 {
        if !mask[c] {
            continue;
        }
        for l in 0..lines {
            let base = if horizontal { l * w * 4 } else { l * 4 } + c;
            for i in 0..len {
                line[i] = px[base + i * stride];
            }
            let win = (2 * r + 1) as u32;
            let mut sum: u32 = 0;
            for k in -(r as i64)..=(r as i64) {
                sum += line[k.clamp(0, len as i64 - 1) as usize] as u32;
            }
            for i in 0..len {
                px[base + i * stride] = ((sum + win / 2) / win) as u8;
                let add = (i + r + 1).min(len - 1);
                let sub = (i as i64 - r as i64).max(0) as usize;
                sum = sum + line[add] as u32 - line[sub] as u32;
            }
        }
    }
}

/// A soft blur: three box passes each way look like a Gaussian.
pub(crate) fn blur(px: &mut [u8], w: usize, h: usize, radius: f32, mask: [bool; 4]) {
    let r = ((radius / 1.7).round() as usize).min(w.max(h) / 2);
    for _ in 0..3 {
        box_pass(px, w, h, r, true, mask);
        box_pass(px, w, h, r, false, mask);
    }
}

/// How many pixels a distance given for a 1920-wide picture is at this picture's size.
pub(crate) fn px_len(img: &Img, at_1920: f64) -> f32 {
    at_1920 as f32 * img.w as f32 / 1920.0
}

pub(crate) fn rgb_param(p: P, prefix: &str) -> [f32; 3] {
    [p(&format!("{prefix}_r")) as f32 / 255.0, p(&format!("{prefix}_g")) as f32 / 255.0, p(&format!("{prefix}_b")) as f32 / 255.0]
}

pub(crate) fn hash(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263) ^ seed.wrapping_mul(2246822519);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
}

/// Apply one effect. `secs` is the time since the clip began, for effects that move.
pub fn apply(kind: &str, p: P, img: &mut Img, secs: f64) -> Outcome {
    apply_with(kind, p, img, secs, &crate::effects3::EffectCtx::default())
}

/// Like `apply`, for effects that also need to know about the clip they are on (its name, time, the words to show).
pub fn apply_with(kind: &str, p: P, img: &mut Img, secs: f64, ctx: &crate::effects3::EffectCtx) -> Outcome {
    let mut out = Outcome::default();
    let (w, h) = (img.w, img.h);
    if w < 2 || h < 2 {
        return out;
    }
    match kind {
        // ---- colour ----------------------------------------------------------------------
        "brightness_contrast" => {
            let (br, co) = (p("brightness") as f32 / 100.0, p("contrast") as f32 / 100.0);
            let k = if co >= 0.0 { 1.0 + co * 3.0 } else { 1.0 + co };
            each(img, |r, g, bl| {
                let a = |v: f32| (v + br * 0.5 - 0.5) * k + 0.5;
                (a(r), a(g), a(bl))
            });
        }
        "color_adjust" => {
            let (br, co) = (p("brightness") as f32 / 100.0, p("contrast") as f32 / 100.0);
            let (hue, sat) = (p("hue") as f32, p("saturation") as f32 / 100.0);
            let k = if co >= 0.0 { 1.0 + co * 3.0 } else { 1.0 + co };
            each(img, |r, g, bl| {
                let (hh, s, v) = rgb_to_hsv(r, g, bl);
                let (r, g, bl) = hsv_to_rgb(hh + hue, (s * sat).clamp(0.0, 1.0), v);
                let a = |v: f32| (v + br * 0.5 - 0.5) * k + 0.5;
                (a(r), a(g), a(bl))
            });
        }
        "levels" => {
            let (ib, iw) = (p("in_black") as f32 / 255.0, p("in_white") as f32 / 255.0);
            let (ob, ow) = (p("out_black") as f32 / 255.0, p("out_white") as f32 / 255.0);
            let inv = 1.0 / p("gamma").max(0.05) as f32;
            let span = (iw - ib).max(0.001);
            each(img, |r, g, bl| {
                let a = |v: f32| ob + ((v - ib) / span).clamp(0.0, 1.0).powf(inv) * (ow - ob);
                (a(r), a(g), a(bl))
            });
        }
        "gamma" => {
            let inv = 1.0 / p("gamma").max(0.05) as f32;
            each(img, |r, g, bl| (r.powf(inv), g.powf(inv), bl.powf(inv)));
        }
        "tint" => {
            let (k, lo, hi) = (p("amount") as f32 / 100.0, rgb_param(p, "black"), rgb_param(p, "white"));
            each(img, |r, g, bl| {
                let l = luma(r, g, bl);
                let m = |c: usize, v: f32| v + (lo[c] + (hi[c] - lo[c]) * l - v) * k;
                (m(0, r), m(1, g), m(2, bl))
            });
        }
        "black_white" => {
            let k = p("amount") as f32 / 100.0;
            each(img, |r, g, bl| {
                let l = luma(r, g, bl);
                (r + (l - r) * k, g + (l - g) * k, bl + (l - bl) * k)
            });
        }
        "invert" => {
            let k = p("amount") as f32 / 100.0;
            each(img, |r, g, bl| (r + (1.0 - 2.0 * r) * k, g + (1.0 - 2.0 * g) * k, bl + (1.0 - 2.0 * bl) * k));
        }
        "vignette" => {
            let (amount, size, soft) = (p("amount") as f32 / 100.0, p("size") as f32 / 100.0, p("softness") as f32 / 100.0);
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            each_at(img, |x, y, c| {
                let (dx, dy) = ((x as f32 - cx) / cx, (y as f32 - cy) / cy);
                let d = (dx * dx + dy * dy).sqrt() / 1.414;
                let edge = smooth(size * 0.9, size * 0.9 + 0.05 + soft * 0.9, d);
                let k = 1.0 - amount * edge;
                [c[0] * k, c[1] * k, c[2] * k, c[3]]
            });
        }
        "color_wheels" => {
            let g = |n: &str| p(n) as f32 / 100.0;
            let lift = [g("lift_r"), g("lift_g"), g("lift_b")];
            let gam = [g("gamma_r"), g("gamma_g"), g("gamma_b")];
            let gain = [g("gain_r"), g("gain_g"), g("gain_b")];
            let sat = p("saturation") as f32 / 100.0;
            each(img, |r, gg, bl| {
                let ch = |c: usize, v: f32| (v * (1.0 + gain[c]) + lift[c] * 0.5).max(0.0).powf(1.0 / (1.0 + gam[c]).max(0.1));
                let (r, gg, bl) = (ch(0, r), ch(1, gg), ch(2, bl));
                let l = luma(r, gg, bl);
                (l + (r - l) * sat, l + (gg - l) * sat, l + (bl - l) * sat)
            });
        }
        "cdl" => {
            let (s, o, pw) = ([p("slope_r"), p("slope_g"), p("slope_b")], [p("offset_r"), p("offset_g"), p("offset_b")], [p("power_r"), p("power_g"), p("power_b")]);
            let sat = p("saturation") as f32;
            each(img, |r, gg, bl| {
                let ch = |c: usize, v: f32| (v * s[c] as f32 + o[c] as f32 / 100.0).max(0.0).powf(pw[c] as f32);
                let (r, gg, bl) = (ch(0, r), ch(1, gg), ch(2, bl));
                let l = luma(r, gg, bl);
                (l + (r - l) * sat, l + (gg - l) * sat, l + (bl - l) * sat)
            });
        }
        "channel_mix" => {
            let m = |n: &str| p(n) as f32 / 100.0;
            let (rr, rg, rb, gr, gg, gb, br, bg, bb) = (m("rr"), m("rg"), m("rb"), m("gr"), m("gg"), m("gb"), m("br"), m("bg"), m("bb"));
            each(img, |r, g, bl| (r * rr + g * rg + bl * rb, r * gr + g * gg + bl * gb, r * br + g * bg + bl * bb));
        }
        "keep_one_colour" => {
            let (hue, range, soft, invert) = (p("hue") as f32, p("range") as f32, p("softness") as f32, p("invert") > 0.5);
            each(img, |r, g, bl| {
                let (hh, s, v) = rgb_to_hsv(r, g, bl);
                let near = 1.0 - smooth(range, range + soft.max(0.5), hue_gap(hh, hue));
                let keep = if invert { 1.0 - near } else { near };
                let _ = (s, v);
                let l = luma(r, g, bl);
                (l + (r - l) * keep, l + (g - l) * keep, l + (bl - l) * keep)
            });
        }
        "swap_colour" => {
            let (from, range, to, sat) = (p("from_hue") as f32, p("range") as f32, p("to_hue") as f32, p("saturation") as f32 / 100.0);
            each(img, |r, g, bl| {
                let (hh, s, v) = rgb_to_hsv(r, g, bl);
                let k = 1.0 - smooth(range * 0.7, range + 1.0, hue_gap(hh, from));
                if k <= 0.0 || s < 0.05 {
                    return (r, g, bl);
                }
                let (nr, ng, nb) = hsv_to_rgb(hh + (to - from), (s * sat).clamp(0.0, 1.0), v);
                (r + (nr - r) * k, g + (ng - g) * k, bl + (nb - bl) * k)
            });
        }
        "extract" => {
            let (lo, hi, soft) = (p("black_in") as f32 / 255.0, p("white_in") as f32 / 255.0, p("softness") as f32 / 255.0);
            each(img, |r, g, bl| {
                let v = smooth(lo - soft * 0.5, hi + soft * 0.5 + 0.001, luma(r, g, bl));
                (v, v, v)
            });
        }
        "posterize" => {
            let n = p("levels").clamp(2.0, 255.0) as f32 - 1.0;
            each(img, |r, g, bl| ((r * n).round() / n, (g * n).round() / n, (bl * n).round() / n));
        }
        "limiter" => {
            let (lo, hi) = (p("min") as f32 / 255.0, p("max") as f32 / 255.0);
            each(img, |r, g, bl| (r.clamp(lo, hi), g.clamp(lo, hi), bl.clamp(lo, hi)));
        }
        // ---- blur and sharpen ------------------------------------------------------------
        "gaussian_blur" => {
            let r = px_len(img, p("radius"));
            blur(img.px, w, h, r, [true, true, true, false]);
        }
        "directional_blur" => {
            let len = px_len(img, p("length")).max(0.0);
            let a = (p("angle") as f32).to_radians();
            let (dx, dy) = (a.cos(), a.sin());
            let taps = (len.round() as i32).clamp(1, 64);
            remap_average(img, taps, |t| (dx * len * t, dy * len * t));
        }
        "sharpen" => {
            let amount = p("amount") as f32 / 100.0;
            unsharp(img, 1.5, amount * 2.0, 0.0);
        }
        "fine_sharpen" => {
            let (amount, radius, thr) = (p("amount") as f32 / 100.0, px_len(img, p("radius")), p("threshold") as f32 / 255.0);
            unsharp(img, radius, amount, thr);
        }
        "colour_blur" => {
            for (c, name) in ["red", "green", "blue"].iter().enumerate() {
                let r = px_len(img, p(name));
                let mut mask = [false; 4];
                mask[c] = true;
                blur(img.px, w, h, r, mask);
            }
        }
        // ---- stylise ---------------------------------------------------------------------
        "mosaic" => {
            let blocks = p("blocks").clamp(2.0, 400.0) as usize;
            let bw = (w / blocks).max(1);
            let bh = bw;
            let src = img.px.clone();
            for by in (0..h).step_by(bh) {
                for bx in (0..w).step_by(bw) {
                    let (x1, y1) = ((bx + bw).min(w), (by + bh).min(h));
                    let mut sum = [0u32; 4];
                    for y in by..y1 {
                        for x in bx..x1 {
                            for c in 0..4 {
                                sum[c] += src[(y * w + x) * 4 + c] as u32;
                            }
                        }
                    }
                    let n = ((x1 - bx) * (y1 - by)) as u32;
                    for y in by..y1 {
                        for x in bx..x1 {
                            for c in 0..4 {
                                img.px[(y * w + x) * 4 + c] = (sum[c] / n) as u8;
                            }
                        }
                    }
                }
            }
        }
        "edge_lines" => {
            let (k, invert, mixv) = (p("strength") as f32 / 25.0, p("invert") > 0.5, p("mix") as f32 / 100.0);
            let src = img.px.clone();
            let l = |x: i64, y: i64| {
                let (x, y) = (x.clamp(0, w as i64 - 1) as usize, y.clamp(0, h as i64 - 1) as usize);
                let i = (y * w + x) * 4;
                luma(f(src[i]), f(src[i + 1]), f(src[i + 2]))
            };
            for y in 0..h {
                for x in 0..w {
                    let (xi, yi) = (x as i64, y as i64);
                    let gx = -l(xi - 1, yi - 1) - 2.0 * l(xi - 1, yi) - l(xi - 1, yi + 1) + l(xi + 1, yi - 1) + 2.0 * l(xi + 1, yi) + l(xi + 1, yi + 1);
                    let gy = -l(xi - 1, yi - 1) - 2.0 * l(xi, yi - 1) - l(xi + 1, yi - 1) + l(xi - 1, yi + 1) + 2.0 * l(xi, yi + 1) + l(xi + 1, yi + 1);
                    let e = ((gx * gx + gy * gy).sqrt() * k).clamp(0.0, 1.0);
                    let v = if invert { e } else { 1.0 - e };
                    let i = (y * w + x) * 4;
                    for c in 0..3 {
                        img.px[i + c] = b(f(src[i + c]) * (1.0 - mixv) + v * mixv);
                    }
                }
            }
        }
        "emboss" => {
            let a = (p("direction") as f32).to_radians();
            let (dx, dy) = (a.cos().round() as i64, a.sin().round() as i64);
            let relief = p("relief") as f32;
            let keep = p("keep_color") > 0.5;
            let src = img.px.clone();
            for y in 0..h {
                for x in 0..w {
                    let at = |ox: i64, oy: i64| {
                        let (xx, yy) = ((x as i64 + ox).clamp(0, w as i64 - 1) as usize, (y as i64 + oy).clamp(0, h as i64 - 1) as usize);
                        let i = (yy * w + xx) * 4;
                        [f(src[i]), f(src[i + 1]), f(src[i + 2])]
                    };
                    let (a1, a2) = (at(dx, dy), at(-dx, -dy));
                    let i = (y * w + x) * 4;
                    let o = at(0, 0);
                    for c in 0..3 {
                        let d = (a1[c] - a2[c]) * relief;
                        img.px[i + c] = b(if keep { o[c] + d } else { 0.5 + d });
                    }
                }
            }
        }
        "median" => {
            let src = img.px.clone();
            for y in 0..h {
                for x in 0..w {
                    for c in 0..3 {
                        let mut v = [0u8; 9];
                        let mut n = 0;
                        for oy in -1i64..=1 {
                            for ox in -1i64..=1 {
                                let (xx, yy) = ((x as i64 + ox).clamp(0, w as i64 - 1) as usize, (y as i64 + oy).clamp(0, h as i64 - 1) as usize);
                                v[n] = src[(yy * w + xx) * 4 + c];
                                n += 1;
                            }
                        }
                        v.sort_unstable();
                        img.px[(y * w + x) * 4 + c] = v[4];
                    }
                }
            }
        }
        "noise" => {
            let (amount, colour) = (p("amount") as f32 / 100.0, p("color") > 0.5);
            let seed = (secs * 24.0) as u32;
            each_at(img, |x, y, c| {
                let (x, y) = (x as u32, y as u32);
                let n0 = (hash(x, y, seed) - 0.5) * amount;
                let (n1, n2) = if colour { ((hash(x, y, seed + 7) - 0.5) * amount, (hash(x, y, seed + 13) - 0.5) * amount) } else { (n0, n0) };
                [c[0] + n0, c[1] + n1, c[2] + n2, c[3]]
            });
        }
        "strobe" => {
            let (period, duty) = (p("period").max(0.02), p("flash").clamp(0.0, 1.0));
            let phase = (secs % period) / period;
            if phase < duty {
                let col = rgb_param(p, "color");
                each(img, |_, _, _| (col[0], col[1], col[2]));
            }
        }
        // ---- transform -------------------------------------------------------------------
        "flip_horizontal" => remap(img, |x, y| (w as f32 - x, y)),
        "flip_vertical" => remap(img, |x, y| (x, h as f32 - y)),
        "crop" => {
            let (l, r, t, bt) = (p("left") as f32 / 100.0 * w as f32, p("right") as f32 / 100.0 * w as f32, p("top") as f32 / 100.0 * h as f32, p("bottom") as f32 / 100.0 * h as f32);
            let feather = px_len(img, p("feather")).max(0.5);
            each_at(img, |x, y, c| {
                let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
                let d = (x - l).min(w as f32 - r - x).min(y - t).min(h as f32 - bt - y);
                let a = smooth(0.0, feather, d);
                [c[0], c[1], c[2], c[3] * a]
            });
            out.alpha = true;
        }
        "rounded_corners" => {
            let rad = p("radius") as f32 / 100.0 * (w.min(h) as f32 / 2.0);
            let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
            each_at(img, |x, y, c| {
                let (px, py) = ((x as f32 + 0.5 - hw).abs() - (hw - rad), (y as f32 + 0.5 - hh).abs() - (hh - rad));
                let d = (px.max(0.0).powi(2) + py.max(0.0).powi(2)).sqrt() - rad;
                [c[0], c[1], c[2], c[3] * (0.5 - d).clamp(0.0, 1.0)]
            });
            out.alpha = true;
        }
        "offset" => {
            let (dx, dy) = (p("x") as f32 / 100.0 * w as f32, p("y") as f32 / 100.0 * h as f32);
            let src = img.px.clone();
            for y in 0..h {
                for x in 0..w {
                    let sx = (x as f32 - dx).rem_euclid(w as f32) as usize % w;
                    let sy = (y as f32 - dy).rem_euclid(h as f32) as usize % h;
                    let (i, j) = ((y * w + x) * 4, (sy * w + sx) * 4);
                    img.px[i..i + 4].copy_from_slice(&src[j..j + 4]);
                }
            }
        }
        "mirror" => {
            let a = (p("angle") as f32).to_radians();
            let (nx, ny) = (a.cos(), a.sin());
            let (cx, cy) = (p("center_x") as f32 / 100.0 * w as f32, p("center_y") as f32 / 100.0 * h as f32);
            remap(img, |x, y| {
                let d = (x - cx) * nx + (y - cy) * ny;
                if d > 0.0 { (x - 2.0 * d * nx, y - 2.0 * d * ny) } else { (x, y) }
            });
        }
        "shake" => {
            let (amp, speed) = (px_len(img, p("amount")), p("speed") as f32);
            let t = secs as f32 * speed;
            let dx = amp * ((t * 6.1 + 1.0).sin() + (t * 13.7).sin() * 0.5) / 1.5;
            let dy = amp * ((t * 7.3 + 2.0).sin() + (t * 17.9 + 4.0).sin() * 0.5) / 1.5;
            remap(img, |x, y| (x - dx, y - dy));
        }
        // ---- distort ---------------------------------------------------------------------
        "twirl" => {
            let (angle, radius) = (p("angle") as f32, p("radius") as f32 / 100.0 * w.min(h) as f32 / 2.0);
            let (cx, cy) = (p("center_x") as f32 / 100.0 * w as f32, p("center_y") as f32 / 100.0 * h as f32);
            remap(img, |x, y| {
                let (dx, dy) = (x - cx, y - cy);
                let r = (dx * dx + dy * dy).sqrt();
                if r >= radius || radius <= 0.0 {
                    return (x, y);
                }
                let a = (angle * (1.0 - r / radius).powi(2)).to_radians();
                let (s, c) = a.sin_cos();
                (cx + dx * c - dy * s, cy + dx * s + dy * c)
            });
        }
        "magnify" => {
            let (amount, radius) = (p("amount") as f32 / 100.0, p("radius") as f32 / 100.0 * w.min(h) as f32 / 2.0);
            let (cx, cy) = (p("center_x") as f32 / 100.0 * w as f32, p("center_y") as f32 / 100.0 * h as f32);
            remap(img, |x, y| {
                let (dx, dy) = (x - cx, y - cy);
                let r = (dx * dx + dy * dy).sqrt();
                if r >= radius {
                    return (x, y);
                }
                let k = 1.0 / (1.0 + (amount - 1.0) * (1.0 - smooth(radius * 0.8, radius, r)));
                (cx + dx * k, cy + dy * k)
            });
        }
        "bulge" => {
            let (amount, radius) = (p("amount") as f32 / 100.0 * 0.8, p("radius") as f32 / 100.0 * w.min(h) as f32 / 2.0);
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            remap(img, |x, y| {
                let (dx, dy) = (x - cx, y - cy);
                let r = (dx * dx + dy * dy).sqrt();
                if r >= radius || radius <= 0.0 {
                    return (x, y);
                }
                let n = r / radius;
                let k = 1.0 - amount * (1.0 - n * n);
                (cx + dx * k, cy + dy * k)
            });
        }
        "waves" => {
            let (amp, len, speed, vertical) = (px_len(img, p("height")), px_len(img, p("length")).max(2.0), p("speed") as f32, p("vertical") > 0.5);
            let t = secs as f32 * speed;
            remap(img, |x, y| {
                if vertical {
                    (x + amp * (2.0 * PI * (y / len + t)).sin(), y)
                } else {
                    (x, y + amp * (2.0 * PI * (x / len + t)).sin())
                }
            });
        }
        "lens_curve" => {
            let k = p("curvature") as f32 / 100.0;
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            remap(img, |x, y| {
                let (nx, ny) = ((x - cx) / cx, (y - cy) / cy);
                let f = 1.0 + k * (nx * nx + ny * ny);
                (cx + (x - cx) * f, cy + (y - cy) * f)
            });
        }
        // ---- keying ----------------------------------------------------------------------
        "color_key" => {
            let (key, tol, soft) = (rgb_param(p, "key"), p("tolerance") as f32 / 100.0, p("softness") as f32 / 100.0);
            each_at(img, |_, _, c| {
                let d = ((c[0] - key[0]).powi(2) + (c[1] - key[1]).powi(2) + (c[2] - key[2]).powi(2)).sqrt() / 1.732;
                [c[0], c[1], c[2], c[3] * smooth(tol, tol + soft + 0.001, d)]
            });
            out.alpha = true;
        }
        "chroma_key" => {
            let key = rgb_param(p, "key");
            let (sim, smo, spill) = (p("similarity") as f32 / 100.0, p("smoothness") as f32 / 100.0, p("spill") as f32 / 100.0);
            let cbcr = |r: f32, g: f32, bl: f32| (-0.1146 * r - 0.3854 * g + 0.5 * bl, 0.5 * r - 0.4542 * g - 0.0458 * bl);
            let (kb, kr) = cbcr(key[0], key[1], key[2]);
            each_at(img, |_, _, c| {
                let (cb, cr) = cbcr(c[0], c[1], c[2]);
                let d = ((cb - kb).powi(2) + (cr - kr).powi(2)).sqrt();
                let a = smooth(sim * 0.5, sim * 0.5 + smo * 0.5 + 0.001, d);
                let mut g = c[1];
                if spill > 0.0 {
                    let other = c[0].max(c[2]);
                    if key[1] >= key[0] && key[1] >= key[2] && g > other {
                        g = g + (other - g) * spill;
                    }
                }
                [c[0], g, c[2], c[3] * a]
            });
            out.alpha = true;
        }
        "brightness_key" => {
            let (thr, tol, bright) = (p("threshold") as f32 / 100.0, p("tolerance") as f32 / 100.0 + 0.001, p("keep_dark") < 0.5);
            each_at(img, |_, _, c| {
                let l = luma(c[0], c[1], c[2]);
                let a = if bright { smooth(thr - tol, thr + tol, l) } else { 1.0 - smooth(thr - tol, thr + tol, l) };
                [c[0], c[1], c[2], c[3] * a]
            });
            out.alpha = true;
        }
        "opacity_amount" => {
            let (op, inv) = (p("opacity") as f32 / 100.0, p("invert") > 0.5);
            each_at(img, |_, _, c| [c[0], c[1], c[2], (if inv { 1.0 - c[3] } else { c[3] }) * op]);
            out.alpha = true;
        }
        // ---- lights and generate ---------------------------------------------------------
        "rgb_split" => {
            let d = px_len(img, p("distance"));
            let a = (p("angle") as f32).to_radians();
            let (dx, dy) = (a.cos() * d, a.sin() * d);
            let src = img.px.clone();
            for y in 0..h {
                for x in 0..w {
                    let r = sample(&src, w, h, x as f32 + 0.5 - dx, y as f32 + 0.5 - dy)[0];
                    let bl = sample(&src, w, h, x as f32 + 0.5 + dx, y as f32 + 0.5 + dy)[2];
                    let i = (y * w + x) * 4;
                    img.px[i] = b(r);
                    img.px[i + 2] = b(bl);
                }
            }
        }
        "glow" => {
            let (thr, radius, amount) = (p("threshold") as f32 / 255.0, px_len(img, p("radius")), p("intensity") as f32 / 100.0);
            let mut bright = img.px.clone();
            for q in bright.chunks_exact_mut(4) {
                let l = luma(f(q[0]), f(q[1]), f(q[2]));
                let k = smooth(thr, (thr + 0.2).min(1.0), l);
                for c in 0..3 {
                    q[c] = b(f(q[c]) * k);
                }
            }
            blur(&mut bright, w, h, radius, [true, true, true, false]);
            for (q, g) in img.px.chunks_exact_mut(4).zip(bright.chunks_exact(4)) {
                for c in 0..3 {
                    q[c] = b(f(q[c]) + f(g[c]) * amount);
                }
            }
        }
        "gradient" => {
            let (a, bcol) = (rgb_param(p, "start"), rgb_param(p, "end"));
            let (blend, radial, ang) = (p("blend") as f32 / 100.0, p("radial") > 0.5, (p("angle") as f32).to_radians());
            let (dx, dy) = (ang.cos(), ang.sin());
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            let reach = (cx * dx.abs() + cy * dy.abs()).max(1.0);
            each_at(img, |x, y, c| {
                let (px, py) = (x as f32 - cx, y as f32 - cy);
                let t = if radial { ((px * px + py * py).sqrt() / (cx.hypot(cy))).clamp(0.0, 1.0) } else { ((px * dx + py * dy) / reach * 0.5 + 0.5).clamp(0.0, 1.0) };
                let m = |i: usize| a[i] + (bcol[i] - a[i]) * t;
                [c[0] + (m(0) - c[0]) * blend, c[1] + (m(1) - c[1]) * blend, c[2] + (m(2) - c[2]) * blend, c[3]]
            });
        }
        "gradient4" => {
            let (tl, tr, bl, br) = (rgb_param(p, "tl"), rgb_param(p, "tr"), rgb_param(p, "bl"), rgb_param(p, "br"));
            let blend = p("blend") as f32 / 100.0;
            each_at(img, |x, y, c| {
                let (u, v) = (x as f32 / (w - 1) as f32, y as f32 / (h - 1) as f32);
                let m = |i: usize| (tl[i] * (1.0 - u) + tr[i] * u) * (1.0 - v) + (bl[i] * (1.0 - u) + br[i] * u) * v;
                [c[0] + (m(0) - c[0]) * blend, c[1] + (m(1) - c[1]) * blend, c[2] + (m(2) - c[2]) * blend, c[3]]
            });
        }
        other => {
            if let Some(o) = crate::effects2::apply(other, p, img, secs) {
                out = o;
            } else if let Some(o) = crate::effects3::apply(other, p, img, secs, ctx) {
                out = o;
            } else if let Some(o) = crate::effects4::apply(other, p, img, secs) {
                out = o;
            }
        }
    }
    out
}

fn remap_average(img: &mut Img, taps: i32, offset: impl Fn(f32) -> (f32, f32)) {
    let (w, h) = (img.w, img.h);
    let src = img.px.clone();
    let n = (taps * 2 + 1) as f32;
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0.0f32; 4];
            for k in -taps..=taps {
                let (ox, oy) = offset(k as f32 / taps as f32);
                let s = sample(&src, w, h, x as f32 + 0.5 + ox, y as f32 + 0.5 + oy);
                for c in 0..4 {
                    sum[c] += s[c];
                }
            }
            let i = (y * w + x) * 4;
            for c in 0..4 {
                img.px[i + c] = b(sum[c] / n);
            }
        }
    }
}

/// Add back the difference between a picture and its blur, where it is bigger than `threshold`.
fn unsharp(img: &mut Img, radius: f32, amount: f32, threshold: f32) {
    let (w, h) = (img.w, img.h);
    let mut soft = img.px.clone();
    blur(&mut soft, w, h, radius, [true, true, true, false]);
    for (p, s) in img.px.chunks_exact_mut(4).zip(soft.chunks_exact(4)) {
        for c in 0..3 {
            let d = f(p[c]) - f(s[c]);
            if d.abs() >= threshold {
                p[c] = b(f(p[c]) + d * amount);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: usize, h: usize, rgba: [u8; 4]) -> Vec<u8> {
        rgba.iter().copied().cycle().take(w * h * 4).collect()
    }
    fn run(kind: &str, params: &[(&str, f64)], px: &mut Vec<u8>, w: usize, h: usize) -> Outcome {
        let p = |n: &str| params.iter().find(|(k, _)| *k == n).map_or(0.0, |(_, v)| *v);
        apply(kind, &p, &mut Img { w, h, px }, 0.0)
    }

    #[test]
    fn invert_and_black_white() {
        let mut px = solid(8, 8, [255, 0, 0, 255]);
        run("invert", &[("amount", 100.0)], &mut px, 8, 8);
        assert_eq!(&px[..3], &[0, 255, 255]);
        let mut px = solid(8, 8, [255, 0, 0, 255]);
        run("black_white", &[("amount", 100.0)], &mut px, 8, 8);
        assert!(px[0] == px[1] && px[1] == px[2] && px[0] > 40 && px[0] < 70);
    }

    #[test]
    fn brightness_moves_the_picture() {
        let mut px = solid(8, 8, [100, 100, 100, 255]);
        run("brightness_contrast", &[("brightness", 50.0), ("contrast", 0.0)], &mut px, 8, 8);
        assert!(px[0] > 100);
        let mut px = solid(8, 8, [100, 100, 100, 255]);
        run("brightness_contrast", &[("brightness", -50.0), ("contrast", 0.0)], &mut px, 8, 8);
        assert!(px[0] < 100);
    }

    #[test]
    fn blur_spreads_an_edge() {
        let mut px = vec![0u8; 32 * 32 * 4];
        for y in 0..32 {
            for x in 16..32 {
                px[(y * 32 + x) * 4..(y * 32 + x) * 4 + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        run("gaussian_blur", &[("radius", 400.0)], &mut px, 32, 32);
        let at = |x: usize| px[(16 * 32 + x) * 4];
        assert!(at(14) > 5 && at(14) < 250 && at(17) > 5 && at(17) < 250, "{} {}", at(14), at(17));
        assert!(at(0) < at(14) && at(14) < at(17));
    }

    #[test]
    fn keying_makes_the_key_colour_see_through() {
        let mut px = solid(8, 8, [0, 255, 0, 255]);
        let out = run("color_key", &[("key_r", 0.0), ("key_g", 255.0), ("key_b", 0.0), ("tolerance", 20.0), ("softness", 10.0)], &mut px, 8, 8);
        assert!(out.alpha && px[3] == 0);
        let mut px = solid(8, 8, [255, 0, 0, 255]);
        run("color_key", &[("key_r", 0.0), ("key_g", 255.0), ("key_b", 0.0), ("tolerance", 20.0), ("softness", 10.0)], &mut px, 8, 8);
        assert_eq!(px[3], 255);
    }

    #[test]
    fn flips_and_mosaic_and_mirror() {
        let mut px = vec![0u8; 8 * 4 * 4];
        for y in 0..4 {
            px[(y * 8) * 4..(y * 8) * 4 + 4].copy_from_slice(&[255, 0, 0, 255]);
        }
        run("flip_horizontal", &[], &mut px, 8, 4);
        assert_eq!(px[(7) * 4], 255);
        assert_eq!(px[0], 0);
        let mut px = solid(16, 16, [10, 20, 30, 255]);
        run("mosaic", &[("blocks", 4.0)], &mut px, 16, 16);
        assert_eq!(&px[..3], &[10, 20, 30]);
        let mut px = vec![0u8; 8 * 8 * 4];
        for y in 0..8 {
            for x in 0..4 {
                px[(y * 8 + x) * 4..(y * 8 + x) * 4 + 4].copy_from_slice(&[200, 0, 0, 255]);
            }
        }
        run("mirror", &[("angle", 0.0), ("center_x", 50.0), ("center_y", 50.0)], &mut px, 8, 8);
        assert_eq!(px[(3 * 8 + 6) * 4], 200);
    }

    #[test]
    fn every_effect_runs_without_panicking() {
        let all = ["brightness_contrast", "color_adjust", "levels", "gamma", "tint", "black_white", "invert", "vignette", "color_wheels", "cdl", "channel_mix", "keep_one_colour", "swap_colour", "extract", "posterize", "limiter", "gaussian_blur", "directional_blur", "sharpen", "fine_sharpen", "colour_blur", "mosaic", "edge_lines", "emboss", "median", "noise", "strobe", "flip_horizontal", "flip_vertical", "crop", "rounded_corners", "offset", "mirror", "shake", "twirl", "magnify", "bulge", "waves", "lens_curve", "color_key", "chroma_key", "brightness_key", "opacity_amount", "rgb_split", "glow", "gradient", "gradient4"];
        for k in all {
            let mut px = solid(33, 21, [90, 140, 60, 255]);
            run(k, &[("radius", 5.0), ("length", 8.0), ("blocks", 6.0), ("height", 4.0), ("amount", 50.0), ("levels", 4.0), ("gamma", 1.0), ("in_white", 255.0), ("out_white", 255.0), ("saturation", 100.0)], &mut px, 33, 21);
            assert_eq!(px.len(), 33 * 21 * 4, "{k}");
        }
    }
}
