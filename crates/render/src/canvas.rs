/// One picture to draw: a video frame, a still or a piece of text.
pub struct Layer<'a> {
    /// Red, green, blue, alpha for each pixel, row by row.
    pub pixels: &'a [u8],
    pub w: u32,
    pub h: u32,
    /// Where its centre goes on the canvas, in pixels.
    pub cx: f32,
    pub cy: f32,
    /// Drawn size divided by its own size.
    pub sx: f32,
    pub sy: f32,
    /// Degrees, clockwise.
    pub rotation: f32,
    /// 0 to 1.
    pub opacity: f32,
    /// True when no pixel is see-through, which lets it be copied instead of blended.
    pub opaque: bool,
}

/// The frame being built. Starts black.
pub struct Canvas {
    pub w: u32,
    pub h: u32,
    pub pixels: Vec<u8>,
}

impl Default for Canvas {
    fn default() -> Canvas {
        Canvas { w: 0, h: 0, pixels: vec![] }
    }
}

impl Canvas {
    /// A canvas with nothing on it: every pixel see-through.
    pub fn transparent(w: u32, h: u32) -> Canvas {
        Canvas { w, h, pixels: vec![0; (w * h * 4) as usize] }
    }

    pub fn new(w: u32, h: u32) -> Canvas {
        let mut c = Canvas { w, h, pixels: vec![0; (w * h * 4) as usize] };
        c.clear();
        c
    }

    pub fn clear(&mut self) {
        for px in self.pixels.chunks_exact_mut(4) {
            px.copy_from_slice(&[0, 0, 0, 255]);
        }
    }

    pub fn draw(&mut self, l: &Layer) {
        if l.opacity <= 0.0 || l.w == 0 || l.h == 0 || l.pixels.len() < (l.w * l.h * 4) as usize {
            return;
        }
        let left = l.cx - l.w as f32 / 2.0;
        let top = l.cy - l.h as f32 / 2.0;
        let straight = l.rotation.rem_euclid(360.0) == 0.0 && l.sx == 1.0 && l.sy == 1.0;
        if straight && (left - left.round()).abs() < 0.01 && (top - top.round()).abs() < 0.01 {
            self.draw_straight(l, left.round() as i64, top.round() as i64);
        } else {
            self.draw_turned(l);
        }
    }

    /// Same size, no turn, whole-pixel position: rows are copied or blended directly.
    fn draw_straight(&mut self, l: &Layer, left: i64, top: i64) {
        let x0 = left.max(0);
        let x1 = (left + l.w as i64).min(self.w as i64);
        let y0 = top.max(0);
        let y1 = (top + l.h as i64).min(self.h as i64);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let alpha = (l.opacity.min(1.0) * 256.0) as u32;
        let n = (x1 - x0) as usize * 4;
        for y in y0..y1 {
            let s = (((y - top) * l.w as i64 + (x0 - left)) * 4) as usize;
            let d = ((y * self.w as i64 + x0) * 4) as usize;
            let src = &l.pixels[s..s + n];
            let dst = &mut self.pixels[d..d + n];
            if l.opaque && alpha >= 256 {
                dst.copy_from_slice(src);
            } else {
                for (sp, dp) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                    blend(dp, sp[0] as u32, sp[1] as u32, sp[2] as u32, (sp[3] as u32 * alpha) >> 8);
                }
            }
        }
    }

    /// Any size and turn: each canvas pixel looks up where it falls in the layer.
    fn draw_turned(&mut self, l: &Layer) {
        let (sin, cos) = l.rotation.to_radians().sin_cos();
        let hw = l.w as f32 * l.sx.abs() / 2.0;
        let hh = l.h as f32 * l.sy.abs() / 2.0;
        let ex = (hw * cos).abs() + (hh * sin).abs();
        let ey = (hw * sin).abs() + (hh * cos).abs();
        let x0 = (l.cx - ex).floor().max(0.0) as i64;
        let x1 = ((l.cx + ex).ceil() as i64).min(self.w as i64);
        let y0 = (l.cy - ey).floor().max(0.0) as i64;
        let y1 = ((l.cy + ey).ceil() as i64).min(self.h as i64);
        if x0 >= x1 || y0 >= y1 || l.sx == 0.0 || l.sy == 0.0 {
            return;
        }
        let alpha = (l.opacity.min(1.0) * 256.0) as u32;
        let (lw, lh) = (l.w as f32, l.h as f32);
        let (max_x, max_y) = (l.w as usize - 1, l.h as usize - 1);
        let stride = l.w as usize * 4;
        // Moving one pixel right on the canvas moves this far in the layer.
        let (ux, vx) = (cos / l.sx, -sin / l.sy);
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - l.cy;
            let dx = x0 as f32 + 0.5 - l.cx;
            let mut u = (dx * cos + dy * sin) / l.sx + lw / 2.0;
            let mut v = (-dx * sin + dy * cos) / l.sy + lh / 2.0;
            let row = (y * self.w as i64 * 4) as usize;
            for x in x0..x1 {
                if u >= 0.0 && v >= 0.0 && u < lw && v < lh {
                    // Mix the four nearest layer pixels.
                    let fu = (u - 0.5).max(0.0);
                    let fv = (v - 0.5).max(0.0);
                    let (xa, ya) = (fu as usize, fv as usize);
                    let (xb, yb) = ((xa + 1).min(max_x), (ya + 1).min(max_y));
                    let tx = ((fu - xa as f32) * 256.0) as u32;
                    let ty = ((fv - ya as f32) * 256.0) as u32;
                    let p = |x: usize, y: usize| &l.pixels[y * stride + x * 4..y * stride + x * 4 + 4];
                    let (a, b, c, d) = (p(xa, ya), p(xb, ya), p(xa, yb), p(xb, yb));
                    let mix = |i: usize| {
                        let top = a[i] as u32 * (256 - tx) + b[i] as u32 * tx;
                        let bottom = c[i] as u32 * (256 - tx) + d[i] as u32 * tx;
                        ((top >> 8) * (256 - ty) + (bottom >> 8) * ty) >> 8
                    };
                    let sa = if l.opaque { 255 } else { mix(3) };
                    let di = row + x as usize * 4;
                    blend(&mut self.pixels[di..di + 4], mix(0), mix(1), mix(2), (sa * alpha) >> 8);
                }
                u += ux;
                v += vx;
            }
        }
    }
}

