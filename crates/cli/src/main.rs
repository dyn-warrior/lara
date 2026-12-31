//! Lara without the window: run commands, add files and export from a terminal or a script.
//!
//!   lara-cli commands
//!   lara-cli formats
//!   lara-cli film.lara add clip1.mp4 music.mp3
//!   lara-cli film.lara do clip.add '{"media": 5}'
//!   lara-cli film.lara show
//!   lara-cli film.lara frame 2.5 frame.png
//!   lara-cli film.lara mcp      (Claude Code or another MCP client edits the file; lara-cli mcp-command shows how)
//!   lara-cli film.lara export out.mp4 [youtube|social|friend|best | --format mp4 --quality 18]
//!   lara-cli 3d eval|lint|render|draw|inspect|spec ...   (Lara's 3D engine; lara-cli 3d help)

mod model3d;

use lara_core::time::secs;
use lara_core::{commands, Session};
use lara_media::{export, ffmpeg, picture::Picture};
use serde_json::{json, Value};
use std::io::Write;
use std::process::{ExitCode, Stdio};

const BACKSLASH: char = '\\';

fn main() -> ExitCode {
    lara_media::settings::widen_path();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("3d") {
        return model3d::main(&args[1..]);
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["commands"] => {
            for c in commands::all() {
                println!("{:<28} {:<38} {}", c.id, c.title, c.keys);
            }
            Ok(())
        }
        ["commands", "--json"] => print(&commands::list()),
        ["formats"] => print(&export::formats()),
        // MCP over stdio: to the running app, or straight on a project file (saved after every edit).
        ["mcp"] => {
            lara_media::mcpserve::bridge_stdio();
            Ok(())
        }
        [file, "mcp"] => serve_file(file),
        ["mcp-command"] => {
            println!("{}", lara_media::mcpserve::claude_code_command());
            Ok(())
        }
        [file, rest @ ..] if !rest.is_empty() => with_project(file, rest),
        _ => Err("Usage: lara-cli <project.lara> add|do|show|frame|export|mcp ...   or   lara-cli commands".into()),
    }
}

/// A project file worked on from a terminal (behind the MCP server).
struct Terminal {
    s: Session,
    dir: Option<std::path::PathBuf>,
}

