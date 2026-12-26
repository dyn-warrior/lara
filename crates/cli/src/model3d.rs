//! `lara-cli 3d ...`: Lara's 3D engine from a terminal or a script.
//!
//!   lara-cli 3d eval [--scene] [--out FILE]... [--render PNG] [--view VIEW] [--size 512] [--draw SVG] [--camera FRAME.json]
//!                    [--unit m|cm|mm|um|in|ft] [--strict|--no-strict] [--critique] [--profile general|mechanical|print]
//!                    [--contact-tolerance LEN] [--pivot origin|center|base] [--smooth DEG] [--detail N] [--json]
//!                    [--no-fs] [--allow-import-dir DIR] [file|-]
//!   lara-cli 3d lint [--unit U] [--profile P] [--contact-tolerance LEN] [--report-disjoint] [--json] [file|-]
//!   lara-cli 3d render [--scene] [--view VIEW] [--size 512] [--height H] [--time SECONDS] [--quality draft|standard|final] [--camera FRAME.json] --out PNG [file|-]
//!   lara-cli 3d draw [--scene] --out SVG [file|-]
//!   lara-cli 3d inspect [--unit U] [--yup|--no-yup] [--json] FILE.(glb|obj|stl)
//!   lara-cli 3d spec [--topic NAME] [--gbnf]
//!
//! Exit codes: 0 done, 1 script or file error, 2 wrong usage, 3 a solid failed the strict checks.

use lara_scene3d::{formats, observe, query, Quality, Scene};
use std::collections::HashMap;
use std::io::Read;
use std::process::ExitCode;

const USAGE: &str = "Usage: lara-cli 3d eval|lint|render|draw|inspect|spec|version [options] [file|-]   (lara-cli 3d help)";

struct Args {
    flags: HashMap<String, Vec<String>>,
    file: Option<String>,
}

/// Flags that take a value.
const VALUED: &[&str] = &["out", "o", "render", "view", "size", "draw", "camera", "unit", "u", "profile", "contact-tolerance", "pivot", "smooth", "detail", "allow-import-dir", "quality", "topic", "time", "height"];
const SWITCHES: &[&str] = &["scene", "strict", "no-strict", "critique", "json", "no-fs", "report-disjoint", "yup", "no-yup", "gbnf"];

fn parse(words: &[String]) -> Result<Args, String> {
    let mut flags: HashMap<String, Vec<String>> = HashMap::new();
    let mut file = None;
    let mut i = 0;
    while i < words.len() {
        let w = &words[i];
        if let Some(name) = w.strip_prefix("--").or_else(|| w.strip_prefix('-').filter(|n| n.len() == 1)) {
            if VALUED.contains(&name) {
                let v = words.get(i + 1).ok_or(format!("--{name} needs a value."))?;
                let key = match name {
                    "o" => "out",
                    "u" => "unit",
                    n => n,
                };
                flags.entry(key.into()).or_default().push(v.clone());
                i += 2;
                continue;
            }
            if SWITCHES.contains(&name) {
                flags.entry(name.into()).or_default();
                i += 1;
                continue;
            }
            if w == "-" {
                file = Some("-".into());
                i += 1;
                continue;
            }
            return Err(format!("Unknown option {w}."));
        }
        if file.is_some() {
            return Err(format!("One script at a time (also got {w})."));
        }
        file = Some(w.clone());
        i += 1;
    }
    Ok(Args { flags, file })
}

impl Args {
    fn has(&self, k: &str) -> bool {
        self.flags.contains_key(k)
    }
    fn one(&self, k: &str) -> Option<&str> {
        self.flags.get(k).and_then(|v| v.last()).map(String::as_str)
    }
    fn all(&self, k: &str) -> Vec<String> {
        self.flags.get(k).cloned().unwrap_or_default()
    }
}

enum Fail {
    Usage(String),
    Error(String),
    Strict(String),
}

