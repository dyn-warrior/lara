//! Reading and writing AAF files. The file format is handled by the pyaaf2 library through a small Python script, so this needs Python with
//! pyaaf2 installed on the computer (`pip install pyaaf2`). Everything else about it is Lara's own.

use crate::Result;
use serde_json::Value;
use std::process::{Command, Stdio};

const SCRIPT: &str = include_str!("aaf_bridge.py");

/// The program that runs Python, found by trying the usual names.
fn python() -> Option<(String, Vec<String>)> {
    for (prog, pre) in [("python", vec![]), ("py", vec!["-3".to_string()]), ("python3", vec![])] {
        let ok = Command::new(prog).args(&pre).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
        if ok {
            return Some((prog.to_string(), pre));
        }
    }
    None
}

fn script_path() -> Result<String> {
    let dir = crate::settings::cache_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Lara could not make its cache folder ({e})."))?;
    let path = dir.join("aaf_bridge.py");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(SCRIPT) {
        std::fs::write(&path, SCRIPT).map_err(|e| format!("Lara could not write its AAF helper ({e})."))?;
    }
    Ok(path.to_string_lossy().to_string())
}

fn run(args: &[&str]) -> Result<std::process::Output> {
    let (prog, pre) = python().ok_or("AAF files need Python, and Lara could not find it. Install Python, then run: pip install pyaaf2")?;
    let script = script_path()?;
    Command::new(prog).args(pre).arg("-X").arg("utf8").arg(script).args(args).output().map_err(|e| format!("Lara could not start Python ({e})."))
}

fn explain(out: &std::process::Output) -> String {
    let err = String::from_utf8_lossy(&out.stderr);
    if err.contains("No module named 'aaf2'") || err.contains("No module named \"aaf2\"") {
        return "AAF files need the pyaaf2 library. Install it with: pip install pyaaf2".into();
    }
    err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no reason given").to_string()
}

/// Whether AAF files can be read and written on this computer.
pub fn check() -> Result<()> {
    let out = run(&["check"])?;
    if out.status.success() {
        Ok(())
    } else {
        Err(explain(&out))
    }
}

pub fn write(desc: &Value, out_path: &str) -> Result<()> {
    check()?;
    let tmp = std::env::temp_dir().join(format!("lara_aaf_{}.json", std::process::id()));
    std::fs::write(&tmp, desc.to_string()).map_err(|e| format!("Lara could not write a temporary file ({e})."))?;
    if let Some(dir) = std::path::Path::new(out_path).parent().filter(|d| !d.as_os_str().is_empty()) {
        let _ = std::fs::create_dir_all(dir);
    }
    let res = run(&["write", &tmp.to_string_lossy(), out_path]);
    let _ = std::fs::remove_file(&tmp);
    let res = res?;
    if !res.status.success() {
        return Err(format!("The AAF file was not written: {}", explain(&res)));
    }
    Ok(())
}

