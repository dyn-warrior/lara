//! Running FFmpeg and ffprobe.

use crate::Result;
use serde_json::{json, Value};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};

/// Where a tool lives: a folder named in LARA_FFMPEG_DIR, next to Lara itself, or on the PATH.
pub(crate) fn locate(name: &str) -> PathBuf {
    let file = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    let mut places = vec![];
    if let Ok(dir) = std::env::var("LARA_FFMPEG_DIR") {
        places.push(PathBuf::from(dir));
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)) {
        places.push(dir.join("ffmpeg"));
        places.push(dir);
    }
    places.into_iter().map(|d| d.join(&file)).find(|p| p.is_file()).or_else(|| crate::addons::find_program(name)).unwrap_or_else(|| PathBuf::from(name))
}

/// Whether FFmpeg can be started (Lara needs it to read and write video).
pub fn available() -> bool {
    tool("ffmpeg").arg("-version").stdout(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
}

/// A command for one of the tools, set up so no console window flashes on screen.
pub fn tool(name: &str) -> Command {
    let mut c = Command::new(locate(name));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c.stdin(Stdio::null()).stderr(Stdio::null());
    c
}

fn missing(e: std::io::Error) -> String {
    format!("Lara could not start FFmpeg, the program it uses to read and write video ({e}).")
}

const PICTURES: [&str; 9] = ["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "tga", "heic"];

fn ratio(s: Option<&str>) -> Option<f64> {
    let (a, b) = s?.split_once('/')?;
    let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
    (b > 0.0 && a > 0.0).then(|| a / b)
}

/// Read a file's details, in the shape the `media.add` command takes.
pub fn probe(path: &str) -> Result<Value> {
    if !std::path::Path::new(path).is_file() {
        return Err(format!("Lara could not find the file {path}."));
    }
    let out = tool("ffprobe")
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams", path])
        .output()
        .map_err(missing)?;
    let v: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let video = streams.iter().find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
    let audio = streams.iter().find(|s| s["codec_type"] == "audio");
    if video.is_none() && audio.is_none() {
        return Err(format!("Lara cannot read {path}. It does not look like a video, sound or picture file."));
    }
    let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
    let seconds = |x: &Value| x.as_str().and_then(|s| s.parse::<f64>().ok());
    let duration = seconds(&v["format"]["duration"])
        .or_else(|| video.and_then(|s| seconds(&s["duration"])))
        .or_else(|| audio.and_then(|s| seconds(&s["duration"])))
        .unwrap_or(0.0);
    let (mut width, mut height) = (0, 0);
    let mut fps = 30.0;
    if let Some(s) = video {
        width = s["width"].as_u64().unwrap_or(0);
        height = s["height"].as_u64().unwrap_or(0);
        fps = ratio(s["avg_frame_rate"].as_str()).or_else(|| ratio(s["r_frame_rate"].as_str())).unwrap_or(30.0);
        // Phones store sideways video with a note to turn it; FFmpeg turns it when decoding.
        let turn = s["side_data_list"]
            .as_array()
            .and_then(|l| l.iter().find_map(|d| d["rotation"].as_f64()))
            .or_else(|| s["tags"]["rotate"].as_str().and_then(|r| r.parse().ok()))
            .unwrap_or(0.0);
        if (turn.abs() as i64) % 180 == 90 {
            std::mem::swap(&mut width, &mut height);
        }
    }
    let kind = if video.is_none() {
        "audio"
    } else if PICTURES.contains(&ext.as_str()) || (audio.is_none() && duration < 0.05) {
        "image"
    } else {
        "video"
    };
    // Cameras often write the time of day the file starts at.
    let tc_text = v["format"]["tags"]["timecode"].as_str().map(str::to_string).or_else(|| streams.iter().find_map(|s| s["tags"]["timecode"].as_str().map(str::to_string)));
    let timecode = tc_text.and_then(|t| {
        let parts: Vec<f64> = t.split([':', ';']).map(|x| x.trim().parse::<f64>()).collect::<std::result::Result<_, _>>().ok()?;
        (parts.len() == 4).then(|| parts[0] * 3600.0 + parts[1] * 60.0 + parts[2] + parts[3] / fps.max(1.0))
    });
    let mut info = json!({
        "path": path,
        "kind": kind,
        "duration": if kind == "image" { 0.0 } else { duration },
        "width": width,
        "height": height,
        "fps": fps.clamp(1.0, 240.0),
        "hasVideo": video.is_some(),
        "hasAudio": audio.is_some() && kind != "image",
    });
    if let Some(t) = timecode {
        info["timecode"] = json!(t);
    }
    // Size and time of change, so a file that is changed later can be noticed.
    if let Ok(meta) = std::fs::metadata(path) {
        info["size"] = json!(meta.len());
        info["modified"] = json!(meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs()));
    }
    Ok(info)
}

/// The rate and first number of a picture sequence kept in the library as `pattern#fps=24&start=1&count=100`.
pub fn sequence_of(path: &str) -> Option<(String, f64, i64)> {
    let (pattern, rest) = path.split_once('#')?;
    let mut fps = None;
    let mut start = 1;
    for kv in rest.split('&') {
        match kv.split_once('=') {
            Some(("fps", v)) => fps = v.parse().ok(),
            Some(("start", v)) => start = v.parse().unwrap_or(1),
            _ => {}
        }
    }
    pattern.contains('%').then_some(())?;
    Some((pattern.to_string(), fps?, start))
}

/// What FFmpeg is told about an input: a file, or numbered pictures with their rate. `seek` is in seconds.
pub fn input_args(path: &str, seek: Option<f64>) -> Vec<String> {
    let mut a: Vec<String> = vec![];
    let file = match sequence_of(path) {
        Some((pattern, fps, start)) => {
            a.extend(["-framerate".to_string(), fps.to_string(), "-start_number".to_string(), start.to_string()]);
            pattern
        }
        None => path.to_string(),
    };
    if let Some(t) = seek {
        a.extend(["-ss".to_string(), format!("{t:.4}")]);
    }
    a.extend(["-i".to_string(), file]);
    a
}

/// A small JPEG of the picture at `at` seconds, `height` pixels tall.
pub fn thumbnail(path: &str, at: f64, height: u32) -> Result<Vec<u8>> {
    let out = tool("ffmpeg")
        .args(["-v", "error"])
        .args(input_args(path, Some(at)))
        .args(["-frames:v", "1"])
        .args(["-vf", &format!("scale=-2:{height}"), "-f", "image2pipe", "-c:v", "mjpeg", "-q:v", "6", "-"])
        .output()
        .map_err(missing)?;
    if out.stdout.is_empty() {
        return Err("Lara could not make a small picture of this file.".into());
    }
    Ok(out.stdout)
}

/// One picture file as raw pixels (red, green, blue, alpha) at the size asked for.
pub fn still(path: &str, w: u32, h: u32) -> Result<Vec<u8>> {
    let out = tool("ffmpeg")
        .args(["-v", "error", "-i", path, "-frames:v", "1", "-vf", &format!("scale={w}:{h}")])
        .args(["-pix_fmt", "rgba", "-f", "rawvideo", "-"])
        .output()
        .map_err(missing)?;
    if out.stdout.len() != (w * h * 4) as usize {
        return Err(format!("Lara could not read the picture {path}."));
    }
    Ok(out.stdout)
}

/// A file's whole sound as 16-bit stereo samples at `rate` per second.
pub fn sound(path: &str, rate: u32) -> Result<Vec<i16>> {
    let out = tool("ffmpeg")
        .args(["-v", "error", "-i", path, "-vn", "-ac", "2", "-ar", &rate.to_string(), "-f", "s16le", "-"])
        .output()
        .map_err(missing)?;
    Ok(out.stdout.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect())
}

/// Reads a video's frames one after another, restarting FFmpeg only when asked to jump.
pub struct FrameReader {
    path: String,
    pub w: u32,
    pub h: u32,
    fps: f64,
    /// Filters applied to the file's picture before it is brought to the working rate and size (deinterlacing, in-between frames).
    filter: Option<String>,
    child: Option<Child>,
    out: Option<ChildStdout>,
    /// Time in the file of the first frame this run produced.
    base: f64,
    /// Which frame of this run is in `buf`; -1 before the first.
    index: i64,
    buf: Vec<u8>,
    ended: bool,
}

impl FrameReader {
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn fps(&self) -> f64 {
        self.fps
    }

    pub fn filter(&self) -> Option<&str> {
        self.filter.as_deref()
    }

    pub fn with_filter(path: &str, w: u32, h: u32, fps: f64, filter: Option<String>) -> FrameReader {
        let mut r = FrameReader::new(path, w, h, fps);
        r.filter = filter;
        r
    }

    pub fn new(path: &str, w: u32, h: u32, fps: f64) -> FrameReader {
        FrameReader {
            path: path.to_string(),
            w,
            h,
            fps,
            filter: None,
            child: None,
            out: None,
            base: 0.0,
            index: -1,
            buf: vec![0; (w * h * 4) as usize],
            ended: false,
        }
    }

    fn stop(&mut self) {
        self.out = None;
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    fn start(&mut self, at: f64) {
        self.stop();
        // Start on a frame of the grid the frames are counted on, so seeking between two frames does not shift every picture after it.
        self.base = (at.max(0.0) * self.fps).round() / self.fps;
        self.index = -1;
        self.ended = false;
        let spawned = tool("ffmpeg")
            .args(["-v", "error"])
            .args(input_args(&self.path, Some(self.base)))
            .args(["-an", "-sn"])
            .args(["-vf", &format!("{}fps={},scale={}:{}", self.filter.as_ref().map(|f| format!("{f},")).unwrap_or_default(), self.fps, self.w, self.h)])
            .args(["-pix_fmt", "rgba", "-f", "rawvideo", "-"])
            .stdout(Stdio::piped())
            .spawn();
        match spawned {
            Ok(mut c) => {
                self.out = c.stdout.take();
                self.child = Some(c);
            }
            Err(_) => self.ended = true,
        }
    }

    fn read_one(&mut self) -> bool {
        let Some(out) = &mut self.out else { return false };
        // Read into a spare buffer so a short read at the end of the file keeps the last good frame.
        let mut next = vec![0u8; self.buf.len()];
        if out.read_exact(&mut next).is_ok() {
            self.buf = next;
            self.index += 1;
            true
        } else {
            self.ended = true;
            false
        }
    }

    /// The frame showing at `at` seconds into the file. Past the end, the last frame stays.
    pub fn frame_at(&mut self, at: f64) -> &[u8] {
        let wanted = ((at - self.base) * self.fps).round() as i64;
        let near = wanted >= self.index && wanted - self.index <= (self.fps * 2.0) as i64;
        if self.child.is_none() || !near || (self.ended && wanted < self.index) {
            self.start(at);
            self.read_one();
            return &self.buf;
        }
        while self.index < wanted && !self.ended {
            if !self.read_one() {
                break;
            }
        }
        &self.buf
    }
}

impl Drop for FrameReader {
    fn drop(&mut self) {
        self.stop();
    }
}