impl From<String> for Fail {
    fn from(e: String) -> Fail {
        Fail::Error(e)
    }
}

pub fn main(words: &[String]) -> ExitCode {
    let out = match words.first().map(String::as_str) {
        Some("eval") => parse(&words[1..]).map_err(Fail::Usage).and_then(|a| eval(&a)),
        Some("lint") => parse(&words[1..]).map_err(Fail::Usage).and_then(|a| lint(&a)),
        Some("render") => parse(&words[1..]).map_err(Fail::Usage).and_then(|a| render(&a)),
        Some("draw") => parse(&words[1..]).map_err(Fail::Usage).and_then(|a| draw(&a)),
        Some("inspect") => parse(&words[1..]).map_err(Fail::Usage).and_then(|a| inspect(&a)),
        Some("spec") => parse(&words[1..]).map_err(Fail::Usage).and_then(|a| spec(&a)),
        Some("version" | "--version" | "-V") => {
            println!("lara-3d {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("help" | "--help" | "-h") => {
            println!("{}", include_str!("model3d.rs").lines().take_while(|l| l.starts_with("//!")).map(|l| l.trim_start_matches("//!").trim_start_matches(' ')).collect::<Vec<_>>().join("\n"));
            Ok(())
        }
        _ => Err(Fail::Usage(USAGE.into())),
    };
    match out {
        Ok(()) => ExitCode::SUCCESS,
        Err(Fail::Usage(e)) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
        Err(Fail::Error(e)) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
        Err(Fail::Strict(e)) => {
            eprintln!("{e}");
            ExitCode::from(3)
        }
    }
}

/// The script (file or stdin), turned into LaraShape, with the starting unit.
fn script(a: &Args) -> Result<(String, Option<std::path::PathBuf>), Fail> {
    let (text, dir) = match a.file.as_deref() {
        None | Some("-") => {
            let mut s = String::new();
            std::io::stdin().read_to_string(&mut s).map_err(|e| Fail::Error(format!("Could not read the script from stdin ({e}).")))?;
            (s, std::env::current_dir().ok())
        }
        Some(f) => {
            let p = std::path::Path::new(f);
            (std::fs::read_to_string(p).map_err(|e| Fail::Error(format!("Could not read {f} ({e}).")))?, p.parent().map(|d| if d.as_os_str().is_empty() { std::path::PathBuf::from(".") } else { d.to_path_buf() }))
        }
    };
    let text = match a.one("unit") {
        Some(u) => {
            if lara_scene3d::scene::unit_named(u).is_none() {
                return Err(Fail::Usage(format!("--unit is m, cm, mm, um, in or ft (not {u}).")));
            }
            format!("units(\"{u}\")\n{text}")
        }
        None => text,
    };
    Ok((text, dir))
}

fn built(a: &Args) -> Result<(Scene, Vec<String>), Fail> {
    let (text, dir) = script(a)?;
    let opts = lara_scene3d::Options { root: if a.has("no-fs") { None } else { dir }, no_fs: a.has("no-fs"), allow: a.all("allow-import-dir").into_iter().map(Into::into).collect() };
    let b = lara_scene3d::build_with(&text, &opts)?;
    let mut scene = b.scene;
    if let Some(p) = a.one("pivot") {
        scene.pivot = match p {
            "origin" => lara_scene3d::scene::Pivot::Origin,
            "center" | "centre" => lara_scene3d::scene::Pivot::Center,
            "base" => lara_scene3d::scene::Pivot::Base,
            o => return Err(Fail::Usage(format!("--pivot is origin, center or base (not {o})."))),
        };
    }
    Ok((scene, b.notes))
}

fn export_opts(a: &Args, scene: &Scene) -> Result<formats::ExportOptions, Fail> {
    let num = |k: &str| a.one(k).map(|v| v.parse::<f64>().map_err(|_| Fail::Usage(format!("--{k} needs a number.")))).transpose();
    Ok(formats::ExportOptions {
        scene_all: a.has("scene"),
        part: None,
        detail: num("detail")?.map(|d| d as usize).unwrap_or(160),
        smooth: num("smooth")?,
        pivot: Some(scene.pivot),
        t: 0.0,
        simplify: 2e-4,
    })
}

/// Only the part an export without --scene takes (the one changed last).
fn just_last(scene: &Scene) -> Scene {
    let mut s = scene.clone();
    if let Some(last) = scene.last.clone() {
        for o in s.objects.iter_mut() {
            o.visible = o.name == last;
        }
    }
    s
}

fn picture(a: &Args, scene: &Scene, out: &str) -> Result<(), Fail> {
    let shown = if a.has("scene") { scene.clone() } else { just_last(scene) };
    let q = Quality::named(a.one("quality").unwrap_or("standard"));
    let t: f64 = a.one("time").map(|v| v.parse().map_err(|_| Fail::Usage("--time needs seconds.".into()))).transpose()?.unwrap_or(0.0);
    let (px, w, h) = match a.one("camera") {
        Some(f) => {
            let text = std::fs::read_to_string(f).map_err(|e| Fail::Error(format!("Could not read {f} ({e}).")))?;
            let frame: serde_json::Value = serde_json::from_str(&text).map_err(|e| Fail::Error(format!("{f} is not JSON ({e}).")))?;
            lara_scene3d::render_camera(&shown, &frame, t, q)?
        }
        None => {
            let size: u32 = a.one("size").map(|s| s.parse().map_err(|_| Fail::Usage("--size needs a number of pixels.".into()))).transpose()?.unwrap_or(512).clamp(16, 4096);
            let view = a.one("view").unwrap_or("quad");
            let height: u32 = a.one("height").map(|s| s.parse().map_err(|_| Fail::Usage("--height needs a number of pixels.".into()))).transpose()?.unwrap_or(size).clamp(16, 4096);
            (lara_scene3d::render_view(&shown, view, size, height, t, q)?, size, height)
        }
    };
    std::fs::write(out, formats::png(w, h, &px)).map_err(|e| Fail::Error(format!("Could not write {out} ({e}).")))?;
    if !a.has("scene") && scene.objects.len() > 1 {
        eprintln!("NOTE: only the part {} was drawn ({} parts; pass --scene for all).", scene.last.clone().unwrap_or_default(), scene.objects.len());
    }
    Ok(())
}

fn eval(a: &Args) -> Result<(), Fail> {
    let (scene, notes) = built(a)?;
    let mut cache = HashMap::new();
    let obs = observe::observe(&scene, 64, &mut cache);
    let unit = scene.unit.0.clone();
    let strict = !a.has("no-strict");
    let bad: Vec<&observe::PartObs> = obs.iter().filter(|o| !o.inv.ok()).collect();
    let lint = if a.has("critique") {
        let tol = a.one("contact-tolerance").map(|v| v.parse::<f64>().map_err(|_| Fail::Usage("--contact-tolerance needs a length.".into()))).transpose()?;
        Some(query::lint(&scene, a.one("profile").unwrap_or("general"), tol))
    } else {
        None
    };
    if a.has("json") {
        let mut j = observe::json(&obs, &unit);
        j["notes"] = serde_json::json!(notes);
        if let Some(l) = &lint {
            j["lint"] = l.json();
        }
        println!("{}", serde_json::to_string_pretty(&j).unwrap_or_default());
    } else {
        println!("{}", observe::text(&obs, &HashMap::new(), &unit, &[], &[]));
        for n in &notes {
            println!("note: {n}");
        }
        if let Some(l) = &lint {
            println!("{}", l.text(a.has("report-disjoint"), &unit));
        }
    }
    if strict && !bad.is_empty() {
        return Err(Fail::Strict(format!("strict: {} part(s) failed the solid checks: {}", bad.len(), bad.iter().map(|o| format!("{} ({})", o.name, o.inv.line())).collect::<Vec<_>>().join("; "))));
    }
    let opts = export_opts(a, &scene)?;
    let outs: Vec<std::path::PathBuf> = a.all("out").into_iter().map(Into::into).collect();
    if !outs.is_empty() {
        for (out, (parts, tris, notes)) in outs.iter().zip(formats::export_many(&scene, &outs, &opts)?) {
            eprintln!("wrote {}: {parts} part(s), {tris} triangles", out.display());
            for n in notes {
                eprintln!("{n}");
            }
        }
    }
    if let Some(png) = a.one("render") {
        picture(a, &scene, png)?;
        eprintln!("wrote {png}");
    }
    if let Some(svg) = a.one("draw") {
        let o = formats::ExportOptions { scene_all: a.has("scene"), ..opts };
        std::fs::write(svg, formats::blueprint(&scene, &o)?).map_err(|e| Fail::Error(format!("Could not write {svg} ({e}).")))?;
        eprintln!("wrote {svg}");
    }
    Ok(())
}

fn lint(a: &Args) -> Result<(), Fail> {
    let (scene, _) = built(a)?;
    let tol = a.one("contact-tolerance").map(|v| v.parse::<f64>().map_err(|_| Fail::Usage("--contact-tolerance needs a length.".into()))).transpose()?;
    let r = query::lint(&scene, a.one("profile").unwrap_or("general"), tol);
    if a.has("json") {
        println!("{}", serde_json::to_string_pretty(&r.json()).unwrap_or_default());
    } else {
        println!("{}", r.text(a.has("report-disjoint"), &scene.unit.0));
    }
    Ok(())
}

fn render(a: &Args) -> Result<(), Fail> {
    let out = a.one("out").ok_or(Fail::Usage("render needs --out picture.png".into()))?.to_string();
    let (scene, _) = built(a)?;
    picture(a, &scene, &out)?;
    eprintln!("wrote {out}");
    Ok(())
}

fn draw(a: &Args) -> Result<(), Fail> {
    let out = a.one("out").ok_or(Fail::Usage("draw needs --out drawing.svg".into()))?.to_string();
    let (scene, _) = built(a)?;
    let o = formats::ExportOptions { scene_all: a.has("scene"), ..Default::default() };
    std::fs::write(&out, formats::blueprint(&scene, &o)?).map_err(|e| Fail::Error(format!("Could not write {out} ({e}).")))?;
    eprintln!("wrote {out}");
    Ok(())
}

fn inspect(a: &Args) -> Result<(), Fail> {
    let file = a.file.clone().ok_or(Fail::Usage("inspect needs a .glb, .obj or .stl file.".into()))?;
    let yup = if a.has("yup") {
        Some(true)
    } else if a.has("no-yup") {
        Some(false)
    } else {
        None
    };
    let (text, json) = lara_scene3d::import::inspect_file(std::path::Path::new(&file), a.one("unit").unwrap_or("m"), yup)?;
    if a.has("json") {
        println!("{}", serde_json::to_string_pretty(&json).unwrap_or_default());
    } else {
        println!("{text}");
    }
    if json["ok"] != true {
        return Err(Fail::Strict("the mesh is not a closed, manifold solid".into()));
    }
    Ok(())
}

fn spec(a: &Args) -> Result<(), Fail> {
    if a.has("gbnf") {
        println!("{}", lara_scene3d::GBNF);
        return Ok(());
    }
    let topic = a.one("topic").or(a.file.as_deref());
    match topic {
        Some(t) => println!("{}", lara_scene3d::topic(t).ok_or(Fail::Usage(format!("Topics: {}.", lara_scene3d::TOPICS.join(", "))))?),
        None => println!("{}", lara_scene3d::GUIDE),
    }
    Ok(())
}
