//! Setting up a GitHub repository from Discover so that it runs: what it needs on this computer, the steps Lara
//! takes, and starting and stopping it.
//!
//! Lara reads the repository's own files (package.json, requirements.txt, pyproject.toml, lock files, .env.example,
//! its README's requirements) and checks this computer (Node.js, the GPU, a running ComfyUI). No AI is used. The steps
//! are shown first and run only when the person presses Install. Node.js comes from the Node.js add-on when this
//! computer has none; Python environments are made with uv, which fetches the Python version a project asks for.

use crate::addons::{self, quiet, RECORD};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

// ---------------------------------------------------------------------------------------------
// Reading the repository

fn enc_path(p: &str) -> String {
    p.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_./".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// One file of a repository, from raw.githubusercontent.com (which does not count against GitHub's API limit).
fn gh_file(repo: &str, branch: &str, path: &str) -> Option<String> {
    let url = format!("https://raw.githubusercontent.com/{repo}/{}/{}", enc_path(branch), enc_path(path));
    let o = quiet(Command::new("curl").args(["-sSL", "--fail", "--max-time", "20", "-H", "User-Agent: Lara", &url])).stdin(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).to_string())
}

fn version_of(s: &str) -> Option<(u32, u32)> {
    let start = s.find(|c: char| c.is_ascii_digit())?;
    let mut it = s[start..].split(|c: char| !c.is_ascii_digit());
    let major = it.next()?.parse().ok()?;
    let minor = it.next().and_then(|m| m.parse().ok()).unwrap_or(0);
    Some((major, minor))
}

/// Plain text from a Markdown line: links become their words, code marks and emphasis go.
fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(i) = rest.find('[') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match (after.find("]("), after.find(']')) {
            (Some(j), _) if after[j + 2..].contains(')') => {
                out.push_str(&after[..j]);
                let k = after[j + 2..].find(')').unwrap_or(0);
                rest = &after[j + 2 + k + 1..];
            }
            _ => {
                out.push('[');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.replace(['`', '*'], "").replace("<br>", " ").trim().to_string()
}

/// The README's own list of what the project needs (its Requirements or Prerequisites section).
pub fn readme_needs(readme: &str) -> Vec<String> {
    let heads = ["requirement", "prerequisite", "system requirement", "hardware", "dependencies"];
    let mut out = vec![];
    let mut level = 0usize;
    for line in readme.lines() {
        let t = line.trim();
        let hashes = t.chars().take_while(|c| *c == '#').count();
        if hashes > 0 && t[hashes..].starts_with(' ') {
            let title = t[hashes..].to_lowercase();
            if level > 0 && hashes <= level {
                break;
            }
            if level == 0 && heads.iter().any(|h| title.contains(h)) {
                level = hashes;
            }
            continue;
        }
        if level == 0 || t.is_empty() || t.starts_with('|') || t.starts_with("```") {
            continue;
        }
        let item = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.split_once(". ").filter(|(n, _)| n.chars().all(|c| c.is_ascii_digit())).map(|(_, r)| r));
        if let Some(item) = item {
            let p = plain(item);
            if !p.is_empty() {
                out.push(p.chars().take(220).collect());
            }
        }
        if out.len() >= 8 {
            break;
        }
    }
    out
}

/// The most video memory the README asks for, in GB ("16 GB VRAM", "VRAM: 12GB").
fn vram_asked(text: &str) -> Option<u32> {
    let low = text.to_lowercase();
    let mut best = None;
    for (i, _) in low.match_indices("vram") {
        let from = low[..i].char_indices().rev().nth(24).map(|(k, _)| k).unwrap_or(0);
        let to = low[i..].char_indices().nth(24).map(|(k, _)| i + k).unwrap_or(low.len());
        let near = &low[from..to];
        for (j, _) in near.match_indices("gb") {
            let digits: String = near[..j].trim_end().chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
            if let Ok(n) = digits.parse::<u32>() {
                if (2..=200).contains(&n) {
                    best = Some(best.map_or(n, |b: u32| b.max(n)));
                }
            }
        }
    }
    best
}

fn port_in(script: &str) -> Option<u16> {
    let w: Vec<&str> = script.split_whitespace().collect();
    for (i, x) in w.iter().enumerate() {
        if let Some(v) = x.strip_prefix("--port=").or_else(|| x.strip_prefix("PORT=")) {
            return v.parse().ok();
        }
        if (*x == "-p" || *x == "--port") && i + 1 < w.len() {
            return w[i + 1].parse().ok();
        }
    }
    None
}

/// The usual set-up files that a repository has at its top (or in app/, web/, frontend/), looked for one by one on
/// raw.githubusercontent.com, for when GitHub's API limit is used up.
fn probe(repo: &str) -> Vec<(String, bool)> {
    let top = ["package.json", "package-lock.json", "pnpm-lock.yaml", "yarn.lock", "requirements.txt", "requirements_versions.txt", "pyproject.toml", "setup.py",
        "app.py", "main.py", "webui.py", "launch.py", "run.py", "server.py", "gradio_app.py", "streamlit_app.py", "demo.py", "SKILL.md", "AGENTS.md", "CONTEXT.md",
        ".env.example", "Dockerfile", "start.bat", "run.bat", "webui.bat", "install.bat", "webui-user.bat"];
    let mut urls: Vec<String> = top.iter().map(|f| f.to_string()).collect();
    for d in ["app", "web", "frontend", "client"] {
        urls.push(format!("{d}/package.json"));
    }
    let base = format!("https://raw.githubusercontent.com/{repo}/HEAD/");
    let mut c = Command::new("curl");
    c.args(["-s", "-I", "--max-time", "30", "-H", "User-Agent: Lara", "-w", "%{http_code} %{url_effective}\n", "-o", if cfg!(windows) { "NUL" } else { "/dev/null" }]);
    for u in &urls {
        c.arg(format!("{base}{}", enc_path(u)));
    }
    let text = output(&mut c).unwrap_or_default();
    text.lines().filter_map(|l| l.strip_prefix("200 ")).filter_map(|u| u.strip_prefix(&base)).map(|p| (p.replace("%20", " "), false)).collect()
}

