//! Lara's link downloader: yt-dlp, set up so YouTube and the other sites let it through as far as an honest
//! client can. In order:
//! - yt-dlp is kept up to date (sites change; a stale copy is the most common reason a link stops working),
//!   with its challenge solver (`yt-dlp[default]`).
//! - It runs with Lara's own Node.js as its JavaScript runtime, so YouTube's player checks are answered and the
//!   full set of player clients is used.
//! - When YouTube still asks it to "confirm you're not a bot", Lara updates yt-dlp at once and retries, then tries
//!   other player clients, then uses the person's own YouTube sign-in made in Lara's browser window (cookies kept
//!   in Lara's private folder on this computer, never sent anywhere but YouTube).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

fn quiet(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// The person's YouTube sign-in, saved from Lara's browser window (Netscape cookie file, as yt-dlp reads it).
pub fn cookie_file() -> PathBuf {
    crate::settings::data_dir().join("private").join("youtube-cookies.txt")
}

/// True when the person has signed in to YouTube in Lara.
pub fn signed_in() -> bool {
    std::fs::read_to_string(cookie_file()).map(|t| has_login(&t)).unwrap_or(false)
}

fn has_login(netscape: &str) -> bool {
    netscape.lines().any(|l| {
        let f: Vec<&str> = l.trim_start_matches("#HttpOnly_").split('\t').collect();
        f.len() == 7 && f[0].ends_with("youtube.com") && matches!(f[5], "SAPISID" | "__Secure-3PAPISID" | "LOGIN_INFO" | "__Secure-1PSID")
    })
}

/// One cookie from the browser window.
pub struct Cookie {
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    /// Unix seconds; 0 for a session cookie.
    pub expires: i64,
    pub name: String,
    pub value: String,
}

/// Saves the YouTube and Google cookies (only those) for yt-dlp. Answers whether a sign-in is among them.
pub fn save_cookies(all: &[Cookie]) -> Result<bool, String> {
    let keep = |d: &str| {
        let d = d.trim_start_matches('.');
        d == "youtube.com" || d.ends_with(".youtube.com") || d == "google.com" || d.ends_with(".google.com")
    };
    let mut text = String::from("# Netscape HTTP Cookie File\n# Lara: the person's YouTube sign-in, for downloads only.\n");
    let far = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs() as i64 + 30 * 86_400).unwrap_or(0);
    for c in all.iter().filter(|c| keep(&c.domain) && !c.name.is_empty() && !c.value.contains(['\t', '\n'])) {
        let domain = if c.domain.starts_with('.') { c.domain.clone() } else { format!(".{}", c.domain) };
        let path = if c.path.is_empty() { "/" } else { &c.path };
        let expires = if c.expires > 0 { c.expires } else { far };
        text.push_str(&format!("{}{domain}\tTRUE\t{path}\t{}\t{expires}\t{}\t{}\n", if c.http_only { "#HttpOnly_" } else { "" }, if c.secure { "TRUE" } else { "FALSE" }, c.name, c.value));
    }
    let login = has_login(&text);
    let file = cookie_file();
    if !login {
        return Ok(false);
    }
    std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&file, text).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Forgets the YouTube sign-in.
pub fn sign_out() {
    let _ = std::fs::remove_file(cookie_file());
}

/// The Node.js Lara runs on (installed with it), else an add-on's, else the system's.
fn node() -> Option<PathBuf> {
    let name = if cfg!(windows) { "node.exe" } else { "node" };
    let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("node").join(name)));
    if let Some(p) = beside.filter(|p| p.is_file()) {
        return Some(p);
    }
    if let Some(p) = crate::addons::find_program("node") {
        return Some(p);
    }
    let ok = quiet(&mut Command::new("node")).arg("--version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    ok.ok().filter(|s| s.success()).map(|_| PathBuf::from("node"))
}

