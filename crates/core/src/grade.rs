//! Colour grading data: the settings, the ready-made looks, colour lookup tables and their file formats.

use crate::model::LutEntry;

/// One grading control: its key, which section it belongs to, label, range and starting value.
pub struct GP {
    pub key: &'static str,
    pub section: &'static str,
    pub title: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
}

const fn g(key: &'static str, section: &'static str, title: &'static str, min: f64, max: f64, default: f64) -> GP {
    GP { key, section, title, min, max, default }
}

pub const SECTIONS: &[(&str, &str)] = &[
    ("basic", "Basic"),
    ("creative", "Creative"),
    ("curves", "Curves"),
    ("wheels", "Colour wheels"),
    ("hsl", "One colour"),
    ("vignette", "Vignette"),
    ("primaries", "Primaries: lift, gamma, gain, offset"),
    ("huecurves", "Hue curves"),
];

pub static PARAMS: &[GP] = &[
    g("exposure", "basic", "Exposure (stops)", -4.0, 4.0, 0.0),
    g("contrast", "basic", "Contrast", -100.0, 100.0, 0.0),
    g("highlights", "basic", "Highlights", -100.0, 100.0, 0.0),
    g("shadows", "basic", "Shadows", -100.0, 100.0, 0.0),
    g("whites", "basic", "Whites", -100.0, 100.0, 0.0),
    g("blacks", "basic", "Blacks", -100.0, 100.0, 0.0),
    g("temperature", "basic", "Temperature", -100.0, 100.0, 0.0),
    g("tint", "basic", "Tint", -100.0, 100.0, 0.0),
    g("saturation", "basic", "Saturation", 0.0, 200.0, 100.0),
    g("vibrance", "basic", "Vibrance", -100.0, 100.0, 0.0),
    g("fade", "creative", "Faded film", 0.0, 100.0, 0.0),
    g("shadow_tint_hue", "creative", "Shadow tint colour", 0.0, 360.0, 200.0),
    g("shadow_tint_amount", "creative", "Shadow tint amount", -100.0, 100.0, 0.0),
    g("highlight_tint_hue", "creative", "Highlight tint colour", 0.0, 360.0, 40.0),
    g("highlight_tint_amount", "creative", "Highlight tint amount", -100.0, 100.0, 0.0),
    g("wheel_shadows_hue", "wheels", "Shadows colour", 0.0, 360.0, 0.0),
    g("wheel_shadows_amount", "wheels", "Shadows amount", 0.0, 100.0, 0.0),
    g("wheel_shadows_luma", "wheels", "Shadows brightness", -100.0, 100.0, 0.0),
    g("wheel_mid_hue", "wheels", "Midtones colour", 0.0, 360.0, 0.0),
    g("wheel_mid_amount", "wheels", "Midtones amount", 0.0, 100.0, 0.0),
    g("wheel_mid_luma", "wheels", "Midtones brightness", -100.0, 100.0, 0.0),
    g("wheel_high_hue", "wheels", "Highlights colour", 0.0, 360.0, 0.0),
    g("wheel_high_amount", "wheels", "Highlights amount", 0.0, 100.0, 0.0),
    g("wheel_high_luma", "wheels", "Highlights brightness", -100.0, 100.0, 0.0),
    g("hsl_hue", "hsl", "Colour to change", 0.0, 360.0, 0.0),
    g("hsl_range", "hsl", "How wide", 1.0, 180.0, 40.0),
    g("hsl_softness", "hsl", "Soft edge", 0.5, 90.0, 15.0),
    g("hsl_sat_min", "hsl", "Colour strength from", 0.0, 100.0, 0.0),
    g("hsl_sat_max", "hsl", "Colour strength to", 0.0, 100.0, 100.0),
    g("hsl_luma_min", "hsl", "Brightness from", 0.0, 100.0, 0.0),
    g("hsl_luma_max", "hsl", "Brightness to", 0.0, 100.0, 100.0),
    g("hsl_shift", "hsl", "Shift the colour", -180.0, 180.0, 0.0),
    g("hsl_saturation", "hsl", "Colour strength", -100.0, 100.0, 0.0),
    g("hsl_lightness", "hsl", "Lightness", -100.0, 100.0, 0.0),
    g("hsl_show", "hsl", "Show what is chosen", 0.0, 1.0, 0.0),
    g("vig_amount", "vignette", "Amount (dark to light)", -100.0, 100.0, 0.0),
    g("vig_midpoint", "vignette", "Size", 0.0, 100.0, 50.0),
    g("vig_roundness", "vignette", "Roundness", 0.0, 100.0, 50.0),
    g("vig_feather", "vignette", "Softness", 0.0, 100.0, 50.0),
    // The primary wheels: each moves red, green and blue apart (the wheel) and all three together
    // (the master ring under it). Lift moves the darks, gamma the middle, gain the brights, offset everything.
    g("lift_r", "primaries", "Lift red", -1.0, 1.0, 0.0),
    g("lift_g", "primaries", "Lift green", -1.0, 1.0, 0.0),
    g("lift_b", "primaries", "Lift blue", -1.0, 1.0, 0.0),
    g("lift_y", "primaries", "Lift (all)", -1.0, 1.0, 0.0),
    g("gamma_r", "primaries", "Gamma red", -1.0, 1.0, 0.0),
    g("gamma_g", "primaries", "Gamma green", -1.0, 1.0, 0.0),
    g("gamma_b", "primaries", "Gamma blue", -1.0, 1.0, 0.0),
    g("gamma_y", "primaries", "Gamma (all)", -1.0, 1.0, 0.0),
    g("gain_r", "primaries", "Gain red", -1.0, 1.0, 0.0),
    g("gain_g", "primaries", "Gain green", -1.0, 1.0, 0.0),
    g("gain_b", "primaries", "Gain blue", -1.0, 1.0, 0.0),
    g("gain_y", "primaries", "Gain (all)", -1.0, 1.0, 0.0),
    g("offset_r", "primaries", "Offset red", -1.0, 1.0, 0.0),
    g("offset_g", "primaries", "Offset green", -1.0, 1.0, 0.0),
    g("offset_b", "primaries", "Offset blue", -1.0, 1.0, 0.0),
    g("offset_y", "primaries", "Offset (all)", -1.0, 1.0, 0.0),
    g("prim_contrast", "primaries", "Contrast", 0.0, 2.0, 1.0),
    g("prim_pivot", "primaries", "Pivot", 0.0, 1.0, 0.435),
    g("prim_saturation", "primaries", "Saturation", 0.0, 200.0, 100.0),
    g("prim_hue", "primaries", "Hue rotate", -180.0, 180.0, 0.0),
    g("prim_lum_mix", "primaries", "Luminance mix", 0.0, 100.0, 100.0),
];

