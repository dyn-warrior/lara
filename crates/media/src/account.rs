//! Lara accounts: sign in or sign up on Lara's website (in the person's own browser), the wallet and what it was
//! spent on, and "continue without an account" (the free version, run on the person's own keys).
//! Lara never sees a password: the website hands it a one-time code, which it trades for a session of its own.
//!
//! The account service is Supabase (Auth + its REST API over Postgres). Its
//! address and public "anon" key come from `lara-service.json` (beside lara.exe, or in Lara's data folder) or from
//! LARA_SUPABASE_URL / LARA_SUPABASE_ANON_KEY / LARA_WEBSITE; when a copy has only the website's address, the website
//! gives the rest at sign-in (kept with the session). Nothing secret is in the program: the anon key is public
//! by design, and every table is guarded by row-level security so a person only ever reads their own rows.
//! Money never moves from here: top-ups happen on the website, and the wallet is changed only by the server.
//!
//! The session (tokens) is kept in `<data>/account.json`.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// What the account service is: where it lives and the website for top-ups, account pages and legal pages.
#[derive(Clone, Debug, Default)]
pub struct Service {
    pub url: String,
    pub anon: String,
    pub website: String,
    /// The public key the website's add-on list is signed with (hex).
    pub catalog_key: String,
}

pub fn service() -> Option<Service> {
    let mut s = settings_file();
    if s.url.is_empty() || s.anon.is_empty() {
        let kept = &load()["service"];
        s.url = kept["url"].as_str().unwrap_or("").trim_end_matches('/').to_string();
        s.anon = kept["anon"].as_str().unwrap_or("").to_string();
    }
    (!s.url.is_empty() && !s.anon.is_empty()).then_some(s)
}

/// Lara's website (empty when this copy has none set up).
pub fn website() -> String {
    settings_file().website
}

/// What the settings say, even when sign-in is not set up yet (the website links work on their own).
fn settings_file() -> Service {
    let env = |k: &str| std::env::var(k).ok().map(|v| v.trim().trim_end_matches('/').to_string()).filter(|v| !v.is_empty());
    let mut s = Service::default();
    let mut files: Vec<PathBuf> = vec![crate::settings::data_dir().join("lara-service.json")];
    if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())) {
        files.push(d.join("lara-service.json"));
    }
    for f in files {
        if let Some(v) = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok()) {
            let g = |k: &str| v[k].as_str().map(|x| x.trim().trim_end_matches('/').to_string()).unwrap_or_default();
            s = Service { url: g("supabaseUrl"), anon: g("supabaseAnonKey"), website: g("website"), catalog_key: g("catalogKey") };
            break;
        }
    }
    if let Some(u) = env("LARA_SUPABASE_URL") { s.url = u; }
    if let Some(k) = env("LARA_SUPABASE_ANON_KEY") { s.anon = k; }
    if let Some(w) = env("LARA_WEBSITE") { s.website = w; }
    if let Some(k) = env("LARA_CATALOG_KEY") { s.catalog_key = k; }
    s
}

/// Where the add-on list comes from: (website, the list's public key in hex).
pub fn catalog_source() -> (String, String) {
    let s = settings_file();
    (s.website, s.catalog_key)
}

/// The signed-in person's access token, if there is one.
pub fn token() -> Option<String> {
    access().ok().flatten().map(|(_, t)| t)
}

fn file() -> PathBuf {
    crate::settings::data_dir().join("account.json")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn load() -> Value {
    std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(json!({}))
}

fn store(v: &Value) -> Result<(), String> {
    let f = file();
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&f, serde_json::to_string_pretty(v).unwrap_or_default()).map_err(|e| format!("Lara could not save your sign-in ({e})."))
}

/// One HTTP call through curl (headers and body go through standard input, never the command line).
fn http(method: &str, url: &str, token: Option<&str>, anon: &str, body: Option<&Value>) -> Result<(u16, Value), String> {
    call(method, url, &[format!("apikey: {anon}"), format!("Authorization: Bearer {}", token.unwrap_or(anon))], body)
}

