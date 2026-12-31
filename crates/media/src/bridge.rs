//! The go-between for commands that need the outside world. The engine itself never touches a file or
//! looks at a picture, so for those commands this module reads files, draws the picture, listens to
//! sound and fills the answers into the command's settings before it runs ("before"), and writes the
//! files a command asks for after it has run ("after").

use crate::analysis;
use crate::ffmpeg;
use crate::speech;
use crate::picture::{find_lut, grade_of, Picture};
use crate::sound::Sounds;
use lara_core::grade as gdata;
use lara_core::model::{Grade, LutEntry, Project, TrackKind};
use lara_core::time::{secs, to_secs, Tick};
use lara_core::Session;
use lara_render::{apply_grade, bake_grade, compute_scopes, parse_color, Font, GradeCtx, Img, Lut, SPACES};
use serde_json::{json, Value};
use std::io::Write;
use std::process::Stdio;

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|_| format!("Lara could not read the file {path}."))
}

/// A picture the size of the preview: smaller than the project's own size, for speed.
fn small_picture(p: &Project) -> Picture {
    let (w, h) = (p.seq.width as f64, p.seq.height as f64);
    let k = (960.0 / w.max(h)).min(1.0);
    Picture::new(((w * k) as u32).max(2) & !1, ((h * k) as u32).max(2) & !1)
}

fn clip_of(s: &Session, params: &Value) -> Option<u64> {
    let first_picture = || s.selection.iter().copied().find(|c| s.project.seq.find(*c).map_or(false, |(ti, _)| s.project.seq.tracks[ti].kind == TrackKind::Video));
    params.get("clip").and_then(Value::as_u64).or_else(first_picture)
}

/// "00:00:05:12" (or "5:12") to seconds, at the project's frame rate.
fn timecode(text: &str, fps: f64) -> Option<f64> {
    let parts: Vec<f64> = text.split([':', ';', '.']).map(|x| x.trim().parse::<f64>()).collect::<Result<_, _>>().ok()?;
    let (frames, rest) = parts.split_last()?;
    let mut total = 0.0;
    for p in rest {
        total = total * 60.0 + p;
    }
    Some(total + frames / fps)
}

fn at_time(s: &Session, params: &Value, key: &str) -> Option<Tick> {
    let fps = s.project.seq.fps;
    if let Some(t) = params.get(key).and_then(Value::as_f64) {
        return Some(fps.snap(secs(t)));
    }
    None
}

struct Stats {
    mean: [f64; 3],
    luma_lin: f64,
    luma_std: f64,
    sat: f64,
}

fn stats(px: &[u8]) -> Stats {
    let n = (px.len() / 4).max(1) as f64;
    let (mut sum, mut lin, mut sq, mut sat) = ([0.0f64; 3], 0.0, 0.0, 0.0);
    let mut lumas = Vec::with_capacity(px.len() / 4);
    for p in px.chunks_exact(4) {
        let (r, g, b) = (p[0] as f64 / 255.0, p[1] as f64 / 255.0, p[2] as f64 / 255.0);
        sum[0] += r;
        sum[1] += g;
        sum[2] += b;
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        lin += l.powf(2.2);
        lumas.push(l);
        let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
        sat += if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
    }
    let mean_l = lumas.iter().sum::<f64>() / n;
    for l in &lumas {
        sq += (l - mean_l).powi(2);
    }
    Stats { mean: [sum[0] / n, sum[1] / n, sum[2] / n], luma_lin: lin / n, luma_std: (sq / n).sqrt(), sat: sat / n }
}

/// How to change the controls so `cur` looks like `reference`.
fn match_values(reference: &Stats, cur: &Stats) -> Value {
    let ratio = |a: f64, b: f64| (a / b.max(1e-4)).max(1e-4);
    let exposure = ratio(reference.luma_lin, cur.luma_lin).log2().clamp(-2.0, 2.0);
    let contrast = ((ratio(reference.luma_std, cur.luma_std) - 1.0) * 100.0 / 0.8).clamp(-60.0, 60.0);
    let rb = ratio(ratio(reference.mean[0], reference.mean[2]), ratio(cur.mean[0], cur.mean[2]));
    let temperature = ((rb - 1.0) / 0.5 * 100.0).clamp(-100.0, 100.0);
    let gb = |s: &Stats| s.mean[1] / ((s.mean[0] + s.mean[2]) / 2.0).max(1e-4);
    let tint = (-(ratio(gb(reference), gb(cur)) - 1.0) / 0.2 * 100.0).clamp(-100.0, 100.0);
    let saturation = (ratio(reference.sat, cur.sat) * 100.0).clamp(0.0, 200.0);
    json!({ "exposure": exposure, "contrast": contrast, "temperature": temperature, "tint": tint, "saturation": saturation })
}

fn per_channel(px: &[u8], w: usize, h: usize, columns: usize) -> Value {
    let columns = columns.clamp(1, w);
    let mut cols = vec![];
    for c in 0..columns {
        let (x0, x1) = (c * w / columns, ((c + 1) * w / columns).max(c * w / columns + 1));
        let mut lo = [255u8; 4];
        let mut hi = [0u8; 4];
        let mut sum = [0u64; 4];
        let mut n = 0u64;
        for y in 0..h {
            for x in x0..x1.min(w) {
                let i = (y * w + x) * 4;
                let l = (0.2126 * px[i] as f32 + 0.7152 * px[i + 1] as f32 + 0.0722 * px[i + 2] as f32).round() as u8;
                for (k, v) in [px[i], px[i + 1], px[i + 2], l].into_iter().enumerate() {
                    lo[k] = lo[k].min(v);
                    hi[k] = hi[k].max(v);
                    sum[k] += v as u64;
                }
                n += 1;
            }
        }
        let pct = |v: u8| (v as f64 / 255.0 * 1000.0).round() / 10.0;
        let ch = |k: usize| json!({ "min": pct(lo[k]), "max": pct(hi[k]), "mean": (sum[k] as f64 / n.max(1) as f64 / 255.0 * 1000.0).round() / 10.0 });
        cols.push(json!({ "column": c, "red": ch(0), "green": ch(1), "blue": ch(2), "brightness": ch(3) }));
    }
    json!(cols)
}

fn scope_summary(px: &[u8], w: usize, h: usize, params: &Value) -> Value {
    let wanted: Vec<String> = match params.get("scopes") {
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        Some(Value::String(t)) => serde_json::from_str(t).unwrap_or_else(|_| vec![t.clone()]),
        _ => vec!["waveform".into(), "parade".into(), "histogram".into(), "vectorscopeYuv".into(), "vectorscopeHls".into()],
    };
    let columns = params.get("columns").and_then(Value::as_u64).unwrap_or(8) as usize;
    let peaks = params.get("peaks").and_then(Value::as_u64).unwrap_or(8) as usize;
    let sc = compute_scopes(px, w, h, 128);
    let total = sc.pixels.max(1) as f64;
    let names = ["red", "green", "blue", "brightness"];
    let mut out = serde_json::Map::new();
    let has = |n: &str| wanted.iter().any(|x| x == n);
    if has("waveform") || has("parade") {
        out.insert("columns".into(), per_channel(px, w, h, columns));
    }
    if has("histogram") {
        let mut hist = serde_json::Map::new();
        for (k, name) in names.iter().enumerate() {
            let bins = &sc.hist[k];
            let mean = bins.iter().enumerate().map(|(v, c)| v as f64 * *c as f64).sum::<f64>() / total;
            let mut top: Vec<(usize, u32)> = bins.iter().copied().enumerate().collect();
            top.sort_by(|a, b| b.1.cmp(&a.1));
            let at_pct = |p: f64| {
                let (mut acc, target) = (0.0, p * total);
                bins.iter().position(|c| { acc += *c as f64; acc >= target }).unwrap_or(255)
            };
            hist.insert((*name).into(), json!({
                "mean": (mean / 255.0 * 1000.0).round() / 10.0,
                "p1": at_pct(0.01), "p50": at_pct(0.5), "p99": at_pct(0.99),
                "clippedBlack": (bins[0] as f64 / total * 10000.0).round() / 100.0,
                "clippedWhite": (bins[255] as f64 / total * 10000.0).round() / 100.0,
                "peaks": top.iter().take(peaks.min(16)).filter(|(_, c)| *c > 0).map(|(v, c)| json!({"level": v, "percent": (*c as f64 / total * 10000.0).round() / 100.0})).collect::<Vec<_>>(),
            }));
        }
        out.insert("histogram".into(), Value::Object(hist));
    }
    if has("vectorscopeYuv") || has("vectorscopeHls") {
        // Average colour: how far from neutral and in which direction.
        let st = stats(px);
        let (r, g, b) = (st.mean[0], st.mean[1], st.mean[2]);
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let (cb, cr) = ((b - y) / 1.8556, (r - y) / 1.5748);
        let angle = cr.atan2(cb).to_degrees().rem_euclid(360.0);
        out.insert("vectorscope".into(), json!({
            "averageColourStrength": ((cb * cb + cr * cr).sqrt() * 1000.0).round() / 10.0,
            "averageColourAngleDegrees": angle.round(),
            "meanSaturationPercent": (st.sat * 1000.0).round() / 10.0,
        }));
    }
    Value::Object(out)
}

/// Raw scope data for the scope panel: columns (u32), four waveform planes, four histograms (u32 each), two vectorscopes.
pub fn scope_bytes(project: &Project, t: Tick, columns: usize) -> Vec<u8> {
    let mut pic = small_picture(project);
    let (w, h) = pic.size();
    let px = pic.frame(project, t).to_vec();
    let sc = compute_scopes(&px, w as usize, h as usize, columns);
    let mut out = (sc.columns as u32).to_le_bytes().to_vec();
    out.extend(&sc.wave);
    for plane in &sc.hist {
        for v in plane {
            out.extend(v.to_le_bytes());
        }
    }
    out.extend(&sc.vec_yuv);
    out.extend(&sc.vec_hls);
    out
}

fn frame_of(project: &Project, t: Tick) -> (Vec<u8>, usize, usize) {
    let mut pic = small_picture(project);
    let (w, h) = pic.size();
    let px = pic.frame(project, t).to_vec();
    (px, w as usize, h as usize)
}

/// Bake the grade (and the colour tables around it) of a clip into one table.
fn bake_clip(project: &Project, g: &Grade, size: usize) -> LutEntry {
    let (value, on, curve) = grade_of(g);
    let graded = bake_grade(&GradeCtx { value: &value, on: &on, curve: &curve }, size);
    let mut cache = std::collections::HashMap::new();
    let input = g.input_lut.as_deref().and_then(|s| find_lut(&mut cache, project, s));
    let look = g.look.as_deref().and_then(|s| find_lut(&mut cache, project, s));
    let amount = (g.look_amount / 100.0) as f32;
    let id = Lut::identity(size);
    let mut data = Vec::with_capacity(id.data.len());
    for p in id.data.chunks_exact(3) {
        let mut c = [p[0], p[1], p[2]];
        if let Some(l) = &input {
            c = l.sample(c);
        }
        c = graded.sample(c);
        if let Some(l) = &look {
            let o = l.sample(c);
            for k in 0..3 {
                c[k] += (o[k] - c[k]) * amount;
            }
        }
        data.extend(c);
    }
    LutEntry { id: String::new(), name: "Lara grade".into(), size, data }
}

