//! The studio around the editor: the home screen's recent projects, the style library, the media browser and its
//! web window, the prompt enhancer, GPU machines and ComfyUI workflows.

use crate::{Engine, Shared};
use lara_media::{aiboard, browse, comfy, styles};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager};

fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> impl std::future::Future<Output = Result<T, String>> {
    async move { tauri::async_runtime::spawn_blocking(f).await.map_err(|x| x.to_string()) }
}

// ---- recent projects (the home screen) ----

fn recent_file() -> PathBuf {
    lara_media::settings::data_dir().join("recent.json")
}

fn recent_list() -> Vec<Value> {
    std::fs::read_to_string(recent_file()).ok().and_then(|t| serde_json::from_str::<Vec<Value>>(&t).ok()).unwrap_or_default()
}

fn thumb_of(path: &str) -> PathBuf {
    let mut h: u64 = 1469598103934665603;
    for b in path.to_lowercase().bytes() {
        h = (h ^ b as u64).wrapping_mul(1099511628211);
    }
    lara_media::settings::data_dir().join("recent").join(format!("{h:016x}.jpg"))
}

/// Note a project that was opened or saved, with a picture from a third of the way in.
pub fn remember(e: &Arc<Engine>) {
    let (path, name, dur, w, h) = {
        let s = e.session.lock().unwrap();
        match &s.path {
            Some(p) => (p.clone(), s.project.name.clone(), s.project.seq.duration(), s.project.seq.width, s.project.seq.height),
            None => return,
        }
    };
    let mut list: Vec<Value> = recent_list().into_iter().filter(|r| r["path"].as_str().map_or(false, |p| !p.eq_ignore_ascii_case(&path))).collect();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    list.insert(0, json!({ "path": path, "name": name, "opened": now, "seconds": lara_core::time::to_secs(dur), "width": w, "height": h }));
    list.truncate(30);
    let _ = std::fs::create_dir_all(lara_media::settings::data_dir());
    let _ = std::fs::write(recent_file(), serde_json::to_string_pretty(&list).unwrap());
    if dur > 0 {
        let mut f = e.frame(dur / 3);
        if f.len() > 8 {
            f.drain(..8);
            let t = thumb_of(&path);
            let _ = std::fs::create_dir_all(t.parent().unwrap());
            let _ = std::fs::write(t, f);
        }
    }
}

#[tauri::command]
pub async fn recent_projects() -> Result<Value, String> {
    let list: Vec<Value> = recent_list()
        .into_iter()
        .filter(|r| r["path"].as_str().map_or(false, |p| Path::new(p).is_file()))
        .map(|mut r| {
            let t = thumb_of(r["path"].as_str().unwrap_or(""));
            if let Ok(b) = std::fs::read(&t) {
                r["thumb"] = json!(format!("data:image/jpeg;base64,{}", lara_media::ai::base64(&b)));
            }
            r
        })
        .collect();
    Ok(json!(list))
}

#[tauri::command]
pub async fn forget_recent(path: String) -> Result<(), String> {
    let list: Vec<Value> = recent_list().into_iter().filter(|r| r["path"].as_str() != Some(path.as_str())).collect();
    std::fs::write(recent_file(), serde_json::to_string_pretty(&list).unwrap()).map_err(|e| e.to_string())
}

// ---- the style library ----

#[tauri::command]
pub async fn styles_list(query: Option<String>, category: Option<String>) -> Result<Value, String> {
    let found = blocking(move || styles::search(query.as_deref().unwrap_or(""), category.as_deref().unwrap_or(""))).await?;
    let mut cats: Vec<String> = styles::CATEGORIES.iter().map(|c| c.to_string()).collect();
    for v in styles::all() {
        if let Some(c) = v["category"].as_str() {
            if !cats.iter().any(|x| x.eq_ignore_ascii_case(c)) {
                cats.push(c.to_string());
            }
        }
    }
    let counts: Value = json!(styles::all().iter().fold(std::collections::BTreeMap::<String, usize>::new(), |mut m, v| { *m.entry(v["category"].as_str().unwrap_or("Other").to_string()).or_default() += 1; m }));
    Ok(json!({ "styles": found.iter().map(styles::public).collect::<Vec<_>>(), "categories": cats, "counts": counts }))
}

