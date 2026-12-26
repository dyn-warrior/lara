//! More picture effects: blurs, moves and perspective, shadows and outlines on see-through edges, glows and lights.
//! Written for Lara from the plain description of what each effect does. Each works on one clip's picture.

use crate::effects::{b, blur, box_pass, each_at, f, hash, luma, px_len, remap, rgb_param, sample, smooth, Img, Outcome};
use std::f32::consts::PI;

type P<'a> = &'a dyn Fn(&str) -> f64;

// ---- small tools ----------------------------------------------------------------------------------

pub(crate) fn plane_of(img: &Img) -> Vec<f32> {
    img.px.chunks_exact(4).map(|p| f(p[3])).collect()
}

/// Blur a plane of numbers from 0 to 1.
pub(crate) fn blur_plane(plane: &mut [f32], w: usize, h: usize, radius: f32) {
    if radius < 0.5 {
        return;
    }
    let mut tmp: Vec<u8> = plane.iter().flat_map(|v| [b(*v), 0, 0, 0]).collect();
    blur(&mut tmp, w, h, radius, [true, false, false, false]);
    for (o, q) in plane.iter_mut().zip(tmp.chunks_exact(4)) {
        *o = f(q[0]);
    }
}

fn at_plane(plane: &[f32], w: usize, h: usize, x: f32, y: f32) -> f32 {
    if x < 0.0 || y < 0.0 || x >= w as f32 - 1.0 || y >= h as f32 - 1.0 {
        return 0.0;
    }
    let (x0, y0) = (x as usize, y as usize);
    let (tx, ty) = (x - x0 as f32, y - y0 as f32);
    let v = |xx: usize, yy: usize| plane[yy * w + xx];
    (v(x0, y0) * (1.0 - tx) + v(x0 + 1, y0) * tx) * (1.0 - ty) + (v(x0, y0 + 1) * (1.0 - tx) + v(x0 + 1, y0 + 1) * tx) * ty
}

/// A plane moved by (dx, dy) pixels.
fn shifted(plane: &[f32], w: usize, h: usize, dx: f32, dy: f32) -> Vec<f32> {
    let mut out = vec![0.0f32; plane.len()];
    for y in 0..h {
        for x in 0..w {
            out[y * w + x] = at_plane(plane, w, h, x as f32 - dx, y as f32 - dy);
        }
    }
    out
}

/// Spread every value to the biggest one within `r` pixels.
fn dilate(plane: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    if r == 0 {
        return plane.to_vec();
    }
    let mut tmp = vec![0.0f32; plane.len()];
    for y in 0..h {
        for x in 0..w {
            let mut m = 0.0f32;
            for xx in x.saturating_sub(r)..(x + r + 1).min(w) {
                m = m.max(plane[y * w + xx]);
            }
            tmp[y * w + x] = m;
        }
    }
    let mut out = vec![0.0f32; plane.len()];
    for y in 0..h {
        for x in 0..w {
            let mut m = 0.0f32;
            for yy in y.saturating_sub(r)..(y + r + 1).min(h) {
                m = m.max(tmp[yy * w + x]);
            }
            out[y * w + x] = m;
        }
    }
    out
}

/// Put a colour with some see-through-ness behind the pixel.
pub(crate) fn under(p: &mut [u8], rgb: [f32; 3], a: f32) {
    let da = f(p[3]);
    let ra = da + a * (1.0 - da);
    if ra <= 0.0 {
        return;
    }
    for c in 0..3 {
        p[c] = b((f(p[c]) * da + rgb[c] * a * (1.0 - da)) / ra);
    }
    p[3] = b(ra);
}

/// Lay a colour with some see-through-ness over the pixel.
pub(crate) fn over(p: &mut [u8], rgb: [f32; 3], a: f32) {
    let da = f(p[3]);
    let ra = a + da * (1.0 - a);
    if ra <= 0.0 {
        return;
    }
    for c in 0..3 {
        p[c] = b((rgb[c] * a + f(p[c]) * da * (1.0 - a)) / ra);
    }
    p[3] = b(ra);
}

/// Smooth noise from -1 to 1.
pub(crate) fn vnoise(x: f32, y: f32, seed: u32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (tx, ty) = (x - x0, y - y0);
    let (tx, ty) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
    let v = |dx: i32, dy: i32| hash((x0 as i32 + dx) as u32, (y0 as i32 + dy) as u32, seed) * 2.0 - 1.0;
    (v(0, 0) * (1.0 - tx) + v(1, 0) * tx) * (1.0 - ty) + (v(0, 1) * (1.0 - tx) + v(1, 1) * tx) * ty
}

pub(crate) fn fbm(x: f32, y: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut norm, mut fx, mut fy) = (0.0, 1.0, 0.0, x, y);
    for o in 0..octaves.clamp(1, 8) {
        sum += vnoise(fx, fy, seed.wrapping_add(o * 101)) * amp;
        norm += amp;
        amp *= 0.5;
        fx *= 2.0;
        fy *= 2.0;
    }
    sum / norm
}

fn ease(t: f32, kind: i32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match kind {
        1 => t * t * (3.0 - 2.0 * t),
        2 => t * t,
        3 => 1.0 - (1.0 - t) * (1.0 - t),
        _ => t,
    }
}

fn rgb(p: P, name: &str) -> [f32; 3] {
    rgb_param(p, name)
}

fn transparent_ok(out: &mut Outcome) {
    out.alpha = true;
}

// ---- blurs ---------------------------------------------------------------------------------------

fn defocus_blur(img: &mut Img, p: P) {
    let r = p("percent") as f32 / 100.0 * img.w as f32 * 0.04;
    blur(img.px, img.w, img.h, r, [true, true, true, false]);
}

/// The corners of a polygon with `sides` sides (0 is a circle) that a disc of taps is squeezed into.
fn shape_radius(sides: i32, angle: f32) -> f32 {
    if sides < 3 {
        return 1.0;
    }
    let n = sides as f32;
    let a = angle.rem_euclid(2.0 * PI / n) - PI / n;
    (PI / n).cos() / a.cos()
}

fn bokeh_blur(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let radius = p("amount") as f32 / 100.0 * w as f32 * 0.04;
    if radius < 0.8 {
        return;
    }
    let sides = [0, 3, 4, 5, 6, 8][(p("shape").round() as usize).min(5)];
    let rot = (p("rotation") as f32).to_radians();
    let (thr, boost) = (p("threshold") as f32 / 255.0, 1.0 + p("highlight") as f32 / 25.0);
    // Bright spots count for more, so they bloom into the shape of the lens.
    let weighted: Vec<[f32; 4]> = img.px.chunks_exact(4).map(|q| {
        let l = luma(f(q[0]), f(q[1]), f(q[2]));
        let k = 1.0 + (boost - 1.0) * smooth(thr, (thr + 0.1).min(1.0), l);
        [f(q[0]) * k, f(q[1]) * k, f(q[2]) * k, k]
    }).collect();
    let taps: Vec<(f32, f32)> = (0..61).map(|i| {
        let a = i as f32 * 2.399963;
        let r = (i as f32 / 61.0).sqrt();
        let s = shape_radius(sides, a + rot);
        ((a.cos()) * r * radius * s, (a.sin()) * r * radius * s)
    }).collect();
    let src = img.px.clone();
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0.0f32; 4];
            for (dx, dy) in &taps {
                let (sx, sy) = ((x as f32 + dx).clamp(0.0, w as f32 - 1.0) as usize, (y as f32 + dy).clamp(0.0, h as f32 - 1.0) as usize);
                let v = weighted[sy * w + sx];
                for c in 0..4 {
                    sum[c] += v[c];
                }
            }
            let i = (y * w + x) * 4;
            let k = sum[3].max(1e-6);
            for c in 0..3 {
                img.px[i + c] = b(sum[c] / k);
            }
            img.px[i + 3] = src[i + 3];
        }
    }
}

fn blur_by_brightness(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let max = p("max") as f32 / 100.0 * w as f32 * 0.05;
    if max < 0.5 {
        return;
    }
    let invert = p("invert") > 0.5;
    // The picture's own brightness says how much to blur: bright parts blur most (or least, inverted).
    let amount: Vec<f32> = img.px.chunks_exact(4).map(|q| { let l = luma(f(q[0]), f(q[1]), f(q[2])); if invert { 1.0 - l } else { l } }).collect();
    let (mut soft, mut softer) = (img.px.clone(), img.px.clone());
    blur(&mut soft, w, h, max * 0.5, [true, true, true, false]);
    blur(&mut softer, w, h, max, [true, true, true, false]);
    for (i, k) in amount.iter().enumerate() {
        for c in 0..3 {
            let (a, s1, s2) = (f(img.px[i * 4 + c]), f(soft[i * 4 + c]), f(softer[i * 4 + c]));
            let v = if *k < 0.5 { a + (s1 - a) * (k * 2.0) } else { s1 + (s2 - s1) * ((k - 0.5) * 2.0) };
            img.px[i * 4 + c] = b(v);
        }
    }
}

fn focus_blur(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let amount = p("amount") as f32 / 100.0 * w as f32 * 0.04;
    let mut soft = img.px.clone();
    blur(&mut soft, w, h, amount, [true, true, true, false]);
    let (cx, cy) = (p("center_x") as f32 / 100.0 * w as f32, p("center_y") as f32 / 100.0 * h as f32);
    let ang = (p("angle") as f32).to_radians();
    let (nx, ny) = (-ang.sin(), ang.cos());
    let (half, feather) = (p("size") as f32 / 100.0 * h as f32 / 2.0, (p("feather") as f32 / 100.0 * h as f32).max(1.0));
    let show = p("show") > 0.5;
    for y in 0..h {
        for x in 0..w {
            let d = ((x as f32 - cx) * nx + (y as f32 - cy) * ny).abs();
            let k = smooth(half, half + feather, d);
            let i = (y * w + x) * 4;
            for c in 0..3 {
                img.px[i + c] = if show { b(k) } else { b(f(img.px[i + c]) * (1.0 - k) + f(soft[i + c]) * k) };
            }
        }
    }
}

fn reduce_flicker(img: &mut Img, p: P) {
    let r = ((p("softness") as f32 / 100.0 * 3.0).round() as usize).max(1);
    box_pass(img.px, img.w, img.h, r, false, [true, true, true, false]);
}

// ---- moving, scaling and perspective -----------------------------------------------------------

fn replicate(img: &mut Img, p: P) {
    let n = p("count").round().clamp(1.0, 20.0) as f32;
    let (w, h) = (img.w as f32, img.h as f32);
    remap(img, |x, y| ((x * n).rem_euclid(w), (y * n).rem_euclid(h)));
}

