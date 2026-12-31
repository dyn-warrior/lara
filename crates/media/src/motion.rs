//! Motion graphics the agent writes as code: animated titles, lower thirds, kinetic text, end cards, callouts,
//! particles and simple 2D animation.
//!
//! The agent writes a short Python scene (`draw(c, t)`, see `engines/motion/API.md`). It runs in a locked-down
//! Python (`engines/motion/sandbox.py`): only math, random, numpy and the motion engine; no files, programs or
//! network; a time limit. The scene only produces raw frames; Lara itself turns them into a video with FFmpeg,
//! imports it and puts it on the timeline. Before rendering, `motion_preview` draws a few frames (over the real
//! footage when a time is given) and the vision model describes them, so a model that cannot see can still check
//! its design.

use crate::agent::{Cx, Kind, Out, Plugin, ToolDef, View};
use crate::ffmpeg::tool;
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const MOTION_PY: &str = include_str!("../../../engines/motion/motion.py");
const SANDBOX_PY: &str = include_str!("../../../engines/motion/sandbox.py");
pub const GUIDE: &str = include_str!("../../../engines/motion/API.md");

fn quiet(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// The engine's files, written next to Lara's cache (rewritten when Lara brings a new version).
pub fn engine_dir() -> Result<PathBuf, String> {
    let dir = crate::settings::cache_dir().join("engines").join("motion");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Lara could not prepare the motion engine ({e})."))?;
    for (name, text) in [("motion.py", MOTION_PY), ("sandbox.py", SANDBOX_PY)] {
        let p = dir.join(name);
        if std::fs::read_to_string(&p).ok().as_deref() != Some(text) {
            std::fs::write(&p, text).map_err(|e| format!("Lara could not prepare the motion engine ({e})."))?;
        }
    }
    Ok(dir)
}

/// A Python that has numpy and Pillow (the engine needs both), as (program, leading arguments).
pub fn python() -> Option<(String, Vec<String>)> {
    static FOUND: OnceLock<Option<(String, Vec<String>)>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let tries: [(&str, &[&str]); 3] = [("python", &[]), ("py", &["-3"]), ("python3", &[])];
            tries.iter().filter(|(exe, _)| crate::settings::can_try(exe)).find_map(|(exe, pre)| {
                let ok = quiet(Command::new(exe).args(*pre).args(["-I", "-c", "import numpy, PIL"])).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
                ok.then(|| (exe.to_string(), pre.iter().map(|s| s.to_string()).collect()))
            })
        })
        .clone()
}

/// What to draw and at what size.
#[derive(Clone, Debug)]
pub struct Scene {
    pub code: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration: f64,
    pub transparent: bool,
}

fn number_const(code: &str, name: &str) -> Option<f64> {
    code.lines().find_map(|l| {
        let l = l.trim();
        let rest = l.strip_prefix(name)?.trim_start().strip_prefix('=')?;
        rest.split('#').next()?.trim().parse::<f64>().ok()
    })
}

impl Scene {
    /// Size and rate from the sequence; length and transparency from the code (DURATION, TRANSPARENT) unless given.
    pub fn new(code: &str, width: u32, height: u32, fps: f64, duration: Option<f64>, transparent: Option<bool>) -> Scene {
        let says_transparent = code.lines().any(|l| {
            let l: String = l.split('#').next().unwrap_or("").chars().filter(|c| !c.is_whitespace()).collect();
            l == "TRANSPARENT=True"
        });
        Scene {
            code: code.to_string(),
            width: width.max(16),
            height: height.max(16),
            fps: if fps > 0.0 { fps } else { 30.0 },
            duration: duration.or_else(|| number_const(code, "DURATION")).unwrap_or(5.0).clamp(0.1, 120.0),
            transparent: transparent.unwrap_or(says_transparent),
        }
    }
    fn frame_bytes(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }
}

