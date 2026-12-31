#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod player;
mod studio;
mod updates;

use lara_core::time::{secs, to_secs, Tick};
use lara_core::{commands, Session};
use lara_media::export::{self, Job};
use lara_media::picture::Picture;
use lara_media::sound::{peaks, Sounds};
use lara_media::ffmpeg;
use player::Player;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager, State};

struct Engine {
    session: Mutex<Session>,
    picture: Mutex<Option<Picture>>,
    grid: Mutex<lara_media::multicam::Grid>,
    /// How many pictures were drawn for the screen and how long that took in all (seconds).
    frames: Mutex<(u64, f64)>,
    /// The export queue is being worked through on its own thread.
    queue_running: AtomicBool,
    sounds: Mutex<Sounds>,
    player: Player,
    stop_export: AtomicBool,
    refreshing: AtomicBool,
    again: AtomicBool,
    /// Automatic copies of the work open now (made by this session, or the copy it was recovered from). Once the
    /// project is saved they hold nothing the saved file lacks, so they are deleted and Lara does not offer them again.
    copies: Mutex<Vec<String>>,
    /// The AI helper: the conversation, whether it is working, a request to stop it, and its settings.
    /// The agent harness (plugins, jobs) and the chat being shown.
    ai_harness: Arc<lara_media::agent::Harness>,
    ai_agent: Mutex<Option<Arc<lara_media::agent::Agent>>>,
    ai_busy: AtomicBool,
    ai_stop: Arc<AtomicBool>,
    /// Questions waiting for the person's answer (may Lara run this command?), by id.
    ai_questions: Mutex<std::collections::HashMap<u64, std::sync::mpsc::Sender<lara_media::workspace::Approval>>>,
    ai_config: Mutex<lara_media::ai::Config>,
}

type Shared<'a> = State<'a, Arc<Engine>>;

impl Engine {
    /// Hand the current project to the sound player, and (in the background) load any sound it still
    /// needs and apply the sound effects on its clips.
    fn changed(self: &Arc<Self>) {
        let project = self.session.lock().unwrap().project.clone();
        let project = lara_core::multicam::with_sound(&project).unwrap_or(project);
        self.player.set_project(Arc::new(project));
        self.again.store(true, Ordering::SeqCst);
        if self.refreshing.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            loop {
                me.again.store(false, Ordering::SeqCst);
                let project = me.session.lock().unwrap().project.clone();
                let project = lara_core::multicam::with_sound(&project).unwrap_or(project);
                let wanted = me.sounds.lock().unwrap().wanted(&project);
                for (id, path) in wanted {
                    let samples = ffmpeg::sound(&path, lara_media::sound::RATE).ok();
                    let mut sounds = me.sounds.lock().unwrap();
                    sounds.put(id, samples);
                    me.player.set_bank(sounds.bank.clone());
                }
                let jobs = me.sounds.lock().unwrap().pending_fx(&project);
                for job in jobs {
                    let dry = me.sounds.lock().unwrap().bank.get(&job.media).cloned();
                    if let Some(dry) = dry {
                        let wet = lara_media::sound::apply_effects(&dry, &job.effects);
                        let mut sounds = me.sounds.lock().unwrap();
                        sounds.put_fx(&job, wet);
                        me.player.set_bank(sounds.bank.clone());
                    }
                }
                let jobs = me.sounds.lock().unwrap().pending_strips(&project);
                for job in jobs {
                    let bank = me.sounds.lock().unwrap().bank.clone();
                    let wet = lara_media::sound::Sounds::render_strip(&project, &bank, &job);
                    let mut sounds = me.sounds.lock().unwrap();
                    sounds.put_strip(&job, wet);
                    me.player.set_bank(sounds.bank.clone());
                }
                if !me.again.load(Ordering::SeqCst) {
                    break;
                }
            }
            me.refreshing.store(false, Ordering::SeqCst);
        });
    }

    fn view(&self) -> Value {
        self.session.lock().unwrap().view()
    }

    /// The picture at `t` as a JPEG, preceded by the time as 8 bytes.
    fn frame(&self, t: Tick) -> Vec<u8> {
        let project = self.session.lock().unwrap().project.clone();
        let (w, h) = (project.seq.width as f64, project.seq.height as f64);
        let k = (960.0 / w.max(h)).min(1.0);
        let (pw, ph) = (((w * k) as u32).max(2) & !1, ((h * k) as u32).max(2) & !1);
        let mut slot = self.picture.lock().unwrap();
        if slot.as_ref().map(|p| p.size()) != Some((pw, ph)) {
            *slot = Some(Picture::new(pw, ph));
        }
        slot.as_mut().unwrap().use_proxies = project.proxies_on;
        slot.as_mut().unwrap().use_render_cache = true;
        let drawn = std::time::Instant::now();
        let rgba = slot.as_mut().unwrap().frame(&project, t);
        { let mut f = self.frames.lock().unwrap(); f.0 += 1; f.1 += drawn.elapsed().as_secs_f64(); }
        let mut out = to_secs(t).to_le_bytes().to_vec();
        let mut jpeg = vec![];
        let enc = jpeg_encoder::Encoder::new(&mut jpeg, 82);
        let _ = enc.encode(rgba, pw as u16, ph as u16, jpeg_encoder::ColorType::Rgba);
        out.extend(jpeg);
        out
    }
}

#[tauri::command]
async fn view(e: Shared<'_>) -> Result<Value, String> {
    Ok(e.view())
}

#[tauri::command]
async fn command_list() -> Result<Value, String> {
    Ok(commands::list())
}

/// Work through the export queue on a thread of its own, if it was started and is not being worked on already.
fn kick_queue(app: AppHandle, engine: Arc<Engine>) {
    if !engine.session.lock().unwrap().queue_active || engine.queue_running.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        loop {
            let last = std::sync::Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(1));
            lara_media::queue::run_queue(
                &|f| f(&mut engine.session.lock().unwrap()),
                &|| {
                    // The window learns about every change of state, and about progress a few times a second.
                    if let Ok(mut t) = last.lock() { *t = std::time::Instant::now(); }
                    let _ = app.emit("view-changed", engine.view());
                },
            );
            engine.queue_running.store(false, Ordering::SeqCst);
            let _ = app.emit("view-changed", engine.view());
            // Something may have been started while this was finishing.
            if !engine.session.lock().unwrap().queue_active || engine.queue_running.swap(true, Ordering::SeqCst) {
                break;
            }
        }
    });
}

/// Draw the stretches a render command planned as a background job. When done they are handed back to the command to be kept.
fn start_render(app: AppHandle, engine: Arc<Engine>, id: String, result: &Value, wait: bool) -> Result<(), String> {
    let result = result.clone();
    let count = result["plan"].as_array().map_or(0, Vec::len);
    let job = engine.session.lock().unwrap().diag.job_start("render", &format!("Render {count} stretch{}", if count == 1 { "" } else { "es" }));
    let work = move || {
        let (project, bank) = (engine.session.lock().unwrap().project.clone(), engine.sounds.lock().unwrap().bank.clone());
        let dir = lara_media::settings::cache_dir().join("render").to_string_lossy().replace(BACKSLASH, "/");
        let outcome = lara_media::rendercache::run_plan(&project, &bank, &result, &dir, &mut |n, total, f| {
            let mut s = engine.session.lock().unwrap();
            s.diag.job_progress(job, (n as f64 + f) / total.max(1) as f64, &format!("Stretch {} of {total}", n + 1));
            !s.diag.cancelled(job)
        });
        match outcome {
            Ok(made) => {
                {
                    let mut s = engine.session.lock().unwrap();
                    match s.run(&id, &json!({ "made": made })) {
                        Ok(r) => s.diag.job_finish(job, "done", &format!("{} kept", r["attached"])),
                        Err(e) => s.diag.job_finish(job, "failed", &e.0),
                    }
                }
                engine.changed();
            }
            Err(m) => engine.session.lock().unwrap().diag.job_finish(job, "failed", &m),
        }
        let _ = app.emit("view-changed", engine.view());
    };
    if wait {
        work();
    } else {
        std::thread::spawn(work);
    }
    Ok(())
}

