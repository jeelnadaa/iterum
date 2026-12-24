//! Keeps Iterum up to date from its GitHub releases. An update has to carry the project's signature for
//! exactly its version number. It never cuts anything off, and it never touches a backup.

use crate::{App, shell};
use iterum_core::engine::Engine;
use iterum_core::format::{Code, Error, Result, now};
use iterum_core::{own, web, win};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

const RELEASES: &str = "https://github.com/jeelnadaa/iterum/releases";
const LIST: &str = "https://api.github.com/repos/jeelnadaa/iterum/releases?per_page=20";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const DAY: i64 = 24 * 3600;

#[derive(Clone, Default, Serialize)]
struct Known {
    /// `none`, `found`, `loading`, `ready` or `installing`.
    state: &'static str,
    version: String,
    notes: String,
    date: String,
    preview: bool,
    /// Bytes so far and in all, while it loads.
    got: u64,
    size: u64,
    /// What it waits for, in words.
    waits: String,
    /// GitHub could not be reached the last time.
    offline: bool,
    error: Option<Error>,
}
/// One update that was installed.
#[derive(Clone, Serialize, Deserialize)]
struct Past {
    from: String,
    to: String,
    time: i64,
    notes: String,
}

#[derive(Default)]
pub struct Updates {
    known: Mutex<Known>,
    found: Mutex<Option<Update>>,
    working: AtomicBool,
    /// Install when Iterum closes, although it was set to ask.
    at_close: AtomicBool,
    dir: PathBuf,
}
impl Updates {
    pub fn new(e: &Engine) -> Self {
        Self { dir: e.data().join("updates"), ..Default::default() }
    }
    fn change(&self, app: &AppHandle, f: impl FnOnce(&mut Known)) {
        f(&mut self.known.lock().unwrap());
        let _ = app.emit("update", ());
    }
    fn package(&self, version: &str) -> PathBuf {
        self.dir.join(format!("{version}.exe"))
    }
}

fn settings(e: &Engine) -> own::Updates {
    own::get(e.db()).map(|s| s.updates).unwrap_or_default()
}
fn failed(e: impl std::fmt::Display) -> Error {
    Error::new(Code::UpdateFailed, format!("update: {e}"))
}

// ---- finding ---------------------------------------------------------------------------------

/// The small file that describes the newest release, and whether it is a preview.
fn newest(channel: &str) -> Result<Option<(Value, bool)>> {
    // For the checks of a release that is not public yet. It needs the same signature as any other.
    if let Some(p) = std::env::var_os("ITERUM_UPDATES") {
        return Ok(Some((serde_json::from_slice(&std::fs::read(p)?)?, false)));
    }
    // A copy built by hand, or one on a made-up PC, is there to be tested. It would replace itself with the
    // public version, and install that for real.
    if CURRENT == "0.0.0" || std::env::var_os("ITERUM_MACHINE").is_some() {
        return Ok(None);
    }
    let mut url = format!("{RELEASES}/latest/download/latest.json");
    let mut preview = false;
    if channel == "preview" {
        let all: Value = serde_json::from_str(&web::text(LIST)?)?;
        let first = all.as_array().into_iter().flatten().filter(|r| r["draft"] != true).find_map(|r| {
            let a = r["assets"].as_array()?.iter().find(|a| a["name"] == "latest.json")?;
            Some((a["browser_download_url"].as_str()?.to_string(), r["prerelease"] == true))
        });
        if let Some((u, p)) = first.filter(|(u, _)| u.starts_with(RELEASES)) {
            (url, preview) = (u, p);
        }
    }
    match web::text(&url) {
        Ok(t) => Ok(Some((serde_json::from_str(&t)?, preview))),
        // No release at all yet.
        Err(e) if e.code == Code::SourceRemoved => Ok(None),
        Err(e) => Err(e),
    }
}
/// Reads a description. `None` when it is not newer than this one.
fn describe(app: &AppHandle, raw: Value, any: bool) -> Result<Option<Update>> {
    let mut b = app.updater_builder().timeout(Duration::from_secs(1800));
    if any {
        b = b.version_comparator(|_, _| true);
    }
    b.build().map_err(failed)?.restore_update(raw).map_err(failed)
}

