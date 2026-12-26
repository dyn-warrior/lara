//! Picture effects that draw things (shapes, grids, lightning, words), wipes that reveal a picture, and
//! the ones made for 360-degree pictures. Written for Lara from the plain description of what each does.

use crate::effects::{b, blur, box_pass, each_at, f, hash, luma, px_len, remap, rgb_param, sample, smooth, Img, Outcome};
use crate::effects2::{blur_plane, over, vnoise};
use crate::text::Font;
use std::f32::consts::PI;

type P<'a> = &'a dyn Fn(&str) -> f64;

/// What an effect may need to know about the clip it is on.
#[derive(Default, Clone, Copy)]
pub struct EffectCtx<'a> {
    /// The words an effect shows (set on the effect itself).
    pub text: &'a str,
    pub clip_name: &'a str,
    pub file_name: &'a str,
    /// Where the picture is in the file, in seconds, counting from the file's own start time of day.
    pub source_secs: f64,
    /// Time since the clip began on the timeline, and the position on the timeline, in seconds.
    pub clip_secs: f64,
    pub timeline_secs: f64,
    pub fps: f64,
    pub font: Option<&'a Font>,
    /// Where in the file the picture is, in seconds (the file's own time from its start).
    pub file_secs: f64,
    /// What watching the footage found: (x, y pairs, the file time of the first pair, pairs per second).
    pub track: Option<(&'a [f32], f64, f64)>,
}

fn rgb(p: P, name: &str) -> [f32; 3] {
    rgb_param(p, name)
}

/// Lay a colour on the pixel by a blend: 0 over, 1 add, 2 multiply, 3 screen.
fn paint(q: &mut [u8], col: [f32; 3], a: f32, mode: i32) {
    if a <= 0.0 {
        return;
    }
    match mode {
        1 => for c in 0..3 { q[c] = b(f(q[c]) + col[c] * a) },
        2 => for c in 0..3 { q[c] = b(f(q[c]) * (1.0 - a + col[c] * a)) },
        3 => for c in 0..3 { q[c] = b(1.0 - (1.0 - f(q[c])) * (1.0 - col[c] * a)) },
        _ => over(q, col, a),
    }
}

// ---- things drawn on the picture ----------------------------------------------------------------

fn circle(img: &mut Img, p: P) {
    let (w, h) = (img.w as f32, img.h as f32);
    let (cx, cy) = (p("center_x") as f32 / 100.0 * w, p("center_y") as f32 / 100.0 * h);
    let r = px_len(img, p("radius"));
    let feather = px_len(img, p("feather")).max(0.5);
    let (col, op, mode) = (rgb(p, "color"), p("opacity") as f32 / 100.0, p("mode").round() as i32);
    let invert = p("invert") > 0.5;
    each_at(img, |_, _, c| c);
    let wd = img.w;
    for (i, q) in img.px.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % wd) as f32 + 0.5, (i / wd) as f32 + 0.5);
        let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
        let mut a = 1.0 - smooth(r - feather * 0.5, r + feather * 0.5, d);
        if invert {
            a = 1.0 - a;
        }
        paint(q, col, a * op, mode);
    }
}

fn grid(img: &mut Img, p: P) {
    let size = px_len(img, p("size")).max(2.0);
    let border = px_len(img, p("border")).max(0.5);
    let (col, op, mode) = (rgb(p, "color"), p("opacity") as f32 / 100.0, p("mode").round() as i32);
    let wd = img.w;
    for (i, q) in img.px.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % wd) as f32, (i / wd) as f32);
        let (mx, my) = (x.rem_euclid(size), y.rem_euclid(size));
        let on = mx < border || my < border;
        if on {
            paint(q, col, op, mode);
        }
    }
}

fn checkerboard(img: &mut Img, p: P) {
    let (w, h) = (img.w as f32, img.h as f32);
    let (ax, ay) = (p("anchor_x") as f32 / 100.0 * w, p("anchor_y") as f32 / 100.0 * h);
    let (cw, ch) = (px_len(img, p("width")).max(2.0), px_len(img, p("height")).max(2.0));
    let feather = px_len(img, p("feather"));
    let (col, op, mode) = (rgb(p, "color"), p("opacity") as f32 / 100.0, p("mode").round() as i32);
    let wd = img.w;
    for (i, q) in img.px.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % wd) as f32 - ax, (i / wd) as f32 - ay);
        let (cx, cy) = ((x / cw).floor(), (y / ch).floor());
        let odd = ((cx + cy) as i32).rem_euclid(2) == 1;
        let mut a = if odd { 1.0 } else { 0.0 };
        if feather > 0.5 {
            // Soften the squares' edges.
            let (fx, fy) = (x.rem_euclid(cw), y.rem_euclid(ch));
            let d = fx.min(cw - fx).min(fy.min(ch - fy));
            let k = smooth(0.0, feather, d);
            a = 0.5 + (a - 0.5) * k;
        }
        paint(q, col, a * op, mode);
    }
}

fn ellipse(img: &mut Img, p: P) {
    let (w, h) = (img.w as f32, img.h as f32);
    let (cx, cy) = (p("center_x") as f32 / 100.0 * w, p("center_y") as f32 / 100.0 * h);
    let (rw, rh) = (px_len(img, p("width")) / 2.0, px_len(img, p("height")) / 2.0);
    let thick = px_len(img, p("thickness"));
    let soft = px_len(img, p("softness")).max(0.5);
    let (inside, outside) = (rgb(p, "inside"), rgb(p, "outside"));
    let on_clear = p("composite") > 0.5;
    let wd = img.w;
    for (i, q) in img.px.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % wd) as f32 + 0.5 - cx, (i / wd) as f32 + 0.5 - cy);
        // How far inside the ellipse, in pixels, roughly.
        let k = ((x / rw.max(1.0)).powi(2) + (y / rh.max(1.0)).powi(2)).sqrt();
        let d = (k - 1.0) * rw.min(rh).max(1.0);
        let ring = if thick > 0.5 { 1.0 - smooth(thick * 0.5 - soft * 0.5, thick * 0.5 + soft * 0.5, d.abs()) } else { 1.0 - smooth(-soft * 0.5, soft * 0.5, d) };
        let inner = if thick > 0.5 { 0.0 } else { ring };
        if on_clear {
            q.copy_from_slice(&[0, 0, 0, 0]);
        }
        if thick > 0.5 {
            over(q, inside, ring);
        } else {
            over(q, outside, if on_clear { 0.0 } else { 0.0 });
            over(q, inside, inner);
        }
    }
}

fn cell_pattern(img: &mut Img, p: P, secs: f64) {
    let (w, h) = (img.w, img.h);
    let size = px_len(img, p("size")).max(4.0);
    let kind = p("pattern").round() as i32;
    let seed = p("seed") as u32;
    let evolve = (p("evolution") as f32 * secs as f32 * 0.5).fract();
    let (ox, oy) = (px_len(img, p("offset_x")), px_len(img, p("offset_y")));
    let disperse = (p("disperse") as f32 / 100.0).clamp(0.0, 1.0);
    let contrast = p("contrast") as f32 / 100.0;
    let (invert, op) = (p("invert") > 0.5, p("opacity") as f32 / 100.0);
    let pt = |cx: i32, cy: i32| -> (f32, f32) {
        let s = seed.wrapping_add((evolve * 1000.0) as u32 * 0);
        let jx = hash(cx as u32, cy as u32, s) * disperse + (1.0 - disperse) * 0.5;
        let jy = hash(cy as u32, cx as u32, s ^ 0x55) * disperse + (1.0 - disperse) * 0.5;
        // Cells drift a little as the pattern evolves.
        let a = (evolve + hash(cx as u32, cy as u32, 9)) * 2.0 * PI;
        (cx as f32 + jx + a.cos() * 0.15 * evolve.min(1.0), cy as f32 + jy + a.sin() * 0.15 * evolve.min(1.0))
    };
    let src = img.px.clone();
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f32 + ox) / size, (y as f32 + oy) / size);
            let (iu, iv) = (u.floor() as i32, v.floor() as i32);
            let (mut f1, mut f2, mut id) = (9.0f32, 9.0f32, 0u32);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (px, py) = pt(iu + dx, iv + dy);
                    let d = ((px - u).powi(2) + (py - v).powi(2)).sqrt();
                    if d < f1 {
                        f2 = f1;
                        f1 = d;
                        id = ((iu + dx) as u32).wrapping_mul(7919) ^ ((iv + dy) as u32).wrapping_mul(104729);
                    } else if d < f2 {
                        f2 = d;
                    }
                }
            }
            let mut g = match kind {
                // Bubbles: bright in the middle of each cell.
                0 => 1.0 - f1.min(1.0),
                // Crystals: each cell its own grey.
                1 => hash(id, 3, seed),
                // Plates: dark along the joins.
                2 => (f2 - f1).min(1.0) * 2.0,
                // Pillows: bright in the middle, falling off fast.
                3 => (1.0 - f1 * 1.4).max(0.0).powi(2),
                // Net: only the lines.
                _ => 1.0 - ((f2 - f1) * 6.0).min(1.0),
            };
            g = ((g - 0.5) * (1.0 + contrast * 3.0) + 0.5).clamp(0.0, 1.0);
            if invert {
                g = 1.0 - g;
            }
            let i = (y * w + x) * 4;
            for c in 0..3 {
                img.px[i + c] = b(f(src[i + c]) * (1.0 - op) + g * op);
            }
        }
    }
}

/// Draw a soft line segment into a plane of numbers.
fn stamp_line(plane: &mut [f32], w: usize, h: usize, a: (f32, f32), c: (f32, f32), width: f32, level: f32) {
    let len = ((c.0 - a.0).powi(2) + (c.1 - a.1).powi(2)).sqrt().max(1.0);
    let steps = (len * 1.5).ceil() as i32;
    let r = (width / 2.0).max(0.6);
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let (x, y) = (a.0 + (c.0 - a.0) * t, a.1 + (c.1 - a.1) * t);
        for yy in (y - r).floor() as i32..=(y + r).ceil() as i32 {
            for xx in (x - r).floor() as i32..=(x + r).ceil() as i32 {
                if xx < 0 || yy < 0 || xx >= w as i32 || yy >= h as i32 {
                    continue;
                }
                let d = ((xx as f32 - x).powi(2) + (yy as f32 - y).powi(2)).sqrt();
                let k = (1.0 - smooth(r * 0.4, r + 0.5, d)) * level;
                let i = yy as usize * w + xx as usize;
                if k > plane[i] {
                    plane[i] = k;
                }
            }
        }
    }
}

