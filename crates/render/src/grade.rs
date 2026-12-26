//! Colour grading: one pass over a picture that applies Lara's colour controls in a fixed order
//! (basic tone, creative, curves, colour wheels, one-colour adjustment, vignette), and colour lookup tables.

use crate::effects::Img;

/// A 3D colour lookup table: for every red, green, blue on a grid, the colour to show instead.
#[derive(Clone, Debug, PartialEq)]
pub struct Lut {
    pub size: usize,
    /// Red changes fastest, then green, then blue. Three numbers per grid point.
    pub data: Vec<f32>,
}

impl Lut {
    pub fn identity(size: usize) -> Lut {
        let size = size.max(2);
        let mut data = Vec::with_capacity(size * size * size * 3);
        for b in 0..size {
            for g in 0..size {
                for r in 0..size {
                    let k = 1.0 / (size - 1) as f32;
                    data.extend([r as f32 * k, g as f32 * k, b as f32 * k]);
                }
            }
        }
        Lut { size, data }
    }

    fn at(&self, r: usize, g: usize, b: usize) -> [f32; 3] {
        let i = ((b * self.size + g) * self.size + r) * 3;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }

    /// The colour a table gives for `rgb`, mixing smoothly between grid points.
    pub fn sample(&self, rgb: [f32; 3]) -> [f32; 3] {
        let m = (self.size - 1) as f32;
        let p = [rgb[0].clamp(0.0, 1.0) * m, rgb[1].clamp(0.0, 1.0) * m, rgb[2].clamp(0.0, 1.0) * m];
        let i = [(p[0] as usize).min(self.size - 2), (p[1] as usize).min(self.size - 2), (p[2] as usize).min(self.size - 2)];
        let f = [p[0] - i[0] as f32, p[1] - i[1] as f32, p[2] - i[2] as f32];
        let mut out = [0.0f32; 3];
        for db in 0..2 {
            for dg in 0..2 {
                for dr in 0..2 {
                    let w = (if dr == 1 { f[0] } else { 1.0 - f[0] }) * (if dg == 1 { f[1] } else { 1.0 - f[1] }) * (if db == 1 { f[2] } else { 1.0 - f[2] });
                    let c = self.at(i[0] + dr, i[1] + dg, i[2] + db);
                    for k in 0..3 {
                        out[k] += c[k] * w;
                    }
                }
            }
        }
        out
    }