fn thumbnails(s: &Session, params: &Value) -> Result<Value, String> {
    let path = params.get("path").and_then(Value::as_str).ok_or("Say where to save the image.")?;
    let t = s.playhead;
    let (px, w, h) = frame_of(&s.project, t);
    let folder = params.get("folder").and_then(Value::as_str);
    let names: Option<Vec<String>> = params.get("names").and_then(|v| if let Some(t) = v.as_str() { serde_json::from_str(t).ok() } else { serde_json::from_value(v.clone()).ok() });
    let looks: Vec<&gdata::Look> = gdata::LOOKS.iter().filter(|l| folder.map_or(true, |f| f.eq_ignore_ascii_case(l.folder)) && names.as_ref().map_or(true, |n| n.iter().any(|x| x.eq_ignore_ascii_case(l.name)))).collect();
    if looks.is_empty() {
        return Err("No looks match.".into());
    }
    let tile_w = params.get("width").and_then(Value::as_u64).unwrap_or(160).clamp(40, 640) as usize;
    let tile_h = (tile_w * h / w).max(1);
    let cols = params.get("columns").and_then(Value::as_u64).unwrap_or(4).clamp(1, 12) as usize;
    let rows = (looks.len() + cols - 1) / cols;
    let (sw, sh) = (cols * tile_w, rows * (tile_h + 18));
    let mut sheet = vec![20u8; sw * sh * 4];
    for i in 0..sw * sh {
        sheet[i * 4 + 3] = 255;
    }
    let font = Font::system();
    for (i, look) in looks.iter().enumerate() {
        // Shrink the frame to a tile, then apply the look to it.
        let mut tile = vec![0u8; tile_w * tile_h * 4];
        for y in 0..tile_h {
            for x in 0..tile_w {
                let (sx, sy) = (x * w / tile_w, y * h / tile_h);
                tile[(y * tile_w + x) * 4..(y * tile_w + x) * 4 + 4].copy_from_slice(&px[(sy * w + sx) * 4..(sy * w + sx) * 4 + 4]);
            }
        }
        let mut g = Grade::default();
        for (k, v) in look.values {
            g.values.insert(k.to_string(), *v);
        }
        for (k, pts) in look.curves {
            g.curves.insert(k.to_string(), pts.to_vec());
        }
        let (value, on, curve) = grade_of(&g);
        apply_grade(&mut Img { w: tile_w, h: tile_h, px: &mut tile }, &GradeCtx { value: &value, on: &on, curve: &curve });
        let (ox, oy) = ((i % cols) * tile_w, (i / cols) * (tile_h + 18));
        for y in 0..tile_h {
            let d = ((oy + y) * sw + ox) * 4;
            sheet[d..d + tile_w * 4].copy_from_slice(&tile[y * tile_w * 4..(y + 1) * tile_w * 4]);
        }
        if let Some(f) = &font {
            let label = f.draw(look.name, 11.0, parse_color("#F1F1EE").map(|c| c));
            for y in 0..label.h.min(18) as usize {
                for x in 0..label.w.min(tile_w as u32) as usize {
                    let a = label.pixels[(y * label.w as usize + x) * 4 + 3] as u32;
                    if a > 0 {
                        let d = ((oy + tile_h + y) * sw + ox + x) * 4;
                        for k in 0..3 {
                            sheet[d + k] = ((label.pixels[(y * label.w as usize + x) * 4 + k] as u32 * a + sheet[d + k] as u32 * (255 - a)) / 255) as u8;
                        }
                    }
                }
            }
        }
    }
    let mut child = ffmpeg::tool("ffmpeg")
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{sw}x{sh}"), "-i", "-", "-frames:v", "1", path])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Lara could not start FFmpeg to write the image ({e})."))?;
    child.stdin.take().unwrap().write_all(&sheet).map_err(|e| e.to_string())?;
    if !child.wait().map_err(|e| e.to_string())?.success() {
        return Err("Lara could not write the image.".into());
    }
    Ok(json!({ "done": true, "count": looks.len() }))
}

/// Draw a graphic template on a plain dark picture and save it as a png.
fn template_picture(s: &Session, which: &str, width: u32, path: &str) -> Result<(), String> {
    let mut tmp = Session::new("Template");
    tmp.project.templates = s.project.templates.clone();
    let made = tmp.run("graphics.pack.apply", &json!({ "template": which, "time": 0.0 })).map_err(|e| e.0)?;
    let clip = made["clip"].as_u64().ok_or("The template could not be drawn.")?;
    let (sw, sh) = (tmp.project.seq.width as f64, tmp.project.seq.height as f64);
    let (w, h) = (width & !1, ((width as f64 * sh / sw) as u32) & !1);
    let mid = tmp.project.seq.clip(clip).map(|c| c.start + c.dur / 3).unwrap_or(0);
    let mut pic = Picture::new(w.max(2), h.max(2));
    let mut px = pic.frame(&tmp.project, mid).to_vec();
    // A plain dark grey picture under it, so light and dark templates both show.
    for p in px.chunks_exact_mut(4) {
        if p[3] < 255 {
            let a = p[3] as u32;
            for k in 0..3 {
                p[k] = ((p[k] as u32 * a + 43 * (255 - a)) / 255) as u8;
            }
            p[3] = 255;
        }
    }
    let mut child = ffmpeg::tool("ffmpeg")
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-i", "-", "-frames:v", "1", path])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Lara could not start FFmpeg to write the image ({e})."))?;
    child.stdin.take().unwrap().write_all(&px).map_err(|e| e.to_string())?;
    if !child.wait().map_err(|e| e.to_string())?.success() {
        return Err("Lara could not write the image.".into());
    }
    Ok(())
}

const BACKSLASH: char = '\\';

/// A path written with forward slashes, which every tool Lara uses accepts.
fn slashes(p: &std::path::Path) -> String {
    p.to_string_lossy().replace(BACKSLASH, "/")
}