fn bolt(points: &mut Vec<(f32, f32)>, a: (f32, f32), c: (f32, f32), amp: f32, depth: u32, rnd: &mut u32) {
    if depth == 0 {
        points.push(c);
        return;
    }
    *rnd = rnd.wrapping_mul(1664525).wrapping_add(1013904223);
    let r = (*rnd >> 8) as f32 / (1u32 << 24) as f32 - 0.5;
    let (mx, my) = ((a.0 + c.0) / 2.0, (a.1 + c.1) / 2.0);
    let (dx, dy) = (c.0 - a.0, c.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let mid = (mx - dy / len * r * amp * len, my + dx / len * r * amp * len);
    bolt(points, a, mid, amp * 0.55, depth - 1, rnd);
    bolt(points, mid, c, amp * 0.55, depth - 1, rnd);
}

fn lightning(img: &mut Img, p: P, secs: f64) {
    let (w, h) = (img.w, img.h);
    let (sx, sy) = (p("start_x") as f32 / 100.0 * w as f32, p("start_y") as f32 / 100.0 * h as f32);
    let (ex, ey) = (p("end_x") as f32 / 100.0 * w as f32, p("end_y") as f32 / 100.0 * h as f32);
    let depth = ((p("segments").clamp(1.0, 64.0)).log2().ceil() as u32 + 1).min(8);
    let amp = p("amplitude") as f32 / 100.0 * 0.6;
    let width = px_len(img, p("width")).max(1.5);
    // The bolt jumps to a new shape a few times a second.
    let flick = ((secs * p("speed").max(0.0)).floor() as u32).wrapping_mul(2654435761);
    let mut rnd = (p("seed") as u32).wrapping_add(flick).wrapping_mul(747796405) | 1;
    let mut path = vec![(sx, sy)];
    bolt(&mut path, (sx, sy), (ex, ey), amp, depth, &mut rnd);
    let mut core = vec![0.0f32; w * h];
    for seg in path.windows(2) {
        stamp_line(&mut core, w, h, seg[0], seg[1], width, 1.0);
    }
    // Forks off the main bolt.
    let forks = (p("branching") as f32 / 100.0 * 6.0).round() as usize;
    for k in 0..forks {
        rnd = rnd.wrapping_mul(1664525).wrapping_add(1013904223);
        let at = path[(rnd as usize >> 8) % path.len()];
        let ang = ((rnd >> 4) as f32 / (u32::MAX >> 4) as f32 - 0.5) * PI + (ey - sy).atan2(ex - sx);
        let len = ((ex - sx).hypot(ey - sy)) * 0.25 * (1.0 + (k % 3) as f32 * 0.2);
        let end = (at.0 + ang.cos() * len, at.1 + ang.sin() * len);
        let mut sub = vec![at];
        bolt(&mut sub, at, end, amp, depth.saturating_sub(2).max(1), &mut rnd);
        for seg in sub.windows(2) {
            stamp_line(&mut core, w, h, seg[0], seg[1], width * 0.6, 0.8);
        }
    }
    let mut glow = core.clone();
    blur_plane(&mut glow, w, h, width * 4.0);
    let (white, outer, inner) = (rgb(p, "core"), rgb(p, "outside"), rgb(p, "inside"));
    let mode = p("mode").round() as i32;
    for (i, q) in img.px.chunks_exact_mut(4).enumerate() {
        let (c, g) = (core[i], glow[i].min(1.0));
        // Outside glow, then the inner glow colour near the bolt, then the white core.
        paint(q, outer, (g * 1.6).min(1.0) * (1.0 - c), 1);
        paint(q, inner, c * 0.8, if mode == 1 { 0 } else { 1 });
        paint(q, white, c, 1);
    }
}

// ---- shapes, filling and painting -----------------------------------------------------------------

fn star_points(n: usize, outer: f32, inner: f32) -> Vec<(f32, f32)> {
    (0..n * 2).map(|i| {
        let a = -PI / 2.0 + i as f32 * PI / n as f32;
        let r = if i % 2 == 0 { outer } else { inner };
        (a.cos() * r, a.sin() * r)
    }).collect()
}

fn in_polygon(pts: &[(f32, f32)], x: f32, y: f32) -> bool {
    let mut inside = false;
    let mut j = pts.len() - 1;
    for i in 0..pts.len() {
        let (a, c) = (pts[i], pts[j]);
        if (a.1 > y) != (c.1 > y) && x < (c.0 - a.0) * (y - a.1) / (c.1 - a.1) + a.0 {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn dist_to_edges(pts: &[(f32, f32)], x: f32, y: f32) -> f32 {
    let mut best = f32::MAX;
    for i in 0..pts.len() {
        let (a, c) = (pts[i], pts[(i + 1) % pts.len()]);
        let (dx, dy) = (c.0 - a.0, c.1 - a.1);
        let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
        let d = ((x - a.0 - dx * t).powi(2) + (y - a.1 - dy * t).powi(2)).sqrt();
        best = best.min(d);
    }
    best
}

fn shape(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let kind = p("shape").round() as i32;
    let (sw, sh) = (p("size_x") as f32 / 100.0 * w as f32 / 2.0, p("size_y") as f32 / 100.0 * h as f32 / 2.0);
    let (cx, cy) = (p("position_x") as f32 / 100.0 * w as f32, p("position_y") as f32 / 100.0 * h as f32);
    let rot = (p("rotation") as f32).to_radians();
    let (rs, rc) = rot.sin_cos();
    let sides = p("sides").round().clamp(3.0, 24.0) as usize;
    let corner = px_len(img, p("corner_radius"));
    let (fill, stroke) = (p("fill") > 0.5, p("stroke") > 0.5);
    let (fill_col, stroke_col) = (rgb(p, "fill_color"), rgb(p, "stroke_color"));
    let sw_px = px_len(img, p("stroke_width")).max(0.5);
    let opacity = p("opacity") as f32 / 100.0;
    let outline: Vec<(f32, f32)> = match kind {
        2 => (0..sides).map(|i| { let a = -PI / 2.0 + i as f32 * 2.0 * PI / sides as f32; (a.cos() * sw, a.sin() * sh) }).collect(),
        3 => star_points(p("points").round().clamp(3.0, 24.0) as usize, 1.0, 0.45).iter().map(|(x, y)| (x * sw, y * sh)).collect(),
        _ => vec![],
    };
    // Signed distance (negative inside) to the shape, in pixels, for a point relative to its middle.
    let sdf = |x: f32, y: f32| -> f32 {
        match kind {
            1 => { let k = ((x / sw.max(1.0)).powi(2) + (y / sh.max(1.0)).powi(2)).sqrt(); (k - 1.0) * sw.min(sh).max(1.0) }
            2 | 3 => { let d = dist_to_edges(&outline, x, y); if in_polygon(&outline, x, y) { -d } else { d } }
            _ => { let r = corner.min(sw).min(sh); let (qx, qy) = (x.abs() - (sw - r), y.abs() - (sh - r)); (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r }
        }
    };
    // The shape's coverage, and its shadow if there is one.
    let mut cover = vec![0.0f32; w * h];
    let mut body = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let (lx, ly) = (dx * rc + dy * rs, -dx * rs + dy * rc);
            let d = sdf(lx, ly);
            body[y * w + x] = 1.0 - smooth(-0.5, 0.5, d);
            cover[y * w + x] = if stroke { 1.0 - smooth(sw_px / 2.0 - 0.5, sw_px / 2.0 + 0.5, d.abs()) } else { 0.0 };
        }
    }
    if p("shadow") > 0.5 {
        let dir = (p("shadow_angle") as f32).to_radians();
        let dist = px_len(img, p("shadow_distance"));
        let mut sh_plane = vec![0.0f32; w * h];
        let (ox, oy) = (dir.sin() * dist, -dir.cos() * dist);
        for y in 0..h {
            for x in 0..w {
                let (sx, sy) = (x as f32 - ox, y as f32 - oy);
                if sx >= 0.0 && sy >= 0.0 && (sx as usize) < w && (sy as usize) < h {
                    sh_plane[y * w + x] = body[sy as usize * w + sx as usize];
                }
            }
        }
        blur_plane(&mut sh_plane, w, h, px_len(img, p("shadow_blur")));
        let (sc, so) = (rgb(p, "shadow_color"), p("shadow_opacity") as f32 / 100.0);
        for (i, q) in img.px.chunks_exact_mut(4).enumerate() {
            over(q, sc, sh_plane[i] * so * opacity);
        }
    }
    for (i, q) in img.px.chunks_exact_mut(4).enumerate() {
        if fill {
            over(q, fill_col, body[i] * opacity);
        }
        if stroke {
            over(q, stroke_col, cover[i] * opacity);
        }
    }
}

fn paint_bucket(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let (sx, sy) = (((p("point_x") / 100.0) * w as f64) as usize, ((p("point_y") / 100.0) * h as f64) as usize);
    let (sx, sy) = (sx.min(w - 1), sy.min(h - 1));
    let tol = p("tolerance") as i32;
    let seed: Vec<u8> = img.px[(sy * w + sx) * 4..(sy * w + sx) * 4 + 4].to_vec();
    let near = |px: &[u8], i: usize| (0..3).all(|c| (px[i * 4 + c] as i32 - seed[c] as i32).abs() <= tol);
    let mut region = vec![false; w * h];
    let mut stack = vec![(sx, sy)];
    while let Some((x, y)) = stack.pop() {
        let i = y * w + x;
        if region[i] || !near(img.px, i) {
            continue;
        }
        region[i] = true;
        if x > 0 { stack.push((x - 1, y)); }
        if x + 1 < w { stack.push((x + 1, y)); }
        if y > 0 { stack.push((x, y - 1)); }
        if y + 1 < h { stack.push((x, y + 1)); }
    }
    let (col, op, mode) = (rgb(p, "color"), p("opacity") as f32 / 100.0, p("mode").round() as i32);
    let invert = p("invert") > 0.5;
    for (i, q) in img.px.chunks_exact_mut(4).enumerate() {
        if region[i] != invert {
            paint(q, col, op, mode);
        }
    }
}

fn bezier(pts: [(f32, f32); 4], t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    (pts[0].0 * k[0] + pts[1].0 * k[1] + pts[2].0 * k[2] + pts[3].0 * k[3], pts[0].1 * k[0] + pts[1].1 * k[1] + pts[2].1 * k[2] + pts[3].1 * k[3])
}

fn write_on(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let pt = |i: usize| (p(&format!("x{i}")) as f32 / 100.0 * w as f32, p(&format!("y{i}")) as f32 / 100.0 * h as f32);
    let pts = [pt(1), pt(2), pt(3), pt(4)];
    let size = px_len(img, p("size")).max(1.0);
    let hardness = (p("hardness") as f32 / 100.0).clamp(0.0, 1.0);
    let progress = (p("stroke_length") as f32 / 100.0).clamp(0.0, 1.0);
    let mut plane = vec![0.0f32; w * h];
    let steps = ((pts[0].0 - pts[3].0).hypot(pts[0].1 - pts[3].1) * 2.0 + 20.0) as i32;
    let r = size / 2.0;
    for s in 0..=((steps as f32 * progress) as i32) {
        let t = s as f32 / steps.max(1) as f32;
        let (x, y) = bezier(pts, t.min(1.0));
        for yy in (y - r).floor() as i32..=(y + r).ceil() as i32 {
            for xx in (x - r).floor() as i32..=(x + r).ceil() as i32 {
                if xx < 0 || yy < 0 || xx >= w as i32 || yy >= h as i32 {
                    continue;
                }
                let d = ((xx as f32 - x).powi(2) + (yy as f32 - y).powi(2)).sqrt();
                let k = 1.0 - smooth(r * hardness, r + 0.5, d);
                let i = yy as usize * w + xx as usize;
                if k > plane[i] {
                    plane[i] = k;
                }
            }
        }
    }
    let (col, op, style) = (rgb(p, "color"), p("opacity") as f32 / 100.0, p("style").round() as i32);
    for (i, q) in img.px.chunks_exact_mut(4).enumerate() {
        let a = plane[i] * op;
        match style {
            // Only where the brush went, the picture shows through.
            2 => q[3] = b(f(q[3]) * plane[i]),
            // The brush alone, on nothing.
            1 => q.copy_from_slice(&[b(col[0]), b(col[1]), b(col[2]), b(a)]),
            _ => over(q, col, a),
        }
    }
}

// ---- words on the picture ----------------------------------------------------------------------

fn frames_of(secs: f64, fps: f64) -> i64 {
    (secs * fps.max(1.0) + 0.001).floor() as i64
}

fn timecode(secs: f64, fps: f64) -> String {
    let base = fps.round().max(1.0) as i64;
    let n = frames_of(secs, fps);
    format!("{:02}:{:02}:{:02}:{:02}", n / (base * 3600), n / (base * 60) % 60, n / base % 60, n % base)
}

/// Put a line of words on the picture. `pos` is the place of the text's anchor in percent, `align` 0 left, 1 middle, 2 right.
fn put_text(img: &mut Img, ctx: &EffectCtx, text: &str, size_pct: f32, colour: [f32; 3], pos: (f32, f32), align: i32, opacity: f32, backing: f32) {
    let Some(font) = ctx.font else { return };
    if text.is_empty() {
        return;
    }
    let (w, h) = (img.w as f32, img.h as f32);
    let px = (size_pct / 100.0 * h).max(6.0);
    let bmp = font.draw(text, px, [b(colour[0]), b(colour[1]), b(colour[2])]);
    let (bw, bh) = (bmp.w as f32, bmp.h as f32);
    let x0 = pos.0 / 100.0 * w - bw * (align as f32 * 0.5);
    let y0 = pos.1 / 100.0 * h - bh / 2.0;
    let pad = px * 0.15;
    for yy in -(pad as i32)..(bh + pad) as i32 {
        for xx in -(pad as i32)..(bw + pad) as i32 {
            let (ix, iy) = (x0 as i32 + xx, y0 as i32 + yy);
            if ix < 0 || iy < 0 || ix >= img.w as i32 || iy >= img.h as i32 {
                continue;
            }
            let i = (iy as usize * img.w + ix as usize) * 4;
            if backing > 0.0 {
                over(&mut img.px[i..i + 4], [0.0, 0.0, 0.0], backing);
            }
            if xx >= 0 && yy >= 0 && (xx as f32) < bw && (yy as f32) < bh {
                let g = &bmp.pixels[(yy as usize * bmp.w as usize + xx as usize) * 4..];
                over(&mut img.px[i..i + 4], [f(g[0]), f(g[1]), f(g[2])], f(g[3]) * opacity);
            }
        }
    }
}

fn text_effect(kind: &str, img: &mut Img, p: P, ctx: &EffectCtx) {
    let pos = (p("position_x") as f32, p("position_y") as f32);
    let (size, op) = (p("size") as f32, p("opacity") as f32 / 100.0);
    let colour = if kind == "plain_text" || kind == "metadata_burn_in" { rgb(p, "color") } else { [1.0, 1.0, 1.0] };
    let align = p("alignment").round() as i32;
    let text = match kind {
        "timecode" => timecode(ctx.source_secs, ctx.fps),
        "clip_name" => ctx.clip_name.to_string(),
        "plain_text" => ctx.text.to_string(),
        _ => {
            let body = match p("source").round() as i32 {
                1 => ctx.clip_name.to_string(),
                2 => ctx.file_name.to_string(),
                3 => match p("time_format").round() as i32 { 1 => format!("{:.2} s", ctx.timeline_secs), 2 => frames_of(ctx.timeline_secs, ctx.fps).to_string(), _ => timecode(ctx.timeline_secs, ctx.fps) },
                4 => frames_of(ctx.clip_secs, ctx.fps).to_string(),
                _ => match p("time_format").round() as i32 { 1 => format!("{:.2} s", ctx.source_secs), 2 => frames_of(ctx.source_secs, ctx.fps).to_string(), _ => timecode(ctx.source_secs, ctx.fps) },
            };
            format!("{}{}", ctx.text, body)
        }
    };
    let backing = if kind == "plain_text" { p("bg_opacity") as f32 / 100.0 } else { 0.35 * op };
    put_text(img, ctx, &text, size, colour, pos, align, op, backing);
}

// ---- wipes that reveal the picture ------------------------------------------------------------------

fn block_dissolve(img: &mut Img, p: P) {
    let (bw, bh) = (px_len(img, p("block_w")).max(2.0), px_len(img, p("block_h")).max(2.0));
    let done = p("completion") as f32 / 100.0;
    let soft = (p("soft") as f32 / 100.0).clamp(0.0, 1.0) * 0.3 + 0.0001;
    let wd = img.w;
    for (i, q) in img.px.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % wd) as f32, (i / wd) as f32);
        let r = hash((x / bw) as u32, (y / bh) as u32, 77) * (1.0 - soft);
        // A block goes when the dissolve has got past its number.
        let gone = smooth(r, r + soft, done * (1.0 + soft));
        q[3] = b(f(q[3]) * (1.0 - gone));
    }
}