/// Copy the files of a project-manager plan as a background job, then write the new project.
fn start_manager(app: AppHandle, engine: Arc<Engine>, params: Value, result: &Value, wait: bool) -> Result<(), String> {
    let plan = result["plan"].clone();
    let overwrite = result["overwrite"].as_bool().unwrap_or(false);
    let count = plan["items"].as_array().map_or(0, Vec::len);
    let job = engine.session.lock().unwrap().diag.job_start("manage", &format!("Copy {count} file{} for the project manager", if count == 1 { "" } else { "s" }));
    let work = move || {
        let outcome = lara_media::manager::run_plan(&plan, overwrite, &mut |n, total, f| {
            let mut s = engine.session.lock().unwrap();
            s.diag.job_progress(job, (n as f64 + f) / total.max(1) as f64, &format!("File {} of {total}", n + 1));
            !s.diag.cancelled(job)
        });
        match outcome {
            Ok(made) => {
                let mut again = params.clone();
                again["made"] = made;
                let mut s = engine.session.lock().unwrap();
                match s.run("file.collect", &again) {
                    Ok(out) => match lara_media::bridge::after("file.collect", &again, &out) {
                        Ok(()) => s.diag.job_finish(job, "done", &format!("{} file(s) in {}", out["copied"], plan["directory"].as_str().unwrap_or(""))),
                        Err(e) => s.diag.job_finish(job, "failed", &e),
                    },
                    Err(e) => s.diag.job_finish(job, "failed", &e.0),
                }
            }
            Err(m) => engine.session.lock().unwrap().diag.job_finish(job, "failed", &m),
        }
        let _ = app.emit("view-changed", engine.view());
    };
    if wait {
        work();
    } else {
        std::thread::spawn(work);
    }
    Ok(())
}

/// Make the stand-in files of a plan as a background job. When done they are attached to their files.
fn start_proxies(app: AppHandle, engine: Arc<Engine>, result: &Value, wait: bool) -> Result<(), String> {
    let plan = result["plan"].clone();
    let preset = result["preset"].as_str().unwrap_or("h264_half").to_string();
    let attach = result["attach"].as_bool().unwrap_or(true);
    let dest = result["destination"].as_str().map(str::to_string).unwrap_or_else(|| format!("{}/proxies", lara_media::settings::cache_dir().to_string_lossy()));
    let count = plan.as_array().map_or(0, Vec::len);
    let job = engine.session.lock().unwrap().diag.job_start("proxies", &format!("Make {count} proxy file{}", if count == 1 { "" } else { "s" }));
    let work = move || {
        let outcome = lara_media::files::run_plan(&plan, &preset, lara_media::files::scale_of(&preset), &dest, &mut |n, total, f| {
            let mut s = engine.session.lock().unwrap();
            s.diag.job_progress(job, (n as f64 + f) / total.max(1) as f64, &format!("File {} of {total}", n + 1));
            !s.diag.cancelled(job)
        });
        match outcome {
            Ok(made) => {
                {
                    let mut s = engine.session.lock().unwrap();
                    let map: serde_json::Map<String, Value> = made.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
                    let r = if attach { s.run("media.create-proxies", &json!({ "made": map, "preset": preset })).map(|_| ()) } else { Ok(()) };
                    match r {
                        Ok(()) => s.diag.job_finish(job, "done", &format!("{} made", made.len())),
                        Err(e) => s.diag.job_finish(job, "failed", &e.0),
                    }
                }
                engine.changed();
            }
            Err(m) => engine.session.lock().unwrap().diag.job_finish(job, "failed", &m),
        }
        let _ = app.emit("view-changed", engine.view());
    };
    if wait {
        work();
    } else {
        std::thread::spawn(work);
    }
    Ok(())
}

/// Keep an automatic copy of the project every few minutes while it has unsaved changes.
fn autosave_loop(engine: Arc<Engine>) {
    std::thread::spawn(move || {
        let mut since = std::time::Instant::now();
        loop {
            std::thread::sleep(std::time::Duration::from_secs(20));
            let (on, minutes, dirty) = {
                let s = engine.session.lock().unwrap();
                (s.prefs.flag("autosave.enabled"), s.prefs.get("autosave.minutes").as_f64().unwrap_or(15.0), s.dirty)
            };
            let empty = {
                let s = engine.session.lock().unwrap();
                s.project.media.is_empty() && s.project.seq.clips().next().is_none()
            };
            if !on || !dirty || empty {
                // The wait starts when the first change is made.
                since = std::time::Instant::now();
                continue;
            }
            if since.elapsed().as_secs_f64() < minutes * 60.0 {
                continue;
            }
            since = std::time::Instant::now();
            let params = {
                let s = engine.session.lock().unwrap();
                let sounds = engine.sounds.lock().unwrap();
                lara_media::bridge::before(&s, &sounds, "file.auto-save-now", &json!({}))
            };
            let Ok(params) = params else { continue };
            let result = engine.session.lock().unwrap().run("file.auto-save-now", &params);
            if let Ok(r) = result {
                if lara_media::bridge::after("file.auto-save-now", &params, &r).is_ok() {
                    if let Some(path) = params["path"].as_str() {
                        engine.copies.lock().unwrap().push(path.to_string());
                    }
                }
            }
        }
    });
}

/// The work is saved: its automatic copies are no longer needed, so they are deleted (and not offered next time).
fn forget_copies(e: &Engine) {
    for path in e.copies.lock().unwrap().drain(..) {
        let _ = std::fs::remove_file(path);
    }
}

/// Run one command. Returns what it said and the new state of the editor.
#[tauri::command]
async fn run(app: AppHandle, e: Shared<'_>, id: String, params: Option<Value>) -> Result<Value, String> {
    run_sync(&app, e.inner(), id, params.unwrap_or(json!({})))
}

/// The one way a command is run, whether a button, a key or the AI asked for it.
fn run_sync(app: &AppHandle, e: &Arc<Engine>, id: String, params: Value) -> Result<Value, String> {
    let mut params = params;
    if lara_media::analysis::needs_listening(&id) {
        // Make sure the sound is loaded before listening to it.
        let project = e.session.lock().unwrap().project.clone();
        let wanted = e.sounds.lock().unwrap().wanted(&project);
        for (mid, path) in wanted {
            let samples = ffmpeg::sound(&path, lara_media::sound::RATE).ok();
            e.sounds.lock().unwrap().put(mid, samples);
        }
    }
    {
        // Files, pictures and sound the engine cannot reach itself are filled in first.
        let session = e.session.lock().unwrap();
        let sounds = e.sounds.lock().unwrap();
        params = lara_media::bridge::before(&session, &sounds, &id, &params)?;
    }
    if id == "perf.stats" {
        let (n, total) = *e.frames.lock().unwrap();
        params["render"] = json!({ "frames": n, "averageMs": if n > 0 { total / n as f64 * 1000.0 } else { 0.0 } });
    }
    // Stopping the export a person asked to stop from the job list.
    let stopping = (id == "jobs.cancel").then(|| params["job"].as_u64()).flatten().and_then(|j| e.session.lock().unwrap().diag.jobs.iter().find(|x| x.id == j).map(|x| x.kind.clone()));
    let outcome = e.session.lock().unwrap().run(&id, &params);
    if outcome.is_err() && id == "record.start" {
        // The microphone was started for a recording the engine then refused.
        let _ = lara_media::speech::stop_recording(true);
    }
    let result = outcome.map_err(|x| x.0)?;
    lara_media::bridge::after(&id, &params, &result)?;
    if id == "file.recover" {
        // The copy now open is this session's work: kept until it is saved, then deleted.
        let want = params["id"].as_str().map(str::to_string);
        let files = params["files"].as_array().cloned().unwrap_or_default();
        let chosen = match want {
            Some(w) => files.iter().find(|f| f["id"] == json!(w)).cloned(),
            None => files.iter().filter(|f| f["newer"] == json!(true)).max_by_key(|f| f["modified"].as_u64().unwrap_or(0)).cloned(),
        };
        if let Some(path) = chosen.and_then(|f| f["path"].as_str().map(str::to_string)) {
            e.copies.lock().unwrap().push(path);
        }
    }
    if matches!(id.as_str(), "file.save" | "file.saveAs" | "file.save-all") && !e.session.lock().unwrap().dirty {
        forget_copies(e);
    }
    if lara_media::settings::changes_settings(&id) {
        lara_media::settings::save_prefs(&e.session.lock().unwrap().prefs)?;
    }
    if stopping.as_deref() == Some("export") {
        e.stop_export.store(true, Ordering::SeqCst);
    }
    kick_queue(app.clone(), e.clone());
    // A command that swapped in a whole other project (recovered, reverted, from a template) leaves the old sound and playback behind.
    if result.get("replaced").and_then(Value::as_bool) == Some(true) {
        e.player.pause();
        *e.sounds.lock().unwrap() = Sounds::default();
        e.player.set_bank(Default::default());
    }
    if matches!(id.as_str(), "sequence.render-in-to-out" | "sequence.render-effects-in-to-out" | "sequence.render-selection" | "sequence.render-audio") && result.get("plan").and_then(Value::as_array).map_or(false, |a| !a.is_empty()) {
        let wait = params.get("wait").and_then(Value::as_bool) == Some(true);
        start_render(app.clone(), e.clone(), id.clone(), &result, wait)?;
    }
    if id == "file.collect" && result.get("plan").is_some() && result.get("dryRun").is_none() {
        let wait = params.get("wait").and_then(Value::as_bool) == Some(true);
        start_manager(app.clone(), e.clone(), params.clone(), &result, wait)?;
    }
    if id == "media.create-proxies" && result.get("plan").is_some() {
        let wait = params.get("wait").and_then(Value::as_bool) == Some(true);
        start_proxies(app.clone(), e.clone(), &result, wait)?;
    }
    e.changed();
    Ok(json!({ "result": result, "view": e.view() }))
}