/// What the repository is and how it is set up, from its files. Kept for an hour.
pub fn facts(repo: &str) -> Result<Value, String> {
    if !addons::valid_repo(repo) {
        return Err("That is not a GitHub repository name.".into());
    }
    let file = addons::cache_file("facts", repo);
    if let Some(v) = addons::cached(&file, 1) {
        return Ok(v);
    }
    let read = |url: String| -> Result<Value, String> { serde_json::from_str(&addons::github_get(&url, false)?).map_err(|_| "GitHub's answer could not be read.".to_string()) };
    // The file list from GitHub's API; when GitHub's hourly limit is used up, the usual files are looked for directly.
    let api = read(format!("https://api.github.com/repos/{repo}")).and_then(|meta| {
        let branch = meta["default_branch"].as_str().unwrap_or("HEAD").to_string();
        let tree = read(format!("https://api.github.com/repos/{repo}/git/trees/{branch}?recursive=1"))?;
        Ok((meta, branch, tree))
    });
    let (meta, branch, paths, limited) = match api {
        Ok((meta, branch, tree)) => {
            let paths: Vec<(String, bool)> = tree["tree"].as_array().map(|a| a.iter().filter_map(|x| Some((x["path"].as_str()?.to_string(), x["type"] == "tree"))).collect()).unwrap_or_default();
            (meta, branch, paths, false)
        }
        Err(e) if e.contains("slow down") => (Value::Null, "HEAD".to_string(), probe(repo), true),
        Err(e) => return Err(e),
    };
    let has = |p: &str| paths.iter().any(|(x, _)| x == p);
    let readme = if limited { gh_file(repo, &branch, "README.md").unwrap_or_default() } else { addons::github_readme(repo).unwrap_or_default() };
    let low = readme.to_lowercase();

    // Where the project lives: the top folder, or one folder down (app/, web/, frontend/...).
    let depth = |p: &str| p.matches('/').count();
    let skip = |p: &str| ["node_modules/", "docs/", "example", "test", "fixtures/", ".github/"].iter().any(|s| p.contains(s));
    let pick = |name: &str| -> Option<String> {
        let mut c: Vec<&String> = paths.iter().filter(|(p, d)| !d && (p == name || p.ends_with(&format!("/{name}"))) && depth(p) <= 1 && !skip(p)).map(|(p, _)| p).collect();
        c.sort_by_key(|p| depth(p));
        c.first().map(|p| p.trim_end_matches(name).trim_end_matches('/').to_string())
    };
    let join = |dir: &str, f: &str| if dir.is_empty() { f.to_string() } else { format!("{dir}/{f}") };

    let skills = paths.iter().filter(|(p, _)| p.ends_with("SKILL.md")).count();
    let stages = paths.iter().any(|(p, d)| *d && depth(p) == 0 && (p == "stages" || p.chars().take(2).all(|c| c.is_ascii_digit())));
    let workflow = (has("AGENTS.md") || has("CONTEXT.md")) && stages;

    let mut node = Value::Null;
    if let Some(dir) = pick("package.json") {
        let pkg: Value = gh_file(repo, &branch, &join(&dir, "package.json")).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let deps = |n: &str| pkg["dependencies"][n].is_string() || pkg["devDependencies"][n].is_string();
        let script = |n: &str| pkg["scripts"][n].as_str().map(str::to_string);
        let (framework, port) = if deps("next") {
            ("Next.js", 3000)
        } else if deps("vite") {
            ("Vite", 5173)
        } else if deps("astro") {
            ("Astro", 4321)
        } else if deps("react-scripts") {
            ("React", 3000)
        } else if deps("electron") {
            ("Electron", 0)
        } else {
            ("Node.js", 0)
        };
        let manager = if has(&join(&dir, "pnpm-lock.yaml")) {
            "pnpm"
        } else if has(&join(&dir, "yarn.lock")) {
            "yarn"
        } else if has(&join(&dir, "package-lock.json")) {
            "npm-ci"
        } else {
            "npm"
        };
        // Next.js's production server needs a build first; otherwise the development server, else `start`.
        let (build, start) = match (framework, script("build").is_some(), script("start"), script("dev")) {
            ("Next.js", true, Some(_), _) => (true, Some("start")),
            (_, _, _, Some(_)) => (false, Some("dev")),
            (_, _, Some(_), _) => (false, Some("start")),
            _ => (false, None),
        };
        let start_port = start.and_then(|s| script(s)).and_then(|s| port_in(&s));
        let port = start_port.unwrap_or(port);
        // The Node.js version it asks for: package.json's engines, else the README ("Node.js 22.6 or newer").
        let engine = pkg["engines"]["node"].as_str().and_then(version_of).or_else(|| {
            low.split("node.js ").skip(1).find(|r| r.starts_with(|c: char| c.is_ascii_digit())).and_then(|r| version_of(&r.chars().take(8).collect::<String>()))
        });
        node = json!({ "dir": dir, "framework": framework, "manager": manager, "build": build, "start": start, "port": port,
            "engine": engine.map(|(a, b)| format!("{a}.{b}")), "cli": pkg["bin"].is_object() || pkg["bin"].is_string() });
    }

    let mut python = Value::Null;
    // requirements.txt, else another requirements file at the top (requirements_versions.txt...).
    let req_file = if pick("requirements.txt").is_some() {
        "requirements.txt".to_string()
    } else {
        let mut c: Vec<&String> = paths.iter().filter(|(p, d)| !d && depth(p) == 0 && p.starts_with("requirements") && p.ends_with(".txt") && !["docker", "dev", "test", "doc"].iter().any(|x| p.contains(x))).map(|(p, _)| p).collect();
        c.sort_by_key(|p| p.len());
        c.first().map(|p| p.to_string()).unwrap_or_else(|| "requirements.txt".into())
    };
    let py_dir = pick(&req_file).map(|d| (d, "requirements")).or_else(|| pick("pyproject.toml").map(|d| (d, "pyproject"))).or_else(|| pick("setup.py").map(|d| (d, "setup")));
    if let Some((dir, how)) = py_dir {
        let reqs = match how {
            "requirements" => gh_file(repo, &branch, &join(&dir, &req_file)).unwrap_or_default(),
            "pyproject" => gh_file(repo, &branch, &join(&dir, "pyproject.toml")).unwrap_or_default(),
            _ => String::new(),
        }
        .to_lowercase();
        // The file the README says to run ("python entry_with_update.py"), else a usual name.
        let said = low.split(|c: char| c.is_whitespace() || c == '`').collect::<Vec<_>>().windows(2).find_map(|w| {
            (["python", "python3", "py"].contains(&w[0]) && w[1].ends_with(".py") && has(&join(&dir, w[1]))).then(|| w[1].to_string())
        });
        let entry = said.or_else(|| ["app.py", "main.py", "webui.py", "launch.py", "run.py", "server.py", "gradio_app.py", "streamlit_app.py", "demo.py"].into_iter().find(|f| has(&join(&dir, f))).map(str::to_string));
        let streamlit = reqs.contains("streamlit");
        let port = if streamlit { 8501 } else if reqs.contains("gradio") { 7860 } else { 0 };
        let requires = reqs.lines().find(|l| l.trim_start().starts_with("requires-python")).and_then(version_of).map(|(a, b)| format!("{a}.{b}"));
        python = json!({ "dir": dir, "how": how, "reqFile": req_file, "entry": entry, "streamlit": streamlit, "port": port,
            "torch": reqs.lines().any(|l| l.trim_start().starts_with("torch")), "requires": requires });
    }

    let env_example = [".env.example", ".env.sample", ".env.template"].into_iter().find(|f| has(f)).map(str::to_string);
    let env_keys: Vec<String> = env_example
        .as_deref()
        .and_then(|f| gh_file(repo, &branch, f))
        .map(|t| t.lines().filter_map(|l| l.trim().split_once('=').map(|(k, _)| k.trim().to_string())).filter(|k| !k.is_empty() && !k.starts_with('#')).take(12).collect())
        .unwrap_or_default();
    let starters: Vec<String> = paths.iter().filter(|(p, d)| !d && depth(p) == 0 && if cfg!(windows) { p.ends_with(".bat") || p.ends_with(".cmd") || p.ends_with(".ps1") } else { p.ends_with(".sh") || p.ends_with(".command") }).map(|(p, _)| p.clone()).collect();

    // A ready-made Windows program in the latest release.
    let release = if limited || !cfg!(windows) { None } else { addons::github_get(&format!("https://api.github.com/repos/{repo}/releases/latest"), false).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|r| {
        r["assets"].as_array()?.iter().find(|a| {
            let n = a["name"].as_str().unwrap_or("").to_lowercase();
            (n.ends_with(".exe") || n.ends_with(".msi") || (n.ends_with(".zip") && (n.contains("win") || n.contains("x64")))) && !n.contains("arm64")
        }).map(|a| json!({ "name": a["name"], "url": a["browser_download_url"], "size": a["size"] }))
    }) };

    // A package.json beside a Python app is often only for tooling (linting, a docs site): the Python app is the app.
    if !python.is_null() && python["entry"].is_string() && (node["framework"] == "Node.js" || node["start"].is_null()) {
        node = Value::Null;
    }
    let starts = node["start"].is_string() || python["entry"].is_string();
    let kind = if workflow {
        "workflow"
    } else if skills > 0 && node.is_null() && python.is_null() {
        "skills"
    } else if release.is_some() && !starts {
        "program"
    } else if !node.is_null() || !python.is_null() {
        "app"
    } else {
        "reference"
    };
    let v = json!({
        "repo": repo, "kind": kind, "sizeKB": meta["size"], "skills": skills, "node": node, "python": python,
        "envExample": env_example, "envKeys": env_keys, "starters": starters, "release": release,
        "readmeNeeds": readme_needs(&readme), "vram": vram_asked(&readme),
        "gpu": low.contains("nvidia") || low.contains("cuda"),
        "comfy": readme_needs(&readme).iter().any(|n| n.to_lowercase().contains("comfyui")) || low.contains("comfyui/custom_nodes") || low.contains("start comfyui"),
        "docker": has("Dockerfile") && node.is_null() && python.is_null(),
    });
    addons::keep(&file, &v);
    Ok(v)
}