fn look(app: &AppHandle, by_hand: bool) -> Result<()> {
    let a = app.state::<App>();
    let (u, s) = (&a.updates, settings(&a.engine));
    let r = newest(&s.channel);
    a.engine.db().set("updates-checked", &now())?;
    match r {
        Ok(Some((raw, preview))) => {
            let Some(up) = describe(app, raw.clone(), false)? else {
                *u.found.lock().unwrap() = None;
                u.change(app, |k| *k = Known { state: "none", ..Default::default() });
                return Ok(());
            };
            if up.version == s.skip && !by_hand {
                return Ok(());
            }
            let known = u.known.lock().unwrap().clone();
            if known.version == up.version && matches!(known.state, "loading" | "ready" | "installing") {
                u.change(app, |k| k.offline = false);
                return Ok(());
            }
            let there = std::fs::read(u.package(&up.version)).is_ok_and(|b| up.verify(&b).is_ok());
            std::fs::create_dir_all(&u.dir)?;
            std::fs::write(u.dir.join(format!("{}.json", up.version)), serde_json::to_vec(&raw)?)?;
            u.change(app, |k| {
                *k = Known {
                    state: if there { "ready" } else { "found" },
                    version: up.version.clone(),
                    notes: up.body.clone().unwrap_or_default(),
                    date: raw["pub_date"].as_str().unwrap_or("").chars().take(10).collect(),
                    preview,
                    ..Default::default()
                }
            });
            *u.found.lock().unwrap() = Some(up);
        }
        Ok(None) => u.change(app, |k| *k = Known { state: "none", ..Default::default() }),
        // Being offline is nothing to bother anybody with.
        Err(e) if e.code == Code::NetworkUnavailable => u.change(app, |k| k.offline = true),
        Err(e) => return Err(e),
    }
    Ok(())
}

fn load(app: &AppHandle) -> Result<()> {
    let a = app.state::<App>();
    let u = &a.updates;
    let Some(up) = u.found.lock().unwrap().clone() else { return Ok(()) };
    if matches!(u.known.lock().unwrap().state, "ready" | "installing") {
        return Ok(());
    }
    u.change(app, |k| (k.state, k.got, k.error) = ("loading", 0, None));
    let (mut got, mut said) = (0, Instant::now());
    let r = tauri::async_runtime::block_on(up.download(
        |n, all| {
            got += n as u64;
            if said.elapsed() > Duration::from_millis(200) {
                said = Instant::now();
                u.change(app, |k| (k.got, k.size) = (got, all.unwrap_or(0)));
            }
        },
        || {},
    ));
    use tauri_plugin_updater::Error as E;
    match r {
        Ok(bytes) => {
            std::fs::create_dir_all(&u.dir)?;
            iterum_core::exec::replace(&u.package(&up.version), &bytes)?;
            u.change(app, |k| (k.state, k.size, k.got) = ("ready", bytes.len() as u64, bytes.len() as u64));
            Ok(())
        }
        Err(E::Reqwest(_) | E::Network(_)) => {
            u.change(app, |k| (k.state, k.offline) = ("found", true));
            Ok(())
        }
        // Whatever it was, it is gone: it was never written to the disk.
        Err(e @ (E::Minisign(_) | E::Base64(_) | E::SignatureUtf8(_) | E::SignedVersionMismatch { .. } | E::MissingSignedVersion)) => {
            let e = Error::new(Code::UpdateUnverified, format!("the downloaded update did not match the project’s signature, so it was deleted and never opened ({e})"));
            u.change(app, |k| (k.state, k.error) = ("found", Some(e.clone())));
            Err(e)
        }
        Err(e) => Err(failed(e)),
    }
}

// ---- installing ------------------------------------------------------------------------------

