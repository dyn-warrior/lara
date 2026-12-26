//! Change-overs of the kind short-form editors offer: zoom-spin, shake with a flash, film burn, swirl,
//! a colour-split slide and a heart opening. Lara's own code; each starts exactly on the first picture and
//! lands exactly on the second.

use crate::transitions::{hash, mixc, paint, smooth, Buf, Px, P};
use std::f32::consts::PI;

fn clamp_smp(b: &Buf, x: f32, y: f32) -> Px {
    b.smp(x.clamp(0.5, b.w as f32 - 0.5), y.clamp(0.5, b.h as f32 - 0.5))
}

/// Read a picture through a camera turned by `turn`, zoomed by `zoom`, moved by (dx, dy).
fn cam(b: &Buf, x: f32, y: f32, zoom: f32, turn: f32, dx: f32, dy: f32) -> Px {
    let (cx, cy) = (b.w as f32 / 2.0, b.h as f32 / 2.0);
    let (ux, uy) = ((x - cx - dx) / zoom, (y - cy - dy) / zoom);
    let (s, c) = (turn.sin(), turn.cos());
    clamp_smp(b, ux * c + uy * s + cx, -ux * s + uy * c + cy)
}

pub(crate) fn blend(kind: &str, p: f32, a: &Buf, b: &Buf, w: usize, h: usize, par: P, out: &mut Vec<u8>) -> bool {
    let (wf, hf) = (w as f32, h as f32);
    let (cx, cy) = (wf / 2.0, hf / 2.0);
    match kind {
        "zoom_spin" => {
            // Out of the first picture: zoom in and turn faster and faster; into the second: the reverse.
            let turns = par("turns") as f32 * 2.0 * PI;
            let e = if p < 0.5 { (p * 2.0).powi(3) } else { (1.0 - (p - 0.5) * 2.0).powi(3) };
            let zoom = 1.0 + e * par("zoom") as f32 / 100.0 * 3.0;
            let turn = if p < 0.5 { e * turns * 0.5 } else { -e * turns * 0.5 };
            let blur_taps = (e * 6.0) as i32;
            paint(w, h, out, |x, y| {
                let src = if p < 0.5 { a } else { b };
                let mut acc = [0.0f32; 4];
                let n = (blur_taps * 2 + 1) as f32;
                for k in -blur_taps..=blur_taps {
                    let t = turn + k as f32 * 0.01 * e;
                    let q = cam(src, x, y, zoom, t, 0.0, 0.0);
                    for c in 0..4 {
                        acc[c] += q[c] / n;
                    }
                }
                acc
            });
        }
        "shake_flash" => {
            let amp = par("strength") as f32 / 100.0 * wf * 0.04;
            let bump = (PI * p).sin();
            let s = (p * 40.0) as u32;
            let (dx, dy) = ((hash(s, 1) - 0.5) * 2.0 * amp * bump, (hash(s, 2) - 0.5) * 2.0 * amp * bump);
            let flash = (-((p - 0.5) / 0.08).powi(2)).exp() * par("flash") as f32 / 100.0;
            paint(w, h, out, |x, y| {
                let src = if p < 0.5 { a } else { b };
                let q = cam(src, x, y, 1.0 + 0.08 * bump, 0.0, dx, dy);
                mixc(q, [1.0, 1.0, 1.0, q[3]], flash)
            });
        }
        "burn_cut" => {
            // Burning film grows to cover the picture, and burns away to show the next.
            let scale = wf / 4.0;
            let cover = (PI * p).sin().powi(3);
            paint(w, h, out, |x, y| {
                let n = crate::effects2::fbm(x / scale + p * 2.0, y / scale - p, 4, 9) * 0.5 + 0.5;
                let t0 = 0.8 - cover * 0.55;
                let heat = smooth(t0, t0 + 0.3, n);
                let src = if p < 0.5 { a.at(x, y) } else { b.at(x, y) };
                let col = if heat < 0.5 { [heat * 2.0, heat * 0.7, heat * 0.15] } else { [1.0, 0.35 + (heat - 0.5) * 0.9, 0.08 + (heat - 0.5) * 0.8] };
                let k = heat * 0.95;
                [src[0] + (col[0] - src[0]) * k, src[1] + (col[1] - src[1]) * k, src[2] + (col[2] - src[2]) * k, src[3]]
            });
        }
        "swirl" => {
            let amount = par("amount") as f32 / 100.0 * 3.0 * PI;
            let bump = (PI * p).sin();
            let r0 = cx.hypot(cy);
            paint(w, h, out, |x, y| {
                let (dx, dy) = (x - cx, y - cy);
                let r = dx.hypot(dy) / r0;
                let ang = amount * bump * (1.0 - r).max(0.0).powi(2);
                let (s, c) = (ang.sin(), ang.cos());
                let (sx, sy) = (dx * c - dy * s + cx, dx * s + dy * c + cy);
                mixc(clamp_smp(a, sx, sy), clamp_smp(b, sx, sy), smooth(0.35, 0.65, p))
            });
        }
        "rgb_slide" => {
            // Slide the next picture in from the side, the colours arriving one after the other.
            let from_left = par("from_left") > 0.5;
            let lag = par("split") as f32 / 100.0 * 0.05;
            let ease = |q: f32| (q.clamp(0.0, 1.0) * PI / 2.0).sin();
            paint(w, h, out, |x, y| {
                let ch = |c: usize, q: f32| {
                    let off = ease(q) * wf;
                    if from_left {
                        if x < off { clamp_smp(b, x + wf - off, y)[c] } else { clamp_smp(a, x - off, y)[c] }
                    } else if x >= wf - off {
                        clamp_smp(b, x - (wf - off), y)[c]
                    } else {
                        clamp_smp(a, x + off, y)[c]
                    }
                };
                let q = |k: f32| ((p - lag * k) / (1.0 - lag * 2.0)).clamp(0.0, 1.0);
                [ch(0, q(2.0)), ch(1, q(1.0)), ch(2, q(0.0)), 1.0]
            });
        }
        "heart_iris" => {
            let soft = (par("softness") as f32 / 100.0).max(0.002) * 0.3;
            let size = p * p * 2.6;
            paint(w, h, out, |x, y| {
                let (u, v) = ((x - cx) / (hf * 0.5) / size.max(1e-4), -(y - cy) / (hf * 0.5) / size.max(1e-4) + 0.3);
                let q = u * u + v * v - 1.0;
                let inside = q * q * q - u * u * v * v * v;
                let m = if p >= 1.0 { 1.0 } else { 1.0 - smooth(-soft, soft, inside) };
                mixc(a.at(x, y), b.at(x, y), m)
            });
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    const W: usize = 48;
    const H: usize = 32;

    fn run(kind: &str, p: f32) -> Vec<u8> {
        let a: Vec<u8> = [200u8, 30, 30, 255].iter().copied().cycle().take(W * H * 4).collect();
        let b: Vec<u8> = [30u8, 30, 200, 255].iter().copied().cycle().take(W * H * 4).collect();
        let d = lara_core::effects::find_transition(kind).unwrap_or_else(|| panic!("{kind} in catalogue")).0;
        let par = |n: &str| d.params.iter().find(|q| q.name == n).map(|q| q.default).unwrap_or(0.0);
        let mut out = vec![0u8; W * H * 4];
        crate::transitions::blend(kind, p, &a, &b, W, H, &par, &mut out);
        out
    }

    #[test]
    fn style_changeovers_start_on_the_first_picture_and_land_on_the_second() {
        for k in ["zoom_spin", "shake_flash", "burn_cut", "swirl", "rgb_slide", "heart_iris"] {
            let (s, e, mid) = (run(k, 0.0), run(k, 1.0), run(k, 0.5));
            let red = |px: &[u8]| px.chunks_exact(4).filter(|q| q[0] > 150 && q[2] < 80).count();
            let blue = |px: &[u8]| px.chunks_exact(4).filter(|q| q[2] > 150 && q[0] < 80).count();
            assert_eq!(red(&s), W * H, "{k} starts on the first picture");
            assert_eq!(blue(&e), W * H, "{k} ends on the second picture");
            assert!(red(&mid) < W * H || blue(&mid) > 0 || mid != s, "{k} changes in the middle");
        }
    }
}