// ---------------------------------------------------------------------------------------------
// This computer

fn output(c: &mut Command) -> Option<String> {
    let o = quiet(c).stdin(Stdio::null()).output().ok()?;
    o.status.success().then(|| format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)).trim().to_string())
}

/// A Node.js with npm beside it: the Node.js add-on, else the system's. Answers its folder and version.
pub fn node(min: Option<(u32, u32)>) -> Option<(PathBuf, String)> {
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let mut cands: Vec<PathBuf> = vec![];
    if let Some(p) = addons::find_program("node") {
        cands.push(p);
    }
    if let Some(p) = output(Command::new("node").args(["-p", "process.execPath"])) {
        cands.push(PathBuf::from(p.lines().next().unwrap_or("")));
    }
    cands.into_iter().find_map(|exe| {
        let dir = exe.parent()?.to_path_buf();
        if !dir.join(npm).is_file() {
            return None;
        }
        let v = output(Command::new(&exe).arg("--version"))?;
        let ok = min.is_none_or(|m| version_of(&v).is_some_and(|have| have >= m));
        ok.then_some((dir, v.trim_start_matches('v').to_string()))
    })
}

/// The NVIDIA GPU, with its memory in GB.
pub fn gpu() -> Option<(String, u32)> {
    let o = output(Command::new("nvidia-smi").args(["--query-gpu=name,memory.total", "--format=csv,noheader,nounits"]))?;
    let line = o.lines().next()?;
    let (name, mb) = line.rsplit_once(',')?;
    Some((name.trim().to_string(), (mb.trim().parse::<f64>().ok()? / 1024.0).round() as u32))
}