    /// Run a table over a picture.
    pub fn apply(&self, img: &mut Img, amount: f32) {
        for p in img.px.chunks_exact_mut(4) {
            let src = [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0];
            let o = self.sample(src);
            for k in 0..3 {
                p[k] = ((src[k] + (o[k] - src[k]) * amount).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
    }

    /// The same table on a coarser (or finer) grid.
    pub fn resized(&self, size: usize) -> Lut {
        let size = size.max(2);
        let mut data = Vec::with_capacity(size * size * size * 3);
        let k = 1.0 / (size - 1) as f32;
        for b in 0..size {
            for g in 0..size {
                for r in 0..size {
                    data.extend(self.sample([r as f32 * k, g as f32 * k, b as f32 * k]));
                }
            }
        }
        Lut { size, data }
    }
}

/// What the grade reads: settings by name, which sections are on, and the curve points.
pub struct GradeCtx<'a> {
    pub value: &'a dyn Fn(&str) -> f64,
    pub on: &'a dyn Fn(&str) -> bool,
    /// Points (x, y) from 0 to 1. Empty means a straight line.
    pub curve: &'a dyn Fn(&str) -> Vec<[f64; 2]>,
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn rgb_to_hsv(c: [f32; 3]) -> (f32, f32, f32) {
    let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = mx - mn;
    let h = if d == 0.0 {
        0.0
    } else if mx == c[0] {
        60.0 * (((c[1] - c[2]) / d).rem_euclid(6.0))
    } else if mx == c[1] {
        60.0 * ((c[2] - c[0]) / d + 2.0)
    } else {
        60.0 * ((c[0] - c[1]) / d + 4.0)
    };
    (h, if mx == 0.0 { 0.0 } else { d / mx }, mx)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let c = v * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r + m, g + m, b + m]
}

/// The direction a hue pushes colour, without changing brightness.
fn tint_of(hue: f32) -> [f32; 3] {
    let c = hsv_to_rgb(hue, 1.0, 1.0);
    let m = (c[0] + c[1] + c[2]) / 3.0;
    [c[0] - m, c[1] - m, c[2] - m]
}

/// A hue curve as 1024 values, joined linearly (curve_table skips curves that lie on the diagonal, which a hue
/// curve may do by chance).
fn flat_table(points: &[[f64; 2]]) -> Option<Vec<f32>> {
    let mut p: Vec<[f64; 2]> = points.iter().map(|q| [q[0].clamp(0.0, 1.0), q[1].clamp(0.0, 1.0)]).collect();
    p.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap());
    if p.len() < 2 {
        return None;
    }
    Some((0..1024).map(|i| {
        let x = i as f64 / 1023.0;
        let j = p.iter().position(|q| q[0] >= x).unwrap_or(p.len() - 1);
        let (a, b) = if j == 0 { (p[0], p[0]) } else { (p[j - 1], p[j]) };
        let t = if (b[0] - a[0]).abs() < 1e-9 { 0.0 } else { (x - a[0]) / (b[0] - a[0]) };
        (a[1] + (b[1] - a[1]) * t.clamp(0.0, 1.0)) as f32
    }).collect())
}

/// A smooth curve through points, as 1024 values.
fn curve_table(points: &[[f64; 2]]) -> Option<Vec<f32>> {
    if points.len() < 2 {
        return None;
    }
    let mut p: Vec<[f64; 2]> = points.iter().map(|q| [q[0].clamp(0.0, 1.0), q[1].clamp(0.0, 1.0)]).collect();
    p.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap());
    p.dedup_by(|a, b| a[0] == b[0]);
    if p.len() < 2 || p.iter().all(|q| (q[0] - q[1]).abs() < 1e-9) {
        return None;
    }
    // Monotone cubic interpolation, so the curve never overshoots between points.
    let n = p.len();
    let d: Vec<f64> = (0..n - 1).map(|i| (p[i + 1][1] - p[i][1]) / (p[i + 1][0] - p[i][0]).max(1e-9)).collect();
    let mut m = vec![0.0; n];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for i in 1..n - 1 {
        m[i] = if d[i - 1] * d[i] <= 0.0 { 0.0 } else { (d[i - 1] + d[i]) / 2.0 };
    }
    for i in 0..n - 1 {
        if d[i] == 0.0 {
            m[i] = 0.0;
            m[i + 1] = 0.0;
        } else {
            let (a, b) = (m[i] / d[i], m[i + 1] / d[i]);
            let s = a * a + b * b;
            if s > 9.0 {
                let t = 3.0 / s.sqrt();
                m[i] = t * a * d[i];
                m[i + 1] = t * b * d[i];
            }
        }
    }
    let mut table = Vec::with_capacity(1024);
    for k in 0..1024 {
        let x = k as f64 / 1023.0;
        let y = if x <= p[0][0] {
            p[0][1]
        } else if x >= p[n - 1][0] {
            p[n - 1][1]
        } else {
            let i = (0..n - 1).rposition(|i| p[i][0] <= x).unwrap_or(0);
            let (x0, x1, y0, y1) = (p[i][0], p[i + 1][0], p[i][1], p[i + 1][1]);
            let h = x1 - x0;
            let t = (x - x0) / h;
            let (t2, t3) = (t * t, t * t * t);
            (2.0 * t3 - 3.0 * t2 + 1.0) * y0 + (t3 - 2.0 * t2 + t) * h * m[i] + (-2.0 * t3 + 3.0 * t2) * y1 + (t3 - t2) * h * m[i + 1]
        };
        table.push(y.clamp(0.0, 1.0) as f32);
    }
    Some(table)
}