fn clone_tiles(img: &mut Img, p: P) -> bool {
    let (cols, rows) = (p("columns").round().clamp(1.0, 12.0) as usize, p("rows").round().clamp(1.0, 12.0) as usize);
    let gap = px_len(img, p("gap")).max(0.0);
    let mirror = p("mirror") > 0.5;
    let (w, h) = (img.w, img.h);
    let (cw, ch) = ((w as f32 - gap * (cols as f32 + 1.0)) / cols as f32, (h as f32 - gap * (rows as f32 + 1.0)) / rows as f32);
    if cw < 2.0 || ch < 2.0 {
        return false;
    }
    let src = img.px.clone();
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 + 0.5 - gap, y as f32 + 0.5 - gap);
            let (col, row) = ((fx / (cw + gap)).floor(), (fy / (ch + gap)).floor());
            let (lx, ly) = (fx - col * (cw + gap), fy - row * (ch + gap));
            let i = (y * w + x) * 4;
            if col < 0.0 || row < 0.0 || col >= cols as f32 || row >= rows as f32 || lx > cw || ly > ch {
                img.px[i..i + 4].copy_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let (mut u, mut v) = (lx / cw, ly / ch);
            if mirror && (col as i32) % 2 == 1 {
                u = 1.0 - u;
            }
            if mirror && (row as i32) % 2 == 1 {
                v = 1.0 - v;
            }
            let o = sample(&src, w, h, u * w as f32, v * h as f32);
            for c in 0..4 {
                img.px[i + c] = b(o[c]);
            }
        }
    }
    true
}

/// Draw the picture again moved, turned and scaled: `map` takes an output place and says where to read the picture.
fn transformed(img: &mut Img, map: impl Fn(f32, f32) -> (f32, f32)) {
    let (w, h) = (img.w, img.h);
    let src = img.px.clone();
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = map(x as f32 + 0.5, y as f32 + 0.5);
            let i = (y * w + x) * 4;
            if sx < 0.0 || sy < 0.0 || sx >= w as f32 || sy >= h as f32 {
                img.px[i..i + 4].copy_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let o = sample(&src, w, h, sx, sy);
            for c in 0..4 {
                img.px[i + c] = b(o[c]);
            }
        }
    }
}

fn transform(img: &mut Img, p: P) {
    let (w, h) = (img.w as f32, img.h as f32);
    let (ax, ay) = (p("anchor_x") as f32 / 100.0 * w, p("anchor_y") as f32 / 100.0 * h);
    let (px, py) = (p("position_x") as f32 / 100.0 * w, p("position_y") as f32 / 100.0 * h);
    let sw = p("scale") as f32 / 100.0;
    let sh = if p("uniform") > 0.5 { sw } else { p("scale_height") as f32 / 100.0 };
    let skew = (p("skew") as f32).to_radians().tan();
    let sa = (p("skew_axis") as f32).to_radians();
    let rot = (p("rotation") as f32).to_radians();
    let (s, c) = rot.sin_cos();
    let (ss, sc) = sa.sin_cos();
    let opacity = p("opacity") as f32 / 100.0;
    transformed(img, |x, y| {
        // Undo the move, then the turn, the lean and the scale, all round the anchor.
        let (dx, dy) = (x - px - ax, y - py - ay);
        let (rx, ry) = (dx * c + dy * s, -dx * s + dy * c);
        // Lean along the skew axis.
        let (u, v) = (rx * sc + ry * ss, -rx * ss + ry * sc);
        let u = u - v * skew;
        let (rx, ry) = (u * sc - v * ss, u * ss + v * sc);
        (rx / sw.max(0.01) + ax, ry / sh.max(0.01) + ay)
    });
    if opacity < 1.0 {
        for q in img.px.chunks_exact_mut(4) {
            q[3] = b(f(q[3]) * opacity);
        }
    }
}