fn comfy_running() -> bool {
    output(Command::new("curl").args(["-s", "--fail", "--max-time", "2", "-o", if cfg!(windows) { "NUL" } else { "/dev/null" }, "http://127.0.0.1:8188/system_stats"])).is_some()
}

/// What a repository needs, what this computer has, and the steps Lara will take.
pub fn inspect(repo: &str) -> Result<Value, String> {
    let f = facts(repo)?;
    let mut needs: Vec<Value> = vec![];
    let mut steps: Vec<String> = vec![format!("Download it from GitHub ({})", size_text(f["sizeKB"].as_u64().unwrap_or(0)))];
    let mut start = Value::Null;
    let kind = f["kind"].as_str().unwrap_or("reference");
    if kind == "program" {
        let r = &f["release"];
        steps = vec![format!("Download {} from its latest release ({})", r["name"].as_str().unwrap_or(""), size_text(r["size"].as_u64().unwrap_or(0) / 1024))];
    }
    let program = kind == "program";
    let n = if program { &Value::Null } else { &f["node"] };
    if !n.is_null() {
        let min = n["engine"].as_str().and_then(version_of);
        let want = min.map(|(a, b)| format!("Node.js {a}.{b} or later")).unwrap_or_else(|| "Node.js".into());
        match node(min) {
            Some((_, v)) => needs.push(json!({ "name": want, "ok": true, "detail": format!("{v} found") })),
            None => needs.push(json!({ "name": want, "ok": false, "auto": true, "detail": "Lara installs the Node.js add-on" })),
        }
        let at = |c: &str| if n["dir"].as_str().unwrap_or("").is_empty() { c.to_string() } else { format!("{c} (in {})", n["dir"].as_str().unwrap_or("")) };
        steps.push(at(match n["manager"].as_str() {
            Some("pnpm") => "Install its packages: pnpm install",
            Some("yarn") => "Install its packages: yarn install",
            Some("npm-ci") => "Install its packages: npm ci",
            _ => "Install its packages: npm install",
        }));
        if n["build"] == true {
            steps.push(at("Build it: npm run build"));
        }
        if let Some(s) = n["start"].as_str() {
            start = json!({ "label": format!("npm run {s}"), "url": (n["port"].as_u64().unwrap_or(0) > 0).then(|| format!("http://localhost:{}", n["port"])) });
        }
    }
    let p = if program { &Value::Null } else { &f["python"] };
    if !p.is_null() {
        let ver = p["requires"].as_str().unwrap_or("3.11");
        needs.push(json!({ "name": format!("Python {ver}"), "ok": true, "detail": "Lara sets up its own copy for it" }));
        steps.push(format!("Make a private Python {ver} environment for it"));
        steps.push(match p["how"].as_str() {
            Some("requirements") => format!("Install its Python packages: {}", p["reqFile"].as_str().unwrap_or("requirements.txt")),
            _ => "Install it and its Python packages: pip install -e .".to_string(),
        });
        if p["torch"] == true && gpu().is_some() {
            steps.push("Use the NVIDIA (CUDA) build of PyTorch".into());
        }
        if start.is_null() {
            if let Some(e) = p["entry"].as_str() {
                let label = if p["streamlit"] == true { format!("streamlit run {e}") } else { format!("python {e}") };
                start = json!({ "label": label, "url": (p["port"].as_u64().unwrap_or(0) > 0).then(|| format!("http://localhost:{}", p["port"])) });
            }
        }
    }
    if f["gpu"] == true || f["vram"].is_u64() {
        let asked = f["vram"].as_u64().map(|g| format!("NVIDIA GPU with {g} GB or more")).unwrap_or_else(|| "NVIDIA GPU".into());
        needs.push(match gpu() {
            Some((name, gb)) => json!({ "name": asked, "ok": f["vram"].as_u64().is_none_or(|g| gb as u64 >= g), "detail": format!("{name}, {gb} GB") }),
            None => json!({ "name": asked, "ok": false, "detail": "No NVIDIA GPU found" }),
        });
    }
    if f["comfy"] == true && kind == "app" {
        let on = comfy_running();
        needs.push(json!({ "name": "ComfyUI", "ok": on, "detail": if on { "Running on 127.0.0.1:8188" } else { "Not running. Install and start it separately; this app connects to it." } }));
    }
    if f["docker"] == true {
        needs.push(json!({ "name": "Docker", "ok": output(Command::new("docker").arg("--version")).is_some(), "detail": "Runs in a container" }));
    }
    if let Some(e) = f["envExample"].as_str() {
        steps.push(format!("Copy {e} to {}", if f["node"]["framework"] == "Next.js" { ".env.local" } else { ".env" }));
    }
    let manual = needs.iter().any(|x| x["ok"] == false && x["auto"] != true);
    Ok(json!({
        "repo": repo, "kind": kind, "framework": f["node"]["framework"], "needs": needs, "steps": steps, "start": start,
        "readmeNeeds": f["readmeNeeds"], "envKeys": f["envKeys"], "starters": f["starters"], "manual": manual,
    }))
}