fn lookup(table: &[f32], v: f32) -> f32 {
    let x = v.clamp(0.0, 1.0) * 1023.0;
    let i = (x as usize).min(1022);
    table[i] + (table[i + 1] - table[i]) * (x - i as f32)
}

/// Everything worked out once, so the per-pixel part is quick.
struct Pre {
    basic: bool,
    exposure: f32,
    temp: f32,
    tint: f32,
    contrast: f32,
    highlights: f32,
    shadows: f32,
    whites: f32,
    blacks: f32,
    saturation: f32,
    vibrance: f32,
    creative: bool,
    fade: f32,
    shadow_tint: Option<[f32; 3]>,
    highlight_tint: Option<[f32; 3]>,
    curves: Option<[Option<Vec<f32>>; 4]>,
    wheels: Option<[([f32; 3], f32); 3]>,
    hsl: Option<Hsl>,
    prim: Option<Prim>,
    /// hue_hue, hue_sat, hue_lum, lum_sat, sat_sat.
    hue_curves: Option<[Option<Vec<f32>>; 5]>,
}

/// The primaries, per channel: lift, gamma, gain and offset (each the channel's wheel plus the master ring),
/// then contrast round a pivot, saturation, hue rotation and luminance mix.
struct Prim {
    lift: [f32; 3],
    gamma: [f32; 3],
    gain: [f32; 3],
    offset: [f32; 3],
    contrast: f32,
    pivot: f32,
    saturation: f32,
    hue: f32,
    lum_mix: f32,
}

struct Hsl {
    hue: f32,
    range: f32,
    soft: f32,
    sat: (f32, f32),
    luma: (f32, f32),
    shift: f32,
    saturation: f32,
    lightness: f32,
    show: bool,
}