/// The curves a grade can hold: the four basic ones, and five that work by hue, brightness or colour
/// strength (on those, the middle line, y = 0.5, changes nothing).
pub const CURVES: &[&str] = &["master", "red", "green", "blue", "hue_hue", "hue_sat", "hue_lum", "lum_sat", "sat_sat"];

pub fn default_of(key: &str) -> f64 {
    PARAMS.iter().find(|p| p.key == key).map_or(0.0, |p| p.default)
}

pub fn param(key: &str) -> Option<&'static GP> {
    PARAMS.iter().find(|p| p.key == key)
}

pub struct Look {
    pub name: &'static str,
    pub folder: &'static str,
    pub description: &'static str,
    pub values: &'static [(&'static str, f64)],
    pub curves: &'static [(&'static str, &'static [[f64; 2]])],
}

macro_rules! look {
    ($name:literal, $folder:literal, $desc:literal, [$(($k:literal, $v:expr)),* $(,)?], [$(($c:literal, $pts:expr)),* $(,)?]) => {
        Look { name: $name, folder: $folder, description: $desc, values: &[$(($k, $v)),*], curves: &[$(($c, $pts)),*] }
    };
}

pub static LOOKS: &[Look] = &[
    look!("Harbour Dusk", "Cinema", "Cool blue shadows, warm evening highlights.", [("temperature", 12.0), ("contrast", 18.0), ("highlights", -10.0), ("shadows", 8.0), ("saturation", 105.0), ("wheel_shadows_hue", 195.0), ("wheel_shadows_amount", 25.0), ("wheel_high_hue", 40.0), ("wheel_high_amount", 18.0)], []),
    look!("Midnight Walk", "Cinema", "Dark, cool and quiet, like a night street.", [("exposure", -0.4), ("temperature", -25.0), ("saturation", 80.0), ("contrast", 15.0), ("wheel_shadows_hue", 225.0), ("wheel_shadows_amount", 30.0)], []),
    look!("Amber Hour", "Cinema", "Warm low sun with soft highlights.", [("temperature", 35.0), ("tint", 5.0), ("exposure", 0.15), ("highlights", -15.0), ("saturation", 110.0), ("highlight_tint_hue", 35.0), ("highlight_tint_amount", 25.0)], []),
    look!("Slate Blue", "Cinema", "Cool, muted and firm.", [("temperature", -22.0), ("saturation", 70.0), ("contrast", 25.0), ("highlight_tint_hue", 210.0), ("highlight_tint_amount", 15.0)], []),
    look!("Noon Glare", "Cinema", "Hard midday light with the brightest parts held in.", [("contrast", 30.0), ("highlights", -25.0), ("whites", 15.0), ("shadows", 15.0), ("saturation", 115.0), ("exposure", -0.1)], []),
    look!("Quiet Interior", "Cinema", "Gentle, slightly warm and a little faded.", [("exposure", 0.2), ("contrast", -10.0), ("saturation", 85.0), ("temperature", 8.0), ("fade", 8.0)], []),
    look!("Soft Fade", "Retro", "Lifted blacks and gentle colour, like an old print.", [("fade", 45.0), ("contrast", -15.0), ("saturation", 85.0), ("blacks", 20.0)], []),
    look!("Silver Bleach", "Retro", "Drained colour and hard contrast.", [("saturation", 45.0), ("contrast", 30.0), ("highlights", -10.0), ("blacks", -6.0), ("exposure", 0.2)], []),
    look!("Crossed Dyes", "Retro", "Colours pulled in different directions in the shadows and highlights.", [("saturation", 120.0)], [("red", &[[0.0, 0.05], [0.5, 0.45], [1.0, 1.0]]), ("blue", &[[0.0, 0.15], [0.5, 0.55], [1.0, 0.85]])]),
    look!("Warm Print", "Retro", "Warm, soft and a little faded.", [("temperature", 20.0), ("fade", 12.0), ("contrast", 10.0), ("highlights", -8.0)], []),
    look!("Sepia Study", "Retro", "Brown-toned, almost monochrome.", [("saturation", 20.0), ("temperature", 45.0), ("tint", 10.0), ("contrast", 5.0), ("fade", 10.0)], []),
    look!("Pastel Haze", "Retro", "Light, airy and low in contrast.", [("exposure", 0.25), ("contrast", -25.0), ("saturation", 80.0), ("fade", 30.0)], []),
    look!("Clean Mono", "Mono", "Black and white with a little punch.", [("saturation", 0.0), ("contrast", 15.0)], []),
    look!("Deep Mono", "Mono", "Black and white with rich shadows.", [("saturation", 0.0), ("contrast", 28.0), ("blacks", -8.0), ("shadows", -5.0), ("exposure", 0.15)], []),
    look!("Faded Mono", "Mono", "Soft, flat black and white.", [("saturation", 0.0), ("fade", 40.0), ("contrast", -10.0)], []),
    look!("Blue Mono", "Mono", "Black and white with a blue cast.", [("saturation", 0.0), ("shadow_tint_hue", 215.0), ("shadow_tint_amount", 30.0), ("highlight_tint_hue", 200.0), ("highlight_tint_amount", 15.0)], []),
    look!("Neutral Boost", "Fix", "A small lift in contrast and colour.", [("contrast", 10.0), ("saturation", 108.0), ("vibrance", 15.0)], []),
    look!("Cool Down", "Fix", "Take the warmth out.", [("temperature", -18.0)], []),
    look!("Warm Up", "Fix", "Add a little warmth.", [("temperature", 18.0)], []),
    look!("Punch", "Fix", "More contrast and colour.", [("contrast", 28.0), ("saturation", 125.0), ("vibrance", 20.0), ("highlights", -10.0), ("shadows", 10.0)], []),
];