fn size_text(kb: u64) -> String {
    if kb >= 1024 {
        format!("{:.0} MB", kb as f64 / 1024.0)
    } else {
        format!("{} KB", kb.max(1))
    }
}

// ---------------------------------------------------------------------------------------------
// Setting up

/// uv (Astral's Python installer): on the PATH, else Lara's own copy, fetched from its GitHub releases once.
pub(crate) fn uv(say: &dyn Fn(&str)) -> Result<PathBuf, String> {
    if output(Command::new("uv").arg("--version")).is_some() {
        return Ok(PathBuf::from("uv"));
    }
    let dir = crate::settings::data_dir().join("tools").join("uv");
    let exe = dir.join(if cfg!(windows) { "uv.exe" } else { "uv" });
    if exe.is_file() {
        return Ok(exe);
    }
    say("Getting the Python installer");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (asset, zip) = if cfg!(windows) {
        ("uv-x86_64-pc-windows-msvc.zip", true)
    } else if cfg!(target_os = "macos") {
        (if cfg!(target_arch = "aarch64") { "uv-aarch64-apple-darwin.tar.gz" } else { "uv-x86_64-apple-darwin.tar.gz" }, false)
    } else {
        ("uv-x86_64-unknown-linux-gnu.tar.gz", false)
    };
    let file = dir.join(asset);
    let url = format!("https://github.com/astral-sh/uv/releases/latest/download/{asset}");
    let ok = quiet(Command::new("curl").args(["-sSL", "--fail", "--max-time", "300", "-o"]).arg(&file).arg(&url)).status().map_err(|e| e.to_string())?;
    if !ok.success() {
        return Err("Could not download the Python installer (uv). Check the internet connection.".into());
    }
    let tar = std::env::var("SystemRoot").ok().map(|r| PathBuf::from(r).join("System32").join("tar.exe")).filter(|p| cfg!(windows) && p.is_file()).unwrap_or_else(|| PathBuf::from("tar"));
    let mut c = Command::new(tar);
    c.arg(if zip { "-xf" } else { "-xzf" }).arg(&file).arg("-C").arg(&dir);
    if !zip {
        c.args(["--strip-components", "1"]);
    }
    quiet(&mut c).status().map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&file);
    exe.is_file().then_some(exe).ok_or("The Python installer (uv) could not be unpacked.".into())
}

/// Where Lara keeps its own Git, used when the computer has none.
pub(crate) fn git_dir() -> PathBuf {
    crate::settings::data_dir().join("tools").join("git").join("cmd")
}

const GIT: &str = "https://github.com/git-for-windows/git/releases/download/v2.56.1.windows.2/MinGit-2.56.1.2-64-bit.zip";

/// Git, for packages taken straight from a repository. When `asks` (a package list) names one and the computer has no
/// Git, the maker's small build is downloaded into Lara's data folder.
pub(crate) fn git_for(asks: &str, say: &dyn Fn(&str)) -> Result<(), String> {
    if !["git+", "git://", "\"github:"].iter().any(|m| asks.contains(m)) || git_dir().join("git.exe").is_file() || (crate::settings::can_try("git") && output(Command::new("git").arg("--version")).is_some()) {
        return Ok(());
    }
    if !cfg!(windows) {
        return Err(if cfg!(target_os = "macos") { "This needs Git. Open Terminal, run xcode-select --install, then press Install again." } else { "This needs Git. Install it from git-scm.com, then press Install again." }.into());
    }
    say("Getting Git");
    let home = crate::settings::data_dir().join("tools").join("git");
    std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    let file = home.join("git.zip");
    let ok = quiet(Command::new("curl").args(["-sSL", "--fail", "--max-time", "600", "-o"]).arg(&file).arg(GIT)).status().map_err(|e| e.to_string())?;
    if !ok.success() {
        return Err("Could not download Git. Check the internet connection.".into());
    }
    let tar = PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into())).join("System32").join("tar.exe");
    quiet(Command::new(tar).arg("-xf").arg(&file).arg("-C").arg(&home)).status().map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&file);
    git_dir().join("git.exe").is_file().then_some(()).ok_or("Git could not be unpacked.".into())
}

struct Log {
    file: PathBuf,
}

impl Log {
    fn run(&self, label: &str, c: &mut Command, say: &dyn Fn(&str)) -> Result<(), String> {
        say(label);
        let out = std::fs::OpenOptions::new().create(true).append(true).open(&self.file).map_err(|e| e.to_string())?;
        use std::io::Write;
        let mut head = out.try_clone().map_err(|e| e.to_string())?;
        let _ = writeln!(head, "\n== {label}");
        let status = quiet(c).stdin(Stdio::null()).stdout(out.try_clone().map_err(|e| e.to_string())?).stderr(out).status().map_err(|e| format!("{label}: could not start ({e})."))?;
        if status.success() {
            return Ok(());
        }
        let text = std::fs::read_to_string(&self.file).unwrap_or_default();
        let last = text.lines().rev().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("npm notice")).unwrap_or("").chars().take(300).collect::<String>();
        Err(format!("{label} failed: {last}"))
    }
}

pub(crate) fn path_env(extra: &[PathBuf]) -> std::ffi::OsString {
    let old = addons::path_with_programs().unwrap_or_else(|| std::env::var_os("PATH").unwrap_or_default());
    std::env::join_paths(extra.iter().cloned().chain(std::env::split_paths(&old))).unwrap_or(old)
}