fn prepare(c: &GradeCtx) -> Pre {
    let v = |k: &str| (c.value)(k) as f32;
    let basic = (c.on)("basic");
    let creative = (c.on)("creative");
    let tint_amount = |hue: &str, amount: &str| {
        let a = v(amount) / 100.0;
        (a.abs() > 0.001).then(|| {
            let t = tint_of(v(hue));
            [t[0] * a * 0.3, t[1] * a * 0.3, t[2] * a * 0.3]
        })
    };
    let curves = (c.on)("curves").then(|| ["master", "red", "green", "blue"].map(|n| curve_table(&(c.curve)(n)))).filter(|t| t.iter().any(Option::is_some));
    let wheels = (c.on)("wheels").then(|| {
        ["shadows", "mid", "high"].map(|n| {
            let t = tint_of(v(&format!("wheel_{n}_hue")));
            let a = v(&format!("wheel_{n}_amount")) / 100.0 * 0.3;
            ([t[0] * a, t[1] * a, t[2] * a], v(&format!("wheel_{n}_luma")) / 100.0 * 0.2)
        })
    });
    let hsl = (c.on)("hsl").then(|| Hsl {
        hue: v("hsl_hue"),
        range: v("hsl_range").max(1.0),
        soft: v("hsl_softness").max(0.5),
        sat: (v("hsl_sat_min") / 100.0, v("hsl_sat_max") / 100.0),
        luma: (v("hsl_luma_min") / 100.0, v("hsl_luma_max") / 100.0),
        shift: v("hsl_shift"),
        saturation: v("hsl_saturation") / 100.0,
        lightness: v("hsl_lightness") / 100.0,
        show: v("hsl_show") > 0.5,
    });
    let prim = (c.on)("primaries").then(|| {
        let ch = |w: &str| [v(&format!("{w}_r")) + v(&format!("{w}_y")), v(&format!("{w}_g")) + v(&format!("{w}_y")), v(&format!("{w}_b")) + v(&format!("{w}_y"))];
        Prim { lift: ch("lift"), gamma: ch("gamma"), gain: ch("gain"), offset: ch("offset"), contrast: v("prim_contrast"), pivot: v("prim_pivot"), saturation: v("prim_saturation") / 100.0, hue: v("prim_hue"), lum_mix: v("prim_lum_mix") / 100.0 }
    }).filter(|p| {
        let zero = |a: &[f32; 3]| a.iter().all(|x| x.abs() < 1e-6);
        !(zero(&p.lift) && zero(&p.gamma) && zero(&p.gain) && zero(&p.offset) && (p.contrast - 1.0).abs() < 1e-6 && (p.saturation - 1.0).abs() < 1e-6 && p.hue.abs() < 1e-6)
    });
    // A hue curve whose points all sit on the middle line changes nothing and is skipped.
    let hue_curves = (c.on)("huecurves")
        .then(|| ["hue_hue", "hue_sat", "hue_lum", "lum_sat", "sat_sat"].map(|n| {
            let pts = (c.curve)(n);
            if pts.len() < 2 || pts.iter().all(|q| (q[1] - 0.5).abs() < 1e-9) { None } else { curve_table(&pts).or_else(|| flat_table(&pts)) }
        }))
        .filter(|t| t.iter().any(Option::is_some));
    Pre {
        prim,
        hue_curves,
        basic,
        exposure: 2f32.powf(v("exposure")),
        temp: v("temperature") / 100.0,
        tint: v("tint") / 100.0,
        contrast: v("contrast") / 100.0,
        highlights: v("highlights") / 100.0,
        shadows: v("shadows") / 100.0,
        whites: v("whites") / 100.0,
        blacks: v("blacks") / 100.0,
        saturation: v("saturation") / 100.0,
        vibrance: v("vibrance") / 100.0,
        creative,
        fade: v("fade") / 100.0,
        shadow_tint: creative.then(|| tint_amount("shadow_tint_hue", "shadow_tint_amount")).flatten(),
        highlight_tint: creative.then(|| tint_amount("highlight_tint_hue", "highlight_tint_amount")).flatten(),
        curves,
        wheels,
        hsl,
    }
}

