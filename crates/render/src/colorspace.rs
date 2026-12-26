//! Colour spaces: how stored numbers map to light, and how to move a picture between spaces.
//! Formulas are the published ones (ITU-R BT.709/2020/2100, SMPTE ST 2084, IEC 61966-2-1, and the
//! camera makers' log curves). Log spaces here carry only the curve; their primaries are treated as Rec. 709.

use crate::effects::Img;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Gamut {
    Bt709,
    Bt2020,
    P3D65,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Curve {
    Linear,
    Srgb,
    /// Plain power law, as used by displays (BT.1886).
    Gamma24,
    Pq,
    Hlg,
    SLog3,
    VLog,
    LogC3,
}

pub struct Space {
    pub id: &'static str,
    pub label: &'static str,
    pub gamut: Gamut,
    pub curve: Curve,
    pub hdr: bool,
    /// False when only the curve (not the camera's own primaries) is implemented.
    pub full: bool,
}

pub static SPACES: &[Space] = &[
    Space { id: "rec709", label: "Rec. 709", gamut: Gamut::Bt709, curve: Curve::Gamma24, hdr: false, full: true },
    Space { id: "srgb", label: "sRGB", gamut: Gamut::Bt709, curve: Curve::Srgb, hdr: false, full: true },
    Space { id: "rec2020", label: "Rec. 2020", gamut: Gamut::Bt2020, curve: Curve::Gamma24, hdr: false, full: true },
    Space { id: "p3d65", label: "P3 D65", gamut: Gamut::P3D65, curve: Curve::Gamma24, hdr: false, full: true },
    Space { id: "rec2100-pq", label: "Rec. 2100 PQ", gamut: Gamut::Bt2020, curve: Curve::Pq, hdr: true, full: true },
    Space { id: "rec2100-hlg", label: "Rec. 2100 HLG", gamut: Gamut::Bt2020, curve: Curve::Hlg, hdr: true, full: true },
    Space { id: "linear709", label: "Linear (Rec. 709 primaries)", gamut: Gamut::Bt709, curve: Curve::Linear, hdr: false, full: true },
    Space { id: "slog3", label: "S-Log3 (curve only)", gamut: Gamut::Bt709, curve: Curve::SLog3, hdr: true, full: false },
    Space { id: "vlog", label: "V-Log (curve only)", gamut: Gamut::Bt709, curve: Curve::VLog, hdr: true, full: false },
    Space { id: "logc3", label: "LogC3 EI800 (curve only)", gamut: Gamut::Bt709, curve: Curve::LogC3, hdr: true, full: false },
];

pub fn find(id: &str) -> Option<&'static Space> {
    SPACES.iter().find(|s| s.id == id)
}

/// Stored value (0 to 1) to scene light where 1.0 is diffuse white.
fn decode(c: Curve, v: f64) -> f64 {
    match c {
        Curve::Linear => v,
        Curve::Srgb => if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) },
        Curve::Gamma24 => v.max(0.0).powf(2.4),
        Curve::Pq => {
            let (m1, m2, c1, c2, c3) = (0.1593017578125, 78.84375, 0.8359375, 18.8515625, 18.6875);
            let p = v.max(0.0).powf(1.0 / m2);
            let nits = 10000.0 * ((p - c1).max(0.0) / (c2 - c3 * p)).powf(1.0 / m1);
            nits / 203.0
        }
        Curve::Hlg => {
            let (a, b, c) = (0.17883277, 0.28466892, 0.55991073);
            let scene = if v <= 0.5 { v * v / 3.0 } else { (((v - c) / a).exp() + b) / 12.0 };
            scene * 12.0 / 3.77 // 1.0 is the level of 75% HLG white
        }
        Curve::SLog3 => if v >= 171.2102946929 / 1023.0 { 10f64.powf((v * 1023.0 - 420.0) / 261.5) * 0.19 - 0.01 } else { (v * 1023.0 - 95.0) * 0.01125 / (171.2102946929 - 95.0) },
        Curve::VLog => if v < 0.181 { (v - 0.125) / 5.6 } else { 10f64.powf((v - 0.598206) / 0.241514) - 0.00873 },
        Curve::LogC3 => if v > 0.1496582 { (10f64.powf((v - 0.385537) / 0.247190) - 0.052272) / 5.555556 } else { (v - 0.092809) / 5.367655 },
    }
}

/// Scene light to a stored value.
fn encode(c: Curve, l: f64) -> f64 {
    let l = l.max(0.0);
    match c {
        Curve::Linear => l,
        Curve::Srgb => if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 },
        Curve::Gamma24 => l.powf(1.0 / 2.4),
        Curve::Pq => {
            let (m1, m2, c1, c2, c3) = (0.1593017578125, 78.84375, 0.8359375, 18.8515625, 18.6875);
            let y = (l * 203.0 / 10000.0).powf(m1);
            ((c1 + c2 * y) / (1.0 + c3 * y)).powf(m2)
        }
        Curve::Hlg => {
            let (a, b, c) = (0.17883277, 0.28466892, 0.55991073);
            let e = l * 3.77 / 12.0;
            if e <= 1.0 / 12.0 { (3.0 * e).sqrt() } else { a * (12.0 * e - b).ln() + c }
        }
        Curve::SLog3 => if l >= 0.01125 { (420.0 + ((l + 0.01) / 0.19).log10() * 261.5) / 1023.0 } else { (l * (171.2102946929 - 95.0) / 0.01125 + 95.0) / 1023.0 },
        Curve::VLog => if l < 0.01 { 5.6 * l + 0.125 } else { 0.241514 * (l + 0.00873).log10() + 0.598206 },
        Curve::LogC3 => if l > 0.010591 { 0.247190 * (5.555556 * l + 0.052272).log10() + 0.385537 } else { 5.367655 * l + 0.092809 },
    }
}

