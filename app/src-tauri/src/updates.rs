//! Updates. Lara looks for a newer version on its website, downloads it while the person keeps working, and installs
//! it when they restart. Every package is signed: one that was not signed with Lara's key for the announced version is
//! refused. The key and the address are under `plugins.updater` in tauri.conf.json.

use crate::{Engine, Shared, PLAN_STOP};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

/// The first look comes a little after the start, the next ones while Lara stays open.
const FIRST_LOOK: Duration = Duration::from_secs(8);
const NEXT_LOOK: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone, Copy, PartialEq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    #[default]
    Idle,
    Checking,
    /// This is the newest version.
    Latest,
    /// There is a newer version.
    Available,
    Downloading,
    /// Downloaded and checked: a restart installs it.
    Ready,
    Installing,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    phase: Phase,
    version: String,
    notes: String,
    /// Bytes: downloaded so far, and in all.
    done: u64,
    size: u64,
    error: String,
    /// The version Lara was just updated from.
    updated_from: String,
}

#[derive(Default)]
pub struct Updates {
    status: Mutex<Status>,
    found: Mutex<Option<Update>>,
}

impl Updates {
    pub fn new(updated_from: Option<String>) -> Self {
        Updates { status: Mutex::new(Status { updated_from: updated_from.unwrap_or_default(), ..Default::default() }), found: Mutex::new(None) }
    }
}

fn change(app: &AppHandle, f: impl FnOnce(&mut Status)) {
    f(&mut app.state::<Updates>().status.lock().unwrap());
    let _ = app.emit("lara-update", state_of(app));
}

fn state_of(app: &AppHandle) -> Value {
    let mut v = json!(*app.state::<Updates>().status.lock().unwrap());
    let current = app.package_info().version.to_string();
    // The same version again: the installer was cancelled.
    if v["updatedFrom"] == json!(current) {
        v["updatedFrom"] = json!("");
    }
    v["current"] = json!(current);
    v["installed"] = json!(installed());
    v
}

/// Only an installed Lara can be replaced by an installer; one started from its build folder cannot.
fn installed() -> bool {
    let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) else { return false };
    if cfg!(target_os = "macos") { dir.ends_with("Contents/MacOS") } else { dir.join("uninstall.exe").is_file() }
}

/// macOS runs a program that was not moved to Applications from a read-only place.
fn cannot_replace(exe: &str) -> bool {
    cfg!(target_os = "macos") && (exe.starts_with("/Volumes/") || exe.contains("/AppTranslocation/"))
}

fn folder() -> PathBuf {
    lara_media::settings::data_dir().join("updates")
}

fn package(version: &str) -> PathBuf {
    folder().join(format!("Lara-{version}.package"))
}

fn reopen_file() -> PathBuf {
    folder().join("reopen.json")
}

/// After an update: the project that was open, and the version Lara had before. Read once.
pub fn take_reopen() -> (Option<String>, Option<String>) {
    let v: Value = std::fs::read_to_string(reopen_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let _ = std::fs::remove_file(reopen_file());
    (v["path"].as_str().map(String::from), v["from"].as_str().map(String::from))
}

/// Deletes downloaded packages, except the one for `keep`.
fn tidy(keep: Option<&str>) {
    let keep = keep.map(package);
    for f in std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|e| e.path()) {
        if f.extension().is_some_and(|x| x == "package" || x == "part") && Some(&f) != keep.as_ref() {
            let _ = std::fs::remove_file(f);
        }
    }
}

fn plain(e: tauri_plugin_updater::Error) -> String {
    use tauri_plugin_updater::Error as E;
    match e {
        E::Reqwest(_) | E::Network(_) | E::ReleaseNotFound => "Lara could not reach its website. Check your internet connection and try again.".into(),
        E::Minisign(_) | E::SignatureUtf8(_) | E::Base64(_) | E::MissingSignedVersion | E::SignedVersionMismatch { .. } => "The download was not complete or did not come from Lara, so it was not used. Try again.".into(),
        other => format!("The update did not work ({other})."),
    }
}

async fn look(app: &AppHandle, asked: bool) {
    if !installed() {
        return;
    }
    let before = {
        let updates = app.state::<Updates>();
        let mut s = updates.status.lock().unwrap();
        if matches!(s.phase, Phase::Checking | Phase::Downloading | Phase::Ready | Phase::Installing) {
            return;
        }
        let old = s.clone();
        s.phase = Phase::Checking;
        s.error.clear();
        old
    };
    change(app, |_| {});
    let builder = app.updater_builder().timeout(Duration::from_secs(25)).configure_client(|c| c.connect_timeout(Duration::from_secs(15)).read_timeout(Duration::from_secs(60)));
    let answer = match builder.build() {
        Ok(u) => u.check().await,
        Err(e) => Err(e),
    };
    match answer {
        Ok(Some(mut u)) => {
            // The time limit is for the question, not for the download.
            u.timeout = None;
            tidy(Some(&u.version));
            let ready = std::fs::read(package(&u.version)).is_ok_and(|b| u.verify(&b).is_ok());
            if !ready {
                tidy(None);
            }
            let size = tauri_plugin_updater::target().and_then(|t| u.raw_json["platforms"][t]["size"].as_u64()).unwrap_or(0);
            let (version, notes) = (u.version.clone(), u.body.clone().unwrap_or_default());
            *app.state::<Updates>().found.lock().unwrap() = Some(u);
            change(app, |s| *s = Status { phase: if ready { Phase::Ready } else { Phase::Available }, version, notes, size, updated_from: before.updated_from, ..Default::default() });
        }
        Ok(None) => {
            tidy(None);
            change(app, |s| *s = Status { phase: Phase::Latest, updated_from: before.updated_from, ..Default::default() });
        }
        // A look nobody asked for says nothing when it fails.
        Err(e) => change(app, |s| {
            *s = before;
            if asked {
                s.error = plain(e);
            }
        }),
    }
}