fn call(method: &str, url: &str, headers: &[String], body: Option<&Value>) -> Result<(u16, Value), String> {
    let mut c = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    c.args(["-sS", "--max-time", "30", "-X", method, "-A", "Lara video editor", "-w", "\n%{http_code}", "-K", "-", url]);
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let mut child = c.spawn().map_err(|e| format!("Lara could not start curl ({e})."))?;
    {
        let mut i = child.stdin.take().ok_or("curl did not start")?;
        let clean = |s: &str| s.replace(['"', '\r', '\n', '\\'], "");
        for h in headers {
            let _ = writeln!(i, "header = \"{}\"", clean(h));
        }
        let _ = writeln!(i, "header = \"Content-Type: application/json\"");
        if let Some(b) = body {
            let text = b.to_string().replace('\\', "\\\\").replace('"', "\\\"");
            let _ = writeln!(i, "data = \"{text}\"");
        }
    }
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err("Lara could not reach the account service. Check your internet connection and try again.".into());
    }
    let out = String::from_utf8_lossy(&o.stdout);
    let (text, code) = out.rsplit_once('\n').unwrap_or(("", &out));
    let code: u16 = code.trim().parse().unwrap_or(0);
    let v = serde_json::from_str(text.trim()).unwrap_or(Value::Null);
    Ok((code, v))
}

/// The service's message for a failure, in plainer words for the known cases.
fn failure(v: &Value, code: u16) -> String {
    let msg = ["msg", "error_description", "message", "error"].iter().find_map(|k| v[*k].as_str()).unwrap_or("").to_string();
    if code == 429 {
        "Too many tries. Wait a minute and try again.".into()
    } else if msg.is_empty() {
        format!("The account service said no (HTTP {code}).")
    } else {
        msg
    }
}

fn need() -> Result<Service, String> {
    service().ok_or_else(|| "Sign in again.".to_string())
}

/// Keep a session answer from Supabase (access token, refresh token, user).
fn keep_session(v: &Value, svc: &Service) -> Result<Value, String> {
    let access = v["access_token"].as_str().ok_or("The account service did not send a session.")?;
    let exp = v["expires_at"].as_u64().unwrap_or_else(|| now() + v["expires_in"].as_u64().unwrap_or(3600));
    let user = &v["user"];
    let s = json!({
        "mode": "account",
        "access": access,
        "refresh": v["refresh_token"],
        "expires": exp,
        "service": { "url": svc.url, "anon": svc.anon },
        "user": { "id": user["id"], "email": user["email"], "meta": user["user_metadata"], "created": user["created_at"] },
    });
    store(&s)?;
    Ok(s)
}

/// A fresh access token, refreshing it when it is about to run out. None when signed out.
fn access() -> Result<Option<(Service, String)>, String> {
    let s = load();
    if s["mode"] != "account" {
        return Ok(None);
    }
    let svc = need()?;
    let tok = s["access"].as_str().unwrap_or("").to_string();
    if s["expires"].as_u64().unwrap_or(0) > now() + 60 {
        return Ok(Some((svc, tok)));
    }
    let refresh = s["refresh"].as_str().unwrap_or("");
    let (code, v) = http("POST", &format!("{}/auth/v1/token?grant_type=refresh_token", svc.url), None, &svc.anon, Some(&json!({ "refresh_token": refresh })))?;
    if code != 200 {
        // The session ended (signed out elsewhere, or the password changed): back to the start screen.
        let _ = store(&json!({}));
        return Err("Your sign-in has ended. Sign in again.".into());
    }
    let s = keep_session(&v, &svc)?;
    Ok(Some((svc, s["access"].as_str().unwrap_or("").to_string())))
}