/// Run several commands as one step that undoes as one.
#[tauri::command]
async fn run_group(e: Shared<'_>, label: String, steps: Vec<(String, Value)>) -> Result<Value, String> {
    let mut results = vec![];
    let mut failure = None;
    {
        let mut s = e.session.lock().unwrap();
        s.begin_group(&label);
        for (id, params) in steps {
            match s.run(&id, &params) {
                Ok(v) => results.push(v),
                Err(x) => {
                    failure = Some(x.0);
                    break;
                }
            }
        }
        s.end_group();
    }
    e.inner().changed();
    match failure {
        Some(f) => Err(f),
        None => Ok(json!({ "results": results, "view": e.view() })),
    }
}

/// Changes made between these two calls undo as one step (a slider drag).
#[tauri::command]
async fn group_begin(e: Shared<'_>, label: String) -> Result<(), String> {
    e.session.lock().unwrap().begin_group(&label);
    Ok(())
}

#[tauri::command]
async fn group_end(e: Shared<'_>) -> Result<Value, String> {
    e.session.lock().unwrap().end_group();
    Ok(e.view())
}

/// Raw scope data for the picture at a moment (the playhead if none is given).
#[tauri::command]
async fn scopes_view(e: Shared<'_>, t: Option<f64>, columns: Option<usize>) -> Result<Response, String> {
    let (project, playhead) = {
        let s = e.session.lock().unwrap();
        (s.project.clone(), s.playhead)
    };
    let at = t.map(|x| project.seq.fps.snap(secs(x.max(0.0)))).unwrap_or(playhead);
    Ok(Response::new(lara_media::bridge::scope_bytes(&project, at, columns.unwrap_or(128))))
}

#[tauri::command]
async fn undo_redo(e: Shared<'_>, redo: bool) -> Result<Value, String> {
    let label = {
        let mut s = e.session.lock().unwrap();
        if redo { s.redo() } else { s.undo() }.map_err(|x| x.0)?
    };
    e.inner().changed();
    Ok(json!({ "label": label, "view": e.view() }))
}

/// Add files to the library. Each is read first so its length and size are known.
#[tauri::command]
async fn import_files(app: AppHandle, e: Shared<'_>, paths: Vec<String>) -> Result<Value, String> {
    let mut added = vec![];
    let mut problems = vec![];
    let ingest = e.session.lock().unwrap().project.ingest.clone();
    for p in paths {
        // Copies and conversions the person asked for happen as files come in.
        let source = match lara_media::files::ingest_copy(&p, &ingest) {
            Ok(x) => x,
            Err(x) => { problems.push(x); continue; }
        };
        match ffmpeg::probe(&source) {
            Ok(info) => match e.session.lock().unwrap().run("media.add", &info) {
                Ok(v) => added.push(v["media"].clone()),
                Err(x) => problems.push(x.0),
            },
            Err(x) => problems.push(x),
        }
    }
    if ingest.enabled && ingest.action.contains("reateProxies") && !added.is_empty() {
        let items: Vec<u64> = added.iter().filter_map(Value::as_u64).collect();
        let planned = {
            let mut s = e.session.lock().unwrap();
            let params = json!({ "items": items, "preset": ingest.preset, "destination": if ingest.destination.is_empty() { Value::Null } else { json!(format!("{}/Proxies", ingest.destination.trim_end_matches(|c: char| c == '/' || c == '\\'))) } });
            s.run("media.create-proxies", &params)
        };
        match planned {
            Ok(r) if r.get("plan").is_some() => { if let Err(m) = start_proxies(app, e.inner().clone(), &r, false) { problems.push(m); } }
            Ok(_) => {}
            // Sound and pictures have no proxies; that is not a problem to report.
            Err(_) => {}
        }
    }
    e.inner().changed();
    Ok(json!({ "added": added, "problems": problems, "view": e.view() }))
}

#[tauri::command]
async fn thumbnail(e: Shared<'_>, media: u64, at: f64, height: u32) -> Result<Response, String> {
    let m = e.session.lock().unwrap().project.media(media).cloned().ok_or("That file is not in the library.")?;
    let at = if m.kind == lara_core::model::MediaKind::Image { 0.0 } else { at.clamp(0.0, to_secs(m.duration).max(0.0)) };
    if m.kind == lara_core::model::MediaKind::Audio {
        return Err("Sound files have no picture.".into());
    }
    // A sequence has no file: draw a picture of it.
    if let Some(sid) = m.seq {
        let mut p = e.session.lock().unwrap().project.clone();
        if !p.open_sequence(sid) {
            return Err("That sequence is gone.".into());
        }
        let ratio = p.seq.width.max(1) as f64 / p.seq.height.max(1) as f64;
        let (h, w) = ((height.max(16) & !1), (((height.max(16) as f64 * ratio) as u32).max(16) & !1));
        let mut pic = Picture::new(w, h);
        let rgba = pic.frame(&p, lara_core::time::secs(at.min(to_secs(p.seq.duration()).max(0.0)))).to_vec();
        let mut jpeg = vec![];
        jpeg_encoder::Encoder::new(&mut jpeg, 80).encode(&rgba, w as u16, h as u16, jpeg_encoder::ColorType::Rgba).map_err(|x| x.to_string())?;
        return Ok(Response::new(jpeg));
    }
    ffmpeg::thumbnail(&m.path, at, height).map(Response::new)
}

/// How loud each twentieth of a second of a file is, 0 to 255.
#[tauri::command]
async fn waveform(e: Shared<'_>, media: u64) -> Result<Response, String> {
    let have = e.sounds.lock().unwrap().bank.get(&media).cloned();
    let data = match have {
        Some(d) => d,
        None => {
            let path = e.session.lock().unwrap().project.media(media).map(|m| m.path.clone()).ok_or("That file is not in the library.")?;
            let samples = ffmpeg::sound(&path, lara_media::sound::RATE)?;
            let mut sounds = e.sounds.lock().unwrap();
            sounds.put(media, Some(samples));
            e.player.set_bank(sounds.bank.clone());
            sounds.bank.get(&media).cloned().unwrap_or_default()
        }
    };
    Ok(Response::new(peaks(&data, 20)))
}