#[tauri::command]
pub async fn style_media(slug: String, which: String) -> Result<Response, String> {
    let b = blocking(move || styles::media(&slug, &which)).await??;
    Ok(Response::new(b))
}

#[tauri::command]
pub async fn style_update(slug: String, patch: Value) -> Result<Value, String> {
    styles::update(&slug, &patch).map(|v| styles::public(&v))
}

#[tauri::command]
pub async fn style_delete(slug: String) -> Result<(), String> {
    styles::remove(&slug)
}

/// A new style made by hand: a name, category, tags, what to do (the recipe's prompt) and an example video.
#[tauri::command]
pub async fn style_create(name: String, category: String, tags: Vec<String>, prompt: String, video: Option<String>, from: Option<f64>) -> Result<Value, String> {
    blocking(move || {
        let recipe = json!({ "summary": prompt.lines().next().unwrap_or("").chars().take(160).collect::<String>(), "prompt": prompt });
        styles::create(&name, &category, &tags, "manual", recipe, video.as_deref().map(|v| (Path::new(v), from.unwrap_or(0.0))), false).map(|v| styles::public(&v))
    })
    .await?
}

/// A new example for a style: a video (10 s from `from`) or a picture (the poster only).
#[tauri::command]
pub async fn style_set_example(slug: String, path: String, from: Option<f64>) -> Result<(), String> {
    blocking(move || {
        let p = Path::new(&path);
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if ["png", "jpg", "jpeg", "webp", "bmp"].contains(&ext.as_str()) {
            styles::set_poster(&slug, p)
        } else {
            styles::make_preview(&slug, p, from.unwrap_or(0.0))
        }
    })
    .await?
}

#[tauri::command]
pub async fn style_pack(slug: String, path: String) -> Result<(), String> {
    blocking(move || styles::pack(&slug, Path::new(&path))).await?
}

#[tauri::command]
pub async fn style_install(path: String) -> Result<Value, String> {
    blocking(move || styles::install(Path::new(&path)).map(|v| json!(v.iter().map(styles::public).collect::<Vec<_>>()))).await?
}

// ---- GPU machines and ComfyUI ----

#[tauri::command]
pub async fn gpu_get() -> Result<Value, String> {
    Ok(comfy::workers_public())
}

#[tauri::command]
pub async fn gpu_set(list: Value) -> Result<Value, String> {
    comfy::save_workers(&list)?;
    Ok(comfy::workers_public())
}

#[tauri::command]
pub async fn gpu_probe() -> Result<Value, String> {
    blocking(|| {
        let ws = comfy::workers();
        std::thread::scope(|s| {
            let hs: Vec<_> = ws.iter().map(|w| s.spawn(move || { let mut p = comfy::probe(w); p["enabled"] = json!(w.enabled); p })).collect();
            json!(hs.into_iter().filter_map(|h| h.join().ok()).collect::<Vec<_>>())
        })
    })
    .await
}

#[tauri::command]
pub async fn comfy_import(path: String, name: String, category: String, tags: Vec<String>, about: String, example: Option<String>) -> Result<Value, String> {
    blocking(move || {
        let v = comfy::import_workflow(Path::new(&path), &name, &category, &tags, &about)?;
        if let Some(ex) = example.filter(|x| !x.trim().is_empty()) {
            let slug = v["slug"].as_str().unwrap_or("").to_string();
            let p = Path::new(&ex);
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            let made = if ["png", "jpg", "jpeg", "webp", "bmp"].contains(&ext.as_str()) { styles::set_poster(&slug, p) } else { styles::make_preview(&slug, p, 0.0) };
            if let Err(m) = made {
                return Err(format!("The workflow was added, but its example could not be made: {m}"));
            }
        }
        Ok(styles::public(&v))
    })
    .await?
}