fn solve3(m: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let d = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let id = 1.0 / if d.abs() < 1e-9 { 1e-9 } else { d };
    [
        [(m[1][1] * m[2][2] - m[1][2] * m[2][1]) * id, (m[0][2] * m[2][1] - m[0][1] * m[2][2]) * id, (m[0][1] * m[1][2] - m[0][2] * m[1][1]) * id],
        [(m[1][2] * m[2][0] - m[1][0] * m[2][2]) * id, (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * id, (m[0][2] * m[1][0] - m[0][0] * m[1][2]) * id],
        [(m[1][0] * m[2][1] - m[1][1] * m[2][0]) * id, (m[0][1] * m[2][0] - m[0][0] * m[2][1]) * id, (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * id],
    ]
}

/// The map from the unit square to four corners (upper left, upper right, lower right, lower left).
fn square_to_quad(q: [(f32, f32); 4]) -> [[f32; 3]; 3] {
    let (x0, y0, x1, y1, x2, y2, x3, y3) = (q[0].0, q[0].1, q[1].0, q[1].1, q[2].0, q[2].1, q[3].0, q[3].1);
    let (dx1, dx2, dx3) = (x1 - x2, x3 - x2, x0 - x1 + x2 - x3);
    let (dy1, dy2, dy3) = (y1 - y2, y3 - y2, y0 - y1 + y2 - y3);
    let den = dx1 * dy2 - dx2 * dy1;
    let (g, hh) = if den.abs() < 1e-9 { (0.0, 0.0) } else { ((dx3 * dy2 - dx2 * dy3) / den, (dx1 * dy3 - dx3 * dy1) / den) };
    [[x1 - x0 + g * x1, x3 - x0 + hh * x3, x0], [y1 - y0 + g * y1, y3 - y0 + hh * y3, y0], [g, hh, 1.0]]
}

fn pin_corners(img: &mut Img, p: P) {
    let (w, h) = (img.w as f32, img.h as f32);
    let pt = |n: &str| (p(&format!("{n}_x")) as f32 / 100.0 * w, p(&format!("{n}_y")) as f32 / 100.0 * h);
    let inv = solve3(square_to_quad([pt("ul"), pt("ur"), pt("lr"), pt("ll")]));
    transformed(img, |x, y| {
        let d = inv[2][0] * x + inv[2][1] * y + inv[2][2];
        if d.abs() < 1e-9 {
            return (-1.0, -1.0);
        }
        ((inv[0][0] * x + inv[0][1] * y + inv[0][2]) / d * w, (inv[1][0] * x + inv[1][1] * y + inv[1][2]) / d * h)
    });
}

/// Turn the picture as a flat card in space, seen by a camera `focal` pixels from the middle of the frame.
fn card_in_space(img: &mut Img, rot: [f32; 3], focal: f32, depth: f32, hide_back: bool) {
    let (w, h) = (img.w as f32, img.h as f32);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let [rx, ry, rz] = [rot[0].to_radians(), rot[1].to_radians(), rot[2].to_radians()];
    let (sx, cxr) = rx.sin_cos();
    let (sy, cyr) = ry.sin_cos();
    let (sz, czr) = rz.sin_cos();
    // The card's own axes in space after turning about z, then x, then y.
    let rotate = |v: [f32; 3]| -> [f32; 3] {
        let a = [v[0] * czr - v[1] * sz, v[0] * sz + v[1] * czr, v[2]];
        let b2 = [a[0], a[1] * cxr - a[2] * sx, a[1] * sx + a[2] * cxr];
        [b2[0] * cyr + b2[2] * sy, b2[1], -b2[0] * sy + b2[2] * cyr]
    };
    let (ux, uy, n) = (rotate([1.0, 0.0, 0.0]), rotate([0.0, 1.0, 0.0]), rotate([0.0, 0.0, 1.0]));
    let centre = [0.0, 0.0, focal + depth];
    if hide_back && n[2] < 0.0 {
        // The back of the card faces the camera.
        for q in img.px.chunks_exact_mut(4) {
            q[3] = 0;
        }
        return;
    }
    transformed(img, |x, y| {
        let d = [x - cx, y - cy, focal];
        let nd = n[0] * d[0] + n[1] * d[1] + n[2] * d[2];
        if nd.abs() < 1e-6 {
            return (-1.0, -1.0);
        }
        let t = (n[0] * centre[0] + n[1] * centre[1] + n[2] * centre[2]) / nd;
        if t <= 0.0 {
            return (-1.0, -1.0);
        }
        let q = [d[0] * t - centre[0], d[1] * t - centre[1], d[2] * t - centre[2]];
        (q[0] * ux[0] + q[1] * ux[1] + q[2] * ux[2] + cx, q[0] * uy[0] + q[1] * uy[1] + q[2] * uy[2] + cy)
    });
}

fn swivel_tilt(img: &mut Img, p: P) {
    let focal = img.w as f32 * 1.5;
    card_in_space(img, [p("tilt") as f32, p("swivel") as f32, 0.0], focal, px_len(img, p("distance")), false);
}

fn rotate_3d(img: &mut Img, p: P) {
    let focal = img.w as f32 * (200.0 / p("perspective").clamp(10.0, 500.0) as f32);
    card_in_space(img, [p("rot_x") as f32, p("rot_y") as f32, p("rot_z") as f32], focal, p("z") as f32 / 100.0 * img.w as f32, p("hide_back") > 0.5);
}

fn ripple_warp(img: &mut Img, p: P, secs: f64) {
    let (w, h) = (img.w as f32, img.h as f32);
    let amount = px_len(img, p("amount"));
    let size = px_len(img, p("size")).max(2.0);
    let (ox, oy) = (px_len(img, p("offset_x")), px_len(img, p("offset_y")));
    let octaves = p("complexity").round().clamp(1.0, 6.0) as u32;
    let seed = p("seed") as u32;
    let evolve = (p("evolution") as f32) * secs as f32 + 0.0;
    let kind = p("displacement").round() as i32;
    let (cx, cy) = (w / 2.0, h / 2.0);
    remap(img, |x, y| {
        let (nx, ny) = ((x + ox) / size, (y + oy) / size);
        let a = fbm(nx + evolve, ny, octaves, seed);
        let c = fbm(nx, ny + evolve + 31.0, octaves, seed + 7);
        match kind {
            // Bulge: push outwards from the middle by the noise.
            1 => { let (dx, dy) = (x - cx, y - cy); let r = (dx * dx + dy * dy).sqrt().max(1.0); (x - dx / r * a * amount, y - dy / r * a * amount) }
            // Twist: turn by the noise.
            2 => { let (dx, dy) = (x - cx, y - cy); let t = a * amount / w.max(1.0) * PI; let (s, co) = t.sin_cos(); (cx + dx * co - dy * s, cy + dx * s + dy * co) }
            3 => (x + a * amount, y),
            4 => (x, y + a * amount),
            _ => (x + a * amount, y + c * amount),
        }
    });
}

// ---- moves over time ----------------------------------------------------------------------------

/// How far along a move is: `secs` into the clip over `seconds` long.
fn progress(p: P, secs: f64) -> f32 {
    ease((secs / p("seconds").max(0.05)) as f32, p("easing").round() as i32)
}

fn scale_about(img: &mut Img, cx: f32, cy: f32, k: f32) {
    let k = k.max(0.001);
    transformed(img, |x, y| ((x - cx) / k + cx, (y - cy) / k + cy));
}

fn grow_or_shrink(img: &mut Img, p: P, secs: f64) {
    let t = progress(p, secs);
    let (from, to) = (p("from") as f32 / 100.0, p("to") as f32 / 100.0);
    let (cx, cy) = (p("center_x") as f32 / 100.0 * img.w as f32, p("center_y") as f32 / 100.0 * img.h as f32);
    scale_about(img, cx, cy, from + (to - from) * t);
}

fn move_effect(img: &mut Img, p: P, secs: f64) {
    let t = progress(p, secs);
    let (w, h) = (img.w as f32, img.h as f32);
    let (fx, fy, tx, ty) = (p("from_x") as f32, p("from_y") as f32, p("to_x") as f32, p("to_y") as f32);
    let (dx, dy) = ((fx + (tx - fx) * t) / 100.0 * w, (fy + (ty - fy) * t) / 100.0 * h);
    let blurred = p("motion_blur") > 0.5 && t > 0.0 && t < 1.0;
    if blurred {
        // The picture is drawn at several moments of the move and the drawings are averaged.
        let src = img.px.clone();
        let mut sum = vec![0.0f32; src.len()];
        let steps = 6;
        for s in 0..steps {
            let t2 = ease(((secs - 0.02 * (s as f64 / steps as f64)) / p("seconds").max(0.05)) as f32, p("easing").round() as i32);
            let (ex, ey) = ((fx + (tx - fx) * t2) / 100.0 * w, (fy + (ty - fy) * t2) / 100.0 * h);
            let mut copy = src.clone();
            transformed(&mut Img { w: img.w, h: img.h, px: &mut copy }, |x, y| (x - ex, y - ey));
            for (a, c) in sum.iter_mut().zip(&copy) {
                *a += *c as f32;
            }
        }
        for (o, a) in img.px.iter_mut().zip(&sum) {
            *o = (a / steps as f32 + 0.5) as u8;
        }
    } else {
        transformed(img, |x, y| (x - dx, y - dy));
    }
}

fn spin(img: &mut Img, p: P, secs: f64) {
    let t = progress(p, secs);
    let a = (p("amount") as f32 * t).to_radians();
    let (cx, cy) = (p("center_x") as f32 / 100.0 * img.w as f32, p("center_y") as f32 / 100.0 * img.h as f32);
    let k = 1.0 + (p("scale") as f32 / 100.0 - 1.0) * t;
    let (s, c) = a.sin_cos();
    transformed(img, |x, y| {
        let (dx, dy) = ((x - cx) / k.max(0.01), (y - cy) / k.max(0.01));
        (cx + dx * c + dy * s, cy - dx * s + dy * c)
    });
}

fn spacer(img: &mut Img, p: P) {
    let (w, h) = (img.w as f32, img.h as f32);
    let uniform = p("uniform") > 0.5;
    let (l, tp) = (p("left") as f32 / 100.0 * w, p("top") as f32 / 100.0 * h);
    let (r, bt) = if uniform { (l, tp) } else { (p("right") as f32 / 100.0 * w, p("bottom") as f32 / 100.0 * h) };
    let (iw, ih) = ((w - l - r).max(2.0), (h - tp - bt).max(2.0));
    let radius = p("radius") as f32 / 100.0 * iw.min(ih) / 2.0;
    let fill = p("fill") > 0.5;
    let colour = rgb(p, "color");
    let src = img.px.clone();
    let (sw, sh) = (img.w, img.h);
    for y in 0..sh {
        for x in 0..sw {
            let (fx, fy) = (x as f32 + 0.5 - l, y as f32 + 0.5 - tp);
            let i = (y * sw + x) * 4;
            // Inside the inner rectangle (with rounded corners)?
            let inside = fx >= 0.0 && fy >= 0.0 && fx < iw && fy < ih && {
                let (qx, qy) = ((fx - iw / 2.0).abs() - (iw / 2.0 - radius), (fy - ih / 2.0).abs() - (ih / 2.0 - radius));
                !(qx > 0.0 && qy > 0.0 && (qx * qx + qy * qy).sqrt() > radius)
            };
            if inside {
                let o = sample(&src, sw, sh, fx / iw * w, fy / ih * h);
                for c in 0..4 {
                    img.px[i + c] = b(o[c]);
                }
            } else if fill {
                img.px[i..i + 4].copy_from_slice(&[b(colour[0]), b(colour[1]), b(colour[2]), 255]);
            } else {
                img.px[i..i + 4].copy_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
}

fn wiggle(img: &mut Img, p: P, secs: f64) {
    let (w, h) = (img.w as f32, img.h as f32);
    let t = secs as f32 * p("frequency") as f32;
    let seed = p("seed") as u32;
    let (amount, rotation, scale) = (px_len(img, p("amount")), p("rotation") as f32, p("scale") as f32 / 100.0);
    let dims = p("dimensions").round() as i32;
    let n = |k: u32| vnoise(t, k as f32 * 7.3, seed.wrapping_add(k));
    let dx = if dims == 2 { 0.0 } else { n(1) * amount };
    let dy = if dims == 1 { 0.0 } else { n(2) * amount };
    let a = (n(3) * rotation).to_radians();
    let k = 1.0 + n(4) * scale;
    let (cx, cy) = (w / 2.0, h / 2.0);
    let (s, c) = a.sin_cos();
    transformed(img, |x, y| {
        let (ux, uy) = ((x - dx - cx) / k.max(0.01), (y - dy - cy) / k.max(0.01));
        (cx + ux * c + uy * s, cy - ux * s + uy * c)
    });
}

fn snap_edges(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
    for y in 0..h {
        for x in 0..w {
            if img.px[(y * w + x) * 4 + 3] > 25 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let (mx, my) = (px_len(img, p("margin_x")), px_len(img, p("margin_y")));
    let target_x = match p("horizontal").round() as i32 { 1 => (w as f32 - (x1 - x0) as f32) / 2.0, 2 => w as f32 - (x1 - x0) as f32 - mx, 3 => x0 as f32, _ => mx };
    let target_y = match p("vertical").round() as i32 { 1 => (h as f32 - (y1 - y0) as f32) / 2.0, 2 => h as f32 - (y1 - y0) as f32 - my, 3 => y0 as f32, _ => my };
    let (dx, dy) = (target_x - x0 as f32, target_y - y0 as f32);
    transformed(img, |x, y| (x - dx, y - dy));
}

fn film_scan_curve(img: &mut Img, p: P) {
    let (black, white) = (p("black10") as f32, p("white10") as f32);
    let (gamma, conv) = (p("gamma").max(0.1) as f32, p("conversion").round() as i32);
    let (bi, wi) = (p("black_internal") as f32 / 100.0, p("white_internal") as f32 / 100.0);
    // The standard film-scan curve: 0.002 of a density step per code value.
    let offset = 10f32.powf((black - white) * 0.002 / gamma);
    let gain = 1.0 / (1.0 - offset);
    let rolloff = p("rolloff") as f32 / 100.0;
    let to_linear = move |v: f32| -> f32 {
        let lin = gain * (10f32.powf((v * 1023.0 - white) * 0.002 / gamma) - offset);
        let lin = if rolloff > 0.0 && lin > 1.0 - rolloff * 0.2 { 1.0 - rolloff * 0.2 * (-(lin - (1.0 - rolloff * 0.2)) / (rolloff * 0.2)).exp() } else { lin };
        bi + lin * (wi - bi)
    };
    let to_log = move |v: f32| -> f32 {
        let lin = ((v - bi) / (wi - bi).max(1e-3)).max(0.0);
        ((lin / gain + offset).max(1e-6).log10() * gamma / 0.002 + white) / 1023.0
    };
    crate::effects::each(img, |r, g, bl| if conv == 1 { (to_log(r), to_log(g), to_log(bl)) } else { (to_linear(r), to_linear(g), to_linear(bl)) });
}

// ---- painted and rough looks --------------------------------------------------------------------

fn painted_look(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let size = px_len(img, p("size")).max(1.5);
    let length = px_len(img, p("length")).max(1.0);
    let ang = (p("angle") as f32).to_radians();
    let rand = p("randomness") as f32 / 100.0;
    let blend = p("blend") as f32 / 100.0;
    let density = p("density") as f32 / 100.0;
    let src = img.px.clone();
    let mut soft = src.clone();
    blur(&mut soft, w, h, size * 0.7, [true, true, true, false]);
    let mut canvas = soft.clone();
    let strokes = (((w * h) as f32 / (size * size)) * (0.5 + density * 3.0)) as u32;
    for s in 0..strokes {
        let (x, y) = (hash(s, 1, 5) * w as f32, hash(s, 2, 5) * h as f32);
        let o = sample(&soft, w, h, x, y);
        let a = ang + (hash(s, 3, 5) - 0.5) * PI * rand;
        let len = length * (1.0 - rand * 0.5 * hash(s, 4, 5));
        let (dx, dy) = (a.cos(), a.sin());
        let steps = (len.ceil() as i32).max(1);
        for k in 0..=steps {
            let t = k as f32 / steps as f32 - 0.5;
            let (px, py) = (x + dx * len * t, y + dy * len * t);
            let r = (size / 2.0).max(1.0);
            for yy in (py - r) as i32..=(py + r) as i32 {
                for xx in (px - r) as i32..=(px + r) as i32 {
                    if xx < 0 || yy < 0 || xx >= w as i32 || yy >= h as i32 {
                        continue;
                    }
                    let d = ((xx as f32 - px).powi(2) + (yy as f32 - py).powi(2)).sqrt();
                    if d <= r {
                        let i = (yy as usize * w + xx as usize) * 4;
                        for c in 0..3 {
                            canvas[i + c] = b(o[c]);
                        }
                    }
                }
            }
        }
    }
    for i in 0..w * h {
        for c in 0..3 {
            img.px[i * 4 + c] = b(f(src[i * 4 + c]) * (1.0 - blend) + f(canvas[i * 4 + c]) * blend);
        }
    }
}

fn rough_edges(img: &mut Img, p: P, secs: f64) {
    let (w, h) = (img.w, img.h);
    let border = px_len(img, p("border")).max(0.0);
    let scale = px_len(img, p("scale")).max(2.0);
    let (seed, octaves) = (p("seed") as u32, p("complexity").round().clamp(1.0, 6.0) as u32);
    let evolve = p("evolution") as f32 * secs as f32;
    let sharp = 1.0 + p("sharpness") as f32 / 10.0;
    let mut a = plane_of(img);
    blur_plane(&mut a, w, h, border * 0.5);
    let colour = rgb(p, "edge_color");
    let tint = p("edge_type") > 0.5;
    for y in 0..h {
        for x in 0..w {
            let n = fbm(x as f32 / scale + evolve, y as f32 / (scale * p("stretch").max(0.2) as f32), octaves, seed);
            let k = ((a[y * w + x] - 0.5 + n * border / 8.0 * 0.5) * sharp + 0.5).clamp(0.0, 1.0);
            let i = (y * w + x) * 4;
            let before = f(img.px[i + 3]);
            img.px[i + 3] = b(k * before.max(a[y * w + x]).min(1.0));
            if tint && k > 0.05 && k < 0.95 {
                for c in 0..3 {
                    img.px[i + c] = b(f(img.px[i + c]) * 0.5 + colour[c] * 0.5);
                }
            }
        }
    }
}

// ---- shadows and outlines from the see-through edge ------------------------------------------------

fn drop_shadow(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let dir = (p("direction") as f32).to_radians();
    let dist = px_len(img, p("distance"));
    let mut shadow = shifted(&plane_of(img), w, h, dir.sin() * dist, -dir.cos() * dist);
    blur_plane(&mut shadow, w, h, px_len(img, p("softness")));
    let (colour, opacity, only) = (rgb(p, "color"), p("opacity") as f32 / 100.0, p("only") > 0.5);
    for (i, s) in shadow.iter().enumerate() {
        let q = &mut img.px[i * 4..i * 4 + 4];
        if only {
            q.copy_from_slice(&[b(colour[0]), b(colour[1]), b(colour[2]), b(s * opacity)]);
        } else {
            under(q, colour, s * opacity);
        }
    }
}

fn long_shadow(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let ang = (p("angle") as f32).to_radians();
    let len = px_len(img, p("length")).max(1.0);
    let fade = p("fade") as f32 / 100.0;
    let a = plane_of(img);
    let mut shadow = vec![0.0f32; a.len()];
    let steps = (len.ceil() as usize).clamp(1, 120);
    let spacing = len / steps as f32;
    for s in 1..=steps {
        let t = s as f32 / steps as f32;
        let k = 1.0 - fade * t;
        let (ox, oy) = ((ang.sin() * len * t).round() as i32, (-ang.cos() * len * t).round() as i32);
        for y in 0..h as i32 {
            let sy = y - oy;
            if sy < 0 || sy >= h as i32 {
                continue;
            }
            for x in 0..w as i32 {
                let sx = x - ox;
                if sx < 0 || sx >= w as i32 {
                    continue;
                }
                let v = a[sy as usize * w + sx as usize] * k;
                let o = &mut shadow[y as usize * w + x as usize];
                if v > *o {
                    *o = v;
                }
            }
        }
    }
    // Where the steps are more than a pixel apart the gaps are filled.
    if spacing > 1.5 {
        shadow = dilate(&shadow, w, h, (spacing / 2.0).ceil() as usize);
    }
    let (colour, opacity, only) = (rgb(p, "color"), p("opacity") as f32 / 100.0, p("only") > 0.5);
    for (i, s) in shadow.iter().enumerate() {
        let q = &mut img.px[i * 4..i * 4 + 4];
        if only {
            q.copy_from_slice(&[b(colour[0]), b(colour[1]), b(colour[2]), b(s * opacity)]);
        } else {
            under(q, colour, s * opacity);
        }
    }
}

fn edge_bevel(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let t = px_len(img, p("thickness")).max(1.0);
    let mut a = plane_of(img);
    let orig = a.clone();
    blur_plane(&mut a, w, h, t);
    let ang = (p("angle") as f32).to_radians();
    let (lx, ly) = (ang.sin(), -ang.cos());
    let (colour, k) = (rgb(p, "color"), p("intensity") as f32 / 100.0);
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let (gx, gy) = (a[y * w + x + 1] - a[y * w + x - 1], a[(y + 1) * w + x] - a[(y - 1) * w + x]);
            // Facing the light is bright, turning away is dark, and only inside the shape.
            let lit = -(gx * lx + gy * ly) * 3.0;
            let i = (y * w + x) * 4;
            let inside = orig[y * w + x];
            for c in 0..3 {
                let v = f(img.px[i + c]);
                img.px[i + c] = b(if lit > 0.0 { v + (colour[c] - v) * (lit * k).min(1.0) * inside } else { v * (1.0 + lit * k * inside) });
            }
        }
    }
}

fn stroke(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let width = px_len(img, p("width")).round().clamp(1.0, 40.0) as usize;
    let a = plane_of(img);
    let grown = dilate(&a, w, h, width);
    let inverse: Vec<f32> = a.iter().map(|v| 1.0 - v).collect();
    let eroded: Vec<f32> = dilate(&inverse, w, h, width).iter().map(|v| 1.0 - v).collect();
    let (colour, opacity, only) = (rgb(p, "color"), p("opacity") as f32 / 100.0, p("only") > 0.5);
    let position = p("position").round() as i32;
    for i in 0..w * h {
        // 0 outside the edge, 1 inside it, 2 on it.
        let band = match position {
            1 => (a[i] - eroded[i]).max(0.0),
            2 => (grown[i] - eroded[i]).max(0.0),
            _ => (grown[i] - a[i]).max(0.0),
        };
        let q = &mut img.px[i * 4..i * 4 + 4];
        if only {
            q.copy_from_slice(&[b(colour[0]), b(colour[1]), b(colour[2]), b(band * opacity)]);
        } else if position == 1 {
            over(q, colour, band * opacity);
        } else {
            let mut base = [q[0], q[1], q[2], q[3]];
            over(&mut base, colour, 0.0);
            under(q, colour, band * opacity);
        }
    }
}

fn shape_glow(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let radius = px_len(img, p("glow"));
    let mut glow = plane_of(img);
    blur_plane(&mut glow, w, h, radius);
    let (c1, c2) = (rgb(p, "start_color"), rgb(p, "end_color"));
    let use_end = p("use_end") > 0.5;
    let bright = p("brightness") as f32 / 100.0;
    let fade = p("fade_out") > 0.5;
    for (i, g) in glow.iter().enumerate() {
        let k = (g * bright * 2.0).clamp(0.0, 1.0);
        let t = 1.0 - g.clamp(0.0, 1.0);
        let col = if use_end { [c1[0] + (c2[0] - c1[0]) * t, c1[1] + (c2[1] - c1[1]) * t, c1[2] + (c2[2] - c1[2]) * t] } else { c1 };
        let a = if fade { k * (1.0 - t * 0.5) } else { k };
        under(&mut img.px[i * 4..i * 4 + 4], col, a);
    }
}

fn logo_cut(img: &mut Img, p: P) {
    // A logo on a plain light or dark ground: the ground goes see-through and the logo keeps its colours.
    let (thr, soft) = (p("threshold") as f32 / 255.0, (p("softness") as f32 / 255.0).max(0.002));
    let dark_ground = p("background") > 0.5;
    let (unmult, invert) = (p("unmultiply") > 0.5, p("invert") > 0.5);
    let colour = rgb(p, "color");
    for q in img.px.chunks_exact_mut(4) {
        let l = luma(f(q[0]), f(q[1]), f(q[2]));
        let mut keep = if dark_ground { smooth(thr - soft, thr + soft, l) } else { 1.0 - smooth(thr - soft, thr + soft, l) };
        if invert {
            keep = 1.0 - keep;
        }
        if unmult && keep > 0.001 && keep < 1.0 {
            // Take the ground's share of the colour back out.
            let g = if dark_ground { [0.0; 3] } else { colour };
            for c in 0..3 {
                q[c] = b((f(q[c]) - g[c] * (1.0 - keep)) / keep);
            }
        }
        q[3] = b(f(q[3]) * keep);
    }
}

// ---- glows and lights ---------------------------------------------------------------------------

fn bright_part(img: &Img, thr: f32) -> Vec<u8> {
    let mut out = img.px.clone();
    for q in out.chunks_exact_mut(4) {
        let l = luma(f(q[0]), f(q[1]), f(q[2]));
        let k = smooth(thr, (thr + 0.15).min(1.0), l);
        for c in 0..3 {
            q[c] = b(f(q[c]) * k);
        }
        q[3] = 255;
    }
    out
}

fn add_light(img: &mut Img, light: &[u8], amount: f32, tint: Option<[f32; 3]>) {
    for (q, g) in img.px.chunks_exact_mut(4).zip(light.chunks_exact(4)) {
        for c in 0..3 {
            let v = match tint { Some(t) => luma(f(g[0]), f(g[1]), f(g[2])) * t[c], None => f(g[c]) };
            q[c] = b(f(q[c]) + v * amount);
        }
    }
}

fn edge_glow(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let thr = p("threshold") as f32 / 255.0;
    let lum: Vec<f32> = img.px.chunks_exact(4).map(|q| luma(f(q[0]), f(q[1]), f(q[2]))).collect();
    let mut edges = vec![0.0f32; w * h];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let gx = lum[y * w + x + 1] - lum[y * w + x - 1];
            let gy = lum[(y + 1) * w + x] - lum[(y - 1) * w + x];
            edges[y * w + x] = ((gx * gx + gy * gy).sqrt() * 2.0 - thr).max(0.0).min(1.0);
        }
    }
    let width = px_len(img, p("width")).round().max(0.0) as usize;
    let mut plane = dilate(&edges, w, h, width.min(10));
    blur_plane(&mut plane, w, h, px_len(img, p("radius")));
    let (colour, k, only) = (rgb(p, "color"), p("intensity") as f32 / 100.0, p("only") > 0.5);
    for (i, e) in plane.iter().enumerate() {
        let q = &mut img.px[i * 4..i * 4 + 4];
        for c in 0..3 {
            q[c] = b(if only { 0.0 } else { f(q[c]) } + colour[c] * e * k);
        }
    }
}

fn echoing_glow(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let mut light = bright_part(img, p("threshold") as f32 / 255.0);
    blur(&mut light, w, h, px_len(img, p("radius")), [true, true, true, false]);
    let n = p("echoes").round().clamp(1.0, 12.0) as i32;
    let spread = p("spread") as f32 / 100.0;
    let (k, decay, colour) = (p("intensity") as f32 / 100.0, p("decay") as f32 / 100.0, rgb(p, "color"));
    let mut sum = vec![0u8; light.len()];
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    for i in 0..n {
        let scale = 1.0 + spread * i as f32;
        let gain = k * decay.powi(i);
        let mut copy = light.clone();
        transformed(&mut Img { w, h, px: &mut copy }, |x, y| ((x - cx) / scale + cx, (y - cy) / scale + cy));
        for (s, c) in sum.chunks_exact_mut(4).zip(copy.chunks_exact(4)) {
            for ch in 0..3 {
                s[ch] = b(f(s[ch]) + f(c[ch]) * gain * 0.6);
            }
        }
    }
    add_light(img, &sum, 1.0, Some(colour));
}

fn glint(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let light = bright_part(img, p("threshold") as f32 / 255.0);
    let rays = p("rays").round().clamp(2.0, 16.0) as usize;
    let len = px_len(img, p("length")).max(2.0);
    let rot = (p("rotation") as f32).to_radians();
    let colour = if p("colorize") > 0.5 { Some(rgb(p, "color")) } else { None };
    let k = p("intensity") as f32 / 100.0;
    // Every bright spot sends a ray out along each line, fading with distance. A picture with a lot of bright
    // area is sampled, each sample standing for its neighbours, so the work stays the same.
    let spots: Vec<(usize, usize, [f32; 3])> = light.chunks_exact(4).enumerate().filter(|(_, q)| f(q[0]).max(f(q[1])).max(f(q[2])) > 0.02).map(|(i, q)| (i % w, i / w, [f(q[0]), f(q[1]), f(q[2])])).collect();
    let stride = (spots.len() / 12000).max(1);
    let steps = len.ceil().clamp(4.0, 400.0) as i32;
    let mut sum = vec![0.0f32; w * h * 3];
    for (n, (x, y, col)) in spots.iter().enumerate() {
        if n % stride != 0 {
            continue;
        }
        for r in 0..rays {
            let a = rot + PI * r as f32 / rays as f32;
            let (dx, dy) = (a.cos(), a.sin());
            for t in -steps..=steps {
                if t == 0 {
                    continue;
                }
                let d = t as f32 / steps as f32;
                let (sx, sy) = ((*x as f32 + dx * len * d + 0.5) as i32, (*y as f32 + dy * len * d + 0.5) as i32);
                if sx < 0 || sy < 0 || sx >= w as i32 || sy >= h as i32 {
                    continue;
                }
                let fall = (1.0 - d.abs()).powi(2) * stride as f32 * 0.3 / (rays as f32).sqrt() / (len / 12.0).max(1.0);
                let i = (sy as usize * w + sx as usize) * 3;
                for c in 0..3 {
                    sum[i + c] += col[c] * fall;
                }
            }
        }
    }
    for (i, q) in img.px.chunks_exact_mut(4).enumerate() {
        for c in 0..3 {
            let v = match colour { Some(t) => (sum[i * 3] + sum[i * 3 + 1] + sum[i * 3 + 2]) / 3.0 * t[c], None => sum[i * 3 + c] };
            q[c] = b(f(q[c]) + v * k);
        }
    }
}

fn colourful_glow(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let mut light = bright_part(img, p("threshold") as f32 / 255.0);
    blur(&mut light, w, h, px_len(img, p("radius")), [true, true, true, false]);
    let sat = p("saturation") as f32 / 100.0;
    let k = p("intensity") as f32 / 100.0;
    let tint = if p("use_color") > 0.5 { Some(rgb(p, "color")) } else { None };
    let screen = p("mode") > 0.5;
    for (q, g) in img.px.chunks_exact_mut(4).zip(light.chunks_exact(4)) {
        let (r, gg, bl) = (f(g[0]), f(g[1]), f(g[2]));
        let l = luma(r, gg, bl);
        for c in 0..3 {
            let base = [r, gg, bl][c];
            let mut v = l + (base - l) * sat;
            if let Some(t) = tint {
                v = l * t[c];
            }
            v *= k;
            let o = f(q[c]);
            q[c] = b(if screen { 1.0 - (1.0 - o) * (1.0 - v.min(1.0)) } else { o + v });
        }
    }
}

fn volumetric_rays(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let light = bright_part(img, p("threshold") as f32 / 255.0);
    let (cx, cy) = (p("center_x") as f32 / 100.0 * w as f32, p("center_y") as f32 / 100.0 * h as f32);
    let reach = (p("length") as f32 / 100.0).clamp(0.0, 1.0);
    let (colour, k, only) = (rgb(p, "color"), p("intensity") as f32 / 100.0, p("only") > 0.5);
    let taps = 24;
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0.0f32; 3];
            for t in 0..taps {
                let s = t as f32 / taps as f32 * reach;
                let (sx, sy) = (x as f32 + (cx - x as f32) * s, y as f32 + (cy - y as f32) * s);
                let q = sample(&light, w, h, sx, sy);
                let fall = (1.0 - t as f32 / taps as f32).powi(2);
                for c in 0..3 {
                    acc[c] += q[c] * fall;
                }
            }
            let i = (y * w + x) * 4;
            for c in 0..3 {
                let rays = acc[c] / taps as f32 * 3.0 * colour[c] * k;
                img.px[i + c] = b(if only { 0.0 } else { f(img.px[i + c]) } + rays);
            }
        }
    }
}