/// The picture at a time, and move the playhead there.
#[tauri::command]
async fn seek(app: AppHandle, e: Shared<'_>, t: f64) -> Result<Response, String> {
    let (tick, follows) = {
        let mut s = e.session.lock().unwrap();
        let tick = s.project.seq.fps.snap(secs(t.max(0.0)));
        s.playhead = tick;
        // "Selection follows the playhead" picks the clips under it as it moves.
        let follows = s.project.seq.options.selection_follows_playhead;
        if follows {
            s.follow_playhead();
        }
        (tick, follows)
    };
    if follows {
        let _ = app.emit("view-changed", e.view());
    }
    if e.session.lock().unwrap().scrubbing {
        e.player.snippet(to_secs(tick));
    } else {
        e.player.seek(to_secs(tick));
    }
    Ok(Response::new(e.frame(tick)))
}

/// The picture at the playhead without moving it.
/// The camera grid of the selected multicam clip (or the one under the playhead), as a JPEG preceded by the time.
/// Empty when there is no multicam clip.
#[tauri::command]
async fn multicam_grid(e: Shared<'_>, t: f64, playing: bool) -> Result<Response, String> {
    let (project, view, clip) = {
        let s = e.session.lock().unwrap();
        let tick = s.project.seq.fps.snap(secs(t.max(0.0)));
        let clip = s.selection.iter().filter_map(|c| s.project.seq.clip(*c)).find(|c| c.multicam.is_some())
            .or_else(|| s.project.seq.clips().find(|c| c.multicam.is_some() && c.start <= tick && tick < c.end()))
            .cloned();
        (s.project.clone(), s.mc.clone(), clip)
    };
    let Some(clip) = clip else { return Ok(Response::new(Vec::new())) };
    let tick = project.seq.fps.snap(secs(t.max(0.0)));
    let n = clip.multicam.as_ref().map_or(1, |m| m.angles.len());
    let width = lara_media::multicam::Grid::auto_width(&view, n, playing, 0.5);
    let Some((rgba, w, h)) = e.grid.lock().unwrap().render(&project, &clip, &view, tick, width) else { return Ok(Response::new(Vec::new())) };
    let mut out = to_secs(tick).to_le_bytes().to_vec();
    let mut jpeg = vec![];
    let _ = jpeg_encoder::Encoder::new(&mut jpeg, 80).encode(&rgba, w as u16, h as u16, jpeg_encoder::ColorType::Rgba);
    out.extend(jpeg);
    Ok(Response::new(out))
}

#[tauri::command]
async fn look(e: Shared<'_>) -> Result<Response, String> {
    let t = e.session.lock().unwrap().playhead;
    Ok(Response::new(e.frame(t)))
}

#[tauri::command]
async fn play(e: Shared<'_>) -> Result<(), String> {
    let from = {
        let s = e.session.lock().unwrap();
        let end = s.project.seq.duration();
        if end > 0 && s.playhead >= end { 0.0 } else { to_secs(s.playhead) }
    };
    e.player.play(from);
    Ok(())
}

/// Next picture while playing. Empty when playback has reached the end.
#[tauri::command]
async fn tick(e: Shared<'_>) -> Result<Response, String> {
    let (end, fps) = {
        let s = e.session.lock().unwrap();
        (s.project.seq.duration(), s.project.seq.fps)
    };
    let pos = fps.snap(secs(e.player.position()));
    if !e.player.playing() || pos >= end {
        let last = pos.min(end);
        e.player.pause();
        e.session.lock().unwrap().playhead = last;
        return Ok(Response::new(Vec::new()));
    }
    e.session.lock().unwrap().playhead = pos;
    Ok(Response::new(e.frame(pos)))
}

#[tauri::command]
async fn pause(e: Shared<'_>) -> Result<Value, String> {
    let pos = e.player.pause();
    {
        let mut s = e.session.lock().unwrap();
        let t = s.project.seq.fps.snap(secs(pos));
        s.playhead = t.min(s.project.seq.duration());
    }
    Ok(e.view())
}

#[tauri::command]
async fn new_project(e: Shared<'_>) -> Result<Value, String> {
    e.player.pause();
    e.session.lock().unwrap().run("project.new", &json!({})).map_err(|x| x.0)?;
    *e.sounds.lock().unwrap() = Sounds::default();
    e.player.set_bank(Default::default());
    e.inner().changed();
    Ok(e.view())
}

#[tauri::command]
async fn open_project(e: Shared<'_>, path: String) -> Result<Value, String> {
    let text = std::fs::read_to_string(&path).map_err(|_| format!("Lara could not open {path}."))?;
    let mut s = Session::from_file_text(&text).map_err(|x| x.0)?;
    s.path = Some(path);
    e.player.pause();
    let (rev, settings) = { let old = e.session.lock().unwrap(); (old.revision, old.prefs.clone()) };
    s.revision = rev + 1;
    s.prefs = settings;
    lara_core::commands::prefs::apply(&mut s, false);
    *e.session.lock().unwrap() = s;
    *e.sounds.lock().unwrap() = Sounds::default();
    e.player.set_bank(Default::default());
    e.inner().changed();
    studio::remember(e.inner());
    Ok(e.view())
}

#[tauri::command]
async fn save_project(e: Shared<'_>, path: Option<String>) -> Result<Value, String> {
    {
        let mut s = e.session.lock().unwrap();
        let target = path.or_else(|| s.path.clone()).ok_or("Choose where to save the project.")?;
        std::fs::write(&target, s.to_file_text()).map_err(|x| format!("Lara could not save the project ({x})."))?;
        if s.project.name.is_empty() || s.project.name == "Untitled" {
            if let Some(stem) = std::path::Path::new(&target).file_stem().and_then(|n| n.to_str()) {
                s.project.name = stem.to_string();
            }
        }
        s.path = Some(target);
        s.dirty = false;
    }
    forget_copies(&e);
    studio::remember(e.inner());
    Ok(e.view())
}

#[tauri::command]
async fn export_formats() -> Result<Value, String> {
    Ok(export::formats())
}

/// Start writing the video. Progress comes back as `export-progress` events and the end as `export-done`.
#[tauri::command]
async fn export_start(app: AppHandle, e: Shared<'_>, path: String, preset: Option<String>, settings: Option<Value>) -> Result<(), String> {
    let project = e.session.lock().unwrap().project.clone();
    // A ready-made choice is the starting point when one is named; saved choices arrive as full settings.
    let base = preset.as_deref().and_then(lara_core::exporting::builtin).unwrap_or_default();
    let chosen = lara_core::exporting::apply(&base, &settings.unwrap_or(json!({})))?;
    let job = Job::new(&project, chosen, &path)?;
    e.stop_export.store(false, Ordering::SeqCst);
    let engine = e.inner().clone();
    let job_id = engine.session.lock().unwrap().diag.job_start("export", &format!("Export {}", job.path.rsplit(|c: char| c == '/' || c == '\\').next().unwrap_or(&job.path)));
    std::thread::spawn(move || {
        let mut last = -1.0;
        let outcome = export::export(&project, &job, &mut |p| {
            if p - last >= 0.01 || p >= 1.0 {
                last = p;
                let _ = app.emit("export-progress", p);
                engine.session.lock().unwrap().diag.job_progress(job_id, p, "");
            }
            // The export window's Stop button and "Stop a background job" both end it.
            !engine.stop_export.load(Ordering::SeqCst) && !engine.session.lock().unwrap().diag.cancelled(job_id)
        });
        {
            let mut s = engine.session.lock().unwrap();
            match &outcome {
                Ok(()) => s.diag.job_finish(job_id, "done", ""),
                Err(m) => s.diag.job_finish(job_id, "failed", m),
            }
        }
        let _ = app.emit("export-done", json!({ "error": outcome.err(), "path": job.path }));
    });
    Ok(())
}

#[tauri::command]
async fn export_cancel(e: Shared<'_>) -> Result<(), String> {
    e.stop_export.store(true, Ordering::SeqCst);
    Ok(())
}

// ---- the AI helper ----

/// The editor as the AI helper sees it: it runs the same commands as the buttons, on the same project.
struct AppHost {
    app: AppHandle,
    e: Arc<Engine>,
}