fn npm(dir: &Path, args: &[&str], node_dir: &Path) -> Command {
    let mut c = Command::new(node_dir.join(if cfg!(windows) { "npm.cmd" } else { "npm" }));
    c.args(args).current_dir(dir).env("PATH", path_env(&[node_dir.to_path_buf()]));
    c
}

fn npx(dir: &Path, args: &[&str], node_dir: &Path) -> Command {
    let mut c = Command::new(node_dir.join(if cfg!(windows) { "npx.cmd" } else { "npx" }));
    c.args(args).current_dir(dir).env("PATH", path_env(&[node_dir.to_path_buf()]));
    c
}

fn venv_bin(home: &Path) -> PathBuf {
    home.join("venv").join(if cfg!(windows) { "Scripts" } else { "bin" })
}

/// Install a repository and set it up the way `inspect` described.
pub fn setup(repo: &str, licence: &str, description: &str, say: &dyn Fn(&str)) -> Result<Value, String> {
    let f = facts(repo)?;
    let kind = f["kind"].as_str().unwrap_or("reference");
    if kind == "program" {
        let r = &f["release"];
        let (owner, name) = repo.split_once('/').unwrap_or(("", repo));
        let id: String = name.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect::<String>().trim_matches('-').chars().take(50).collect();
        let entry = json!({ "id": id, "name": name, "by": owner, "description": description, "category": "From GitHub", "licence": if licence.is_empty() { "No licence given" } else { licence },
            "homepage": format!("https://github.com/{repo}"), "download": r["url"] });
        let mut rec = addons::install(&entry, say)?;
        rec["repo"] = json!(repo);
        std::fs::write(addons::dir().join(&id).join(RECORD), serde_json::to_string_pretty(&rec).unwrap_or_default()).map_err(|e| e.to_string())?;
        return Ok(rec);
    }
    let mut rec = addons::install_repo(repo, licence, description, say)?;
    if kind != "app" {
        return Ok(rec);
    }
    let id = rec["id"].as_str().unwrap_or("").to_string();
    let home = addons::dir().join(&id);
    let log = Log { file: home.join("lara-setup.log") };
    let mut app = json!({});

    let n = &f["node"];
    if !n.is_null() {
        let min = n["engine"].as_str().and_then(version_of);
        let node_dir = match node(min) {
            Some((d, _)) => d,
            None => {
                say("Installing Node.js");
                let list = addons::catalog()?;
                let entry = list["addons"].as_array().and_then(|a| a.iter().find(|x| x["id"] == "nodejs").cloned()).ok_or("This needs Node.js. Install it from nodejs.org, then press Install again.")?;
                addons::install(&entry, say)?;
                node(min).map(|(d, _)| d).ok_or("Node.js was installed but could not be started.")?
            }
        };
        let dir = home.join(n["dir"].as_str().unwrap_or(""));
        git_for(&std::fs::read_to_string(dir.join("package.json")).unwrap_or_default(), say)?;
        let r = match n["manager"].as_str() {
            Some("pnpm") => log.run("Installing its packages (pnpm)", &mut npx(&dir, &["-y", "pnpm", "install"], &node_dir), say),
            Some("yarn") => log.run("Installing its packages (yarn)", &mut npx(&dir, &["-y", "yarn", "install"], &node_dir), say),
            Some("npm-ci") => log.run("Installing its packages", &mut npm(&dir, &["ci", "--no-audit", "--no-fund"], &node_dir), say).or_else(|_| log.run("Installing its packages", &mut npm(&dir, &["install", "--no-audit", "--no-fund"], &node_dir), say)),
            _ => log.run("Installing its packages", &mut npm(&dir, &["install", "--no-audit", "--no-fund"], &node_dir), say),
        };
        r?;
        copy_env(&f, &home);
        if n["build"] == true {
            log.run("Building it", &mut npm(&dir, &["run", "build"], &node_dir), say)?;
        }
        if let Some(s) = n["start"].as_str() {
            app = json!({ "run": ["npm", "run", s], "cwd": n["dir"], "url": (n["port"].as_u64().unwrap_or(0) > 0).then(|| format!("http://localhost:{}", n["port"])), "label": format!("npm run {s}") });
        }
    }
    let p = &f["python"];
    if !p.is_null() {
        let uv = uv(say)?;
        let ver = p["requires"].as_str().unwrap_or("3.11").to_string();
        let dir = home.join(p["dir"].as_str().unwrap_or(""));
        log.run(&format!("Making a Python {ver} environment"), Command::new(&uv).args(["venv", "venv", "--python", &ver]).current_dir(&home), say)?;
        let py = venv_bin(&home).join(if cfg!(windows) { "python.exe" } else { "python" });
        let asks = dir.join(if p["how"] == "requirements" { p["reqFile"].as_str().unwrap_or("requirements.txt") } else { "pyproject.toml" });
        git_for(&std::fs::read_to_string(asks).unwrap_or_default(), say)?;
        let mut c = Command::new(&uv);
        c.args(["pip", "install", "--python"]).arg(&py).current_dir(&dir).env("PATH", path_env(&[]));
        match p["how"].as_str() {
            Some("requirements") => c.arg("-r").arg(p["reqFile"].as_str().unwrap_or("requirements.txt")),
            _ => c.args(["-e", "."]),
        };
        if p["torch"] == true && gpu().is_some() {
            c.args(["--extra-index-url", "https://download.pytorch.org/whl/cu128", "--index-strategy", "unsafe-best-match"]);
        }
        log.run("Installing its Python packages (can be a large download)", &mut c, say)?;
        copy_env(&f, &home);
        if app["run"].is_null() {
            if let Some(e) = p["entry"].as_str() {
                let run = if p["streamlit"] == true { json!(["venv:streamlit", "run", e]) } else { json!(["venv:python", e]) };
                app = json!({ "run": run, "cwd": p["dir"], "url": (p["port"].as_u64().unwrap_or(0) > 0).then(|| format!("http://localhost:{}", p["port"])),
                    "label": if p["streamlit"] == true { format!("streamlit run {e}") } else { format!("python {e}") } });
            }
        }
    }
    rec["kind"] = json!("app");
    rec["app"] = app;
    rec["starters"] = f["starters"].clone();
    std::fs::write(home.join(RECORD), serde_json::to_string_pretty(&rec).unwrap_or_default()).map_err(|e| e.to_string())?;
    Ok(rec)
}