fn linear_wipe(img: &mut Img, p: P) {
    let (w, h) = (img.w as f32, img.h as f32);
    let a = (p("angle") as f32).to_radians();
    let (dx, dy) = (a.sin(), -a.cos());
    let reach = (w * dx.abs() + h * dy.abs()).max(1.0);
    let feather = (p("feather") as f32 / 100.0).clamp(0.0, 1.0);
    let done = p("completion") as f32 / 100.0;
    let edge = -0.5 + done * (1.0 + feather) ;
    let wd = img.w;
    for (i, q) in img.px.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % wd) as f32 + 0.5 - w / 2.0, (i / wd) as f32 + 0.5 - h / 2.0);
        let t = (x * dx + y * dy) / reach;
        // t runs from -0.5 on the side the wipe starts to 0.5 on the far side.
        let gone = 1.0 - smooth(edge - feather, edge, t);
        q[3] = b(f(q[3]) * (1.0 - gone));
    }
}

fn gradient_wipe(img: &mut Img, p: P) {
    let (w, h) = (img.w, img.h);
    let soft = (p("softness") as f32 / 100.0).clamp(0.0, 1.0) * 0.5 + 0.001;
    let done = p("completion") as f32 / 100.0;
    let invert = p("invert") > 0.5;
    let source = p("source").round() as i32;
    let own: Vec<f32> = img.px.chunks_exact(4).map(|q| luma(f(q[0]), f(q[1]), f(q[2]))).collect();
    for (i, q) in img.px.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
        let mut g = match source { 1 => x, 2 => ((x - 0.5).powi(2) + (y - 0.5).powi(2)).sqrt() * 1.414, _ => own[i] };
        if invert {
            g = 1.0 - g;
        }
        // Darker parts go first.
        let gone = smooth(g - soft, g, done * (1.0 + soft));
        q[3] = b(f(q[3]) * (1.0 - gone));
    }
}

// ---- 360-degree pictures --------------------------------------------------------------------------

/// The pictures a frame holds: one for flat 360 pictures, two for the layouts with a left and right eye.
fn eyes(layout: i32, w: usize, h: usize) -> Vec<(usize, usize, usize, usize)> {
    match layout {
        1 => vec![(0, 0, w, h / 2), (0, h / 2, w, h - h / 2)],
        2 => vec![(0, 0, w / 2, h), (w / 2, 0, w - w / 2, h)],
        _ => vec![(0, 0, w, h)],
    }
}

fn each_eye(img: &mut Img, layout: i32, mut work: impl FnMut(&mut Img)) {
    let (w, h) = (img.w, img.h);
    for (x0, y0, ew, eh) in eyes(layout, w, h) {
        let mut copy = vec![0u8; ew * eh * 4];
        for y in 0..eh {
            let a = ((y0 + y) * w + x0) * 4;
            copy[y * ew * 4..(y + 1) * ew * 4].copy_from_slice(&img.px[a..a + ew * 4]);
        }
        work(&mut Img { w: ew, h: eh, px: &mut copy });
        for y in 0..eh {
            let a = ((y0 + y) * w + x0) * 4;
            img.px[a..a + ew * 4].copy_from_slice(&copy[y * ew * 4..(y + 1) * ew * 4]);
        }
    }
}