fn light_leaks(img: &mut Img, p: P, secs: f64) {
    let _ = (img.w, img.h);
    let (c1, c2) = (rgb(p, "c1"), rgb(p, "c2"));
    let scale = px_len(img, p("scale")).max(8.0);
    let (seed, k) = (p("seed") as u32, p("intensity") as f32 / 100.0);
    let dir = (p("direction") as f32).to_radians();
    let t = secs as f32 * p("speed") as f32 * 0.2;
    let (mx, my) = (dir.cos() * t * scale * 2.0, dir.sin() * t * scale * 2.0);
    let screen = p("mode") > 0.5;
    each_at(img, |x, y, c| {
        let n = fbm((x as f32 + mx) / scale, (y as f32 + my) / scale, 3, seed) * 0.5 + 0.5;
        let m = smooth(0.45, 0.9, n) * k;
        let mixc = |i: usize| c1[i] + (c2[i] - c1[i]) * (fbm((x as f32 + mx) / scale + 5.0, (y as f32 + my) / scale, 2, seed + 3) * 0.5 + 0.5);
        let mut o = c;
        for i in 0..3 {
            let leak = mixc(i) * m;
            o[i] = if screen { 1.0 - (1.0 - c[i]) * (1.0 - leak) } else { c[i] + leak };
        }
        o
    });
}

