//! More change-overs: moves, burns and glitches, light, rolls and folds, shapes and text, 3D turns, wipes, and the ones for 360-degree pictures.
//! Written for Lara from the plain description of what each does. `p` runs from 0 (all the first picture) to 1 (all the second).

use crate::effects::Img;
use crate::effects3::{dir_of, pixel_of, sphere_blur, vnoise3};
use crate::transitions::{blurred, hash, mixc, over, paint, smooth, Buf, Px, P};
use std::f32::consts::PI;

fn lum(c: Px) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn dim(c: Px, k: f32) -> Px {
    [c[0] * k, c[1] * k, c[2] * k, c[3]]
}

fn add(c: Px, rgb: [f32; 3], k: f32) -> Px {
    [c[0] + rgb[0] * k, c[1] + rgb[1] * k, c[2] + rgb[2] * k, c[3].max((k * 4.0).min(1.0) * 0.0 + c[3])]
}

fn tint(c: Px, rgb: [f32; 3], k: f32) -> Px {
    [c[0] + (rgb[0] - c[0]) * k, c[1] + (rgb[1] - c[1]) * k, c[2] + (rgb[2] - c[2]) * k, c[3]]
}

fn solid(rgb: [f32; 3]) -> Px {
    [rgb[0], rgb[1], rgb[2], 1.0]
}

fn dirv(angle: f32) -> (f32, f32) {
    let a = angle.to_radians();
    (a.cos(), a.sin())
}

fn rgb(par: P, prefix: &str) -> [f32; 3] {
    [par(&format!("{prefix}_r")) as f32 / 255.0, par(&format!("{prefix}_g")) as f32 / 255.0, par(&format!("{prefix}_b")) as f32 / 255.0]
}

fn noise(x: f32, y: f32, seed: u32) -> f32 {
    crate::effects2::vnoise(x, y, seed) * 0.5 + 0.5
}

fn fbm(x: f32, y: f32, seed: u32) -> f32 {
    crate::effects2::fbm(x, y, 4, seed) * 0.5 + 0.5
}

fn back_ease(t: f32, overshoot: f32) -> f32 {
    let c1 = overshoot;
    let c3 = c1 + 1.0;
    let u = t - 1.0;
    1.0 + c3 * u * u * u + c1 * u * u
}

/// Read from a 360 picture, wrapping across the left and right edge.
fn smp_wrap(b: &Buf, x: f32, y: f32) -> Px {
    let w = b.w as f32;
    b.smp(x.rem_euclid(w), y.clamp(0.0, b.h as f32 - 0.01))
}

/// A flat card turned by `theta` about a line at `piv` (card units from its middle), seen with perspective.
/// `sa` is the screen place relative to the middle, along the way the card turns. Gives the place on the card (from its start) and the scale.
fn card(sa: f32, ext: f32, theta: f32, piv: f32, f: f32) -> Option<(f32, f32)> {
    let (st, ct) = theta.sin_cos();
    let den = sa * st - f * ct;
    if den.abs() < 1e-4 {
        return None;
    }
    let q = (f * piv - sa * f) / den;
    let xx = piv + q;
    if xx.abs() > ext / 2.0 {
        return None;
    }
    let z = f + q * st;
    if z <= f * 0.2 {
        return None;
    }
    Some((xx + ext / 2.0, f / z))
}

/// Which face of a turning cube a pixel sees: 0 for the first picture, 1 for the second, with the place on the face and a shading.
fn cube(x: f32, y: f32, w: f32, h: f32, theta: f32, reverse: bool) -> Option<(u8, f32, f32, f32)> {
    let f = w * 1.2;
    let (hw, hh) = (w / 2.0, h / 2.0);
    let zc = f + hw;
    let x = if reverse { w - x } else { x };
    let (st, ct) = theta.sin_cos();
    let (rx, ry) = ((x - w / 2.0) / f, (y - h / 2.0) / f);
    let mut best: Option<(f32, u8, f32, f32)> = None;
    // First face: the plane z = -hw in the cube's own frame.
    let den = rx * st + ct;
    if den.abs() > 1e-5 {
        let t = (zc * ct - hw) / den;
        if t > 0.0 {
            let (xl, yl) = (t * (rx * ct - st) + zc * st, t * ry);
            if xl.abs() <= hw && yl.abs() <= hh {
                best = Some((t, 0, (xl + hw) / w, (yl + hh) / h));
            }
        }
    }
    // Second face: the plane x = +hw, which looks the other way round.
    let den = rx * ct - st;
    if den.abs() > 1e-5 {
        let t = (hw - zc * st) / den;
        if t > 0.0 {
            let (zl, yl) = (t * (rx * st + ct) - zc * ct, t * ry);
            if zl.abs() <= hw && yl.abs() <= hh && best.map_or(true, |b| t < b.0) {
                best = Some((t, 1, (zl + hw) / w, (yl + hh) / h));
            }
        }
    }
    best.map(|(_, face, u, v)| {
        let shade = if face == 0 { 0.55 + 0.45 * ct.abs() } else { 0.55 + 0.45 * st.abs() };
        (face, if reverse { 1.0 - u } else { u }, v, shade)
    })
}

/// A page curling up. The fold line travels from the far end of `dir` to the near end. `back` shows the back of the lifted paper.
fn curl(a: &Buf, b: &Buf, x: f32, y: f32, ang: f32, p: f32, r_frac: f32, back: bool, shade: f32) -> Px {
    let (w, h) = (a.w as f32, a.h as f32);
    let (dx, dy) = dirv(ang);
    let l = (w * dx.abs() + h * dy.abs()).max(1.0);
    let r = (r_frac * l).max(2.0);
    let f = l * (1.0 - p) - r * p;
    let u = (x - w / 2.0) * dx + (y - h / 2.0) * dy + l / 2.0;
    let d = u - f;
    let src = |s: f32| a.smp(x + dx * (s - u), y + dy * (s - u));
    if d > r {
        let c = b.at(x, y);
        let k = 1.0 - 0.45 * (1.0 - smooth(r, r * 2.2, d));
        return dim(c, k);
    }
    if back {
        let t = if d < 0.0 { PI * r - d } else { r * (PI - (d / r).clamp(-1.0, 1.0).asin()) };
        if f + t <= l {
            let c = src(f + t);
            let k = if d < 0.0 { 0.0 } else { (1.0 - d / r).clamp(0.0, 1.0) };
            let lit = tint(c, [1.0, 1.0, 1.0], 0.35);
            return dim(lit, 1.0 - shade * 0.4 * k);
        }
    }
    if d < 0.0 {
        return a.smp(x, y);
    }
    let t = r * (d / r).clamp(-1.0, 1.0).asin();
    if f + t <= l {
        let c = src(f + t);
        return dim(c, 1.0 - shade * (1.0 - (t / r).cos().max(0.0)) * 0.6);
    }
    let c = b.at(x, y);
    dim(c, 1.0 - 0.45 * (1.0 - smooth(r, r * 2.2, d)))
}