type V3 = [f32; 3];

pub(crate) fn dir_of(x: f32, y: f32, w: f32, h: f32) -> V3 {
    let (lon, lat) = ((x / w - 0.5) * 2.0 * PI, (0.5 - y / h) * PI);
    [lat.cos() * lon.sin(), lat.sin(), lat.cos() * lon.cos()]
}

pub(crate) fn pixel_of(d: V3, w: f32, h: f32) -> (f32, f32) {
    let lon = d[0].atan2(d[2]);
    let lat = d[1].clamp(-1.0, 1.0).asin();
    ((lon / (2.0 * PI) + 0.5) * w, (0.5 - lat / PI) * h)
}

/// Turn a direction: about the up line (pan), then the side-to-side line (tilt), then the line it points along (roll), in degrees.
pub(crate) fn turn(d: V3, pan: f32, tilt: f32, roll: f32) -> V3 {
    let (sp, cp) = pan.to_radians().sin_cos();
    let (st, ct) = tilt.to_radians().sin_cos();
    let (sr, cr) = roll.to_radians().sin_cos();
    let a = [d[0] * cp + d[2] * sp, d[1], -d[0] * sp + d[2] * cp];
    let b2 = [a[0], a[1] * ct - a[2] * st, a[1] * st + a[2] * ct];
    [b2[0] * cr - b2[1] * sr, b2[0] * sr + b2[1] * cr, b2[2]]
}

fn sample_wrap(src: &[u8], w: usize, h: usize, x: f32, y: f32) -> [f32; 4] {
    let x = (x - 0.5).rem_euclid(w as f32);
    let y = (y - 0.5).clamp(0.0, h as f32 - 1.001);
    // Wrap across the left and right edge by reading from a doubled strip.
    let (x0, y0) = (x.floor() as usize % w, y.floor() as usize);
    let (x1, y1) = ((x0 + 1) % w, (y0 + 1).min(h - 1));
    let (tx, ty) = (x - x.floor(), y - y.floor());
    let at = |xx: usize, yy: usize, c: usize| src[(yy * w + xx) * 4 + c] as f32 / 255.0;
    let mut o = [0.0; 4];
    for c in 0..4 {
        o[c] = (at(x0, y0, c) * (1.0 - tx) + at(x1, y0, c) * tx) * (1.0 - ty) + (at(x0, y1, c) * (1.0 - tx) + at(x1, y1, c) * tx) * ty;
    }
    o
}

fn resample(img: &mut Img, map: impl Fn(f32, f32) -> Option<(f32, f32)>) {
    let (w, h) = (img.w, img.h);
    let src = img.px.clone();
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            match map(x as f32 + 0.5, y as f32 + 0.5) {
                Some((sx, sy)) => {
                    let o = sample_wrap(&src, w, h, sx, sy);
                    for c in 0..4 {
                        img.px[i + c] = b(o[c]);
                    }
                }
                None => img.px[i..i + 4].copy_from_slice(&[0, 0, 0, 0]),
            }
        }
    }
}

fn vr_rotate(img: &mut Img, p: P) {
    let (pan, tilt, roll) = (p("pan") as f32, p("tilt") as f32, p("roll") as f32);
    let (w, h) = (img.w as f32, img.h as f32);
    resample(img, |x, y| Some(pixel_of(turn(dir_of(x, y, w, h), pan, tilt, roll), w, h)));
}