/// Start the locked-down scene runner. Its standard output is the frames.
fn start(scene: &Scene, mode: &str, times: &[f64], readable: &[PathBuf]) -> Result<(std::process::Child, PathBuf), String> {
    let (exe, pre) = python().ok_or("Motion graphics need Python with numpy and Pillow (pip install numpy pillow). Lara could not find it.")?;
    let dir = engine_dir()?;
    let file = crate::settings::cache_dir().join(format!("scene-{}-{}.py", std::process::id(), crate::agent::unique()));
    std::fs::write(&file, &scene.code).map_err(|e| e.to_string())?;
    let times: Vec<String> = times.iter().map(|t| format!("{t:.4}")).collect();
    let readable: Vec<String> = readable.iter().map(|p| p.display().to_string()).collect();
    let mut c = Command::new(&exe);
    quiet(&mut c)
        .args(&pre)
        .arg("-I")
        .arg(dir.join("sandbox.py"))
        .args([mode.to_string(), file.display().to_string(), scene.width.to_string(), scene.height.to_string(), scene.fps.to_string(), scene.duration.to_string(), if scene.transparent { "1".into() } else { "0".into() }, times.join(","), readable.join("|")])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = c.spawn().map_err(|e| format!("Lara could not start Python for the motion graphic ({e})."))?;
    Ok((child, file))
}

/// The runner's verdict, from the last JSON line it wrote to standard error.
fn verdict(stderr: &str) -> Result<(), String> {
    let last = stderr.lines().rev().find_map(|l| serde_json::from_str::<Value>(l.trim()).ok());
    match last {
        Some(v) if v["ok"] == true => Ok(()),
        Some(v) => Err(v["error"].as_str().unwrap_or("The scene failed.").to_string()),
        None => Err(format!("The scene runner stopped unexpectedly. {}", stderr.lines().last().unwrap_or("").chars().take(300).collect::<String>())),
    }
}

fn wait_for(child: &mut std::process::Child, deadline: Instant, cancel: &AtomicBool) -> Result<std::process::ExitStatus, String> {
    loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(s);
        }
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            return Err("Stopped.".into());
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            return Err("The scene took too long to draw. Make it simpler (fewer blurs, glows and particles) or shorter.".into());
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// Draw single frames (raw RGBA) at the given times.
pub fn frames(scene: &Scene, times: &[f64], readable: &[PathBuf], cancel: &AtomicBool) -> Result<Vec<Vec<u8>>, String> {
    let (mut child, file) = start(scene, "frames", times, readable)?;
    let mut out = child.stdout.take().ok_or("no output")?;
    let mut err = child.stderr.take().ok_or("no errors channel")?;
    let reader = std::thread::spawn(move || {
        let mut b = vec![];
        let _ = out.read_to_end(&mut b);
        b
    });
    let err_reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });
    let status = wait_for(&mut child, Instant::now() + Duration::from_secs(120), cancel);
    let bytes = reader.join().unwrap_or_default();
    let stderr = err_reader.join().unwrap_or_default();
    let _ = std::fs::remove_file(&file);
    status?;
    verdict(&stderr)?;
    let n = scene.frame_bytes();
    if bytes.len() != n * times.len() {
        return Err("The scene's frames came out the wrong size.".into());
    }
    Ok(bytes.chunks(n).map(<[u8]>::to_vec).collect())
}

/// A frame as JPEG for the vision model: over a background picture (a JPEG of the footage) when given,
/// otherwise over mid-grey, at most 1280 pixels wide.
pub fn frame_jpeg(scene: &Scene, rgba: &[u8], background_jpeg: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let dir = crate::settings::cache_dir();
    let tag = crate::agent::unique();
    let raw = dir.join(format!("frame-{tag}.rgba"));
    std::fs::write(&raw, rgba).map_err(|e| e.to_string())?;
    let bg = background_jpeg.map(|b| {
        let p = dir.join(format!("frame-{tag}-bg.jpg"));
        let _ = std::fs::write(&p, b);
        p
    });
    let (w, h) = (scene.width, scene.height);
    let attempt = |bgfile: Option<&PathBuf>| -> Option<Vec<u8>> {
        let mut c = tool("ffmpeg");
        c.args(["-v", "error"]);
        match bgfile {
            Some(b) => c.arg("-i").arg(b),
            None => c.args(["-f", "lavfi", "-i", &format!("color=c=0x5a5a5a:s={w}x{h}")]),
        };
        c.args(["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-i"]).arg(&raw);
        c.args(["-filter_complex", &format!("[0]scale={w}:{h},format=rgb24[b];[b][1]overlay=format=auto,scale='min(1280,iw)':-2"), "-frames:v", "1", "-q:v", "3", "-f", "image2pipe", "-vcodec", "mjpeg", "-"]);
        let o = c.stdin(Stdio::null()).output().ok()?;
        (o.status.success() && o.stdout.len() > 100).then_some(o.stdout)
    };
    let out = bg.as_ref().and_then(|b| attempt(Some(b))).or_else(|| attempt(None));
    let _ = std::fs::remove_file(&raw);
    if let Some(b) = bg {
        let _ = std::fs::remove_file(b);
    }
    out.ok_or_else(|| "Lara could not make a preview picture.".to_string())
}