fn version(exe: &Path) -> String {
    quiet(&mut Command::new(exe)).arg("--version").stdin(Stdio::null()).stderr(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

/// `--js-runtimes` came with yt-dlp 2025.11.
fn knows_js_runtimes(v: &str) -> bool {
    v.as_bytes().first().map(u8::is_ascii_digit).unwrap_or(false) && v >= "2025.11"
}

/// Updates yt-dlp (with its challenge solver) when it was last updated over `max_age` ago. Its own Python
/// environment is updated with pip; a standalone yt-dlp updates itself.
fn update(exe: &Path, max_age: Duration) -> bool {
    let stamp = crate::settings::data_dir().join("tools").join("yt-dlp-updated");
    let fresh = std::fs::metadata(&stamp).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map(|a| a < max_age).unwrap_or(false);
    if fresh {
        return false;
    }
    let _ = std::fs::create_dir_all(stamp.parent().unwrap());
    let _ = std::fs::write(&stamp, "");
    let python = exe.parent().map(|d| d.join(if cfg!(windows) { "python.exe" } else { "python" })).filter(|p| p.is_file());
    let status = match python {
        Some(py) => quiet(&mut Command::new(py)).args(["-m", "pip", "install", "-q", "-U", "yt-dlp[default]"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status(),
        None => quiet(&mut Command::new(exe)).args(["-U"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status(),
    };
    status.map(|s| s.success()).unwrap_or(false)
}

/// True when a site refused because it took Lara for a robot or wants a sign-in.
fn blocked(stderr: &str) -> bool {
    let s = stderr.to_lowercase();
    ["not a bot", "sign in to confirm", "http error 403", "po token", "try again later", "login required", "use --cookies", "requested format is not available"].iter().any(|k| s.contains(k))
}

fn last_line(stderr: &str) -> String {
    stderr.lines().rev().find(|l| l.contains("ERROR")).or(stderr.lines().last()).unwrap_or("no reason given").trim().chars().take(300).collect()
}

/// Runs yt-dlp on `url` with `args`, getting past YouTube's checks as far as Lara can. Answers its standard
/// output (JSON for `-J`), or a plain explanation.
pub fn run(args: &[String], url: &str) -> Result<Vec<u8>, String> {
    let exe = crate::clips::ytdlp().ok_or("Lara needs its video downloader to open links (account menu, Add-ons, yt-dlp). A video file on this computer works without it.")?;
    static RUNTIME: OnceLock<Vec<String>> = OnceLock::new();
    // Every few days, before the first download, so a stale copy is not the reason a link fails.
    update(&exe, Duration::from_secs(3 * 86_400));
    let runtime = RUNTIME.get_or_init(|| match node() {
        Some(n) if knows_js_runtimes(&version(&exe)) => vec!["--js-runtimes".into(), format!("node:{}", n.display())],
        _ => vec![],
    });
    let attempt = |extra: &[String]| -> Result<Vec<u8>, String> {
        let o = quiet(&mut Command::new(&exe)).args(runtime).args(extra).args(args).arg(url).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).output().map_err(|e| e.to_string())?;
        if std::env::var_os("LARA_DEBUG_DOWNLOAD").is_some() {
            eprintln!("yt-dlp {runtime:?} {extra:?}: {}", if o.status.success() { "ok".into() } else { last_line(&String::from_utf8_lossy(&o.stderr)) });
        }
        if o.status.success() {
            Ok(o.stdout)
        } else {
            Err(String::from_utf8_lossy(&o.stderr).to_string())
        }
    };
    // The player client that last got past YouTube's check is tried first.
    let remembered = crate::settings::data_dir().join("tools").join("yt-dlp-client");
    let first: Vec<String> = std::fs::read_to_string(&remembered).ok().filter(|c| !c.trim().is_empty()).map(|c| vec!["--extractor-args".into(), format!("youtube:player_client={}", c.trim())]).unwrap_or_default();
    let mut why = match attempt(&first) {
        Ok(out) => return Ok(out),
        Err(e) => e,
    };
    if !first.is_empty() && blocked(&why) {
        let _ = std::fs::remove_file(&remembered);
        match attempt(&[]) {
            Ok(out) => return Ok(out),
            Err(e) => why = e,
        }
    }
    let mut refused = blocked(&why);
    if refused {
        // A newer yt-dlp is the usual answer; then other YouTube player clients one at a time (a list fails on
        // its first refusal); then the person's own sign-in.
        let mut tries: Vec<Vec<String>> = vec![];
        if update(&exe, Duration::from_secs(3600)) {
            tries.push(vec![]);
        }
        for client in ["mweb", "web_embedded", "tv_simply", "web_safari"] {
            tries.push(vec!["--extractor-args".into(), format!("youtube:player_client={client}")]);
        }
        if signed_in() {
            tries.push(vec!["--cookies".into(), cookie_file().display().to_string()]);
        }
        for extra in tries {
            match attempt(&extra) {
                Ok(out) => {
                    if let Some(client) = extra.get(1).and_then(|a| a.strip_prefix("youtube:player_client=")) {
                        let _ = std::fs::write(&remembered, client);
                    }
                    return Ok(out);
                }
                Err(e) => {
                    refused |= blocked(&e);
                    why = e;
                }
            }
        }
    }
    if refused {
        return Err(if signed_in() {
            "YouTube blocked the download, even with the YouTube sign-in. Wait a few minutes and try again, or save the video on the computer and add the file instead.".into()
        } else {
            "YouTube blocked the download. Sign in to YouTube in Lara (account menu, \"Sign in to YouTube for downloads\") and try again, or save the video on the computer and add the file instead.".into()
        });
    }
    Err(format!("Lara could not download the video: {}", last_line(&why)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot_checks_are_told_apart_from_other_failures() {
        assert!(blocked("ERROR: [youtube] jNQXAC9IVRw: Sign in to confirm you’re not a bot. Use --cookies-from-browser or --cookies"));
        assert!(blocked("ERROR: unable to download video data: HTTP Error 403: Forbidden"));
        assert!(!blocked("ERROR: [generic] Unable to download webpage: The handle is invalid"));
        assert!(!blocked("ERROR: Video unavailable. This video has been removed by the uploader"));
    }

    #[test]
    fn js_runtimes_flag_only_for_new_enough_ytdlp() {
        assert!(knows_js_runtimes("2026.10.26"));
        assert!(knows_js_runtimes("2025.11.12"));
        assert!(!knows_js_runtimes("2025.10.22"));
        assert!(!knows_js_runtimes(""));
    }

    #[test]
    fn only_youtube_and_google_cookies_are_saved_and_only_with_a_sign_in() {
        let _g = crate::settings::TEST_DIRS.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("lara-cookies-{}", std::process::id()));
        std::env::set_var("LARA_DATA_DIR", &dir);
        let c = |d: &str, n: &str| Cookie { domain: d.into(), path: "/".into(), secure: true, http_only: n == "SID", expires: 0, name: n.into(), value: "v".into() };
        assert!(!save_cookies(&[c(".youtube.com", "PREF")]).unwrap());
        assert!(!signed_in());
        assert!(save_cookies(&[c(".youtube.com", "SAPISID"), c(".google.com", "SID"), c(".example.com", "secret"), c("www.youtube.com", "PREF")]).unwrap());
        let t = std::fs::read_to_string(cookie_file()).unwrap();
        assert!(t.starts_with("# Netscape HTTP Cookie File"));
        assert!(t.contains(".youtube.com\tTRUE\t/\tTRUE\t") && t.contains("#HttpOnly_.google.com") && t.contains(".www.youtube.com"));
        assert!(!t.contains("example.com"));
        assert!(signed_in());
        sign_out();
        assert!(!signed_in());
        std::env::remove_var("LARA_DATA_DIR");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Real download from YouTube (network; updates Lara's yt-dlp first): cargo test live_youtube -- --ignored
    #[test]
    #[ignore]
    fn live_youtube_download() {
        let _g = crate::settings::TEST_DIRS.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("lara-yt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("v.%(ext)s").display().to_string();
        let t = std::time::Instant::now();
        let r = run(&["--no-warnings".into(), "-f".into(), "bv*[height<=360]+ba/b".into(), "--merge-output-format".into(), "mp4".into(), "-o".into(), out], "https://www.youtube.com/watch?v=jNQXAC9IVRw");
        let files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| (e.file_name(), e.metadata().unwrap().len())).collect();
        eprintln!("{:?} in {:?}: {files:?}", r.as_ref().map(|_| "ok"), t.elapsed());
        let _ = std::fs::remove_dir_all(&dir);
        r.unwrap();
        assert!(files.iter().any(|(n, len)| n.to_string_lossy().ends_with(".mp4") && *len > 100_000));
    }
}