#[inline]
fn blend(dst: &mut [u8], r: u32, g: u32, b: u32, a: u32) {
    if a == 0 {
        return;
    }
    let a = a.min(255);
    if dst[3] == 255 {
        let k = 255 - a;
        dst[0] = ((r * a + dst[0] as u32 * k + 127) / 255) as u8;
        dst[1] = ((g * a + dst[1] as u32 * k + 127) / 255) as u8;
        dst[2] = ((b * a + dst[2] as u32 * k + 127) / 255) as u8;
        return;
    }
    // Laying something over a see-through pixel: the result is see-through by what is left.
    let (sa, da) = (a as f32 / 255.0, dst[3] as f32 / 255.0);
    let oa = sa + da * (1.0 - sa);
    let mix = |s: u32, d: u8| ((s as f32 * sa + d as f32 * da * (1.0 - sa)) / oa + 0.5) as u8;
    dst[0] = mix(r, dst[0]);
    dst[1] = mix(g, dst[1]);
    dst[2] = mix(b, dst[2]);
    dst[3] = (oa * 255.0 + 0.5) as u8;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        rgba.iter().copied().cycle().take((w * h * 4) as usize).collect()
    }
    fn at(c: &Canvas, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * c.w + x) * 4) as usize;
        [c.pixels[i], c.pixels[i + 1], c.pixels[i + 2]]
    }
    fn layer(pixels: &[u8], w: u32, h: u32) -> Layer<'_> {
        Layer { pixels, w, h, cx: 50.0, cy: 50.0, sx: 1.0, sy: 1.0, rotation: 0.0, opacity: 1.0, opaque: true }
    }

    #[test]
    fn a_full_frame_covers_the_canvas() {
        let red = solid(100, 100, [255, 0, 0, 255]);
        let mut c = Canvas::new(100, 100);
        c.draw(&layer(&red, 100, 100));
        assert_eq!(at(&c, 0, 0), [255, 0, 0]);
        assert_eq!(at(&c, 99, 99), [255, 0, 0]);
    }

    #[test]
    fn half_opacity_mixes_with_what_is_below() {
        let white = solid(100, 100, [255, 255, 255, 255]);
        let mut c = Canvas::new(100, 100);
        c.draw(&Layer { opacity: 0.5, ..layer(&white, 100, 100) });
        let [r, _, _] = at(&c, 50, 50);
        assert!((126..=129).contains(&r), "got {r}");
    }

    #[test]
    fn scaling_and_turning_put_pixels_where_expected() {
        let green = solid(40, 20, [0, 255, 0, 255]);
        let mut c = Canvas::new(100, 100);
        // Half size: 20 x 10 around the middle.
        c.draw(&Layer { sx: 0.5, sy: 0.5, ..layer(&green, 40, 20) });
        assert_eq!(at(&c, 50, 50), [0, 255, 0]);
        assert_eq!(at(&c, 41, 50), [0, 255, 0]);
        assert_eq!(at(&c, 38, 50), [0, 0, 0]);
        assert_eq!(at(&c, 50, 57), [0, 0, 0]);
        // A quarter turn makes the wide layer tall.
        let mut c = Canvas::new(100, 100);
        c.draw(&Layer { rotation: 90.0, ..layer(&green, 40, 20) });
        assert_eq!(at(&c, 50, 32), [0, 255, 0]);
        assert_eq!(at(&c, 32, 50), [0, 0, 0]);
    }

    #[test]
    fn layers_hanging_off_the_edge_do_not_crash() {
        let blue = solid(60, 60, [0, 0, 255, 255]);
        let mut c = Canvas::new(100, 100);
        c.draw(&Layer { cx: -10.0, cy: 110.0, ..layer(&blue, 60, 60) });
        c.draw(&Layer { cx: 95.5, cy: 3.25, rotation: 33.0, sx: 2.5, sy: 0.7, ..layer(&blue, 60, 60) });
        assert_eq!(at(&c, 5, 95), [0, 0, 255]);
    }
}