/// Why it must not install now. Empty when nothing would be cut off.
fn waits(a: &App) -> String {
    let e = &a.engine;
    if e.is_busy() {
        return "Something is still running. It goes first.".into();
    }
    if a.unsaved.load(Ordering::Relaxed) {
        return "There is text you have not saved yet.".into();
    }
    let s = e.call("state", json!({})).unwrap_or_default();
    if s["vault"]["open"] == true {
        return "The vault is open. The update waits until it is locked.".into();
    }
    let runs = e.call("runs", json!({ "limit": 20 })).unwrap_or_default();
    let open = |r: &Value| r["kind"] == "restore" && matches!(r["state"].as_str(), Some("running" | "paused"));
    if s["interrupted"].as_array().is_some_and(|l| !l.is_empty()) || runs.as_array().into_iter().flatten().any(open) {
        return "A restore is not finished. The update waits until it is, or until you stop it.".into();
    }
    let due = e.call("schedules", json!({})).unwrap_or_default();
    if due.as_array().into_iter().flatten().any(|s| s["due"]["due"] == "yes") {
        return "A scheduled backup is due. It goes first.".into();
    }
    String::new()
}

/// What is written down before an installer starts, so the next start knows how it went.
#[derive(Serialize, Deserialize)]
struct Try {
    from: String,
    to: String,
    notes: String,
    starts: u32,
}
fn try_file(data: &Path) -> PathBuf {
    data.join("updates").join("installing.json")
}
fn records(dir: &Path, version: &str) -> PathBuf {
    dir.join(format!("{version}.db"))
}

/// Starts the installer and ends this Iterum. It only comes back when that did not work.
fn install(app: &AppHandle, again: bool) -> Result<()> {
    let a = app.state::<App>();
    let u = &a.updates;
    let Some(up) = u.found.lock().unwrap().clone() else { return Err(failed("there is nothing to install")) };
    let bytes = std::fs::read(u.package(&up.version))?;
    u.change(app, |k| k.state = "installing");
    let r = (|| {
        a.engine.db().copy_to(&records(&u.dir, CURRENT))?;
        keep_this_one(app);
        std::fs::write(try_file(a.engine.data()), serde_json::to_vec(&Try { from: CURRENT.into(), to: up.version.clone(), notes: up.body.clone().unwrap_or_default(), starts: 0 })?)?;
        up.clone().restart_after_install(again).install(&bytes).map_err(|e| match e {
            tauri_plugin_updater::Error::Io(_) => Error::new(Code::UpdateFailed, "Windows did not get a yes for the installer, so nothing changed. Iterum offers the update again next time"),
            e => failed(e),
        })
    })();
    let _ = std::fs::remove_file(try_file(a.engine.data()));
    if let Err(e) = &r {
        a.engine.db().note("update", &e.to_string(), false);
        u.change(app, |k| (k.state, k.error) = ("ready", Some(e.clone())));
    }
    r
}
/// The installer of the version that runs now, in case the new one does not start.
fn keep_this_one(app: &AppHandle) {
    let u = &app.state::<App>().updates;
    if u.package(CURRENT).exists() || std::env::var_os("ITERUM_UPDATES").is_some() {
        return;
    }
    let r = (|| -> Result<()> {
        let raw: Value = serde_json::from_str(&web::text(&format!("{RELEASES}/download/v{CURRENT}/latest.json"))?)?;
        let old = describe(app, raw.clone(), true)?.ok_or_else(|| failed("no description"))?;
        let b = tauri::async_runtime::block_on(old.download(|_, _| {}, || {})).map_err(failed)?;
        std::fs::write(u.dir.join(format!("{CURRENT}.json")), serde_json::to_vec(&raw)?)?;
        iterum_core::exec::replace(&u.package(CURRENT), &b)
    })();
    if let Err(e) = r {
        app.state::<App>().engine.db().note("update", &format!("the installer of {CURRENT} could not be kept: {e}"), false);
    }
}

/// Called when Iterum closes. Nobody is waiting for the window then.
pub fn at_the_end(app: &AppHandle) {
    let a = app.state::<App>();
    let wanted = settings(&a.engine).mode == "auto" || a.updates.at_close.load(Ordering::Relaxed);
    if wanted && a.updates.known.lock().unwrap().state == "ready" && waits(&a).is_empty() {
        let _ = install(app, false);
    }
}