pub fn look(name: &str) -> Option<&'static Look> {
    LOOKS.iter().find(|l| l.name.eq_ignore_ascii_case(name))
}

/// Which colour spaces Lara can work in (the pictures are in lara-render).
pub const SPACE_IDS: &[&str] = &["rec709", "srgb", "rec2020", "p3d65", "rec2100-pq", "rec2100-hlg", "linear709", "slog3", "vlog", "logc3"];

// ---- lookup tables -------------------------------------------------------------------------

pub const BUILTIN_LUTS: &[(&str, &str)] = &[
    ("mono", "Black and white"),
    ("warm-tone", "Warm tone"),
    ("cool-tone", "Cool tone"),
    ("soft-contrast", "Soft contrast"),
];

pub fn builtin_lut(id: &str) -> Option<LutEntry> {
    let name = BUILTIN_LUTS.iter().find(|(i, _)| *i == id)?.1;
    let size = 17usize;
    let mut data = Vec::with_capacity(size * size * size * 3);
    let k = 1.0 / (size - 1) as f32;
    for b in 0..size {
        for g in 0..size {
            for r in 0..size {
                let (r, g, b) = (r as f32 * k, g as f32 * k, b as f32 * k);
                let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                let s = |v: f32| v * v * (3.0 - 2.0 * v);
                let out = match id {
                    "mono" => [l, l, l],
                    "warm-tone" => [r * 1.06 + 0.01, g, b * 0.92],
                    "cool-tone" => [r * 0.93, g * 0.99, b * 1.06 + 0.01],
                    _ => [r + (s(r) - r) * 0.6, g + (s(g) - g) * 0.6, b + (s(b) - b) * 0.6],
                };
                data.extend(out.map(|v: f32| v.clamp(0.0, 1.0)));
            }
        }
    }
    Some(LutEntry { id: id.to_string(), name: name.to_string(), size, data })
}