/// Render the whole scene to a video file. Transparent scenes become ProRes 4444 .mov (with alpha), others H.264 .mp4.
/// The frames are drawn by up to three runners at once (each takes a part of the clip), then encoded in order.
pub fn render(scene: &Scene, out_base: &Path, readable: &[PathBuf], cancel: &AtomicBool) -> Result<PathBuf, String> {
    let out = out_base.with_extension(if scene.transparent { "mov" } else { "mp4" });
    if out.exists() {
        return Err(format!("{} already exists; Lara never overwrites a file.", out.display()));
    }
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("Lara could not make the folder {} ({e}).", d.display()))?;
    }
    let n = ((scene.duration * scene.fps).round() as usize).max(1);
    let parts = if n < 45 { 1 } else { std::thread::available_parallelism().map(|p| p.get()).unwrap_or(2).clamp(1, 3) };
    let bounds: Vec<(usize, usize)> = (0..parts).map(|i| (n * i / parts, n * (i + 1) / parts)).collect();
    let limit = Instant::now() + Duration::from_secs_f64((scene.duration * 60.0 / parts as f64).clamp(90.0, 1800.0));
    let tmp = crate::settings::cache_dir().join(format!("render-{}", crate::agent::unique()));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    // Draw: each runner's frames go to its own file (the runners cannot write files themselves).
    let drawn: Vec<Result<PathBuf, String>> = std::thread::scope(|s| {
        let hs: Vec<_> = bounds
            .iter()
            .enumerate()
            .map(|(i, (a, b))| {
                let tmp = &tmp;
                s.spawn(move || -> Result<PathBuf, String> {
                    let (mut py, file) = start(scene, "clip", &[*a as f64, *b as f64], readable)?;
                    let mut so = py.stdout.take().ok_or("no output")?;
                    let mut se = py.stderr.take().ok_or("no errors channel")?;
                    let part = tmp.join(format!("part{i}.rgba"));
                    let p2 = part.clone();
                    let w = std::thread::spawn(move || std::fs::File::create(&p2).and_then(|mut f| std::io::copy(&mut so, &mut f)));
                    let e = std::thread::spawn(move || {
                        let mut t = String::new();
                        let _ = se.read_to_string(&mut t);
                        t
                    });
                    let st = wait_for(&mut py, limit, cancel);
                    let _ = w.join();
                    let stderr = e.join().unwrap_or_default();
                    let _ = std::fs::remove_file(&file);
                    st?;
                    verdict(&stderr)?;
                    Ok(part)
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("A runner crashed.".into()))).collect()
    });
    let fail = |m: String| {
        let _ = std::fs::remove_dir_all(&tmp);
        let _ = std::fs::remove_file(&out);
        Err(m)
    };
    let mut files = vec![];
    for d in drawn {
        match d {
            Ok(f) => files.push(f),
            Err(e) => return fail(e),
        }
    }
    let expected = n * scene.frame_bytes();
    let got: u64 = files.iter().map(|f| std::fs::metadata(f).map(|m| m.len()).unwrap_or(0)).sum();
    if got as usize != expected {
        return fail("The scene's frames came out the wrong size.".into());
    }
    // Encode, in order.
    let enc: &[&str] = if scene.transparent {
        &["-c:v", "prores_ks", "-profile:v", "4444", "-pix_fmt", "yuva444p10le", "-vendor", "apl0"]
    } else {
        &["-c:v", "libx264", "-preset", "medium", "-crf", "16", "-pix_fmt", "yuv420p", "-movflags", "+faststart"]
    };
    let mut ff = tool("ffmpeg");
    ff.args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{}x{}", scene.width, scene.height), "-r", &format!("{}", scene.fps), "-i", "-"]).args(enc).arg(&out);
    let mut ff = match ff.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(c) => c,
        Err(e) => return fail(format!("Lara could not start FFmpeg ({e}).")),
    };
    let mut stdin = ff.stdin.take();
    let feed = (|| -> std::io::Result<()> {
        let w = stdin.as_mut().ok_or_else(|| std::io::Error::other("no input"))?;
        for f in &files {
            std::io::copy(&mut std::fs::File::open(f)?, w)?;
        }
        Ok(())
    })();
    drop(stdin);
    let status = wait_for(&mut ff, Instant::now() + Duration::from_secs(600), cancel);
    let _ = std::fs::remove_dir_all(&tmp);
    match (feed, status) {
        (Ok(()), Ok(s)) if s.success() => Ok(out),
        (Err(e), _) => {
            let _ = std::fs::remove_file(&out);
            Err(format!("FFmpeg could not take the frames ({e})."))
        }
        (_, Err(e)) => {
            let _ = std::fs::remove_file(&out);
            Err(e)
        }
        _ => {
            let _ = std::fs::remove_file(&out);
            Err("FFmpeg could not write the video.".into())
        }
    }
}