// ---- the media browser ----

#[tauri::command]
pub async fn browse_search(kind: String, query: String, page: Option<u32>, sources: Option<Vec<String>>, portrait: Option<bool>) -> Result<Value, String> {
    blocking(move || browse::search(&kind, &query, page.unwrap_or(1), &sources.unwrap_or_default(), portrait.unwrap_or(false))).await
}

/// Download a result into the project's "Lara stock" folder, bring it into the library with its licence and
/// credit noted, and give back its media id.
#[tauri::command]
pub async fn browse_add(app: AppHandle, e: Shared<'_>, item: Value, start: Option<f64>, end: Option<f64>) -> Result<Value, String> {
    let dir = {
        let s = e.session.lock().unwrap();
        browse::stock_dir(s.path.as_ref().and_then(|p| Path::new(p).parent()))
    };
    let it = item.clone();
    let (file, credit) = blocking(move || browse::fetch(&it, &dir, start, end)).await??;
    let r = crate::import_files(app, e.clone(), vec![file.display().to_string()]).await?;
    let id = r["added"][0].as_u64().ok_or_else(|| r["problems"][0].as_str().unwrap_or("The file could not be added.").to_string())?;
    let fields = json!({ "Licence": item["licence"], "Credit": credit, "Source": item["page"].as_str().unwrap_or(item["source"].as_str().unwrap_or("")) });
    let _ = e.session.lock().unwrap().run("metadata.set", &json!({ "item": id, "fields": fields }));
    Ok(json!({ "media": id, "credit": credit, "file": file.display().to_string(), "view": e.view() }))
}

/// Lara's browser window, for what is not free to use: it shows the web; nothing from it goes into the project.
#[tauri::command]
pub async fn open_web(app: AppHandle, site: Option<String>, query: Option<String>, url: Option<String>) -> Result<(), String> {
    let target = match (url, site) {
        (Some(u), _) if u.starts_with("https://") || u.starts_with("http://") => u,
        (_, Some(s)) => browse::web_search(&s, query.as_deref().unwrap_or("")).ok_or("Lara does not know that site.")?,
        _ => return Err("Give a site or an address.".into()),
    };
    let parsed: tauri::Url = target.parse().map_err(|_| "That is not a web address.".to_string())?;
    if let Some(w) = app.get_webview_window("web") {
        let _ = w.navigate(parsed);
        let _ = w.set_focus();
        return Ok(());
    }
    tauri::WebviewWindowBuilder::new(&app, "web", tauri::WebviewUrl::External(parsed))
        .title("Lara browser")
        .inner_size(1200.0, 820.0)
        .initialization_script(BROWSER_BAR)
        .on_page_load(|w, load| {
            // After each YouTube page, keep the person's YouTube sign-in for downloads (see youtube_signin).
            let host = load.url().host_str().unwrap_or("").to_string();
            if matches!(load.event(), tauri::webview::PageLoadEvent::Finished) && (host == "youtube.com" || host.ends_with(".youtube.com")) {
                let w = w.clone();
                // Reading cookies on the event thread deadlocks WebView2.
                std::thread::spawn(move || keep_youtube_signin(&w));
            }
        })
        .build()
        .map_err(|x| format!("The browser window could not open ({x})."))?;
    Ok(())
}