/// Looks shortly after the start and then once a day.
pub fn run(app: AppHandle) {
    let _ = std::thread::Builder::new().name("iterum-update".into()).spawn(move || {
        std::thread::sleep(Duration::from_secs(if std::env::var_os("ITERUM_UPDATES").is_some() { 2 } else { 20 }));
        let mut looked: Option<Instant> = None;
        loop {
            let a = app.state::<App>();
            let s = settings(&a.engine);
            if s.mode != "off" && looked.is_none_or(|t| t.elapsed() > Duration::from_secs(DAY as u64)) && once(&a.updates, || look(&app, false)) {
                looked = Some(Instant::now());
            }
            let k = a.updates.known.lock().unwrap().clone();
            if matches!(s.mode.as_str(), "auto" | "ask") && k.state == "found" && k.version != s.skip {
                let hold = if win::is_metered() && !s.metered {
                    "This connection costs by the amount. It downloads on another one."
                } else if win::power().saver {
                    "Battery saver is on. It downloads later."
                } else {
                    ""
                };
                a.updates.change(&app, |k| k.waits = hold.into());
                // A signature that does not fit is not tried over and over.
                if hold.is_empty() && k.error.is_none() {
                    once(&a.updates, || load(&app));
                }
            }
            if k.state == "ready" {
                let why = waits(&a);
                if k.waits != why {
                    a.updates.change(&app, |k| k.waits = why.clone());
                }
                let unseen = app.get_webview_window("main").is_none_or(|w| !w.is_visible().unwrap_or(true));
                if s.mode == "auto" && k.error.is_none() && why.is_empty() && (unseen || win::idle_seconds() > 600) {
                    let _ = install(&app, true);
                }
            }
            std::thread::sleep(Duration::from_secs(30));
        }
    });
}
/// One at a time. Problems go to the log.
fn once(u: &Updates, f: impl FnOnce() -> Result<()>) -> bool {
    if u.working.swap(true, Ordering::Relaxed) {
        return false;
    }
    let r = f();
    u.working.store(false, Ordering::Relaxed);
    if let Err(e) = r {
        u.known.lock().unwrap().error = Some(e);
    }
    true
}

// ---- what the window asks for ----------------------------------------------------------------

#[tauri::command(async)]
pub fn update_state(app: State<App>) -> Result<Value> {
    let db = app.engine.db();
    let mut v = serde_json::to_value(app.updates.known.lock().unwrap().clone())?;
    v["current"] = CURRENT.into();
    v["checked"] = json!(db.get::<i64>("updates-checked")?);
    v["history"] = json!(db.get::<Vec<Past>>("updates-history")?.unwrap_or_default());
    v["news"] = json!(db.get::<Past>("updates-news")?);
    v["at_close"] = app.updates.at_close.load(Ordering::Relaxed).into();
    if v["state"] == "ready" {
        v["waits"] = waits(&app).into();
    }
    Ok(v)
}
/// “Check now”, and the question before a restore. With `fetch` it downloads as well.
#[tauri::command(async)]
pub fn update_check(app: AppHandle, fetch: bool) -> Result<Value> {
    let a = app.state::<App>();
    let mut r = Ok(());
    once(&a.updates, || {
        r = look(&app, true).and_then(|()| if fetch { load(&app) } else { Ok(()) });
        r.clone()
    });
    r?;
    update_state(app.state())
}
/// `close` installs it when Iterum is closed instead of now.
#[tauri::command(async)]
pub fn update_install(app: AppHandle, close: bool) -> Result<Value> {
    let a = app.state::<App>();
    a.updates.at_close.store(close, Ordering::Relaxed);
    if !close {
        let why = waits(&a);
        if !why.is_empty() {
            a.updates.at_close.store(true, Ordering::Relaxed);
            return Err(Error::new(Code::WaitingOnItem, why));
        }
        install(&app, true)?;
    }
    update_state(app.state())
}
#[tauri::command(async)]
pub fn update_skip(app: AppHandle, version: String) -> Result<()> {
    let a = app.state::<App>();
    a.engine.call("settings_change", json!({ "with": { "updates": { "skip": version } } }))?;
    if !version.is_empty() {
        *a.updates.found.lock().unwrap() = None;
        a.updates.change(&app, |k| *k = Known { state: "none", ..Default::default() });
    }
    Ok(())
}
#[tauri::command]
pub fn update_seen(app: State<App>) -> Result<()> {
    app.engine.db().set("updates-news", &None::<Past>)
}