/// What the window shows: has the person chosen yet, are they signed in, and who they are.
pub fn state() -> Value {
    let s = load();
    let site = settings_file();
    let links = Some(&site).filter(|s| !s.website.is_empty()).map(|s| json!({
        "topUp": format!("{}/topup", s.website), "manage": format!("{}/account", s.website),
        "terms": format!("{}/terms", s.website), "privacy": format!("{}/privacy", s.website), "help": format!("{}/help", s.website),
    }));
    let user = if s["mode"] == "account" {
        let m = &s["user"]["meta"];
        json!({ "id": s["user"]["id"], "email": s["user"]["email"], "name": m["full_name"], "country": m["country"], "useCase": m["use_case"], "marketing": m["marketing"], "created": s["user"]["created"] })
    } else {
        Value::Null
    };
    json!({
        "mode": s["mode"].as_str().unwrap_or(""),   // "" = not chosen yet (show the welcome screen), "guest", "account"
        "user": user,
        "serviceReady": !site.website.is_empty(),
        "links": links,
    })
}

pub fn continue_as_guest() -> Result<Value, String> {
    store(&json!({ "mode": "guest" }))?;
    Ok(state())
}

/// Back to the welcome screen, ending this session on the server too (only this one: the website stays signed in).
pub fn sign_out() -> Result<Value, String> {
    if let Ok(Some((svc, tok))) = access() {
        let _ = http("POST", &format!("{}/auth/v1/logout?scope=local", svc.url), Some(&tok), &svc.anon, None);
    }
    store(&json!({}))?;
    Ok(state())
}

/// Email a password reset link.
pub fn reset_password(email: &str) -> Result<String, String> {
    let svc = need()?;
    let back = if svc.website.is_empty() { String::new() } else { format!("?redirect_to={}", enc(&format!("{}/auth/reset", svc.website))) };
    let (code, v) = http("POST", &format!("{}/auth/v1/recover{back}", svc.url), None, &svc.anon, Some(&json!({ "email": email.trim() })))?;
    if !(200..300).contains(&code) {
        return Err(failure(&v, code));
    }
    Ok(format!("If there is an account for {}, a link to set a new password is on its way.", email.trim()))
}

/// Change profile details (name, country, what they make, product news).
pub fn update_profile(p: &Value) -> Result<Value, String> {
    let (svc, tok) = access()?.ok_or("Sign in first.")?;
    let mut data = serde_json::Map::new();
    for (k, key) in [("name", "full_name"), ("country", "country"), ("useCase", "use_case")] {
        if let Some(x) = p[k].as_str() {
            data.insert(key.into(), json!(x.trim()));
        }
    }
    if let Some(b) = p["marketing"].as_bool() {
        data.insert("marketing".into(), json!(b));
    }
    if data.get("full_name").and_then(Value::as_str) == Some("") {
        return Err("Your name cannot be empty.".into());
    }
    let (code, v) = http("PUT", &format!("{}/auth/v1/user", svc.url), Some(&tok), &svc.anon, Some(&json!({ "data": data })))?;
    if code != 200 {
        return Err(failure(&v, code));
    }
    let mut s = load();
    s["user"]["meta"] = v["user_metadata"].clone();
    store(&s)?;
    Ok(state())
}

/// The wallet: balance, this month's spending split into AI editing and AI generation, and the latest activity.
pub fn wallet() -> Result<Value, String> {
    let (svc, tok) = access()?.ok_or("Sign in to see your wallet.")?;
    let (code, w) = http("GET", &format!("{}/rest/v1/wallets?select=balance_cents,currency", svc.url), Some(&tok), &svc.anon, None)?;
    if code != 200 {
        return Err(failure(&w, code));
    }
    let month = month_start();
    let (code, u) = http("GET", &format!("{}/rest/v1/usage?select=kind,description,cost_cents,currency,created_at&created_at=gte.{month}&order=created_at.desc&limit=500", svc.url), Some(&tok), &svc.anon, None)?;
    if code != 200 {
        return Err(failure(&u, code));
    }
    let rows = u.as_array().cloned().unwrap_or_default();
    let w0 = w.as_array().and_then(|a| a.first()).cloned().unwrap_or(json!({}));
    let currency = w0["currency"].as_str().unwrap_or("USD");
    let sum = |kind: &str| rows.iter().filter(|r| r["kind"] == kind && r["currency"] == currency).map(|r| r["cost_cents"].as_i64().unwrap_or(0)).sum::<i64>();
    Ok(json!({
        "balanceCents": w0["balance_cents"].as_i64().unwrap_or(0),
        "currency": currency,
        "month": { "editingCents": sum("ai_editing"), "generationCents": sum("ai_generation") },
        "recent": rows.iter().take(20).cloned().collect::<Vec<_>>(),
    }))
}