pub fn read(path: &str) -> Result<Value> {
    check()?;
    let res = run(&["read", path])?;
    if !res.status.success() {
        return Err(format!("Lara could not read that AAF file: {}", explain(&res)));
    }
    serde_json::from_slice(&res.stdout).map_err(|_| "Lara could not understand what the AAF reader said.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffmpeg;
    use crate::picture::Picture;
    use crate::sound::Sounds;
    use lara_core::time::{secs, to_secs};
    use lara_core::Session;
    use serde_json::json;

    /// pyaaf2 is looked for in a folder named by LARA_PYAAF2, or the usual place a download is unpacked. Without it the test has nothing to run on.
    fn have_pyaaf2() -> bool {
        let dir = std::env::var("LARA_PYAAF2").ok().or_else(|| {
            let d = std::env::temp_dir().join("aafsrc");
            d.join("aaf2").is_dir().then(|| d.to_string_lossy().to_string())
        });
        if let Some(d) = dir {
            std::env::set_var("PYTHONPATH", d);
        }
        check().is_ok()
    }

    fn go(s: &mut Session, id: &str, p: Value) -> Result<Value> {
        let p = crate::bridge::before(s, &Sounds::default(), id, &p)?;
        let out = s.run(id, &p).map_err(|e| e.0)?;
        crate::bridge::after(id, &p, &out)?;
        Ok(out)
    }

    #[test]
    fn a_timeline_goes_out_as_aaf_and_comes_back_the_same() {
        if !have_pyaaf2() {
            eprintln!("pyaaf2 is not available here; skipping");
            return;
        }
        let d = std::env::temp_dir().join("lara_aaf1");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("rgb.mp4");
        // Red, green and blue, four seconds each, with a tone.
        let ok = ffmpeg::tool("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "color=c=black:s=160x90:r=30:d=12", "-f", "lavfi", "-i", "sine=frequency=300:d=12", "-vf", "geq=r=255*lt(T\\,4):g=255*gt(T\\,4)*lt(T\\,8):b=255*gt(T\\,8):a=255", "-pix_fmt", "yuv420p", "-shortest"]).arg(&f).status().map(|s| s.success()).unwrap_or(false);
        if !ok {
            return;
        }
        let mut s = Session::new("AAF Test");
        s.run("project.settings", &json!({"width": 160, "height": 90, "fps": 30})).ok();
        let m = s.run("media.add", &ffmpeg::probe(&f.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        s.run("clip.add", &json!({"media": m, "at": 0.0, "mode": "overwrite", "sourceIn": 1.0, "sourceOut": 3.0})).unwrap();
        s.run("clip.add", &json!({"media": m, "at": 5.0, "mode": "overwrite", "sourceIn": 9.0, "sourceOut": 10.5})).unwrap();
        let out = d.join("cut.aaf").to_string_lossy().replace('\\', "/");
        let r = go(&mut s, "exchange.export-aaf", json!({"path": out})).unwrap();
        assert_eq!(r["clips"], 4, "two pictures and two sounds: {r}");
        assert!(std::fs::metadata(&out).unwrap().len() > 1000);
        // Options Lara cannot honour say so.
        assert!(go(&mut s, "exchange.export-aaf", json!({"path": out, "audio": "embedded"})).is_err());
        assert!(go(&mut s, "exchange.export-aaf", json!({"path": out, "mixdownVideo": true})).is_err());
        assert!(go(&mut s, "exchange.export-aaf", json!({"path": format!("{out}.txt")})).is_err());
        // Read it into a new project that has the file in its library already.
        let mut t = Session::new("Other");
        t.run("project.settings", &json!({"width": 160, "height": 90, "fps": 30})).ok();
        let m2 = t.run("media.add", &ffmpeg::probe(&f.to_string_lossy()).unwrap()).unwrap()["media"].as_u64().unwrap();
        let r = go(&mut t, "exchange.import-aaf", json!({"path": out})).unwrap();
        assert_eq!((r["clips"].as_u64().unwrap(), r["offline"].as_u64().unwrap()), (4, 0), "{r}");
        assert!(t.project.seq.name.starts_with("Sequence"), "{}", t.project.seq.name);
        assert_eq!(t.project.media.iter().filter(|x| x.seq.is_none()).count(), 1, "the file in the library is reused");
        let mut spans: Vec<(f64, f64, f64)> = t.project.seq.clips().filter(|c| c.media == Some(m2)).map(|c| (to_secs(c.start), to_secs(c.dur), to_secs(c.src_in))).collect();
        spans.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let want = [(0.0, 2.0, 1.0), (0.0, 2.0, 1.0), (5.0, 1.5, 9.0), (5.0, 1.5, 9.0)];
        for (g, w) in spans.iter().zip(want) {
            assert!((g.0 - w.0).abs() < 0.04 && (g.1 - w.1).abs() < 0.04 && (g.2 - w.2).abs() < 0.04, "{spans:?}");
        }
        assert!(t.project.seq.clips().all(|c| c.link.is_some()), "picture and sound stay together");
        // It plays the same pictures.
        let (mut a, mut b) = (Picture::new(160, 90), Picture::new(160, 90));
        let px = |pic: &mut Picture, s: &Session, at: f64| {
            let fr = pic.frame(&s.project, secs(at)).to_vec();
            [fr[(45 * 160 + 80) * 4], fr[(45 * 160 + 80) * 4 + 1], fr[(45 * 160 + 80) * 4 + 2]]
        };
        for at in [0.5, 1.5, 5.5] {
            assert_eq!(px(&mut a, &s, at), px(&mut b, &t, at), "at {at}");
        }
        // Into a project that does not have the file and cannot find it: offline, ready to relink.
        drop((a, b));
        let gone = d.join("moved.mp4");
        std::fs::rename(&f, &gone).unwrap();
        let mut u = Session::new("Third");
        let r = go(&mut u, "exchange.import-aaf", json!({"path": out})).unwrap();
        assert_eq!(r["offline"], 1, "{r}");
        assert!(u.project.media.iter().any(|x| x.offline && x.path.ends_with("rgb.mp4")));
        assert_eq!(u.project.seq.clips().count(), 4);
        let _ = std::fs::remove_dir_all(&d);
    }
}