/// The biggest grid kept in a project file; larger tables are resampled to this.
const KEEP: usize = 33;

fn resample(size: usize, data: Vec<f32>) -> (usize, Vec<f32>) {
    if size <= KEEP {
        return (size, data);
    }
    let at = |r: usize, g: usize, b: usize| {
        let i = ((b * size + g) * size + r) * 3;
        [data[i], data[i + 1], data[i + 2]]
    };
    let mut out = Vec::with_capacity(KEEP * KEEP * KEEP * 3);
    for b in 0..KEEP {
        for g in 0..KEEP {
            for r in 0..KEEP {
                let f = |x: usize| x as f32 * (size - 1) as f32 / (KEEP - 1) as f32;
                let (fr, fg, fb) = (f(r), f(g), f(b));
                let (r0, g0, b0) = (fr as usize, fg as usize, fb as usize);
                let (r1, g1, b1) = ((r0 + 1).min(size - 1), (g0 + 1).min(size - 1), (b0 + 1).min(size - 1));
                let (tr, tg, tb) = (fr - r0 as f32, fg - g0 as f32, fb - b0 as f32);
                let mut c = [0.0f32; 3];
                for (db, wb) in [(b0, 1.0 - tb), (b1, tb)] {
                    for (dg, wg) in [(g0, 1.0 - tg), (g1, tg)] {
                        for (dr, wr) in [(r0, 1.0 - tr), (r1, tr)] {
                            let v = at(dr, dg, db);
                            for k in 0..3 {
                                c[k] += v[k] * wr * wg * wb;
                            }
                        }
                    }
                }
                out.extend(c);
            }
        }
    }
    (KEEP, out)
}