/// Whether a video file keeps transparency (an alpha channel).
pub fn has_alpha(path: &Path) -> bool {
    let o = tool("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=pix_fmt", "-of", "csv=p=0"]).arg(path).stdout(Stdio::piped()).output();
    let f = o.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    f.starts_with("yuva") || f.contains("rgba") || f.contains("argb") || f.contains("bgra") || f.contains("abgr") || f.starts_with("gbrap") || f.starts_with("ya")
}

/// Add a rendered file to the library and (with `at`) put it on the timeline, as one undo step. Files with
/// transparency go on the top video track over the footage, unless a track is given; others are inserted.
pub fn add_and_place(host: &crate::agent::SharedHost, path: &Path, label: &str, at: Option<f64>, track: Option<u64>, transparent: Option<bool>) -> Result<Value, String> {
    let info = crate::ffmpeg::probe(&path.to_string_lossy()).map_err(|e| format!("{} could not be read ({e}).", path.display()))?;
    let transparent = transparent.unwrap_or_else(|| has_alpha(path));
    let mut g = crate::agent::lock_host(host);
    let top = sequence_from_state(&g.state()).3;
    g.begin(&format!("Add {label}"));
    let result = (|| {
        let media = crate::ai::run_one(&mut *g, "media.add", &info).map_err(|e| format!("{} was made but could not be added to the library: {e}", path.display()))?["media"].clone();
        let mut placed = Value::Null;
        if let Some(at) = at {
            let mut p = json!({ "media": media, "at": at });
            match track.or(if transparent { top } else { None }) {
                Some(t) => {
                    p["track"] = json!(t);
                    p["mode"] = json!("overwrite");
                }
                None => p["mode"] = json!("insert"),
            }
            placed = crate::ai::run_one(&mut *g, "clip.add", &p).map_err(|e| format!("It is in the library as media id={media} but could not be placed: {e}"))?;
        }
        Ok(json!({ "ok": true, "path": path.display().to_string(), "media": media, "placed": placed, "transparent": transparent }))
    })();
    g.end();
    result
}

// ---------------------------------------------------------------------------------------------
// The plugin

/// Sequence size and frame rate, and the top video track, read from the project account the model gets.
pub(crate) fn sequence_from_state(state: &str) -> (u32, u32, f64, Option<u64>) {
    let mut size = (1920, 1080, 30.0);
    if let Some(i) = state.find(" fps") {
        let head = &state[..i];
        if let Some(at) = head.rfind(" at ") {
            let fps = head[at + 4..].trim().parse::<f64>().unwrap_or(30.0);
            let dims = head[..at].rsplit(' ').next().unwrap_or("");
            if let Some((w, h)) = dims.split_once('x') {
                size = (w.trim().parse().unwrap_or(1920), h.trim().parse().unwrap_or(1080), fps);
            }
        }
    }
    let top = state.lines().find(|l| l.trim_start().starts_with("track id=") && l.contains("(video")).and_then(|l| l.trim_start()["track id=".len()..].split(|c: char| !c.is_ascii_digit()).next()?.parse().ok());
    (size.0, size.1, size.2, top)
}