fn px(p: &Pre, mut c: [f32; 3]) -> [f32; 3] {
    if let Some(q) = &p.prim {
        let before = luma(c);
        for k in 0..3 {
            let mut v = c[k] + q.offset[k] * 0.5;
            v *= (1.0 + q.gain[k]).max(0.0);
            v += q.lift[k] * 0.5 * (1.0 - v.clamp(0.0, 1.0));
            v = v.max(0.0).powf(1.0 / (1.0 + q.gamma[k]).max(0.05));
            c[k] = q.pivot + (v - q.pivot) * q.contrast;
        }
        // Luminance mix below 100 keeps more of the original brightness against the channel moves.
        if q.lum_mix < 1.0 {
            let d = (before - luma(c)) * (1.0 - q.lum_mix);
            for v in c.iter_mut() {
                *v += d;
            }
        }
        if (q.saturation - 1.0).abs() > 1e-6 || q.hue.abs() > 1e-6 {
            let (h, s, v) = rgb_to_hsv([c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0)]);
            c = hsv_to_rgb(h + q.hue, (s * q.saturation).clamp(0.0, 1.0), v);
        }
    }
    if p.basic {
        if p.exposure != 1.0 {
            for k in 0..3 {
                c[k] = (c[k].max(0.0).powf(2.2) * p.exposure).powf(1.0 / 2.2);
            }
        }
        if p.temp != 0.0 || p.tint != 0.0 {
            c[0] *= 1.0 + p.temp * 0.25 + p.tint * 0.05;
            c[2] *= 1.0 - p.temp * 0.25 + p.tint * 0.05;
            c[1] *= 1.0 - p.tint * 0.2;
        }
        if p.contrast != 0.0 {
            let k = 1.0 + p.contrast * 0.8;
            for v in c.iter_mut() {
                *v = 0.5 + (*v - 0.5) * k;
            }
        }
        let l = luma(c).clamp(0.0, 1.0);
        let add = p.highlights * 0.25 * smooth(0.5, 1.0, l) + p.shadows * 0.25 * (1.0 - smooth(0.0, 0.5, l)) + p.whites * 0.2 * smooth(0.6, 1.0, l) + p.blacks * 0.1 * (1.0 - smooth(0.0, 0.4, l));
        for v in c.iter_mut() {
            *v += add;
        }
        if p.saturation != 1.0 || p.vibrance != 0.0 {
            let l = luma(c);
            let sat_px = c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]);
            let k = p.saturation * (1.0 + p.vibrance * (1.0 - sat_px.clamp(0.0, 1.0)));
            for v in c.iter_mut() {
                *v = l + (*v - l) * k;
            }
        }
    }
    if p.creative {
        if p.fade > 0.0 {
            let f = p.fade * 0.12;
            for v in c.iter_mut() {
                *v = f + *v * (1.0 - f);
            }
        }
        let l = luma(c).clamp(0.0, 1.0);
        if let Some(t) = p.shadow_tint {
            let w = 1.0 - smooth(0.0, 0.6, l);
            for k in 0..3 {
                c[k] += t[k] * w;
            }
        }
        if let Some(t) = p.highlight_tint {
            let w = smooth(0.4, 1.0, l);
            for k in 0..3 {
                c[k] += t[k] * w;
            }
        }
    }
    if let Some(t) = &p.curves {
        for k in 0..3 {
            if let Some(m) = &t[0] {
                c[k] = lookup(m, c[k]);
            }
            if let Some(m) = &t[k + 1] {
                c[k] = lookup(m, c[k]);
            }
        }
    }
    if let Some(w) = &p.wheels {
        let l = luma(c).clamp(0.0, 1.0);
        let weights = [(1.0 - l).powf(1.5), 4.0 * l * (1.0 - l), l.powf(1.5)];
        for (i, (off, luma_off)) in w.iter().enumerate() {
            for k in 0..3 {
                c[k] += (off[k] + luma_off) * weights[i];
            }
        }
    }
    if let Some(t) = &p.hue_curves {
        let (mut h, mut s, mut v) = rgb_to_hsv([c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0)]);
        let hx = (h / 360.0).rem_euclid(1.0);
        let l = luma(c).clamp(0.0, 1.0);
        let s0 = s;
        if let Some(m) = &t[0] {
            h += (lookup(m, hx) - 0.5) * 360.0;
        }
        if let Some(m) = &t[1] {
            s *= lookup(m, hx) * 2.0;
        }
        if let Some(m) = &t[2] {
            v += (lookup(m, hx) - 0.5) * s0;
        }
        if let Some(m) = &t[3] {
            s *= lookup(m, l) * 2.0;
        }
        if let Some(m) = &t[4] {
            s *= lookup(m, s0) * 2.0;
        }
        c = hsv_to_rgb(h, s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
    }
    if let Some(h) = &p.hsl {
        let (hue, s, v) = rgb_to_hsv([c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0)]);
        let d = {
            let d = (hue - h.hue).abs() % 360.0;
            d.min(360.0 - d)
        };
        let m_hue = 1.0 - smooth(h.range / 2.0, h.range / 2.0 + h.soft, d);
        let m_sat = smooth(h.sat.0 - 0.05, h.sat.0 + 0.05, s) * (1.0 - smooth(h.sat.1 - 0.05, h.sat.1 + 0.05, s));
        let l = luma(c);
        let m_luma = smooth(h.luma.0 - 0.05, h.luma.0 + 0.05, l) * (1.0 - smooth(h.luma.1 - 0.05, h.luma.1 + 0.05, l));
        let mask = m_hue * m_sat * m_luma;
        if h.show {
            return [mask, mask, mask];
        }
        if mask > 0.0 {
            let n = hsv_to_rgb(hue + h.shift, (s * (1.0 + h.saturation)).clamp(0.0, 1.0), (v + h.lightness * 0.5).clamp(0.0, 1.0));
            for k in 0..3 {
                c[k] += (n[k] - c[k]) * mask;
            }
        }
    }
    c
}

