//! Following something in a video: where a patch of the first picture has moved to in each later picture.

use crate::ffmpeg::FrameReader;

/// The video is looked at this wide, whatever its size, so following is quick.
const WIDTH: usize = 320;
/// At most this many pictures are examined; the engine fills in between.
const MAX_STEPS: usize = 240;

fn grey(px: &[u8]) -> Vec<u8> {
    px.chunks_exact(4).map(|p| ((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8) as u8).collect()
}

/// Sum of differences between the patch and the picture with the patch moved to (x, y). None when it would hang outside.
fn cost(frame: &[u8], fw: usize, fh: usize, patch: &[u8], pw: usize, ph: usize, x: i64, y: i64, every: usize, best: u64) -> Option<u64> {
    if x < 0 || y < 0 || x as usize + pw > fw || y as usize + ph > fh {
        return None;
    }
    let mut sum = 0u64;
    for row in (0..ph).step_by(every) {
        let f = (y as usize + row) * fw + x as usize;
        let p = row * pw;
        for col in (0..pw).step_by(every) {
            sum += (frame[f + col] as i32 - patch[p + col] as i32).unsigned_abs() as u64;
        }
        if sum >= best {
            return Some(sum);
        }
    }
    Some(sum)
}

/// Follow the part of the picture inside `bbox` (x0, y0, x1, y1 as fractions) of a file, from `from` to `to`
/// seconds. Returns (seconds in the file, moved across, moved down), the last two as fractions of the picture,
/// the first being (from, 0, 0).
pub fn follow(path: &str, file_fps: f64, aspect: f64, from: f64, to: f64, bbox: (f64, f64, f64, f64)) -> Result<Vec<[f64; 3]>, String> {
    if to - from < 2.0 / file_fps.max(1.0) {
        return Err("That stretch is too short to follow anything.".into());
    }
    let (w, h) = (WIDTH, ((WIDTH as f64 / aspect.max(0.1)).round() as usize).max(16));
    let (x0, y0) = (((bbox.0.clamp(0.0, 1.0)) * w as f64).floor() as usize, ((bbox.1.clamp(0.0, 1.0)) * h as f64).floor() as usize);
    let (x1, y1) = (((bbox.2.clamp(0.0, 1.0)) * w as f64).ceil() as usize, ((bbox.3.clamp(0.0, 1.0)) * h as f64).ceil() as usize);
    let (pw, ph) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
    if pw < 8 || ph < 8 {
        return Err("The mask is too small to follow. Make it cover a bigger part of the picture.".into());
    }
    let total = ((to - from) * file_fps).floor().max(1.0) as usize;
    let stride = total.div_ceil(MAX_STEPS).max(1);
    let mut reader = FrameReader::new(path, w as u32, h as u32, file_fps);
    let first = grey(reader.frame_at(from));
    let mut patch = vec![0u8; pw * ph];
    for r in 0..ph {
        patch[r * pw..(r + 1) * pw].copy_from_slice(&first[(y0 + r) * w + x0..(y0 + r) * w + x0 + pw]);
    }
    if patch.iter().all(|v| *v == patch[0]) {
        return Err("There is nothing to follow inside the mask: that part of the picture is one flat colour.".into());
    }
    let every = (pw.max(ph) / 40).max(1);
    let radius = 12 * stride.min(4) as i64 + 6;
    let (mut px, mut py) = (x0 as i64, y0 as i64);
    let mut out = vec![[from, 0.0, 0.0]];
    let mut k = stride;
    while k <= total {
        let t = from + k as f64 / file_fps;
        let frame = grey(reader.frame_at(t));
        let mut best = (u64::MAX, px, py);
        // A coarse look around where it was, then a close one around the best spot.
        for dy in (-radius..=radius).step_by(2) {
            for dx in (-radius..=radius).step_by(2) {
                if let Some(c) = cost(&frame, w, h, &patch, pw, ph, px + dx, py + dy, every, best.0) {
                    if c < best.0 {
                        best = (c, px + dx, py + dy);
                    }
                }
            }
        }
        let centre = (best.1, best.2);
        for dy in -1..=1 {
            for dx in -1..=1 {
                if let Some(c) = cost(&frame, w, h, &patch, pw, ph, centre.0 + dx, centre.1 + dy, every, best.0) {
                    if c < best.0 {
                        best = (c, centre.0 + dx, centre.1 + dy);
                    }
                }
            }
        }
        (px, py) = (best.1, best.2);
        out.push([t, (px - x0 as i64) as f64 / w as f64, (py - y0 as i64) as f64 / h as f64]);
        k += stride;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffmpeg;
    use lara_core::commands::masks::offset_at;
    use lara_core::Session;
    use serde_json::json;

    /// A 2 second video of a white square moving right at 60 pixels a second (of 320).
    fn moving_square(dir: &std::path::Path) -> Option<String> {
        let path = dir.join("square.mp4");
        let ok = ffmpeg::tool("ffmpeg")
            .args(["-y", "-v", "error", "-f", "lavfi", "-i", "color=c=0x202020:s=320x180:r=30:d=2", "-f", "lavfi", "-i", "color=c=white:s=40x40:r=30:d=2", "-filter_complex", "[0][1]overlay=x='20+t*60':y=60", "-pix_fmt", "yuv420p"])
            .arg(&path)
            .status()
            .ok()?
            .success();
        ok.then(|| path.to_string_lossy().to_string())
    }

    #[test]
    fn a_mask_follows_a_moving_square() {
        let dir = std::env::temp_dir().join("lara_track_test");
        std::fs::create_dir_all(&dir).unwrap();
        let Some(file) = moving_square(&dir) else { return };
        let mut s = Session::new("t");
        let media = s.run("media.add", &ffmpeg::probe(&file).unwrap()).unwrap()["media"].as_u64().unwrap();
        let clip = s.run("clip.add", &json!({"media": media, "at": 0.0})).unwrap()["clips"][0].as_u64().unwrap();
        // The square starts at x 20..60, y 60..100 of a 320 x 180 picture.
        s.run("mask.add", &json!({"clip": clip, "shape": "rectangle", "position": [40.0 / 320.0, 80.0 / 180.0], "size": [60.0 / 320.0, 60.0 / 180.0]})).unwrap();
        let p = crate::bridge::before(&s, &Default::default(), "mask.track", &json!({"clip": clip, "mask": 0})).unwrap();
        s.run("mask.track", &p).unwrap();
        let m = s.project.seq.clip(clip).unwrap().masks[0].clone();
        let (dx, dy) = offset_at(&m, lara_core::time::secs(1.0));
        assert!((dx - 60.0 / 320.0).abs() < 0.02, "moved across by {dx}, wanted {}", 60.0 / 320.0);
        assert!(dy.abs() < 0.02, "did not move down: {dy}");
        let (dx_end, _) = offset_at(&m, lara_core::time::secs(1.95));
        assert!(dx_end > dx + 0.1, "kept going: {dx_end}");
        // Something flat has nothing to follow, and a tiny mask is refused.
        assert!(follow(&file, 30.0, 320.0 / 180.0, 0.0, 1.0, (0.7, 0.7, 0.95, 0.95)).is_err());
        assert!(follow(&file, 30.0, 320.0 / 180.0, 0.0, 1.0, (0.1, 0.1, 0.11, 0.11)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