fn readable(cx: &Cx) -> Vec<PathBuf> {
    let mut r = vec![];
    if let Some(h) = &cx.harness.home {
        r.push(crate::agent::attachments_dir(h));
    }
    if let Some(p) = cx.project_dir {
        r.push(p.to_path_buf());
    }
    r
}

const NOTES: &str = "\n\n## In Lara\n- The scene is drawn at the sequence's size and frame rate (given in the project account); use c.w and c.h rather than fixed numbers where you can.\n- Keep text inside the title-safe area (5% in from each edge).
- Do not put emoji in text: the fonts cannot draw them (they show as boxes). Draw shapes or icons with the canvas instead.\n- Pictures the person attached (logos, references) can be drawn with c.image(path, …) using the path from the attachment note.\n- Only math, random, numpy and motion can be imported. Scenes cannot read or write other files.\n- Check with motion_preview (give `at`, the timeline time where it will go, to see it over the real footage), fix what the descriptions say is wrong, then motion_create.";

pub struct MotionGraphics;

impl Plugin for MotionGraphics {
    fn name(&self) -> &str {
        "motion-graphics"
    }
    fn tools(&self, _v: &View) -> Vec<ToolDef> {
        if python().is_none() {
            return vec![];
        }
        let code = json!({ "type": "string", "description": "The whole Python scene: from motion import * … def draw(c, t): …" });
        vec![
            ToolDef::new("motion_guide", "How to write a motion graphics scene: the drawing, timing, text and particle functions. Read it once before your first scene.", json!({ "type": "object", "properties": {} }), Kind::Read),
            ToolDef::new(
                "motion_preview",
                "Draw a few frames of a scene and have the vision model describe them, so you can check text, layout, colours and timing before rendering. With `at` (the timeline time where it will go) the frames are shown over the real footage.",
                json!({ "type": "object", "properties": {
                    "code": code,
                    "times": { "type": "array", "items": { "type": "number" }, "description": "Seconds into the scene to look at (default: start, middle, end)." },
                    "at": { "type": "number", "description": "Timeline time the graphic will start at, to preview it over that footage." },
                    "question": { "type": "string", "description": "What to check, if something specific." }
                }, "required": ["code"] }),
                Kind::Read,
            )
            .limit(Duration::from_secs(300)),
            ToolDef::new(
                "motion_create",
                "Render a scene to a video file, add it to the library and put it on the timeline at `at`. Transparent scenes (TRANSPARENT = True) go on the top video track over the footage; others are full-frame shots.",
                json!({ "type": "object", "properties": {
                    "code": code,
                    "name": { "type": "string", "description": "A short name for the file, like lower-third-alex." },
                    "at": { "type": "number", "description": "Timeline time to place it at. Leave out to only add it to the library." },
                    "track": { "type": "integer", "description": "Track id, if not the default." },
                    "duration": { "type": "number", "description": "Seconds; overrides DURATION in the code." }
                }, "required": ["code", "name"] }),
                Kind::Edit,
            )
            .limit(Duration::from_secs(1500)),
        ]
    }
    fn prompt(&self, _v: &View) -> Option<String> {
        python()?;
        Some("# Motion graphics\nYou can make animated titles, lower thirds, kinetic text, end cards, callouts, counters, particles and simple 2D animation by writing a short Python scene. Read motion_guide once, then check your design with motion_preview (the vision model describes the frames; fix anything cut off, unreadable or overlapping), then motion_create to render it and put it on the timeline. Match the person's references (attached pictures) for colours, fonts and layout. Load the motion-titles skill for design rules.".into())
    }
    fn call(&self, name: &str, args: &Value, cx: &Cx) -> Option<Out> {
        let host = &cx.rt.host;
        Some(match name {
            "motion_guide" => Out::ok(json!({ "guide": format!("{GUIDE}{NOTES}") })),
            "motion_preview" => {
                let code = args["code"].as_str().unwrap_or("");
                let state = crate::agent::lock_host(host).state();
                let (w, h, fps, _) = sequence_from_state(&state);
                let scene = Scene::new(code, w, h, fps, None, None);
                let mut times: Vec<f64> = args["times"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
                if times.is_empty() {
                    times = vec![(scene.duration * 0.15).min(0.6), scene.duration / 2.0, (scene.duration - 0.2).max(0.0)];
                }
                times.truncate(6);
                let raw = match frames(&scene, &times, &readable(cx), &cx.rt.cancel) {
                    Ok(f) => f,
                    Err(e) => return Some(Out::fail(e)),
                };
                let at = args["at"].as_f64();
                let ask = args["question"].as_str().filter(|q| !q.trim().is_empty());
                let mut seen = vec![];
                for (t, f) in times.iter().zip(&raw) {
                    let bg = at.and_then(|a| crate::agent::lock_host(host).frame(Some(a + t)).ok());
                    let jpeg = match frame_jpeg(&scene, f, bg.as_deref()) {
                        Ok(j) => j,
                        Err(e) => return Some(Out::fail(e)),
                    };
                    let q = format!(
                        "This is one frame, {t:.2} s in, of an animated graphic being designed for a {w}x{h} video{}. {} Describe exactly what is shown and where (text word for word, positions as fractions of the frame, sizes, colours). Then list problems: text cut off by the frame edge or too close to it, text that is hard to read against what is behind it, things overlapping that should not, anything that looks unfinished.",
                        if bg.is_some() { ", shown over the footage it will sit on" } else { ", shown over plain grey (grey means transparent)" },
                        ask.unwrap_or("")
                    );
                    match cx.rt.brain.describe(&jpeg, &q, &cx.rt.cancel) {
                        Ok(d) => seen.push(json!({ "t": t, "description": d })),
                        Err(e) => return Some(Out::fail(format!("The frames were drawn, but the vision model could not look at them: {e}"))),
                    }
                }
                Out::ok(json!({ "ok": true, "size": format!("{w}x{h}"), "fps": fps, "duration": scene.duration, "transparent": scene.transparent, "frames": seen }))
            }
            "motion_create" => {
                let code = args["code"].as_str().unwrap_or("");
                let state = crate::agent::lock_host(host).state();
                let (w, h, fps, _) = sequence_from_state(&state);
                let scene = Scene::new(code, w, h, fps, args["duration"].as_f64(), None);
                let label: String = args["name"].as_str().unwrap_or("motion").chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).take(60).collect();
                let folder = match cx.project_dir {
                    Some(p) => p.join("Lara motion"),
                    None => crate::settings::data_dir().join("motion"),
                };
                let base = folder.join(format!("{label}-{}", crate::agent::unique()));
                let path = match render(&scene, &base, &readable(cx), &cx.rt.cancel) {
                    Ok(p) => p,
                    Err(e) => return Some(Out::fail(e)),
                };
                match add_and_place(host, &path, &label, args["at"].as_f64(), args["track"].as_u64(), Some(scene.transparent)) {
                    Ok(mut v) => {
                        v["seconds"] = json!(scene.duration);
                        v["size"] = json!(format!("{w}x{h}"));
                        Out::ok(v)
                    }
                    Err(e) => Out::fail(e),
                }
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOWER_THIRD: &str = "from motion import *\nDURATION = 2\nTRANSPARENT = True\n\ndef draw(c, t):\n    u = ease_out_back(progress(t, 0.1, 0.6))\n    x = lerp(-600, 80, u)\n    c.rect(x, c.h - 200, 520, 90, fill=\"#111827\", radius=12, alpha=0.9)\n    c.text(x + 30, c.h - 155, \"ALEX RIVERA\", 44, \"sans-bold\", \"#fff\", anchor=\"lm\")\n";

    fn ready() -> bool {
        let ok = python().is_some();
        if !ok {
            eprintln!("python with numpy and Pillow is not installed; skipping");
        }
        ok
    }

    #[test]
    fn the_scene_settings_are_read_from_the_code() {
        let s = Scene::new(LOWER_THIRD, 1280, 720, 25.0, None, None);
        assert_eq!((s.duration, s.transparent, s.width), (2.0, true, 1280));
        let s = Scene::new("DURATION = 7.5  # long\nTRANSPARENT = False\n", 1920, 1080, 30.0, Some(3.0), None);
        assert_eq!((s.duration, s.transparent), (3.0, false));
        let (w, h, fps, top) = sequence_from_state("Project \"x\". Sequence \"Main\": 1080x1920 at 29.970 fps, 48000 Hz, lasts 0s. Playhead 0s.\n  track id=3 \"Text and overlays\" (video, number 1): empty\n  track id=4 \"Video\" (video, number 2): empty\n");
        assert_eq!((w, h, top), (1080, 1920, Some(3)));
        assert!((fps - 29.97).abs() < 1e-6);
    }

    #[test]
    fn frames_are_drawn_and_mistakes_come_back_as_plain_errors() {
        if !ready() {
            return;
        }
        let no = AtomicBool::new(false);
        let s = Scene::new(LOWER_THIRD, 320, 180, 30.0, None, None);
        let f = frames(&s, &[0.0, 1.0], &[], &no).unwrap();
        assert_eq!(f.len(), 2);
        assert!(f[1].chunks(4).any(|p| p[3] > 0), "something is drawn at 1 s");
        assert!(f[0].chunks(4).take(100).all(|p| p[3] == 0), "transparent around it");
        let jpeg = frame_jpeg(&s, &f[1], None).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8], "a JPEG for the vision model");
        let bad = Scene::new("from motion import *\ndef draw(c, t):\n    c.rect(0, 0, 10)\n", 64, 36, 30.0, Some(1.0), None);
        let e = frames(&bad, &[0.0], &[], &no).unwrap_err();
        assert!(e.contains("scene.py line 3"), "{e}");
        let sneaky = Scene::new("import os\ndef draw(c, t): pass\n", 64, 36, 30.0, Some(1.0), None);
        assert!(frames(&sneaky, &[0.0], &[], &no).unwrap_err().contains("cannot import os"));
        let private = if cfg!(windows) { "C:/Windows/win.ini" } else { "/etc/hosts" };
        let reads = Scene::new(&format!("from motion import *\ndef draw(c, t):\n    Path('{private}').read_text()\n"), 64, 36, 30.0, Some(1.0), None);
        assert!(frames(&reads, &[0.0], &[], &no).unwrap_err().contains("can only read fonts"));
    }

    #[test]
    fn a_transparent_scene_renders_to_prores_with_alpha_and_an_opaque_one_to_h264() {
        if !ready() {
            return;
        }
        let no = AtomicBool::new(false);
        let dir = std::env::temp_dir().join(format!("lara-motion-{}", crate::agent::unique()));
        let s = Scene::new(LOWER_THIRD, 640, 360, 30.0, Some(1.0), None);
        let p = render(&s, &dir.join("lt"), &[], &no).unwrap();
        assert_eq!(p.extension().unwrap(), "mov");
        let info = crate::ffmpeg::probe(&p.to_string_lossy()).unwrap();
        assert!((info["duration"].as_f64().unwrap() - 1.0).abs() < 0.1, "{info}");
        let pix = tool("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=pix_fmt", "-of", "csv=p=0"]).arg(&p).output().unwrap();
        assert!(String::from_utf8_lossy(&pix.stdout).contains("yuva"), "it keeps its transparency");
        assert!(render(&s, &dir.join("lt"), &[], &no).unwrap_err().contains("never overwrites"));
        let card = Scene::new("from motion import *\nBACKGROUND = '#202040'\ndef draw(c, t):\n    c.text(c.w/2, c.h/2, 'THE END', 60)\n", 640, 360, 30.0, Some(0.5), None);
        assert_eq!(render(&card, &dir.join("end"), &[], &no).unwrap().extension().unwrap(), "mp4");
        // A longer clip is drawn in parts at the same time; the frames still come out whole and in order.
        let long = Scene::new("from motion import *\nfrom dataclasses import dataclass\n@dataclass\nclass Dot:\n    x: float\ndef draw(c, t):\n    d = Dot(x=t * 100)\n    c.circle(20 + d.x, 50, 10, fill='#fff')\n", 320, 180, 30.0, Some(3.0), None);
        let p = render(&long, &dir.join("long"), &[], &no).unwrap();
        let info = crate::ffmpeg::probe(&p.to_string_lossy()).unwrap();
        assert!((info["duration"].as_f64().unwrap() - 3.0).abs() < 0.1, "{info}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