fn vr_plane(img: &mut Img, p: P) {
    let (w, h) = (img.w as f32, img.h as f32);
    let (pan, tilt, roll) = (p("pan") as f32, p("tilt") as f32, p("roll") as f32);
    let half = (PI / 4.0 * (p("scale") as f32 / 100.0).max(0.05)).tan();
    let feather = (p("feather") as f32 / 100.0).clamp(0.0, 1.0) * 0.2;
    let src = img.px.clone();
    let (iw, ih) = (img.w, img.h);
    for y in 0..img.h {
        for x in 0..img.w {
            let d = turn(dir_of(x as f32 + 0.5, y as f32 + 0.5, w, h), -pan, -tilt, -roll);
            let i = (y * iw + x) * 4;
            if d[2] <= 0.0 {
                img.px[i..i + 4].copy_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let (u, v) = (d[0] / d[2] / half, d[1] / d[2] / (half * h / w));
            if u.abs() > 1.0 || v.abs() > 1.0 {
                img.px[i..i + 4].copy_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let o = sample(&src, iw, ih, (u * 0.5 + 0.5) * w, (0.5 - v * 0.5) * h);
            let edge = (1.0 - u.abs()).min(1.0 - v.abs());
            let k = if feather > 0.0 { smooth(0.0, feather, edge) } else { 1.0 };
            for c in 0..3 {
                img.px[i + c] = b(o[c]);
            }
            img.px[i + 3] = b(o[3] * k);
        }
    }
}

fn sphere_to_flat(img: &mut Img, p: P) {
    let (w, h) = (img.w as f32, img.h as f32);
    let (pan, tilt, roll) = (p("pan") as f32, p("tilt") as f32, p("roll") as f32);
    let half = (p("fov") as f32 / 2.0).to_radians().tan().max(0.01);
    let stretch = (p("stretch") as f32 / 100.0).max(0.1);
    resample(img, |x, y| {
        let (nx, ny) = ((x / w - 0.5) * 2.0, (0.5 - y / h) * 2.0);
        let ray = [nx * half / stretch, ny * half * h / w, 1.0];
        let n = (ray[0] * ray[0] + ray[1] * ray[1] + ray[2] * ray[2]).sqrt();
        Some(pixel_of(turn([ray[0] / n, ray[1] / n, ray[2] / n], pan, tilt, roll), w, h))
    });
}

/// Blur that is wider along rows near the poles, where a 360 picture is stretched.
pub(crate) fn sphere_blur(img: &mut Img, radius: f32) {
    let (w, h) = (img.w, img.h);
    if radius < 0.5 {
        return;
    }
    for _ in 0..2 {
        for y in 0..h {
            let lat = (0.5 - (y as f32 + 0.5) / h as f32) * PI;
            let r = ((radius / lat.cos().max(0.12)).round() as usize).min(w / 2);
            for c in 0..3 {
                let row: Vec<u8> = (0..w).map(|x| img.px[(y * w + x) * 4 + c]).collect();
                let win = (2 * r + 1) as u32;
                let mut sum: u32 = (0..=2 * r).map(|k| row[(k + w - r) % w] as u32).sum();
                for x in 0..w {
                    img.px[(y * w + x) * 4 + c] = ((sum + win / 2) / win) as u8;
                    sum = sum + row[(x + r + 1) % w] as u32 - row[(x + w - r) % w] as u32;
                }
            }
        }
        let r = (radius / 1.7).round().max(1.0) as usize;
        box_pass(img.px, w, h, r, false, [true, true, true, false]);
    }
}

fn sphere_blur_fx(img: &mut Img, p: P) {
    let layout = p("frame_layout").round() as i32;
    let r = px_len(img, p("blurriness"));
    each_eye(img, layout, |e| sphere_blur(e, r * 0.5));
}

fn sphere_sharpen(img: &mut Img, p: P) {
    let layout = p("frame_layout").round() as i32;
    let amount = p("amount") as f32 / 100.0;
    each_eye(img, layout, |e| {
        let mut copy = e.px.clone();
        let mut tmp = Img { w: e.w, h: e.h, px: &mut copy };
        sphere_blur(&mut tmp, 1.5);
        for (q, s) in e.px.chunks_exact_mut(4).zip(copy.chunks_exact(4)) {
            for c in 0..3 {
                q[c] = b(f(q[c]) + (f(q[c]) - f(s[c])) * amount * 2.0);
            }
        }
    });
}

fn sphere_glow(img: &mut Img, p: P) {
    let layout = p("frame_layout").round() as i32;
    let thr = p("threshold") as f32 / 255.0;
    let r = px_len(img, p("radius")) * 0.3;
    let (k, sat) = (p("brightness") as f32 / 100.0, p("saturation") as f32 / 100.0);
    let tint = if p("use_tint") > 0.5 { Some(rgb(p, "tint")) } else { None };
    each_eye(img, layout, |e| {
        let mut light = e.px.to_vec();
        for q in light.chunks_exact_mut(4) {
            let l = luma(f(q[0]), f(q[1]), f(q[2]));
            let m = smooth(thr, (thr + 0.15).min(1.0), l);
            for c in 0..3 {
                q[c] = b(f(q[c]) * m);
            }
        }
        let mut tmp = Img { w: e.w, h: e.h, px: &mut light };
        sphere_blur(&mut tmp, r);
        let light = tmp.px.clone();
        for (q, g) in e.px.chunks_exact_mut(4).zip(light.chunks_exact(4)) {
            let l = luma(f(g[0]), f(g[1]), f(g[2]));
            for c in 0..3 {
                let v = match tint { Some(t) => l * t[c], None => l + (f(g[c]) - l) * sat };
                q[c] = b(f(q[c]) + v * k);
            }
        }
    });
}

fn vr_chromatic(img: &mut Img, p: P) {
    let layout = p("frame_layout").round() as i32;
    let amounts = [p("red") as f32 / 100.0, p("green") as f32 / 100.0, p("blue") as f32 / 100.0];
    let (lon, lat) = ((p("center_x") as f32 - 50.0) * 3.6, (50.0 - p("center_y") as f32) * 1.8);
    let falloff = (p("falloff") as f32 / 100.0).clamp(0.0, 1.0);
    let inverse = p("inverse") > 0.5;
    let centre = dir_of((lon / 360.0 + 0.5) * 1000.0, (0.5 - lat / 180.0) * 1000.0, 1000.0, 1000.0);
    each_eye(img, layout, |e| {
        let (w, h) = (e.w as f32, e.h as f32);
        let src = e.px.to_vec();
        let (iw, ih) = (e.w, e.h);
        for y in 0..ih {
            for x in 0..iw {
                let d = dir_of(x as f32 + 0.5, y as f32 + 0.5, w, h);
                // Distance from the centre of the effect, as an angle.
                let cosang = (d[0] * centre[0] + d[1] * centre[1] + d[2] * centre[2]).clamp(-1.0, 1.0);
                let ang = cosang.acos();
                let weight = if inverse { 1.0 - ang / PI } else { (1.0 - falloff) + falloff * ang / PI };
                // An axis to turn about, to move the direction towards or away from the centre.
                let axis = [d[1] * centre[2] - d[2] * centre[1], d[2] * centre[0] - d[0] * centre[2], d[0] * centre[1] - d[1] * centre[0]];
                let an = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt().max(1e-6);
                let ax = [axis[0] / an, axis[1] / an, axis[2] / an];
                let i = (y * iw + x) * 4;
                for c in 0..3 {
                    let delta = amounts[c] * weight * 0.2 * ang;
                    // Rodrigues' turn of d about ax by -delta.
                    let (s, co) = (-delta).sin_cos();
                    let dot = ax[0] * d[0] + ax[1] * d[1] + ax[2] * d[2];
                    let cr = [ax[1] * d[2] - ax[2] * d[1], ax[2] * d[0] - ax[0] * d[2], ax[0] * d[1] - ax[1] * d[0]];
                    let nd = [d[0] * co + cr[0] * s + ax[0] * dot * (1.0 - co), d[1] * co + cr[1] * s + ax[1] * dot * (1.0 - co), d[2] * co + cr[2] * s + ax[2] * dot * (1.0 - co)];
                    let (sx, sy) = pixel_of(nd, w, h);
                    e.px[i + c] = b(sample_wrap(&src, iw, ih, sx, sy)[c]);
                }
            }
        }
    });
}

fn sphere_colour_wash(img: &mut Img, p: P) {
    let layout = p("frame_layout").round() as i32;
    let points: Vec<(V3, [f32; 3])> = (1..=3).map(|i| {
        let (lon, lat) = (p(&format!("p{i}_lon")) as f32, p(&format!("p{i}_lat")) as f32);
        (dir_of((lon / 360.0 + 0.5) * 1000.0, (0.5 - lat / 180.0) * 1000.0, 1000.0, 1000.0), rgb(p, &format!("c{i}")))
    }).collect();
    let (sharp, op, mode) = (1.0 + (100.0 - p("blend") as f32).max(0.0) / 25.0, p("opacity") as f32 / 100.0, p("mode").round() as i32);
    each_eye(img, layout, |e| {
        let (w, h) = (e.w as f32, e.h as f32);
        let wd = e.w;
        for (i, q) in e.px.chunks_exact_mut(4).enumerate() {
            let d = dir_of((i % wd) as f32 + 0.5, (i / wd) as f32 + 0.5, w, h);
            let (mut sum, mut col) = (0.0f32, [0.0f32; 3]);
            for (pd, c) in &points {
                let ang = (d[0] * pd[0] + d[1] * pd[1] + d[2] * pd[2]).clamp(-1.0, 1.0).acos().max(0.02);
                let k = 1.0 / ang.powf(sharp);
                sum += k;
                for ch in 0..3 {
                    col[ch] += c[ch] * k;
                }
            }
            for ch in 0..3 {
                col[ch] /= sum;
            }
            paint(q, col, op, mode);
        }
    });
}

fn vr_denoise(img: &mut Img, p: P) {
    let layout = p("frame_layout").round() as i32;
    let amount = p("amount") as f32 / 100.0;
    let show = p("show_noise") > 0.5;
    if amount <= 0.0 {
        return;
    }
    each_eye(img, layout, |e| {
        let (w, h) = (e.w, e.h);
        let src = e.px.to_vec();
        let sigma = 0.04 + amount * 0.18;
        let reach = 1 + (amount * 2.0) as i32;
        for y in 0..h {
            // Rows near the poles are stretched sideways, so look further along them there.
            let lat = (0.5 - (y as f32 + 0.5) / h as f32) * PI;
            let hx = (reach as f32 / lat.cos().max(0.3)).round() as i32;
            for x in 0..w {
                let i = (y * w + x) * 4;
                let mut sum = [0.0f32; 3];
                let mut wsum = 0.0f32;
                for dy in -reach..=reach {
                    for dx in -hx..=hx {
                        let (xx, yy) = (((x as i32 + dx).rem_euclid(w as i32)) as usize, (y as i32 + dy).clamp(0, h as i32 - 1) as usize);
                        let j = (yy * w + xx) * 4;
                        let dc = (0..3).map(|c| (f(src[j + c]) - f(src[i + c])).powi(2)).sum::<f32>();
                        let k = (-dc / (2.0 * sigma * sigma)).exp();
                        for c in 0..3 {
                            sum[c] += f(src[j + c]) * k;
                        }
                        wsum += k;
                    }
                }
                for c in 0..3 {
                    let clean = sum[c] / wsum.max(1e-6);
                    e.px[i + c] = b(if show { (f(src[i + c]) - clean).abs() * 6.0 } else { clean });
                }
            }
        }
    });
}

fn vr_glitch(img: &mut Img, p: P, secs: f64) {
    let layout = p("frame_layout").round() as i32;
    let (amp, dist) = (p("amplitude") as f32 / 100.0, p("distortion") as f32 / 100.0);
    let frame = (secs * p("rate").max(0.1)).floor() as u32;
    let seed = (p("seed") as u32).wrapping_add(frame.wrapping_mul(2654435761));
    let split = p("color") as f32 / 100.0;
    let scan = p("scanlines") as f32 / 100.0;
    each_eye(img, layout, |e| {
        let (w, h) = (e.w, e.h);
        let src = e.px.to_vec();
        // Bands of rows that slide sideways, and a little wobble everywhere.
        let bands: Vec<(usize, usize, f32)> = (0..6).map(|k| {
            let y0 = (hash(k, 1, seed) * h as f32) as usize;
            let len = (hash(k, 2, seed) * h as f32 * 0.12 * amp.max(0.05)) as usize + 1;
            (y0, len, (hash(k, 3, seed) - 0.5) * 2.0 * amp * w as f32 * 0.25)
        }).collect();
        for y in 0..h {
            let mut shift = (y as f32 * 0.07 + frame as f32).sin() * dist * w as f32 * 0.01;
            for (y0, len, s) in &bands {
                if y >= *y0 && y < y0 + len {
                    shift += s;
                }
            }
            for x in 0..w {
                let i = (y * w + x) * 4;
                for c in 0..3 {
                    let off = shift + (c as f32 - 1.0) * split * w as f32 * 0.01 * if shift.abs() > 0.5 { 2.0 } else { 0.5 };
                    let sx = ((x as f32 - off).rem_euclid(w as f32)) as usize % w;
                    e.px[i + c] = src[(y * w + sx) * 4 + c];
                }
                if scan > 0.0 && y % 2 == 0 {
                    for c in 0..3 {
                        e.px[i + c] = b(f(e.px[i + c]) * (1.0 - scan * 0.5));
                    }
                }
            }
        }
    });
}

pub(crate) fn vnoise3(x: f32, y: f32, z: f32, seed: u32) -> f32 {
    // Two layers of flat noise, joined along the third direction: smooth enough in all three.
    let a = vnoise(x + z * 0.37, y - z * 0.61, seed);
    let c = vnoise(y + z * 1.13 + 17.0, x * 0.91 - z * 0.29, seed.wrapping_add(31));
    let t = (z * 0.5).sin() * 0.5 + 0.5;
    a * (1.0 - t) + c * t
}

fn vr_fractal(img: &mut Img, p: P, secs: f64) {
    let layout = p("frame_layout").round() as i32;
    let scale = (p("scale") as f32 / 100.0).max(0.05) * 3.0;
    let octaves = p("complexity").round().clamp(1.0, 6.0) as u32;
    let evolve = p("evolution") as f32 * secs as f32 * 0.2;
    let (kind, invert) = (p("fractal_type").round() as i32, p("invert") > 0.5);
    let (contrast, brightness) = (p("contrast") as f32 / 100.0, p("brightness") as f32 / 100.0);
    let (op, mode) = (p("opacity") as f32 / 100.0, p("mode").round() as i32);
    each_eye(img, layout, |e| {
        let (w, h) = (e.w as f32, e.h as f32);
        let wd = e.w;
        for (i, q) in e.px.chunks_exact_mut(4).enumerate() {
            // The noise lives in space around the viewer, so the picture's left and right edges meet.
            let d = dir_of((i % wd) as f32 + 0.5, (i / wd) as f32 + 0.5, w, h);
            let mut sum = 0.0;
            let (mut amp, mut norm, mut fx) = (1.0f32, 0.0f32, scale);
            for o in 0..octaves {
                let n = vnoise3(d[0] * fx, d[1] * fx, d[2] * fx + evolve, 5 + o * 13);
                sum += match kind { 1 => n.abs() * 2.0 - 1.0, 2 => 1.0 - n.abs() * 2.0, _ => n } * amp;
                norm += amp;
                amp *= 0.5;
                fx *= 2.0;
            }
            let mut g = (sum / norm) * 0.5 + 0.5;
            g = ((g - 0.5) * (1.0 + contrast * 2.0) + 0.5 + brightness * 0.5).clamp(0.0, 1.0);
            if invert {
                g = 1.0 - g;
            }
            let col = [g, g, g];
            match mode {
                1 => paint(q, col, op, 1),
                2 => paint(q, col, op, 2),
                3 => { for c in 0..3 { let base = f(q[c]); let o2 = if base < 0.5 { 2.0 * base * g } else { 1.0 - 2.0 * (1.0 - base) * (1.0 - g) }; q[c] = b(base + (o2 - base) * op); } }
                _ => over(q, col, op),
            }
        }
    });
}


// ---- steadying and following -----------------------------------------------------------------------

fn track_at(vals: &[f32], start: f64, rate: f64, t: f64) -> (f32, f32) {
    let n = vals.len() / 2;
    if n == 0 {
        return (0.0, 0.0);
    }
    let pos = ((t - start) * rate).clamp(0.0, (n - 1) as f64);
    let (i, f) = (pos.floor() as usize, (pos - pos.floor()) as f32);
    let j = (i + 1).min(n - 1);
    (vals[i * 2] * (1.0 - f) + vals[j * 2] * f, vals[i * 2 + 1] * (1.0 - f) + vals[j * 2 + 1] * f)
}

/// The track smoothed over a bell-shaped window `sigma` seconds wide, at file time `t`.
fn track_smooth(vals: &[f32], start: f64, rate: f64, t: f64, sigma: f64) -> (f32, f32) {
    let n = vals.len() / 2;
    let centre = (t - start) * rate;
    let sg = (sigma * rate).max(0.4);
    let (lo, hi) = (((centre - 3.0 * sg).floor().max(0.0)) as usize, ((centre + 3.0 * sg).ceil().min(n as f64 - 1.0)).max(0.0) as usize);
    let (mut sx, mut sy, mut sw) = (0.0f64, 0.0f64, 0.0f64);
    for i in lo..=hi.min(n.saturating_sub(1)) {
        let d = (i as f64 - centre) / sg;
        let k = (-0.5 * d * d).exp();
        sx += vals[i * 2] as f64 * k;
        sy += vals[i * 2 + 1] as f64 * k;
        sw += k;
    }
    if sw <= 0.0 {
        return track_at(vals, start, rate, t);
    }
    ((sx / sw) as f32, (sy / sw) as f32)
}

fn steady_shot(img: &mut Img, p: P, ctx: &EffectCtx) {
    let Some((vals, start, rate)) = ctx.track else { return };
    let sigma = 0.05 + p("smoothness") / 100.0 * 1.5;
    let (cx, cy) = track_at(vals, start, rate, ctx.file_secs);
    let (sx, sy) = track_smooth(vals, start, rate, ctx.file_secs, sigma);
    let k = (p("strength") / 100.0).clamp(0.0, 1.0) as f32;
    let (cw, ch) = (img.w as f32, img.h as f32);
    // The content has moved by (cx, cy) widths; it should be where the smooth path says: move the picture by the difference.
    let (mx, my) = ((sx - cx) * cw * k, (sy - cy) * cw * k);
    let zoom = 1.0 + p("crop") as f32 / 100.0;
    remap(img, |x, y| ((cw / 2.0) + (x - cw / 2.0) / zoom - mx, (ch / 2.0) + (y - ch / 2.0) / zoom - my));
}

fn follow_action(img: &mut Img, p: P, ctx: &EffectCtx) {
    let Some((vals, start, rate)) = ctx.track else { return };
    let (w, h) = (img.w as f32, img.h as f32);
    let sigma = 0.1 + p("tracking") / 100.0 * 2.5;
    let (fx, fy) = track_smooth(vals, start, rate, ctx.file_secs, sigma);
    let ta = (p("aspect_w") / p("aspect_h").max(0.01)) as f32;
    let ba = w / h;
    let (mut cw, mut ch) = if ta < ba { (h * ta, h) } else { (w, w / ta) };
    let zoom = (p("zoom") as f32 / 100.0).max(1.0);
    cw /= zoom;
    ch /= zoom;
    let (mx, my) = ((fx * w).clamp(cw / 2.0, w - cw / 2.0), (fy * h).clamp(ch / 2.0, h - ch / 2.0));
    let src = img.px.clone();
    // Fit the crop in the frame; what is left over is filled by a dim, blurred, enlarged copy.
    let s = (w / cw).min(h / ch);
    let (ow, oh) = (cw * s, ch * s);
    let (ox, oy) = ((w - ow) / 2.0, (h - oh) / 2.0);
    let mut back = src.clone();
    {
        let mut tmp = Img { w: img.w, h: img.h, px: &mut back };
        let k = (w / cw).max(h / ch);
        remap(&mut tmp, |x, y| (mx + (x - w / 2.0) / k, my + (y - h / 2.0) / k));
        blur(tmp.px, img.w, img.h, h / 28.0, [true, true, true, false]);
        for q in tmp.px.chunks_exact_mut(4) {
            for c in 0..3 {
                q[c] = (q[c] as f32 * 0.5) as u8;
            }
        }
    }
    for y in 0..img.h {
        for x in 0..img.w {
            let i = (y * img.w + x) * 4;
            let (fx_, fy_) = (x as f32 + 0.5 - ox, y as f32 + 0.5 - oy);
            if fx_ >= 0.0 && fy_ >= 0.0 && fx_ < ow && fy_ < oh {
                let o = sample(&src, img.w, img.h, mx - cw / 2.0 + fx_ / s, my - ch / 2.0 + fy_ / s);
                for c in 0..4 {
                    img.px[i + c] = b(o[c]);
                }
            } else {
                img.px[i..i + 4].copy_from_slice(&back[i..i + 4]);
            }
        }
    }
}

// ---- the way in ----------------------------------------------------------------------------------

pub(crate) fn apply(kind: &str, p: P, img: &mut Img, secs: f64, ctx: &EffectCtx) -> Option<Outcome> {
    let mut out = Outcome::default();
    match kind {
        "circle" => circle(img, p),
        "grid" => grid(img, p),
        "checkerboard" => checkerboard(img, p),
        "ellipse" => { ellipse(img, p); out.alpha = p("composite") > 0.5 }
        "cell_pattern" => cell_pattern(img, p, secs),
        "lightning" => lightning(img, p, secs),
        "shape" => { shape(img, p); out.alpha = true }
        "paint_bucket" => paint_bucket(img, p),
        "write_on" => { write_on(img, p); out.alpha = true }
        "timecode" | "clip_name" | "plain_text" | "metadata_burn_in" => text_effect(kind, img, p, ctx),
        "block_dissolve" => { block_dissolve(img, p); out.alpha = true }
        "linear_wipe_effect" => { linear_wipe(img, p); out.alpha = true }
        "gradient_wipe_effect" => { gradient_wipe(img, p); out.alpha = true }
        "sphere_turn" => vr_rotate(img, p),
        "flat_to_sphere" => { vr_plane(img, p); out.alpha = true }
        "sphere_to_flat" => sphere_to_flat(img, p),
        "sphere_blur" => sphere_blur_fx(img, p),
        "sphere_sharpen" => sphere_sharpen(img, p),
        "sphere_glow" => sphere_glow(img, p),
        "sphere_fringes" => vr_chromatic(img, p),
        "sphere_colour_wash" => sphere_colour_wash(img, p),
        "vr_denoise" => vr_denoise(img, p),
        "sphere_glitch" => vr_glitch(img, p, secs),
        "sphere_fractal_noise" => vr_fractal(img, p, secs),
        "steady_shot" => steady_shot(img, p, ctx),
        "follow_action" => follow_action(img, p, ctx),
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

    fn run_ctx(kind: &str, params: &[(&str, f64)], px: &mut Vec<u8>, secs: f64, ctx: &EffectCtx) -> Outcome {
        let p = |n: &str| params.iter().rev().find(|(k, _)| *k == n).map_or(0.0, |(_, v)| *v);
        apply(kind, &p, &mut Img { w: W, h: H, px }, secs, ctx).unwrap_or_else(|| panic!("{kind} is known"))
    }

    fn run_at(kind: &str, params: &[(&str, f64)], px: &mut Vec<u8>, secs: f64) -> Outcome {
        run_ctx(kind, params, px, secs, &EffectCtx::default())
    }

    fn run(kind: &str, params: &[(&str, f64)], px: &mut Vec<u8>) -> Outcome {
        run_at(kind, params, px, 0.0)
    }

    fn at(px: &[u8], x: usize, y: usize) -> [u8; 4] {
        let i = (y * W + x) * 4;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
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

    /// Smooth hand-made picture with colour, so changes show.
    fn scene() -> Vec<u8> {
        let mut px = vec![0u8; W * H * 4];
        for y in 0..H {
            for x in 0..W {
                let i = (y * W + x) * 4;
                px[i] = (x * 255 / W) as u8;
                px[i + 1] = (y * 255 / H) as u8;
                px[i + 2] = ((x + y) * 255 / (W + H)) as u8;
                px[i + 3] = 255;
            }
        }
        px
    }

    fn diff(a: &[u8], b: &[u8]) -> u64 {
        a.iter().zip(b).map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as u64).sum()
    }

    const RED: [(&str, f64); 3] = [("color_r", 255.0), ("color_g", 0.0), ("color_b", 0.0)];

    fn with<'a>(base: &[(&'a str, f64)], more: &[(&'a str, f64)]) -> Vec<(&'a str, f64)> {
        base.iter().chain(more).copied().collect()
    }

    #[test]
    fn a_circle_paints_inside_and_leaves_the_corners() {
        let mut px = solid([0, 0, 0, 255]);
        run("circle", &with(&RED, &[("center_x", 50.0), ("center_y", 50.0), ("radius", 600.0), ("opacity", 100.0)]), &mut px);
        assert_eq!(at(&px, 32, 24)[..3], [255, 0, 0]);
        assert_eq!(at(&px, 1, 1)[..3], [0, 0, 0]);
        let mut inv = solid([0, 0, 0, 255]);
        run("circle", &with(&RED, &[("center_x", 50.0), ("center_y", 50.0), ("radius", 600.0), ("opacity", 100.0), ("invert", 1.0)]), &mut inv);
        assert_eq!(at(&inv, 32, 24)[..3], [0, 0, 0]);
        assert_eq!(at(&inv, 1, 1)[..3], [255, 0, 0]);
    }

    #[test]
    fn a_grid_draws_lines_at_the_chosen_spacing() {
        let mut px = solid([0, 0, 0, 255]);
        run("grid", &with(&RED, &[("size", 600.0), ("border", 90.0), ("opacity", 100.0)]), &mut px);
        assert_eq!(at(&px, 0, 10)[..3], [255, 0, 0]);
        assert_eq!(at(&px, 10, 10)[..3], [0, 0, 0]);
        assert_eq!(at(&px, 20, 10)[..3], [255, 0, 0]);
    }

    #[test]
    fn a_checkerboard_alternates_its_squares() {
        let mut px = solid([0, 0, 0, 255]);
        run("checkerboard", &with(&RED, &[("width", 600.0), ("height", 600.0), ("opacity", 100.0)]), &mut px);
        assert_eq!(at(&px, 10, 10)[..3], [0, 0, 0]);
        assert_eq!(at(&px, 30, 10)[..3], [255, 0, 0]);
        assert_eq!(at(&px, 30, 30)[..3], [0, 0, 0]);
    }

    #[test]
    fn an_ellipse_can_start_from_a_clear_picture() {
        let mut px = solid([9, 9, 9, 255]);
        let out = run("ellipse", &[("center_x", 50.0), ("center_y", 50.0), ("width", 900.0), ("height", 600.0), ("inside_r", 255.0), ("inside_g", 255.0), ("inside_b", 255.0), ("composite", 1.0)], &mut px);
        assert!(out.alpha);
        assert_eq!(at(&px, 32, 24), [255, 255, 255, 255]);
        assert_eq!(at(&px, 2, 2)[3], 0);
        let mut ring = solid([0, 0, 0, 255]);
        run("ellipse", &[("center_x", 50.0), ("center_y", 50.0), ("width", 900.0), ("height", 900.0), ("thickness", 150.0), ("softness", 30.0), ("inside_r", 255.0), ("inside_g", 255.0), ("inside_b", 255.0)], &mut ring);
        assert_eq!(at(&ring, 32, 24)[0], 0, "ring is hollow");
        assert!(at(&ring, 32 + 15, 24)[0] > 150 || at(&ring, 32, 24 - 15)[0] > 150, "ring has a wall");
    }

    #[test]
    fn a_cell_pattern_has_structure_and_keeps_still_for_the_same_time() {
        let base = [("size", 600.0), ("pattern", 1.0), ("seed", 3.0), ("disperse", 100.0), ("contrast", 50.0), ("opacity", 100.0)];
        let (mut a, mut b, mut c) = (solid([128, 128, 128, 255]), solid([128, 128, 128, 255]), solid([128, 128, 128, 255]));
        run_at("cell_pattern", &base, &mut a, 0.0);
        run_at("cell_pattern", &base, &mut b, 0.0);
        run_at("cell_pattern", &with(&base, &[("evolution", 4.0)]), &mut c, 1.3);
        assert_eq!(a, b);
        let mean = a.chunks_exact(4).map(|q| q[0] as f32).sum::<f32>() / (W * H) as f32;
        let var = a.chunks_exact(4).map(|q| (q[0] as f32 - mean).powi(2)).sum::<f32>() / (W * H) as f32;
        assert!(var > 100.0, "crystals vary: {var}");
        assert!(diff(&a, &c) > 0);
    }

    #[test]
    fn lightning_lights_up_a_path_and_jumps_over_time() {
        let base = [("start_x", 20.0), ("start_y", 5.0), ("end_x", 80.0), ("end_y", 95.0), ("segments", 16.0), ("amplitude", 50.0), ("width", 60.0), ("speed", 1.0), ("seed", 2.0), ("core_r", 255.0), ("core_g", 255.0), ("core_b", 255.0), ("inside_r", 160.0), ("inside_g", 200.0), ("inside_b", 255.0), ("outside_r", 60.0), ("outside_g", 90.0), ("outside_b", 255.0)];
        let mut a = solid([0, 0, 0, 255]);
        let mut b = solid([0, 0, 0, 255]);
        let mut c = solid([0, 0, 0, 255]);
        run_at("lightning", &base, &mut a, 0.2);
        run_at("lightning", &base, &mut b, 0.4);
        run_at("lightning", &base, &mut c, 1.5);
        assert_eq!(a, b, "same flicker step gives the same bolt");
        assert!(diff(&a, &c) > 1000, "a new step gives a new bolt");
        let lit = a.chunks_exact(4).filter(|q| q[0] > 200).count();
        assert!(lit > 20 && lit < W * H / 2, "{lit}");
        assert!(at(&a, 2, 2)[0] < 25, "far from the bolt stays dark");
    }

    #[test]
    fn shapes_fill_stroke_and_cast_a_shadow() {
        let fill = [("fill", 1.0), ("fill_color_r", 255.0), ("fill_color_g", 200.0), ("fill_color_b", 40.0), ("opacity", 100.0), ("size_x", 50.0), ("size_y", 50.0), ("position_x", 50.0), ("position_y", 50.0), ("stroke_width", 60.0)];
        let mut rect = solid([0, 0, 0, 255]);
        run("shape", &fill, &mut rect);
        assert_eq!(at(&rect, 32, 24)[..3], [255, 200, 40]);
        assert_eq!(at(&rect, 2, 2)[..3], [0, 0, 0]);
        let mut star = solid([0, 0, 0, 255]);
        run("shape", &with(&fill, &[("shape", 3.0), ("points", 5.0)]), &mut star);
        assert_eq!(at(&star, 32, 24)[..3], [255, 200, 40]);
        assert!(diff(&rect, &star) > 0, "a star is not a rectangle");
        let mut ring = solid([0, 0, 0, 255]);
        run("shape", &[("shape", 1.0), ("fill", 0.0), ("stroke", 1.0), ("stroke_color_r", 255.0), ("stroke_color_g", 255.0), ("stroke_color_b", 255.0), ("stroke_width", 90.0), ("size_x", 60.0), ("size_y", 60.0), ("position_x", 50.0), ("position_y", 50.0), ("opacity", 100.0)], &mut ring);
        assert_eq!(at(&ring, 32, 24)[0], 0, "stroke only leaves the middle");
        let mut shadow = solid([200, 200, 200, 255]);
        run("shape", &with(&fill, &[("shadow", 1.0), ("shadow_angle", 90.0), ("shadow_distance", 300.0), ("shadow_blur", 0.0), ("shadow_opacity", 100.0), ("size_x", 20.0), ("size_y", 20.0)]), &mut shadow);
        assert!(at(&shadow, 32 + 14, 24)[0] < 150, "shadow lands to the right");
    }

    #[test]
    fn the_paint_bucket_fills_only_the_matching_patch() {
        let mut px = halves();
        run("paint_bucket", &with(&RED, &[("point_x", 25.0), ("point_y", 50.0), ("tolerance", 10.0), ("opacity", 100.0)]), &mut px);
        assert_eq!(at(&px, 5, 5)[..3], [255, 0, 0]);
        assert_eq!(at(&px, 50, 5)[..3], [255, 255, 255]);
    }

    #[test]
    fn write_on_paints_more_as_the_stroke_grows() {
        let base = [("x1", 10.0), ("y1", 50.0), ("x2", 30.0), ("y2", 10.0), ("x3", 70.0), ("y3", 90.0), ("x4", 90.0), ("y4", 50.0), ("size", 90.0), ("hardness", 50.0), ("color_r", 255.0), ("color_g", 255.0), ("color_b", 255.0), ("opacity", 100.0)];
        let count = |len: f64| {
            let mut px = solid([0, 0, 0, 255]);
            run("write_on", &with(&base, &[("stroke_length", len)]), &mut px);
            px.chunks_exact(4).filter(|q| q[0] > 128).count()
        };
        let (none, half, full) = (count(0.0), count(50.0), count(100.0));
        assert!(none < half && half < full, "{none} {half} {full}");
        let mut only = solid([90, 90, 90, 255]);
        let out = run("write_on", &with(&base, &[("stroke_length", 100.0), ("style", 2.0)]), &mut only);
        assert!(out.alpha);
        assert_eq!(at(&only, 2, 2)[3], 0, "reveal style hides what the brush did not touch");
    }

    #[test]
    fn timecode_counts_hours_minutes_seconds_and_frames() {
        assert_eq!(timecode(0.0, 24.0), "00:00:00:00");
        assert_eq!(timecode(3.5, 24.0), "00:00:03:12");
        assert_eq!(timecode(3723.0 + 1.0 / 30.0, 30.0), "01:02:03:01");
    }

    #[test]
    fn words_appear_on_the_picture() {
        let Some(font) = Font::system() else { return };
        let ctx = EffectCtx { text: "HELLO", clip_name: "Beach", file_name: "beach.mp4", source_secs: 2.0, clip_secs: 2.0, timeline_secs: 12.0, fps: 24.0, font: Some(&font), ..Default::default() };
        let base = [("position_x", 50.0), ("position_y", 50.0), ("size", 25.0), ("opacity", 100.0), ("alignment", 1.0), ("color_r", 255.0), ("color_g", 255.0), ("color_b", 255.0)];
        let mut simple = solid([0, 0, 0, 255]);
        run_ctx("plain_text", &base, &mut simple, 0.0, &ctx);
        assert!(simple.chunks_exact(4).filter(|q| q[0] > 200).count() > 20, "text drew pixels");
        let mut empty = solid([0, 0, 0, 255]);
        run_ctx("plain_text", &base, &mut empty, 0.0, &EffectCtx { text: "", font: Some(&font), ..Default::default() });
        assert_eq!(empty, solid([0, 0, 0, 255]), "no words, no change");
        let (mut a, mut b) = (solid([0, 0, 0, 255]), solid([0, 0, 0, 255]));
        run_ctx("clip_name", &base, &mut a, 0.0, &ctx);
        run_ctx("metadata_burn_in", &with(&base, &[("source", 2.0)]), &mut b, 0.0, &ctx);
        assert!(diff(&a, &b) > 0, "clip name and file name read differently");
        let (mut c, mut d) = (solid([0, 0, 0, 255]), solid([0, 0, 0, 255]));
        run_ctx("timecode", &base, &mut c, 0.0, &ctx);
        run_ctx("timecode", &base, &mut d, 0.0, &EffectCtx { source_secs: 7.0, ..ctx_copy(&ctx, &font) });
        assert!(diff(&c, &d) > 0, "timecode follows the time");
    }

    fn ctx_copy<'a>(c: &EffectCtx<'a>, font: &'a Font) -> EffectCtx<'a> {
        EffectCtx { font: Some(font), ..*c }
    }

    #[test]
    fn block_dissolve_goes_from_whole_to_gone() {
        let alpha_sum = |done: f64| {
            let mut px = solid([100, 100, 100, 255]);
            let out = run("block_dissolve", &[("completion", done), ("block_w", 120.0), ("block_h", 120.0)], &mut px);
            assert!(out.alpha);
            px.chunks_exact(4).map(|q| q[3] as u32).sum::<u32>()
        };
        let (a, b, c) = (alpha_sum(0.0), alpha_sum(50.0), alpha_sum(100.0));
        assert_eq!(a, 255 * (W * H) as u32);
        assert_eq!(c, 0);
        assert!(b > 0 && b < a, "{b}");
    }

    #[test]
    fn a_linear_wipe_takes_one_side_first() {
        let mut px = solid([100, 100, 100, 255]);
        run("linear_wipe_effect", &[("completion", 50.0), ("angle", 90.0), ("feather", 0.0)], &mut px);
        let (l, r) = (at(&px, 5, 24)[3], at(&px, 58, 24)[3]);
        assert!(l != r, "one side is gone first: {l} {r}");
        let mut whole = solid([100, 100, 100, 255]);
        run("linear_wipe_effect", &[("completion", 0.0), ("angle", 90.0), ("feather", 0.0)], &mut whole);
        assert!(whole.chunks_exact(4).all(|q| q[3] == 255));
        let mut gone = solid([100, 100, 100, 255]);
        run("linear_wipe_effect", &[("completion", 100.0), ("angle", 90.0), ("feather", 0.0)], &mut gone);
        assert!(gone.chunks_exact(4).all(|q| q[3] == 0));
    }

    #[test]
    fn a_gradient_wipe_takes_the_dark_parts_first() {
        let mut px = halves();
        run("gradient_wipe_effect", &[("completion", 50.0), ("softness", 10.0), ("source", 0.0)], &mut px);
        assert_eq!(at(&px, 5, 5)[3], 0);
        assert_eq!(at(&px, 58, 5)[3], 255);
    }

    #[test]
    fn turning_a_360_picture_by_nothing_or_a_full_turn_changes_nothing_and_half_a_turn_swaps_the_halves() {
        let src = scene();
        let mut same = src.clone();
        run("sphere_turn", &[], &mut same);
        assert!(diff(&src, &same) < (W * H * 4) as u64 / 2, "{}", diff(&src, &same));
        let mut full = src.clone();
        run("sphere_turn", &[("pan", 360.0)], &mut full);
        assert!(diff(&src, &full) < (W * H * 4) as u64, "{}", diff(&src, &full));
        let mut half = src.clone();
        run("sphere_turn", &[("pan", 180.0)], &mut half);
        for (x, y) in [(10usize, 24usize), (40, 20)] {
            let want = at(&src, (x + W / 2) % W, y);
            let got = at(&half, x, y);
            for c in 0..3 {
                assert!((want[c] as i32 - got[c] as i32).abs() < 12, "{x},{y}: {want:?} {got:?}");
            }
        }
    }

    #[test]
    fn a_flat_view_of_a_360_picture_looks_at_the_middle() {
        let src = scene();
        let mut px = src.clone();
        run("sphere_to_flat", &[("fov", 40.0), ("stretch", 100.0)], &mut px);
        let (want, got) = (at(&src, 32, 24), at(&px, 32, 24));
        for c in 0..3 {
            assert!((want[c] as i32 - got[c] as i32).abs() < 12, "{want:?} {got:?}");
        }
        assert!(diff(&src, &px) > 1000, "zoomed in, so the rest differs");
    }

    #[test]
    fn a_flat_picture_placed_on_the_sphere_leaves_the_rest_clear() {
        let mut px = solid([200, 100, 50, 255]);
        let out = run("flat_to_sphere", &[("scale", 40.0), ("feather", 0.0)], &mut px);
        assert!(out.alpha);
        assert_eq!(at(&px, 32, 24)[3], 255);
        assert_eq!(at(&px, 2, 2)[3], 0);
        assert_eq!(at(&px, 62, 24)[3], 0);
    }

    fn stripes() -> Vec<u8> {
        let mut px = solid([0, 0, 0, 255]);
        for y in 0..H {
            for x in 0..W {
                if (x / 4) % 2 == 0 {
                    let i = (y * W + x) * 4;
                    px[i..i + 3].copy_from_slice(&[255, 255, 255]);
                }
            }
        }
        px
    }

    fn spread(px: &[u8]) -> u32 {
        let (mut lo, mut hi) = (255u8, 0u8);
        for q in px.chunks_exact(4) {
            lo = lo.min(q[0]);
            hi = hi.max(q[0]);
        }
        (hi - lo) as u32
    }

    #[test]
    fn a_360_blur_softens_and_a_360_sharpen_snaps() {
        let src = stripes();
        let mut soft = src.clone();
        run("sphere_blur", &[("blurriness", 150.0)], &mut soft);
        assert!(diff(&src, &soft) > 5000);
        let mut mid = scene();
        let before = mid.clone();
        run("sphere_sharpen", &[("amount", 100.0)], &mut mid);
        assert!(diff(&before, &mid) > 0);
        let mut edge = halves();
        run("sphere_sharpen", &[("amount", 100.0)], &mut edge);
        assert!(at(&edge, 33, 24)[0] >= 255 && at(&edge, 30, 24)[0] == 0, "overshoot is clipped to the ends");
    }

    #[test]
    fn eye_layouts_are_kept_apart() {
        // Top half white, bottom half black: with the layout "left eye over right", blurring must not mix them.
        let mut px = solid([0, 0, 0, 255]);
        for y in 0..H / 2 {
            for x in 0..W {
                let i = (y * W + x) * 4;
                px[i..i + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
        let mut stacked = px.clone();
        run("sphere_blur", &[("frame_layout", 1.0), ("blurriness", 100.0)], &mut stacked);
        assert_eq!(at(&stacked, 32, H / 2 - 1)[0], 255);
        assert_eq!(at(&stacked, 32, H / 2)[0], 0);
        let mut flat = px.clone();
        run("sphere_blur", &[("frame_layout", 0.0), ("blurriness", 100.0)], &mut flat);
        assert!(at(&flat, 32, H / 2 - 1)[0] < 250, "without the layout they mix");
    }

    #[test]
    fn a_360_glow_adds_light_near_bright_parts() {
        let mut px = solid([10, 10, 10, 255]);
        for y in 20..28 {
            for x in 28..36 {
                let i = (y * W + x) * 4;
                px[i..i + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
        let before = at(&px, 40, 24)[0];
        run("sphere_glow", &[("threshold", 128.0), ("radius", 300.0), ("brightness", 200.0), ("saturation", 100.0)], &mut px);
        assert!(at(&px, 40, 24)[0] > before + 10, "{} -> {}", before, at(&px, 40, 24)[0]);
    }

    #[test]
    fn colour_fringes_do_nothing_when_all_zero_and_split_channels_otherwise() {
        let src = scene();
        let mut none = src.clone();
        run("sphere_fringes", &[("center_x", 50.0), ("center_y", 50.0)], &mut none);
        assert!(diff(&src, &none) < (W * H * 4) as u64 / 4, "{}", diff(&src, &none));
        let mut split = src.clone();
        run("sphere_fringes", &[("red", 100.0), ("blue", -100.0), ("center_x", 50.0), ("center_y", 50.0), ("falloff", 100.0)], &mut split);
        assert!(diff(&src, &split) > 3000);
    }

    #[test]
    fn a_360_colour_wash_tints_toward_its_points() {
        let mut px = solid([128, 128, 128, 255]);
        let params = [("p1_lon", 0.0), ("p1_lat", 0.0), ("c1_r", 255.0), ("c1_g", 0.0), ("c1_b", 0.0),
            ("p2_lon", 180.0), ("p2_lat", 0.0), ("c2_r", 0.0), ("c2_g", 255.0), ("c2_b", 0.0),
            ("p3_lon", 90.0), ("p3_lat", 80.0), ("c3_r", 0.0), ("c3_g", 0.0), ("c3_b", 255.0), ("blend", 10.0), ("opacity", 100.0)];
        run("sphere_colour_wash", &params, &mut px);
        // The middle of the picture looks straight ahead, where the first point is.
        let mid = at(&px, 32, 24);
        assert!(mid[0] > mid[1] + 50 && mid[0] > mid[2] + 50, "{mid:?}");
    }

    #[test]
    fn a_360_denoise_calms_noise() {
        let mut px = solid([128, 128, 128, 255]);
        for (i, q) in px.chunks_exact_mut(4).enumerate() {
            let n = (hash(i as u32, 7, 1) * 60.0) as u8;
            q[0] = 100 + n;
            q[1] = 100 + n;
            q[2] = 100 + n;
        }
        let before = px.clone();
        run("vr_denoise", &[("amount", 100.0)], &mut px);
        let var = |v: &[u8]| {
            let m = v.chunks_exact(4).map(|q| q[0] as f32).sum::<f32>() / (W * H) as f32;
            v.chunks_exact(4).map(|q| (q[0] as f32 - m).powi(2)).sum::<f32>() / (W * H) as f32
        };
        assert!(var(&px) < var(&before) * 0.7, "{} vs {}", var(&px), var(&before));
    }

    #[test]
    fn the_360_glitch_is_off_at_zero_and_moves_rows_otherwise() {
        let src = scene();
        let mut off = src.clone();
        run("sphere_glitch", &[("rate", 6.0)], &mut off);
        assert_eq!(src, off);
        let mut on = src.clone();
        run("sphere_glitch", &[("amplitude", 100.0), ("distortion", 50.0), ("color", 80.0), ("rate", 6.0), ("seed", 4.0)], &mut on);
        assert!(diff(&src, &on) > 3000);
    }

    #[test]
    fn fractal_360_noise_wraps_round_and_varies() {
        let mut px = solid([128, 128, 128, 255]);
        run("sphere_fractal_noise", &[("scale", 100.0), ("complexity", 4.0), ("contrast", 50.0), ("opacity", 100.0)], &mut px);
        assert!(spread(&px) > 40, "{}", spread(&px));
        // The left and right edges are neighbours on the sphere, so they should be about as alike as ordinary neighbours are.
        let wrap: u32 = (0..H).map(|y| (at(&px, 0, y)[0] as i32 - at(&px, W - 1, y)[0] as i32).unsigned_abs()).sum();
        let side: u32 = (0..H).map(|y| (at(&px, 0, y)[0] as i32 - at(&px, 1, y)[0] as i32).unsigned_abs()).sum();
        assert!(wrap < side * 3 + 200, "wrap {wrap} neighbours {side}");
    }
}