fn numbers(line: &str) -> Option<Vec<f32>> {
    let v: Vec<f32> = line.split_whitespace().map(|t| t.parse::<f32>()).collect::<Result<_, _>>().ok()?;
    (!v.is_empty()).then_some(v)
}

/// Read a table from the text of a `.cube` or `.3dl` file.
pub fn parse_lut(text: &str, name: &str) -> Result<LutEntry, String> {
    let bad = || "Lara cannot read this colour table. It should be a .cube or .3dl file.".to_string();
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let is_cube = lines.iter().any(|l| l.starts_with("LUT_3D_SIZE") || l.starts_with("LUT_1D_SIZE"));
    let (mut size, mut data, mut lo, mut hi, mut one_d) = (0usize, Vec::<f32>::new(), [0.0f32; 3], [1.0f32; 3], 0usize);
    if is_cube {
        for l in &lines {
            if let Some(r) = l.strip_prefix("LUT_3D_SIZE") {
                size = r.trim().parse().map_err(|_| bad())?;
            } else if let Some(r) = l.strip_prefix("LUT_1D_SIZE") {
                one_d = r.trim().parse().map_err(|_| bad())?;
            } else if let Some(r) = l.strip_prefix("DOMAIN_MIN") {
                lo = numbers(r).filter(|v| v.len() == 3).map(|v| [v[0], v[1], v[2]]).ok_or_else(bad)?;
            } else if let Some(r) = l.strip_prefix("DOMAIN_MAX") {
                hi = numbers(r).filter(|v| v.len() == 3).map(|v| [v[0], v[1], v[2]]).ok_or_else(bad)?;
            } else if let Some(v) = numbers(l).filter(|v| v.len() == 3) {
                data.extend(v);
            }
        }
        if size == 0 && one_d == 0 {
            return Err(bad());
        }
        if size == 0 {
            // A one-dimensional table: the same curve for each colour. Turn it into a grid.
            if data.len() != one_d * 3 || one_d < 2 {
                return Err(bad());
            }
            let curve = data.clone();
            size = 17;
            data = Vec::with_capacity(size * size * size * 3);
            let k = 1.0 / (size - 1) as f32;
            for b in 0..size {
                for g in 0..size {
                    for r in 0..size {
                        for (ch, v) in [r, g, b].into_iter().enumerate() {
                            let x = v as f32 * k * (one_d - 1) as f32;
                            let (i, f) = ((x as usize).min(one_d - 2), x - (x as usize).min(one_d - 2) as f32);
                            data.push(curve[i * 3 + ch] * (1.0 - f) + curve[(i + 1) * 3 + ch] * f);
                        }
                    }
                }
            }
        }
        if data.len() != size * size * size * 3 || size < 2 {
            return Err(bad());
        }
        for p in data.chunks_exact_mut(3) {
            for k in 0..3 {
                p[k] = ((p[k] - lo[k]) / (hi[k] - lo[k]).max(1e-6)).clamp(0.0, 1.0);
            }
        }
    } else {
        // .3dl: an optional first line listing the grid points, then rows of whole numbers.
        let mut rows: Vec<Vec<f32>> = lines.iter().filter_map(|l| numbers(l)).collect();
        let mesh = rows.first().filter(|r| r.len() > 3).map(|r| r.len());
        if mesh.is_some() {
            rows.remove(0);
        }
        let n = rows.len();
        size = mesh.unwrap_or_else(|| (n as f64).cbrt().round() as usize);
        if size < 2 || n != size * size * size || rows.iter().any(|r| r.len() != 3) {
            return Err(bad());
        }
        let top = rows.iter().flatten().cloned().fold(0.0f32, f32::max);
        let scale = if top <= 1.0 { 1.0 } else if top <= 1023.0 { 1023.0 } else if top <= 4095.0 { 4095.0 } else { 65535.0 };
        // In .3dl files blue changes fastest; put red first.
        let mut grid = vec![0.0f32; n * 3];
        for (i, row) in rows.iter().enumerate() {
            let (r, g, b) = (i / (size * size), (i / size) % size, i % size);
            let j = ((b * size + g) * size + r) * 3;
            for k in 0..3 {
                grid[j + k] = (row[k] / scale).clamp(0.0, 1.0);
            }
        }
        data = grid;
    }
    let (size, data) = resample(size, data);
    let clean: String = name.chars().filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == '_').collect();
    Ok(LutEntry { id: String::new(), name: if clean.trim().is_empty() { "Colour table".into() } else { clean.trim().to_string() }, size, data })
}