/// Set the wallet to US dollars or Indian rupees (only while it is empty), and read it again.
pub fn set_currency(currency: &str) -> Result<Value, String> {
    let (svc, tok) = access()?.ok_or("Sign in first.")?;
    let (code, v) = http("POST", &format!("{}/rest/v1/rpc/lara_set_currency", svc.url), Some(&tok), &svc.anon, Some(&json!({ "p_currency": currency })))?;
    if !(200..300).contains(&code) {
        return Err(if v.to_string().contains("wallet_not_empty") { "You can change currency when the balance is zero.".into() } else { failure(&v, code) });
    }
    wallet()
}

/// The first day of this month (UTC), as an ISO date.
fn month_start() -> String {
    let days = (now() / 86_400) as i64;
    // Civil-from-days (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-01")
}

fn b64url(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for ch in bytes.chunks(3) {
        let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
        for i in 0..=ch.len() {
            out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// Which sign-in is waiting for the browser (a new one, or Cancel, ends the one before) and the page it opened.
static ATTEMPT: AtomicU64 = AtomicU64::new(0);
static PAGE: Mutex<String> = Mutex::new(String::new());

/// How long the browser part may take: long enough to make an account and open the confirmation email.
const SIGN_IN_LIMIT: u64 = 20 * 60;

pub fn cancel_sign_in() {
    ATTEMPT.fetch_add(1, Ordering::SeqCst);
}

/// Open the waiting sign-in page again (the tab was closed).
pub fn reopen_sign_in() -> Result<(), String> {
    let url = PAGE.lock().map(|p| p.clone()).unwrap_or_default();
    open_browser(&url)
}

fn random() -> Result<String, String> {
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).map_err(|e| e.to_string())?;
    Ok(b64url(&raw))
}

/// Sign in (or make an account) on Lara's website in the person's own browser. Lara listens on 127.0.0.1 for the
/// browser to come back with a one-time code, then trades it for a session (PKCE: the code is useless without the
/// verifier, which never leaves Lara). Waits until it is done, cancelled or too late.
pub fn sign_in(signup: bool) -> Result<Value, String> {
    use sha2::{Digest, Sha256};
    let mine = ATTEMPT.fetch_add(1, Ordering::SeqCst) + 1;
    let site = website();
    if site.is_empty() {
        return Err("Accounts are not open yet.".into());
    }
    let api = format!("{site}/api/app/token");
    let (code, v) = call("GET", &api, &[], None)?;
    if code != 200 || v["ready"] != true {
        return Err("Accounts are not open yet.".into());
    }
    let (verifier, state) = (random()?, random()?);
    let challenge = b64url(&Sha256::digest(verifier.as_bytes()));
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let url = format!("{site}/connect?port={port}&challenge={challenge}&state={state}{}", if signup { "&mode=signup" } else { "" });
    if let Ok(mut p) = PAGE.lock() {
        *p = url.clone();
    }
    open_browser(&url)?;
    let until = now() + SIGN_IN_LIMIT;
    loop {
        if ATTEMPT.load(Ordering::SeqCst) != mine {
            return Err("cancelled".into());
        }
        if now() > until {
            return Err("Sign-in timed out. Try again.".into());
        }
        let mut sock = match listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(150));
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        let _ = sock.set_nonblocking(false);
        // Browsers open spare connections and send nothing on them: do not wait on those.
        let _ = sock.set_read_timeout(Some(std::time::Duration::from_secs(2)));
        let mut reader = BufReader::new(sock.try_clone().map_err(|e| e.to_string())?).take(16 * 1024);
        let mut line = String::new();
        let _ = reader.read_line(&mut line);
        // Read the rest of the request, so closing the connection does not cut the answer off.
        let mut rest = String::new();
        while reader.read_line(&mut rest).is_ok_and(|n| n > 2) {
            rest.clear();
        }
        let Some(code) = callback_code(&line, &state) else {
            let _ = sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        };
        let done = trade(&site, &api, &code, &verifier, mine);
        let to = format!("{site}/connect?{}=1", if done.is_ok() { "done" } else { "failed" });
        let _ = sock.write_all(format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
        return done;
    }
}

/// The one-time code in the browser's request, when it carries this sign-in's own state.
fn callback_code(line: &str, state: &str) -> Option<String> {
    let q = line.split_whitespace().nth(1)?.strip_prefix("/callback?")?;
    let get = |k: &str| q.split('&').find_map(|kv| kv.split_once('=').filter(|(a, _)| *a == k).map(|(_, b)| dec(b)));
    (get("state")? == state).then(|| get("code")).flatten()
}

fn trade(site: &str, api: &str, code: &str, verifier: &str, mine: u64) -> Result<Value, String> {
    let (status, v) = call("POST", api, &[format!("Origin: {site}")], Some(&json!({ "code": code, "verifier": verifier })))?;
    if status != 200 {
        return Err(failure(&v, status));
    }
    if ATTEMPT.load(Ordering::SeqCst) != mine {
        return Err("cancelled".into());
    }
    let g = |k: &str| v["service"][k].as_str().unwrap_or("").trim_end_matches('/').to_string();
    let svc = Service { url: g("url"), anon: g("anon"), ..Default::default() };
    keep_session(&v["session"], &svc)?;
    Ok(state())
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn dec(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(x) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(x);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Open a web page in the person's default browser.
pub fn open_browser(url: &str) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("That is not a web address.".into());
    }
    // BROWSER (as on Linux) picks another program to open pages with.
    let r = if let Some(b) = std::env::var_os("BROWSER").filter(|b| !b.is_empty()) {
        Command::new(b).arg(url).spawn()
    } else if cfg!(windows) {
        Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn()
    } else if cfg!(target_os = "macos") {
        Command::new("open").arg(url).spawn()
    } else {
        Command::new("xdg-open").arg(url).spawn()
    };
    r.map(|_| ()).map_err(|e| format!("Lara could not open your browser ({e})."))
}

/// Open one of the account pages on Lara's website (top up, manage, terms, privacy, help).
pub fn open_page(which: &str) -> Result<(), String> {
    let st = state();
    let url = st["links"][which].as_str().ok_or("Lara's website is not set up in this copy of Lara yet.")?;
    open_browser(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(b64url(b"hello"), "aGVsbG8");
        assert_eq!(b64url(&[0xfb, 0xff]), "-_8");
        assert_eq!(dec("a%20b+c%2F"), "a b c/");
        assert_eq!(enc("http://127.0.0.1:5/callback"), "http%3A%2F%2F127.0.0.1%3A5%2Fcallback");
        assert_eq!(callback_code("GET /callback?code=ab%2Dc&state=s1 HTTP/1.1", "s1").as_deref(), Some("ab-c"));
        assert_eq!(callback_code("GET /callback?code=abc&state=other HTTP/1.1", "s1"), None);
        assert_eq!(callback_code("GET /favicon.ico HTTP/1.1", "s1"), None);
        let m = month_start();
        assert!(m.ends_with("-01") && m.len() == 10, "{m}");
    }
}
