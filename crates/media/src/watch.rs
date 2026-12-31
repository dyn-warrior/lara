//! Watching footage: how the camera moved (for steadying a shot) and where the busiest part of the picture is (for following the action).
//! The footage is looked at small and in grey, and compared picture to picture. Nothing here recognises faces or objects.

use crate::ffmpeg::FrameReader;

/// The video is looked at this wide.
const LOOK_W: u32 = 192;

fn grey(px: &[u8]) -> Vec<u8> {
    px.chunks_exact(4).map(|p| ((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8) as u8).collect()
}

/// How far the content of `a` moved to get to `b`, in pixels: the shift (dx, dy) for which `b(x + dx, y + dy)` looks most like `a(x, y)`.
/// Looks at the middle of the picture and tries whole-pixel shifts up to `reach`, then refines between pixels.
pub fn global_shift(a: &[u8], b: &[u8], w: usize, h: usize, reach: i32) -> (f32, f32) {
    let (mx, my) = ((w as f32 * 0.12) as i32 + reach, (h as f32 * 0.12) as i32 + reach);
    let (x0, x1, y0, y1) = (mx, w as i32 - mx, my, h as i32 - my);
    if x1 - x0 < 8 || y1 - y0 < 8 {
        return (0.0, 0.0);
    }
    let n = (2 * reach + 1) as usize;
    let mut costs = vec![0f32; n * n];
    for dy in -reach..=reach {
        for dx in -reach..=reach {
            let mut sad = 0u32;
            let mut y = y0;
            while y < y1 {
                let mut x = x0;
                while x < x1 {
                    let (i, j) = ((y as usize) * w + x as usize, ((y + dy) as usize) * w + (x + dx) as usize);
                    sad += (a[i] as i32 - b[j] as i32).unsigned_abs();
                    x += 1;
                }
                y += 1;
            }
            // A small pull toward no movement keeps flat, featureless pictures still.
            costs[((dy + reach) as usize) * n + (dx + reach) as usize] = sad as f32 + (dx.abs() + dy.abs()) as f32 * 0.5;
        }
    }
    let (mut best, mut bi) = (f32::MAX, 0usize);
    for (i, c) in costs.iter().enumerate() {
        if *c < best {
            best = *c;
            bi = i;
        }
    }
    let (bx, by) = ((bi % n) as i32, (bi / n) as i32);
    // A parabola through the cost either side of the best, for movement between pixels.
    let sub = |m: f32, c: f32, p: f32| -> f32 {
        let d = m - 2.0 * c + p;
        if d.abs() < 1e-3 { 0.0 } else { ((m - p) / (2.0 * d)).clamp(-0.5, 0.5) }
    };
    let at = |x: i32, y: i32| costs[(y as usize) * n + x as usize];
    let fx = if bx > 0 && bx < n as i32 - 1 { sub(at(bx - 1, by), at(bx, by), at(bx + 1, by)) } else { 0.0 };
    let fy = if by > 0 && by < n as i32 - 1 { sub(at(bx, by - 1), at(bx, by), at(bx, by + 1)) } else { 0.0 };
    ((bx - reach) as f32 + fx, (by - reach) as f32 + fy)
}

/// Where the busiest part of a picture is, as fractions of its width and height, from the edges in it and what changed since `prev`.
pub fn busy_centre(cur: &[u8], prev: Option<&[u8]>, w: usize, h: usize) -> Option<(f32, f32)> {
    let mut score = vec![0f32; w * h];
    let mut top = 0f32;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            let g = (cur[i + 1] as f32 - cur[i - 1] as f32).abs() + (cur[i + w] as f32 - cur[i - w] as f32).abs();
            let m = prev.map_or(0.0, |p| (cur[i] as f32 - p[i] as f32).abs());
            let s = g * 0.5 + m * 2.0;
            score[i] = s;
            top = top.max(s);
        }
    }
    if top < 8.0 {
        return None;
    }
    let thr = top * 0.35;
    let (mut sx, mut sy, mut sw) = (0f64, 0f64, 0f64);
    for y in 0..h {
        for x in 0..w {
            let s = score[y * w + x];
            if s > thr {
                let k = (s * s) as f64;
                sx += (x as f64 + 0.5) * k;
                sy += (y as f64 + 0.5) * k;
                sw += k;
            }
        }
    }
    if sw <= 0.0 {
        return None;
    }
    Some(((sx / sw / w as f64) as f32, (sy / sw / h as f64) as f32))
}

fn size_for(aspect: f64) -> (u32, u32) {
    (LOOK_W, ((LOOK_W as f64 / aspect.max(0.1)).round() as u32).max(16))
}

