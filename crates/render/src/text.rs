use std::path::PathBuf;

/// A small picture with see-through parts, such as a line of text.
pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    pub pixels: Vec<u8>,
}

pub struct Font(fontdue::Font);

/// One letter drawn at one size.
pub struct Glyph {
    pub w: usize,
    pub h: usize,
    /// Distance from the pen to the left edge, and from the baseline up to the bottom edge.
    pub xmin: i32,
    pub ymin: i32,
    pub advance: f32,
    /// How much of each pixel the letter covers, 0 to 255, row by row.
    pub cover: Vec<u8>,
}

/// The folders the computer keeps its fonts in.
pub fn font_dirs() -> Vec<PathBuf> {
    if cfg!(target_os = "macos") {
        let own = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Fonts"));
        return ["/System/Library/Fonts/Supplemental", "/System/Library/Fonts", "/Library/Fonts"].iter().map(PathBuf::from).chain(own).collect();
    }
    let windows = std::env::var("WINDIR").unwrap_or_else(|_| "C:/Windows".into());
    let own = std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("Microsoft/Windows/Fonts"));
    [PathBuf::from(format!("{windows}/Fonts"))].into_iter().chain(own).collect()
}

/// What a Windows font file is called on a Mac: the same font, or the nearest one macOS comes with.
fn mac_name(file: &str) -> Option<&'static str> {
    Some(match file.to_lowercase().as_str() {
        "segoeui.ttf" | "segoeuil.ttf" | "calibri.ttf" => "Arial.ttf",
        "segoeuib.ttf" | "seguisb.ttf" | "calibrib.ttf" | "arialbd.ttf" => "Arial Bold.ttf",
        "segoeuii.ttf" | "calibrii.ttf" | "ariali.ttf" => "Arial Italic.ttf",
        "segoeuiz.ttf" | "calibriz.ttf" | "arialbi.ttf" => "Arial Bold Italic.ttf",
        "ariblk.ttf" | "seguibl.ttf" => "Arial Black.ttf",
        "times.ttf" => "Times New Roman.ttf",
        "timesbd.ttf" => "Times New Roman Bold.ttf",
        "timesi.ttf" => "Times New Roman Italic.ttf",
        "timesbi.ttf" => "Times New Roman Bold Italic.ttf",
        "georgiab.ttf" => "Georgia Bold.ttf",
        "georgiai.ttf" => "Georgia Italic.ttf",
        "georgiaz.ttf" => "Georgia Bold Italic.ttf",
        "verdanab.ttf" => "Verdana Bold.ttf",
        "verdanai.ttf" => "Verdana Italic.ttf",
        "verdanaz.ttf" => "Verdana Bold Italic.ttf",
        "tahomabd.ttf" => "Tahoma Bold.ttf",
        "trebuc.ttf" => "Trebuchet MS.ttf",
        "trebucbd.ttf" => "Trebuchet MS Bold.ttf",
        "trebucit.ttf" => "Trebuchet MS Italic.ttf",
        "trebucbi.ttf" => "Trebuchet MS Bold Italic.ttf",
        "cour.ttf" | "consola.ttf" => "Courier New.ttf",
        "courbd.ttf" | "consolab.ttf" => "Courier New Bold.ttf",
        "couri.ttf" | "consolai.ttf" => "Courier New Italic.ttf",
        "courbi.ttf" | "consolaz.ttf" => "Courier New Bold Italic.ttf",
        _ => return None,
    })
}

impl Font {
    pub fn from_bytes(data: &[u8]) -> Option<Font> {
        fontdue::Font::from_bytes(data, fontdue::FontSettings::default()).ok().map(Font)
    }

    /// The name stored in the font itself, when it has one.
    pub fn name(&self) -> Option<String> {
        self.0.name().map(str::to_string)
    }

    /// A font by its file name in the computer's font folders, such as "segoeuib.ttf".
    pub fn named(file: &str) -> Option<Font> {
        let names = [Some(file), if cfg!(target_os = "macos") { mac_name(file) } else { None }];
        let dirs = font_dirs();
        names.into_iter().flatten().flat_map(|n| dirs.iter().map(move |d| d.join(n))).find_map(|p| std::fs::read(p).ok()).and_then(|d| Font::from_bytes(&d))
    }

    /// A font that is already on this computer.
    pub fn system() -> Option<Font> {
        let windows = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        let candidates = [
            format!("{windows}\\Fonts\\segoeuib.ttf"),
            format!("{windows}\\Fonts\\arialbd.ttf"),
            format!("{windows}\\Fonts\\arial.ttf"),
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf".to_string(),
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf".to_string(),
        ];
        candidates.iter().find_map(|p| std::fs::read(p).ok()).and_then(|d| Font::from_bytes(&d))
    }

