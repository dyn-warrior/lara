//! 3D Studio: Lara's own 3D engine (`lara_scene3d`) inside Lara. Models are written in LaraShape
//! (`name = block(...).minus(...).material(...)`), built in a session that keeps the script (eval adds to it; save_point,
//! return_to and undo move it back), looked at from named views, exported as GLB/OBJ/STL, and put on the timeline as
//! a picture or a video (the camera orbiting the model, or the script's own animation). Transparent scenes become
//! overlays (ProRes 4444 with alpha) for an upper track.

use crate::agent::{Cx, Kind, Out, Plugin, ToolDef, View};
use lara_scene3d::{Quality, Scene};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::collections::HashMap;
use std::sync::Mutex;

/// Where the 3D Studio keeps its pictures, videos and saved scripts.
pub fn folder() -> PathBuf {
    let d = crate::settings::cache_dir().join("studio3d");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn stamp() -> String {
    format!("{}-{}", crate::agent::now_ms(), crate::agent::unique())
}

// ---------------------------------------------------------------------------------------------
// The modelling session

#[derive(Default)]
struct Session {
    /// The statements accepted so far.
    script: String,
    /// Earlier scripts, for undo.
    history: Vec<String>,
    checkpoints: Vec<(String, String)>,
    /// Each part's fingerprint after the last accepted change (for the delta report).
    before: HashMap<String, u64>,
    /// Measurements of parts by fingerprint, so unchanged parts are not measured again.
    cache: HashMap<u64, lara_scene3d::meshops::Invariants>,
    /// Files written from the model, with the model's fingerprint then (to say which are out of date).
    outputs: Vec<(String, u64)>,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

fn with_session<T>(f: impl FnOnce(&mut Session) -> T) -> T {
    let mut g = SESSION.lock().unwrap_or_else(|p| p.into_inner());
    f(g.get_or_insert_with(Session::default))
}

/// The session's script now.
pub fn session_script() -> String {
    with_session(|s| s.script.clone())
}

fn options() -> lara_scene3d::Options {
    lara_scene3d::Options { root: Some(folder()), no_fs: false, allow: vec![] }
}

/// Build a LaraShape script.
pub fn build_code(code: &str) -> Result<lara_scene3d::lang::Built, String> {
    let code = code.to_string();
    lara_scene3d::build_with(&code, &options())
}

fn build(code: &str) -> Result<lara_scene3d::lang::Built, String> {
    build_code(code)
}

/// One number for the whole model (all parts' fingerprints).
fn model_sig(scene: &Scene) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    lara_scene3d::observe::signatures(scene).hash(&mut h);
    format!("{:?}{:?}{:?}", scene.camera.base, scene.lights.len(), scene.backdrop).hash(&mut h);
    h.finish()
}

/// A short account of a built scene: parts, sizes, positions, materials, notes.
/// The scene for the live 3D view (three.js in the app): parts meshed once, keys, figures and the camera sampled
/// 24 times a second.
pub fn live(code: &str) -> Result<Value, String> {
    let b = build(code)?;
    let start = std::time::Instant::now();
    let mut v = lara_scene3d::live::live(&b.scene, 96, 24.0)?;
    v["seconds_to_build"] = json!((start.elapsed().as_secs_f64() * 100.0).round() / 100.0);
    v["notes"] = json!(b.notes);
    Ok(v)
}

pub fn report(code: &str) -> Result<String, String> {
    let b = build(code)?;
    let mut text = lara_scene3d::check(&b.scene);
    for n in &b.notes {
        text.push_str(&format!("\nNote: {n}"));
    }
    Ok(text)
}

/// What an accepted change answers with.
pub struct Evaluated {
    pub text: String,
    pub json: Value,
    pub scene: Scene,
}

/// Add code to the session (or replace it with `reset`). Transactional: code that does not build, or (when
/// `strict`) makes a part that is not a closed manifold solid, changes nothing. Answers with the changed parts in
/// full, the unchanged ones folded, notes, and the files now out of date.
pub fn eval_full(code: &str, reset: bool, strict: bool) -> Result<Evaluated, String> {
    let code = code.to_string();
    with_session(|s| {
        let fresh = reset || s.script.trim().is_empty();
        let next = if fresh { code.trim().to_string() } else { format!("{}\n{}", s.script.trim_end(), code.trim()) };
        let earlier = if fresh { 0 } else { s.script.trim_end().lines().count() };
        // Errors name the line of the code just sent (the session's earlier code is counted separately).
        let b = build(&next).map_err(|e| match e.strip_prefix("line ").and_then(|r| r.split_once(':')) {
            Some((n, rest)) => match n.parse::<usize>() {
                Ok(n) if n > earlier => format!("line {}:{rest}", n - earlier),
                Ok(n) => format!("line {n} of the session's earlier code:{rest}"),
                Err(_) => e,
            },
            None => e,
        })?;
        let obs = lara_scene3d::observe::observe(&b.scene, 64, &mut s.cache);
        if strict {
            let bad: Vec<String> = obs.iter().filter(|o| !o.inv.ok()).map(|o| format!("{} ({})", o.name, o.inv.line())).collect();
            if !bad.is_empty() {
                return Err(format!("strict: not a closed solid: {}. Rolled back; the session's model is unchanged.", bad.join("; ")));
            }
        }
        let removed: Vec<String> = s.before.keys().filter(|k| !obs.iter().any(|o| &o.name == *k)).cloned().collect();
        let sig = model_sig(&b.scene);
        let stale: Vec<String> = s.outputs.iter().filter(|(_, at)| *at != sig).map(|(p, _)| p.clone()).collect();
        let mut text = lara_scene3d::observe::text(&obs, &s.before, &b.scene.unit.0, &stale, &removed);
        for n in &b.notes {
            text.push_str(&format!("\nnote: {n}"));
        }
        let mut json = lara_scene3d::observe::json(&obs, &b.scene.unit.0);
        json["notes"] = json!(b.notes);
        json["stale"] = json!(stale);
        s.before = obs.iter().map(|o| (o.name.clone(), o.sig)).collect();
        s.history.push(std::mem::replace(&mut s.script, next));
        if s.history.len() > 100 {
            s.history.remove(0);
        }
        if s.cache.len() > 4000 {
            s.cache.clear();
        }
        Ok(Evaluated { text, json, scene: b.scene })
    })
}

/// Add code to the session; the answer as text (see `eval_full`).
pub fn eval(code: &str, reset: bool) -> Result<String, String> {
    eval_full(code, reset, true).map(|e| e.text)
}

/// Remember a file written from the model as it is now.
fn written(path: &str, scene: &Scene) {
    let sig = model_sig(scene);
    with_session(|s| {
        s.outputs.retain(|(p, _)| p != path);
        s.outputs.push((path.to_string(), sig));
        if s.outputs.len() > 50 {
            s.outputs.remove(0);
        }
    });
}

/// save_point (with a tag), return_to (to a tag, or the last save point), undo (the last eval), reset (empty).
pub fn tx(action: &str, tag: Option<&str>) -> Result<String, String> {
    with_session(|s| match action {
        "save_point" => {
            let tag = tag.map(str::to_string).unwrap_or_else(|| format!("v{}", s.checkpoints.len() + 1));
            s.checkpoints.retain(|c| c.0 != tag);
            s.checkpoints.push((tag.clone(), s.script.clone()));
            Ok(format!("Checkpoint {tag} kept."))
        }
        "return_to" => {
            let found = match tag {
                Some(t) => s.checkpoints.iter().find(|c| c.0 == t).cloned(),
                None => s.checkpoints.last().cloned(),
            };
            let (tag, script) = found.ok_or("There is no such checkpoint.")?;
            s.history.push(std::mem::replace(&mut s.script, script));
            s.before.clear();
            Ok(format!("Back to checkpoint {tag}."))
        }
        "undo" => {
            let prev = s.history.pop().ok_or("Nothing to undo.")?;
            s.script = prev;
            s.before.clear();
            Ok("Undid the last change.".into())
        }
        "reset" => {
            s.history.push(std::mem::take(&mut s.script));
            s.before.clear();
            s.outputs.clear();
            Ok("The 3D session is empty.".into())
        }
        other => Err(format!("tx action is save_point, return_to, undo or reset (not {other}).")),
    })
}

/// Read the model without changing it: one part in detail, the craftsmanship check with the contact graph, or a
/// topic of the language reference.
pub fn inspect(args: &Value) -> Result<Value, String> {
    if let Some(t) = args["topic"].as_str() {
        return lara_scene3d::topic(t).map(|x| json!({ "topic": t, "spec": x })).ok_or(format!("Topics: {}.", lara_scene3d::TOPICS.join(", ")));
    }
    let code = script_of(args)?;
    let b = build(&code)?;
    let unit = b.scene.unit.0.clone();
    let mut cache = with_session(|s| std::mem::take(&mut s.cache));
    let obs = lara_scene3d::observe::observe(&b.scene, 64, &mut cache);
    with_session(|s| s.cache = cache);
    if let Some(p) = args["part"].as_str() {
        let o = obs.iter().find(|o| o.name == p).ok_or(format!("There is no part called {p} (parts: {}).", b.parts.join(", ")))?;
        let node = b.scene.objects.iter().find(|x| x.name == p).map(|x| x.shape.clone().optimize()).ok_or("no such part")?;
        let features = lara_scene3d::query::features(&node, &unit);
        let all = lara_scene3d::observe::json(&obs, &unit);
        let one = all["parts"].as_array().and_then(|a| a.iter().find(|x| x["name"] == p).cloned()).unwrap_or_default();
        return Ok(json!({ "part": one, "features": features, "text": format!("{}\nfeatures: {features}", lara_scene3d::observe::text(std::slice::from_ref(o), &HashMap::new(), &unit, &[], &[])) }));
    }
    let mut out = json!({ "script": code, "observation": lara_scene3d::observe::json(&obs, &unit), "text": lara_scene3d::observe::text(&obs, &HashMap::new(), &unit, &[], &[]) });
    if args["lint"] == true {
        let r = lara_scene3d::query::lint(&b.scene, args["profile"].as_str().unwrap_or("general"), args["contact_tolerance"].as_f64());
        out["lint"] = json!(r.text(args["report_disjoint"] == true, &unit));
        out["lint_json"] = r.json();
    }
    Ok(out)
}

/// A log of every 3D tool call, one JSON line each (in the 3D Studio folder).
fn journal(tool: &str, args: &Value, ok: bool, summary: &str) {
    let line = json!({ "t": crate::agent::now_ms(), "tool": tool, "args": args, "ok": ok, "summary": summary.chars().take(400).collect::<String>() });
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(folder().join("journal.jsonl")) {
        let _ = writeln!(f, "{line}");
    }
}

/// The script a tool works on: `code` given, a `.lshape` file, or the session's.
pub fn script_of(args: &Value) -> Result<String, String> {
    if let Some(c) = args["code"].as_str().filter(|c| !c.trim().is_empty()) {
        return Ok(c.to_string());
    }
    if let Some(f) = args["file"].as_str().filter(|f| !f.trim().is_empty()) {
        return std::fs::read_to_string(f.trim()).map_err(|e| format!("Lara could not read {f} ({e})."));
    }
    let s = session_script();
    if s.trim().is_empty() {
        return Err("There is no 3D model yet: build one with model3d_eval (or give code).".into());
    }
    Ok(s)
}

// ---------------------------------------------------------------------------------------------
// Pictures, videos, files

/// Render a picture of the script's scene to `png`. `view`: camera, iso, front, back, left, right, top or quad.
pub fn picture(code: &str, view: &str, w: u32, h: u32, quality: &str, t: f64, png: &Path) -> Result<Value, String> {
    let b = build(code)?;
    let (w, h) = (w.clamp(64, 4096), h.clamp(64, 4096));
    let start = std::time::Instant::now();
    let px = lara_scene3d::render_view(&b.scene, view, w, h, t, Quality::named(quality))?;
    std::fs::write(png, lara_scene3d::formats::png(w, h, &px)).map_err(|e| format!("Could not write {} ({e}).", png.display()))?;
    Ok(json!({ "ok": true, "picture": png.to_string_lossy(), "width": w, "height": h, "seconds_to_render": (start.elapsed().as_secs_f64() * 10.0).round() / 10.0, "parts": b.parts }))
}

/// A video of the scene: its animation over `seconds` (its duration when unset), with the camera turning `orbit`
/// degrees around it (when the script sets no orbit or animation of its own, 360: a turntable). MP4, or a MOV with
/// alpha when the background is transparent.
#[allow(clippy::too_many_arguments)]
pub fn video(code: &str, seconds: Option<f64>, fps: u32, w: u32, h: u32, quality: &str, orbit: Option<f64>, out_dir: &Path, cancel: &AtomicBool) -> Result<Value, String> {
    let b = build(code)?;
    let mut scene: Scene = b.scene;
    let animated = scene.objects.iter().any(|o| !o.keys.is_empty()) || !scene.camera.keys.is_empty();
    if let Some(s) = seconds {
        scene.duration = s.clamp(0.25, 120.0);
    }
    match orbit {
        Some(o) => scene.camera.orbit = o,
        None if scene.camera.orbit == 0.0 && !animated => scene.camera.orbit = 360.0,
        None => {}
    }
    let fps = fps.clamp(12, 60);
    let n = (scene.duration * fps as f64).round().max(1.0) as usize;
    let (w, h) = (w.clamp(64, 3840) & !1, h.clamp(64, 2160) & !1);
    let alpha = scene.backdrop == lara_scene3d::scene::Backdrop::Transparent;
    let file = out_dir.join(format!("scene3d-{}.{}", stamp(), if alpha { "mov" } else { "mp4" }));
    let mut cmd = crate::ffmpeg::tool("ffmpeg");
    cmd.args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-r", &fps.to_string(), "-i", "-"]);
    if alpha {
        cmd.args(["-c:v", "prores_ks", "-profile:v", "4444", "-pix_fmt", "yuva444p10le"]);
    } else {
        cmd.args(["-c:v", "libx264", "-preset", "medium", "-crf", "17", "-pix_fmt", "yuv420p", "-movflags", "+faststart"]);
    }
    let mut child = cmd.arg(&file).stdin(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("Lara could not start FFmpeg ({e})."))?;
    let mut stdin = child.stdin.take().ok_or("FFmpeg did not start.")?;
    let renderer = lara_scene3d::Renderer::new(&scene);
    let q = Quality::named(quality);
    let start = std::time::Instant::now();
    for i in 0..n {
        if cancel.load(Ordering::SeqCst) {
            drop(stdin);
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&file);
            return Err("Stopped.".into());
        }
        let px = renderer.render(w, h, i as f64 / fps as f64, q);
        if stdin.write_all(&px).is_err() {
            break;
        }
    }
    drop(stdin);
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("FFmpeg could not make the video: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(json!({ "ok": true, "video": file.to_string_lossy(), "seconds": n as f64 / fps as f64, "frames": n, "overlay": alpha, "seconds_to_render": start.elapsed().as_secs() }))
}

/// Write the model: .glb, .obj (+ .mtl), .stl, .3mf, .step, .blend (meshes and solids), .svg (a three-view
/// drawing), .png (a picture), or .lshape (the script).
pub fn export(code: &str, path: &Path, detail: usize) -> Result<Value, String> {
    export_many(code, &[path.to_path_buf()], &json!({ "detail": detail, "scene": true })).map(|mut v| v.as_array_mut().map(|a| a.remove(0)).unwrap_or_default())
}

/// Write several files at once (one meshing). Settings: scene (all parts; else the part changed last), detail,
/// view and size (pictures).
pub fn export_many(code: &str, paths: &[PathBuf], args: &Value) -> Result<Value, String> {
    let b = build(code)?;
    let opts = lara_scene3d::formats::ExportOptions {
        scene_all: args["scene"].as_bool().unwrap_or(true),
        detail: args["detail"].as_u64().unwrap_or(160).clamp(16, 400) as usize,
        ..Default::default()
    };
    let mut out = vec![];
    let mut meshes = vec![];
    for p in paths {
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        match ext.as_str() {
            "lshape" | "txt" => {
                std::fs::write(p, code).map_err(|e| format!("Could not write {} ({e}).", p.display()))?;
                out.push(json!({ "ok": true, "file": p.to_string_lossy() }));
            }
            "png" => {
                let size = args["size"].as_u64().unwrap_or(0) as u32;
                let (w, h) = if size > 0 { (size, size) } else { (1920, 1080) };
                let mut shown = b.scene.clone();
                if !opts.scene_all {
                    if let Some(last) = &b.scene.last {
                        for o in shown.objects.iter_mut() {
                            o.visible = &o.name == last;
                        }
                    }
                }
                let px = lara_scene3d::render_view(&shown, args["view"].as_str().unwrap_or("camera"), w, h, 0.0, Quality::named(args["quality"].as_str().unwrap_or("final")))?;
                std::fs::write(p, lara_scene3d::formats::png(w, h, &px)).map_err(|e| format!("Could not write {} ({e}).", p.display()))?;
                out.push(json!({ "ok": true, "file": p.to_string_lossy(), "width": w, "height": h }));
            }
            "glb" | "obj" | "stl" | "3mf" | "step" | "stp" | "svg" | "blend" => meshes.push(p.clone()),
            _ => return Err(format!("{}: export as .glb, .obj, .stl, .3mf, .step, .blend, .svg, .png or .lshape.", p.display())),
        }
    }
    if !meshes.is_empty() {
        for (p, (parts, tris, notes)) in meshes.iter().zip(lara_scene3d::formats::export_many(&b.scene, &meshes, &opts)?) {
            out.push(json!({ "ok": true, "file": p.to_string_lossy(), "parts": parts, "triangles": tris, "notes": notes }));
        }
    }
    for p in paths {
        written(&p.to_string_lossy(), &b.scene);
    }
    Ok(Value::Array(out))
}

// ---------------------------------------------------------------------------------------------
// The tools

pub struct Studio3d;

/// Put a file in the library, and on the timeline at `at` when given.
fn bring_in(cx: &Cx, path: &Path, args: &Value) -> Result<Value, String> {
    let info = crate::ffmpeg::probe(&path.to_string_lossy())?;
    let mut host = crate::agent::lock_host(&cx.rt.host);
    host.begin("3D Studio");
    let added = host.run("media.add", &info).map(|r| r["media"].clone());
    let placed = match (&added, args["at"].as_f64()) {
        (Ok(m), Some(at)) => {
            let mut p = json!({ "media": m, "at": at });
            if let Some(t) = args["track"].as_u64() {
                p["track"] = json!(t);
            }
            Some(host.run("clip.add", &p))
        }
        _ => None,
    };
    host.end();
    let media = added?;
    if let Some(Err(e)) = placed {
        return Err(format!("It is in the library (media {media}) but could not be placed: {e}"));
    }
    Ok(media)
}

fn obj(props: Value) -> Value {
    json!({ "type": "object", "properties": props })
}

impl Plugin for Studio3d {
    fn name(&self) -> &str {
        "studio-3d"
    }
    fn tools(&self, _v: &View) -> Vec<ToolDef> {
        let code = json!({ "type": "string", "description": "LaraShape code. Leave out to use the 3D session's model." });
        let file = json!({ "type": "string", "description": "Or a .lshape file holding the script." });
        vec![
            ToolDef::new(
                "model3d_guide",
                "3D Studio: the LaraShape modelling language (primitives, operations, edges and faces, deformations, curves, materials, scene graph, queries, camera, lights, animation). Read it before the first 3D build; `topic` gives one subject in depth: deform, curves, uv, remesh, scene, query, compact, grammar.",
                obj(json!({ "topic": { "type": "string", "enum": lara_scene3d::TOPICS } })),
                Kind::Read,
            ),
            ToolDef::new(
                "model3d_eval",
                "3D Studio: build 3D models in LaraShape, e.g. `cup = cylinder(0.04, 0.1, base_z=0).hollow(0.004).material(\"clay\", color=\"#d9653b\")`. The code is added to the session's model (reset: true starts over). Transactional: code that does not build, or (strict, the default) makes a part that is not a closed solid, changes nothing and the error names the line. Answers with the changed parts first (V, F, WT, NM, genus, volume, box, size, tags), unchanged parts folded, notes from queries, and `sync:` naming files now out of date. `out` builds, renders and exports in one turn (.png .svg .glb .obj .stl .3mf .step .blend .lshape; png uses view and size); `preview` adds a draft picture to look at. Ask the person before using the 3D Studio.",
                obj(json!({
                    "code": { "type": "string" }, "reset": { "type": "boolean" },
                    "preview": { "type": "string", "enum": ["iso", "front", "back", "left", "right", "top", "quad", "camera"] },
                    "out": { "type": "array", "items": { "type": "string" }, "description": "Files to write after the change (relative names go to the 3D Studio folder)." },
                    "scene": { "type": "boolean", "description": "Exports and pictures take every part (default true); false: only the part changed last." },
                    "view": { "type": "string" }, "size": { "type": "integer" },
                    "strict": { "type": "boolean", "description": "Refuse parts that are not closed manifold solids (default true)." }
                })),
                Kind::Edit,
            ),
            ToolDef::new(
                "model3d_inspect",
                "3D Studio: read the model without changing it. No settings: the script and every part's solid checks and size. `part`: one part with its features (flat faces, holes, symmetry, wall thickness). `lint`: the craftsmanship check (floating, overlapping, near gaps, razor edges, thin walls; profile mechanical or print adds tolerances and overhangs) with the contact graph (INTERSECTING, CONTACT, NEAR_GAP, DISJOINT). `topic`: a language topic.",
                obj(json!({ "part": { "type": "string" }, "lint": { "type": "boolean" }, "profile": { "type": "string", "enum": ["general", "mechanical", "print"] }, "contact_tolerance": { "type": "number" }, "report_disjoint": { "type": "boolean" }, "topic": { "type": "string", "enum": lara_scene3d::TOPICS }, "code": code.clone(), "file": file.clone() })),
                Kind::Read,
            ),
            ToolDef::new("model3d_tx", "3D Studio: save_point (keep this state under a tag), return_to (back to a tag, or the last save point), undo (the last eval), reset (start over).", json!({ "type": "object", "properties": { "action": { "type": "string", "enum": ["save_point", "return_to", "undo", "reset"] }, "tag": { "type": "string" } }, "required": ["action"] }), Kind::Edit),
            ToolDef::new(
                "model3d_export",
                "3D Studio: save the model: .glb (Blender, Unity, web; groups, pivots, shared meshes, UVs, vertex colours), .obj, .stl (printing), .3mf (slicers, with units), .step (CAD), .blend (needs Blender installed), .svg (a dimensioned three-view drawing), .png (a picture; view, size) or .lshape (the script). `paths` writes several in one go; scene false takes only the part changed last.",
                obj(json!({ "path": { "type": "string" }, "paths": { "type": "array", "items": { "type": "string" } }, "scene": { "type": "boolean" }, "view": { "type": "string" }, "size": { "type": "integer" }, "code": code.clone(), "file": file.clone(), "detail": { "type": "integer", "description": "Mesh grid cells along each part's longest side, 16-400 (default 160)." } })),
                Kind::Edit,
            ),
            ToolDef::new(
                "model3d_picture",
                "3D Studio: render the model as a picture file (and put it in the library, and on the timeline at `at`, when `add` is true). Use it to look at the model, or as the first frame of an AI video (generate_video first_frame). Quality draft (fast), standard, final (stills).",
                obj(json!({ "code": code.clone(), "file": file.clone(), "view": { "type": "string", "enum": ["camera", "iso", "front", "back", "left", "right", "top", "quad"] }, "width": { "type": "integer" }, "height": { "type": "integer" }, "quality": { "type": "string", "enum": ["draft", "standard", "final"] }, "time": { "type": "number" }, "add": { "type": "boolean" }, "at": { "type": "number" }, "track": { "type": "integer" } })),
                Kind::Edit,
            ),
            ToolDef::new(
                "model3d_video",
                "3D Studio: a video of the model at the timeline's size: its animation, with the camera orbiting `orbit` degrees (a 360 turntable when the script animates nothing). Transparent scenes become overlays with alpha. Puts it in the library, and on the timeline at `at`. Takes about 1-4 s a frame at full HD.",
                obj(json!({ "code": code, "file": file, "seconds": { "type": "number" }, "fps": { "type": "integer" }, "orbit": { "type": "number" }, "width": { "type": "integer" }, "height": { "type": "integer" }, "quality": { "type": "string", "enum": ["draft", "standard", "final"] }, "at": { "type": "number" }, "track": { "type": "integer" } })),
                Kind::Edit,
            ),
        ]
    }
    fn call(&self, name: &str, args: &Value, cx: &Cx) -> Option<Out> {
        let fail = |e: String| Out::fail(e);
        Some(match name {
            "model3d_guide" => match args["topic"].as_str() {
                Some(t) => match lara_scene3d::topic(t) {
                    Some(x) => Out::ok(json!({ "topic": t, "spec": x })),
                    None => fail(format!("Topics: {}.", lara_scene3d::TOPICS.join(", "))),
                },
                None => Out::ok(json!({ "guide": lara_scene3d::GUIDE, "topics": lara_scene3d::TOPICS })),
            },
            "model3d_eval" => {
                let code = args["code"].as_str().unwrap_or("");
                let res = eval_full(code, args["reset"] == true, args["strict"].as_bool().unwrap_or(true));
                let out = match res {
                    Ok(e) => {
                        let mut v = json!({ "ok": true, "report": e.text, "observation": e.json });
                        if let Some(view) = args["preview"].as_str() {
                            let png = folder().join(format!("preview-{}.png", stamp()));
                            match picture(&session_script(), view, 960, 540, "draft", 0.0, &png) {
                                Ok(_) => v["preview"] = json!(png.to_string_lossy()),
                                Err(e) => v["preview_error"] = json!(e),
                            }
                        }
                        if let Some(outs) = args["out"].as_array() {
                            let paths: Vec<PathBuf> = outs.iter().filter_map(|p| p.as_str()).map(|p| if Path::new(p).is_absolute() { PathBuf::from(p) } else { folder().join(p) }).collect();
                            match export_many(&session_script(), &paths, args) {
                                Ok(files) => v["files"] = files,
                                Err(e) => v["files_error"] = json!(e),
                            }
                        }
                        Out::ok(v)
                    }
                    Err(e) => fail(format!("{e}\nThe session's model is unchanged.")),
                };
                journal(name, &json!({ "code": code, "reset": args["reset"], "out": args["out"] }), out.ok, out.value["report"].as_str().unwrap_or(out.value["error"].as_str().unwrap_or("")));
                out
            }
            "model3d_inspect" => match inspect(args) {
                Ok(v) => Out::ok(v),
                Err(e) => fail(e),
            },
            "model3d_tx" => {
                let r = tx(args["action"].as_str().unwrap_or(""), args["tag"].as_str());
                journal(name, args, r.is_ok(), r.as_deref().unwrap_or_else(|e| e));
                match r {
                    Ok(t) => Out::ok(json!({ "ok": true, "note": t })),
                    Err(e) => fail(e),
                }
            }
            "model3d_export" => {
                let mut paths: Vec<PathBuf> = args["paths"].as_array().map(|a| a.iter().filter_map(|p| p.as_str()).map(PathBuf::from).collect()).unwrap_or_default();
                if let Some(p) = args["path"].as_str() {
                    paths.push(PathBuf::from(p));
                }
                if paths.is_empty() {
                    return Some(fail("Give path (or paths).".into()));
                }
                let r = script_of(args).and_then(|c| export_many(&c, &paths, args));
                journal(name, &json!({ "paths": paths, "scene": args["scene"] }), r.is_ok(), &r.as_ref().map(|v| v.to_string()).unwrap_or_else(|e| e.clone()));
                match r {
                    Ok(v) => Out::ok(json!({ "ok": true, "files": v })),
                    Err(e) => fail(e),
                }
            }
            "model3d_picture" => {
                let code = match script_of(args) {
                    Ok(c) => c,
                    Err(e) => return Some(fail(e)),
                };
                let t = crate::agent::lock_host(&cx.rt.host).timeline();
                let (w, h) = (args["width"].as_u64().unwrap_or(t["width"].as_u64().unwrap_or(1920)) as u32, args["height"].as_u64().unwrap_or(t["height"].as_u64().unwrap_or(1080)) as u32);
                let png = folder().join(format!("picture-{}.png", stamp()));
                match picture(&code, args["view"].as_str().unwrap_or("camera"), w, h, args["quality"].as_str().unwrap_or("final"), args["time"].as_f64().unwrap_or(0.0), &png) {
                    Ok(mut v) => {
                        if args["add"] == true || args["at"].is_number() {
                            match bring_in(cx, &png, args) {
                                Ok(m) => v["media"] = m,
                                Err(e) => return Some(fail(e)),
                            }
                        }
                        Out::ok(v)
                    }
                    Err(e) => fail(e),
                }
            }
            "model3d_video" => {
                let code = match script_of(args) {
                    Ok(c) => c,
                    Err(e) => return Some(fail(e)),
                };
                let t = crate::agent::lock_host(&cx.rt.host).timeline();
                let (w, h) = (t["width"].as_u64().unwrap_or(1920) as u32, t["height"].as_u64().unwrap_or(1080) as u32);
                // A smaller size when asked (a guide video for an AI model needs no more than about 832 pixels).
                let (w, h) = match (args["width"].as_u64(), args["height"].as_u64()) {
                    (Some(aw), Some(ah)) => (aw as u32, ah as u32),
                    _ => (w, h),
                };
                let fps = args["fps"].as_u64().map(|f| f as u32).unwrap_or_else(|| t["fps"].as_f64().map(|f| f.round() as u32).unwrap_or(30));
                (cx.rt.emit)(crate::ai::Event::Notice("The 3D Studio is rendering the video…".into()));
                match video(&code, args["seconds"].as_f64(), fps, w, h, args["quality"].as_str().unwrap_or("standard"), args["orbit"].as_f64(), &folder(), &cx.rt.cancel).and_then(|mut v| {
                    v["media"] = bring_in(cx, Path::new(v["video"].as_str().unwrap_or("")), args)?;
                    Ok(v)
                }) {
                    Ok(v) => Out::ok(v),
                    Err(e) => fail(e),
                }
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MUG: &str = "mug = cylinder(0.35, 0.8, base_z=0).hollow(0.04).plus(arc_rod(center=(0.38, 0, 0.4), rx=0.18, rz=0.22, r=0.04)).color(\"#d9653b\")";

    /// The session is shared, so the tests that use it take turns.
    static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn the_session_builds_checks_and_goes_back() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        tx("reset", None).unwrap();
        let r = eval(MUG, false).unwrap();
        assert!(r.contains("mug"), "{r}");
        assert!(eval("x = block(1, 1, 1).frobnicate(1)", false).unwrap_err().contains("frobnicate"));
        assert!(!session_script().contains("frobnicate"), "a failed eval changes nothing");
        tx("save_point", Some("one")).unwrap();
        eval("plate = block(2, 2, 0.05, base_z=-0.05)", false).unwrap();
        assert!(session_script().contains("plate"));
        tx("return_to", Some("one")).unwrap();
        assert!(!session_script().contains("plate"));
        tx("undo", None).unwrap();
        assert!(session_script().contains("plate"), "undo goes back over the return_to");
        tx("reset", None).unwrap();
    }

    /// The tool workflow: delta-first answers, files out of date after a change, inspect, lint, batch export.
    #[test]
    fn deltas_staleness_inspect_and_batch_export() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        tx("reset", None).unwrap();
        let d = std::env::temp_dir().join(format!("lara-s3d-flow-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let first = eval_full("table = block(1, 1, 0.1, base_z=0)
cup = cylinder(0.1, 0.2).rest_on(table)
lamp = ball(0.1, place=(2, 0, 1))", false, true).unwrap();
        assert!(first.text.contains("+table") && first.text.contains("+cup") && first.text.contains("WT=ok"), "{}", first.text);
        let files = export_many(&session_script(), &[d.join("a.glb"), d.join("a.step"), d.join("a.svg"), d.join("a.png"), d.join("a.3mf")], &json!({ "scene": true, "size": 128, "detail": 48 })).unwrap();
        assert_eq!(files.as_array().unwrap().len(), 5);
        for f in ["a.glb", "a.step", "a.svg", "a.png", "a.3mf"] {
            assert!(std::fs::metadata(d.join(f)).map(|m| m.len() > 100).unwrap_or(false), "{f}");
        }
        let second = eval_full("cup = cylinder(0.12, 0.2).rest_on(table)", false, true).unwrap();
        assert!(second.text.contains("~cup") && second.text.contains("sync:") && second.text.contains("a.glb"), "{}", second.text);
        assert!(!second.text.contains("+table"), "unchanged parts are not shown as new: {}", second.text);
        // Strict refuses a part that is not a solid; the session keeps its model.
        let before = session_script();
        let e = eval_full("ok = block(1, 1, 1, place=(5, 0, 0))
bad = block(1, 1, 1).frobnicate(2)", false, true).err().unwrap_or_default();
        assert!(e.starts_with("line 2:"), "the line of the code sent: {e}");
        assert_eq!(session_script(), before);
        let lint = inspect(&json!({ "lint": true })).unwrap();
        assert!(lint["lint"].as_str().unwrap().contains("FLOATING lamp"), "{lint}");
        let one = inspect(&json!({ "part": "table" })).unwrap();
        assert!(one["features"].as_str().unwrap().contains("planes"), "{one}");
        assert!(inspect(&json!({ "topic": "warp" })).unwrap()["spec"].as_str().unwrap().contains("lattice"));
        tx("reset", None).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A picture, the files, and short videos (needs FFmpeg).
    #[test]
    fn pictures_files_and_video() {
        let d = std::env::temp_dir().join(format!("lara-s3d-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let png = d.join("mug.png");
        let v = picture(MUG, "quad", 320, 180, "draft", 0.0, &png).unwrap();
        assert!(png.is_file() && v["parts"][0] == "mug", "{v}");
        for ext in ["glb", "stl", "obj", "3mf", "step", "svg", "lshape"] {
            let p = d.join(format!("mug.{ext}"));
            export(MUG, &p, 48).unwrap();
            assert!(std::fs::metadata(&p).unwrap().len() > 50, "{ext}");
        }
        let v = video(MUG, Some(0.5), 12, 160, 90, "draft", None, &d, &AtomicBool::new(false)).unwrap();
        let info = crate::ffmpeg::probe(v["video"].as_str().unwrap()).unwrap();
        assert_eq!((info["width"].as_u64(), info["height"].as_u64()), (Some(160), Some(90)), "{info}");
        // A transparent scene becomes an overlay with alpha.
        let v = video(&format!("{MUG}\nworld(background=\"transparent\", floor=\"shadow\")"), Some(0.25), 12, 160, 90, "draft", None, &d, &AtomicBool::new(false)).unwrap();
        assert!(v["video"].as_str().unwrap().ends_with(".mov") && v["overlay"] == true);
        let _ = std::fs::remove_dir_all(&d);
    }
}