/// Fill in what a command needs from outside the engine.
pub fn before(s: &Session, sounds: &Sounds, id: &str, params: &Value) -> Result<Value, String> {
    let mut p = if params.is_object() { params.clone() } else { json!({}) };
    if analysis::needs_listening(id) {
        return Ok(analysis::enrich(s, sounds, id, &p));
    }
    let path = p.get("path").and_then(Value::as_str).map(str::to_string);
    match id {
        "file.export-frame" => {
            let format = p.get("format").and_then(Value::as_str).unwrap_or("png");
            let ext = if format == "jpeg" { "jpg" } else { format };
            let mut out = path.clone().unwrap_or_else(|| {
                let dir = s.path.as_deref().and_then(|x| std::path::Path::new(x).parent().map(|d| d.to_path_buf())).unwrap_or_else(std::env::temp_dir);
                dir.join(format!("{}_frame.{ext}", s.project.name.replace(|c: char| c == '/' || c == '\\' || c == ':', "_"))).to_string_lossy().to_string()
            });
            if !out.to_lowercase().ends_with(&format!(".{ext}")) && !(ext == "jpg" && out.to_lowercase().ends_with(".jpeg")) && !(ext == "tiff" && out.to_lowercase().ends_with(".tif")) {
                out = format!("{out}.{ext}");
            }
            let source = p.get("target").and_then(Value::as_str) == Some("source");
            if source {
                let mid = p.get("item").and_then(Value::as_u64).or_else(|| s.source.as_ref().map(|x| x.media)).ok_or("Say which library file (item).")?;
                let m = s.project.media(mid).ok_or("That file is not in the library.")?;
                let at = p.get("time").and_then(Value::as_f64).or_else(|| s.source.as_ref().map(|x| to_secs(x.playhead))).unwrap_or(0.0).clamp(0.0, to_secs(m.duration));
                let status = ffmpeg::tool("ffmpeg").args(["-y", "-v", "error", "-ss", &format!("{at:.3}"), "-i", &m.path, "-frames:v", "1", &out]).status().map_err(|e| format!("Lara could not start FFmpeg to write the picture ({e})."))?;
                if !status.success() {
                    return Err("Lara could not write the picture.".into());
                }
            } else {
                let t = at_time(s, &p, "time").unwrap_or(s.playhead);
                let (w, h) = (s.project.seq.width & !1, s.project.seq.height & !1);
                let mut pic = Picture::new(w, h);
                let px = pic.frame(&s.project, t).to_vec();
                let mut child = ffmpeg::tool("ffmpeg")
                    .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-i", "-", "-frames:v", "1", &out])
                    .stdin(Stdio::piped())
                    .spawn()
                    .map_err(|e| format!("Lara could not start FFmpeg to write the picture ({e})."))?;
                child.stdin.take().unwrap().write_all(&px).map_err(|e| e.to_string())?;
                if !child.wait().map_err(|e| e.to_string())?.success() {
                    return Err("Lara could not write the picture.".into());
                }
            }
            p["path"] = json!(out);
            p["done"] = json!(true);
            if p.get("import").and_then(Value::as_bool) == Some(true) {
                p["info"] = ffmpeg::probe(&out)?;
            }
        }
        "clip.create-multicam" | "clip.merge-clips" | "clip.synchronize" if p.get("method").and_then(Value::as_str) == Some("audio") && p.get("offsets").is_none() => {
            let files = lara_core::commands::multicam::sync_media(s, id, &p).map_err(|e| e.0)?;
            if files.len() < 2 {
                return Err("There have to be at least two files to line up by sound.".into());
            }
            let media: Vec<&lara_core::model::Media> = files.iter().filter_map(|m| s.project.media(*m)).collect();
            if let Some(m) = media.iter().find(|m| !m.has_audio) {
                return Err(format!("\"{}\" has no sound to line up by.", m.name));
            }
            let paths: Vec<String> = media.iter().map(|m| m.path.clone()).collect();
            let names: Vec<String> = media.iter().map(|m| m.name.clone()).collect();
            let found = crate::sync::offsets(&paths, &names)?;
            let mut map = serde_json::Map::new();
            for (m, o) in media.iter().zip(found) {
                map.insert(m.id.to_string(), json!(o));
            }
            p["offsets"] = Value::Object(map);
        }
        "multicam.grid" => {
            let c = lara_core::commands::multicam::one_clip(s, &p).map_err(|e| e.0)?;
            let clip = s.project.seq.clip(c).ok_or("That clip is no longer on the timeline.")?;
            let mc = clip.multicam.as_ref().ok_or("That clip is not a multicam clip.")?;
            let t = at_time(s, &p, "time").unwrap_or(s.playhead);
            if let Some(out) = p.get("path").and_then(Value::as_str) {
                let scale = p.get("playbackScale").and_then(Value::as_f64).unwrap_or(0.5).clamp(0.25, 1.0);
                let playing = p.get("playing").and_then(Value::as_bool) == Some(true);
                let width = p.get("cellPixels").and_then(Value::as_u64).map(|x| x as u32).unwrap_or_else(|| crate::multicam::Grid::auto_width(&s.mc, mc.angles.len(), playing, scale));
                let (px, w, h) = crate::multicam::Grid::default().render(&s.project, clip, &s.mc, t, width).ok_or("The grid could not be drawn.")?;
                let mut child = ffmpeg::tool("ffmpeg")
                    .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-i", "-", "-frames:v", "1", out])
                    .stdin(Stdio::piped())
                    .spawn()
                    .map_err(|e| format!("Lara could not start FFmpeg to write the image ({e})."))?;
                child.stdin.take().unwrap().write_all(&px).map_err(|e| e.to_string())?;
                if !child.wait().map_err(|e| e.to_string())?.success() {
                    return Err("Lara could not write the image.".into());
                }
                p["done"] = json!(true);
            }
        }
        "media.status" | "media.find-missing" | "media.link-media" | "media.offline-all" | "media.refresh-changed" => {
            let disk = crate::files::present(&s.project.media);
            if id == "media.status" {
                p["proxiesPresent"] = crate::files::proxies_present(&s.project.media);
            }
            if id == "media.refresh-changed" {
                // Read again the files whose size or time of change is not what it was when they were brought in.
                let mut infos = serde_json::Map::new();
                for m in &s.project.media {
                    let (Some(stamp), Some(now)) = (m.stamp, crate::files::stat(&m.path)) else { continue };
                    if stamp != now {
                        infos.insert(m.id.to_string(), crate::files::file_info(&m.path)?);
                    }
                }
                p["infos"] = Value::Object(infos);
            }
            p["present"] = disk;
        }
        "media.relink" | "media.replace-footage" | "media.reconnect-full-res" => {
            let target = path.as_deref().ok_or("Say where the file is now.")?;
            p["info"] = crate::files::file_info(target)?;
            if id == "media.relink" && p.get("relinkOthers").and_then(Value::as_bool) != Some(false) {
                let disk = crate::files::present(&s.project.media);
                let lost = lara_core::commands::media::lost_files(s, &disk);
                let item = p.get("item").and_then(Value::as_u64).unwrap_or(0);
                p["others"] = crate::files::neighbours(&s.project.media, &lost, item, target);
            }
        }
        "media.auto-relink" => {
            let disk = crate::files::present(&s.project.media);
            let lost = lara_core::commands::media::lost_files(s, &disk);
            let get = |k: &str| p.get(k).and_then(Value::as_str).map(str::to_string);
            if get("from").is_none() && get("folder").is_none() {
                return Err("Say how to find them: from and to, or folder.".into());
            }
            p["found"] = crate::files::relink_candidates(&s.project.media, &lost, get("from").as_deref(), get("to").as_deref(), get("folder").as_deref());
        }
        "media.search" => {
            let folder = p.get("folder").and_then(Value::as_str).ok_or("Say where to look.")?.to_string();
            let exact = p.get("exactName").and_then(Value::as_bool) != Some(false);
            let wanted: Vec<(u64, String)> = match p.get("item").and_then(Value::as_u64) {
                Some(i) => s.project.media(i).map(|m| vec![(m.id, crate::files::name_of(&m.path))]).unwrap_or_default(),
                None => {
                    let disk = crate::files::present(&s.project.media);
                    let lost = lara_core::commands::media::lost_files(s, &disk);
                    s.project.media.iter().filter(|m| lost.contains(&m.id)).map(|m| (m.id, crate::files::name_of(&m.path))).collect()
                }
            };
            let found = crate::files::find_by_name(&folder, &wanted, exact);
            let mut list = vec![];
            for (item, paths) in found {
                for path in paths {
                    let (size, modified) = crate::files::stat(&path).unwrap_or((0, 0));
                    list.push(json!({ "item": item, "path": path, "size": size, "modified": modified }));
                }
            }
            p["results"] = json!(list);
        }
        "media.create-proxies" => {
            p["cacheDir"] = json!(crate::settings::cache_dir().to_string_lossy());
        }
        "sequence.render-in-to-out" | "sequence.render-effects-in-to-out" | "sequence.render-selection" | "sequence.render-audio" => {
            p["cacheDir"] = json!(slashes(&crate::settings::cache_dir().join("render")));
        }
        "media.attach-proxies" => {
            let mut paths: Vec<String> = vec![];
            if let Some(x) = path.clone() { paths.push(x); }
            match p.get("paths") {
                Some(Value::Array(a)) => paths.extend(a.iter().filter_map(|x| x.as_str().map(str::to_string))),
                Some(Value::String(t)) => paths.extend(serde_json::from_str::<Vec<String>>(t).unwrap_or_default()),
                _ => {}
            }
            let mut infos = serde_json::Map::new();
            for x in paths {
                infos.insert(x.clone(), crate::files::file_info(&x)?);
            }
            p["infos"] = Value::Object(infos);
        }
        "browse.roots" => {
            let mut places: Vec<Value> = vec![];
            if cfg!(windows) {
                for letter in b'A'..=b'Z' {
                    let root = format!("{}:/", letter as char);
                    if std::path::Path::new(&root).exists() {
                        places.push(json!({ "name": format!("{}:", letter as char), "path": root, "kind": "drive" }));
                    }
                }
            }
            if cfg!(target_os = "macos") {
                for e in std::fs::read_dir("/Volumes").into_iter().flatten().flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if !name.starts_with('.') {
                        places.push(json!({ "name": name, "path": e.path().to_string_lossy(), "kind": "drive" }));
                    }
                }
            }
            let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_default();
            for name in ["Desktop", "Documents", "Downloads", "Videos", "Movies", "Pictures", "Music"] {
                let dir = format!("{home}/{name}");
                if std::path::Path::new(&dir).is_dir() {
                    places.push(json!({ "name": name, "path": dir, "kind": "known" }));
                }
            }
            p["places"] = json!(places);
        }
        "browse.list" => {
            let dir = p.get("path").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| s.nav.path.clone());
            let rd = std::fs::read_dir(&dir).map_err(|_| format!("Lara could not open the folder {dir}."))?;
            let mut entries = vec![];
            for e in rd.flatten().take(5000) {
                let meta = e.metadata().ok();
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                let modified = meta.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                entries.push(json!({ "name": name, "path": slashes(&e.path()), "isDir": meta.as_ref().map_or(false, |m| m.is_dir()), "size": meta.as_ref().map_or(0, |m| m.len()), "modified": modified }));
            }
            p["entries"] = json!(entries);
            p["path"] = json!(dir);
        }
        "browse.navigate" | "browse.favorite" => {
            let target = p.get("path").and_then(Value::as_str).map(str::to_string).or_else(|| if id == "browse.favorite" { Some(s.nav.path.clone()) } else { None });
            if let Some(t) = target.filter(|t| !t.is_empty()) {
                p["exists"] = json!(std::path::Path::new(&t).is_dir());
            }
        }
        "browse.import" | "browse.open-in-source" | "file.import-image-sequence" | "edit.paste-media" | "file.import-from-media-browser" => {
            use lara_core::commands::browser as br;
            let given: Vec<String> = match p.get("paths") {
                Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
                Some(Value::String(t)) => serde_json::from_str(t).unwrap_or_default(),
                _ => match p.get("path").and_then(Value::as_str) { Some(x) => vec![x.to_string()], None => s.nav.selection.clone() },
            };
            let mut infos = serde_json::Map::new();
            if id == "file.import-image-sequence" {
                let me = path.clone().ok_or("Say which picture.")?.replace(BACKSLASH, "/");
                let dir = me.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_else(|| ".".into());
                let sibs: Vec<String> = std::fs::read_dir(&dir).map(|rd| rd.flatten().map(|e| slashes(&e.path())).collect()).unwrap_or_default();
                if let Some(q) = br::sequence_of(&me, &sibs) {
                    infos.insert(q.first.clone(), crate::files::file_info(&q.first)?);
                }
                p["siblings"] = json!(sibs);
            } else {
                // Folders stand for the media files inside them.
                let mut paths: Vec<String> = vec![];
                for g in given {
                    if std::path::Path::new(&g).is_dir() {
                        let mut inside: Vec<String> = std::fs::read_dir(&g).map(|rd| rd.flatten().filter(|e| e.path().is_file()).map(|e| slashes(&e.path())).filter(|f| matches!(br::kind_of(f, false), "video" | "audio" | "image")).collect()).unwrap_or_default();
                        inside.sort();
                        paths.extend(inside);
                    } else {
                        paths.push(g);
                    }
                }
                let as_seq = p.get("imageSequence").and_then(Value::as_bool).unwrap_or(s.prefs.browser.import_as_image_sequence) && id == "browse.import";
                let (seqs, rest) = if as_seq { br::sequences(&paths) } else { (vec![], paths.clone()) };
                let mut to_read: Vec<String> = seqs.iter().map(|q| q.first.clone()).collect();
                to_read.extend(rest);
                for f in to_read {
                    if s.project.media.iter().any(|m| m.path == f) {
                        continue;
                    }
                    // A file that cannot be read is left out; the command says which.
                    if let Ok(v) = crate::files::file_info(&f) {
                        infos.insert(f, v);
                    }
                }
                if id == "browse.import" || id == "edit.paste-media" || id == "file.import-from-media-browser" {
                    p["paths"] = json!(paths);
                }
            }
            p["infos"] = Value::Object(infos);
        }
        "file.new-bars-and-tone" | "file.new-black-video" | "file.new-color-matte" | "file.new-counting-leader" | "file.new-transparent-video" | "file.new-adjustment-layer" | "project.matte-color" => {
            let seq = &s.project.seq;
            let (kind, title, default_seconds) = match id {
                "file.new-bars-and-tone" => ("bars", "Bars and Tone", 10.0),
                "file.new-black-video" => ("black", "Black Video", 5.0),
                "file.new-counting-leader" => ("leader", "Counting Leader", 9.0),
                "file.new-transparent-video" => ("transparent", "Transparent Video", 5.0),
                "file.new-adjustment-layer" => ("adjustment", "Adjustment Layer", 5.0),
                _ => ("matte", "Color Matte", 5.0),
            };
            let color = p.get("color").and_then(Value::as_str).and_then(lara_core::commands::session::clean_color);
            let wanted_color = p.get("color").is_some();
            let mut seconds = p.get("seconds").and_then(Value::as_f64).unwrap_or(default_seconds);
            let mut title = title.to_string();
            let mut ready = !(wanted_color && color.is_none());
            if id == "project.matte-color" {
                let item = p.get("item").and_then(Value::as_u64).or_else(|| s.lib_sel.first().copied());
                match item.and_then(|i| s.project.media(i)) {
                    Some(m) if m.generated.as_deref().map_or(false, |g| g.starts_with("matte:")) => {
                        seconds = to_secs(m.duration);
                        title = m.name.clone();
                    }
                    _ => ready = false,
                }
            }
            if ready && seconds > 0.0 {
                let spec = crate::generate::Spec { kind, width: seq.width, height: seq.height, fps: seq.fps.as_f64(), seconds, color: color.as_deref().unwrap_or("#808080") };
                let path = crate::generate::make(&spec, &crate::keep::generated_dir(s), &title)?;
                p["made"] = json!({ "path": path, "info": crate::files::file_info(&path)? });
            }
        }
        "file.import-samples" => {
            let scene = p.get("scene").and_then(Value::as_str).unwrap_or("");
            if let Some(name) = lara_core::commands::session::DEMO_SCENES.iter().find(|x| x.eq_ignore_ascii_case(scene)) {
                let path = crate::generate::demo(name, &crate::keep::demo_dir())?;
                p["made"] = json!({ "path": path, "info": crate::files::file_info(&path)? });
            }
        }
        "file.open-sample-project" => {
            let mut made = serde_json::Map::new();
            for name in ["OceanSunset", "Aurora", "CityNight"] {
                let path = crate::generate::demo(name, &crate::keep::demo_dir())?;
                made.insert(name.to_string(), json!({ "path": path, "info": crate::files::file_info(&path)? }));
            }
            p["made"] = Value::Object(made);
        }
        "file.auto-save-now" => {
            p["dir"] = json!(crate::keep::autosave_dir(s));
            p["path"] = json!(crate::keep::autosave_path(s));
            p["keep"] = s.prefs.get("autosave.keep");
        }
        "file.auto-save-status" | "file.list-auto-saves" | "file.recovery-list" | "file.discard-recovery" | "file.recover" => {
            let dir = crate::keep::autosave_dir(s);
            let files = crate::keep::list_autosaves(&dir);
            p["dir"] = json!(dir);
            if id == "file.recover" {
                let chosen = match p.get("id").and_then(Value::as_str) {
                    Some(want) => files.iter().find(|f| f["id"] == json!(want)),
                    None => files.iter().filter(|f| f["newer"] == json!(true)).max_by_key(|f| f["modified"].as_u64().unwrap_or(0)),
                };
                if let Some(f) = chosen {
                    let path = f["path"].as_str().unwrap_or("");
                    p["text"] = json!(std::fs::read_to_string(path).map_err(|e| format!("Lara could not read the copy ({e})."))?);
                }
            }
            p["files"] = json!(files);
        }
        "file.revert" => {
            if let Some(path) = &s.path {
                p["text"] = json!(std::fs::read_to_string(path).map_err(|_| format!("Lara could not read {path}."))?);
            }
        }
        "file.templates" => {
            p["files"] = json!(crate::keep::list_templates());
        }
        "file.save-as-template" => {
            p["dir"] = json!(crate::keep::templates_dir());
        }
        "file.new-project-from-template" => {
            let which = p.get("template").and_then(Value::as_str).unwrap_or("").to_string();
            if lara_core::commands::session::builtin_template(&which).is_none() {
                let direct = std::path::PathBuf::from(&which);
                let named = std::path::PathBuf::from(crate::keep::templates_dir()).join(format!("{which}.lara"));
                let file = if direct.is_file() { Some(direct) } else if named.is_file() { Some(named) } else { None };
                if let Some(f) = file {
                    p["text"] = json!(std::fs::read_to_string(&f).map_err(|e| format!("Lara could not read the template ({e})."))?);
                }
            }
        }
        "file.media-properties" => {
            let list = lara_core::commands::footage::list_arg(&p, "items").unwrap_or_else(|| s.lib_sel.clone());
            let mut map = serde_json::Map::new();
            for i in list {
                if let Some(m) = s.project.media(i) {
                    if let Ok(d) = crate::keep::detail(&m.path) {
                        map.insert(i.to_string(), d);
                    }
                }
            }
            p["details"] = Value::Object(map);
        }
        "file.media-properties-file" => {
            p["details"] = crate::keep::detail(path.as_deref().ok_or("Say which file.")?)?;
        }
        "clip.update-metadata" => {
            let list = lara_core::commands::footage::list_arg(&p, "items").unwrap_or_else(|| s.lib_sel.clone());
            let mut infos = serde_json::Map::new();
            for i in list {
                if let Some(m) = s.project.media(i) {
                    infos.insert(i.to_string(), crate::files::file_info(&m.path)?);
                }
            }
            p["infos"] = Value::Object(infos);
        }
        "clip.extract-audio" | "clip.breakout-to-mono" => {
            let list = lara_core::commands::footage::list_arg(&p, "items").unwrap_or_else(|| s.lib_sel.clone());
            let mut made = vec![];
            for i in list {
                let Some(m) = s.project.media(i).filter(|m| m.has_audio && !m.offline) else { continue };
                let dir = p.get("dir").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| m.path.replace(BACKSLASH, "/").rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_else(|| ".".into()));
                let jobs: Vec<(&str, Option<u32>)> = if id == "clip.extract-audio" { vec![("sound", None)] } else { vec![("left", Some(0)), ("right", Some(1))] };
                for (label, ch) in jobs {
                    let out = crate::footage::write_sound(&m.path, &dir, label, ch)?;
                    made.push(json!({ "item": i, "channel": label, "path": out, "info": crate::files::file_info(&out)? }));
                }
            }
            p["made"] = json!(made);
        }
        "clip.scene-edit-detection" => {
            let sens = p.get("sensitivity").and_then(Value::as_f64).unwrap_or(50.0);
            let list: Vec<u64> = match p.get("clips").and_then(Value::as_array) {
                Some(a) => a.iter().filter_map(Value::as_u64).collect(),
                None => s.selection.clone(),
            };
            let mut scenes = serde_json::Map::new();
            for c in list {
                let Some(clip) = s.project.seq.clip(c) else { continue };
                let Some(m) = clip.media.and_then(|m| s.project.media(m)).filter(|m| m.kind == lara_core::model::MediaKind::Video && !m.offline) else { continue };
                let (from, to) = (to_secs(clip.src_in), to_secs(clip.src_in + clip.src_len(clip.dur)));
                scenes.insert(c.to_string(), json!(crate::footage::scene_changes(&m.path, from, to, sens)?));
            }
            p["scenes"] = Value::Object(scenes);
        }
        "clip.restore-captions-from-source" => {
            let cid = p.get("clip").and_then(Value::as_u64).or_else(|| s.selection.first().copied()).ok_or("Select a clip first.")?;
            let clip = s.project.seq.clip(cid).ok_or("That clip is no longer on the timeline.")?;
            let m = clip.media.and_then(|m| s.project.media(m)).filter(|m| !m.offline).ok_or("That clip's file is not there.")?;
            p["text"] = json!(crate::footage::embedded_subtitles(&m.path).map_err(|e| e.to_string())?);
        }
        "exchange.export-aaf" => {
            // Fail early, before anything is built, if this computer cannot write AAF files.
            crate::aaf::check()?;
        }
        "exchange.import-aaf" => {
            let file = path.clone().ok_or("Say which AAF file.")?;
            let desc = crate::aaf::read(&file)?;
            let mut infos = serde_json::Map::new();
            for t in desc["tracks"].as_array().into_iter().flatten() {
                for c in t["clips"].as_array().into_iter().flatten() {
                    let pth = c["path"].as_str().unwrap_or("");
                    if !pth.is_empty() && !infos.contains_key(pth) && std::path::Path::new(pth).is_file() {
                        if let Ok(i) = crate::ffmpeg::probe(pth) {
                            infos.insert(pth.to_string(), i);
                        }
                    }
                }
            }
            p["aaf"] = desc;
            p["infos"] = Value::Object(infos);
        }
        "effect.analyze" => {
            // Watch the part of the file the clip plays.
            let cid = p.get("clip").and_then(Value::as_u64).or_else(|| s.selection.first().copied()).ok_or("Say which clip (clip).")?;
            let eid = p.get("effect").and_then(Value::as_u64).ok_or("Say which effect.")?;
            let clip = s.project.seq.clip(cid).ok_or("That clip is no longer on the timeline.")?;
            let e = clip.effects.iter().find(|e| e.id == eid).ok_or("That effect is no longer on the clip.")?;
            let m = clip.media.and_then(|m| s.project.media(m)).filter(|m| m.kind == lara_core::model::MediaKind::Video && !m.offline).ok_or("This only works on a video file that is there.")?;
            let (from, to) = (to_secs(clip.src_in), to_secs(clip.src_in + clip.src_len(clip.dur)));
            let aspect = m.width.max(1) as f64 / m.height.max(1) as f64;
            let fps = m.fps.as_f64().max(1.0);
            let (rate, values) = if e.kind == "steady_shot" { crate::watch::camera_path(&m.path, fps, aspect, from, to)? } else { crate::watch::subject_path(&m.path, fps, aspect, from, to)? };
            p["result"] = json!({ "start": from, "rate": rate, "values": values });
        }
        "browse.probe" => {
            p["info"] = crate::files::file_info(path.as_deref().ok_or("Say which file.")?)?;
        }
        "cache.info" | "cache.clean" => {
            let mut list = vec![];
            for (kind, dir) in [("proxies", crate::settings::cache_dir().join("proxies")), ("speech", crate::speech::data_dir().join("speech")), ("recordings", crate::speech::data_dir().join("recordings")), ("models", crate::speech::data_dir().join("models"))] {
                if let Ok(rd) = std::fs::read_dir(&dir) {
                    for e in rd.flatten() {
                        if let Ok(m) = e.metadata() {
                            if m.is_file() {
                                list.push(json!({ "kind": kind, "path": e.path().to_string_lossy(), "size": m.len() }));
                            }
                        }
                    }
                }
            }
            p["cache"] = json!(list);
        }
        "voice.download-voices" => {
            if cfg!(windows) {
                let _ = std::process::Command::new("cmd").args(["/C", "start", "", "ms-settings:speech"]).spawn();
                p["opened"] = json!(true);
            } else if cfg!(target_os = "macos") {
                let _ = std::process::Command::new("open").arg("x-apple.systempreferences:com.apple.Accessibility-Settings.extension?SpokenContent").spawn();
                p["opened"] = json!(true);
            } else {
                return Err("Add voices in your system's settings.".into());
            }
        }
        "export.resolve" | "queue.add" => {
            // Which files are already where the export would go, and whether a folder was named.
            let raw = path.clone().unwrap_or_default();
            let dir = if !raw.is_empty() && std::path::Path::new(&raw).is_dir() {
                p["isDir"] = json!(true);
                raw.clone()
            } else {
                raw.rsplit_once(|c: char| c == '/' || c == BACKSLASH).map(|(d, _)| d.to_string()).unwrap_or_else(|| ".".into())
            };
            let existing: Vec<String> = std::fs::read_dir(&dir).map(|rd| rd.flatten().filter(|e| e.path().is_file()).map(|e| slashes(&e.path())).take(20000).collect()).unwrap_or_default();
            p["existing"] = json!(existing);
        }
        "help.system-report" => {
            let first_line = |tool: &str| ffmpeg::tool(tool).arg("-version").output().ok().and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(str::to_string));
            let build = ffmpeg::tool("ffmpeg").arg("-buildconf").output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
            p["system"] = json!({
                "os": std::env::consts::OS, "arch": std::env::consts::ARCH, "cpus": std::thread::available_parallelism().map_or(0, |n| n.get()),
                "ffmpeg": first_line("ffmpeg"), "ffprobe": first_line("ffprobe"), "ffmpegIsGpl": build.contains("--enable-gpl"),
                "settingsFolder": crate::settings::data_dir().to_string_lossy(), "cacheFolder": crate::settings::cache_dir().to_string_lossy(),
                "tempFolder": std::env::temp_dir().to_string_lossy(),
            });
        }
        "fonts.list" => {
            if p.get("system").and_then(Value::as_bool) != Some(false) {
                p["fonts"] = crate::settings::fonts_report();
            }
        }
        "graphics.new-from-file" => {
            let file = path.as_deref().ok_or("Say which file.")?;
            p["info"] = ffmpeg::probe(file)?;
        }
        "graphics.pack.install" => {
            if p.get("text").is_none() {
                p["text"] = json!(read(path.as_deref().ok_or("Say which file.")?)?);
            }
        }
        "graphics.pack.thumbnail" => {
            let which = p.get("template").and_then(Value::as_str).ok_or("Say which template.")?;
            let out = path.as_deref().ok_or("Say where to save the picture.")?;
            template_picture(s, which, p.get("width").and_then(Value::as_u64).unwrap_or(320).clamp(80, 1920) as u32, out)?;
            p["done"] = json!(true);
        }
        "mask.track" if p.get("clear").and_then(Value::as_bool) != Some(true) => {
            let c = lara_core::commands::masks::picture_clip(s, &p).map_err(|e| e.0)?;
            let i = lara_core::commands::masks::mask_index(s, c, &p).map_err(|e| e.0)?;
            let clip = s.project.seq.clip(c).ok_or("That clip is no longer on the timeline.")?;
            let m = &clip.masks[i];
            let media = clip.media.and_then(|id| s.project.media(id)).filter(|m| m.has_video && m.kind == lara_core::model::MediaKind::Video).ok_or("Only video can be followed. This clip is not a video.")?;
            let from = p.get("from").and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, to_secs(clip.dur));
            let to = p.get("to").and_then(Value::as_f64).unwrap_or(to_secs(clip.dur)).clamp(from, to_secs(clip.dur));
            let (src0, src1) = (to_secs(clip.src_in) + from * clip.speed, to_secs(clip.src_in) + to * clip.speed);
            let xs: Vec<f64> = m.vertices.iter().map(|v| v.p[0]).collect();
            let ys: Vec<f64> = m.vertices.iter().map(|v| v.p[1]).collect();
            let fold = |v: &[f64], f: fn(f64, f64) -> f64, z: f64| v.iter().copied().fold(z, f);
            let bbox = (fold(&xs, f64::min, 2.0), fold(&ys, f64::min, 2.0), fold(&xs, f64::max, -1.0), fold(&ys, f64::max, -1.0));
            let aspect = media.width.max(1) as f64 / media.height.max(1) as f64;
            let pts = crate::tracking::follow(&media.path, media.fps.as_f64(), aspect, src0, src1, bbox)?;
            p["points"] = json!(pts);
        }
        "lut.import" | "label.import-preset" | "fx-preset.import" | "captions.import" | "shortcut.import" | "export.preset.import" => {
            if p.get("text").is_none() {
                p["text"] = json!(read(path.as_deref().ok_or("Say which file.")?)?);
            }
        }
        "grade.set-input-lut" | "grade.set-look" => {
            if p.get("text").is_none() {
                if let Some(path) = &path {
                    p["text"] = json!(read(path)?);
                }
            }
        }
        "transcript.models" => {
            p["installed"] = json!(speech::installed_models());
        }
        "transcript.download-model" => {
            let m = p.get("model").and_then(Value::as_str).unwrap_or("tiny.en").to_string();
            if !lara_core::commands::MODEL_IDS.contains(&m.as_str()) {
                return Err(format!("There is no model called \"{m}\"."));
            }
            if !speech::model_path(&m).is_file() {
                speech::download_model(&m)?;
            }
            p["done"] = json!(true);
        }
        "transcript.generate" | "sequence.transcribe" => {
            if id == "sequence.transcribe" {
                p["items"] = json!(lara_core::commands::sequence::track_media(s, &p));
            }
            let model = p.get("model").and_then(Value::as_str).unwrap_or("tiny.en").to_string();
            let lang = p.get("language").and_then(Value::as_str).unwrap_or("auto").to_string();
            let mut results = serde_json::Map::new();
            for mid in lara_core::commands::transcript_items(s, &p) {
                let Some(m) = s.project.media(mid).filter(|m| m.has_audio) else { continue };
                let words = speech::transcribe(&m.path, &model, &lang)?;
                results.insert(mid.to_string(), json!({ "language": if model.ends_with(".en") { "en".to_string() } else { lang.clone() },
                    "words": words.iter().map(|w| json!({"text": w.text, "start": w.start, "end": w.end})).collect::<Vec<_>>() }));
            }
            if results.is_empty() {
                return Err("None of those files has sound to listen to.".into());
            }
            p["results"] = Value::Object(results);
        }
        "voice.list" => {
            p["voices"] = speech::voices()?;
        }
        "voice.preview" | "voice.render" | "voice.create" | "voice.edit" => {
            let base = p.get("clip").and_then(Value::as_u64).or_else(|| s.selection.first().copied()).and_then(|c| s.project.seq.clip(c)).and_then(|c| c.tts.clone());
            let get = |k: &str, d: &str| p.get(k).and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| d.to_string());
            let sample = p.get("sample").and_then(Value::as_bool) == Some(true);
            let mut text = p.get("text").and_then(Value::as_str).map(str::to_string).or_else(|| base.as_ref().map(|b| b.text.clone())).unwrap_or_default();
            if text.trim().is_empty() && (sample || id == "voice.preview" || id == "voice.render") {
                text = "This is how this voice sounds.".into();
            }
            if text.trim().is_empty() {
                return Err("Type the words to say.".into());
            }
            let voice = p.get("voice").and_then(Value::as_str).map(str::to_string).or_else(|| base.as_ref().map(|b| b.voice.clone())).unwrap_or_default();
            let pitch = p.get("pitch").and_then(Value::as_str).map(str::to_string).or_else(|| base.as_ref().map(|b| b.pitch.clone())).unwrap_or_else(|| "default".into());
            let pace = p.get("pace").and_then(Value::as_f64).or_else(|| base.as_ref().map(|b| b.pace)).unwrap_or(1.0);
            let _ = get("dir", "");
            let (file, duration) = speech::speak(&text, &voice, &pitch, pace, p.get("dir").and_then(Value::as_str))?;
            p["rendered"] = json!({ "path": file, "duration": duration });
        }
        "record.settings" => {
            p["devices"] = json!(speech::microphones());
        }
        "record.start" => {
            let source = p.get("source").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| s.project.voiceover.source.clone());
            speech::start_recording(&source, p.get("dir").and_then(Value::as_str))?;
            p["started"] = json!(true);
        }
        "record.stop" => {
            if s.recording_voice.is_some() || speech::recording() {
                let discard = p.get("discard").and_then(Value::as_bool) == Some(true);
                if let Some((file, duration)) = speech::stop_recording(discard)? {
                    p["recorded"] = json!({ "path": file, "duration": duration });
                }
            }
        }
        "colour.spaces" => {
            p["spaces"] = json!(SPACES.iter().map(|x| json!({"id": x.id, "label": x.label, "hdr": x.hdr, "curveOnly": !x.full})).collect::<Vec<_>>());
        }
        "scopes.read" => {
            let t = at_time(s, &p, "time").unwrap_or(s.playhead);
            let (px, w, h) = frame_of(&s.project, t);
            p["data"] = scope_summary(&px, w, h, &p);
        }
        "grade.save-lut" => {
            let c = clip_of(s, &p).ok_or("Select a clip first.")?;
            let size = p.get("size").and_then(Value::as_u64).unwrap_or(33).clamp(17, 65) as usize;
            if let Some(g) = s.project.seq.clip(c).and_then(|c| c.grade.as_ref()) {
                p["text"] = json!(gdata::lut_to_cube(&bake_clip(&s.project, g, size)));
            }
        }
        "grade.look-sheet" => {
            let r = thumbnails(s, &p)?;
            p["done"] = r["done"].clone();
            p["count"] = r["count"].clone();
        }
        "grade.apply-match" => {
            let c = clip_of(s, &p).ok_or("Select a clip first.")?;
            let fps = s.project.seq.fps;
            let t = at_time(s, &p, "referenceTime")
                .or_else(|| p.get("referenceFrame").and_then(Value::as_i64).map(|f| fps.time_of(f)))
                .or_else(|| p.get("referenceTimecode").and_then(Value::as_str).and_then(|t| timecode(t, fps.as_f64())).map(|x| fps.snap(secs(x))))
                .ok_or("Say which moment to match: referenceTime, referenceFrame or referenceTimecode.")?;
            let clip = s.project.seq.clip(c).ok_or("That clip is no longer on the timeline.")?;
            let here = s.playhead.clamp(clip.start, (clip.end() - fps.frame()).max(clip.start));
            let (reference, rw, rh) = frame_of(&s.project, t);
            // The clip as it is now, without any grade, so the match starts from the footage itself.
            let mut plain = s.project.clone();
            if let Some(cl) = plain.seq.clip_mut(c) {
                cl.grade = None;
                cl.effects.clear();
            }
            let (cur, cw, ch) = frame_of(&plain, here);
            let _ = (rw, rh, cw, ch);
            p["matched"] = match_values(&stats(&reference), &stats(&cur));
        }
        _ => {}
    }
    Ok(p)
}