pub fn lut_to_cube(l: &LutEntry) -> String {
    let mut s = format!("TITLE \"{}\"\nLUT_3D_SIZE {}\nDOMAIN_MIN 0.0 0.0 0.0\nDOMAIN_MAX 1.0 1.0 1.0\n", l.name.replace('"', ""), l.size);
    for p in l.data.chunks_exact(3) {
        s += &format!("{:.6} {:.6} {:.6}\n", p[0], p[1], p[2]);
    }
    s
}

pub fn lut_to_3dl(l: &LutEntry) -> String {
    let n = l.size;
    let mesh: Vec<String> = (0..n).map(|i| ((i as f32 / (n - 1) as f32 * 1023.0).round() as u32).to_string()).collect();
    let mut s = mesh.join(" ") + "\n";
    // Blue changes fastest in this format.
    for r in 0..n {
        for g in 0..n {
            for b in 0..n {
                let i = ((b * n + g) * n + r) * 3;
                s += &format!("{} {} {}\n", (l.data[i] * 1023.0).round() as u32, (l.data[i + 1] * 1023.0).round() as u32, (l.data[i + 2] * 1023.0).round() as u32);
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_are_twenty_original_looks_and_they_only_use_real_controls() {
        assert!(LOOKS.len() >= 18);
        for l in LOOKS {
            assert!(!l.description.is_empty());
            for (k, v) in l.values {
                let p = param(k).unwrap_or_else(|| panic!("{} uses unknown control {k}", l.name));
                assert!(*v >= p.min && *v <= p.max, "{} {k}", l.name);
            }
        }
        let mut names: Vec<_> = LOOKS.iter().map(|l| l.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), LOOKS.len());
    }

    #[test]
    fn tables_round_trip_through_both_file_formats() {
        let lut = builtin_lut("warm-tone").unwrap();
        let cube = parse_lut(&lut_to_cube(&lut), "x").unwrap();
        assert_eq!(cube.size, 17);
        assert!(cube.data.iter().zip(&lut.data).all(|(a, b)| (a - b).abs() < 1e-5));
        let d3 = parse_lut(&lut_to_3dl(&lut), "y").unwrap();
        assert_eq!(d3.size, 17);
        assert!(d3.data.iter().zip(&lut.data).all(|(a, b)| (a - b).abs() < 2e-3), "10-bit rounding only");
        assert!(parse_lut("hello", "z").is_err());
    }

    #[test]
    fn a_one_dimensional_table_becomes_a_grid_and_big_tables_shrink() {
        let one_d = "LUT_1D_SIZE 3\n0 0 0\n0.8 0.8 0.8\n1 1 1\n";
        let t = parse_lut(one_d, "curve").unwrap();
        // The middle of the curve (0.5) maps to 0.8 on every colour.
        let i = ((8 * 17 + 8) * 17 + 8) * 3;
        assert!((t.data[i] - 0.8).abs() < 0.03 && (t.data[i + 2] - 0.8).abs() < 0.03, "{}", t.data[i]);
        let mut big = String::from("LUT_3D_SIZE 65\n");
        for b in 0..65 {
            for g in 0..65 {
                for r in 0..65 {
                    big += &format!("{} {} {}\n", r as f32 / 64.0, g as f32 / 64.0, b as f32 / 64.0);
                }
            }
        }
        let t = parse_lut(&big, "big").unwrap();
        assert_eq!(t.size, 33);
        assert!((t.data[t.data.len() - 3] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn built_in_tables_exist() {
        for (id, _) in BUILTIN_LUTS {
            assert!(builtin_lut(id).is_some());
        }
        assert!(builtin_lut("nope").is_none());
    }
}