    pub fn glyph(&self, ch: char, px: f32) -> Glyph {
        let (m, cover) = self.0.rasterize(ch, px.clamp(2.0, 4000.0));
        Glyph { w: m.width, h: m.height, xmin: m.xmin, ymin: m.ymin, advance: m.advance_width, cover }
    }

    pub fn advance(&self, ch: char, px: f32) -> f32 {
        self.0.metrics(ch, px.clamp(2.0, 4000.0)).advance_width
    }

    /// Distance from the top of a line to its baseline.
    pub fn ascent(&self, px: f32) -> f32 {
        self.0.horizontal_line_metrics(px).map_or(px * 0.8, |m| m.ascent)
    }

    /// How tall a line is at this size.
    pub fn line_height(&self, px: f32) -> f32 {
        self.0.horizontal_line_metrics(px).map_or(px * 1.2, |m| m.new_line_size)
    }

    /// How wide a line of text is when its letters are `px` pixels tall.
    pub fn width(&self, text: &str, px: f32) -> f32 {
        text.chars().map(|ch| self.0.metrics(ch, px.clamp(4.0, 2000.0)).advance_width).sum()
    }

    /// Draw text with letters `px` pixels tall. Lines are centred under each other.
    pub fn draw(&self, text: &str, px: f32, color: [u8; 3]) -> Bitmap {
        self.draw_aligned(text, px, color, 0.5, 1.0)
    }

    /// Like `draw`, with the lines lined up to the left (0), centre (0.5) or right (1), and a line spacing (1 is normal).
    pub fn draw_aligned(&self, text: &str, px: f32, color: [u8; 3], align: f32, spacing: f32) -> Bitmap {
        let px = px.clamp(4.0, 2000.0);
        let line = self.0.horizontal_line_metrics(px);
        let ascent = line.map_or(px * 0.8, |m| m.ascent);
        let line_height = line.map_or(px * 1.2, |m| m.new_line_size) * spacing.max(0.3);
        let lines: Vec<&str> = text.split('\n').collect();
        let width_of = |s: &str| s.chars().map(|ch| self.0.metrics(ch, px).advance_width).sum::<f32>();
        let pad = (px * 0.15).ceil();
        let w = (lines.iter().map(|l| width_of(l)).fold(0.0, f32::max) + pad * 2.0).ceil().max(1.0) as u32;
        let h = (line_height * lines.len() as f32 + pad * 2.0).ceil().max(1.0) as u32;
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        for px4 in pixels.chunks_exact_mut(4) {
            px4[..3].copy_from_slice(&color);
        }
        for (i, text) in lines.iter().enumerate() {
            let mut pen = pad + (w as f32 - pad * 2.0 - width_of(text)) * align.clamp(0.0, 1.0);
            let baseline = pad + ascent + line_height * i as f32;
            for ch in text.chars() {
                let (m, cover) = self.0.rasterize(ch, px);
                let gx = (pen + m.xmin as f32).round() as i64;
                let gy = (baseline - m.height as f32 - m.ymin as f32).round() as i64;
                for row in 0..m.height {
                    for col in 0..m.width {
                        let (x, y) = (gx + col as i64, gy + row as i64);
                        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                            continue;
                        }
                        let a = &mut pixels[((y as u32 * w + x as u32) * 4 + 3) as usize];
                        *a = (*a).max(cover[row * m.width + col]);
                    }
                }
                pen += m.advance_width;
            }
        }
        Bitmap { w, h, pixels }
    }
}

/// "#RRGGBB" or "#RGB" to red, green, blue. Anything else is white.
pub fn parse_color(s: &str) -> [u8; 3] {
    let h = s.trim().trim_start_matches('#');
    let v = |i: usize, n: usize| u8::from_str_radix(h.get(i..i + n).unwrap_or(""), 16).ok();
    match h.len() {
        6 => match (v(0, 2), v(2, 2), v(4, 2)) {
            (Some(r), Some(g), Some(b)) => [r, g, b],
            _ => [255; 3],
        },
        3 => match (v(0, 1), v(1, 1), v(2, 1)) {
            (Some(r), Some(g), Some(b)) => [r * 17, g * 17, b * 17],
            _ => [255; 3],
        },
        _ => [255; 3],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_parse() {
        assert_eq!(parse_color("#FFC83D"), [255, 200, 61]);
        assert_eq!(parse_color("#fff"), [255, 255, 255]);
        assert_eq!(parse_color("nonsense"), [255, 255, 255]);
    }

    #[test]
    fn text_makes_visible_pixels() {
        let Some(font) = Font::system() else { return };
        let b = font.draw("Lara\nsecond line", 40.0, [255, 0, 0]);
        assert!(b.w > 40 && b.h > 80);
        assert!(b.pixels.chunks_exact(4).any(|p| p[3] > 200));
        assert!(b.pixels.chunks_exact(4).all(|p| p[0] == 255 && p[1] == 0));
    }
}