/// Write the files a command asked for.
pub fn after(id: &str, params: &Value, result: &Value) -> Result<(), String> {
    let out = |path: &str, text: &str| std::fs::write(path, text).map_err(|e| format!("Lara could not write {path} ({e})."));
    if let (Some(path), Some(text)) = (result.get("path").and_then(Value::as_str), result.get("text").and_then(Value::as_str)) {
        if matches!(id, "file.save-all" | "file.auto-save-now" | "file.save-as-template") {
            if let Some(dir) = std::path::Path::new(path).parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir).map_err(|e| format!("Lara could not make the folder {} ({e}).", dir.display()))?;
            }
            out(path, text)?;
            if id == "file.auto-save-now" {
                let project = params.get("project").and_then(Value::as_str).unwrap_or("");
                let dir = params.get("dir").and_then(Value::as_str).unwrap_or("");
                let keep = params.get("keep").and_then(Value::as_f64).unwrap_or(20.0) as usize;
                let name = serde_json::from_str::<Value>(text).ok().and_then(|v| v["name"].as_str().map(str::to_string)).unwrap_or_else(|| project.to_string());
                crate::keep::prune_autosaves(dir, &name, keep);
            }
            return Ok(());
        }
        if matches!(id, "lut.export" | "grade.save-lut" | "label.export-preset" | "fx-preset.export" | "captions.export" | "graphics.pack.export") || id.starts_with("file.export") || id.starts_with("exchange.export") || id == "file.save-copy" || id == "shortcut.export" || id == "export.preset.export" {
            return out(path, text);
        }
    }
    if id == "exchange.export-aaf" {
        if let (Some(path), Some(desc)) = (result.get("path").and_then(Value::as_str), result.get("aaf")) {
            return crate::aaf::write(desc, path);
        }
        return Ok(());
    }
    if id == "file.collect" {
        if let (Some(path), Some(text)) = (result.get("path").and_then(Value::as_str), result.get("text").and_then(Value::as_str)) {
            if let Some(dir) = std::path::Path::new(path).parent() {
                std::fs::create_dir_all(dir).map_err(|e| format!("Lara could not make the folder {} ({e}).", dir.display()))?;
            }
            return out(path, text);
        }
        return Ok(());
    }
    if matches!(id, "sequence.delete-render-files" | "sequence.delete-render-files-in-to-out") {
        let list: Vec<String> = result["delete"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
        crate::rendercache::delete_files(&list);
        return Ok(());
    }
    if id == "cache.clean" {
        let list: Vec<String> = result["delete"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
        for f in list {
            let _ = std::fs::remove_file(f);
        }
    }
    if id == "media.make-offline" {
        let list: Vec<String> = result["deleteFiles"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
        if params.get("deleteFiles").and_then(Value::as_bool) == Some(true) && !list.is_empty() {
            crate::files::recycle(&list)?;
        }
    }
    if id == "file.discard-recovery" {
        for f in result["delete"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let _ = std::fs::remove_file(f);
        }
    }
    if id == "file.reveal" {
        for f in result["reveal"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            crate::keep::reveal(f)?;
        }
    }
    if id == "edit.edit-original" {
        for f in result["launch"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            crate::files::launch(f)?;
        }
    }
    if id == "marker.export-csv" {
        if let (Some(path), Some(csv)) = (params.get("path").and_then(Value::as_str), result.get("csv").and_then(Value::as_str)) {
            return out(path, csv);
        }
    }
    let _ = to_secs(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lara_core::grade::SPACE_IDS;

    #[test]
    fn the_engine_and_the_picture_maker_list_the_same_colour_spaces() {
        let ids: Vec<&str> = SPACES.iter().map(|s| s.id).collect();
        assert_eq!(ids, SPACE_IDS);
    }

    #[test]
    fn timecodes_read_in_the_usual_forms() {
        assert_eq!(timecode("00:00:05:15", 30.0), Some(5.5));
        assert_eq!(timecode("1:02", 30.0).map(|x| (x * 1000.0).round()), Some(1067.0));
        assert_eq!(timecode("abc", 30.0), None);
    }

    #[test]
    fn matching_a_darker_warmer_picture_asks_for_less_exposure_and_more_warmth() {
        let dark_cool: Vec<u8> = [40u8, 60, 90, 255].iter().copied().cycle().take(64 * 64 * 4).collect();
        let bright_warm: Vec<u8> = [200u8, 150, 100, 255].iter().copied().cycle().take(64 * 64 * 4).collect();
        let v = match_values(&stats(&bright_warm), &stats(&dark_cool));
        assert!(v["exposure"].as_f64().unwrap() > 0.5, "{v}");
        assert!(v["temperature"].as_f64().unwrap() > 20.0, "{v}");
        let same = match_values(&stats(&bright_warm), &stats(&bright_warm));
        assert!(same["exposure"].as_f64().unwrap().abs() < 0.01 && same["temperature"].as_f64().unwrap().abs() < 1.0);
    }

    #[test]
    fn a_baked_table_reproduces_the_grade_and_the_scopes_describe_a_picture() {
        let mut s = Session::new("t");
        let mut g = Grade::default();
        g.values.insert("exposure".into(), 0.5);
        g.values.insert("temperature".into(), 30.0);
        let lut = bake_clip(&s.project, &g, 33);
        let (value, on, curve) = grade_of(&g);
        let mut px = vec![100u8, 120, 140, 255];
        apply_grade(&mut Img { w: 1, h: 1, px: &mut px }, &GradeCtx { value: &value, on: &on, curve: &curve });
        let t = lut.data.len();
        assert!(t > 0);
        let l = Lut { size: lut.size, data: lut.data.clone() };
        let c = l.sample([100.0 / 255.0, 120.0 / 255.0, 140.0 / 255.0]);
        assert!((c[0] * 255.0 - px[0] as f32).abs() < 4.0 && (c[2] * 255.0 - px[2] as f32).abs() < 4.0);
        // Round trip through a .cube file.
        let again = gdata::parse_lut(&gdata::lut_to_cube(&lut), "x").unwrap();
        assert_eq!(again.size, 33);
        let wide: Vec<u8> = [250u8, 10, 10, 255].iter().copied().cycle().take(32 * 32 * 4).collect();
        let sum = scope_summary(&wide, 32, 32, &json!({}));
        assert_eq!(sum["histogram"]["red"]["p50"], 250);
        assert!(sum["histogram"]["green"]["mean"].as_f64().unwrap() < 5.0);
        assert!(sum["columns"].as_array().unwrap().len() == 8);
        s.project.name = "x".into();
    }
}

#[cfg(test)]
mod graphics_bridge_tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join("lara_gfx_bridge_test");
        std::fs::create_dir_all(&d).unwrap();
        d.join(name)
    }

    /// Run one command the way the app does: fill in the outside world, run, write files.
    fn go(s: &mut Session, id: &str, p: Value) -> Value {
        let p = before(s, &Sounds::default(), id, &p).unwrap_or_else(|e| panic!("{id} before: {e}"));
        let out = s.run(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"));
        after(id, &p, &out).unwrap();
        out
    }

    #[test]
    fn a_picture_file_becomes_a_clip_and_templates_are_drawn_saved_and_read_back() {
        let png = temp("red.png");
        let ok = ffmpeg::tool("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "color=c=red:s=64x48", "-frames:v", "1"]).arg(&png).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            return;
        }
        let mut s = Session::new("g");
        let out = go(&mut s, "graphics.new-from-file", json!({"path": png.to_string_lossy(), "time": 1.0}));
        let clip = out["clips"][0].as_u64().expect("a clip was made");
        let c = s.project.seq.clip(clip).unwrap();
        assert!(c.media.is_some() && c.start == secs(1.0));
        assert!(s.project.media.iter().any(|m| m.width == 64 && m.height == 48));
        assert!(s.run("graphics.new-from-file", &json!({"path": "nothing.png"})).is_err());

        // A template picture is a real, non-empty image.
        let thumb = temp("thumb.png");
        let _ = std::fs::remove_file(&thumb);
        go(&mut s, "graphics.pack.thumbnail", json!({"template": "Lower third", "width": 320, "path": thumb.to_string_lossy()}));
        assert!(std::fs::metadata(&thumb).map(|m| m.len()).unwrap_or(0) > 500);

        // Save a template to a file and read it into another project.
        let g = go(&mut s, "graphics.pack.apply", json!({"template": "Big title", "time": 5.0}))["clip"].as_u64().unwrap();
        let file = temp("mine.larat");
        let _ = std::fs::remove_file(&file);
        go(&mut s, "graphics.pack.export", json!({"clip": g, "name": "Mine", "path": file.to_string_lossy()}));
        assert!(std::fs::read_to_string(&file).unwrap().contains("graphic-template"));
        let mut t = Session::new("other");
        go(&mut t, "graphics.pack.install", json!({"path": file.to_string_lossy()}));
        go(&mut t, "graphics.pack.apply", json!({"template": "Mine"}));
        assert!(s.run("graphics.pack.thumbnail", &json!({"template": "Mine", "path": "x.png"})).is_err(), "must be drawn by Lara first");
        let _ = std::fs::remove_dir_all(temp("x").parent().unwrap());
    }
}

#[cfg(test)]
mod multicam_bridge_tests {
    use super::*;
    use crate::sync::tests::room;

    fn dir() -> std::path::PathBuf {
        let d = std::env::temp_dir().join("lara_mc_bridge_test");
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn wav(path: &std::path::Path, x: &[f32]) {
        let data: Vec<u8> = x.iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 30000.0) as i16).to_le_bytes()).collect();
        let mut f = Vec::new();
        f.extend(b"RIFF");
        f.extend((36 + data.len() as u32).to_le_bytes());
        f.extend(b"WAVEfmt ");
        f.extend(16u32.to_le_bytes());
        f.extend(1u16.to_le_bytes());
        f.extend(1u16.to_le_bytes());
        f.extend(8000u32.to_le_bytes());
        f.extend(16000u32.to_le_bytes());
        f.extend(2u16.to_le_bytes());
        f.extend(16u16.to_le_bytes());
        f.extend(b"data");
        f.extend((data.len() as u32).to_le_bytes());
        f.extend(data);
        std::fs::write(path, f).unwrap();
    }

    /// A picture file of one colour that carries the given sound.
    fn film(d: &std::path::Path, name: &str, colour: &str, sound: &[f32]) -> Option<String> {
        let w = d.join(format!("{name}.wav"));
        wav(&w, sound);
        let out = d.join(format!("{name}.mp4"));
        let ok = ffmpeg::tool("ffmpeg")
            .args(["-y", "-v", "error", "-f", "lavfi", "-i", &format!("color=c={colour}:s=320x180:r=30:d={}", sound.len() / 8000), "-i"])
            .arg(&w)
            .args(["-shortest", "-c:a", "aac", "-pix_fmt", "yuv420p"])
            .arg(&out)
            .status()
            .ok()?
            .success();
        ok.then(|| out.to_string_lossy().to_string())
    }

    fn go(s: &mut Session, id: &str, p: Value) -> Value {
        let p = before(s, &Sounds::default(), id, &p).unwrap_or_else(|e| panic!("{id} before: {e}"));
        s.run(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    #[test]
    fn cameras_and_recordings_are_lined_up_by_listening_to_them() {
        let d = dir();
        let ours = room(30, 7);
        let at = |sec: f32| (sec * 8000.0) as usize;
        // Camera A starts the take; camera B started 3.25 s later; the recorder started 1.5 s before A.
        let (Some(a), Some(b)) = (film(&d, "a", "red", &ours[at(1.5)..at(13.5)]), film(&d, "b", "blue", &ours[at(4.75)..at(14.75)])) else { return };
        let rec = d.join("rec.wav");
        wav(&rec, &ours[..at(16.0)]);
        let mut s = Session::new("t");
        let add = |s: &mut Session, p: &str| s.run("media.add", &ffmpeg::probe(p).unwrap()).unwrap()["media"].as_u64().unwrap();
        let (ma, mb, mr) = (add(&mut s, &a), add(&mut s, &b), add(&mut s, &rec.to_string_lossy()));
        let out = go(&mut s, "clip.create-multicam", json!({"items": [ma, mb], "method": "audio", "at": 0.0}));
        let off: Vec<f64> = out["cameras"].as_array().unwrap().iter().map(|c| c["offset"].as_f64().unwrap()).collect();
        assert!(off[0].abs() < 0.04 && (off[1] - 3.25).abs() < 0.04, "{off:?}");
        // Joining the picture with the recorder's sound: the sound begins 1.5 s before the picture.
        let merged = go(&mut s, "clip.merge-clips", json!({"items": [ma, mr], "method": "audio", "removeVideoAudio": true, "at": 20.0}));
        let clips: Vec<u64> = merged["clips"].as_array().unwrap().iter().filter_map(Value::as_u64).collect();
        let starts: Vec<f64> = clips.iter().map(|c| to_secs(s.project.seq.clip(*c).unwrap().start)).collect();
        assert!((starts[0] - 21.5).abs() < 0.04 && (starts[1] - 20.0).abs() < 0.04, "{starts:?}");
        // Lining two clips on the timeline up by their sound.
        let (mut t, _) = (Session::new("t2"), ());
        let (ta, tb) = (add(&mut t, &a), add(&mut t, &b));
        let top = t.project.seq.tracks[0].id;
        let added = t.run("clip.add", &json!({"media": ta, "at": 0.0, "mode": "insert", "track": top})).unwrap();
        let ca = added["clips"][0].as_u64().unwrap();
        // Keep only the reference's picture, so its sound does not sit under the other clip's sound.
        t.run("clip.unlink", &json!({"clips": [ca]})).unwrap();
        t.run("clip.delete", &json!({"clips": [added["clips"][1].as_u64().unwrap()], "ripple": false})).unwrap();
        let cb = t.run("clip.add", &json!({"media": tb, "at": 30.0, "mode": "insert"})).unwrap()["clips"][0].as_u64().unwrap();
        go(&mut t, "clip.synchronize", json!({"clips": [ca, cb], "reference": ca, "method": "audio"}));
        let moved = to_secs(t.project.seq.clip(cb).unwrap().start);
        assert!((moved - 3.25).abs() < 0.04, "{moved}");
        // The camera grid is written as a picture.
        let grid = d.join("grid.png");
        let c = s.project.seq.clips().find(|c| c.multicam.is_some()).unwrap().id;
        s.selection = vec![c];
        go(&mut s, "multicam.grid", json!({"clip": c, "time": 5.0, "path": grid.to_string_lossy()}));
        assert!(std::fs::metadata(&grid).map(|m| m.len()).unwrap_or(0) > 500);
        // Unrelated sound is refused with a plain sentence.
        let other = film(&d, "n", "green", &room(12, 3)).unwrap();
        let mn = add(&mut s, &other);
        let e = before(&s, &Sounds::default(), "clip.create-multicam", &json!({"items": [ma, mn], "method": "audio"})).unwrap_err();
        assert!(e.contains("could not find the same sound"), "{e}");
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod interchange_bridge_tests {
    use super::*;

    fn go(s: &mut Session, id: &str, p: Value) -> Value {
        let p = before(s, &Sounds::default(), id, &p).unwrap_or_else(|e| panic!("{id} before: {e}"));
        let out = s.run(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"));
        after(id, &p, &out).unwrap();
        out
    }

    #[test]
    fn exports_and_stills_are_written_to_files() {
        let d = std::env::temp_dir().join("lara_ix_bridge_test");
        std::fs::create_dir_all(&d).unwrap();
        let video = d.join("v.mp4");
        let ok = ffmpeg::tool("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "color=c=0x2060c0:s=320x180:r=30:d=4", "-pix_fmt", "yuv420p"]).arg(&video).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            return;
        }
        let mut s = Session::new("Still life");
        let m = s.run("media.add", &ffmpeg::probe(&video.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m, "at": 0.0, "mode": "insert"})).unwrap();
        // Text files.
        for (id, name) in [("exchange.export-edl", "a.edl"), ("exchange.export-fcp7-xml", "a.xml"), ("exchange.export-fcpxml", "a.fcpxml"), ("exchange.export-otio", "a.otio"), ("exchange.export-ale", "a.ale"), ("file.save-copy", "a.lara")] {
            let path = d.join(name);
            let _ = std::fs::remove_file(&path);
            go(&mut s, id, json!({"path": path.to_string_lossy()}));
            let text = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{name} was not written"));
            assert!(text.len() > 50, "{name}");
        }
        assert!(Session::from_file_text(&std::fs::read_to_string(d.join("a.lara")).unwrap()).is_ok());
        // The picture of the timeline, as a png and a jpeg, at its own size.
        for (format, ext) in [("png", "png"), ("jpeg", "jpg")] {
            let path = d.join(format!("still.{ext}"));
            let _ = std::fs::remove_file(&path);
            let out = go(&mut s, "file.export-frame", json!({"path": path.to_string_lossy(), "format": format, "time": 1.0}));
            assert_eq!(out["path"], path.to_string_lossy().as_ref());
            let info = ffmpeg::probe(&path.to_string_lossy()).unwrap();
            assert_eq!((info["width"].as_u64(), info["height"].as_u64()), (Some(1920), Some(1080)));
        }
        // The file's own frame, added to the library; the extension is added when missing.
        let out = go(&mut s, "file.export-frame", json!({"path": d.join("src").to_string_lossy(), "target": "source", "item": m, "time": 2.0, "import": true}));
        assert!(out["path"].as_str().unwrap().ends_with("src.png"));
        let imported = out["media"].as_u64().unwrap();
        let pic = s.project.media(imported).unwrap();
        assert_eq!((pic.kind, pic.width), (lara_core::model::MediaKind::Image, 320));
        // A picture is drawn: the blue video fills it.
        let png = std::fs::read(d.join("still.png")).unwrap();
        assert!(png.len() > 100);
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod diag_bridge_tests {
    use super::*;

    #[test]
    fn the_system_report_and_font_list_say_what_is_installed() {
        let mut s = Session::new("d");
        let p = before(&s, &Sounds::default(), "help.system-report", &json!({})).unwrap();
        let r = s.run("help.system-report", &p).unwrap();
        assert!(r["system"]["cpus"].as_u64().unwrap() >= 1);
        assert!(r["system"]["ffmpeg"].as_str().unwrap_or("").contains("ffmpeg"), "{r}");
        assert!(r["system"]["settingsFolder"].as_str().is_some());
        let p = before(&s, &Sounds::default(), "fonts.list", &json!({})).unwrap();
        let r = s.run("fonts.list", &p).unwrap();
        let drawable: Vec<&str> = r["fonts"]["drawable"].as_array().unwrap().iter().map(|f| f["family"].as_str().unwrap()).collect();
        assert!(drawable.contains(&"segoe ui") && drawable.contains(&"georgia"));
        if cfg!(any(windows, target_os = "macos")) {
            assert!(r["fonts"]["installed"].as_array().unwrap().len() > 10, "the system ships with fonts");
        }
        let p = before(&s, &Sounds::default(), "fonts.list", &json!({"system": false})).unwrap();
        assert!(s.run("fonts.list", &p).unwrap()["fonts"].is_null(), "no scan when not asked");
    }
}

#[cfg(test)]
mod files_bridge_tests {
    use super::*;

    fn go(s: &mut Session, id: &str, p: Value) -> Value {
        let p = before(s, &Sounds::default(), id, &p).unwrap_or_else(|e| panic!("{id} before: {e}"));
        let out = s.run(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"));
        after(id, &p, &out).unwrap();
        out
    }

    fn film(path: &std::path::Path, colour: &str, seconds: u32) -> bool {
        ffmpeg::tool("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", &format!("color=c={colour}:s=320x180:r=30:d={seconds}"), "-f", "lavfi", "-i", &format!("sine=frequency=500:d={seconds}"), "-shortest", "-pix_fmt", "yuv420p"]).arg(path).status().map(|s| s.success()).unwrap_or(false)
    }

    fn centre(s: &Session, at: f64, proxies: bool) -> [u8; 3] {
        let mut pic = Picture::new(320, 180);
        pic.use_proxies = proxies;
        let f = pic.frame(&s.project, secs(at)).to_vec();
        let i = (90 * 320 + 160) * 4;
        [f[i], f[i + 1], f[i + 2]]
    }

    fn setup(name: &str) -> Option<(std::path::PathBuf, Session, u64)> {
        let d = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let file = d.join("red.mp4");
        if !film(&file, "red", 4) {
            return None;
        }
        let mut s = Session::new("f");
        let m = s.run("media.add", &ffmpeg::probe(&file.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m, "at": 0.0, "mode": "insert"})).unwrap();
        Some((d, s, m))
    }

    /// Windows may hold a file for a moment after FFmpeg has read it.
    fn rename(from: &std::path::Path, to: &std::path::Path) {
        for _ in 0..50 {
            if std::fs::rename(from, to).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        std::fs::rename(from, to).unwrap();
    }

    #[test]
    fn a_moved_file_is_found_linked_again_and_a_file_set_aside_shows_a_slate() {
        let Some((d, mut s, m)) = setup("lara_mm_relink") else { return };
        let ok = centre(&s, 1.0, false);
        assert!(ok[0] > 180 && ok[2] < 80, "red: {ok:?}");
        let st = go(&mut s, "media.status", json!({}));
        assert_eq!((st["online"].as_u64(), st["missing"].as_u64()), (Some(1), Some(0)));
        // Move the file into a folder: it is missing, and the picture says so.
        let moved = d.join("old").join("deep");
        std::fs::create_dir_all(&moved).unwrap();
        rename(&d.join("red.mp4"), &moved.join("red.mp4"));
        let st = go(&mut s, "media.find-missing", json!({}));
        assert_eq!(st["count"], 1);
        let slate = centre(&s, 1.0, false);
        assert!(!(slate[0] > 180 && slate[2] < 80), "the slate is not red video: {slate:?}");
        assert!(slate[0] > slate[2], "a dark red-tinted slate: {slate:?}");
        // Search, then relink by looking through the folder.
        let found = go(&mut s, "media.search", json!({"folder": d.to_string_lossy(), "item": m}));
        assert_eq!(found["results"].as_array().unwrap().len(), 1);
        let r = go(&mut s, "media.auto-relink", json!({"folder": d.to_string_lossy()}));
        assert_eq!((r["linked"].as_u64(), r["notLinked"].as_u64()), (Some(1), Some(0)), "{r}");
        assert!(s.project.media(m).unwrap().path.contains("deep"));
        let ok = centre(&s, 1.0, false);
        assert!(ok[0] > 180, "red again: {ok:?}");
        // Changing the start of the path does the same.
        rename(&moved, &d.join("new"));
        let from = moved.to_string_lossy().to_string();
        let r = go(&mut s, "media.auto-relink", json!({"from": from, "to": d.join("new").to_string_lossy()}));
        assert_eq!(r["linked"], 1, "{r}");
        // One file relinked by hand, with a neighbour that was also lost.
        std::fs::copy(d.join("new").join("red.mp4"), d.join("new").join("copy.mp4")).unwrap();
        let c = s.run("media.add", &ffmpeg::probe(&d.join("new").join("copy.mp4").to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        let elsewhere = d.join("else");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::rename(d.join("new").join("red.mp4"), elsewhere.join("red.mp4")).unwrap();
        std::fs::rename(d.join("new").join("copy.mp4"), elsewhere.join("copy.mp4")).unwrap();
        let r = go(&mut s, "media.relink", json!({"item": m, "path": elsewhere.join("red.mp4").to_string_lossy()}));
        assert_eq!(r["alsoLinked"], json!([c]), "{r}");
        // Setting it aside shows the other slate, even though the file is there.
        go(&mut s, "media.make-offline", json!({"items": [m]}));
        let off = centre(&s, 1.0, false);
        assert!(!(off[0] > 180 && off[2] < 80), "{off:?}");
        assert_eq!(go(&mut s, "media.status", json!({}))["offline"], 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn changed_files_are_noticed_and_files_set_aside_can_go_to_the_recycle_bin() {
        let Some((d, mut s, m)) = setup("lara_mm_change") else { return };
        assert_eq!(go(&mut s, "media.status", json!({}))["changed"], 0);
        // Another, shorter take saved over it.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        assert!(film(&d.join("red.mp4"), "blue", 2));
        assert_eq!(go(&mut s, "media.status", json!({}))["changed"], 1);
        let r = go(&mut s, "media.refresh-changed", json!({}));
        assert_eq!(r["refreshed"], 1);
        assert!(to_secs(s.project.media(m).unwrap().duration) < 2.1);
        assert!(s.project.seq.clips().all(|c| c.end() <= secs(2.1)), "the clips were shortened");
        assert_eq!(go(&mut s, "media.status", json!({}))["changed"], 0);
        let blue = centre(&s, 1.0, false);
        assert!(blue[2] > 150, "{blue:?}");
        // To the recycle bin.
        let file = s.project.media(m).unwrap().path.clone();
        assert!(std::path::Path::new(&file).exists());
        go(&mut s, "media.make-offline", json!({"items": [m], "deleteFiles": true}));
        if cfg!(any(windows, target_os = "macos")) {
            assert!(!std::path::Path::new(&file).exists(), "moved to the recycle bin");
        }
        assert!(s.project.media(m).unwrap().offline);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn proxies_are_made_small_attached_and_played_only_in_the_preview() {
        let Some((d, mut s, m)) = setup("lara_mm_proxy") else { return };
        let plan = go(&mut s, "media.create-proxies", json!({"preset": "h264_half", "destination": d.join("proxy").to_string_lossy()}));
        assert_eq!(plan["plan"].as_array().unwrap().len(), 1);
        let mut seen = vec![];
        let made = crate::files::run_plan(&plan["plan"], "h264_half", crate::files::scale_of("h264_half"), plan["destination"].as_str().unwrap(), &mut |n, total, f| { seen.push((n, total, f)); true }).unwrap();
        assert!(seen.last().unwrap().2 >= 1.0 && seen.iter().all(|x| x.1 == 1));
        let path = made[&m].clone();
        let info = ffmpeg::probe(&path).unwrap();
        assert_eq!((info["width"].as_u64(), info["height"].as_u64()), (Some(160), Some(90)), "half size");
        assert!((info["duration"].as_f64().unwrap() - 4.0).abs() < 0.2);
        let done = go(&mut s, "media.create-proxies", json!({"made": {m.to_string(): path}}));
        assert_eq!(done["made"], 1);
        assert!(s.project.proxies_on);
        // A proxy of another colour shows which file is being read.
        let green = d.join("green.mp4");
        assert!(film(&green, "green", 4));
        go(&mut s, "media.attach-proxies", json!({"item": m, "path": green.to_string_lossy()}));
        let (with, without) = (centre(&s, 1.0, true), centre(&s, 1.0, false));
        assert!(with[1] > 100 && with[0] < 80, "the proxy plays in the preview: {with:?}");
        assert!(without[0] > 180 && without[1] < 80, "the original otherwise (and in exports): {without:?}");
        // A proxy that is missing falls back to the original.
        std::fs::remove_file(&green).unwrap();
        assert!(centre(&s, 1.0, true)[0] > 180);
        let st = go(&mut s, "media.status", json!({}));
        assert_eq!(st["files"][0]["proxy"]["found"], false);
        // ProRes and quarter size.
        let prores = crate::files::run_plan(&plan["plan"], "prores_proxy_quarter", 0.25, plan["destination"].as_str().unwrap(), &mut |_, _, _| true).unwrap();
        let pi = ffmpeg::probe(&prores[&m]).unwrap();
        assert_eq!(pi["width"], 80);
        // Stopping part way leaves no file.
        let stopped = crate::files::run_plan(&plan["plan"], "h264_quarter", 0.25, plan["destination"].as_str().unwrap(), &mut |_, _, _| false);
        assert!(stopped.is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn files_brought_in_are_copied_or_converted_when_asked() {
        let d = std::env::temp_dir().join("lara_mm_ingest");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let src = d.join("clip.mp4");
        if !film(&src, "red", 2) {
            return;
        }
        let mut ing = lara_core::model::Ingest::default();
        assert_eq!(crate::files::ingest_copy(&src.to_string_lossy(), &ing).unwrap(), src.to_string_lossy(), "off: untouched");
        ing.enabled = true;
        ing.destination = d.join("Media").to_string_lossy().to_string();
        let a = crate::files::ingest_copy(&src.to_string_lossy(), &ing).unwrap();
        let b = crate::files::ingest_copy(&src.to_string_lossy(), &ing).unwrap();
        assert!(a.ends_with("clip.mp4") && b.ends_with("clip (1).mp4"), "{a} {b}");
        assert!(std::path::Path::new(&a).exists() && std::path::Path::new(&b).exists());
        ing.action = "createProxies".into();
        assert_eq!(crate::files::ingest_copy(&src.to_string_lossy(), &ing).unwrap(), src.to_string_lossy(), "proxies leave the file where it is");
        ing.action = "transcode".into();
        let t = crate::files::ingest_copy(&src.to_string_lossy(), &ing).unwrap();
        assert!(t.ends_with("clip.mov"));
        assert_eq!(ffmpeg::probe(&t).unwrap()["width"], 320);
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod browser_bridge_tests {
    use super::*;

    fn go(s: &mut Session, id: &str, p: Value) -> Value {
        let p = before(s, &Sounds::default(), id, &p).unwrap_or_else(|e| panic!("{id} before: {e}"));
        let out = s.run(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"));
        after(id, &p, &out).unwrap();
        out
    }

    fn make(path: &std::path::Path, args: &[&str]) -> bool {
        ffmpeg::tool("ffmpeg").args(["-y", "-v", "error"]).args(args).arg(path).status().map(|s| s.success()).unwrap_or(false)
    }

    /// A folder with a video, a sound, three coloured pictures numbered in a row and a text file.
    fn folder(name: &str) -> Option<std::path::PathBuf> {
        let d = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        let ok = make(&d.join("clip.mp4"), &["-f", "lavfi", "-i", "color=c=white:s=160x90:r=25:d=2", "-pix_fmt", "yuv420p"])
            && make(&d.join("tone.wav"), &["-f", "lavfi", "-i", "sine=frequency=440:d=1"])
            && ["red", "green", "blue"].iter().enumerate().all(|(i, c)| make(&d.join(format!("frame_{:04}.png", i + 1)), &["-f", "lavfi", "-i", &format!("color=c={c}:s=160x90"), "-frames:v", "1"]));
        std::fs::write(d.join("notes.txt"), "hello").unwrap();
        ok.then_some(d)
    }

    fn centre(s: &Session, at: f64) -> [u8; 3] {
        let mut pic = Picture::new(160, 90);
        let f = pic.frame(&s.project, secs(at)).to_vec();
        let i = (45 * 160 + 80) * 4;
        [f[i], f[i + 1], f[i + 2]]
    }

    #[test]
    fn the_browser_lists_navigates_and_brings_files_in_for_real() {
        let Some(d) = folder("lara_browser_test") else { return };
        let dir = d.to_string_lossy().replace('\\', "/");
        let mut s = Session::new("b");
        let places = go(&mut s, "browse.roots", json!({}));
        assert!(places["places"].as_array().unwrap().len() >= 1);
        go(&mut s, "browse.navigate", json!({"path": dir}));
        assert_eq!(s.nav.path, dir);
        assert!(s.run("browse.navigate", &json!({"path": format!("{dir}/nothing"), "exists": false})).is_err());
        let list = go(&mut s, "browse.list", json!({}));
        let names: Vec<&str> = list["entries"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect();
        assert_eq!(names[0], "sub", "folders first");
        assert!(names.contains(&"clip.mp4") && names.contains(&"notes.txt"));
        assert_eq!(list["sequences"][0]["pictures"], 3);
        let videos = go(&mut s, "browse.list", json!({"fileTypes": "video"}));
        assert_eq!(videos["count"], 2, "the folder and the video");
        go(&mut s, "browse.navigate", json!({"path": format!("{dir}/sub")}));
        go(&mut s, "browse.navigate", json!({"up": true}));
        assert_eq!(s.nav.path, dir);
        assert!(go(&mut s, "browse.probe", json!({"path": format!("{dir}/clip.mp4")}))["info"]["width"] == 160);
        go(&mut s, "browse.favorite", json!({}));
        assert_eq!(s.prefs.favorites, vec![dir.clone()]);

        // Bringing in a whole folder: the video, the sound and three pictures, as they are.
        let r = go(&mut s, "browse.import", json!({"paths": [dir]}));
        assert_eq!(r["added"].as_array().unwrap().len(), 5, "{r}");
        assert!(s.project.media.iter().all(|m| m.stamp.is_some()), "files are noted so changes can be spotted");

        // As a sequence the three pictures are one video of 3 pictures at 2 a second.
        let mut t = Session::new("seq");
        go(&mut t, "project.settings", json!({"fps": 30}));
        let r = go(&mut t, "browse.import", json!({"paths": [dir], "imageSequence": true}));
        assert_eq!(r["added"].as_array().unwrap().len(), 3, "video, sound, one sequence");
        let r = go(&mut t, "file.import-image-sequence", json!({"path": format!("{dir}/frame_0002.png"), "fps": 2}));
        assert_eq!(r["pictures"], 3);
        let mid = r["media"].as_u64().unwrap();
        t.run("clip.add", &json!({"media": mid, "at": 0.0, "mode": "insert"})).unwrap();
        assert!((to_secs(t.project.seq.duration()) - 1.5).abs() < 0.04, "3 pictures at 2 a second");
        let (a, b, c) = (centre(&t, 0.2), centre(&t, 0.7), centre(&t, 1.2));
        assert!(a[0] > 180 && a[1] < 80, "red first: {a:?}");
        assert!(b[1] > 100 && b[0] < 80, "then green: {b:?}");
        assert!(c[2] > 180 && c[0] < 80, "then blue: {c:?}");
        assert_eq!(go(&mut t, "media.status", json!({}))["online"], 4, "a sequence is online while its first picture is there");
        // A moment of it as a small picture.
        assert!(ffmpeg::thumbnail(&t.project.media(mid).unwrap().path, 0.7, 40).unwrap().len() > 100);

        // Opening in the source monitor.
        let mut u = Session::new("src");
        go(&mut u, "browse.open-in-source", json!({"path": format!("{dir}/clip.mp4")}));
        assert!(u.source.is_some() && u.project.media.len() == 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_cache_lists_and_cleans_real_files_and_leaves_recordings_alone() {
        let base = std::env::temp_dir().join("lara_cache_test");
        let _turn = crate::settings::TEST_DIRS.lock().unwrap_or_else(|p| p.into_inner());
        let _ = std::fs::remove_dir_all(&base);
        let (cache, data) = (base.join("cache"), base.join("data"));
        for (dir, name, n) in [(cache.join("proxies"), "keep.mp4", 100), (cache.join("proxies"), "stale.mp4", 200), (data.join("speech"), "old.wav", 50), (data.join("recordings"), "take.wav", 300), (data.join("models"), "tiny.bin", 400)] {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(name), vec![0u8; n]).unwrap();
        }
        std::env::set_var("LARA_CACHE_DIR", &cache);
        std::env::set_var("LARA_DATA_DIR", &data);
        let mut s = Session::new("c");
        let m = s.run("media.add", &json!({"path": "x.mp4", "kind": "video", "duration": 5.0, "width": 100, "height": 100, "hasVideo": true, "hasAudio": false})).unwrap()["media"].as_u64().unwrap();
        s.project.media.iter_mut().find(|x| x.id == m).unwrap().proxy = Some(cache.join("proxies").join("keep.mp4").to_string_lossy().to_string());
        let info = go(&mut s, "cache.info", json!({}));
        assert_eq!((info["total"].as_u64(), info["files"].as_u64()), (Some(1050), Some(5)));
        let r = go(&mut s, "cache.clean", json!({}));
        assert_eq!(r["files"], 2);
        assert!(!cache.join("proxies").join("stale.mp4").exists() && !data.join("speech").join("old.wav").exists());
        assert!(cache.join("proxies").join("keep.mp4").exists() && data.join("recordings").join("take.wav").exists() && data.join("models").join("tiny.bin").exists());
        go(&mut s, "cache.clean", json!({"all": true}));
        assert!(!cache.join("proxies").join("keep.mp4").exists(), "with all, even the proxy in use goes");
        assert!(data.join("recordings").join("take.wav").exists(), "your recordings never do");
        assert!(s.project.media(m).unwrap().proxy.is_none());
        std::env::remove_var("LARA_CACHE_DIR");
        std::env::remove_var("LARA_DATA_DIR");
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod sequence_tests {
    use super::*;
    use crate::ffmpeg;
    use crate::sound::RATE;

    #[test]
    fn pasted_files_are_read_and_put_down_in_order_and_the_mix_is_levelled_by_its_real_peak() {
        let d = std::env::temp_dir().join("lara_seq_bridge");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a.mp4"), d.join("b.mp4"));
        for (f, dur) in [(&a, 2), (&b, 3)] {
            let ok = ffmpeg::tool("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", &format!("testsrc2=s=160x90:r=30:d={dur}"), "-f", "lavfi", "-i", &format!("sine=frequency=440:d={dur}"), "-shortest", "-pix_fmt", "yuv420p"]).arg(f).status().map(|s| s.success()).unwrap_or(false);
            if !ok {
                return;
            }
        }
        let mut s = Session::new("paste");
        let run = |s: &mut Session, id: &str, p: Value| {
            let p = before(s, &Sounds::default(), id, &p).unwrap_or_else(|e| panic!("{id} before: {e}"));
            s.run(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
        };
        let paths = json!([a.to_string_lossy(), b.to_string_lossy()]);
        let r = run(&mut s, "edit.paste-media", json!({ "paths": paths }));
        assert_eq!(r["added"].as_array().unwrap().len(), 2);
        let starts: Vec<f64> = s.project.seq.tracks.iter().find(|t| t.name == "Video").unwrap().clips.iter().map(|c| lara_core::time::to_secs(c.start)).collect();
        assert_eq!(starts, vec![0.0, 2.0], "one after the other, the playhead moving on");
        assert!(s.project.seq.tracks.iter().find(|t| t.name == "Sound").unwrap().clips.len() == 2);
        // Only into the library.
        let c = d.join("c.mp4");
        std::fs::copy(&a, &c).unwrap();
        let before_clips = s.project.seq.clips().count();
        let r = run(&mut s, "edit.paste-media", json!({ "paths": [c.to_string_lossy()], "place": false }));
        assert_eq!((r["added"].as_array().unwrap().len(), s.project.seq.clips().count()), (1, before_clips));
        // A file that is not there is reported, not made up.
        assert!(s.run("edit.paste-media", &before(&s, &Sounds::default(), "edit.paste-media", &json!({ "paths": [d.join("nope.mp4").to_string_lossy()] })).unwrap()).is_err());

        // The peak of the mix as heard: a half-scale tone is about -6 dB, and a -1 dB target moves the main output up by the difference.
        let mut t = Session::new("peak");
        let m = t.run("media.add", &json!({"path": "tone.wav", "kind": "audio", "duration": 3.0})).unwrap()["media"].as_u64().unwrap();
        t.run("clip.add", &json!({"media": m, "at": 0.0, "mode": "overwrite"})).unwrap();
        let mut sounds = Sounds::default();
        sounds.put(m, Some(vec![16384i16; RATE as usize * 2 * 3]));
        let p = before(&t, &sounds, "sequence.normalize-mix-track", &json!({"db": -1.0})).unwrap();
        assert!((p["peakDb"].as_f64().unwrap() + 6.02).abs() < 0.05, "{}", p["peakDb"]);
        t.run("sequence.normalize-mix-track", &p).unwrap();
        assert!((t.project.seq.master.volume - 5.02).abs() < 0.06, "{}", t.project.seq.master.volume);
        // Heard again, the peak now sits at the target.
        let again = before(&t, &sounds, "sequence.normalize-mix-track", &json!({"db": -1.0})).unwrap();
        assert!((again["peakDb"].as_f64().unwrap() + 1.0).abs() < 0.1, "{}", again["peakDb"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_file_is_opened_by_the_system_and_a_missing_one_is_refused() {
        assert!(crate::files::launch("Z:/no/such/file.mp4").is_err());
        let r = lara_core::Session::new("x").run("edit.edit-original", &json!({}));
        assert!(r.is_err());
    }

    /// Opens a real window, so it only runs when asked: cargo test -- --ignored launch_opens
    #[test]
    #[ignore]
    fn launch_opens_a_real_file() {
        let f = std::env::temp_dir().join("lara_launch_check.txt");
        std::fs::write(&f, "hello").unwrap();
        crate::files::launch(&f.to_string_lossy()).unwrap();
    }
}
