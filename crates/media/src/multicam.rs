//! The camera grid: every camera of a multicam clip side by side, with the one on air marked.

use crate::ffmpeg::FrameReader;
use lara_core::model::{Clip, Id, Project};
use lara_core::multicam::McView;
use lara_core::time::{to_secs, Tick};
use lara_render::Font;
use std::collections::HashMap;

const GAP: usize = 6;

#[derive(Default)]
pub struct Grid {
    readers: HashMap<Id, ((u32, u32), FrameReader)>,
    font: Option<Option<Font>>,
}

/// Source-over a colour with coverage `a` (0 to 255) onto an opaque pixel.
fn put(px: &mut [u8], c: [u8; 3], a: u32) {
    for k in 0..3 {
        px[k] = ((c[k] as u32 * a + px[k] as u32 * (255 - a)) / 255) as u8;
    }
}

fn fill(img: &mut [u8], w: usize, x0: usize, y0: usize, x1: usize, y1: usize, c: [u8; 3], a: u32) {
    for y in y0..y1 {
        for x in x0..x1 {
            put(&mut img[(y * w + x) * 4..(y * w + x) * 4 + 4], c, a);
        }
    }
}

impl Grid {
    /// How wide each camera is drawn when the person did not say.
    pub fn auto_width(view: &McView, cameras: usize, playing: bool, scale: f64) -> u32 {
        let (cols, _, _) = view.shape(cameras);
        let base = if view.auto_quality { (960 / cols).clamp(160, 480) } else { 480 } as f64;
        ((if playing { base * scale } else { base }) as u32 & !1).max(80)
    }