/// How the picture moved, from `from` to `to` seconds of a file: x, y pairs, one pair for each of `rate` samples a second. The values add up the
/// movement from the first sample, as fractions of the picture's width (down is counted in widths too). Returns (rate, values).
pub fn camera_path(path: &str, file_fps: f64, aspect: f64, from: f64, to: f64) -> Result<(f64, Vec<f32>), String> {
    let rate = file_fps.clamp(1.0, 30.0).round();
    let (w, h) = size_for(aspect);
    let mut reader = FrameReader::new(path, w, h, file_fps);
    let count = (((to - from) * rate).floor() as usize + 1).clamp(2, 60 * 60 * 30);
    let reach = (w as i32 / 16).max(4);
    let mut prev: Option<Vec<u8>> = None;
    let (mut cx, mut cy) = (0f32, 0f32);
    let mut out = Vec::with_capacity(count * 2);
    for i in 0..count {
        let t = from + i as f64 / rate;
        let g = grey(reader.frame_at(t));
        if let Some(p) = &prev {
            let (dx, dy) = global_shift(p, &g, w as usize, h as usize, reach);
            cx += dx / w as f32;
            cy += dy / w as f32;
        }
        out.push(cx);
        out.push(cy);
        prev = Some(g);
    }
    Ok((rate, out))
}

/// Where the action is, from `from` to `to` seconds of a file: x, y pairs (fractions of the picture), five samples a second. Returns (rate, values).
pub fn subject_path(path: &str, file_fps: f64, aspect: f64, from: f64, to: f64) -> Result<(f64, Vec<f32>), String> {
    let rate = 5.0;
    let (w, h) = size_for(aspect);
    let mut reader = FrameReader::new(path, w, h, file_fps);
    let count = (((to - from) * rate).floor() as usize + 1).clamp(2, 60 * 60 * 5);
    let mut prev: Option<Vec<u8>> = None;
    let mut last = (0.5f32, 0.5f32);
    let mut out = Vec::with_capacity(count * 2);
    for i in 0..count {
        let t = from + i as f64 / rate;
        let g = grey(reader.frame_at(t));
        if let Some(c) = busy_centre(&g, prev.as_deref(), w as usize, h as usize) {
            last = c;
        }
        out.push(last.0);
        out.push(last.1);
        prev = Some(g);
    }
    Ok((rate, out))
}

