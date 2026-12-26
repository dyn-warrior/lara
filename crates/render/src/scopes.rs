//! Scopes: ways of looking at a picture's colour as numbers rather than as a picture.

/// Everything the scopes show, worked out once.
pub struct Scopes {
    /// Number of columns across the waveform.
    pub columns: usize,
    /// Four planes (red, green, blue, brightness) of `columns` x 256, brightest row first. Values 0 to 255.
    pub wave: Vec<u8>,
    /// How many pixels have each level, for red, green, blue and brightness.
    pub hist: [[u32; 256]; 4],
    /// Colour density by blue difference (across) and red difference (up), 128 x 128.
    pub vec_yuv: Vec<u8>,
    /// Colour density by hue (angle) and strength (distance from the middle), 128 x 128.
    pub vec_hls: Vec<u8>,
    pub pixels: usize,
}

const V: usize = 128;

fn norm(counts: &[u32]) -> Vec<u8> {
    let max = counts.iter().copied().max().unwrap_or(0).max(1) as f32;
    // Log scale, so a few rare colours still show next to a big flat area.
    counts.iter().map(|c| if *c == 0 { 0 } else { ((1.0 + *c as f32).ln() / (1.0 + max).ln() * 255.0).ceil().min(255.0) as u8 }).collect()
}

pub fn compute(px: &[u8], w: usize, h: usize, columns: usize) -> Scopes {
    let columns = columns.clamp(1, w.max(1));
    let mut wave = vec![0u32; columns * 256 * 4];
    let mut hist = [[0u32; 256]; 4];
    let mut yuv = vec![0u32; V * V];
    let mut hls = vec![0u32; V * V];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let (r, g, b) = (px[i], px[i + 1], px[i + 2]);
            let l = (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32).round().min(255.0) as usize;
            let col = x * columns / w;
            for (plane, v) in [r as usize, g as usize, b as usize, l].into_iter().enumerate() {
                wave[(plane * 256 + (255 - v)) * columns + col] += 1;
                hist[plane][v] += 1;
            }
            let (rf, gf, bf) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
            let yv = 0.2126 * rf + 0.7152 * gf + 0.0722 * bf;
            let (cb, cr) = ((bf - yv) / 1.8556, (rf - yv) / 1.5748); // each from -0.5 to 0.5
            let (cx, cy) = (((cb + 0.5) * (V - 1) as f32).round() as usize, ((0.5 - cr) * (V - 1) as f32).round() as usize);
            yuv[cy.min(V - 1) * V + cx.min(V - 1)] += 1;
            let (mx, mn) = (rf.max(gf).max(bf), rf.min(gf).min(bf));
            let d = mx - mn;
            if d > 0.004 {
                let hue = if mx == rf { ((gf - bf) / d).rem_euclid(6.0) } else if mx == gf { (bf - rf) / d + 2.0 } else { (rf - gf) / d + 4.0 } * 60.0f32;
                let (a, s) = (hue.to_radians(), (d / mx.max(1e-6)).min(1.0));
                let (hx, hy) = ((0.5 + a.cos() * s * 0.5) * (V - 1) as f32, (0.5 - a.sin() * s * 0.5) * (V - 1) as f32);
                hls[hy.round() as usize % V * V + hx.round() as usize % V] += 1;
            }
        }
    }
    // Each waveform plane is scaled on its own.
    let mut out = Vec::with_capacity(wave.len());
    for p in 0..4 {
        out.extend(norm(&wave[p * 256 * columns..(p + 1) * 256 * columns]));
    }
    Scopes { columns, wave: out, hist, vec_yuv: norm(&yuv), vec_hls: norm(&hls), pixels: w * h }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_grey_picture_is_one_line_one_spike_and_one_dot() {
        let px: Vec<u8> = [100u8, 100, 100, 255].iter().copied().cycle().take(32 * 16 * 4).collect();
        let s = compute(&px, 32, 16, 8);
        // Waveform: every column has its brightness at level 100 and nowhere else.
        let luma_plane = &s.wave[3 * 256 * 8..];
        for col in 0..8 {
            assert!(luma_plane[(255 - 100) * 8 + col] > 0);
            assert_eq!(luma_plane[(255 - 200) * 8 + col], 0);
        }
        assert_eq!(s.hist[0][100], 32 * 16);
        assert_eq!(s.hist[3][100], 32 * 16);
        // A neutral colour sits at the middle of the colour-difference scope.
        assert!(s.vec_yuv[(V / 2 - 1) * V + V / 2 - 1] > 0 || s.vec_yuv[(V / 2) * V + V / 2] > 0);
    }

    #[test]
    fn red_shows_up_in_the_right_channel_and_direction() {
        let px: Vec<u8> = [220u8, 20, 20, 255].iter().copied().cycle().take(16 * 16 * 4).collect();
        let s = compute(&px, 16, 16, 4);
        assert_eq!(s.hist[0][220], 256);
        assert_eq!(s.hist[1][20], 256);
        // Red pushes the colour-difference dot upward (towards red) and the hue dot to the right.
        let (mut row, mut col) = (0, 0);
        for (i, v) in s.vec_yuv.iter().enumerate() {
            if *v > 0 {
                (row, col) = (i / V, i % V);
            }
        }
        assert!(row < V / 2 && col < V / 2 + 8, "{row} {col}");
    }
}
