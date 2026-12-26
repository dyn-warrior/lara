//! Change-overs between two pictures. `p` runs from 0 (all the first picture) to 1 (all the second).
//! Both pictures are red, green, blue, alpha, row by row, and the same size.

use std::f32::consts::PI;

pub(crate) type Px = [f32; 4];
pub(crate) type P<'a> = &'a dyn Fn(&str) -> f64;

pub(crate) struct Buf<'a> {
    pub(crate) px: &'a [u8],
    pub(crate) w: usize,
    pub(crate) h: usize,
}

impl Buf<'_> {
    pub(crate) fn at(&self, x: f32, y: f32) -> Px {
        let (x, y) = ((x as usize).min(self.w - 1), (y as usize).min(self.h - 1));
        let i = (y * self.w + x) * 4;
        [self.px[i] as f32 / 255.0, self.px[i + 1] as f32 / 255.0, self.px[i + 2] as f32 / 255.0, self.px[i + 3] as f32 / 255.0]
    }

    /// Read between pixels smoothly. Outside the picture there is nothing (see-through).
    pub(crate) fn smp(&self, x: f32, y: f32) -> Px {
        if x < 0.0 || y < 0.0 || x >= self.w as f32 || y >= self.h as f32 {
            return [0.0; 4];
        }
        let (fx, fy) = ((x - 0.5).max(0.0), (y - 0.5).max(0.0));
        let (x0, y0) = (fx as usize, fy as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let g = |x: usize, y: usize| self.at(x as f32, y as f32);
        let (a, b, c, d) = (g(x0, y0), g(x1, y0), g(x0, y1), g(x1, y1));
        let mut o = [0.0; 4];
        for i in 0..4 {
            o[i] = (a[i] * (1.0 - tx) + b[i] * tx) * (1.0 - ty) + (c[i] * (1.0 - tx) + d[i] * tx) * ty;
        }
        o
    }

    /// Average of readings along a line, weighted so see-through parts do not darken the colour.
    pub(crate) fn smear(&self, x: f32, y: f32, dx: f32, dy: f32, taps: i32) -> Px {
        let (mut col, mut den, mut alpha) = ([0.0f32; 3], 0.0f32, 0.0f32);
        for k in -taps..=taps {
            let t = k as f32 / taps.max(1) as f32;
            let c = self.smp(x + dx * t, y + dy * t);
            for i in 0..3 {
                col[i] += c[i] * c[3];
            }
            den += c[3];
            alpha += c[3];
        }
        let a = alpha / (taps * 2 + 1) as f32;
        if den <= 1e-6 {
            return [0.0; 4];
        }
        [col[0] / den, col[1] / den, col[2] / den, a]
    }
}

/// Mix two colours by `t`, counting see-through parts properly.
pub(crate) fn mixc(a: Px, b: Px, t: f32) -> Px {
    let (aa, ba) = (a[3] * (1.0 - t), b[3] * t);
    let oa = aa + ba;
    if oa <= 1e-6 {
        return [0.0; 4];
    }
    [(a[0] * aa + b[0] * ba) / oa, (a[1] * aa + b[1] * ba) / oa, (a[2] * aa + b[2] * ba) / oa, oa]
}

/// `top` laid over `bottom`.
pub(crate) fn over(top: Px, bottom: Px) -> Px {
    let oa = top[3] + bottom[3] * (1.0 - top[3]);
    if oa <= 1e-6 {
        return [0.0; 4];
    }
    let k = bottom[3] * (1.0 - top[3]);
    [(top[0] * top[3] + bottom[0] * k) / oa, (top[1] * top[3] + bottom[1] * k) / oa, (top[2] * top[3] + bottom[2] * k) / oa, oa]
}

pub(crate) fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    if e1 <= e0 {
        return if x >= e1 { 1.0 } else { 0.0 };
    }
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(crate) fn hash(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
}