/// The pair at file time `t` from a track, between samples smoothly, held at the ends.
pub fn track_at(values: &[f32], start: f64, rate: f64, t: f64) -> (f32, f32) {
    let n = values.len() / 2;
    if n == 0 {
        return (0.0, 0.0);
    }
    let pos = ((t - start) * rate).clamp(0.0, (n - 1) as f64);
    let (i, f) = (pos.floor() as usize, (pos - pos.floor()) as f32);
    let j = (i + 1).min(n - 1);
    (values[i * 2] * (1.0 - f) + values[j * 2] * f, values[i * 2 + 1] * (1.0 - f) + values[j * 2 + 1] * f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffmpeg::tool;

    /// Smooth, varied "scenery": the same in every call, so shifted copies can be made.
    fn scene(w: usize, h: usize, ox: f32, oy: f32) -> Vec<u8> {
        let mut v = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                let (u, t) = (x as f32 + ox, y as f32 + oy);
                let s = (u * 0.21).sin() * 50.0 + (t * 0.17).cos() * 50.0 + ((u + t) * 0.09).sin() * 40.0 + ((u * 0.5 - t * 0.31).sin()) * 30.0;
                v[y * w + x] = (128.0 + s).clamp(0.0, 255.0) as u8;
            }
        }
        v
    }

    #[test]
    fn a_shifted_picture_is_measured_to_a_fraction_of_a_pixel() {
        let (w, h) = (192usize, 108usize);
        let a = scene(w, h, 0.0, 0.0);
        // Content that moved right by 3 and down by 2 pixels: b(x + 3, y + 2) = a(x, y).
        let b = scene(w, h, -3.0, -2.0);
        let (dx, dy) = global_shift(&a, &b, w, h, 12);
        assert!((dx - 3.0).abs() < 0.3 && (dy - 2.0).abs() < 0.3, "{dx} {dy}");
        let c = scene(w, h, 1.5, -4.5);
        let (dx, dy) = global_shift(&a, &c, w, h, 12);
        assert!((dx + 1.5).abs() < 0.6 && (dy - 4.5).abs() < 0.6, "{dx} {dy}");
        let (zx, zy) = global_shift(&a, &a, w, h, 12);
        assert!(zx.abs() < 0.1 && zy.abs() < 0.1);
    }

    #[test]
    fn the_busy_part_is_where_things_move() {
        let (w, h) = (192usize, 108usize);
        let flat = vec![100u8; w * h];
        let mut blob = flat.clone();
        for y in 20..40 {
            for x in 140..170 {
                blob[y * w + x] = 230;
            }
        }
        let (cx, cy) = busy_centre(&blob, Some(&flat), w, h).unwrap();
        assert!(cx > 0.7 && cx < 0.9 && cy > 0.2 && cy < 0.4, "{cx} {cy}");
        assert!(busy_centre(&flat, Some(&flat), w, h).is_none());
    }

    #[test]
    fn track_values_are_read_between_samples() {
        let v = [0.0f32, 0.0, 1.0, 2.0, 2.0, 4.0];
        assert_eq!(track_at(&v, 10.0, 2.0, 10.25), (0.5, 1.0));
        assert_eq!(track_at(&v, 10.0, 2.0, 5.0), (0.0, 0.0));
        assert_eq!(track_at(&v, 10.0, 2.0, 99.0), (2.0, 4.0));
    }

    fn make(args: &[&str], out: &std::path::Path) -> bool {
        tool("ffmpeg").args(["-y", "-v", "error"]).args(args).arg(out).status().map(|s| s.success()).unwrap_or(false)
    }

    #[test]
    fn a_real_shaky_clip_is_followed() {
        let d = std::env::temp_dir().join("lara_watch");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("shaky.mp4");
        // A steady test pattern seen through a window that sways sideways: the content moves by -(sway).
        let still = d.join("still.png");
        if !make(&["-f", "lavfi", "-i", "testsrc2=s=640x360:r=30", "-frames:v", "1"], &still) {
            return;
        }
        let still_s = still.to_string_lossy().to_string();
        let ok = make(&["-loop", "1", "-framerate", "30", "-i", &still_s, "-t", "4", "-vf", "crop=560:300:'40+30*sin(2*PI*t*0.7)':30", "-pix_fmt", "yuv420p"], &f);
        if !ok {
            return;
        }
        let (rate, v) = camera_path(&f.to_string_lossy(), 30.0, 560.0 / 300.0, 0.0, 3.5).unwrap();
        assert_eq!(rate, 30.0);
        // The window's left edge is at 40 + 30 sin(...); content seen moves the opposite way. Compare the measured path with that.
        let n = v.len() / 2;
        let mut err = 0.0f32;
        let mut spread = (f32::MAX, f32::MIN);
        for i in 0..n {
            let t = i as f32 / 30.0;
            let sway = 30.0 * (2.0 * std::f32::consts::PI * t * 0.7).sin() - 0.0;
            // Measured in widths of the 560-pixel picture, the content has moved by -(sway - sway0) / 560, and sway0 = 0 at t = 0.
            let want = -sway / 560.0;
            err += (v[i * 2] - want).abs();
            spread.0 = spread.0.min(v[i * 2]);
            spread.1 = spread.1.max(v[i * 2]);
        }
        let mean_err = err / n as f32;
        eprintln!("path: {:?}", (0..n).step_by(15).map(|i| (v[i * 2], -30.0 * (2.0 * std::f32::consts::PI * (i as f32 / 30.0) * 0.7).sin() / 560.0)).collect::<Vec<_>>());
        assert!(spread.1 - spread.0 > 0.04, "the path should swing by about 0.1: {:?}", spread);
        assert!(mean_err < 0.02, "mean error {mean_err}");
        // Up and down hardly moves.
        let ymax = v.chunks_exact(2).map(|p| p[1].abs()).fold(0.0f32, f32::max);
        assert!(ymax < 0.05, "up and down drift {ymax}");
    }

    #[test]
    fn a_real_clip_with_a_moving_square_is_followed_to_the_right_side() {
        let d = std::env::temp_dir().join("lara_watch_square");
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("square.mp4");
        // A small bright square slides from the left to the right over a dark background.
        let ok = make(&["-f", "lavfi", "-i", "color=c=0x202020:s=320x180:r=30:d=4", "-f", "lavfi", "-i", "color=c=white:s=40x40:r=30:d=4",
            "-filter_complex", "[0:v][1:v]overlay=x='20+240*t/4':y=70", "-pix_fmt", "yuv420p"], &f);
        if !ok {
            return;
        }
        let (rate, v) = subject_path(&f.to_string_lossy(), 30.0, 320.0 / 180.0, 0.0, 3.8).unwrap();
        assert_eq!(rate, 5.0);
        let n = v.len() / 2;
        assert!(v[(n - 2) * 2] > v[2 * 2] + 0.3, "starts left, ends right: {:?}", &v);
        assert!(v.chunks_exact(2).skip(2).all(|p| (p[1] - 0.5).abs() < 0.2));
    }
}