type M = [[f64; 3]; 3];

fn to_xyz(g: Gamut) -> M {
    match g {
        Gamut::Bt709 => [[0.4124564, 0.3575761, 0.1804375], [0.2126729, 0.7151522, 0.0721750], [0.0193339, 0.1191920, 0.9503041]],
        Gamut::Bt2020 => [[0.6369580, 0.1446169, 0.1688810], [0.2627002, 0.6779981, 0.0593017], [0.0000000, 0.0280727, 1.0609851]],
        Gamut::P3D65 => [[0.4865709, 0.2656677, 0.1982173], [0.2289746, 0.6917385, 0.0792869], [0.0000000, 0.0451134, 1.0439444]],
    }
}

fn inverse(m: M) -> M {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let c = |r: usize, c: usize| {
        let (r1, r2, c1, c2) = ((r + 1) % 3, (r + 2) % 3, (c + 1) % 3, (c + 2) % 3);
        m[r1][c1] * m[r2][c2] - m[r1][c2] * m[r2][c1]
    };
    let mut o = [[0.0; 3]; 3];
    for r in 0..3 {
        for k in 0..3 {
            o[r][k] = c(k, r) / det;
        }
    }
    o
}

fn mul(a: M, b: M) -> M {
    let mut o = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            o[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    o
}

/// Move a picture from one space to another. Out-of-range colours are clipped.
pub fn convert(img: &mut Img, from: &str, to: &str) {
    let (Some(a), Some(b)) = (find(from), find(to)) else { return };
    if a.curve == b.curve && a.gamut == b.gamut {
        return;
    }
    let m = mul(inverse(to_xyz(b.gamut)), to_xyz(a.gamut));
    let same_gamut = a.gamut == b.gamut;
    // One table per curve step keeps this quick: 8-bit in, so 256 decoded values.
    let dec: Vec<f64> = (0..256).map(|v| decode(a.curve, v as f64 / 255.0)).collect();
    for p in img.px.chunks_exact_mut(4) {
        let mut l = [dec[p[0] as usize], dec[p[1] as usize], dec[p[2] as usize]];
        if !same_gamut {
            l = [0, 1, 2].map(|i| m[i][0] * l[0] + m[i][1] * l[1] + m[i][2] * l[2]);
        }
        for k in 0..3 {
            p[k] = (encode(b.curve, l[k]).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_round_trip_and_hit_their_published_points() {
        for c in [Curve::Srgb, Curve::Gamma24, Curve::Pq, Curve::Hlg, Curve::SLog3, Curve::VLog, Curve::LogC3] {
            for l in [0.001, 0.05, 0.18, 0.5, 1.0] {
                let back = decode(c, encode(c, l));
                assert!((back - l).abs() < 1e-6 * l.max(1.0) + 1e-6, "{c:?} {l} -> {back}");
            }
        }
        // Mid-grey (18 %) lands on the code values the makers publish.
        assert!((encode(Curve::SLog3, 0.18) - 420.0 / 1023.0).abs() < 1e-4);
        assert!((encode(Curve::VLog, 0.18) - 0.4233).abs() < 1e-3);
        assert!((encode(Curve::LogC3, 0.18) - 0.3910).abs() < 1e-3);
        // sRGB 50 % grey is about 21 % light; PQ 58 % is about 203 nits (white).
        assert!((decode(Curve::Srgb, 0.5) - 0.214).abs() < 1e-3);
        assert!((decode(Curve::Pq, 0.5807) - 1.0).abs() < 0.02, "{}", decode(Curve::Pq, 0.5807));
    }

    #[test]
    fn gamut_conversion_is_reversible_and_keeps_neutral_grey() {
        let mut px = vec![200, 50, 30, 255, 128, 128, 128, 255];
        let orig = px.clone();
        convert(&mut Img { w: 2, h: 1, px: &mut px }, "rec709", "rec2020");
        // Grey stays grey in any gamut; a saturated colour becomes less saturated in the wider space.
        assert!((px[4] as i32 - px[5] as i32).abs() <= 1 && (px[5] as i32 - px[6] as i32).abs() <= 1);
        assert!(px[0] as i32 - (px[1] as i32) < 200 - 50);
        convert(&mut Img { w: 2, h: 1, px: &mut px }, "rec2020", "rec709");
        assert!(px.iter().zip(&orig).all(|(a, b)| (*a as i32 - *b as i32).abs() <= 2), "{px:?}");
    }

    #[test]
    fn a_log_picture_becomes_a_normal_looking_one() {
        // S-Log3 mid-grey (18 % light) shown on a display with a 2.4 power curve is about 49 % of full scale.
        let code = (encode(Curve::SLog3, 0.18) * 255.0).round() as u8;
        let mut px = vec![code, code, code, 255];
        convert(&mut Img { w: 1, h: 1, px: &mut px }, "slog3", "rec709");
        assert!((px[0] as i32 - 125).abs() < 4, "{}", px[0]);
    }
}