/// Saves the YouTube sign-in made in Lara's browser window, for the downloader. Only YouTube and Google cookies
/// are kept, in Lara's private folder on this computer.
fn keep_youtube_signin(w: &tauri::WebviewWindow) {
    let Ok(all) = w.cookies() else { return };
    let list: Vec<lara_media::download::Cookie> = all
        .iter()
        .map(|c| lara_media::download::Cookie {
            domain: c.domain().unwrap_or("").to_string(),
            path: c.path().unwrap_or("/").to_string(),
            secure: c.secure().unwrap_or(false),
            http_only: c.http_only().unwrap_or(false),
            expires: c.expires().and_then(|e| e.datetime()).map(|d| d.unix_timestamp()).unwrap_or(0),
            name: c.name().to_string(),
            value: c.value().to_string(),
        })
        .collect();
    if let Ok(true) = lara_media::download::save_cookies(&list) {
        let _ = w.app_handle().emit("youtube-signin", true);
    }
}

/// Whether the person has signed in to YouTube in Lara (for downloads YouTube would otherwise refuse).
#[tauri::command]
pub fn youtube_status() -> bool {
    lara_media::download::signed_in()
}

/// Opens YouTube's sign-in in Lara's browser window. Once the person is signed in and back on YouTube, the
/// sign-in is kept for the downloader.
#[tauri::command]
pub async fn youtube_signin(app: AppHandle) -> Result<(), String> {
    open_web(app, None, None, Some("https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fwww.youtube.com%2F".into())).await
}

/// Forgets the YouTube sign-in kept for downloads (the browser window's own sign-in too).
#[tauri::command]
pub async fn youtube_signout(app: AppHandle) -> Result<(), String> {
    lara_media::download::sign_out();
    if let Some(w) = app.get_webview_window("web") {
        let _ = w.clear_all_browsing_data();
    }
    Ok(())
}