    /// The grid at timeline time `t`: red, green, blue, alpha for each pixel, with its size.
    pub fn render(&mut self, project: &Project, clip: &Clip, view: &McView, t: Tick, cell_w: u32) -> Option<(Vec<u8>, u32, u32)> {
        let mc = clip.multicam.as_ref()?;
        let n = mc.angles.len();
        let (cols, rows, per) = view.shape(n);
        let page = view.page.min(view.pages(n) - 1);
        let (sw, sh) = (project.seq.width.max(1) as f64, project.seq.height.max(1) as f64);
        let cw = (cell_w as usize).max(40);
        let ch = ((cw as f64 * sh / sw) as usize).max(24) & !1;
        let (w, h) = (cols * cw + (cols + 1) * GAP, rows * ch + (rows + 1) * GAP);
        let mut img = vec![0u8; w * h * 4];
        for p in img.chunks_exact_mut(4) {
            p.copy_from_slice(&[22, 24, 28, 255]);
        }
        let font = self.font.get_or_insert_with(Font::system).as_ref();
        let at = clip.src_time(t.clamp(clip.start, (clip.end() - 1).max(clip.start)));
        let (on_video, on_audio) = (mc.video_at(at), mc.audio_at(at));
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by_key(|a| mc.camera_of(view, *a));
        for (slot, &k) in order.iter().skip(page * per).take(per).enumerate() {
            let (col, row) = (slot % cols, slot / cols);
            let (x0, y0) = (GAP + col * (cw + GAP), GAP + row * (ch + GAP));
            let angle = &mc.angles[k];
            let file_time = to_secs(at) - to_secs(angle.offset);
            let media = project.media(angle.media);
            let inside = media.map_or(false, |m| file_time >= 0.0 && file_time < to_secs(m.duration));
            if let (Some(m), true, true) = (media, inside, angle.enabled) {
                // Fit the picture inside the cell.
                let k = (cw as f64 / m.width.max(1) as f64).min(ch as f64 / m.height.max(1) as f64);
                let (fw, fh) = (((m.width as f64 * k) as u32 & !1).max(2), ((m.height as f64 * k) as u32 & !1).max(2));
                let fresh = self.readers.get(&m.id).map_or(true, |(s, _)| *s != (fw, fh));
                if fresh {
                    self.readers.insert(m.id, ((fw, fh), FrameReader::new(&m.path, fw, fh, m.fps.as_f64())));
                }
                let (_, reader) = self.readers.get_mut(&m.id).unwrap();
                let last = (to_secs(m.duration) - 1.0 / m.fps.as_f64()).max(0.0);
                let px = reader.frame_at(file_time.clamp(0.0, last));
                let (ox, oy) = (x0 + (cw - fw as usize) / 2, y0 + (ch - fh as usize) / 2);
                for y in 0..fh as usize {
                    let d = ((oy + y) * w + ox) * 4;
                    img[d..d + fw as usize * 4].copy_from_slice(&px[y * fw as usize * 4..(y + 1) * fw as usize * 4]);
                }
            } else {
                fill(&mut img, w, x0, y0, x0 + cw, y0 + ch, [10, 10, 12], 255);
            }
            // The camera on air has a red frame; the one heard has a green bar.
            if k == on_video {
                fill(&mut img, w, x0, y0, x0 + cw, y0 + 3, [255, 70, 60], 255);
                fill(&mut img, w, x0, y0 + ch - 3, x0 + cw, y0 + ch, [255, 70, 60], 255);
                fill(&mut img, w, x0, y0, x0 + 3, y0 + ch, [255, 70, 60], 255);
                fill(&mut img, w, x0 + cw - 3, y0, x0 + cw, y0 + ch, [255, 70, 60], 255);
            }
            if k == on_audio || mc.audio == "all" {
                fill(&mut img, w, x0 + 3, y0 + ch - 7, x0 + cw - 3, y0 + ch - 4, [80, 220, 120], 255);
            }
            // The label: camera number and name.
            if let Some(f) = font {
                let label = format!("{}  {}{}", mc.camera_of(view, k), angle.name, if !angle.enabled { " (off)" } else if !inside { " (not rolling)" } else { "" });
                let b = f.draw(&label, (ch as f32 * 0.11).clamp(11.0, 22.0), [255, 255, 255]);
                let (lw, lh) = ((b.w as usize).min(cw), (b.h as usize).min(ch));
                fill(&mut img, w, x0 + 4, y0 + 4, x0 + 4 + lw, y0 + 4 + lh, [0, 0, 0], 150);
                for y in 0..lh {
                    for x in 0..lw {
                        let a = b.pixels[(y * b.w as usize + x) * 4 + 3] as u32;
                        if a > 0 {
                            put(&mut img[((y0 + 4 + y) * w + x0 + 4 + x) * 4..][..4], [255, 255, 255], a);
                        }
                    }
                }
            }
        }
        Some((img, w as u32, h as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffmpeg;
    use crate::picture::Picture;
    use lara_core::time::secs;
    use lara_core::Session;
    use serde_json::{json, Value};

    fn make(dir: &std::path::Path, name: &str, colour: &str, seconds: u32) -> Option<String> {
        let path = dir.join(name);
        let ok = ffmpeg::tool("ffmpeg")
            .args(["-y", "-v", "error", "-f", "lavfi", "-i", &format!("color=c={colour}:s=320x180:r=30:d={seconds}"), "-f", "lavfi", "-i", &format!("sine=frequency=440:d={seconds}"), "-shortest", "-pix_fmt", "yuv420p"])
            .arg(&path)
            .status()
            .ok()?
            .success();
        ok.then(|| path.to_string_lossy().to_string())
    }

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.run(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    fn at(f: &[u8], w: usize, x: usize, y: usize) -> [u8; 3] {
        let i = (y * w + x) * 4;
        [f[i], f[i + 1], f[i + 2]]
    }

    #[test]
    fn a_multicam_clip_shows_the_camera_that_is_cut_to_and_the_grid_shows_them_all() {
        let dir = std::env::temp_dir().join("lara_mc_test");
        std::fs::create_dir_all(&dir).unwrap();
        let (Some(red), Some(blue)) = (make(&dir, "red.mp4", "red", 6), make(&dir, "blue.mp4", "blue", 6)) else { return };
        let mut s = Session::new("m");
        let ids: Vec<u64> = [&red, &blue].iter().map(|p| run(&mut s, "media.add", ffmpeg::probe(p).unwrap())["media"].as_u64().unwrap()).collect();
        let c = run(&mut s, "clip.create-multicam", json!({"items": ids, "at": 0.0}))["clip"].as_u64().unwrap();
        run(&mut s, "playhead.set", json!({"to": 3.0}));
        run(&mut s, "multicam.cut-to-camera", json!({"camera": 2}));
        let (w, h) = (320usize, 180usize);
        let mut pic = Picture::new(w as u32, h as u32);
        let before = pic.frame(&s.project, secs(1.0)).to_vec();
        let after = pic.frame(&s.project, secs(4.0)).to_vec();
        let (b, a) = (at(&before, w, 160, 90), at(&after, w, 160, 90));
        assert!(b[0] > 200 && b[2] < 60, "red before the cut: {b:?}");
        assert!(a[2] > 200 && a[0] < 60, "blue after the cut: {a:?}");

        // Sound comes from the camera on air: both files carry a tone, so the mix is not silent either side.
        let heard = lara_core::multicam::with_sound(&s.project).unwrap();
        assert_eq!(heard.seq.tracks.iter().filter(|t| t.name == "Multicam sound").count(), 2);

        // The grid: camera 1 on the left, camera 2 on the right; the one on air is framed in red.
        let clip = s.project.seq.clip(c).unwrap().clone();
        let mut grid = Grid::default();
        let (px, gw, gh) = grid.render(&s.project, &clip, &s.mc, secs(4.0), 160).unwrap();
        assert_eq!((gw as usize, gh > 0), (2 * 160 + 3 * GAP, true));
        let cell_h = (160.0 * 180.0 / 320.0) as usize & !1;
        let mid_y = GAP + cell_h / 2;
        let left = at(&px, gw as usize, GAP + 80, mid_y);
        let right = at(&px, gw as usize, GAP + 160 + GAP + 80, mid_y);
        assert!(left[0] > 180 && left[2] < 90, "left cell is the red camera: {left:?}");
        assert!(right[2] > 180 && right[0] < 90, "right cell is the blue camera: {right:?}");
        let frame_right = at(&px, gw as usize, GAP + 160 + GAP + 1, mid_y);
        assert_eq!(frame_right, [255, 70, 60], "the camera on air has a red frame");
        let frame_left = at(&px, gw as usize, GAP + 1, mid_y);
        assert_ne!(frame_left, [255, 70, 60]);
        // Playing draws smaller.
        let view = s.mc.clone();
        assert!(Grid::auto_width(&view, 2, true, 0.5) < Grid::auto_width(&view, 2, false, 0.5));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