impl lara_media::ai::Host for AppHost {
    fn state(&mut self) -> String {
        lara_core::ai::project_state(&self.e.session.lock().unwrap())
    }
    fn timeline(&mut self) -> Value {
        lara_media::timeline::timeline_of(&self.e.session.lock().unwrap())
    }
    fn run(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        let out = run_sync(&self.app, &self.e, id.to_string(), params.clone());
        // The window shows what the helper did as it happens, even when it failed halfway.
        let _ = self.app.emit("view-changed", self.e.view());
        out.map(|v| v["result"].clone())
    }
    fn begin(&mut self, label: &str) {
        self.e.session.lock().unwrap().begin_group(label);
    }
    fn end(&mut self) {
        self.e.session.lock().unwrap().end_group();
        let _ = self.app.emit("view-changed", self.e.view());
    }
    fn frame(&mut self, at: Option<f64>) -> Result<Vec<u8>, String> {
        let t = match at {
            Some(x) => self.e.session.lock().unwrap().project.seq.fps.snap(secs(x.max(0.0))),
            None => self.e.session.lock().unwrap().playhead,
        };
        let mut out = self.e.frame(t);
        if out.len() <= 8 {
            return Err("There is no picture at that time.".into());
        }
        out.drain(..8);
        Ok(out)
    }
    fn library(&mut self) -> Vec<Value> {
        lara_media::ai::library_of(&self.e.session.lock().unwrap())
    }
    fn project_dir(&mut self) -> Option<std::path::PathBuf> {
        let s = self.e.session.lock().unwrap();
        s.path.as_ref().and_then(|p| std::path::Path::new(p).parent().map(|d| d.to_path_buf()))
    }
    fn export_part(&mut self, from: f64, to: f64, path: &std::path::Path) -> Result<(), String> {
        let project = self.e.session.lock().unwrap().project.clone();
        let end = to_secs(project.seq.duration());
        if end <= 0.0 {
            return Err("The timeline is empty.".into());
        }
        let mut settings = lara_core::exporting::ExportSettings::default();
        settings.long_side = 1280;
        let mut job = Job::new(&project, settings, &path.display().to_string())?;
        let from = from.clamp(0.0, (end - 0.5).max(0.0));
        job.from = secs(from);
        job.to = secs(to.min(end).max(from + 0.5));
        export::export(&project, &job, &mut |_| true)?;
        if !std::path::Path::new(&job.path).is_file() {
            return Err("The part of the timeline was not written.".into());
        }
        if std::path::Path::new(&job.path) != path {
            std::fs::rename(&job.path, path).map_err(|x| x.to_string())?;
        }
        Ok(())
    }
}

/// A question for the person, shown in the window; the caller waits for the answer (or the stop button).
fn window_ask(ask_app: AppHandle, ask_e: Arc<Engine>) -> lara_media::agent::Ask {
    Arc::new(move |q: lara_media::workspace::Question| {
        use lara_media::workspace::Approval;
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = std::sync::mpsc::channel();
        ask_e.ai_questions.lock().unwrap().insert(id, tx);
        let _ = ask_app.emit("ai-ask", json!({ "id": id, "kind": q.kind, "title": q.title, "detail": q.detail }));
        let start = std::time::Instant::now();
        let answer = loop {
            match rx.recv_timeout(std::time::Duration::from_millis(200)) {
                Ok(a) => break a,
                Err(_) if ask_e.ai_stop.load(Ordering::SeqCst) || start.elapsed() > std::time::Duration::from_secs(1800) => break Approval::No,
                Err(_) => {}
            }
        };
        ask_e.ai_questions.lock().unwrap().remove(&id);
        let _ = ask_app.emit("ai-asked", json!({ "id": id }));
        answer
    })
}

/// What Lara's MCP server works on: the open project, and Lara's own media tools (stock, AI pictures and video,
/// the storyboard, motion graphics...), which ask in the window before spending and show their work there.
struct AppBackend {
    app: AppHandle,
    e: Arc<Engine>,
}

impl lara_media::mcpserve::Backend for AppBackend {
    fn host(&self) -> Result<Box<dyn lara_media::ai::Host>, String> {
        Ok(Box::new(AppHost { app: self.app.clone(), e: self.e.clone() }))
    }
    fn more_tools(&self) -> Vec<Value> {
        lara_media::agent::media_tools(&self.e.ai_harness).iter().map(lara_media::mcpserve::tool_of).collect()
    }
    fn more_call(&self, name: &str, args: &Value) -> Option<lara_media::mcpserve::Answer> {
        if !lara_media::agent::media_tools(&self.e.ai_harness).iter().any(|t| t.name == name) {
            return None;
        }
        let cfg = self.e.ai_config.lock().unwrap().clone();
        let emit_app = self.app.clone();
        let rt = lara_media::agent::Rt {
            brain: lara_media::claude::brain(&cfg),
            host: Arc::new(Mutex::new(AppHost { app: self.app.clone(), e: self.e.clone() })),
            cancel: self.e.ai_stop.clone(),
            emit: Arc::new(move |ev: lara_media::ai::Event| {
                let _ = emit_app.emit("ai-event", ev.json());
            }),
            ask: window_ask(self.app.clone(), self.e.clone()),
        };
        let out = lara_media::agent::media_call(&self.e.ai_harness, &rt, name, args)?;
        let _ = self.app.emit("view-changed", self.e.view());
        Some(lara_media::mcpserve::answer_of(out))
    }
}

impl Engine {
    /// The chat on screen, starting a new one when there is none.
    fn agent(&self) -> Arc<lara_media::agent::Agent> {
        self.ai_agent.lock().unwrap().get_or_insert_with(|| self.ai_harness.new_session()).clone()
    }
}

/// Leaves the helper marked as free again however the turn ends.
struct Free(Arc<Engine>);
impl Drop for Free {
    fn drop(&mut self) {
        self.0.ai_busy.store(false, Ordering::SeqCst);
    }
}

#[tauri::command]
async fn ai_status(e: Shared<'_>) -> Result<Value, String> {
    let mut v = e.ai_config.lock().unwrap().public();
    v["busy"] = json!(e.ai_busy.load(Ordering::SeqCst));
    v["commands"] = json!(commands::all().count());

    Ok(v)
}

/// Lara accounts: the welcome screen, sign in / up, the wallet. Network calls run off the main thread.
#[tauri::command]
async fn account_state() -> Result<Value, String> {
    Ok(lara_media::account::state())
}