/// Looks for updates in the background, as long as the preference is on.
pub fn watch(app: AppHandle, engine: Arc<Engine>) {
    if !installed() {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_LOOK);
        loop {
            if engine.session.lock().unwrap().prefs.flag("updates.check") {
                tauri::async_runtime::block_on(look(&app, false));
            }
            std::thread::sleep(NEXT_LOOK);
        }
    });
}

#[tauri::command]
pub async fn update_state(app: AppHandle) -> Result<Value, String> {
    Ok(state_of(&app))
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<Value, String> {
    look(&app, true).await;
    Ok(state_of(&app))
}

/// Download the new version. Progress comes back as `lara-update` events.
#[tauri::command]
pub async fn update_download(app: AppHandle, updates: State<'_, Updates>) -> Result<(), String> {
    if std::env::current_exe().is_ok_and(|p| cannot_replace(&p.to_string_lossy())) {
        return Err("Move Lara to the Applications folder and open it from there, then update.".into());
    }
    let Some(update) = updates.found.lock().unwrap().clone() else { return Err("There is no update to download.".into()) };
    {
        let mut s = updates.status.lock().unwrap();
        if s.phase != Phase::Available {
            return Ok(());
        }
        s.phase = Phase::Downloading;
        s.done = 0;
        s.error.clear();
    }
    change(&app, |_| {});
    let (mut done, mut shown) = (0u64, 0u64);
    let result = update
        .download(
            |bytes, size| {
                done += bytes as u64;
                let size = size.unwrap_or(0);
                if done - shown >= (size / 100).max(500_000) || done == size {
                    shown = done;
                    change(&app, |s| {
                        s.done = done;
                        if size > 0 {
                            s.size = size;
                        }
                    });
                }
            },
            || {},
        )
        .await
        .map_err(plain)
        .and_then(|bytes| {
            // Kept on disk, so "Later" does not mean downloading it again.
            let (file, part) = (package(&update.version), package(&update.version).with_extension("part"));
            std::fs::create_dir_all(folder()).and_then(|_| std::fs::write(&part, &bytes)).and_then(|_| std::fs::rename(&part, &file)).map_err(|e| format!("Lara could not store the update ({e})."))
        });
    change(&app, |s| match &result {
        Ok(()) => s.phase = Phase::Ready,
        Err(m) => {
            s.phase = Phase::Available;
            s.error = m.clone();
        }
    });
    Ok(())
}

/// Install the downloaded version and start Lara again with the same project.
#[tauri::command]
pub async fn update_install(app: AppHandle, e: Shared<'_>, updates: State<'_, Updates>) -> Result<(), String> {
    let path = {
        let s = e.session.lock().unwrap();
        if e.ai_busy.load(Ordering::SeqCst) {
            return Err("Lara's AI is still working. Restart when it is done.".into());
        }
        if let Some(j) = s.diag.jobs.iter().find(|j| j.state == "running") {
            return Err(format!("Lara is still busy ({}). Restart when it is done.", j.title));
        }
        if s.dirty {
            return Err("Save the project first.".into());
        }
        s.path.clone()
    };
    let Some(update) = updates.found.lock().unwrap().clone() else { return Err("There is no update to install.".into()) };
    {
        let mut s = updates.status.lock().unwrap();
        if s.phase != Phase::Ready {
            return Err("The update is not downloaded yet.".into());
        }
        s.phase = Phase::Installing;
        s.error.clear();
    }
    change(&app, |_| {});
    let (version, current) = (update.version.clone(), app.package_info().version.to_string());
    let result = tauri::async_runtime::spawn_blocking(move || {
        let bytes = std::fs::read(package(&update.version)).map_err(|_| "The downloaded update is gone. Download it again.".to_string())?;
        std::fs::write(reopen_file(), json!({ "path": path, "from": current }).to_string()).map_err(|e| format!("Lara could not prepare the update ({e})."))?;
        PLAN_STOP.store(true, Ordering::SeqCst);
        lara_media::apps::stop_all();
        // On Windows this starts the installer and ends Lara; the installer opens the new version.
        update.install(bytes).map_err(plain)
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));
    match result {
        Ok(()) => app.restart(),
        Err(m) => {
            let _ = std::fs::remove_file(reopen_file());
            PLAN_STOP.store(false, Ordering::SeqCst);
            let ready = package(&version).is_file();
            change(&app, |s| {
                s.phase = if ready { Phase::Ready } else { Phase::Available };
                s.error = m.clone();
            });
            Err(m)
        }
    }
}