fn lens_flare(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let (cx, cy) = (p("center_x") as f32 / 100.0 * w as f32, p("center_y") as f32 / 100.0 * h as f32);
    let size = px_len(img, p("size")) * 0.5 + 4.0;
    let (k, tint) = (p("brightness") as f32 / 100.0, rgb(p, "color"));
    let ghosts = p("ghosts").round().clamp(0.0, 8.0) as i32;
    let kind = p("lens_type").round() as i32;
    let (mid_x, mid_y) = (w as f32 / 2.0, h as f32 / 2.0);
    let (vx, vy) = (mid_x - cx, mid_y - cy);
    let mut add = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            let d = (dx * dx + dy * dy).sqrt();
            // The bright core and its soft halo, and a ring a little way out.
            let mut v = (-(d / size).powi(2) * 2.0).exp() * 1.2 + (-(d / (size * 4.0))).exp() * 0.25;
            v += (-((d - size * 3.0) / (size * 0.35)).powi(2)).exp() * 0.2;
            // A streak across the middle.
            if kind == 1 {
                v += (-(dy / (size * 0.12)).powi(2)).exp() * (-(dx.abs() / (size * 8.0))).exp() * 0.5;
            }
            add[y * w + x] = v;
        }
    }
    // Copies of the light along the line through the middle of the frame, each smaller and fainter.
    for g in 1..=ghosts {
        let t = 0.35 + g as f32 * 0.4;
        let (gx, gy) = (cx + vx * t * 2.0, cy + vy * t * 2.0);
        let gs = size * (0.5 + 0.35 * ((g * 7) % 4) as f32);
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (x as f32 - gx, y as f32 - gy);
                let d = (dx * dx + dy * dy).sqrt();
                add[y * w + x] += (1.0 - smooth(gs * 0.7, gs, d)) * 0.12 / (g as f32).sqrt();
            }
        }
    }
    let screen = p("blend") > 0.0;
    let mix = (p("blend") as f32 / 100.0).clamp(0.0, 1.0);
    for (i, q) in img.px.chunks_exact_mut(4).enumerate() {
        for c in 0..3 {
            let v = add[i] * k * tint[c];
            q[c] = b(f(q[c]) + v * (1.0 - mix) + (1.0 - (1.0 - f(q[c])) * (1.0 - v.min(1.0)) - f(q[c])) * mix * if screen { 1.0 } else { 0.0 });
        }
    }
}

fn picture_lights(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let ambient = (p("ambient") as f32 / 100.0, rgb(p, "ambient_color"));
    let exposure = p("exposure") as f32 / 100.0;
    let bump = p("bump_height") as f32 / 100.0;
    let gloss = p("gloss") as f32 / 100.0;
    let lum: Vec<f32> = img.px.chunks_exact(4).map(|q| luma(f(q[0]), f(q[1]), f(q[2]))).collect();
    // Five lights, each: 0 off, 1 spot, 2 point, 3 distant.
    struct Light { kind: i32, col: [f32; 3], cx: f32, cy: f32, major: f32, minor: f32, angle: f32, k: f32, focus: f32 }
    let lights: Vec<Light> = (1..=5).filter_map(|i| {
        let kind = p(&format!("l{i}_type")).round() as i32;
        if kind == 0 {
            return None;
        }
        let g = |n: &str| p(&format!("l{i}_{n}")) as f32;
        Some(Light { kind, col: rgb(p, &format!("l{i}_color")), cx: g("center_x") / 100.0 * w as f32, cy: g("center_y") / 100.0 * h as f32, major: g("major") / 100.0 * w as f32 / 2.0, minor: g("minor") / 100.0 * h as f32 / 2.0, angle: g("angle").to_radians(), k: g("intensity") / 100.0, focus: g("focus") / 100.0 })
    }).collect();
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            // The surface's slope, from the picture's own brightness.
            let (gx, gy) = ((lum[y * w + x + 1] - lum[y * w + x - 1]) * bump * 4.0, (lum[(y + 1) * w + x] - lum[(y - 1) * w + x]) * bump * 4.0);
            let nrm = { let n = (gx * gx + gy * gy + 1.0).sqrt(); [-gx / n, -gy / n, 1.0 / n] };
            let mut light = [ambient.0 * ambient.1[0], ambient.0 * ambient.1[1], ambient.0 * ambient.1[2]];
            for l in &lights {
                let (dx, dy) = (x as f32 - l.cx, y as f32 - l.cy);
                let (ca, sa) = (l.angle.cos(), l.angle.sin());
                let (ex, ey) = ((dx * ca + dy * sa) / l.major.max(1.0), (-dx * sa + dy * ca) / l.minor.max(1.0));
                let falloff = match l.kind {
                    1 => 1.0 - smooth(1.0 - l.focus * 0.9, 1.0 + 0.0001, (ex * ex + ey * ey).sqrt().min(1.0)) * 0.0 - smooth(0.0, 1.0, (ex * ex + ey * ey).sqrt()) * (0.5 + l.focus * 0.5),
                    2 => (1.0 - (ex * ex + ey * ey).sqrt()).max(0.0).powf(1.0 + l.focus * 2.0),
                    _ => 1.0,
                };
                let to_light = { let v = [-dx, -dy, l.major.max(1.0) * 0.5]; let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(); [v[0] / n, v[1] / n, v[2] / n] };
                let toward = if l.kind == 3 { [ca * 0.5, sa * 0.5, 0.7] } else { to_light };
                let diff = (nrm[0] * toward[0] + nrm[1] * toward[1] + nrm[2] * toward[2]).max(0.0);
                let spec = diff.powf(8.0 + gloss * 40.0) * gloss;
                let amount = (falloff.max(0.0) * l.k * (diff + spec)).max(0.0);
                for c in 0..3 {
                    light[c] += l.col[c] * amount;
                }
            }
            let i = (y * w + x) * 4;
            for c in 0..3 {
                img.px[i + c] = b(f(img.px[i + c]) * light[c] * (1.0 + exposure));
            }
        }
    }
}

// ---- the way in ----------------------------------------------------------------------------------