#[tauri::command]
async fn account_action(app: AppHandle, action: String, p: Option<Value>) -> Result<Value, String> {
    let p = p.unwrap_or(Value::Null);
    tauri::async_runtime::spawn_blocking(move || {
        use lara_media::account as a;
        let s = |k: &str| p[k].as_str().unwrap_or("").to_string();
        match action.as_str() {
            "guest" => a::continue_as_guest(),
            // Opens the website and waits for the browser. The web page stays in front; Lara only flashes in the taskbar.
            "signIn" | "signUp" => {
                let r = a::sign_in(action == "signUp")?;
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
                }
                Ok(r)
            }
            "signInAgain" => a::reopen_sign_in().map(|_| Value::Null),
            "signInCancel" => { a::cancel_sign_in(); Ok(Value::Null) }
            "reset" => a::reset_password(&s("email")).map(|t| json!(t)),
            "signOut" => a::sign_out(),
            "profile" => a::update_profile(&p),
            "wallet" => a::wallet(),
            "currency" => a::set_currency(&s("currency")),
            "open" => a::open_page(&s("page")).map(|_| Value::Null),
            _ => Err(format!("Unknown account action: {action}")),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Add-ons: other people's skills and tools, suggested on Lara's website and installed by the person with one click.
/// Nothing is run from them and no AI is used to install them.
#[tauri::command]
async fn addons(app: AppHandle, e: Shared<'_>, action: String, p: Option<Value>) -> Result<Value, String> {
    let p = p.unwrap_or(Value::Null);
    let project_dir = e.session.lock().unwrap().path.as_ref().and_then(|x| std::path::Path::new(x).parent().map(|d| d.to_path_buf()));
    tauri::async_runtime::spawn_blocking(move || {
        use lara_media::addons as a;
        match action.as_str() {
            "catalog" => a::catalog(),
            "installed" => Ok(json!(a::installed())),
            "install" => a::install(&p["addon"], &|step| {
                let _ = app.emit("addon-progress", step);
            }),
            "remove" => a::remove(p["id"].as_str().unwrap_or("")).map(|_| Value::Null),
            "offered" => Ok(json!(a::offered())),
            // Whether an installed add-on does one of Lara's jobs, or the one to offer for it.
            "offer" => {
                let slot = p["slot"].as_str().unwrap_or("");
                if a::provides(slot) { Ok(json!({ "ready": true })) } else { a::offer(slot).map(|x| json!({ "ready": false, "addon": x })) }
            }
            "stopInstall" => {
                a::stop_install();
                Ok(Value::Null)
            }
            // Discover: search GitHub, read a README, install a repository; workflows.
            "search" => a::github_search(p["q"].as_str().unwrap_or(""), p["scope"].as_str().unwrap_or("all")),
            "readme" => a::github_readme(p["repo"].as_str().unwrap_or("")).map(|t| json!(t)),
            "installRepo" => a::install_repo(p["repo"].as_str().unwrap_or(""), p["licence"].as_str().unwrap_or(""), p["description"].as_str().unwrap_or(""), &|step| {
                let _ = app.emit("addon-progress", step);
            }),
            // A repository as an app: what it needs, setting it up, starting and stopping it.
            "inspect" => lara_media::apps::inspect(p["repo"].as_str().unwrap_or("")),
            "setupRepo" => lara_media::apps::setup(p["repo"].as_str().unwrap_or(""), p["licence"].as_str().unwrap_or(""), p["description"].as_str().unwrap_or(""), &|step| {
                let _ = app.emit("addon-progress", step);
            }),
            "appStart" => lara_media::apps::start(p["id"].as_str().unwrap_or(""), p["starter"].as_str()),
            "appStatus" => lara_media::apps::status(p["id"].as_str().unwrap_or("")),
            "appStop" => lara_media::apps::stop(p["id"].as_str().unwrap_or("")),
            "openFolder" => {
                let id = p["id"].as_str().unwrap_or("");
                if !a::valid_id(id) || !a::dir().join(id).is_dir() {
                    return Err("That add-on is not installed.".into());
                }
                std::process::Command::new(if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(a::dir().join(id)).spawn().map(|_| Value::Null).map_err(|e| e.to_string())
            }
            "workflows" => Ok(json!(a::workflows())),
            "startWorkflow" => {
                let work = lara_media::workspace::workspace_dir(Some(&lara_media::settings::data_dir()), project_dir.as_deref());
                a::start_workflow(p["id"].as_str().unwrap_or(""), &work)
            }
            // What Lara itself is missing (FFmpeg reads and writes video): the essential add-ons are offered at start.
            "needs" => Ok(json!({ "video": lara_media::ffmpeg::available(), "essentialsOffered": a::dir().join(".essentials-offered").exists() })),
            "markEssentials" => std::fs::create_dir_all(a::dir()).and_then(|_| std::fs::write(a::dir().join(".essentials-offered"), b"1")).map(|_| Value::Null).map_err(|e| e.to_string()),
            "markOffered" => a::mark_offered().map(|_| Value::Null),
            "openPage" => {
                let url = p["url"].as_str().unwrap_or("");
                if !url.starts_with("https://") {
                    return Err("Only web pages can be opened.".into());
                }
                lara_media::account::open_browser(url).map(|_| Value::Null)
            }
            _ => Err(format!("Unknown add-on action: {action}")),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// "Use your own Claude": is Lara connected to Claude Desktop / Claude Code on this computer.
#[tauri::command]
async fn claude_apps() -> Result<Value, String> {
    Ok(lara_media::connect::status())
}

/// Connect or disconnect Lara as an MCP server in Claude Desktop ("desktop") or Claude Code ("code").
#[tauri::command]
async fn claude_connect(app: String, on: bool) -> Result<String, String> {
    lara_media::connect::set(&app, on)
}

/// Start Claude Code's Remote Control with Lara's tools, for Claude on the phone.
#[tauri::command]
async fn claude_phone() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(lara_media::connect::phone).await.map_err(|e| e.to_string())?
}

/// The person's own AI plan in the chat: which ones are connected.
#[tauri::command]
async fn plan_status() -> Value {
    lara_media::agentapps::status()
}

static PLAN_STOP: AtomicBool = AtomicBool::new(false);
static PLAN_BUSY: AtomicBool = AtomicBool::new(false);

/// Connect ChatGPT ("codex") or Google ("gemini"): install, sign in, open a session; then the chat runs on it.
#[tauri::command]
async fn plan_connect(app: AppHandle, e: Shared<'_>, id: String) -> Result<String, String> {
    if PLAN_BUSY.swap(true, Ordering::SeqCst) {
        return Err("Lara is already connecting. Finish or cancel that first.".into());
    }
    PLAN_STOP.store(false, Ordering::SeqCst);
    let which = id.clone();
    let r = tauri::async_runtime::spawn_blocking(move || {
        lara_media::agentapps::connect(&which, &|t| { let _ = app.emit("plan-progress", json!({ "id": which, "text": t })); }, &PLAN_STOP)
    }).await.map_err(|e| e.to_string());
    PLAN_BUSY.store(false, Ordering::SeqCst);
    let text = r??;
    let mut cfg = e.ai_config.lock().unwrap();
    cfg.patch(&json!({ "claudeModel": format!("acp:{id}") }));
    cfg.save()?;
    Ok(text)
}

#[tauri::command]
fn plan_cancel() {
    PLAN_STOP.store(true, Ordering::SeqCst);
}

#[tauri::command]
async fn plan_disconnect(id: String) {
    lara_media::agentapps::forget(&id);
}

/// Install Codex (npm, a minute or two).
#[tauri::command]
async fn agent_app_install(app: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || lara_media::connect::install(&app)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn ai_settings(e: Shared<'_>, patch: Value) -> Result<Value, String> {
    let mut cfg = e.ai_config.lock().unwrap();
    cfg.patch(&patch);
    cfg.save()?;
    Ok(cfg.public())
}

/// Try the Claude key and model with a tiny request.
#[tauri::command]
async fn ai_check(e: Shared<'_>) -> Result<String, String> {
    let cfg = e.ai_config.lock().unwrap().clone();
    tauri::async_runtime::spawn_blocking(move || lara_media::claude::check(&cfg)).await.map_err(|x| x.to_string())?
}

/// OpenRouter's picture and video models and the credit left, for the AI media settings.
#[tauri::command]
async fn ai_media_models(e: Shared<'_>, fresh: Option<bool>) -> Result<Value, String> {
    let cfg = e.ai_config.lock().unwrap().clone();
    tauri::async_runtime::spawn_blocking(move || lara_media::genai::catalogue(&cfg, fresh.unwrap_or(false))).await.map_err(|x| x.to_string())
}

/// About what a video with these settings costs, in dollars (null when unknown).
#[tauri::command]
async fn ai_video_estimate(model: Value, resolution: String, aspect: String, seconds: u32, audio: bool) -> Result<Value, String> {
    Ok(json!(lara_media::genai::estimate(&model, &resolution, &aspect, seconds, audio)))
}

/// Stops the panel job started last.
static PANEL_STOP: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

#[tauri::command]
fn panel_stop() {
    if let Some(stop) = PANEL_STOP.lock().unwrap().as_ref() {
        stop.store(true, Ordering::SeqCst);
    }
}

/// A panel button runs one of the agent's media tools (stock music and sounds, stock video, clips, sound effects, AI
/// pictures and video). Returns what the tool returned; the editor's view changes come as usual.
#[tauri::command]
async fn panel_tool(app: AppHandle, e: Shared<'_>, name: String, args: Option<Value>) -> Result<Value, String> {
    let e = e.inner().clone();
    let cfg = e.ai_config.lock().unwrap().clone();
    let cancel = Arc::new(AtomicBool::new(false));
    if ["remove_background", "split_sound"].contains(&name.as_str()) {
        *PANEL_STOP.lock().unwrap() = Some(cancel.clone());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let emit_app = app.clone();
        let rt = lara_media::agent::Rt {
            brain: lara_media::claude::brain(&cfg),
            host: Arc::new(Mutex::new(AppHost { app: app.clone(), e: e.clone() })),
            cancel,
            emit: Arc::new(move |ev: lara_media::ai::Event| {
                let _ = emit_app.emit("panel-event", ev.json());
            }),
            // The person pressed the button: that is the approval.
            ask: Arc::new(|_q: lara_media::workspace::Question| lara_media::workspace::Approval::Once),
        };
        let out = lara_media::agent::panel_tool(&e.ai_harness, &rt, &name, &args.unwrap_or(json!({})));
        let _ = app.emit("view-changed", e.view());
        out
    })
    .await
    .map_err(|x| x.to_string())?
}

/// Start a turn, or run a /command. Progress comes back as "ai-event" and the end as "ai-done".
#[tauri::command]
async fn ai_send(app: AppHandle, e: Shared<'_>, text: String, attachments: Option<Vec<Value>>) -> Result<(), String> {
    use lara_media::agent::{self, Command, Rt};
    let e = e.inner().clone();
    let attachments = attachments.unwrap_or_default();
    if text.trim().is_empty() && attachments.is_empty() {
        return Ok(());
    }
    let typed = text.trim().to_string();
    if e.ai_busy.swap(true, Ordering::SeqCst) {
        return Err("Lara is still working on your last message.".into());
    }
    let cfg = e.ai_config.lock().unwrap().clone();
    e.ai_stop.store(false, Ordering::SeqCst);
    std::thread::spawn(move || {
        let _free = Free(e.clone());
        let agent = e.agent();
        *e.ai_harness.permission.lock().unwrap() = cfg.permission.clone();
        let (ask_app, ask_e) = (app.clone(), e.clone());
        let emit_app = app.clone();
        let rt = Rt {
            brain: lara_media::claude::brain(&cfg),
            host: Arc::new(Mutex::new(AppHost { app: app.clone(), e: e.clone() })),
            cancel: e.ai_stop.clone(),
            emit: Arc::new(move |ev: lara_media::ai::Event| {
                let _ = emit_app.emit("ai-event", ev.json());
            }),
            // The window shows the question; the turn waits here for the answer (or the stop button).
            ask: window_ask(ask_app, ask_e),
        };
        let mut said = typed.clone();
        if attachments.is_empty() {
            if let Some(c) = agent::command(&e.ai_harness, &agent, &rt, &typed) {
            match c {
                Command::Reply(r) => {
                    let _ = app.emit("ai-done", json!({ "text": r, "error": null, "command": true }));
                    return;
                }
                    Command::Send(s) => said = s,
                    Command::Continue(s) => {
                        let outcome = lara_media::claude::turn(&e.ai_harness, &agent, &s, &s, &[], &rt);
                        let _ = app.emit("ai-done", match outcome {
                            Ok(t) => json!({ "text": t, "error": null }),
                            Err(m) => json!({ "text": "", "error": m }),
                        });
                        return;
                    }
                }
            }
        }
        if let Err(m) = lara_media::claude::chat_service(&cfg) {
            let _ = app.emit("ai-done", json!({ "text": "", "error": m }));
            return;
        }
        // Claude sees attached pictures itself (they go with the message as images).
        let files = attachments.clone();
        if !files.is_empty() {
            let notes: Vec<String> = files.iter().map(agent::attachment_text).collect();
            let ask = if said.trim().is_empty() { "Here are some files." } else { said.trim() };
            said = format!("{ask}\n\n{}", notes.join("\n\n"));
        }
        let shown = if typed.is_empty() { "(files)".to_string() } else { typed.clone() };
        let outcome = lara_media::claude::turn(&e.ai_harness, &agent, &said, &shown, &files, &rt);
        let _ = app.emit("ai-done", match outcome {
            Ok(t) => json!({ "text": t, "error": null }),
            Err(m) => json!({ "text": "", "error": m }),
        });
    });
    Ok(())
}

#[tauri::command]
async fn ai_stop(e: Shared<'_>) -> Result<(), String> {
    e.ai_stop.store(true, Ordering::SeqCst);
    Ok(())
}

/// Files the person attaches in the chat: skills are installed, video/sound/pictures go into the library, and
/// the rest is noted so it can go with the next message.
#[tauri::command]
async fn ai_attach(app: AppHandle, e: Shared<'_>, paths: Vec<String>) -> Result<Vec<Value>, String> {
    use lara_media::agent::{classify, install_skill, Attached};
    let mut out = vec![];
    for p in paths {
        let path = std::path::Path::new(&p);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.clone());
        let mut info = json!({ "name": name, "path": p });
        match classify(path) {
            Attached::Skill => match install_skill(&lara_media::settings::data_dir(), path) {
                Ok(s) => {
                    info["kind"] = json!("skill");
                    info["skill"] = json!(s.name);
                    info["description"] = json!(s.description);
                    info["installed"] = json!(s.dir.map(|d| d.display().to_string()));
                }
                Err(m) => {
                    info["kind"] = json!("error");
                    info["error"] = json!(m);
                }
            },
            Attached::Image => match std::fs::read(path).map_err(|x| x.to_string()).and_then(|b| lara_media::agent::store_attachment(&lara_media::settings::data_dir(), &name, &b)) {
                Ok(kept) => {
                    info["kind"] = json!("image");
                    info["path"] = json!(kept.display().to_string());
                    info["source"] = json!(p);
                    info["thumb"] = json!(lara_media::agent::image_thumb(&kept).ok());
                }
                Err(m) => {
                    info["kind"] = json!("error");
                    info["error"] = json!(m);
                }
            },
            Attached::Media => {
                let r = import_files(app.clone(), e.clone(), vec![p.clone()]).await?;
                match r["added"].get(0) {
                    Some(id) => {
                        info["kind"] = json!("media");
                        info["media"] = id.clone();
                    }
                    None => {
                        info["kind"] = json!("error");
                        info["error"] = json!(r["problems"].get(0).and_then(Value::as_str).unwrap_or("it could not be read"));
                    }
                }
                let _ = app.emit("view-changed", e.view());
            }
            Attached::Text => info["kind"] = json!("text"),
            Attached::Other => info["kind"] = json!("file"),
        }
        out.push(info);
    }
    Ok(out)
}

/// The chat's microphone: start listening.
#[tauri::command]
async fn ai_listen_start() -> Result<(), String> {
    if lara_media::speech::dictation_model().is_none() {
        return Err("No speech recognition model is installed yet. Download one in the Speech tab (base.en is a good choice), then try again.".into());
    }
    let dir = lara_media::settings::cache_dir().join("dictation");
    tauri::async_runtime::spawn_blocking(move || lara_media::speech::start_recording("", Some(&dir.to_string_lossy()))).await.map_err(|e| e.to_string())?
}

/// Stop listening and write down what was said (with Whisper). `discard` throws it away instead.
#[tauri::command]
async fn ai_listen_stop(discard: bool) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some((wav, _)) = lara_media::speech::stop_recording(discard)? else { return Ok(String::new()) };
        let out = lara_media::speech::dictate(&wav);
        let _ = std::fs::remove_file(&wav);
        out
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A pasted file (a screenshot from the clipboard, usually): kept in the attachments folder, then handled
/// like any attached file.
#[tauri::command]
async fn ai_paste(app: AppHandle, e: Shared<'_>, name: String, data: String) -> Result<Vec<Value>, String> {
    let bytes = base64_decode(&data).ok_or("The pasted data could not be read.")?;
    if bytes.len() > 80_000_000 {
        return Err("That is too big to paste; attach it with the paperclip instead.".into());
    }
    let kept = lara_media::agent::store_attachment(&lara_media::settings::data_dir(), &name, &bytes)?;
    let mut out = ai_attach(app, e, vec![kept.display().to_string()]).await?;
    for f in out.iter_mut() {
        f["name"] = json!(name);
    }
    Ok(out)
}

/// A small preview of an attached picture, for the chat.
#[tauri::command]
async fn ai_thumb(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || lara_media::agent::image_thumb(std::path::Path::new(&path))).await.map_err(|x| x.to_string())?
}

/// Put an attached picture into the project's library too, to use it in the edit.
#[tauri::command]
async fn ai_to_library(app: AppHandle, e: Shared<'_>, path: String) -> Result<Value, String> {
    let r = import_files(app.clone(), e.clone(), vec![path]).await?;
    let _ = app.emit("view-changed", e.view());
    r["added"].get(0).cloned().ok_or_else(|| r["problems"].get(0).and_then(Value::as_str).unwrap_or("It could not be added.").to_string())
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let s = s.split_once(',').map(|(head, rest)| if head.contains("base64") { rest } else { s }).unwrap_or(s);
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a' + 26) as u32,
            b'0'..=b'9' => (c - b'0' + 52) as u32,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        })
    };
    let clean: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= val(c)? << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    Some(out)
}

/// Open a service's "get a key" page in the browser. Only those known pages, nothing else.
#[tauri::command]
async fn open_key_page(url: String) -> Result<(), String> {
    if !lara_media::ai::AI_KEYS.iter().any(|(_, _, u)| *u == url) && !lara_media::ai::STOCK_KEYS.iter().any(|(_, _, u)| *u == url) && url != "https://claude.ai/download" {
        return Err("Lara only opens the services' own key pages.".into());
    }
    lara_media::account::open_browser(&url)
}

/// The person's answer to a question Lara asked during a turn.
#[tauri::command]
async fn ai_answer(e: Shared<'_>, id: u64, answer: String) -> Result<(), String> {
    use lara_media::workspace::Approval;
    let a = match answer.as_str() { "once" => Approval::Once, "chat" => Approval::Chat, _ => Approval::No };
    if let Some(tx) = e.ai_questions.lock().unwrap().remove(&id) {
        let _ = tx.send(a);
    }
    Ok(())
}

/// Start a fresh chat (the old one stays saved).
#[tauri::command]
async fn ai_reset(e: Shared<'_>) -> Result<(), String> {
    if e.ai_busy.load(Ordering::SeqCst) {
        return Err("Wait for Lara to finish, or press Stop first.".into());
    }
    *e.ai_agent.lock().unwrap() = Some(e.ai_harness.new_session());
    Ok(())
}

/// The saved chats, newest first, and which one is open.
#[tauri::command]
async fn ai_sessions(e: Shared<'_>) -> Result<Value, String> {
    let current = e.ai_agent.lock().unwrap().as_ref().map(|a| a.id.clone());
    Ok(json!({ "sessions": e.ai_harness.sessions(), "current": current }))
}

/// The open chat as the window shows it, with its to-do list, goal and plan mode.
#[tauri::command]
async fn ai_transcript(e: Shared<'_>) -> Result<Value, String> {
    let agent = e.agent();
    let log = agent.log.lock().unwrap();
    Ok(json!({ "id": agent.id, "title": log.title(), "messages": log.transcript(), "todo": log.todo(), "goal": log.goal(), "planMode": log.plan_mode() }))
}

/// Open a saved chat and carry on with it.
#[tauri::command]
async fn ai_open(e: Shared<'_>, id: String) -> Result<Value, String> {
    if e.ai_busy.load(Ordering::SeqCst) {
        return Err("Wait for Lara to finish, or press Stop first.".into());
    }
    let agent = e.ai_harness.open_session(&id)?;
    *e.ai_agent.lock().unwrap() = Some(agent);
    ai_transcript(e).await
}

#[tauri::command]
async fn ai_delete(e: Shared<'_>, id: String) -> Result<(), String> {
    if e.ai_agent.lock().unwrap().as_ref().map(|a| a.id == id).unwrap_or(false) {
        *e.ai_agent.lock().unwrap() = None;
    }
    e.ai_harness.delete_session(&id)
}

const BACKSLASH: char = '\\';

fn main() {
    lara_media::settings::widen_path();
    // A project file given on the command line (double-clicked in Explorer) opens straight away.
    let mut first = Session::new("Untitled");
    first.prefs = lara_media::settings::load_prefs();
    lara_core::commands::prefs::apply(&mut first, true);
    // After an update, the project that was open comes back.
    let (reopen, updated_from) = updates::take_reopen();
    if let Some(path) = reopen.or_else(|| std::env::args().nth(1)).filter(|a| a.ends_with(".lara")) {
        if let Some(mut s) = std::fs::read_to_string(&path).ok().and_then(|t| Session::from_file_text(&t).ok()) {
            s.path = Some(path);
            s.prefs = first.prefs.clone();
            lara_core::commands::prefs::apply(&mut s, false);
            first = s;
        }
    }
    let engine = Arc::new(Engine {
        session: Mutex::new(first),
        picture: Mutex::new(None),
        grid: Mutex::new(Default::default()),
        frames: Mutex::new((0, 0.0)),
        queue_running: AtomicBool::new(false),
        sounds: Mutex::new(Sounds::default()),
        player: Player::start(),
        stop_export: AtomicBool::new(false),
        refreshing: AtomicBool::new(false),
        again: AtomicBool::new(false),
        copies: Mutex::new(vec![]),
        ai_harness: Arc::new(lara_media::agent::Harness::standard(Some(lara_media::settings::data_dir()))),
        ai_agent: Mutex::new(None),
        ai_busy: AtomicBool::new(false),
        ai_stop: Arc::new(AtomicBool::new(false)),
        ai_questions: Mutex::new(Default::default()),
        ai_config: Mutex::new(lara_media::ai::Config::load()),
    });
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(engine)
        .manage(updates::Updates::new(updated_from))
        .invoke_handler(tauri::generate_handler![
            view, command_list, run, run_group, group_begin, group_end, scopes_view, undo_redo, import_files, thumbnail, waveform, seek, look, multicam_grid, play, tick, pause,
            new_project, open_project, save_project, export_formats, export_start, export_cancel,
            ai_status, account_state, account_action, addons, claude_apps, claude_connect, agent_app_install, claude_phone, plan_status, plan_connect, plan_cancel, plan_disconnect, ai_settings, ai_check, ai_media_models, panel_tool, panel_stop, ai_video_estimate, ai_send, ai_stop, ai_reset, ai_sessions, ai_transcript, ai_open, ai_delete, ai_attach, ai_listen_start, ai_listen_stop, ai_paste, ai_thumb, ai_to_library, open_key_page, ai_answer,
            updates::update_state, updates::update_check, updates::update_download, updates::update_install,
            studio::recent_projects, studio::forget_recent, studio::styles_list, studio::style_media, studio::style_update, studio::style_delete, studio::style_create, studio::style_set_example, studio::style_pack, studio::style_install,
            studio::gpu_get, studio::gpu_set, studio::gpu_probe, studio::comfy_import, studio::browse_search, studio::browse_add, studio::open_web, studio::youtube_status, studio::youtube_signin, studio::youtube_signout, studio::ai_enhance, studio::look_sheet, studio::comfy_manifest, studio::fx_preview, studio::about_info, studio::studio3d_status, studio::studio3d_build, studio::studio3d_live, studio::studio3d_session, studio::studio3d_set, studio::studio3d_export, studio::board_list, studio::board_get, studio::board_update, studio::board_picture, studio::board_pictures, studio::board_estimate, studio::board_file, studio::board_render
        ])
        // Closing the editor ends Lara, even with its browser window still open.
        .on_window_event(|w, ev| {
            if w.label() == "main" && matches!(ev, tauri::WindowEvent::Destroyed) {
                PLAN_STOP.store(true, Ordering::SeqCst);
                lara_media::apps::stop_all();
                w.app_handle().exit(0);
            }
        })
        .setup(|app| {
            let engine = app.state::<Arc<Engine>>().inner().clone();
            engine.changed();
            // Lara as an MCP server for Claude (Claude Code, the Claude app, the Agent SDK): the open project, on
            // 127.0.0.1 only, with the token in mcp-server.json.
            if let Err(m) = lara_media::mcpserve::serve_http(Arc::new(AppBackend { app: app.handle().clone(), e: engine.clone() })) {
                eprintln!("{m}");
            }
            updates::watch(app.handle().clone(), engine.clone());
            autosave_loop(engine);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Lara could not start");
}