// ---- the first start after an update ---------------------------------------------------------

/// Counts starts of a new version until its window works. If that never happens, the old one can return.
pub struct Guard {
    data: PathBuf,
    trying: Mutex<Option<Try>>,
}
impl Guard {
    pub fn begin(data: &Path) -> Self {
        let f = try_file(data);
        let mut t: Option<Try> = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).ok());
        if let Some(x) = &mut t {
            if x.to == CURRENT {
                x.starts += 1;
                let _ = serde_json::to_vec(x).map(|b| std::fs::write(&f, b));
            } else {
                // The installer did not finish. This is still the old one.
                let _ = std::fs::remove_file(&f);
                t = None;
            }
        }
        Self { data: data.into(), trying: Mutex::new(t) }
    }
    pub fn broken(&self) -> bool {
        self.trying.lock().unwrap().as_ref().is_some_and(|t| t.starts > 2)
    }
    pub fn offer_the_old_one(&self, app: &AppHandle) {
        let Some((from, to)) = self.trying.lock().unwrap().as_ref().map(|t| (t.from.clone(), t.to.clone())) else { return };
        let dir = self.data.join("updates");
        let old = (|| Some((std::fs::read(dir.join(format!("{from}.exe"))).ok()?, serde_json::from_slice::<Value>(&std::fs::read(dir.join(format!("{from}.json"))).ok()?).ok()?)))();
        let Some((bytes, raw)) = old else {
            shell::message("Iterum did not start properly", &format!("Version {to} did not get as far as its window, twice. Your backups are not affected.\n\nYou can get version {from} from {RELEASES}."));
            return;
        };
        if !shell::yes_or_no("Iterum did not start properly", &format!("Version {to} did not get as far as its window, twice. Your backups are not affected.\n\nPut version {from} back, with its records?")) {
            return;
        }
        let r = (|| -> Result<()> {
            let up = describe(app, raw, true)?.ok_or_else(|| failed("no description"))?;
            up.verify(&bytes).map_err(|e| Error::new(Code::UpdateUnverified, e.to_string()))?;
            let kept = records(&dir, &from);
            if kept.exists() {
                for x in ["", "-wal", "-shm"] {
                    let _ = std::fs::remove_file(self.data.join(format!("iterum.db{x}")));
                }
                std::fs::copy(kept, self.data.join("iterum.db"))?;
            }
            let _ = std::fs::remove_file(try_file(&self.data));
            up.install(&bytes).map_err(failed)
        })();
        if let Err(e) = r {
            shell::message("That did not work", &format!("{e}\n\nYou can get version {from} from {RELEASES}."));
        }
    }
    /// The window is there and asked for its first page: this version works.
    pub fn fine(&self, e: &Engine) {
        let Some(t) = self.trying.lock().unwrap().take() else { return };
        let _ = std::fs::remove_file(try_file(&self.data));
        let p = Past { from: t.from, to: t.to, time: now(), notes: t.notes };
        let db = e.db();
        let mut h = db.get::<Vec<Past>>("updates-history").ok().flatten().unwrap_or_default();
        h.insert(0, p.clone());
        h.truncate(30);
        let _ = db.set("updates-history", &h);
        let _ = db.set("updates-news", &p);
        db.note("update", &format!("{} became {}", p.from, p.to), true);
        // This version's own installer stays, for the next time. Older ones and the copied records go.
        for f in std::fs::read_dir(self.data.join("updates")).into_iter().flatten().flatten() {
            if f.path().file_stem().is_none_or(|s| s != CURRENT) {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }
}