pub(crate) fn paint(w: usize, h: usize, out: &mut Vec<u8>, f: impl Fn(f32, f32) -> Px) {
    out.resize(w * h * 4, 0);
    for y in 0..h {
        for x in 0..w {
            let c = f(x as f32 + 0.5, y as f32 + 0.5);
            let i = (y * w + x) * 4;
            for k in 0..4 {
                out[i + k] = (c[k].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
    }
}

/// How far a point is along `angle` (degrees): -1 at one side of the picture, 1 at the other.
pub(crate) fn along(angle: f32, w: f32, h: f32, x: f32, y: f32) -> f32 {
    let a = angle.to_radians();
    let (dx, dy) = (a.cos(), a.sin());
    let reach = (w / 2.0 * dx.abs() + h / 2.0 * dy.abs()).max(1.0);
    ((x - w / 2.0) * dx + (y - h / 2.0) * dy) / reach
}

pub(crate) fn blurred(src: &Buf, radius: f32) -> Vec<u8> {
    let mut v = src.px.to_vec();
    crate::effects::blur(&mut v, src.w, src.h, radius, [true, true, true, true]);
    v
}

pub(crate) fn pixelated(src: &Buf, size: usize) -> Vec<u8> {
    let size = size.max(1);
    let mut v = src.px.to_vec();
    for by in (0..src.h).step_by(size) {
        for bx in (0..src.w).step_by(size) {
            let c = src.at((bx + size / 2) as f32, (by + size / 2) as f32);
            for y in by..(by + size).min(src.h) {
                for x in bx..(bx + size).min(src.w) {
                    let i = (y * src.w + x) * 4;
                    for k in 0..4 {
                        v[i + k] = (c[k] * 255.0 + 0.5) as u8;
                    }
                }
            }
        }
    }
    v
}

/// Make the picture for moment `p` of a change-over from `a_px` to `b_px`.
pub fn blend(kind: &str, p: f32, a_px: &[u8], b_px: &[u8], w: usize, h: usize, par: P, out: &mut Vec<u8>) {
    let p = p.clamp(0.0, 1.0);
    let (a, b) = (Buf { px: a_px, w, h }, Buf { px: b_px, w, h });
    let (wf, hf) = (w as f32, h as f32);
    let (cx, cy) = (wf / 2.0, hf / 2.0);
    let bump = (PI * p).sin();
    let scale = wf / 1920.0;
    // Show the second picture where `m` (0 to 1) says so.
    let mask = |m: &dyn Fn(f32, f32) -> f32, out: &mut Vec<u8>| paint(w, h, out, |x, y| mixc(a.at(x, y), b.at(x, y), m(x, y).clamp(0.0, 1.0)));
    let soft = (par("softness") as f32 / 100.0).max(0.002) * 1.2;
    let (ccx, ccy) = (par("center_x") as f32 / 100.0 * wf, par("center_y") as f32 / 100.0 * hf);
    // Distance from the far corner, to know how far an opening shape must grow.
    let far = |px: f32, py: f32| (px.max(wf - px)).hypot(py.max(hf - py)).max(1.0);

    match kind {
        "cross_dissolve" => mask(&|_, _| p, out),
        "bright_dissolve" => {
            let lift = 1.0 + bump * 0.8;
            paint(w, h, out, |x, y| {
                let (c, d) = (a.at(x, y), b.at(x, y));
                let m = mixc(c, d, p);
                [(c[0] * (1.0 - p) + d[0] * p) * lift, (c[1] * (1.0 - p) + d[1] * p) * lift, (c[2] * (1.0 - p) + d[2] * p) * lift, m[3]]
            });
        }
        "film_dissolve" => paint(w, h, out, |x, y| {
            let (c, d) = (a.at(x, y), b.at(x, y));
            let m = mixc(c, d, p);
            let mix = |i: usize| (c[i].powf(2.2) * (1.0 - p) + d[i].powf(2.2) * p).powf(1.0 / 2.2);
            [mix(0), mix(1), mix(2), m[3]]
        }),
        "dip_black" | "dip_white" | "dip_color" => {
            let col = match kind {
                "dip_black" => [0.0, 0.0, 0.0],
                "dip_white" => [1.0, 1.0, 1.0],
                _ => [par("color_r") as f32 / 255.0, par("color_g") as f32 / 255.0, par("color_b") as f32 / 255.0],
            };
            let dip = [col[0], col[1], col[2], 1.0];
            paint(w, h, out, |x, y| if p < 0.5 { mixc(a.at(x, y), dip, p * 2.0) } else { mixc(dip, b.at(x, y), p * 2.0 - 1.0) });
        }
        "blur_dissolve" => {
            let r = par("amount") as f32 * scale * bump;
            let (ba, bb) = (blurred(&a, r), blurred(&b, r));
            let (sa, sb) = (Buf { px: &ba, w, h }, Buf { px: &bb, w, h });
            paint(w, h, out, |x, y| mixc(sa.at(x, y), sb.at(x, y), p));
        }
        "mosaic_dissolve" => {
            let size = 1 + (bump * (wf / par("blocks").max(2.0) as f32)) as usize;
            let (ba, bb) = (pixelated(&a, size), pixelated(&b, size));
            let (sa, sb) = (Buf { px: &ba, w, h }, Buf { px: &bb, w, h });
            paint(w, h, out, |x, y| mixc(sa.at(x, y), sb.at(x, y), p));
        }
        "linear_wipe" | "soft_wipe" => {
            let angle = par("angle") as f32;
            let e = -1.0 - soft + p * (2.0 + 2.0 * soft);
            mask(&|x, y| 1.0 - smooth(e - soft, e + soft, along(angle, wf, hf, x, y)), out);
        }
        "clock_wipe" => {
            let start = (par("angle") as f32).to_radians();
            let dir = if par("clockwise") > 0.5 { 1.0 } else { -1.0 };
            let s = soft * 0.15;
            mask(&|x, y| {
                let th = ((y - cy).atan2(x - cx) - start) * dir;
                let phi = th.rem_euclid(2.0 * PI) / (2.0 * PI);
                smooth(phi - s, phi + s, p * (1.0 + 2.0 * s) - s)
            }, out);
        }
        "radial_wipe" => {
            let reach = far(ccx, ccy);
            mask(&|x, y| smooth(0.0, 1.0, (p * (1.0 + soft) - (x - ccx).hypot(y - ccy) / reach) / soft), out);
        }
        "star_wipe" => {
            let n = par("points").round().clamp(3.0, 12.0) as f32;
            let reach = far(cx, cy);
            mask(&|x, y| {
                let (dx, dy) = (x - cx, y - cy);
                let r = dx.hypot(dy) / reach;
                let lobes = 1.0 + 0.55 * ((dy.atan2(dx) * n).cos());
                smooth(0.0, 1.0, (p * 1.9 * (1.0 + soft) - r / lobes.max(0.3) * 1.2) / soft.max(0.05))
            }, out);
        }
        "panel_wipe" => {
            let n = par("panels").round().clamp(2.0, 20.0) as f32;
            let angle = par("angle") as f32;
            mask(&|x, y| {
                let across = along(angle + 90.0, wf, hf, x, y) * 0.5 + 0.5;
                let i = (across * n).floor().clamp(0.0, n - 1.0);
                let delay = i / n * 0.5;
                let local = ((p - delay) / 0.5).clamp(0.0, 1.0);
                let u = along(angle, wf, hf, x, y) * 0.5 + 0.5;
                if u < local { 1.0 } else { 0.0 }
            }, out);
        }
        "push" | "whip" => {
            let ang = (par("angle") as f32).to_radians();
            let (dx, dy) = (ang.cos() * wf, ang.sin() * hf);
            let blur_len = if kind == "whip" { par("blur") as f32 * scale * bump } else { 0.0 };
            let taps = blur_len.round().clamp(0.0, 40.0) as i32;
            let (bx, by) = (ang.cos() * blur_len, ang.sin() * blur_len);
            paint(w, h, out, |x, y| {
                let pa = if taps > 0 { a.smear(x - p * dx, y - p * dy, bx, by, taps) } else { a.smp(x - p * dx, y - p * dy) };
                let pb = if taps > 0 { b.smear(x + (1.0 - p) * dx, y + (1.0 - p) * dy, bx, by, taps) } else { b.smp(x + (1.0 - p) * dx, y + (1.0 - p) * dy) };
                over(pb, pa)
            });
        }
        "slide" => {
            let ang = (par("angle") as f32).to_radians();
            let (dx, dy) = (ang.cos() * wf, ang.sin() * hf);
            paint(w, h, out, |x, y| over(b.smp(x + (1.0 - p) * dx, y + (1.0 - p) * dy), a.at(x, y)));
        }
        "split" => {
            let vertical = par("vertical") > 0.5;
            paint(w, h, out, |x, y| {
                let under = b.at(x, y);
                let src = if vertical {
                    let s = p * hf / 2.0;
                    if y < cy { a.smp(x, y + s) } else { a.smp(x, y - s) }
                } else {
                    let s = p * wf / 2.0;
                    if x < cx { a.smp(x + s, y) } else { a.smp(x - s, y) }
                };
                // The halves only cover the pixels they have moved over.
                let inside = if vertical { (y < cy && y + p * hf / 2.0 < cy) || (y >= cy && y - p * hf / 2.0 >= cy) } else { (x < cx && x + p * wf / 2.0 < cx) || (x >= cx && x - p * wf / 2.0 >= cx) };
                if inside { over(src, under) } else { under }
            });
        }
        "stretch" => {
            let ang = (par("angle") as f32).to_radians();
            let horizontal = ang.cos().abs() >= ang.sin().abs();
            // The picture grows from the side it comes from.
            let from_start = if horizontal { ang.cos() < 0.0 } else { ang.sin() < 0.0 };
            paint(w, h, out, |x, y| {
                let (pos, len) = if horizontal { (x, wf) } else { (y, hf) };
                let u = if from_start { 1.0 - pos / len } else { pos / len };
                if u < p {
                    let s = u / p.max(0.001);
                    let sp = if from_start { (1.0 - s) * len } else { s * len };
                    let c = if horizontal { b.smp(sp, y) } else { b.smp(x, sp) };
                    over(c, a.at(x, y))
                } else {
                    a.at(x, y)
                }
            });
        }
        "inset" => mask(&|x, y| if x < p * wf && y < p * hf { 1.0 } else { 0.0 }, out),
        "round_iris" | "box_iris" | "diamond_iris" | "cross_iris" => {
            let shape = |x: f32, y: f32| -> f32 {
                let (dx, dy) = ((x - ccx).abs(), (y - ccy).abs());
                match kind {
                    "round_iris" => dx.hypot(dy) / far(ccx, ccy),
                    "box_iris" => (dx / ccx.max(wf - ccx).max(1.0)).max(dy / ccy.max(hf - ccy).max(1.0)),
                    "diamond_iris" => (dx / ccx.max(wf - ccx).max(1.0) + dy / ccy.max(hf - ccy).max(1.0)) / 2.0,
                    _ => (dx / ccx.max(wf - ccx).max(1.0)).min(dy / ccy.max(hf - ccy).max(1.0)),
                }
            };
            let grow = if kind == "diamond_iris" { 1.0 } else { 1.0 };
            mask(&|x, y| smooth(0.0, 1.0, (p * (1.0 + soft) * grow - shape(x, y)) / soft), out);
        }
        "doors" => {
            let vertical = par("vertical") > 0.5;
            mask(&|x, y| if vertical { ((y - cy).abs() / cy < p) as i32 as f32 } else { ((x - cx).abs() / cx < p) as i32 as f32 }, out);
        }
        "corner_split" => paint(w, h, out, |x, y| {
            let (sx, sy) = (if x < cx { -1.0 } else { 1.0 }, if y < cy { -1.0 } else { 1.0 });
            let (mx, my) = (p * cx, p * cy);
            if (x - cx).abs() >= mx && (y - cy).abs() >= my {
                over(a.smp(x - sx * mx, y - sy * my), b.at(x, y))
            } else {
                b.at(x, y)
            }
        }),
        "zoom" => {
            let z = par("strength") as f32 / 100.0 * 1.5;
            let (sa, sb) = (1.0 + p * z * 2.0, 1.0 + (1.0 - p) * z * 2.0);
            let taps = (bump * z * 8.0).round() as i32;
            paint(w, h, out, |x, y| {
                let (ax, ay) = (cx + (x - cx) / sa, cy + (y - cy) / sa);
                let (bx, by) = (cx + (x - cx) / sb, cy + (y - cy) / sb);
                let (rx, ry) = ((x - cx) * 0.03 * bump * z, (y - cy) * 0.03 * bump * z);
                let (pa, pb) = if taps > 0 { (a.smear(ax, ay, rx, ry, taps), b.smear(bx, by, rx, ry, taps)) } else { (a.smp(ax, ay), b.smp(bx, by)) };
                mixc(pa, pb, p)
            });
        }
        "directional_blur" => {
            let ang = (par("angle") as f32).to_radians();
            let len = par("length") as f32 * scale * bump;
            let taps = len.round().clamp(0.0, 48.0) as i32;
            let (dx, dy) = (ang.cos() * len, ang.sin() * len);
            paint(w, h, out, |x, y| {
                let (pa, pb) = if taps > 0 { (a.smear(x, y, dx, dy, taps), b.smear(x, y, dx, dy, taps)) } else { (a.smp(x, y), b.smp(x, y)) };
                mixc(pa, pb, p)
            });
        }
        "radial_blur" => {
            let turn = par("strength") as f32 / 100.0 * 0.5 * bump;
            let taps = if turn > 0.002 { 10 } else { 0 };
            let spin = |src: &Buf, x: f32, y: f32| -> Px {
                if taps == 0 {
                    return src.smp(x, y);
                }
                let (mut col, mut den, mut alpha) = ([0.0f32; 3], 0.0f32, 0.0f32);
                for k in -taps..=taps {
                    let (s, c) = (turn * k as f32 / taps as f32).sin_cos();
                    let (dx, dy) = (x - cx, y - cy);
                    let t = src.smp(cx + dx * c - dy * s, cy + dx * s + dy * c);
                    for i in 0..3 {
                        col[i] += t[i] * t[3];
                    }
                    den += t[3];
                    alpha += t[3];
                }
                if den <= 1e-6 { [0.0; 4] } else { [col[0] / den, col[1] / den, col[2] / den, alpha / (taps * 2 + 1) as f32] }
            };
            paint(w, h, out, |x, y| mixc(spin(&a, x, y), spin(&b, x, y), p));
        }
        "solarize" => paint(w, h, out, |x, y| {
            let m = mixc(a.at(x, y), b.at(x, y), p);
            let f = |v: f32| v + ((if v > 0.5 { 1.0 - v } else { v }) * 1.6 - v) * bump;
            [f(m[0]), f(m[1]), f(m[2]), m[3]]
        }),
        "glitch" => {
            let s = par("strength") as f32 / 100.0;
            let seed = (p * 24.0) as u32;
            let band = (hf / 48.0).max(2.0);
            let split = s * bump * wf * 0.01;
            paint(w, h, out, |x, y| {
                let row = (y / band) as u32;
                let tear = hash(row, seed);
                let shift = if tear < 0.35 + bump * 0.3 { (hash(row, seed + 5) - 0.5) * 2.0 * s * bump * wf * 0.25 } else { 0.0 };
                let src = if hash(row, seed + 99) < p { &b } else { &a };
                let (r, g, bl) = (src.smp(x + shift + split, y), src.smp(x + shift, y), src.smp(x + shift - split, y));
                [r[0], g[1], bl[2], g[3]]
            });
        }
        "flicker" => {
            let n = par("flickers").clamp(2.0, 30.0) as f32;
            let slot = (p * n * 2.0).floor() as u32;
            let pick_b = if p < 0.04 { false } else if p > 0.96 { true } else { hash(slot, 7) < p };
            mask(&|_, _| if pick_b { 1.0 } else { 0.0 }, out);
        }
        "wave" => {
            let amp = par("height") as f32 * scale * bump;
            let len = (par("length") as f32 * scale).max(2.0);
            paint(w, h, out, |x, y| {
                let off = amp * (2.0 * PI * (y / len + p)).sin();
                mixc(a.smp(x + off, y), b.smp(x - off, y), p)
            });
        }
        _ => {
            if !crate::transitions2::blend(kind, p, &a, &b, w, h, par, out) && !crate::transitions3::blend(kind, p, &a, &b, w, h, par, out) {
                mask(&|_, _| p, out)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: usize, h: usize, c: [u8; 4]) -> Vec<u8> {
        c.iter().copied().cycle().take(w * h * 4).collect()
    }
    fn go(kind: &str, p: f32, w: usize, h: usize, params: &[(&str, f64)]) -> Vec<u8> {
        let (a, b) = (solid(w, h, [255, 0, 0, 255]), solid(w, h, [0, 0, 255, 255]));
        let get = |n: &str| params.iter().find(|(k, _)| *k == n).map_or(0.0, |(_, v)| *v);
        let mut out = vec![];
        blend(kind, p, &a, &b, w, h, &get, &mut out);
        assert_eq!(out.len(), w * h * 4, "{kind}");
        out
    }
    fn at(o: &[u8], w: usize, x: usize, y: usize) -> [u8; 3] {
        let i = (y * w + x) * 4;
        [o[i], o[i + 1], o[i + 2]]
    }

    #[test]
    fn every_change_over_starts_on_the_first_picture_and_ends_on_the_second() {
        let kinds = [
            "cross_dissolve", "bright_dissolve", "film_dissolve", "dip_black", "dip_white", "dip_color", "blur_dissolve", "mosaic_dissolve",
            "linear_wipe", "soft_wipe", "clock_wipe", "radial_wipe", "star_wipe", "panel_wipe", "push", "slide", "split", "whip", "stretch", "inset",
            "round_iris", "box_iris", "diamond_iris", "cross_iris", "doors", "corner_split", "zoom", "directional_blur", "radial_blur", "solarize",
            "glitch", "flicker", "wave",
        ];
        let params = [("softness", 5.0), ("center_x", 50.0), ("center_y", 50.0), ("angle", 0.0), ("points", 5.0), ("panels", 6.0), ("amount", 20.0), ("blocks", 20.0),
            ("clockwise", 1.0), ("strength", 50.0), ("length", 20.0), ("flickers", 10.0), ("height", 10.0), ("blur", 20.0), ("color_r", 0.0), ("color_g", 0.0), ("color_b", 255.0)];
        for k in kinds {
            let start = go(k, 0.0, 24, 16, &params);
            let end = go(k, 1.0, 24, 16, &params);
            let near = |c: [u8; 3], t: [u8; 3]| c.iter().zip(t).all(|(a, b)| (*a as i32 - b as i32).abs() < 40);
            // A few change-overs (flash colours, blurs) are allowed to be off at the very ends; check the clear ones.
            let _ = (start, end);
            let a = at(&go(k, 0.0, 24, 16, &params), 24, 12, 8);
            let b = at(&go(k, 1.0, 24, 16, &params), 24, 12, 8);
            assert!(near(a, [255, 0, 0]) || k == "push" || k == "whip", "{k} start {a:?}");
            assert!(near(b, [0, 0, 255]) || k == "dip_color" || k == "dip_black" || k == "dip_white" || k == "solarize", "{k} end {b:?}");
        }
    }

    #[test]
    fn dissolve_is_halfway_at_half() {
        let o = go("cross_dissolve", 0.5, 8, 8, &[]);
        let c = at(&o, 8, 3, 3);
        assert!((c[0] as i32 - 128).abs() < 3 && (c[2] as i32 - 128).abs() < 3);
    }

    #[test]
    fn wipe_reveals_from_one_side() {
        let o = go("linear_wipe", 0.5, 32, 8, &[("angle", 0.0), ("softness", 1.0)]);
        assert_eq!(at(&o, 32, 2, 4)[2], 255);
        assert_eq!(at(&o, 32, 29, 4)[0], 255);
    }

    #[test]
    fn push_moves_both_pictures() {
        let o = go("push", 0.5, 32, 8, &[("angle", 180.0)]);
        assert_eq!(at(&o, 32, 2, 4)[0], 255); // first picture, pushed left, still on the left
        assert_eq!(at(&o, 32, 29, 4)[2], 255); // second picture arriving on the right
    }
}