pub(crate) fn apply(kind: &str, p: P, img: &mut Img, secs: f64) -> Option<Outcome> {
    let mut out = Outcome::default();
    match kind {
        "defocus_blur" => defocus_blur(img, p),
        "bokeh_blur" => bokeh_blur(img, p),
        "blur_by_brightness" => blur_by_brightness(img, p),
        "focus_blur" => focus_blur(img, p),
        "calm_thin_lines" => reduce_flicker(img, p),
        "replicate" => replicate(img, p),
        "clone" => { if clone_tiles(img, p) { transparent_ok(&mut out) } }
        "transform" => { transform(img, p); transparent_ok(&mut out) }
        "swivel_tilt" => { swivel_tilt(img, p); transparent_ok(&mut out) }
        "rotate_3d" => { rotate_3d(img, p); transparent_ok(&mut out) }
        "pin_corners" => { pin_corners(img, p); transparent_ok(&mut out) }
        "ripple_warp" => ripple_warp(img, p, secs),
        "grow" | "shrink" => { grow_or_shrink(img, p, secs); transparent_ok(&mut out) }
        "move" => { move_effect(img, p, secs); transparent_ok(&mut out) }
        "spin" => { spin(img, p, secs); transparent_ok(&mut out) }
        "spacer" => { spacer(img, p); transparent_ok(&mut out) }
        "wiggle" => { wiggle(img, p, secs); transparent_ok(&mut out) }
        "snap_edges" => { snap_edges(img, p); transparent_ok(&mut out) }
        "film_scan_curve" => film_scan_curve(img, p),
        "painted_look" => painted_look(img, p),
        "rough_edges" => { rough_edges(img, p, secs); transparent_ok(&mut out) }
        "drop_shadow" => { drop_shadow(img, p); transparent_ok(&mut out) }
        "long_shadow" => { long_shadow(img, p); transparent_ok(&mut out) }
        "edge_bevel" => edge_bevel(img, p),
        "stroke" => { stroke(img, p); transparent_ok(&mut out) }
        "shape_glow" => { shape_glow(img, p); transparent_ok(&mut out) }
        "logo_cut" => { logo_cut(img, p); transparent_ok(&mut out) }
        "edge_glow" => edge_glow(img, p),
        "echoing_glow" => echoing_glow(img, p),
        "glint" => glint(img, p),
        "colourful_glow" => colourful_glow(img, p),
        "volumetric_rays" => volumetric_rays(img, p),
        "light_leaks" => light_leaks(img, p, secs),
        "lens_flare" => lens_flare(img, p),
        "picture_lights" => picture_lights(img, p),
        _ => return None,
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 64;
    const H: usize = 48;

    fn solid(rgba: [u8; 4]) -> Vec<u8> {
        rgba.iter().copied().cycle().take(W * H * 4).collect()
    }

    fn run_at(kind: &str, params: &[(&str, f64)], px: &mut Vec<u8>, secs: f64) -> Outcome {
        let p = |n: &str| params.iter().find(|(k, _)| *k == n).map_or(0.0, |(_, v)| *v);
        apply(kind, &p, &mut Img { w: W, h: H, px }, secs).unwrap_or_else(|| panic!("{kind} is known"))
    }

    fn run(kind: &str, params: &[(&str, f64)], px: &mut Vec<u8>) -> Outcome {
        run_at(kind, params, px, 0.0)
    }

    fn at(px: &[u8], x: usize, y: usize) -> [u8; 4] {
        let i = (y * W + x) * 4;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    }

    /// A picture with a solid square in the middle and nothing around it.
    fn square(rgba: [u8; 4]) -> Vec<u8> {
        let mut px = vec![0u8; W * H * 4];
        for y in 16..32 {
            for x in 24..40 {
                let i = (y * W + x) * 4;
                px[i..i + 4].copy_from_slice(&rgba);
            }
        }
        px
    }

    /// Dark on the left half, light on the right.
    fn halves() -> Vec<u8> {
        let mut px = solid([0, 0, 0, 255]);
        for y in 0..H {
            for x in W / 2..W {
                let i = (y * W + x) * 4;
                px[i..i + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
        px
    }

    fn sum_alpha(px: &[u8]) -> u32 {
        px.chunks_exact(4).map(|q| q[3] as u32).sum()
    }

    fn mean_luma(px: &[u8]) -> f32 {
        px.chunks_exact(4).map(|q| luma(f(q[0]), f(q[1]), f(q[2]))).sum::<f32>() / (px.len() / 4) as f32
    }

    #[test]
    fn blurs_soften_an_edge_and_the_focus_band_keeps_its_middle_sharp() {
        let mut a = halves();
        run("defocus_blur", &[("percent", 60.0)], &mut a);
        let mid = at(&a, W / 2, 20)[0];
        assert!(mid > 60 && mid < 200, "the edge is half way: {mid}");
        // Stripes: sharp in the band, blurred outside.
        let stripes = |px: &Vec<u8>, y: usize| (0..W - 1).map(|x| (at(px, x, y)[0] as i32 - at(px, x + 1, y)[0] as i32).abs()).sum::<i32>();
        let mut s = solid([0, 0, 0, 255]);
        for y in 0..H { for x in (0..W).step_by(2) { let i = (y * W + x) * 4; s[i..i + 3].copy_from_slice(&[255, 255, 255]); } }
        let band = [("center_x", 50.0), ("center_y", 50.0), ("angle", 0.0), ("size", 25.0), ("feather", 15.0), ("amount", 100.0)];
        let mut b2 = s.clone();
        run("focus_blur", &[band.to_vec(), vec![("show", 0.0)]].concat(), &mut b2);
        assert!(stripes(&b2, 24) > stripes(&b2, 2) * 3, "sharp in the band {} blurred at the top {}", stripes(&b2, 24), stripes(&b2, 2));
        let mut shown = s.clone();
        run("focus_blur", &[band.to_vec(), vec![("show", 1.0)]].concat(), &mut shown);
        assert!(at(&shown, 10, 24)[0] < 20 && at(&shown, 10, 2)[0] > 235, "the mask is dark in the band");
        // Rows that alternate become steadier.
        let mut rows = solid([0, 0, 0, 255]);
        for y in (0..H).step_by(2) { for x in 0..W { let i = (y * W + x) * 4; rows[i..i + 3].copy_from_slice(&[255, 255, 255]); } }
        let before = (0..H - 1).map(|y| (at(&rows, 5, y)[0] as i32 - at(&rows, 5, y + 1)[0] as i32).abs()).sum::<i32>();
        run("calm_thin_lines", &[("softness", 60.0)], &mut rows);
        let after = (0..H - 1).map(|y| (at(&rows, 5, y)[0] as i32 - at(&rows, 5, y + 1)[0] as i32).abs()).sum::<i32>();
        assert!(after < before / 2, "{before} -> {after}");
    }

    #[test]
    fn bokeh_turns_a_bright_dot_into_the_shape_of_the_lens_and_compound_blur_follows_brightness() {
        let mut dot = solid([0, 0, 0, 255]);
        let i = (24 * W + 32) * 4;
        dot[i..i + 3].copy_from_slice(&[255, 255, 255]);
        let lit = |px: &Vec<u8>| px.chunks_exact(4).filter(|q| q[0] > 8).count();
        let mut round = dot.clone();
        run("bokeh_blur", &[("amount", 100.0), ("shape", 0.0), ("rotation", 0.0), ("highlight", 100.0), ("threshold", 200.0)], &mut round);
        let mut hex = dot.clone();
        run("bokeh_blur", &[("amount", 100.0), ("shape", 4.0), ("rotation", 0.0), ("highlight", 100.0), ("threshold", 200.0)], &mut hex);
        assert!(lit(&round) > 10 && lit(&hex) > 10, "{} {}", lit(&round), lit(&hex));
        assert_ne!(lit(&round), lit(&hex), "a hexagon is not a circle");
        assert!(round.chunks_exact(4).any(|q| q[0] > 60), "a bright disc, not a smudge");
        // Light parts are blurred, dark ones left alone, or the other way round.
        let mut half = halves();
        run("blur_by_brightness", &[("max", 80.0), ("invert", 0.0)], &mut half);
        let mut inv = halves();
        run("blur_by_brightness", &[("max", 80.0), ("invert", 1.0)], &mut inv);
        assert_eq!(at(&half, 2, 20)[0], 0, "dark stays sharp");
        assert_ne!(at(&half, W / 2 + 1, 20)[0], 255, "light is blurred");
        assert_ne!(at(&inv, W / 2 - 1, 20)[0], 0, "inverted: dark is blurred");
    }

    #[test]
    fn tiles_and_clones_repeat_the_picture() {
        let mut g = solid([0, 0, 0, 255]);
        for y in 0..H { for x in 0..W { let i = (y * W + x) * 4; g[i] = (x * 4) as u8; } }
        let mut t = g.clone();
        run("replicate", &[("count", 2.0)], &mut t);
        assert!((at(&t, 4, 10)[0] as i32 - at(&t, 36, 10)[0] as i32).abs() < 12, "the second tile starts the same: {} {}", at(&t, 4, 10)[0], at(&t, 36, 10)[0]);
        let mut c = g.clone();
        let o = run("clone", &[("columns", 2.0), ("rows", 2.0), ("gap", 100.0), ("mirror", 0.0)], &mut c);
        assert!(o.alpha);
        assert_eq!(at(&c, 1, 1)[3], 0, "the gap is see-through");
        assert!(c.chunks_exact(4).filter(|q| q[3] == 255).count() > W * H / 4);
    }

    #[test]
    fn transform_moves_scales_turns_and_fades() {
        let base = square([255, 0, 0, 255]);
        let tf = |extra: &[(&str, f64)]| {
            let mut params = vec![("anchor_x", 50.0), ("anchor_y", 50.0), ("position_x", 0.0), ("position_y", 0.0), ("scale", 100.0), ("scale_height", 100.0), ("uniform", 1.0), ("skew", 0.0), ("skew_axis", 0.0), ("rotation", 0.0), ("opacity", 100.0)];
            for (k, v) in extra { params.iter_mut().for_each(|(n, x)| if n == k { *x = *v }); }
            let mut px = base.clone();
            let o = run("transform", &params, &mut px);
            (px, o)
        };
        let (same, _) = tf(&[]);
        assert_eq!(same, base);
        let (moved, o) = tf(&[("position_x", 25.0)]);
        assert!(o.alpha);
        assert_eq!(at(&moved, 24 + 16, 24)[3], 255, "the square moved a quarter of the width right");
        assert_eq!(at(&moved, 24, 24)[3], 0);
        let (small, _) = tf(&[("scale", 50.0)]);
        assert!(sum_alpha(&small) < sum_alpha(&base) / 3, "half the size is a quarter of the area");
        let (faded, _) = tf(&[("opacity", 50.0)]);
        assert_eq!(at(&faded, 32, 24)[3], 128);
        // A quarter turn of a wide shape makes it tall.
        let mut wide = vec![0u8; W * H * 4];
        for y in 20..28 { for x in 8..56 { let i = (y * W + x) * 4; wide[i..i + 4].copy_from_slice(&[255, 255, 255, 255]); } }
        let mut turned = wide.clone();
        run("transform", &[("anchor_x", 50.0), ("anchor_y", 50.0), ("scale", 100.0), ("scale_height", 100.0), ("uniform", 1.0), ("rotation", 90.0), ("opacity", 100.0)], &mut turned);
        assert!(at(&turned, 32, 5)[3] == 255 && at(&turned, 10, 24)[3] == 0, "now tall, not wide");
    }

    #[test]
    fn space_turns_pinned_corners_and_displacement_change_the_shape() {
        let base = solid([200, 100, 50, 255]);
        let mut swivel = base.clone();
        let o = run("swivel_tilt", &[("swivel", 50.0), ("tilt", 0.0), ("distance", 0.0)], &mut swivel);
        assert!(o.alpha && sum_alpha(&swivel) < sum_alpha(&base) * 9 / 10, "narrower on one side");
        assert_eq!(at(&swivel, 32, 24)[0], 200, "the middle keeps its colour");
        let half_alpha = |px: &Vec<u8>, left: bool| (0..H).flat_map(|y| (if left { 0..W / 2 } else { W / 2..W }).map(move |x| (x, y))).map(|(x, y)| at(px, x, y)[3] as u32).sum::<u32>();
        assert_ne!(half_alpha(&swivel, true), half_alpha(&swivel, false), "one side nearer than the other");
        let mut flat = base.clone();
        run("rotate_3d", &[("rot_x", 0.0), ("rot_y", 0.0), ("rot_z", 0.0), ("perspective", 200.0), ("z", 0.0), ("hide_back", 1.0)], &mut flat);
        assert_eq!(at(&flat, 32, 24)[3], 255, "the front shows");
        let mut back = base.clone();
        run("rotate_3d", &[("rot_x", 0.0), ("rot_y", 180.0), ("rot_z", 0.0), ("perspective", 200.0), ("z", 0.0), ("hide_back", 1.0)], &mut back);
        assert_eq!(sum_alpha(&back), 0, "the back is hidden");
        let mut zed = square([255, 255, 255, 255]);
        run("rotate_3d", &[("rot_x", 0.0), ("rot_y", 0.0), ("rot_z", 90.0), ("perspective", 200.0), ("z", 0.0), ("hide_back", 0.0)], &mut zed);
        assert_eq!(at(&zed, 32, 24)[3], 255);
        // Pinning.
        let pin = |ul: (f64, f64), ur: (f64, f64), lr: (f64, f64), ll: (f64, f64)| { let mut px = base.clone(); run("pin_corners", &[("ul_x", ul.0), ("ul_y", ul.1), ("ur_x", ur.0), ("ur_y", ur.1), ("lr_x", lr.0), ("lr_y", lr.1), ("ll_x", ll.0), ("ll_y", ll.1)], &mut px); px };
        let ident = pin((0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0));
        assert!(ident.chunks_exact(4).all(|q| q[3] == 255 && q[0] == 200));
        let small = pin((25.0, 25.0), (75.0, 25.0), (75.0, 75.0), (25.0, 75.0));
        assert_eq!(at(&small, 2, 2)[3], 0);
        assert_eq!(at(&small, 32, 24)[0], 200);
        let trapezoid = pin((20.0, 0.0), (80.0, 0.0), (100.0, 100.0), (0.0, 100.0));
        assert_eq!(at(&trapezoid, 2, 2)[3], 0, "the top corners are pulled in");
        assert_eq!(at(&trapezoid, 2, H - 3)[3], 255, "the bottom corners are not");
        // Displacement.
        let mut g = solid([0, 0, 0, 255]);
        for y in 0..H { for x in 0..W { let i = (y * W + x) * 4; g[i] = (x * 4) as u8; } }
        let params = |amount: f64| vec![("displacement", 0.0), ("amount", amount), ("size", 100.0), ("offset_x", 0.0), ("offset_y", 0.0), ("complexity", 3.0), ("evolution", 1.0), ("seed", 3.0)];
        let mut none = g.clone();
        run("ripple_warp", &params(0.0), &mut none);
        assert_eq!(none, g);
        let (mut a, mut b2) = (g.clone(), g.clone());
        run_at("ripple_warp", &params(80.0), &mut a, 0.0);
        run_at("ripple_warp", &params(80.0), &mut b2, 2.0);
        assert_ne!(a, g);
        assert_ne!(a, b2, "it moves with time");
    }

    #[test]
    fn moves_over_time_start_and_end_where_they_say() {
        let base = solid([255, 255, 255, 255]);
        let ease0 = [("seconds", 1.0), ("easing", 0.0)];
        let grow = |secs: f64| { let mut px = base.clone(); let mut ps = vec![("from", 0.0), ("to", 100.0), ("center_x", 50.0), ("center_y", 50.0)]; ps.extend(ease0); run_at("grow", &ps, &mut px, secs); px };
        assert!(sum_alpha(&grow(0.0)) < sum_alpha(&base) / 50);
        assert!(sum_alpha(&grow(0.5)) > sum_alpha(&grow(0.1)));
        assert_eq!(grow(2.0), base);
        let shrink = |secs: f64| { let mut px = base.clone(); let mut ps = vec![("from", 100.0), ("to", 0.0), ("center_x", 50.0), ("center_y", 50.0)]; ps.extend(ease0); run_at("shrink", &ps, &mut px, secs); px };
        assert_eq!(shrink(0.0), base);
        assert!(sum_alpha(&shrink(2.0)) < sum_alpha(&base) / 50);
        let mv = |secs: f64, blur: f64| { let mut px = square([255, 0, 0, 255]); let mut ps = vec![("from_x", -50.0), ("from_y", 0.0), ("to_x", 0.0), ("to_y", 0.0), ("motion_blur", blur)]; ps.extend(ease0); run_at("move", &ps, &mut px, secs); px };
        assert_eq!(at(&mv(0.0, 0.0), 2, 24)[3], 255, "starts half a width to the left");
        assert_eq!(at(&mv(2.0, 0.0), 32, 24)[3], 255);
        assert_ne!(mv(0.5, 1.0), mv(0.5, 0.0), "smeared");
        let spin = |secs: f64| { let mut px = square([255, 0, 0, 255]); for y in 16..20 { for x in 24..40 { let i = (y * W + x) * 4; px[i..i + 4].copy_from_slice(&[0, 255, 0, 255]); } } let mut ps = vec![("amount", 180.0), ("center_x", 50.0), ("center_y", 50.0), ("scale", 100.0)]; ps.extend(ease0); run_at("spin", &ps, &mut px, secs); px };
        assert_eq!(at(&spin(0.0), 32, 17)[1], 255, "the green stripe is at the top at first");
        assert_eq!(at(&spin(2.0), 32, 30)[1], 255, "and at the bottom after half a turn");
    }

    #[test]
    fn margins_wiggles_and_alignment() {
        let base = solid([255, 255, 255, 255]);
        let mut sp = base.clone();
        run("spacer", &[("left", 10.0), ("top", 10.0), ("right", 10.0), ("bottom", 10.0), ("uniform", 1.0), ("radius", 0.0), ("fill", 1.0), ("color_r", 255.0), ("color_g", 0.0), ("color_b", 0.0)], &mut sp);
        assert_eq!(at(&sp, 1, 1), [255, 0, 0, 255], "the margin is filled");
        assert_eq!(at(&sp, 32, 24), [255, 255, 255, 255]);
        let mut clear = base.clone();
        run("spacer", &[("left", 10.0), ("top", 10.0), ("uniform", 1.0), ("fill", 0.0)], &mut clear);
        assert_eq!(at(&clear, 1, 1)[3], 0);
        let wig = |secs: f64, amount: f64| { let mut px = square([255, 0, 0, 255]); run_at("wiggle", &[("frequency", 3.0), ("amount", amount), ("rotation", 0.0), ("scale", 0.0), ("dimensions", 0.0), ("seed", 4.0)], &mut px, secs); px };
        assert_eq!(wig(0.7, 0.0), square([255, 0, 0, 255]));
        assert_ne!(wig(0.7, 200.0), wig(1.9, 200.0));
        let mut a = square([255, 0, 0, 255]);
        run("snap_edges", &[("horizontal", 0.0), ("vertical", 0.0), ("margin_x", 0.0), ("margin_y", 0.0)], &mut a);
        assert_eq!(at(&a, 0, 0)[3], 255, "the shape is in the corner now");
        assert_eq!(at(&a, 40, 30)[3], 0);
        let mut c = square([255, 0, 0, 255]);
        run("snap_edges", &[("horizontal", 2.0), ("vertical", 2.0), ("margin_x", 0.0), ("margin_y", 0.0)], &mut c);
        assert_eq!(at(&c, W - 1, H - 1)[3], 255);
    }

    #[test]
    fn the_film_curve_goes_there_and_back() {
        let params = |conv: f64| vec![("conversion", conv), ("black10", 95.0), ("black_internal", 0.0), ("white10", 685.0), ("white_internal", 100.0), ("gamma", 1.7), ("rolloff", 0.0)];
        let mut g = solid([0, 0, 0, 255]);
        for y in 0..H { for x in 0..W { let i = (y * W + x) * 4; g[i] = (20 + x * 3) as u8; g[i + 1] = g[i]; g[i + 2] = g[i]; } }
        let mut x = g.clone();
        run("film_scan_curve", &params(1.0), &mut x);
        assert_ne!(x, g);
        run("film_scan_curve", &params(0.0), &mut x);
        assert!(x.chunks_exact(4).zip(g.chunks_exact(4)).all(|(a, b)| (a[0] as i32 - b[0] as i32).abs() <= 3), "back again");
        // The film curve lifts the shadows when going to log.
        let mut dark = solid([30, 30, 30, 255]);
        run("film_scan_curve", &params(1.0), &mut dark);
        assert!(dark[0] > 50, "{}", dark[0]);
    }

    #[test]
    fn painting_and_rough_edges() {
        let mut n = solid([0, 0, 0, 255]);
        for (i, q) in n.chunks_exact_mut(4).enumerate() { let v = (hash(i as u32, 1, 2) * 255.0) as u8; q[0] = v; q[1] = v; q[2] = v; }
        let mut painted = n.clone();
        run("painted_look", &[("angle", 45.0), ("size", 6.0), ("length", 12.0), ("density", 60.0), ("randomness", 20.0), ("blend", 100.0)], &mut painted);
        let rough = |px: &Vec<u8>| (0..W - 1).map(|x| (at(px, x, 20)[0] as i32 - at(px, x + 1, 20)[0] as i32).abs()).sum::<i32>();
        assert!(rough(&painted) < rough(&n) / 2, "strokes smooth the noise: {} -> {}", rough(&n), rough(&painted));
        assert!((mean_luma(&painted) - mean_luma(&n)).abs() < 0.1);
        let mut disc = vec![0u8; W * H * 4];
        for y in 0..H { for x in 0..W { if ((x as f32 - 32.0).powi(2) + (y as f32 - 24.0).powi(2)).sqrt() < 16.0 { let i = (y * W + x) * 4; disc[i..i + 4].copy_from_slice(&[255, 255, 255, 255]); } } }
        let mut r = disc.clone();
        run("rough_edges", &[("edge_type", 0.0), ("border", 60.0), ("sharpness", 30.0), ("scale", 8.0), ("stretch", 1.0), ("complexity", 3.0), ("evolution", 0.0), ("seed", 5.0)], &mut r);
        assert_eq!(at(&r, 32, 24)[3], 255, "the middle stays");
        assert_ne!(r, disc, "the edge changed");
        assert_eq!(at(&r, 2, 2)[3], 0);
    }

    #[test]
    fn shadows_outlines_bevels_and_glows_come_from_the_see_through_edge() {
        let sq = || square([255, 255, 255, 255]);
        let mut s = sq();
        run("drop_shadow", &[("color_r", 0.0), ("color_g", 0.0), ("color_b", 0.0), ("opacity", 100.0), ("direction", 135.0), ("distance", 300.0), ("softness", 0.0), ("only", 0.0)], &mut s);
        let low_right = at(&s, 44, 36);
        assert!(low_right[3] > 200 && low_right[0] < 30, "a shadow below and to the right: {low_right:?}");
        assert_eq!(at(&s, 32, 24), [255, 255, 255, 255], "the shape stays on top");
        assert_eq!(at(&s, 20, 8)[3], 0);
        let mut only = sq();
        run("drop_shadow", &[("color_r", 0.0), ("color_g", 0.0), ("color_b", 0.0), ("opacity", 100.0), ("direction", 135.0), ("distance", 300.0), ("softness", 0.0), ("only", 1.0)], &mut only);
        assert!(at(&only, 32, 24)[0] < 30, "only the shadow");
        let mut l = sq();
        run("long_shadow", &[("angle", 90.0), ("length", 600.0), ("color_r", 0.0), ("color_g", 0.0), ("color_b", 0.0), ("opacity", 100.0), ("fade", 0.0), ("only", 0.0)], &mut l);
        assert!(at(&l, 50, 24)[3] > 200 && at(&l, 60, 24)[3] == 0, "it runs 20 pixels to the right");
        let mut st = sq();
        run("stroke", &[("color_r", 255.0), ("color_g", 0.0), ("color_b", 0.0), ("width", 90.0), ("position", 0.0), ("opacity", 100.0), ("only", 0.0)], &mut st);
        assert_eq!(at(&st, 22, 24), [255, 0, 0, 255], "an outline outside");
        assert_eq!(at(&st, 32, 24), [255, 255, 255, 255]);
        let mut inside = sq();
        run("stroke", &[("color_r", 255.0), ("color_g", 0.0), ("color_b", 0.0), ("width", 90.0), ("position", 1.0), ("opacity", 100.0), ("only", 0.0)], &mut inside);
        assert_eq!(at(&inside, 25, 24)[1], 0, "an outline inside");
        assert_eq!(at(&inside, 22, 24)[3], 0);
        let mut g = sq();
        run("shape_glow", &[("glow", 600.0), ("brightness", 200.0), ("start_color_r", 255.0), ("start_color_g", 200.0), ("start_color_b", 0.0), ("end_color_r", 255.0), ("end_color_g", 0.0), ("end_color_b", 0.0), ("use_end", 1.0), ("fade_out", 1.0)], &mut g);
        assert!(at(&g, 20, 24)[3] > 20 && at(&g, 20, 24)[0] > 200, "a glow outside the shape");
        let mut bv = sq();
        run("edge_bevel", &[("thickness", 150.0), ("angle", 0.0), ("color_r", 255.0), ("color_g", 255.0), ("color_b", 255.0), ("intensity", 100.0)], &mut bv);
        assert_ne!(at(&bv, 32, 17)[0], at(&bv, 32, 30)[0], "one edge lit, the opposite one in shade");
    }

    #[test]
    fn a_logo_is_cut_out_of_its_ground() {
        let mut px = solid([255, 255, 255, 255]);
        for y in 16..32 { for x in 24..40 { let i = (y * W + x) * 4; px[i..i + 3].copy_from_slice(&[20, 20, 20]); } }
        let mut a = px.clone();
        run("logo_cut", &[("background", 0.0), ("color_r", 255.0), ("color_g", 255.0), ("color_b", 255.0), ("threshold", 128.0), ("softness", 20.0), ("unmultiply", 1.0), ("invert", 0.0)], &mut a);
        assert_eq!((at(&a, 2, 2)[3], at(&a, 32, 24)[3]), (0, 255));
        let mut inv = px.clone();
        run("logo_cut", &[("background", 0.0), ("color_r", 255.0), ("color_g", 255.0), ("color_b", 255.0), ("threshold", 128.0), ("softness", 20.0), ("unmultiply", 0.0), ("invert", 1.0)], &mut inv);
        assert_eq!((at(&inv, 2, 2)[3], at(&inv, 32, 24)[3]), (255, 0));
    }

    fn with(mut a: Vec<(&'static str, f64)>, b: Vec<(&'static str, f64)>) -> Vec<(&'static str, f64)> {
        a.extend(b);
        a
    }

    #[test]
    fn glows_and_lights_add_light_where_they_should() {
        let white = vec![("color_r", 255.0), ("color_g", 255.0), ("color_b", 255.0)];
        let mut dot = solid([10, 10, 10, 255]);
        for y in 22..26 { for x in 30..34 { let i = (y * W + x) * 4; dot[i..i + 3].copy_from_slice(&[255, 255, 255]); } }
        // Edges.
        let mut e = halves();
        run("edge_glow", &[("threshold", 20.0), ("width", 100.0), ("radius", 150.0), ("intensity", 300.0), ("only", 0.0), ("color_r", 255.0), ("color_g", 0.0), ("color_b", 0.0)], &mut e);
        assert!(at(&e, W / 2 - 3, 20)[0] > at(&halves(), W / 2 - 3, 20)[0] + 20, "the dark side of the edge glows red");
        assert_eq!(at(&e, 5, 20)[0], 0, "flat parts are not touched");
        // Echoing glow, colourful glow, rays: more light round the dot.
        let around = |px: &Vec<u8>| at(px, 40, 24)[0] as i32 - 10;
        let mut ec = dot.clone();
        run("echoing_glow", &with(vec![("threshold", 200.0), ("echoes", 4.0), ("radius", 400.0), ("spread", 20.0), ("intensity", 200.0), ("decay", 80.0)], white.clone()), &mut ec);
        assert!(around(&ec) > 10, "{}", around(&ec));
        let mut wg = dot.clone();
        run("colourful_glow", &with(vec![("threshold", 200.0), ("radius", 150.0), ("intensity", 400.0), ("saturation", 100.0), ("use_color", 0.0), ("mode", 0.0)], white.clone()), &mut wg);
        assert!(around(&wg) > 10);
        let mut vr = dot.clone();
        run("volumetric_rays", &with(vec![("center_x", 100.0), ("center_y", 50.0), ("threshold", 200.0), ("length", 100.0), ("intensity", 300.0), ("only", 0.0)], white.clone()), &mut vr);
        assert!(at(&vr, 20, 24)[0] > 15 || at(&vr, 8, 24)[0] > 10, "rays reach away from the light");
        // Star rays go along their lines and not between them.
        let mut gl = dot.clone();
        run("glint", &with(vec![("threshold", 200.0), ("rays", 2.0), ("length", 1200.0), ("rotation", 0.0), ("intensity", 300.0), ("colorize", 0.0)], white.clone()), &mut gl);
        let (on_ray, off_ray) = (at(&gl, 44, 24)[0] as i32, at(&gl, 32, 8)[0] as i32);
        assert!(on_ray > off_ray + 5, "on the ray {on_ray}, off it {off_ray}");
        // Leaks move and change the picture.
        let leaks = |secs: f64| {
            let mut px = solid([40, 40, 40, 255]);
            let ps = vec![("intensity", 200.0), ("scale", 30.0), ("direction", 0.0), ("speed", 5.0), ("seed", 2.0), ("mode", 0.0), ("c1_r", 255.0), ("c1_g", 100.0), ("c1_b", 0.0), ("c2_r", 255.0), ("c2_g", 0.0), ("c2_b", 100.0)];
            run_at("light_leaks", &ps, &mut px, secs);
            px
        };
        assert_ne!(leaks(0.0), solid([40, 40, 40, 255]));
        assert_ne!(leaks(0.0), leaks(3.0));
        // A flare lights the picture round its centre.
        let mut fl = solid([0, 0, 0, 255]);
        run("lens_flare", &with(vec![("center_x", 30.0), ("center_y", 30.0), ("brightness", 150.0), ("blend", 0.0), ("lens_type", 1.0), ("size", 60.0), ("ghosts", 3.0)], white), &mut fl);
        assert!(at(&fl, 19, 14)[0] > 150 && at(&fl, W - 2, H - 2)[0] < at(&fl, 19, 14)[0] / 2, "bright at the light: {} {}", at(&fl, 19, 14)[0], at(&fl, W - 2, H - 2)[0]);
    }

    #[test]
    fn lights_on_the_picture_shine_where_they_are_put() {
        let mut ps: Vec<(String, f64)> = vec![];
        for i in 1..=5 {
            ps.extend([(format!("l{i}_type"), if i == 1 { 2.0 } else { 0.0 }), (format!("l{i}_color_r"), 255.0), (format!("l{i}_color_g"), 255.0), (format!("l{i}_color_b"), 255.0), (format!("l{i}_center_x"), 25.0), (format!("l{i}_center_y"), 50.0),
                (format!("l{i}_major"), 50.0), (format!("l{i}_minor"), 50.0), (format!("l{i}_angle"), 0.0), (format!("l{i}_intensity"), 200.0), (format!("l{i}_focus"), 50.0)]);
        }
        ps.extend([("ambient_color_r".to_string(), 255.0), ("ambient_color_g".to_string(), 255.0), ("ambient_color_b".to_string(), 255.0), ("ambient".to_string(), 10.0), ("gloss".to_string(), 30.0), ("exposure".to_string(), 0.0), ("bump_height".to_string(), 40.0)]);
        let borrowed: Vec<(&str, f64)> = ps.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        let mut px = solid([150, 150, 150, 255]);
        run("picture_lights", &borrowed, &mut px);
        assert!(at(&px, 16, 24)[0] > at(&px, 56, 24)[0] + 30, "bright by the light {} dark far from it {}", at(&px, 16, 24)[0], at(&px, 56, 24)[0]);
        // No lights, just the room: darker than the picture.
        let off: Vec<(&str, f64)> = borrowed.iter().map(|(k, v)| (*k, if k.ends_with("_type") { 0.0 } else { *v })).collect();
        let mut dark = solid([150, 150, 150, 255]);
        run("picture_lights", &off, &mut dark);
        assert!(at(&dark, 30, 24)[0] < 60);
    }
}