/// A small bar over every page in the browser window: back, forward, reload, an address or search box, and a
/// rights notice naming who most likely owns what is on the page (the YouTube channel, the page's own
/// copyright, author or publisher record, else the website). Rechecked as the page changes (YouTube and others
/// change pages without reloading).
const BROWSER_BAR: &str = r#"
(function () {
  if (window.top !== window.self) return;
  var FREE = /(^|\.)(pexels\.com|pixabay\.com|freesound\.org|openverse\.org|commons\.wikimedia\.org|archive\.org|nasa\.gov|unsplash\.com)$/;
  // Sites where people post things others made: the uploader is rarely the owner of what is shown.
  var PLATFORM = /(^|\.)(giphy\.com|tenor\.com|reddit\.com|pinterest\.[a-z.]+|tiktok\.com|instagram\.com|x\.com|twitter\.com|imgur\.com|knowyourmeme\.com|facebook\.com|tumblr\.com|9gag\.com)$/;
  function meta(n) { var e = document.querySelector('meta[name="' + n + '"],meta[property="' + n + '"],meta[itemprop="' + n + '"]'); return e && e.content ? e.content.trim() : null; }
  function name(v) { if (!v) return null; if (typeof v === 'string') return v; if (Array.isArray(v)) return name(v[0]); return v.name || null; }
  function owner() {
    var host = location.hostname.replace(/^www\./, '');
    var who = null, how = '';
    if (/(^|\.)youtube\.com$/.test(host)) {
      if (/^\/(watch|shorts)/.test(location.pathname)) {
        var ch = document.querySelector('ytd-watch-metadata ytd-channel-name a, #owner ytd-channel-name a, ytd-video-owner-renderer #channel-name a, ytd-reel-player-overlay-renderer #channel-name a');
        if (ch && ch.textContent.trim()) { who = ch.textContent.trim(); how = 'the YouTube channel that posted it'; }
        if (!who) { var l = document.querySelector('span[itemprop="author"] link[itemprop="name"]'); if (l) { who = l.getAttribute('content'); how = 'the YouTube channel that posted it'; } }
      } else return { who: null, how: '', host: host };
    }
    if (!who) {
      var ss = document.querySelectorAll('script[type="application/ld+json"]');
      for (var i = 0; i < ss.length && !who; i++) {
        try {
          var d = JSON.parse(ss[i].textContent); var arr = Array.isArray(d) ? d : (d['@graph'] || [d]);
          for (var j = 0; j < arr.length && !who; j++) { var x = arr[j]; var c = name(x.copyrightHolder) || name(x.productionCompany) || name(x.creator) || name(x.author) || name(x.publisher); if (c) { who = c; how = "the page's own record"; } }
        } catch (e) {}
      }
    }
    if (!who) { var c2 = meta('copyright') || meta('dc.rights') || meta('article:author') || meta('author') || meta('twitter:creator'); if (c2) { who = c2; how = "the page's own record"; } }
    if (!who) { var c3 = meta('og:site_name'); if (c3) { who = c3; how = 'the website'; } }
    if (!who) { who = host; how = 'the website'; }
    return { who: who.slice(0, 120), how: how, host: host };
  }
  function plus() {
    var failed = !/^https?:$/.test(location.protocol);
    if (document.getElementById('lara-bar') || !document.body) return;
    var b = document.createElement('div');
    b.id = 'lara-bar';
    b.setAttribute('style', 'position:fixed;z-index:2147483647;left:50%;bottom:14px;transform:translateX(-50%);display:flex;flex-direction:column;gap:6px;padding:7px 9px;border-radius:12px;background:rgba(20,20,24,.94);box-shadow:0 6px 24px rgba(0,0,0,.45);font:13px system-ui,Segoe UI,sans-serif;color:#e8e8eb;max-width:min(860px,94vw)');
    var rights = document.createElement('div');
    rights.setAttribute('style', 'font-size:12px;line-height:1.35;color:#ffd27a');
    b.appendChild(rights);
    var row = document.createElement('div');
    row.setAttribute('style', 'display:flex;gap:6px;align-items:center');
    b.appendChild(row);
    function btn(t, title, f) { var x = document.createElement('button'); x.textContent = t; x.title = title; x.setAttribute('style', 'all:unset;cursor:pointer;padding:4px 9px;border-radius:8px;background:#2b2b30;color:#e8e8eb'); x.onclick = f; row.appendChild(x); return x; }
    btn('◀', 'Back', function () { history.back(); });
    btn('▶', 'Forward', function () { history.forward(); });
    btn('⟳', 'Reload', function () { location.reload(); });
    var i = document.createElement('input');
    i.placeholder = 'Search or type an address';
    i.value = location.href;
    i.setAttribute('style', 'all:unset;flex:1;min-width:260px;padding:4px 9px;border-radius:8px;background:#0e0e10;color:#e8e8eb');
    i.onkeydown = function (e) { if (e.key === 'Enter') { var v = i.value.trim(); location.href = /^https?:\/\//.test(v) ? v : (/^[^\s]+\.[a-z]{2,}(\/|$)/i.test(v) ? 'https://' + v : 'https://www.google.com/search?q=' + encodeURIComponent(v)); } };
    row.appendChild(i);
    var small = false;
    var fold = btn('–', 'Make this bar small', function () { small = !small; rights.style.display = small ? 'none' : ''; i.style.display = small ? 'none' : ''; fold.textContent = small ? '+' : '–'; });
    document.body.appendChild(b);
    var last = '';
    function check() {
      if (!document.getElementById('lara-bar') && document.body) document.body.appendChild(b);
      if (failed) { rights.textContent = 'This page did not open. The site may be offline or may block in-app browsers.'; rights.style.color = '#8d8d96'; return; }
      var o = owner();
      var key = location.href + '|' + o.who;
      if (key === last) return;
      last = key;
      if (document.activeElement !== i) i.value = location.href;
      // The note is for pictures, video and music: not for search pages, code hosting or pages with nothing to take.
      var media = !!document.querySelector('video') || /video|music/.test(meta('og:type') || '') || !!meta('og:video');
      var quiet = /(^|\.)(google\.[a-z.]+|bing\.com|duckduckgo\.com|github\.com|githubusercontent\.com|wikipedia\.org)$/.test(o.host);
      if (!o.who || quiet || (!media && !PLATFORM.test(o.host) && !FREE.test(o.host))) { rights.textContent = ''; rights.style.display = 'none'; return; }
      rights.style.color = '#ffd27a'; if (!small) rights.style.display = '';
      if (PLATFORM.test(o.host)) {
        var site = o.host.split('.').slice(-2, -1)[0];
        var by = o.who && o.who.toLowerCase().indexOf(site) < 0 ? ' by ' + o.who : '';
        rights.textContent = 'Copyright: posted on ' + o.host + by + '. The original maker usually owns it; using it needs their permission or a legal exception such as fair use.';
      } else if (FREE.test(o.host)) {
        rights.textContent = o.host + ' items each have their own licence. Add them from the Stock tab to check the licence and keep the credit.';
      } else {
        rights.textContent = 'Copyright: likely owned by ' + o.who + '. Using it needs their permission or a legal exception such as fair use.';
      }
    }
    check();
    setInterval(check, 1500);
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', plus); else plus();
})();
"#;

// ---- the prompt enhancer ----

/// Rewrite an idea as a detailed prompt for the chosen video (or picture) model, with Claude.
#[tauri::command]
pub async fn ai_enhance(e: Shared<'_>, text: String, kind: Option<String>, model: Option<String>) -> Result<Value, String> {
    let cfg = e.ai_config.lock().unwrap().clone();
    lara_media::claude::service(&cfg)?;
    blocking(move || {
        let kind = kind.unwrap_or_else(|| "video".into());
        let model = model.filter(|m| !m.trim().is_empty()).unwrap_or_else(|| if kind == "image" { cfg.generation.image_model.clone() } else { cfg.generation.video_model.clone() });
        let brain = lara_media::claude::brain(&cfg);
        let stop = std::sync::atomic::AtomicBool::new(false);
        lara_media::genai::enhance(brain.as_ref(), &text, &model, &kind, false, &stop).map(|x| json!({ "prompt": x.prompt, "negative": x.negative, "model": model }))
    })
    .await?
}

// ---- colour ----

/// The picture at the playhead with every ready-made look applied, as one PNG sheet (tiles in the looks' order,
/// `columns` across, each `width` wide with an 18-pixel label under it).
#[tauri::command]
pub async fn look_sheet(app: AppHandle, e: Shared<'_>, width: u32, columns: u32) -> Result<Response, String> {
    let path = std::env::temp_dir().join(format!("lara-looks-{}.png", std::process::id()));
    let p = path.display().to_string();
    let engine = e.inner().clone();
    let out = blocking(move || crate::run_sync(&app, &engine, "grade.look-sheet".into(), json!({ "path": p, "width": width, "columns": columns }))).await?;
    out?;
    let b = std::fs::read(&path).map_err(|_| "The look pictures were not made.".to_string())?;
    let _ = std::fs::remove_file(&path);
    Ok(Response::new(b))
}

/// The moving preview of an effect, a transition or a look for its tile: `which` is "poster" (a JPEG) or "video"
/// (an MP4), drawn by Lara's renderer on sample clips the first time and kept.
#[tauri::command]
pub async fn fx_preview(what: String, kind: String, which: String) -> Result<Response, String> {
    let file = blocking(move || -> Result<std::path::PathBuf, String> {
        if what == "sound" {
            return lara_media::fxpreview::sound_preview(&kind);
        }
        let (poster, video) = lara_media::fxpreview::preview(&what, &kind)?;
        Ok(if which == "video" { video } else { poster })
    })
    .await??;
    let b = std::fs::read(file).map_err(|e| e.to_string())?;
    Ok(Response::new(b))
}

// ---- open-model styles: the deploy list ----

/// Write the deploy list for a ComfyUI API server (SaladCloud's comfyui-api `MANIFEST_JSON`) that runs every
/// open-model style: node packs and models with download addresses. Says which models still lack an address.
#[tauri::command]
pub async fn comfy_manifest(path: String) -> Result<Value, String> {
    blocking(move || {
        let m = comfy::manifest();
        std::fs::write(&path, serde_json::to_string_pretty(&m["manifest"]).unwrap()).map_err(|e| format!("The list could not be saved ({e})."))?;
        Ok(json!({ "packs": m["manifest"]["custom_nodes"].as_array().map_or(0, |a| a.len()), "models": m["manifest"]["models"]["before_start"].as_array().map_or(0, |a| a.len()), "missing": m["missing_urls"] }))
    })
    .await?
}

// ---- the AI video storyboard (aiboard): the panel beside the chat ----

#[tauri::command]
pub async fn board_list(chat: String) -> Result<Value, String> {
    blocking(move || json!(aiboard::of_chat(&chat))).await
}

#[tauri::command]
pub async fn board_get(id: String) -> Result<Value, String> {
    blocking(move || aiboard::load(&id)).await?
}

#[tauri::command]
pub async fn board_update(app: AppHandle, id: String, patch: Value) -> Result<Value, String> {
    let b = blocking(move || aiboard::update(&id, &patch)).await??;
    let _ = app.emit("board-changed", &b);
    Ok(b)
}

/// A new picture for one shot (after its words changed, or to try again).
#[tauri::command]
pub async fn board_picture(app: AppHandle, id: String, shot: String) -> Result<Value, String> {
    let a = app.clone();
    let (i, s) = (id.clone(), shot.clone());
    // Show it is drawing straight away.
    let _ = aiboard::change(&id, |b| {
        if let Some(x) = b["shots"].as_array_mut().and_then(|a| a.iter_mut().find(|x| x["id"] == shot.as_str())) {
            x["status"] = json!("drawing");
        }
    }).map(|b| a.emit("board-changed", &b));
    let b = blocking(move || aiboard::make_picture(&i, &s)).await??;
    let _ = app.emit("board-changed", &b);
    Ok(b)
}

/// Pictures for the shots that have none (a shot added in the panel).
#[tauri::command]
pub async fn board_pictures(app: AppHandle, id: String) -> Result<Value, String> {
    let b = blocking(move || aiboard::make_missing_pictures(&id)).await??;
    let _ = app.emit("board-changed", &b);
    Ok(b)
}

#[tauri::command]
pub async fn board_estimate(id: String) -> Result<Value, String> {
    blocking(move || aiboard::estimate(&id)).await?
}

#[tauri::command]
pub async fn board_file(id: String, path: String) -> Result<Response, String> {
    Ok(Response::new(blocking(move || aiboard::file(&id, &path)).await??))
}

/// The person approved the storyboard in the panel: make every shot's video (each from its picture), then put
/// the clips on the timeline in order, after what is already there. Runs in the background; the panel follows
/// "board-changed".
#[tauri::command]
pub async fn board_render(app: AppHandle, e: Shared<'_>, id: String) -> Result<(), String> {
    let engine = e.inner().clone();
    std::thread::spawn(move || {
        let progress = |b: &Value| {
            let _ = app.emit("board-changed", b);
        };
        let stop = || false;
        let done = aiboard::render(&id, &stop, &progress);
        let b = match done {
            Ok(b) => b,
            Err(err) => {
                let _ = app.emit("lara-board-error", json!({ "id": id, "error": err }));
                return;
            }
        };
        // Onto the timeline: the shots in order, at the end of the timeline.
        let mut at = { let s = engine.session.lock().unwrap(); lara_core::time::to_secs(s.project.seq.duration()) };
        let mut placed = 0;
        for s in b["shots"].as_array().into_iter().flatten() {
            let Some(path) = s["video"].as_str().filter(|p| Path::new(p).is_file()) else { continue };
            let Ok(info) = lara_media::ffmpeg::probe(path) else { continue };
            let Ok(m) = crate::run_sync(&app, &engine, "media.add".into(), info.clone()) else { continue };
            let media = m["result"]["media"].clone();
            if crate::run_sync(&app, &engine, "clip.add".into(), json!({ "media": media, "at": at })).is_ok() {
                placed += 1;
                at += info["duration"].as_f64().unwrap_or(s["seconds"].as_f64().unwrap_or(5.0));
            }
        }
        let _ = app.emit("view-changed", engine.view());
        let failed = b["shots"].as_array().map_or(0, |a| a.iter().filter(|s| s["status"] == "failed").count());
        let _ = app.emit("lara-board-done", json!({ "id": id, "placed": placed, "failed": failed }));
    });
    Ok(())
}

// ---- About Lara: version and third-party notices ----

/// Lara's version and the notices of the programs and skills installed with it (`licenses/` beside Lara, or
/// `bundle-extra/licenses` in the source tree).
#[tauri::command]
pub async fn about_info() -> Result<Value, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut dir = exe.parent();
    let mut notices = String::new();
    for _ in 0..4 {
        let Some(d) = dir else { break };
        for p in [d.join("licenses"), d.join("bundle-extra").join("licenses")] {
            if notices.is_empty() && p.is_dir() {
                let mut files: Vec<PathBuf> = std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()).collect();
                files.sort();
                for f in files {
                    if let Ok(t) = std::fs::read_to_string(&f) {
                        notices.push_str(&t);
                        notices.push_str("

");
                    }
                }
            }
        }
        dir = d.parent();
    }
    Ok(json!({ "name": "Lara", "company": "VDiT Labs", "version": env!("CARGO_PKG_VERSION"), "notices": notices }))
}

// ---- 3D Studio (Lara's own 3D engine) ----

/// The modelling language's reference, for the page's help.
#[tauri::command]
pub async fn studio3d_status() -> Result<Value, String> {
    Ok(json!({ "ready": true, "spec": lara_scene3d::GUIDE }))
}

/// The 3D Studio's scene: the script the AI (or the person, through an example or a camera key) built last.
#[tauri::command]
pub async fn studio3d_session() -> Result<Value, String> {
    Ok(json!({ "script": lara_media::studio3d::session_script() }))
}

/// Make this script the 3D Studio's scene (an example, or a camera key added in the view), so the AI goes on from it.
#[tauri::command]
pub async fn studio3d_set(code: String) -> Result<Value, String> {
    blocking(move || lara_media::studio3d::eval_full(&code, true, false).map(|e| json!(e.text))).await?
}

/// Build a script and show it: the picture (as a data: URL, and its file) and a short report of the parts.
#[tauri::command]
pub async fn studio3d_build(code: String, view: Option<String>, size: Option<u32>, quality: Option<String>, time: Option<f64>, tall: Option<bool>) -> Result<Value, String> {
    blocking(move || {
        let png = lara_media::studio3d::folder().join(format!("preview-{}.png", lara_media::agent::unique()));
        let w = size.unwrap_or(960);
        let h = if tall.unwrap_or(false) { w * 16 / 9 } else { w * 9 / 16 };
        let mut v = lara_media::studio3d::picture(&code, view.as_deref().unwrap_or("camera"), w, h, quality.as_deref().unwrap_or("draft"), time.unwrap_or(0.0), &png)?;
        let bytes = std::fs::read(&png).map_err(|e| e.to_string())?;
        v["image"] = json!(format!("data:image/png;base64,{}", lara_media::ai::base64(&bytes)));
        v["report"] = json!(lara_media::studio3d::report(&code)?);
        Ok::<Value, String>(v)
    })
    .await?
}

/// The scene for the live 3D view.
#[tauri::command]
pub async fn studio3d_live(code: String) -> Result<Value, String> {
    blocking(move || lara_media::studio3d::live(&code)).await?
}

/// Build a script and write it as a 3D file (or a picture, or the script).
#[tauri::command]
pub async fn studio3d_export(code: String, path: String) -> Result<Value, String> {
    blocking(move || lara_media::studio3d::export(&code, Path::new(&path), 160)).await?
}