impl lara_media::ai::Host for Terminal {
    fn state(&mut self) -> String {
        lara_core::ai::project_state(&self.s)
    }
    fn timeline(&mut self) -> Value {
        lara_media::timeline::timeline_of(&self.s)
    }
    fn run(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        let mut sounds = lara_media::sound::Sounds::default();
        if lara_media::analysis::needs_listening(id) {
            sounds.load_all(&self.s.project);
        }
        let params = lara_media::bridge::before(&mut self.s, &sounds, id, params)?;
        let out = self.s.run(id, &params).map_err(|e| e.0)?;
        lara_media::bridge::after(id, &params, &out)?;
        if lara_media::settings::changes_settings(id) {
            lara_media::settings::save_prefs(&self.s.prefs)?;
        }
        Ok(out)
    }
    fn begin(&mut self, label: &str) {
        self.s.begin_group(label);
    }
    fn end(&mut self) {
        self.s.end_group();
    }
    fn project_dir(&mut self) -> Option<std::path::PathBuf> {
        self.dir.clone()
    }
    fn library(&mut self) -> Vec<Value> {
        lara_media::ai::library_of(&self.s)
    }
    fn frame(&mut self, at: Option<f64>) -> Result<Vec<u8>, String> {
        let seq = &self.s.project.seq;
        let t = at.map(|x| seq.fps.snap(secs(x.max(0.0)))).unwrap_or(self.s.playhead);
        let k = (768.0 / seq.width.max(seq.height) as f64).min(1.0);
        let (w, h) = (((seq.width as f64 * k) as u32).max(2) & !1, ((seq.height as f64 * k) as u32).max(2) & !1);
        let mut picture = Picture::new(w, h);
        let pixels = picture.frame(&self.s.project, t).to_vec();
        let mut child = ffmpeg::tool("ffmpeg")
            .args(["-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-i", "-", "-frames:v", "1", "-f", "mjpeg", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut stdin = child.stdin.take().unwrap();
        let writer = std::thread::spawn(move || stdin.write_all(&pixels));
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        let _ = writer.join();
        Ok(out.stdout)
    }
}

/// The project file behind the MCP server: each call works on it and it is saved after every change.
struct Saved {
    t: std::sync::Arc<std::sync::Mutex<Terminal>>,
    file: String,
}

impl Saved {
    fn save(&self, t: &mut Terminal) {
        if t.s.dirty {
            if std::fs::write(&self.file, t.s.to_file_text()).is_ok() {
                t.s.dirty = false;
            }
        }
    }
}

impl lara_media::ai::Host for Saved {
    fn state(&mut self) -> String {
        self.t.lock().unwrap().state()
    }
    fn timeline(&mut self) -> Value {
        self.t.lock().unwrap().timeline()
    }
    fn run(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        let mut t = self.t.lock().unwrap();
        let out = t.run(id, params);
        if !t.s.grouping() {
            self.save(&mut t);
        }
        out
    }
    fn begin(&mut self, label: &str) {
        self.t.lock().unwrap().begin(label);
    }
    fn end(&mut self) {
        let mut t = self.t.lock().unwrap();
        t.end();
        self.save(&mut t);
    }
    fn frame(&mut self, at: Option<f64>) -> Result<Vec<u8>, String> {
        self.t.lock().unwrap().frame(at)
    }
    fn project_dir(&mut self) -> Option<std::path::PathBuf> {
        self.t.lock().unwrap().project_dir()
    }
    fn library(&mut self) -> Vec<Value> {
        self.t.lock().unwrap().library()
    }
}

fn serve_file(file: &str) -> Result<(), String> {
    let mut s = match std::fs::read_to_string(file) {
        Ok(text) => Session::from_file_text(&text).map_err(|e| e.0)?,
        Err(_) => Session::new(std::path::Path::new(file).file_stem().and_then(|n| n.to_str()).unwrap_or("Untitled")),
    };
    s.prefs = lara_media::settings::load_prefs();
    lara_core::commands::prefs::apply(&mut s, !std::path::Path::new(file).exists());
    let dir = std::path::Path::new(file).canonicalize().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let t = std::sync::Arc::new(std::sync::Mutex::new(Terminal { s, dir }));
    let file = file.to_string();
    let backend = FileBackend { t, file, h: std::sync::Arc::new(lara_media::agent::Harness::standard(None)) };
    lara_media::mcpserve::serve_stdio(&backend);
    Ok(())
}

/// MCP on a project file, without the app: the editing tools, plus Lara's 3D Studio (which needs no window).
struct FileBackend {
    t: std::sync::Arc<std::sync::Mutex<Terminal>>,
    file: String,
    h: std::sync::Arc<lara_media::agent::Harness>,
}

impl FileBackend {
    fn studio_tools(&self) -> Vec<lara_media::agent::ToolDef> {
        lara_media::agent::media_tools(&self.h).into_iter().filter(|t| t.name.starts_with("model3d_") || t.name.starts_with("breakdown_")).collect()
    }
}

impl lara_media::mcpserve::Backend for FileBackend {
    fn host(&self) -> Result<Box<dyn lara_media::ai::Host>, String> {
        Ok(Box::new(Saved { t: self.t.clone(), file: self.file.clone() }))
    }
    fn more_tools(&self) -> Vec<Value> {
        self.studio_tools().iter().map(lara_media::mcpserve::tool_of).collect()
    }
    fn more_call(&self, name: &str, args: &Value) -> Option<lara_media::mcpserve::Answer> {
        if !self.studio_tools().iter().any(|t| t.name == name) {
            return None;
        }
        let rt = lara_media::agent::Rt {
            brain: lara_media::claude::brain(&lara_media::ai::Config::load()),
            host: std::sync::Arc::new(std::sync::Mutex::new(Saved { t: self.t.clone(), file: self.file.clone() })),
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            emit: std::sync::Arc::new(|_| {}),
            // Nobody to ask without the window: anything that would need a yes is refused.
            ask: std::sync::Arc::new(|_| lara_media::workspace::Approval::No),
        };
        lara_media::agent::media_call(&self.h, &rt, name, args).map(lara_media::mcpserve::answer_of)
    }
}

fn print(v: &Value) -> Result<(), String> {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
    Ok(())
}

fn with_project(file: &str, rest: &[&str]) -> Result<(), String> {
    let mut s = match std::fs::read_to_string(file) {
        Ok(text) => Session::from_file_text(&text).map_err(|e| e.0)?,
        Err(_) => Session::new(std::path::Path::new(file).file_stem().and_then(|n| n.to_str()).unwrap_or("Untitled")),
    };
    // Your own settings come along, and a command that changes them saves them.
    s.prefs = lara_media::settings::load_prefs();
    lara_core::commands::prefs::apply(&mut s, !std::path::Path::new(file).exists());
    let mut changed = false;
    match rest {
        ["add", files @ ..] => {
            for f in files {
                let full = std::fs::canonicalize(f).map_err(|_| format!("Lara could not find the file {f}."))?;
                let full = full.to_string_lossy().trim_start_matches(r"\\?\").to_string();
                let info = ffmpeg::probe(&full)?;
                let out = s.run("media.add", &info).map_err(|e| e.0)?;
                println!("{} -> file {}", f, out["media"]);
            }
            changed = true;
        }
        ["do", id] | ["do", id, _] => {
            let params: Value = match rest.get(2) {
                Some(text) => serde_json::from_str(text).map_err(|e| format!("The settings are not valid JSON ({e})."))?,
                None => json!({}),
            };
            let mut sounds = lara_media::sound::Sounds::default();
            if lara_media::analysis::needs_listening(id) {
                sounds.load_all(&s.project);
            }
            let params = lara_media::bridge::before(&s, &sounds, id, &params)?;
            let out = s.run(id, &params).map_err(|e| e.0)?;
            lara_media::bridge::after(id, &params, &out)?;
            if lara_media::settings::changes_settings(id) {
                lara_media::settings::save_prefs(&s.prefs)?;
            }
            // Exports put in the queue and started are done now.
            if s.queue_active {
                let cell = std::cell::RefCell::new(std::mem::take(&mut s));
                lara_media::queue::run_queue(&|f| f(&mut cell.borrow_mut()), &|| {
                    for q in &cell.borrow().queue {
                        if q.state == "done" || q.state == "failed" {
                            eprintln!("{}: {}{}", q.title, q.state, if q.error.is_empty() { String::new() } else { format!(" ({})", q.error) });
                        }
                    }
                });
                s = cell.into_inner();
            }
            // Stand-in files are made now, and then used.
            if *id == "media.create-proxies" && out.get("plan").is_some() {
                let preset = out["preset"].as_str().unwrap_or("h264_half").to_string();
                let dest = out["destination"].as_str().map(str::to_string).unwrap_or_else(|| format!("{}/proxies", lara_media::settings::cache_dir().to_string_lossy()));
                let made = lara_media::files::run_plan(&out["plan"], &preset, lara_media::files::scale_of(&preset), &dest, &mut |n, total, f| { eprint!("
File {} of {total}: {:.0}%  ", n + 1, f * 100.0); true })?;
                eprintln!();
                let map: serde_json::Map<String, Value> = made.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
                if out["attach"].as_bool().unwrap_or(true) {
                    s.run("media.create-proxies", &json!({ "made": map, "preset": preset })).map_err(|e| e.0)?;
                }
                println!("Made {} proxy file(s) in {dest}", made.len());
            }
            // Project manager: copy the files, then ask again with them to write the new project.
            if *id == "file.collect" && out.get("plan").is_some() && out.get("dryRun").is_none() {
                let made = lara_media::manager::run_plan(&out["plan"], out["overwrite"].as_bool().unwrap_or(false), &mut |n, total, _| { eprint!("
File {} of {total}  ", n + 1); true })?;
                eprintln!();
                let mut again: Value = serde_json::from_str(rest.get(2).copied().unwrap_or("{}")).unwrap_or(json!({}));
                again["made"] = made;
                let done = s.run(id, &again).map_err(|e| e.0)?;
                lara_media::bridge::after(id, &again, &done)?;
                println!("Project written to {}", done["path"]);
            }
            // Rendering: draw what was planned, then hand the files back to be kept.
            if matches!(*id, "sequence.render-in-to-out" | "sequence.render-effects-in-to-out" | "sequence.render-selection" | "sequence.render-audio") && out.get("plan").and_then(Value::as_array).map_or(false, |a| !a.is_empty()) {
                let mut sounds = lara_media::sound::Sounds::default();
                for m in s.project.media.iter().filter(|m| m.has_audio) {
                    if let Ok(d) = ffmpeg::sound(&m.path, lara_media::sound::RATE) {
                        sounds.put(m.id, Some(d));
                    }
                }
                let dir = lara_media::settings::cache_dir().join("render").to_string_lossy().replace(BACKSLASH, "/");
                let made = lara_media::rendercache::run_plan(&s.project, &sounds.bank, &out, &dir, &mut |n, total, f| { eprint!("
Stretch {} of {total}: {:.0}%  ", n + 1, f * 100.0); true })?;
                eprintln!();
                let kept = s.run(id, &json!({ "made": made })).map_err(|e| e.0)?;
                println!("Rendered and kept {} file(s)", kept["attached"]);
            }
            print(&out)?;
            changed = true;
        }
        ["show"] => print(&s.view())?,
        ["frame", at, out] => {
            let at: f64 = at.parse().map_err(|_| "Give the time in seconds.".to_string())?;
            let seq = &s.project.seq;
            let (w, h) = (seq.width, seq.height);
            let mut picture = Picture::new(w, h);
            let pixels = picture.frame(&s.project, seq.fps.snap(secs(at))).to_vec();
            let mut child = ffmpeg::tool("ffmpeg")
                .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-i", "-", "-frames:v", "1", out])
                .stdin(Stdio::piped())
                .spawn()
                .map_err(|e| e.to_string())?;
            child.stdin.take().unwrap().write_all(&pixels).map_err(|e| e.to_string())?;
            child.wait().map_err(|e| e.to_string())?;
        }
        ["export", out, more @ ..] => {
            // A ready-made choice first, then the changes asked for.
            let mut settings = lara_core::exporting::builtin("youtube").unwrap();
            let mut it = more.iter();
            while let Some(word) = it.next() {
                let mut value = |what: &str| it.next().map(|v| v.to_string()).ok_or(format!("{what} needs a value"));
                match *word {
                    "--format" => settings.format = value("--format")?,
                    "--quality" => settings.quality = value("--quality")?.parse().map_err(|_| "--quality needs a number")?,
                    "--from" | "--to" => {
                        let v: f64 = value(word)?.parse().map_err(|_| format!("{word} needs a time in seconds"))?;
                        settings.range = "custom".into();
                        if *word == "--from" { settings.start_seconds = v; if settings.end_seconds <= v { settings.end_seconds = lara_core::time::to_secs(s.project.seq.duration()); } } else { settings.end_seconds = v; }
                    }
                    "--fps" => settings.fps = value("--fps")?.parse().map_err(|_| "--fps needs a number")?,
                    "--width" => settings.width = value("--width")?.parse().map_err(|_| "--width needs a number")?,
                    "--height" => settings.height = value("--height")?.parse().map_err(|_| "--height needs a number")?,
                    "--loudness" => settings.loudness_lufs = Some(value("--loudness")?.parse().map_err(|_| "--loudness needs a number")?),
                    "--no-audio" => settings.audio = false,
                    "--captions-file" => settings.caption_sidecar = value("--captions-file")?,
                    preset => {
                        let keep = (settings.range.clone(), settings.start_seconds, settings.end_seconds);
                        settings = lara_core::exporting::builtin(preset).ok_or(format!("There is no export choice called \"{preset}\"."))?;
                        (settings.range, settings.start_seconds, settings.end_seconds) = keep;
                    }
                }
            }
            let job = export::Job::new(&s.project, settings, out)?;
            let started = std::time::Instant::now();
            let mut last = -1;
            export::export(&s.project, &job, &mut |p| {
                let pct = (p * 100.0) as i64;
                if pct / 10 != last / 10 {
                    eprintln!("{pct}%");
                    last = pct;
                }
                true
            })?;
            println!("Exported {} in {:.1} s", job.path, started.elapsed().as_secs_f64());
        }
        _ => return Err("Lara did not understand that. Try: add, do, show, frame or export.".into()),
    }
    if changed {
        std::fs::write(file, s.to_file_text()).map_err(|e| format!("Lara could not save {file} ({e})."))?;
    }
    Ok(())
}