fn copy_env(f: &Value, home: &Path) {
    if let Some(e) = f["envExample"].as_str() {
        let to = home.join(if f["node"]["framework"] == "Next.js" { ".env.local" } else { ".env" });
        if !to.exists() {
            let _ = std::fs::copy(home.join(e), to);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Running

fn running() -> &'static Mutex<HashMap<String, Child>> {
    static R: std::sync::OnceLock<Mutex<HashMap<String, Child>>> = std::sync::OnceLock::new();
    R.get_or_init(|| Mutex::new(HashMap::new()))
}

fn record(id: &str) -> Result<Value, String> {
    if !addons::valid_id(id) {
        return Err("That is not an add-on name.".into());
    }
    std::fs::read_to_string(addons::dir().join(id).join(RECORD)).ok().and_then(|t| serde_json::from_str(&t).ok()).ok_or("That app is not installed.".into())
}

/// Start an installed app (its start command, or one of its own starter files). Its output goes to lara-run.log.
pub fn start(id: &str, starter: Option<&str>) -> Result<Value, String> {
    let rec = record(id)?;
    let home = addons::dir().join(id);
    if let Some(c) = running().lock().unwrap().get_mut(id) {
        if c.try_wait().ok().flatten().is_none() {
            return status(id);
        }
    }
    let app = &rec["app"];
    let cwd = home.join(app["cwd"].as_str().unwrap_or(""));
    let node_dir = node(None).map(|(d, _)| d);
    let extra: Vec<PathBuf> = [Some(venv_bin(&home)), node_dir.clone()].into_iter().flatten().collect();
    let mut c = match starter {
        Some(s) => {
            let ok = rec["starters"].as_array().is_some_and(|a| a.iter().any(|x| x == s));
            if !ok {
                return Err("That is not one of the app's own starters.".into());
            }
            let mut c = Command::new(if !cfg!(windows) { "bash" } else if s.ends_with(".ps1") { "powershell" } else { "cmd" });
            if !cfg!(windows) {
                c.arg(home.join(s));
            } else if s.ends_with(".ps1") {
                c.args(["-ExecutionPolicy", "Bypass", "-File"]).arg(home.join(s));
            } else {
                c.arg("/C").arg(home.join(s));
            }
            c.current_dir(&home);
            c
        }
        None => {
            let run: Vec<String> = app["run"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
            let Some(first) = run.first() else { return Err("Lara did not find how to start this app. Open its folder or its page for how to run it.".into()) };
            let exe = match first.as_str() {
                "npm" => node_dir.as_ref().map(|d| d.join(if cfg!(windows) { "npm.cmd" } else { "npm" })).ok_or("Node.js is not installed.")?,
                "venv:python" => venv_bin(&home).join(if cfg!(windows) { "python.exe" } else { "python" }),
                "venv:streamlit" => venv_bin(&home).join(if cfg!(windows) { "streamlit.exe" } else { "streamlit" }),
                _ => return Err("Lara does not know how to start this app.".into()),
            };
            let mut c = Command::new(exe);
            c.args(&run[1..]).current_dir(&cwd);
            c
        }
    };
    let log = home.join("lara-run.log");
    let out = std::fs::File::create(&log).map_err(|e| e.to_string())?;
    c.env("PATH", path_env(&extra)).env("BROWSER", "none").env("PYTHONUNBUFFERED", "1").env("FORCE_COLOR", "0");
    let child = quiet(&mut c).stdin(Stdio::null()).stdout(out.try_clone().map_err(|e| e.to_string())?).stderr(out).spawn().map_err(|e| format!("The app could not start ({e})."))?;
    running().lock().unwrap().insert(id.to_string(), child);
    status(id)
}

/// The address an app printed last (http://localhost:3000, http://127.0.0.1:7860...).
fn address_in(log: &str) -> Option<String> {
    let mut found = None;
    for host in ["http://localhost:", "http://127.0.0.1:", "http://0.0.0.0:"] {
        for (i, _) in log.match_indices(host) {
            let port: String = log[i + host.len()..].chars().take_while(char::is_ascii_digit).collect();
            if !port.is_empty() {
                found = Some((i, format!("http://localhost:{port}")));
            }
        }
    }
    found.map(|(_, u)| u)
}

/// Whether the app is running, its address and whether the address answers, and the end of its output.
pub fn status(id: &str) -> Result<Value, String> {
    let rec = record(id)?;
    let alive = running().lock().unwrap().get_mut(id).is_some_and(|c| c.try_wait().ok().flatten().is_none());
    let log = std::fs::read_to_string(addons::dir().join(id).join("lara-run.log")).unwrap_or_default();
    let url = address_in(&log).or_else(|| rec["app"]["url"].as_str().map(str::to_string));
    let ready = alive
        && url.as_deref().is_some_and(|u| {
            output(Command::new("curl").args(["-s", "-o", if cfg!(windows) { "NUL" } else { "/dev/null" }, "--max-time", "2", "-w", "%{http_code}", u])).is_some_and(|code| code != "000")
        });
    let tail: Vec<&str> = log.lines().rev().filter(|l| !l.trim().is_empty()).take(12).collect();
    Ok(json!({ "running": alive, "url": url, "ready": ready, "log": tail.into_iter().rev().collect::<Vec<_>>().join("\n") }))
}

pub(crate) fn kill(c: &mut Child) {
    #[cfg(windows)]
    {
        // npm and cmd start child processes: end the whole tree.
        let _ = quiet(Command::new("taskkill").args(["/T", "/F", "/PID", &c.id().to_string()])).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    #[cfg(not(windows))]
    for pid in children(c.id()) {
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).stderr(Stdio::null()).status();
    }
    let _ = c.kill();
    let _ = c.wait();
}

/// Every program a program started, and what those started.
#[cfg(not(windows))]
fn children(pid: u32) -> Vec<u32> {
    let said = output(Command::new("pgrep").args(["-P", &pid.to_string()])).unwrap_or_default();
    said.lines().filter_map(|l| l.trim().parse().ok()).flat_map(|p| [vec![p], children(p)].concat()).collect()
}

pub fn stop(id: &str) -> Result<Value, String> {
    if let Some(mut c) = running().lock().unwrap().remove(id) {
        kill(&mut c);
    }
    Ok(json!({ "running": false }))
}

/// End every app Lara started (when Lara closes).
pub fn stop_all() {
    for (_, mut c) in running().lock().unwrap().drain() {
        kill(&mut c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readme_requirements_are_read() {
        let r = "# App\n\nIntro.\n\n## Requirements\n\n- An NVIDIA GPU. Tested on a 16 GB card.\n- [ComfyUI](https://x.y) 0.41 or newer.\n- Node.js 22.6 or newer, and `Python`.\n\n## Install\n\n- npm ci\n";
        let n = readme_needs(r);
        assert_eq!(n, vec!["An NVIDIA GPU. Tested on a 16 GB card.", "ComfyUI 0.41 or newer.", "Node.js 22.6 or newer, and Python."]);
        assert!(readme_needs("# App\n\nNo list.").is_empty());
    }

    #[test]
    fn vram_and_ports_and_addresses() {
        assert_eq!(vram_asked("Needs 12 GB VRAM, better 24GB of VRAM"), Some(24));
        assert_eq!(vram_asked("VRAM: 8GB"), Some(8));
        assert_eq!(vram_asked("64 GB of system RAM"), None);
        assert_eq!(port_in("next dev -p 3100"), Some(3100));
        assert_eq!(port_in("vite --port=4000"), Some(4000));
        assert_eq!(address_in("ready - started server on 0.0.0.0:3000, url: http://localhost:3000\n"), Some("http://localhost:3000".into()));
        assert_eq!(address_in("Running on local URL:  http://127.0.0.1:7861"), Some("http://localhost:7861".into()));
        assert_eq!(version_of(">=22.6.0"), Some((22, 6)));
        assert_eq!(plain("See [the docs](a/b.md) and **this**"), "See the docs and this");
    }

    #[test]
    fn links_name_repositories() {
        assert_eq!(addons::repo_in("https://github.com/D3voz/openjutsu.git").as_deref(), Some("D3voz/openjutsu"));
        assert_eq!(addons::repo_in("github.com/D3voz/openjutsu/tree/main").as_deref(), Some("D3voz/openjutsu"));
        assert_eq!(addons::repo_in("D3voz/openjutsu").as_deref(), Some("D3voz/openjutsu"));
        assert_eq!(addons::repo_in("openjutsu"), None);
        assert_eq!(addons::repo_in("motion graphics"), None);
    }

    /// Reads a real repository from GitHub (network).
    #[test]
    #[ignore]
    fn live_inspect() {
        let found = probe("D3voz/openjutsu");
        assert!(found.iter().any(|(p, _)| p == "package.json") && found.iter().any(|(p, _)| p == ".env.example"), "{found:?}");
        let v = inspect("D3voz/openjutsu").unwrap();
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
        assert_eq!(v["kind"], "app");
        assert_eq!(v["framework"], "Next.js");
        assert!(v["readmeNeeds"].as_array().unwrap().len() >= 2);
        for r in std::env::var("LARA_INSPECT").unwrap_or_default().split(',').filter(|r| !r.is_empty()) {
            let v = inspect(r).unwrap();
            println!("{r}: kind {} start {} steps {} needs {}", v["kind"], v["start"], v["steps"], v["needs"]);
        }
    }

    /// Sets up, starts, checks and stops a real repository (network, a few minutes). Point LARA_DATA_DIR at a scratch
    /// folder; LARA_SETUP_REPO picks the repository.
    #[test]
    #[ignore]
    fn live_setup_and_run() {
        let repo = std::env::var("LARA_SETUP_REPO").unwrap_or_else(|_| "streamlit/streamlit-example".into());
        let say = |s: &str| println!(".. {s}");
        let rec = setup(&repo, "", "", &say).unwrap_or_else(|e| panic!("{e}"));
        println!("{}", serde_json::to_string_pretty(&rec).unwrap());
        let id = rec["id"].as_str().unwrap().to_string();
        start(&id, None).unwrap();
        let mut ready = false;
        for _ in 0..90 {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let s = status(&id).unwrap();
            if s["ready"] == true {
                println!("ready at {}", s["url"]);
                ready = true;
                break;
            }
            if s["running"] == false {
                panic!("stopped: {}", s["log"]);
            }
        }
        let last = status(&id).unwrap();
        stop(&id).unwrap();
        assert!(ready, "not ready: {}", last["log"]);
        assert_eq!(status(&id).unwrap()["running"], false);
    }
}