pub(crate) fn blend(kind: &str, p: f32, a: &Buf, b: &Buf, w: usize, h: usize, par: P, out: &mut Vec<u8>) -> bool {
    let pf = |n: &str| par(n) as f32;
    let (wf, hf) = (w as f32, h as f32);
    let (cx, cy) = (wf / 2.0, hf / 2.0);
    let bump = (PI * p).sin();
    let scale = wf / 1920.0;
    let strength = pf("strength") / 100.0;
    let (dx, dy) = dirv(pf("angle"));
    let (ccx, ccy) = (pf("center_x") / 100.0 * wf, pf("center_y") / 100.0 * hf);
    // Reach of the picture along the direction, and a picture-wide coordinate along it from 0 to 1.
    let reach = (wf * dx.abs() + hf * dy.abs()).max(1.0);
    let along = |x: f32, y: f32| ((x - cx) * dx + (y - cy) * dy) / reach + 0.5;
    let mix_at = |x: f32, y: f32, t: f32| mixc(a.at(x, y), b.at(x, y), t.clamp(0.0, 1.0));
    let soft = (pf("softness") / 100.0).clamp(0.0, 1.0) * 0.5 + 0.002;
    let black = [0.0, 0.0, 0.0, 1.0];

    match kind {
        // ---- moves -------------------------------------------------------------------------
        "block_motion" => {
            let n = pf("blocks").clamp(2.0, 24.0);
            let cs = (wf / n).max(2.0);
            paint(w, h, out, |x, y| {
                let (ix, iy) = ((x / cs).floor(), (y / cs).floor());
                let (mx, my) = ((ix + 0.5) * cs, (iy + 0.5) * cs);
                let delay = (1.0 - along(mx, my)).clamp(0.0, 1.0);
                let local = smooth(delay * 0.6, delay * 0.6 + 0.4, p);
                if local <= 0.0 {
                    return a.at(x, y);
                }
                let (ox, oy) = (dx * (1.0 - local) * cs * 4.0, dy * (1.0 - local) * cs * 4.0);
                let (lx, ly) = (x - ox, y - oy);
                if (lx / cs).floor() == ix && (ly / cs).floor() == iy {
                    b.smp(lx, ly)
                } else {
                    a.at(x, y)
                }
            });
        }
        "flip_motion" => {
            let vertical = pf("vertical") > 0.5;
            let k = (p * PI).cos().abs().max(0.002);
            let src = if p < 0.5 { a } else { b };
            paint(w, h, out, |x, y| {
                let (sx, sy) = if vertical { (x, cy + (y - cy) / k) } else { (cx + (x - cx) / k, y) };
                if sx < 0.0 || sx >= wf || sy < 0.0 || sy >= hf {
                    return [0.03, 0.03, 0.04, 1.0];
                }
                dim(src.smp(sx, sy), 0.6 + 0.4 * k)
            });
        }
        "fold_motion" => {
            let n = pf("folds").clamp(2.0, 10.0);
            let edge = wf * (1.0 - p);
            let fw = wf / n;
            paint(w, h, out, |x, y| {
                if x >= edge {
                    return b.at(x, y);
                }
                let sx = x / (1.0 - p).max(0.01);
                let idx = (sx / fw).floor() as i32;
                let t = (sx / fw).fract();
                let shade = if idx % 2 == 0 { 1.0 - 0.25 * p * t } else { 0.78 + 0.22 * (1.0 - p) + 0.2 * p * (1.0 - t) * 0.0 };
                dim(a.smp(sx, y), shade.min(1.0 - 0.18 * p * (idx % 2) as f32))
            });
        }
        "pop_motion" => {
            let s = back_ease(p, 1.2).max(0.0);
            paint(w, h, out, |x, y| {
                let under = dim(a.at(x, y), 1.0 - 0.5 * p);
                if s <= 0.001 {
                    return under;
                }
                let (sx, sy) = (cx + (x - cx) / s, cy + (y - cy) / s);
                let c = b.smp(sx, sy);
                over(c, under)
            });
        }
        "pull_motion" => {
            let off = p * reach * 1.1;
            let sc = 1.0 - 0.25 * p;
            let tilt = p * 0.12 * dy.signum();
            paint(w, h, out, |x, y| {
                let (rx, ry) = (x - cx - dx * off, y - cy - dy * off);
                let (s, c) = (-tilt).sin_cos();
                let (ux, uy) = ((rx * c - ry * s) / sc + cx, (rx * s + ry * c) / sc + cy);
                let top = a.smp(ux, uy);
                let (sx, sy) = ((rx + 18.0 * scale) * 1.0 + cx, (ry + 18.0 * scale) * 1.0 + cy);
                let shadow = a.smp(sx / 1.0 * 1.0, sy).get(3).copied().unwrap_or(0.0) * 0.4;
                let under = dim(b.at(x, y), 1.0 - shadow * (0.4 + 0.6 * p));
                over(top, under)
            });
        }
        "spin_motion" => {
            let turns = pf("turns").max(0.1) as f32;
            let ang = p * turns * 2.0 * PI;
            let s = (1.0 - p).max(0.001);
            let (sn, cs) = ang.sin_cos();
            paint(w, h, out, |x, y| {
                let (rx, ry) = ((x - cx) / s, (y - cy) / s);
                let (ux, uy) = (rx * cs + ry * sn + cx, -rx * sn + ry * cs + cy);
                over(a.smp(ux, uy), b.at(x, y))
            });
        }
        "spring_motion" => {
            let bounces = pf("bounces").clamp(1.0, 6.0);
            let e = 1.0 - (-6.0 * p).exp() * (2.0 * PI * bounces * p * 0.5).cos();
            let k = p.powi(8);
            let s = e * (1.0 - k) + k;
            let off = (1.0 - s) * reach;
            paint(w, h, out, |x, y| {
                let c = b.smp(x + dx * off, y + dy * off);
                if c[3] > 0.0 && x + dx * off >= 0.0 && x + dx * off < wf && y + dy * off >= 0.0 && y + dy * off < hf {
                    c
                } else {
                    dim(a.at(x, y), 1.0 - 0.4 * p)
                }
            });
        }
        "travel_motion" => {
            let e = smooth(0.0, 1.0, p);
            let shift = e * reach;
            let len = pf("blur") / 100.0 * 40.0 * scale * bump;
            let taps = len.round().clamp(0.0, 24.0) as i32;
            paint(w, h, out, |x, y| {
                let (ax, ay) = (x + dx * shift, y + dy * shift);
                let (bx, by) = (x + dx * (shift - reach), y + dy * (shift - reach));
                let inside = |px: f32, py: f32| px >= 0.0 && px < wf && py >= 0.0 && py < hf;
                let pick = |src: &Buf, px: f32, py: f32| if taps > 0 { src.smear(px, py, dx * len, dy * len, taps) } else { src.smp(px, py) };
                if inside(ax, ay) { pick(a, ax, ay) } else { pick(b, bx, by) }
            });
        }
        // ---- burns and fades ------------------------------------------------------------------
        "burn_away" | "rainbow_burn" => {
            let sc = pf("scale").max(10.0) as f32 * scale;
            let edge = (pf("edge") / 100.0).clamp(0.01, 0.6);
            let fire = rgb(par, "fire");
            let chroma = kind == "rainbow_burn";
            paint(w, h, out, |x, y| {
                let n = fbm(x / sc, y / sc, 11);
                let q = p * (1.0 + edge) - n * 0.999;
                if q <= 0.0 {
                    return a.at(x, y);
                }
                if q >= edge {
                    return b.at(x, y);
                }
                let t = q / edge;
                let base = a.at(x, y);
                let glow = if chroma {
                    let hue = t * 2.0 * PI;
                    [0.6 + 0.4 * hue.cos(), 0.6 + 0.4 * (hue - 2.1).cos(), 0.6 + 0.4 * (hue + 2.1).cos()]
                } else {
                    [fire[0] * (1.0 - t) + 0.15 * t, fire[1] * (1.0 - t) * (1.0 - t), fire[2] * (1.0 - t) * 0.3]
                };
                let charred = tint(dim(base, 0.35), glow, 0.8 * (1.0 - smooth(0.0, 1.0, t)).max(0.4));
                // Where the burn is nearly through, the second picture starts to show.
                mixc(charred, b.at(x, y), smooth(0.7, 1.0, t))
            });
        }
        "brightness_fade" => {
            let use_next = pf("use") > 0.5;
            paint(w, h, out, |x, y| {
                let l = lum(if use_next { b.at(x, y) } else { a.at(x, y) });
                let m = smooth(l - soft, l + 0.0001, p * (1.0 + soft));
                mixc(a.at(x, y), b.at(x, y), m)
            });
        }
        "jump_cut_smoother" => {
            let bs = ((16.0 * scale).round() as usize).max(4);
            let reach_px = ((pf("search").max(2.0) as f32 * scale).round() as i32).max(2);
            let (nbx, nby) = ((w + bs - 1) / bs, (h + bs - 1) / bs);
            let grey = |s: &Buf, x: i32, y: i32| -> f32 {
                let (x, y) = (x.clamp(0, w as i32 - 1) as usize, y.clamp(0, h as i32 - 1) as usize);
                let i = (y * w + x) * 4;
                0.3 * s.px[i] as f32 + 0.6 * s.px[i + 1] as f32 + 0.1 * s.px[i + 2] as f32
            };
            let mut field = vec![(0.0f32, 0.0f32); nbx * nby];
            let step = ((reach_px / 6).max(1)) as i32;
            for by in 0..nby {
                for bx in 0..nbx {
                    let (x0, y0) = ((bx * bs) as i32, (by * bs) as i32);
                    let mut best = (f32::MAX, 0i32, 0i32);
                    let mut oy = -reach_px;
                    while oy <= reach_px {
                        let mut ox = -reach_px;
                        while ox <= reach_px {
                            let mut sad = 0.0;
                            let mut sy = 0;
                            while sy < bs as i32 {
                                let mut sx = 0;
                                while sx < bs as i32 {
                                    sad += (grey(a, x0 + sx, y0 + sy) - grey(b, x0 + sx + ox, y0 + sy + oy)).abs();
                                    sx += 2;
                                }
                                sy += 2;
                            }
                            // A small pull toward no move keeps flat areas still.
                            sad += (ox.abs() + oy.abs()) as f32 * 0.5;
                            if sad < best.0 {
                                best = (sad, ox, oy);
                            }
                            ox += step;
                        }
                        oy += step;
                    }
                    field[by * nbx + bx] = (best.1 as f32, best.2 as f32);
                }
            }
            let flow = |x: f32, y: f32| -> (f32, f32) {
                let (fx, fy) = ((x / bs as f32 - 0.5).max(0.0), (y / bs as f32 - 0.5).max(0.0));
                let (x0, y0) = ((fx as usize).min(nbx - 1), (fy as usize).min(nby - 1));
                let (x1, y1) = ((x0 + 1).min(nbx - 1), (y0 + 1).min(nby - 1));
                let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
                let g = |i: usize, j: usize| field[j * nbx + i];
                let l = |a: (f32, f32), b: (f32, f32), t: f32| (a.0 * (1.0 - t) + b.0 * t, a.1 * (1.0 - t) + b.1 * t);
                let top = l(g(x0, y0), g(x1, y0), tx);
                let bot = l(g(x0, y1), g(x1, y1), tx);
                l(top, bot, ty)
            };
            paint(w, h, out, |x, y| {
                let (fx, fy) = flow(x, y);
                let pa = a.smp(x - fx * p, y - fy * p);
                let pb = b.smp(x + fx * (1.0 - p), y + fy * (1.0 - p));
                mixc(pa, pb, p)
            });
        }
        "chaos" => {
            let cs = (pf("size").max(10.0) as f32 * scale).max(4.0);
            paint(w, h, out, |x, y| {
                let (ix, iy) = ((x / cs).floor(), (y / cs).floor());
                let r = hash(ix as i32 as u32, iy as i32 as u32);
                let shown_b = r < p * 1.0 + (hash(ix as i32 as u32 + 77, iy as i32 as u32) - 0.5) * 0.3 * bump && p > 0.02 || p > 0.98;
                let (jx, jy) = ((hash(ix as i32 as u32, iy as i32 as u32 + 5) - 0.5) * 2.0, (hash(ix as i32 as u32 + 9, iy as i32 as u32 + 1) - 0.5) * 2.0);
                let (ox, oy) = (jx * cs * 0.8 * strength * bump, jy * cs * 0.8 * strength * bump);
                let src = if shown_b { b } else { a };
                let c = src.smp(x + ox, y + oy);
                let flash = 1.0 + 0.5 * bump * (hash(ix as i32 as u32 + 31, iy as i32 as u32 + 3) - 0.5);
                dim(c, flash)
            });
        }
        "earthquake" => {
            let amp = strength * wf * 0.04 * bump;
            let n = pf("shakes").clamp(2.0, 60.0);
            let slot = (p * n).floor() as u32;
            let (sx, sy) = ((hash(slot, 3) - 0.5) * 2.0 * amp, (hash(slot, 8) - 0.5) * 2.0 * amp);
            let src = if p < 0.5 { a } else { b };
            let split = amp * 0.25;
            paint(w, h, out, |x, y| {
                let (r, g, bl) = (src.smp(x + sx + split, y + sy), src.smp(x + sx, y + sy), src.smp(x + sx - split, y + sy));
                [r[0], g[1], bl[2], g[3]]
            });
        }
        "glass" => {
            let sc = (pf("size").max(10.0) as f32 * scale).max(4.0);
            let amp = strength * wf * 0.06 * bump;
            let r = pf("blur") / 100.0 * 20.0 * scale * bump;
            let (ba, bb) = if r > 0.5 { (blurred(a, r), blurred(b, r)) } else { (a.px.to_vec(), b.px.to_vec()) };
            let (ca, cb) = (Buf { px: &ba, w, h }, Buf { px: &bb, w, h });
            paint(w, h, out, |x, y| {
                let (ox, oy) = ((noise(x / sc, y / sc, 4) - 0.5) * 2.0 * amp, (noise(x / sc, y / sc, 9) - 0.5) * 2.0 * amp);
                mixc(ca.smp(x + ox, y + oy), cb.smp(x + ox, y + oy), smooth(0.35, 0.65, p))
            });
        }
        "grunge" => {
            let sc = pf("scale").max(10.0) as f32 * scale;
            let dirt = pf("dirt") / 100.0;
            paint(w, h, out, |x, y| {
                let n = fbm(x / sc, y / sc, 21) * 0.8 + noise(x / (sc * 0.15), y / (sc * 0.15), 5) * 0.2;
                let q = p * (1.0 + soft * 2.0) - n * (1.0 - 0.001);
                let m = smooth(0.0, soft * 2.0 + 0.001, q);
                let stain = (1.0 - (m * 2.0 - 1.0).abs()) * dirt;
                let grit = (noise(x * 0.9, y * 0.9, 33) - 0.5) * 0.25 * dirt * bump;
                let c = mixc(a.at(x, y), b.at(x, y), m);
                let k = 1.0 - stain * 0.55 + grit;
                tint(dim(c, k), [0.35, 0.25, 0.15], stain * 0.35)
            });
        }
        "kaleidoscope" => {
            let n = pf("segments").clamp(2.0, 16.0);
            let seg = 2.0 * PI / n;
            let turn = (pf("turn")).to_radians() * bump;
            let (kx, ky) = if pf("center_x") == 0.0 && pf("center_y") == 0.0 { (cx, cy) } else { (ccx, ccy) };
            paint(w, h, out, |x, y| {
                let plain = mix_at(x, y, p);
                let (rx, ry) = (x - kx, y - ky);
                let (r, mut th) = (rx.hypot(ry), ry.atan2(rx) + turn);
                th = th.rem_euclid(seg);
                if th > seg / 2.0 {
                    th = seg - th;
                }
                let (sx, sy) = (kx + r * th.cos(), ky + r * th.sin());
                let kal = mixc(a.smp(sx, sy), b.smp(sx, sy), p);
                mixc(plain, kal, (bump * 2.5).min(1.0))
            });
        }
        "liquid" => {
            let len = (pf("size").max(10.0) as f32 * scale).max(4.0);
            let amp = strength * wf * 0.05 * bump;
            paint(w, h, out, |x, y| {
                let ph = p * 6.0;
                let ox = amp * ((y / len + ph).sin() + 0.5 * (x / (len * 1.7) - ph * 0.7).sin());
                let oy = amp * ((x / len - ph).cos() + 0.5 * (y / (len * 1.3) + ph * 0.9).sin());
                mixc(a.smp(x + ox, y + oy), b.smp(x - ox, y - oy), smooth(0.2, 0.8, p))
            });
        }
        "tv_switch" => {
            let glow = pf("glow") / 100.0;
            // One picture shutting off: squash to a line, then shrink to a dot.
            let crt = |src: &Buf, t: f32, x: f32, y: f32| -> Px {
                let (sh, sv) = if t < 0.6 { (1.0, 1.0 - (t / 0.6).powi(2) * 0.99) } else { (1.0 - (t - 0.6) / 0.4, 0.01) };
                let (sh, sv) = (sh.max(0.0005), sv.max(0.004));
                let (sx, sy) = (cx + (x - cx) / sh, cy + (y - cy) / sv);
                let line = (-(((y - cy) / (hf * 0.004 + 1.0)).powi(2))).exp() * smooth(0.3, 0.6, t) * glow;
                let mut c = if sx >= 0.0 && sx < wf && sy >= 0.0 && sy < hf { src.smp(sx, sy) } else { black };
                if (x - cx).abs() < wf * 0.5 * sh + 2.0 {
                    c = add(c, [1.0, 1.0, 1.0], line * 1.2 * (1.0 + 2.0 * smooth(0.55, 1.0, t)));
                }
                c[3] = 1.0;
                c
            };
            paint(w, h, out, |x, y| if p < 0.5 { crt(a, p * 2.0, x, y) } else { crt(b, (1.0 - p) * 2.0, x, y) });
        }
        "tape_damage" => {
            let noise_k = pf("noise") / 100.0;
            let slot = (p * 30.0).floor() as u32;
            let band = (hf / 90.0).max(1.0);
            let track = (p * 1.7).fract() * hf;
            paint(w, h, out, |x, y| {
                let row = (y / band) as u32;
                let near_track = smooth(hf * 0.12, 0.0, (y - track).abs());
                let tear = (hash(row, slot) - 0.5) * 2.0 * strength * bump * wf * 0.06 + near_track * strength * wf * 0.08 * bump;
                let flip_b = if p < 0.45 { false } else if p > 0.55 { true } else { hash(row, slot + 100) < (p - 0.45) * 10.0 };
                let src = if flip_b { b } else { a };
                let smear = strength * bump * wf * 0.012;
                let (r, g, bl) = (src.smp(x + tear + smear, y), src.smp(x + tear, y), src.smp(x + tear - smear, y));
                let mut c = [r[0], g[1], bl[2], g[3]];
                let grey = lum(c);
                c = tint(c, [grey, grey, grey], bump * 0.4);
                let speck = hash(x as u32, y as u32 + slot * 7919);
                if speck > 1.0 - 0.06 * noise_k * (bump + near_track) {
                    c = [1.0, 1.0, 1.0, 1.0];
                }
                if y as u32 % 2 == 0 {
                    c = dim(c, 1.0 - 0.15 * bump);
                }
                c
            });
        }
        // ---- 360 pictures --------------------------------------------------------------------
        "sphere_colour_leaks" => {
            let amp = strength * wf * 0.08 * bump;
            paint(w, h, out, |x, y| {
                let mut o = [0.0f32, 0.0, 0.0, 1.0];
                for c in 0..3 {
                    let t = (p + (c as f32 - 1.0) * 0.18 * bump).clamp(0.0, 1.0);
                    let off = (c as f32 - 1.0) * amp * (1.0 + 0.5 * ((y / (hf / 12.0)).sin()));
                    let m = mixc(smp_wrap(a, x + off, y), smp_wrap(b, x + off, y), t);
                    o[c] = m[c];
                }
                o
            });
        }
        "sphere_wipe" => {
            let lon0 = (pf("lon") + 180.0) / 360.0;
            paint(w, h, out, |x, y| {
                let g = (x / wf - lon0).rem_euclid(1.0);
                let shift = 0.0 * y;
                let m = smooth(g - soft - shift, g + 0.0001, p * (1.0 + soft));
                mixc(a.at(x, y), b.at(x, y), m)
            });
        }
        "sphere_iris" => {
            let c = dir_of((pf("lon") / 360.0 + 0.5) * 1000.0, (0.5 - pf("lat") / 180.0) * 1000.0, 1000.0, 1000.0);
            paint(w, h, out, |x, y| {
                let d = dir_of(x, y, wf, hf);
                let ang = (d[0] * c[0] + d[1] * c[1] + d[2] * c[2]).clamp(-1.0, 1.0).acos() / PI;
                let m = 1.0 - smooth(p * (1.0 + soft) - soft, p * (1.0 + soft), ang);
                mixc(a.at(x, y), b.at(x, y), m)
            });
        }
        "sphere_light_leaks" | "sphere_light_rays" => {
            let c1 = if kind == "sphere_light_leaks" { rgb(par, "c1") } else { [1.0, 0.9, 0.7] };
            let c2 = if kind == "sphere_light_leaks" { rgb(par, "c2") } else { [1.0, 0.7, 0.4] };
            let centre = dir_of((pf("lon") / 360.0 + 0.5) * 1000.0, (0.5 - pf("lat") / 180.0) * 1000.0, 1000.0, 1000.0);
            paint(w, h, out, |x, y| {
                let d = dir_of(x, y, wf, hf);
                let base = mixc(a.at(x, y), b.at(x, y), smooth(0.3, 0.7, p));
                let k = if kind == "sphere_light_leaks" {
                    let n = vnoise3(d[0] * 2.2, d[1] * 2.2, d[2] * 2.2 + p * 2.0, 3) * 0.5 + 0.5;
                    smooth(0.4, 0.9, n)
                } else {
                    let ang = (d[0] * centre[0] + d[1] * centre[1] + d[2] * centre[2]).clamp(-1.0, 1.0).acos();
                    // Azimuth of the pixel round the centre direction.
                    let up = if centre[1].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
                    let e1 = norm(cross(up, centre));
                    let e2 = cross(centre, e1);
                    let az = (d[0] * e2[0] + d[1] * e2[1] + d[2] * e2[2]).atan2(d[0] * e1[0] + d[1] * e1[1] + d[2] * e1[2]);
                    let ray = (vnoise3((az * 6.0).cos() * 3.0, (az * 6.0).sin() * 3.0, p * 1.5, 7) * 0.5 + 0.5).powi(2);
                    ray * (1.0 - smooth(0.0, PI * 0.8, ang))
                };
                let mixcol = [c1[0] * (1.0 - k) + c2[0] * k, c1[1] * (1.0 - k) + c2[1] * k, c1[2] * (1.0 - k) + c2[2] * k];
                add(base, mixcol, k * bump * (0.4 + strength * 1.2))
            });
        }
        "sphere_zoom" => {
            let c = dir_of((pf("lon") / 360.0 + 0.5) * 1000.0, (0.5 - pf("lat") / 180.0) * 1000.0, 1000.0, 1000.0);
            let z = pf("zoom");
            let zoomed = |d: [f32; 3], k: f32| -> [f32; 3] {
                let cosang = (d[0] * c[0] + d[1] * c[1] + d[2] * c[2]).clamp(-1.0, 1.0);
                let ang = cosang.acos();
                if ang < 1e-4 || (PI - ang) < 1e-4 {
                    return d;
                }
                let e = norm([d[0] - c[0] * cosang, d[1] - c[1] * cosang, d[2] - c[2] * cosang]);
                let na = 2.0 * ((ang / 2.0).tan() * k).atan();
                [c[0] * na.cos() + e[0] * na.sin(), c[1] * na.cos() + e[1] * na.sin(), c[2] * na.cos() + e[2] * na.sin()]
            };
            paint(w, h, out, |x, y| {
                let d = dir_of(x, y, wf, hf);
                let (da, db) = (zoomed(d, (-z * p).exp()), zoomed(d, (z * (1.0 - p)).exp()));
                let (pa, pb) = (pixel_of(da, wf, hf), pixel_of(db, wf, hf));
                mixc(smp_wrap(a, pa.0, pa.1), smp_wrap(b, pb.0, pb.1), smooth(0.3, 0.7, p))
            });
        }
        "sphere_blocks" => {
            let n = pf("blocks").clamp(4.0, 64.0);
            paint(w, h, out, |x, y| {
                let (u, v) = (x / wf, y / hf);
                // Blocks of equal angle on the sphere: fewer across near the poles.
                let lat = (0.5 - v) * PI;
                let rows = (n / 2.0).max(2.0);
                let row = (v * rows).floor();
                let cols = (n * lat.cos().abs().max(0.2)).round().max(1.0);
                let col = (u * cols).floor();
                let r = hash(col as u32, row as u32 + 400);
                mixc(a.at(x, y), b.at(x, y), smooth(r - 0.05, r, p * 1.05))
            });
        }
        "sphere_blur_dissolve" => {
            let r = strength * 40.0 * scale * bump;
            let (mut va, mut vb) = (a.px.to_vec(), b.px.to_vec());
            if r > 0.5 {
                sphere_blur(&mut Img { w, h, px: &mut va }, r);
                sphere_blur(&mut Img { w, h, px: &mut vb }, r);
            }
            let (ca, cb) = (Buf { px: &va, w, h }, Buf { px: &vb, w, h });
            paint(w, h, out, |x, y| mixc(ca.at(x, y), cb.at(x, y), smooth(0.25, 0.75, p)));
        }
        // ---- light ----------------------------------------------------------------------------
        "chroma_leak" => {
            let amp = strength * wf * 0.06 * bump;
            paint(w, h, out, |x, y| {
                let mut o = [0.0f32, 0.0, 0.0, 1.0];
                for c in 0..3 {
                    let t = (p + (c as f32 - 1.0) * 0.2 * bump).clamp(0.0, 1.0);
                    let off = (c as f32 - 1.0) * amp;
                    let m = mixc(a.smp(x + dx * off, y + dy * off), b.smp(x + dx * off, y + dy * off), t);
                    o[c] = m[c];
                }
                o
            });
        }
        "flare" => {
            let k = strength.max(0.05);
            let sigma = wf * (0.12 + 0.25 * bump);
            paint(w, h, out, |x, y| {
                let base = mixc(a.at(x, y), b.at(x, y), smooth(0.4, 0.6, p));
                let (rx, ry) = (x - ccx, y - ccy);
                let core = (-(rx * rx + ry * ry) / (sigma * sigma)).exp();
                let ring = (-((rx.hypot(ry) - wf * 0.18 * bump) / (wf * 0.02 + 1.0)).powi(2)).exp() * 0.35;
                let streak = (-(ry / (hf * 0.012 + 1.0)).powi(2)).exp() * (-(rx / (wf * 0.45)).powi(2)).exp();
                let ghost = {
                    let (gx, gy) = (cx + (cx - ccx) * 0.6, cy + (cy - ccy) * 0.6);
                    (-((x - gx).hypot(y - gy) / (wf * 0.05)).powi(2)).exp() * 0.5
                };
                let e = (core + ring + streak * 0.8 + ghost) * bump * k;
                add(base, [1.0, 0.93, 0.8], e)
            });
        }
        "flash" => {
            let width = (pf("width") / 100.0).clamp(0.02, 0.5);
            let f = (-((p - 0.5) / width).powi(2)).exp() * strength.max(0.05) * 1.4;
            paint(w, h, out, |x, y| {
                let base = if p < 0.5 { a.at(x, y) } else { b.at(x, y) };
                tint(base, [1.0, 1.0, 1.0], f.min(1.0))
            });
        }
        "glow" => {
            let r = pf("radius").max(1.0) as f32 * scale;
            let thr = pf("threshold") / 255.0;
            let mut mixed = vec![];
            paint(w, h, &mut mixed, |x, y| mix_at(x, y, p));
            let mut bright = mixed.clone();
            for q in bright.chunks_exact_mut(4) {
                let l = (0.2126 * q[0] as f32 + 0.7152 * q[1] as f32 + 0.0722 * q[2] as f32) / 255.0;
                let m = smooth(thr, (thr + 0.2).min(1.0), l);
                for c in 0..3 {
                    q[c] = (q[c] as f32 * m) as u8;
                }
            }
            crate::effects::blur(&mut bright, w, h, r, [true, true, true, false]);
            let k = bump * strength.max(0.05) * 1.5;
            *out = mixed;
            for (q, g) in out.chunks_exact_mut(4).zip(bright.chunks_exact(4)) {
                for c in 0..3 {
                    q[c] = (q[c] as f32 + g[c] as f32 * k).min(255.0) as u8;
                }
            }
        }
        "lens_blur" => {
            let r = pf("radius").max(0.0) as f32 * scale * bump;
            let (ba, bb) = if r > 0.5 { (blurred(a, r), blurred(b, r)) } else { (a.px.to_vec(), b.px.to_vec()) };
            let (ca, cb) = (Buf { px: &ba, w, h }, Buf { px: &bb, w, h });
            paint(w, h, out, |x, y| {
                let c = mixc(ca.at(x, y), cb.at(x, y), smooth(0.2, 0.8, p));
                let l = lum(c);
                add(c, [c[0], c[1], c[2]], l * l * bump * 0.8)
            });
        }
        "light_leak" => {
            let (c1, c2) = (rgb(par, "c1"), rgb(par, "c2"));
            let sc = wf * 0.35;
            paint(w, h, out, |x, y| {
                let base = mixc(a.at(x, y), b.at(x, y), smooth(0.35, 0.65, p));
                let n = noise(x / sc + p * 2.0, y / sc - p * 1.2, 5);
                let k = smooth(0.35, 0.95, n) * bump;
                let col = [c1[0] * (1.0 - n) + c2[0] * n, c1[1] * (1.0 - n) + c2[1] * n, c1[2] * (1.0 - n) + c2[2] * n];
                add(base, col, k * strength.max(0.05) * 1.6)
            });
        }
        "light_sweep" => {
            let width = pf("width").max(1.0) as f32 / 100.0;
            paint(w, h, out, |x, y| {
                let u = along(x, y);
                let centre = -width + p * (1.0 + 2.0 * width);
                let band = (-((u - centre) / (width * 0.5)).powi(2)).exp();
                let base = if u < centre { b.at(x, y) } else { a.at(x, y) };
                add(base, [1.0, 0.97, 0.9], band * strength.max(0.05) * 0.9)
            });
        }
        "phosphor" => {
            let col = rgb(par, "color");
            let k = strength.max(0.05);
            paint(w, h, out, |x, y| {
                let c = if p < 0.5 { a.at(x, y) } else { b.at(x, y) };
                let l = lum(c);
                let mono = [col[0] * l * 1.6, col[1] * l * 1.6, col[2] * l * 1.6, c[3]];
                let mut o = tint(c, [mono[0], mono[1], mono[2]], bump * k);
                if y as u32 % 2 == 0 {
                    o = dim(o, 1.0 - 0.3 * bump * k);
                }
                add(o, col, bump * bump * 0.25 * k)
            });
        }
        "ray" => {
            let rays = pf("rays").clamp(4.0, 80.0);
            paint(w, h, out, |x, y| {
                let base = mixc(a.at(x, y), b.at(x, y), smooth(0.4, 0.6, p));
                let (rx, ry) = (x - ccx, y - ccy);
                let th = ry.atan2(rx);
                let slot = ((th + PI) / (2.0 * PI) * rays).floor() as u32;
                let ray = hash(slot, (p * 6.0) as u32 + 3).powi(2);
                let fall = (-(rx.hypot(ry) / (wf * 0.7)).powi(2)).exp();
                add(base, [1.0, 0.92, 0.75], ray * fall * bump * strength.max(0.05) * 1.4)
            });
        }
        "stripe" => {
            let n = pf("stripes").clamp(2.0, 60.0);
            let (px, py) = (-dy, dx);
            let preach = (wf * px.abs() + hf * py.abs()).max(1.0);
            paint(w, h, out, |x, y| {
                let u = ((x - cx) * px + (y - cy) * py) / preach + 0.5;
                let cell = u * n;
                let idx = cell.floor() as i32;
                let t = cell.fract();
                let d = if idx % 2 == 0 { t } else { 1.0 - t };
                let m = smooth(d - soft, d + 0.0001, p * (1.0 + soft));
                mixc(a.at(x, y), b.at(x, y), m)
            });
        }
        // ---- rolls and folds ------------------------------------------------------------------
        "page_peel" => paint(w, h, out, |x, y| curl(a, b, x, y, pf("angle"), p, (pf("radius") / 100.0).max(0.02), true, 0.6)),
        "page_turn" => paint(w, h, out, |x, y| curl(a, b, x, y, pf("angle"), p, (pf("radius") / 100.0).max(0.02), true, 0.8)),
        "roll" => paint(w, h, out, |x, y| curl(a, b, x, y, pf("angle"), p, (pf("radius") / 100.0).max(0.02), false, 0.7)),
        "big_roll" => paint(w, h, out, |x, y| curl(a, b, x, y, pf("angle"), p, (pf("radius") / 100.0).max(0.02), false, 1.0)),
        "film_roll" => {
            let s = 1.0 - 0.25 * bump;
            let (fw, fh) = (wf * s, hf * s);
            let g = hf * 0.05 * bump;
            let oy = p * (fh + g);
            let margin = wf * 0.07 * bump;
            let hole = hf * 0.045;
            paint(w, h, out, |x, y| {
                let (ax, ay) = (x - (wf - fw) / 2.0, y - (hf - fh) / 2.0 + oy);
                let ina = ax >= 0.0 && ax < fw && ay >= 0.0 && ay < fh;
                let by_ = ay - fh - g;
                if ina {
                    return a.smp(ax / s, ay / s);
                }
                if ax >= 0.0 && ax < fw && by_ >= 0.0 && by_ < fh {
                    return b.smp(ax / s, by_ / s);
                }
                // The strip itself, with sprocket holes in its edges.
                let on_strip = x >= (wf - fw) / 2.0 - margin && x < (wf + fw) / 2.0 + margin;
                if !on_strip || bump < 0.01 {
                    return black;
                }
                let side_x = if x < cx { x - ((wf - fw) / 2.0 - margin) } else { ((wf + fw) / 2.0 + margin) - x };
                let period = hole * 1.8;
                let in_hole = side_x > margin * 0.25 && side_x < margin * 0.75 && ((y + oy) % period) < hole;
                if in_hole { [0.85, 0.85, 0.8, 1.0] } else { [0.08, 0.07, 0.06, 1.0] }
            });
        }
        // ---- camera and shapes ----------------------------------------------------------------
        "camera_move" => {
            let z = pf("zoom") / 100.0;
            let e = smooth(0.0, 1.0, p);
            let len = pf("blur") / 100.0 * 30.0 * scale * bump;
            let taps = len.round().clamp(0.0, 16.0) as i32;
            paint(w, h, out, |x, y| {
                let (sa, sb) = (1.0 + z * e, 1.0 + z * (1.0 - e));
                let (oa, ob) = (e * 0.12 * reach, (1.0 - e) * -0.12 * reach);
                let pa = (cx + (x - cx - dx * oa) / sa, cy + (y - cy - dy * oa) / sa);
                let pb = (cx + (x - cx - dx * ob) / sb, cy + (y - cy - dy * ob) / sb);
                let pick = |s: &Buf, q: (f32, f32)| if taps > 0 { s.smear(q.0, q.1, dx * len, dy * len, taps) } else { s.smp(q.0, q.1) };
                mixc(pick(a, pa), pick(b, pb), smooth(0.4, 0.6, p))
            });
        }
        "side_by_side" => {
            let (e1, eb, e2) = (smooth(0.0, 0.4, p), smooth(0.2, 0.6, p), smooth(0.6, 1.0, p));
            let (sa, oa) = (1.0 - 0.5 * e1, -0.25 * wf * e1 - wf * 0.6 * e2);
            let (sb, ob) = (0.5 * eb + 0.5 * e2, 0.25 * wf * eb * (1.0 - e2));
            paint(w, h, out, |x, y| {
                let mut c = black;
                if sa > 0.001 {
                    let (ux, uy) = (cx + (x - cx - oa) / sa, cy + (y - cy) / sa);
                    if ux >= 0.0 && ux < wf && uy >= 0.0 && uy < hf {
                        c = a.smp(ux, uy);
                    }
                }
                if sb > 0.001 {
                    let (ux, uy) = (cx + (x - cx - ob) / sb, cy + (y - cy) / sb);
                    if ux >= 0.0 && ux < wf && uy >= 0.0 && uy < hf {
                        c = b.smp(ux, uy);
                    }
                }
                c
            });
        }
        "shape_dissolve" => {
            let cs = (pf("size").max(20.0) as f32 * scale).max(6.0);
            let shape = pf("shape").round() as i32;
            paint(w, h, out, |x, y| {
                let (ix, iy) = ((x / cs).floor(), (y / cs).floor());
                let (ux, uy) = (x - (ix + 0.5) * cs, y - (iy + 0.5) * cs);
                let delay = hash(ix as i32 as u32, iy as i32 as u32 + 1000) * 0.35 + along((ix + 0.5) * cs, (iy + 0.5) * cs) * 0.0;
                let lp = ((p * (1.0 + 0.35) - delay) / 1.0).clamp(0.0, 1.0);
                let r = lp * cs * 0.75;
                let d = match shape {
                    1 => ux.abs().max(uy.abs()) * 1.414,
                    2 => ux.abs() + uy.abs(),
                    3 => {
                        let th = uy.atan2(ux);
                        ux.hypot(uy) / (0.55 + 0.45 * (2.5 * th).cos().abs())
                    }
                    _ => ux.hypot(uy),
                };
                if d <= r { b.at(x, y) } else { a.at(x, y) }
            });
        }
        "shape_flow" => {
            let n = pf("points").clamp(3.0, 12.0);
            let star = pf("shape") > 0.5;
            let turn = pf("turns") * 2.0 * PI * p;
            let far = wf.hypot(hf) / 2.0;
            let inner = 0.45f32;
            let rmax = if star { far * 1.05 / inner } else { far * 1.02 / (PI / n).cos() };
            let rad = p * rmax;
            paint(w, h, out, |x, y| {
                let (rx, ry) = (x - cx, y - cy);
                let r = rx.hypot(ry);
                let th = ry.atan2(rx) + turn;
                let inside = if star {
                    let k = (n * th / 2.0).cos().abs();
                    r <= rad * (inner + (1.0 - inner) * k.powf(0.6))
                } else {
                    let seg = 2.0 * PI / n;
                    let t = th.rem_euclid(seg) - seg / 2.0;
                    r * t.cos() <= rad * (PI / n).cos()
                };
                if inside { b.at(x, y) } else { a.at(x, y) }
            });
        }
        "letter_by_letter" => {
            let cw = (pf("size").max(10.0) as f32 * scale).max(4.0);
            let ch = cw * 1.6;
            let cols = (wf / cw).ceil();
            let rows = (hf / ch).ceil();
            paint(w, h, out, |x, y| {
                let (ix, iy) = ((x / cw).floor(), (y / ch).floor());
                let k = (iy * cols + ix) / (cols * rows);
                let local = smooth(k * 0.8, k * 0.8 + 0.2, p);
                if local <= 0.0 {
                    return a.at(x, y);
                }
                let (mx, my) = ((ix + 0.5) * cw, (iy + 0.5) * ch);
                let s = 0.4 + 0.6 * local;
                let src = b.smp(mx + (x - mx) / s, my + (y - my) / s);
                mixc(a.at(x, y), src, local)
            });
        }
        "typewriter" => {
            let lines = pf("lines").clamp(2.0, 60.0);
            let lh = hf / lines;
            let progress = p * lines;
            let blink = ((p * 40.0).floor() as i32) % 2 == 0;
            paint(w, h, out, |x, y| {
                let i = (y / lh).floor();
                let reach_x = ((progress - i).clamp(0.0, 1.0)) * wf;
                let head = progress - i;
                if x < reach_x {
                    return b.at(x, y);
                }
                if blink && head > 0.0 && head < 1.0 && x >= reach_x && x < reach_x + wf * 0.012 && (y - i * lh) > lh * 0.1 && (y - i * lh) < lh * 0.9 {
                    return [1.0, 1.0, 1.0, 1.0];
                }
                a.at(x, y)
            });
        }
        // ---- 3D turns -------------------------------------------------------------------------
        "spin_3d" => {
            let f = wf * (3.0 - 2.0 * pf("depth") / 100.0).max(1.0);
            let theta = p * PI;
            let src = if p < 0.5 { a } else { b };
            paint(w, h, out, |x, y| {
                let Some((u, s)) = card(x - cx, wf, theta, 0.0, f) else { return [0.03, 0.03, 0.04, 1.0] };
                let u = if p < 0.5 { u } else { wf - u };
                let v = cy + (y - cy) / s;
                if v < 0.0 || v >= hf {
                    return [0.03, 0.03, 0.04, 1.0];
                }
                dim(src.smp(u, v), 0.55 + 0.45 * theta.cos().abs())
            });
        }
        "flip_over" => {
            let f = hf * 2.4;
            let theta = p * PI;
            let src = if p < 0.5 { a } else { b };
            let vertical_axis = pf("axis") > 0.5;
            paint(w, h, out, |x, y| {
                let bgc = [0.03, 0.03, 0.04, 1.0];
                if vertical_axis {
                    let Some((u, s)) = card(x - cx, wf, theta, 0.0, f.max(wf * 1.5)) else { return bgc };
                    let u = if p < 0.5 { u } else { wf - u };
                    let v = cy + (y - cy) / s;
                    if v < 0.0 || v >= hf { return bgc; }
                    return dim(src.smp(u, v), 0.55 + 0.45 * theta.cos().abs());
                }
                let Some((v, s)) = card(y - cy, hf, theta, 0.0, f) else { return bgc };
                let v = if p < 0.5 { v } else { hf - v };
                let u = cx + (x - cx) / s;
                if u < 0.0 || u >= wf { return bgc; }
                dim(src.smp(u, v), 0.55 + 0.45 * theta.cos().abs())
            });
        }
        "door_swing" => {
            let f = wf * (3.0 - 2.0 * pf("depth") / 100.0).max(1.0);
            let right = pf("hinge") > 0.5;
            let theta = -p * PI * 0.5;
            paint(w, h, out, |x, y| {
                let under = b.at(x, y);
                let sx = if right { cx - (x - cx) } else { x };
                let Some((u, s)) = card(sx - cx, wf, theta, -wf / 2.0, f) else { return under };
                let u = if right { wf - u } else { u };
                let v = cy + (y - cy) / s;
                if v < 0.0 || v >= hf {
                    return under;
                }
                over(dim(a.smp(u, v), 0.55 + 0.45 * theta.cos().abs()), under)
            });
        }
        "cube_spin" => {
            let reverse = pf("reverse") > 0.5;
            let theta = p * PI / 2.0;
            paint(w, h, out, |x, y| match cube(x, y, wf, hf, theta, reverse) {
                Some((face, u, v, shade)) => {
                    let s = if face == 0 { a } else { b };
                    dim(s.smp(u * wf, v * hf), shade)
                }
                None => [0.03, 0.03, 0.04, 1.0],
            });
        }
        "frame" => {
            let e = smooth(0.0, 1.0, p);
            let bw = pf("border") * scale * (1.0 - p);
            let col = rgb(par, "color");
            paint(w, h, out, |x, y| {
                let under = dim(a.at(x, y), 1.0 - 0.45 * e);
                let (hx, hy) = (e * cx, e * cy);
                let (ex, ey) = ((x - cx).abs(), (y - cy).abs());
                if ex <= hx && ey <= hy {
                    return b.smp(cx + (x - cx) / e.max(0.001), cy + (y - cy) / e.max(0.001));
                }
                if bw > 0.5 && ex <= hx + bw && ey <= hy + bw {
                    return solid(col);
                }
                under
            });
        }
        "louver" => {
            let n = pf("slats").clamp(2.0, 40.0);
            let vertical = pf("vertical") > 0.5;
            let theta = p * PI;
            let k = theta.cos().abs().max(0.002);
            let src = if p < 0.5 { a } else { b };
            paint(w, h, out, |x, y| {
                let (coord, ext) = if vertical { (x, wf) } else { (y, hf) };
                let sl = ext / n;
                let idx = (coord / sl).floor();
                let centre = (idx + 0.5) * sl;
                let t = coord - centre;
                if t.abs() > k * sl / 2.0 {
                    return [0.03, 0.03, 0.04, 1.0];
                }
                let sc = centre + t / k;
                let c = if vertical { src.smp(sc, y) } else { src.smp(x, sc) };
                dim(c, 0.6 + 0.4 * k)
            });
        }
        "mirror" => {
            let band = pf("band") / 100.0 * wf * bump;
            let m = p * wf;
            paint(w, h, out, |x, y| {
                if x < m {
                    return b.at(x, y);
                }
                if x < m + band {
                    let d = (x - m) / band.max(1.0);
                    return dim(a.smp(2.0 * m - x, y), 0.85 - 0.3 * d);
                }
                a.at(x, y)
            });
        }
        "slice" => {
            let n = pf("stripes").clamp(2.0, 40.0);
            let (px, py) = (-dy, dx);
            let preach = (wf * px.abs() + hf * py.abs()).max(1.0);
            paint(w, h, out, |x, y| {
                let u = ((x - cx) * px + (y - cy) * py) / preach + 0.5;
                let idx = (u * n).floor() as i32;
                let sgn = if idx % 2 == 0 { 1.0 } else { -1.0 };
                let shift = sgn * smooth(0.0, 1.0, p) * reach * 1.1;
                let (sx, sy) = (x - dx * shift, y - dy * shift);
                if sx >= 0.0 && sx < wf && sy >= 0.0 && sy < hf { a.smp(sx, sy) } else { b.at(x, y) }
            });
        }
        // ---- wipes ----------------------------------------------------------------------------
        "neon_wipe" => {
            let col = rgb(par, "color");
            let wd = pf("width").max(1.0) as f32 / 100.0 * 0.5;
            paint(w, h, out, |x, y| {
                let u = along(x, y);
                let edge = -wd + p * (1.0 + 2.0 * wd);
                let base = if u < edge { b.at(x, y) } else { a.at(x, y) };
                let g = (-((u - edge) / wd).powi(2)).exp();
                let core = (-((u - edge) / (wd * 0.15)).powi(2)).exp();
                let o = add(base, col, g * 0.9);
                add(o, [1.0, 1.0, 1.0], core * 0.8)
            });
        }
        "stair_wipe" => {
            let steps = pf("steps").clamp(2.0, 30.0);
            let lag = pf("lag") / 100.0;
            let (px, py) = (-dy, dx);
            let preach = (wf * px.abs() + hf * py.abs()).max(1.0);
            paint(w, h, out, |x, y| {
                let v = ((x - cx) * px + (y - cy) * py) / preach + 0.5;
                let band = (v * steps).floor();
                let prog = (p * (1.0 + lag) - band / steps * lag).clamp(0.0, 1.0);
                let u = along(x, y);
                let m = 1.0 - smooth(prog - soft * 0.2, prog + 0.0001, u);
                mixc(a.at(x, y), b.at(x, y), m)
            });
        }
        "squeeze_wipe" => {
            let vertical = pf("vertical") > 0.5;
            paint(w, h, out, |x, y| {
                let (c, ext) = if vertical { (y, hf) } else { (x, wf) };
                let m = p * ext;
                if c < m {
                    let s = c * ext / m.max(1.0);
                    return if vertical { b.smp(x, s) } else { b.smp(s, y) };
                }
                a.at(x, y)
            });
        }
        "band_slide" => {
            let n = pf("bands").clamp(2.0, 40.0);
            paint(w, h, out, |x, y| {
                let idx = (y / (hf / n)).floor() as i32;
                let sgn = if idx % 2 == 0 { 1.0 } else { -1.0 };
                let stagger = (idx as f32 / n) * 0.3;
                let e = smooth(0.0, 1.0, ((p * 1.3) - stagger).clamp(0.0, 1.0));
                let sx = x - sgn * e * wf * 1.02;
                if sx >= 0.0 && sx < wf { a.smp(sx, y) } else { b.at(x, y) }
            });
        }
        "checker_wipe" => {
            let cs = (pf("size").max(20.0) as f32 * scale).max(4.0);
            paint(w, h, out, |x, y| {
                let (ix, iy) = ((x / cs).floor(), (y / cs).floor());
                let odd = ((ix + iy) as i32).rem_euclid(2) == 1;
                let lp = if odd { smooth(0.45, 1.0, p) } else { smooth(0.0, 0.55, p) };
                let (ux, uy) = ((x - (ix + 0.5) * cs).abs(), (y - (iy + 0.5) * cs).abs());
                let d = ux.max(uy) / (cs * 0.5);
                let m = 1.0 - smooth(lp - soft * 0.3, lp + 0.0001, d);
                mixc(a.at(x, y), b.at(x, y), if lp >= 0.999 { 1.0 } else { m })
            });
        }
        "gradient_wipe" => {
            let pattern = pf("pattern").round() as i32;
            let invert = pf("invert") > 0.5;
            paint(w, h, out, |x, y| {
                let (u, v) = (x / wf, y / hf);
                let mut g = match pattern {
                    1 => (u + v) / 2.0,
                    2 => ((y - cy).atan2(x - cx) / PI + 1.0) / 2.0,
                    3 => fbm(x / (wf * 0.15), y / (wf * 0.15), 17),
                    _ => ((x - cx).hypot(y - cy)) / (cx.hypot(cy)),
                };
                if invert {
                    g = 1.0 - g;
                }
                let m = smooth(g - soft, g + 0.0001, p * (1.0 + soft));
                mixc(a.at(x, y), b.at(x, y), m)
            });
        }
        "venetian_blinds" => {
            let n = pf("slats").clamp(2.0, 60.0);
            let vertical = pf("vertical") > 0.5;
            paint(w, h, out, |x, y| {
                let (c, ext) = if vertical { (x, wf) } else { (y, hf) };
                let t = (c / (ext / n)).fract();
                let m = smooth(t - soft, t + 0.0001, p * (1.0 + soft));
                mixc(a.at(x, y), b.at(x, y), m)
            });
        }
        _ => return false,
    }
    true
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn norm(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
    [v[0] / l, v[1] / l, v[2] / l]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The change-overs this file draws.
    const KINDS: &str = "block_motion flip_motion fold_motion pop_motion pull_motion spin_motion spring_motion travel_motion 
        burn_away rainbow_burn brightness_fade jump_cut_smoother chaos earthquake glass grunge kaleidoscope 
        liquid tv_switch tape_damage sphere_colour_leaks sphere_wipe sphere_iris sphere_light_leaks 
        sphere_light_rays sphere_zoom sphere_blocks sphere_blur_dissolve chroma_leak flare flash glow 
        lens_blur light_leak light_sweep phosphor ray stripe big_roll film_roll roll page_peel page_turn 
        camera_move side_by_side shape_dissolve shape_flow letter_by_letter typewriter spin_3d door_swing 
        frame louver mirror slice cube_spin flip_over neon_wipe stair_wipe squeeze_wipe band_slide 
        checker_wipe gradient_wipe venetian_blinds";

    fn pic(w: usize, h: usize, second: bool) -> Vec<u8> {
        let mut px = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
                let (r, g, b) = if !second {
                    (0.9 - 0.6 * u, 0.3 + 0.5 * v, 0.2 + 0.6 * u * v)
                } else {
                    (0.15 + 0.2 * v, 0.35 + 0.4 * u, 0.9 - 0.5 * v)
                };
                // A few marks so movement shows.
                let ring = (((u - 0.5).hypot((v - 0.5) * 0.56)) * 8.0).fract() < 0.18;
                let k = if ring { 1.0 } else { 0.0 };
                let stripe = ((if second { v } else { u }) * 14.0).fract() < 0.1;
                let m = if stripe { 0.35 } else { 0.0 };
                px[i] = ((r * (1.0 - k) + k).min(1.0) * 255.0 * (1.0 - m)) as u8;
                px[i + 1] = ((g * (1.0 - k) + k).min(1.0) * 255.0 * (1.0 - m)) as u8;
                px[i + 2] = ((b * (1.0 - k) + k).min(1.0) * 255.0 * (1.0 - m)) as u8;
            }
        }
        px
    }

    fn params(name: &str) -> f64 {
        match name {
            "blocks" => 8.0, "folds" => 4.0, "turns" => 1.0, "bounces" => 3.0, "blur" => 40.0, "scale" => 120.0, "edge" => 12.0,
            "search" => 12.0, "size" => 120.0, "strength" => 50.0, "shakes" => 24.0, "dirt" => 50.0, "segments" => 6.0, "turn" => 60.0,
            "center_x" => 50.0, "center_y" => 50.0, "glow" => 60.0, "noise" => 40.0, "softness" => 10.0, "zoom" => 2.0, "radius" => 20.0,
            "width" => 15.0, "threshold" => 150.0, "rays" => 24.0, "stripes" => 12.0, "points" => 5.0, "shape" => 0.0, "lines" => 12.0,
            "depth" => 50.0, "border" => 20.0, "slats" => 10.0, "band" => 20.0, "steps" => 8.0, "lag" => 50.0, "bands" => 8.0, "pattern" => 0.0,
            "fire_r" => 255.0, "fire_g" => 120.0, "fire_b" => 20.0, "color_r" => 255.0, "color_g" => 220.0, "color_b" => 90.0,
            "c1_r" => 255.0, "c1_g" => 120.0, "c1_b" => 30.0, "c2_r" => 255.0, "c2_g" => 40.0, "c2_b" => 120.0, "use" => 0.0,
            _ => 0.0,
        }
    }

    fn render(kind: &str, p: f32, w: usize, h: usize, a: &[u8], b: &[u8]) -> Vec<u8> {
        let mut out = vec![];
        let get = |n: &str| params(n);
        let handled = blend(kind, p, &Buf { px: a, w, h }, &Buf { px: b, w, h }, w, h, &get, &mut out);
        assert!(handled, "{kind} is known");
        assert_eq!(out.len(), w * h * 4, "{kind}");
        out
    }

    fn mean_err(x: &[u8], y: &[u8]) -> f32 {
        x.chunks_exact(4).zip(y.chunks_exact(4)).map(|(p, q)| (0..3).map(|c| (p[c] as f32 - q[c] as f32).abs()).sum::<f32>() / 3.0).sum::<f32>() / (x.len() / 4) as f32
    }

    #[test]
    fn every_new_change_over_starts_on_the_first_picture_and_lands_on_the_second() {
        let (w, h) = (96, 54);
        let (a, b) = (pic(w, h, false), pic(w, h, true));
        let kinds: Vec<&str> = KINDS.split_whitespace().collect();
        assert_eq!(kinds.len(), 64);
        for k in kinds {
            let start = render(k, 0.0, w, h, &a, &b);
            let end = render(k, 1.0, w, h, &a, &b);
            let mid = render(k, 0.5, w, h, &a, &b);
            // The start should be the first picture and the end the second (a few shut the screen at the very end).
            let (es, ee) = (mean_err(&start, &a), mean_err(&end, &b));
            assert!(es < 12.0, "{k}: start is {es} away from the first picture");
            assert!(ee < 12.0, "{k}: end is {ee} away from the second picture");
            // Halfway should differ from both, except those that cut at the half (still different from one of them).
            assert!(mean_err(&mid, &a) > 0.5 || mean_err(&mid, &b) > 0.5, "{k}: the middle looks like nothing happened");
        }
    }

    fn at(o: &[u8], w: usize, x: usize, y: usize) -> [u8; 3] {
        let i = (y * w + x) * 4;
        [o[i], o[i + 1], o[i + 2]]
    }

    #[test]
    fn a_morph_cut_follows_the_movement_better_than_a_dissolve() {
        let (w, h) = (960, 540);
        let a = pic(w, h, false);
        // The second picture is the first moved 4 pixels to the right.
        let mut b = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let sx = x.saturating_sub(4);
                b[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&a[(y * w + sx) * 4..(y * w + sx) * 4 + 4]);
            }
        }
        let want = {
            let mut m = vec![0u8; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    let sx = x.saturating_sub(2);
                    m[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&a[(y * w + sx) * 4..(y * w + sx) * 4 + 4]);
                }
            }
            m
        };
        let morph = render("jump_cut_smoother", 0.5, w, h, &a, &b);
        let mut dissolve = vec![];
        crate::transitions::blend("cross_dissolve", 0.5, &a, &b, w, h, &|_: &str| 0.0, &mut dissolve);
        assert!(mean_err(&morph, &want) < mean_err(&dissolve, &want) * 0.7, "morph {} dissolve {}", mean_err(&morph, &want), mean_err(&dissolve, &want));
    }

    #[test]
    fn the_typewriter_fills_the_top_lines_first() {
        let (w, h) = (96, 54);
        let (a, b) = (pic(w, h, false), pic(w, h, true));
        let o = render("typewriter", 0.5, w, h, &a, &b);
        assert_eq!(at(&o, w, 80, 2), at(&b, w, 80, 2));
        assert_eq!(at(&o, w, 80, 50), at(&a, w, 80, 50));
    }

    #[test]
    fn a_page_peel_leaves_the_far_side_flat_and_shows_the_next_picture_behind() {
        let (w, h) = (96, 54);
        let (a, b) = (pic(w, h, false), pic(w, h, true));
        let o = render("page_peel", 0.5, w, h, &a, &b);
        assert_eq!(at(&o, w, 3, 20), at(&a, w, 3, 20), "the untouched side is flat");
        let (bx, by) = (w - 3, 20);
        assert_eq!(at(&o, w, bx, by).iter().map(|c| *c as i32).sum::<i32>() / 3 > 0, true);
        let ob = at(&o, w, bx, by);
        let want = at(&b, w, bx, by);
        assert!((0..3).all(|c| (ob[c] as i32 - want[c] as i32).abs() < 120), "{ob:?} vs {want:?}");
    }

    #[test]
    fn a_tv_shuts_to_a_line_in_the_middle_and_the_first_picture_is_gone() {
        let (w, h) = (96, 54);
        let (a, b) = (pic(w, h, false), pic(w, h, true));
        let o = render("tv_switch", 0.5, w, h, &a, &b);
        // Nearly everything is black at the turn-over; only the dot or line is lit.
        let lit = o.chunks_exact(4).filter(|q| q[0] > 40 || q[1] > 40 || q[2] > 40).count();
        assert!(lit < w * h / 20, "{lit}");
    }

    #[test]
    fn a_cube_shows_both_pictures_on_two_faces_at_the_half() {
        let (w, h) = (96, 54);
        let (a, b) = (pic(w, h, false), pic(w, h, true));
        let o = render("cube_spin", 0.5, w, h, &a, &b);
        let ca = at(&a, w, 10, 27);
        let (left, right) = (at(&o, w, 20, 27), at(&o, w, 80, 27));
        let near = |x: [u8; 3], y: [u8; 3]| (0..3).map(|c| (x[c] as i32 - y[c] as i32).abs()).sum::<i32>() < 200;
        let _ = ca;
        assert!(near(left, at(&a, w, 60, 27)) || near(left, at(&a, w, 40, 27)) || near(left, at(&a, w, 80, 27)), "left looks like the first picture");
        assert!(near(right, at(&b, w, 40, 27)) || near(right, at(&b, w, 10, 27)) || near(right, at(&b, w, 70, 27)), "right looks like the second picture");
    }

    /// Pictures for looking at: `cargo test -p lara-render dump_sheet -- --ignored`, then look at the raw file.
    #[test]
    #[ignore]
    fn dump_sheet() {
        let (w, h) = (320usize, 180usize);
        let (a, b) = (pic(w, h, false), pic(w, h, true));
        let dir = std::env::var("LARA_SHEET").unwrap_or_else(|_| ".".into());
        for k in KINDS.split_whitespace() {
            for (n, p) in [0.3f32, 0.6].iter().enumerate() {
                let out = render(k, *p, w, h, &a, &b);
                std::fs::write(format!("{dir}/tr_{k}_{n}.rgba"), out).unwrap();
            }
        }
    }
}