/// Grade a picture.
pub fn apply(img: &mut Img, ctx: &GradeCtx) {
    let pre = prepare(ctx);
    let vig = (ctx.on)("vignette").then(|| {
        let v = |k: &str| (ctx.value)(k) as f32;
        (v("vig_amount") / 100.0, v("vig_midpoint") / 100.0, v("vig_roundness") / 100.0, v("vig_feather") / 100.0)
    });
    let (w, h) = (img.w, img.h);
    for (i, p) in img.px.chunks_exact_mut(4).enumerate() {
        let mut c = px(&pre, [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]);
        if let Some((amount, mid, round, feather)) = vig {
            let (x, y) = ((i % w) as f32 / w as f32 * 2.0 - 1.0, (i / w) as f32 / h as f32 * 2.0 - 1.0);
            // Roundness 0 follows the picture's shape; 1 is a true circle.
            let aspect = w as f32 / h as f32;
            let nx = x * (1.0 + (aspect - 1.0) * round).max(0.2) / aspect.max(1.0);
            let d = (nx * nx + y * y).sqrt() / 1.414;
            let edge = smooth(mid * 0.9, mid * 0.9 + 0.05 + feather * 0.9, d);
            let k = if amount < 0.0 { 1.0 + amount * edge } else { 1.0 + amount * edge };
            if amount < 0.0 {
                for v in c.iter_mut() {
                    *v *= k;
                }
            } else {
                for v in c.iter_mut() {
                    *v += (1.0 - *v) * amount * edge;
                }
            }
        }
        for k in 0..3 {
            p[k] = (c[k].clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    }
}

/// The grade (without the vignette, which depends on position) as a lookup table.
pub fn bake(ctx: &GradeCtx, size: usize) -> Lut {
    let pre = prepare(ctx);
    let mut lut = Lut::identity(size);
    for p in lut.data.chunks_exact_mut(3) {
        let c = px(&pre, [p[0], p[1], p[2]]);
        for k in 0..3 {
            p[k] = c[k].clamp(0.0, 1.0);
        }
    }
    lut
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(values: &[(&str, f64)], on: &[&str], curves: &[(&str, Vec<[f64; 2]>)], rgb: [u8; 3]) -> [u8; 3] {
        let v = |k: &str| values.iter().find(|(n, _)| *n == k).map_or(default(k), |(_, x)| *x);
        let o = |s: &str| on.contains(&s);
        let c = |n: &str| curves.iter().find(|(k, _)| *k == n).map(|(_, p)| p.clone()).unwrap_or_default();
        let mut px = vec![rgb[0], rgb[1], rgb[2], 255, rgb[0], rgb[1], rgb[2], 255];
        apply(&mut Img { w: 2, h: 1, px: &mut px }, &GradeCtx { value: &v, on: &o, curve: &c });
        [px[0], px[1], px[2]]
    }
    fn default(k: &str) -> f64 {
        match k {
            "saturation" => 100.0,
            "hsl_range" => 40.0,
            "hsl_softness" => 10.0,
            "hsl_sat_max" | "hsl_luma_max" => 100.0,
            "vig_midpoint" => 50.0,
            "prim_contrast" => 1.0,
            "prim_pivot" => 0.435,
            "prim_saturation" | "prim_lum_mix" => 100.0,
            _ => 0.0,
        }
    }

    #[test]
    fn an_untouched_grade_changes_nothing() {
        let all = ["basic", "creative", "curves", "wheels", "hsl", "vignette"];
        for rgb in [[10u8, 100, 200], [255, 255, 255], [0, 0, 0]] {
            let o = run(&[], &["basic", "creative", "curves", "wheels"], &[], rgb);
            assert!(o.iter().zip(rgb).all(|(a, b)| (*a as i32 - b as i32).abs() <= 1), "{rgb:?} -> {o:?}");
        }
        let _ = all;
    }

    #[test]
    fn exposure_contrast_and_temperature_move_colours_the_right_way() {
        let mid = [128u8, 128, 128];
        assert!(run(&[("exposure", 1.0)], &["basic"], &[], mid)[0] > 170);
        assert!(run(&[("exposure", -1.0)], &["basic"], &[], mid)[0] < 100);
        let hi = run(&[("contrast", 60.0)], &["basic"], &[], [200, 200, 200]);
        let lo = run(&[("contrast", 60.0)], &["basic"], &[], [60, 60, 60]);
        assert!(hi[0] > 200 && lo[0] < 60);
        let warm = run(&[("temperature", 60.0)], &["basic"], &[], mid);
        assert!(warm[0] > warm[2]);
        let grey = run(&[("saturation", 0.0)], &["basic"], &[], [200, 50, 50]);
        assert!((grey[0] as i32 - grey[1] as i32).abs() <= 1 && (grey[1] as i32 - grey[2] as i32).abs() <= 1);
        // A section that is switched off does nothing.
        assert_eq!(run(&[("exposure", 2.0)], &[], &[], mid), mid);
    }

    #[test]
    fn highlights_and_shadows_only_touch_their_own_part() {
        let dark = run(&[("shadows", 100.0)], &["basic"], &[], [30, 30, 30]);
        let bright = run(&[("shadows", 100.0)], &["basic"], &[], [230, 230, 230]);
        assert!(dark[0] > 45 && bright[0] <= 232);
    }

    #[test]
    fn curves_lift_and_crush() {
        let lift = vec![[0.0, 0.0], [0.5, 0.7], [1.0, 1.0]];
        let o = run(&[], &["curves"], &[("master", lift)], [128, 128, 128]);
        assert!(o[0] > 170, "{o:?}");
        let red_only = vec![[0.0, 0.0], [1.0, 0.5]];
        let o = run(&[], &["curves"], &[("red", red_only)], [200, 200, 200]);
        assert!(o[0] < 120 && o[1] == 200);
    }

    #[test]
    fn wheels_tint_shadows_and_a_colour_range_can_be_changed_alone() {
        let o = run(&[("wheel_shadows_hue", 200.0), ("wheel_shadows_amount", 100.0)], &["wheels"], &[], [40, 40, 40]);
        assert!(o[2] > o[0] + 8, "cyan-blue shadows: {o:?}");
        // Turn only the greens red-ish; blues stay.
        let vals = [("hsl_hue", 120.0), ("hsl_range", 60.0), ("hsl_shift", -120.0)];
        let green = run(&vals, &["hsl"], &[], [40, 200, 40]);
        let blue = run(&vals, &["hsl"], &[], [40, 40, 200]);
        assert!(green[0] > green[1], "{green:?}");
        assert_eq!(blue, [40, 40, 200]);
    }

    #[test]
    fn resolve_primaries_move_their_own_part_and_untouched_ones_change_nothing() {
        let grey = [128, 128, 128];
        assert_eq!(run(&[("lift_y", 0.0), ("gain_y", 0.0)], &["primaries"], &[], grey), grey, "at their starting values the wheels do nothing");
        let lift_dark = run(&[("lift_y", 0.4)], &["primaries"], &[], [20, 20, 20]);
        let lift_bright = run(&[("lift_y", 0.4)], &["primaries"], &[], [235, 235, 235]);
        assert!(lift_dark[0] as i32 - 20 > lift_bright[0] as i32 - 235 + 20, "lift moves the darks more than the brights: {lift_dark:?} {lift_bright:?}");
        let warm = run(&[("gain_r", 0.3), ("gain_b", -0.3)], &["primaries"], &[], [180, 180, 180]);
        assert!(warm[0] > 200 && warm[2] < 150, "gain per channel: {warm:?}");
        let off = run(&[("offset_b", 0.2)], &["primaries"], &[], [100, 100, 100]);
        assert!(off[2] > 120 && off[0] == 100, "offset moves one channel everywhere: {off:?}");
        let flat = run(&[("prim_contrast", 0.5)], &["primaries"], &[], [230, 230, 230]);
        assert!(flat[0] < 230, "less contrast pulls brights towards the pivot: {flat:?}");
        let mono = run(&[("prim_saturation", 0.0)], &["primaries"], &[], [200, 60, 40]);
        assert!((mono[0] as i32 - mono[2] as i32).abs() < 3, "saturation 0 takes the colour out: {mono:?}");
    }

    #[test]
    fn hue_curves_change_only_the_colours_they_point_at() {
        // Hue vs saturation: take the colour out of reds only (hue 0 at both ends of the curve).
        let curve = vec![[0.0, 0.0], [0.15, 0.5], [0.85, 0.5], [1.0, 0.0]];
        let red = run(&[], &["huecurves"], &[("hue_sat", curve.clone())], [200, 40, 40]);
        let green = run(&[], &["huecurves"], &[("hue_sat", curve)], [40, 200, 40]);
        assert!((red[0] as i32 - red[1] as i32).abs() < 20, "red loses its colour: {red:?}");
        assert!(green[1] > 180 && green[0] < 70, "green keeps it: {green:?}");
        let flat = run(&[], &["huecurves"], &[("hue_hue", vec![[0.0, 0.5], [1.0, 0.5]])], [40, 200, 40]);
        assert_eq!(flat, [40, 200, 40], "a curve on the middle line changes nothing");
    }

    #[test]
    fn vignette_darkens_the_edges_only() {
        let (v, o, c) = (|k: &str| match k { "vig_amount" => -80.0, "vig_midpoint" => 30.0, "vig_feather" => 40.0, _ => 0.0 }, |s: &str| s == "vignette", |_: &str| vec![]);
        let mut px = vec![200u8; 64 * 64 * 4];
        apply(&mut Img { w: 64, h: 64, px: &mut px }, &GradeCtx { value: &v, on: &o, curve: &c });
        assert!(px[(32 * 64 + 32) * 4] >= 198 && px[0] < 120);
    }

    #[test]
    fn tables_start_as_identity_and_bake_matches_the_live_grade() {
        let lut = Lut::identity(17);
        let c = lut.sample([0.3, 0.6, 0.9]);
        assert!((c[0] - 0.3).abs() < 1e-5 && (c[1] - 0.6).abs() < 1e-5 && (c[2] - 0.9).abs() < 1e-5);
        let (v, o, cv) = (|k: &str| match k { "exposure" => 0.5, "contrast" => 30.0, "saturation" => 120.0, "temperature" => 20.0, _ => 0.0 }, |s: &str| s == "basic", |_: &str| vec![]);
        let ctx = GradeCtx { value: &v, on: &o, curve: &cv };
        let baked = bake(&ctx, 33);
        for rgb in [[0.2f32, 0.5, 0.7], [0.8, 0.4, 0.1]] {
            let mut px = vec![(rgb[0] * 255.0) as u8, (rgb[1] * 255.0) as u8, (rgb[2] * 255.0) as u8, 255];
            apply(&mut Img { w: 1, h: 1, px: &mut px }, &ctx);
            let t = baked.sample([px.len() as f32 * 0.0 + rgb[0], rgb[1], rgb[2]]);
            assert!((t[0] * 255.0 - px[0] as f32).abs() < 4.0 && (t[2] * 255.0 - px[2] as f32).abs() < 4.0, "{t:?} {px:?}");
        }
        assert_eq!(baked.resized(9).size, 9);
    }
}
