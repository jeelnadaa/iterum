//! The window around the engine: it passes calls on, shows notifications, updates itself and stays in
//! the tray when backups run by themselves. Everything that matters happens in `iterum-core`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod revive;
mod session;
mod shell;
mod update;

use iterum_core::engine::{Engine, data_folder};
use iterum_core::format::{Code, Error, Result};
use iterum_core::hands::Here;
use iterum_core::own;
use serde::Serialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_notification::NotificationExt;

pub struct App {
    pub engine: Arc<Engine>,
    pub updates: update::Updates,
    /// Text somebody is typing, which an update must not throw away.
    pub unsaved: AtomicBool,
    /// Files from Explorer that the window has not taken yet.
    waiting: Mutex<Vec<PathBuf>>,
    versions: Mutex<Option<PathBuf>>,
    rescue: bool,
    quitting: AtomicBool,
    /// The page is drawn, but the window stays in the tray.
    quiet: AtomicBool,
    /// The page is a new one, because the last one died.
    redrawn: AtomicBool,
}

/// What it was started with.
#[derive(Default)]
struct Start {
    hidden: bool,
    rescue: bool,
    add: Vec<PathBuf>,
    /// Show earlier versions of this file.
    versions: Option<PathBuf>,
    after: Option<u32>,
    data: Option<PathBuf>,
    self_test: Option<PathBuf>,
}
impl Start {
    fn read(args: impl Iterator<Item = String>) -> Self {
        let mut s = Self::default();
        let mut a = args.skip(1);
        while let Some(x) = a.next() {
            match x.as_str() {
                "--hidden" => s.hidden = true,
                "--rescue" => s.rescue = true,
                "--add" => s.add.extend(a.next().map(PathBuf::from)),
                "--versions" => s.versions = a.next().map(PathBuf::from),
                "--after" => s.after = a.next().and_then(|p| p.parse().ok()),
                "--data" => s.data = a.next().map(PathBuf::from),
                "--self-test" => s.self_test = a.next().map(PathBuf::from),
                // A double click on an .iterum file.
                p if p.to_lowercase().ends_with(".iterum") => s.add.push(p.into()),
                _ => {}
            }
        }
        s
    }
}

fn main() {
    let start = Start::read(std::env::args());
    if let Some(to) = &start.self_test {
        std::process::exit(shell::self_test(to));
    }
    if let Some(p) = start.after {
        shell::wait_for(p);
    }
    let data = start.data.clone().unwrap_or_else(data_folder);
    let guard = update::Guard::begin(&data);
    let context = tauri::generate_context!();
    let made_up = std::env::var_os("ITERUM_MACHINE").is_some();
    let mut b = tauri::Builder::default();
    // Tests run several Iterums side by side, each with its own made-up PC.
    if !made_up {
        b = b.plugin(tauri_plugin_single_instance::init(|app, args, _| {
            let s = Start::read(args.into_iter());
            if !s.add.is_empty() {
                add(app, s.add);
            }
            if let Some(p) = &s.versions {
                let _ = app.emit("versions", p);
            }
            if !s.hidden {
                shell::show(app);
            }
        }));
    }
    let r = b
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            let h = app.handle().clone();
            if guard.broken() {
                guard.offer_the_old_one(&h);
            }
            let tell = h.clone();
            let engine = Here::new().and_then(|hands| Engine::open(&data, Arc::new(hands), Box::new(move |what, v| heard(&tell, what, v))));
            let engine = match engine {
                Ok(e) => e,
                Err(e) => {
                    shell::message("Iterum can’t start", &format!("{e}\n\nYour backups are not affected."));
                    std::process::exit(1);
                }
            };
            let updates = update::Updates::new(&engine);
            app.manage(App { engine: engine.clone(), updates, unsaved: AtomicBool::new(false), waiting: Mutex::new(start.add), versions: Mutex::new(start.versions), rescue: start.rescue, quitting: AtomicBool::new(false), quiet: AtomicBool::new(start.hidden), redrawn: AtomicBool::new(false) });
            app.manage(guard);
            revive::window(&h)?;
            shell::tray(&h);
            if !made_up {
                shell::explorer_grows();
            }
            session::watch(engine.clone());
            let e = engine.clone();
            std::thread::Builder::new().name("iterum-minute".into()).spawn(move || {
                loop {
                    // Tests on a made-up PC must not take minutes, and the published program is tested the same way.
                    std::thread::sleep(Duration::from_secs(if made_up || cfg!(debug_assertions) { 10 } else { 60 }));
                    if let Err(x) = e.tick() {
                        e.db().note("schedule", &x.to_string(), false);
                    }
                }
            })?;
            update::run(h.clone());
            if !start.hidden {
                // The window shows itself when its first page is drawn. If that never happens, it is
                // better to see a broken window than none.
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(12));
                    shell::show(&h);
                });
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                let app = w.app_handle();
                let a = app.state::<App>();
                if a.quitting.load(Ordering::Relaxed) {
                    return;
                }
                api.prevent_close();
                if shell::in_background(&a.engine) {
                    let _ = w.hide();
                    if a.engine.db().get::<bool>("told-tray").ok().flatten().is_none() {
                        let _ = a.engine.db().set("told-tray", &true);
                        notify(app, "Iterum is still here", "It keeps your schedule from the tray, next to the clock. Right-click its icon there to quit.");
                    }
                } else if a.engine.is_needed() || a.unsaved.load(Ordering::Relaxed) {
                    let _ = app.emit("closing", ());
                } else {
                    quit_now(app);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![call, started, shown, quit, relaunch_admin, set_unsaved, set_private, set_explorer, set_background, bar_colour, update::update_state, update::update_check, update::update_install, update::update_skip, update::update_seen])
        .build(context);
    let r = r.map(|app| {
        app.run(|app, e| {
            // The window closes for a moment when it is made anew. Only `quit_now` and `relaunch_admin` end Iterum.
            if let tauri::RunEvent::ExitRequested { code: None, api, .. } = e
                && !app.state::<App>().quitting.load(Ordering::Relaxed)
            {
                api.prevent_exit();
            }
        })
    });
    if let Err(e) = r {
        shell::message("Iterum can’t open its window", &format!("{e}\n\nIterum needs the WebView2 runtime from Microsoft. The offline installer brings it along."));
        std::process::exit(1);
    }
}

/// Everything the engine says goes to the window, and what matters also to Windows when nobody looks.
fn heard(app: &AppHandle, what: &str, v: &Value) {
    let _ = app.emit("engine", json!({ "what": what, "value": v }));
    let looking = app.get_webview_window("main").is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false));
    match what {
        "notify" => {
            let texts: Vec<&str> = v.as_array().into_iter().flatten().filter_map(|w| w["text"].as_str()).collect();
            if !looking && !texts.is_empty() {
                notify(app, "Iterum", &texts.join("\n"));
            }
        }
        // Names of places and files stay out of notifications.
        "job" if !looking && v["ended"].as_i64().unwrap_or(0) > 0 => {
            let kind = v["kind"].as_str().unwrap_or("");
            let text = match (kind, v["state"].as_str().unwrap_or("")) {
                ("backup", "done") if v["result"]["checked"] == true && v["result"]["problem_count"] == 0 => "The backup is finished and was read back.",
                ("backup", "done") => "The backup is finished, but something in it needs a look.",
                ("backup", "failed") => "The backup did not work. Iterum says why.",
                ("restore", "done") if v["result"]["overall"] == "complete" => "Everything is back.",
                ("restore", "done") => "The restore is finished. Some things need you.",
                ("restore", "failed") => "The restore stopped. Iterum says why.",
                _ => return,
            };
            notify(app, "Iterum", text);
        }
        _ => {}
    }
}
fn notify(app: &AppHandle, title: &str, text: &str) {
    let made_up = std::env::var_os("ITERUM_MACHINE").is_some();
    let on = !made_up && app.try_state::<App>().is_none_or(|a| own::get(a.engine.db()).map(|s| s.warnings.notify).unwrap_or(true));
    if on {
        let _ = app.notification().builder().title(title).body(text).show();
    }
}
fn add(app: &AppHandle, files: Vec<PathBuf>) {
    app.state::<App>().waiting.lock().unwrap().extend(files);
    let _ = app.emit("added", ());
}

// ---- what the window can ask for -------------------------------------------------------------

/// The one door to the engine. It runs on a thread of its own, so the window never waits for it.
#[tauri::command(async)]
fn call(app: State<App>, cmd: String, args: Value) -> Result<Value> {
    app.engine.call(&cmd, args)
}

#[derive(Serialize)]
struct Started {
    version: String,
    add: Vec<PathBuf>,
    versions: Option<PathBuf>,
    rescue: bool,
    /// The window broke and this is the next one.
    redrawn: bool,
    admin: bool,
    /// The text size from Windows' settings, 100 to 225.
    text: u32,
    explorer: bool,
    background: bool,
    made_up: bool,
}
#[tauri::command]
fn started(app: State<App>, guard: State<update::Guard>) -> Started {
    guard.fine(&app.engine);
    Started {
        version: env!("CARGO_PKG_VERSION").into(),
        add: std::mem::take(&mut *app.waiting.lock().unwrap()),
        versions: app.versions.lock().unwrap().take(),
        rescue: app.rescue,
        redrawn: app.redrawn.swap(false, Ordering::Relaxed),
        admin: iterum_core::win::is_admin(),
        text: shell::text_size(),
        explorer: shell::explorer_is_on(),
        background: shell::in_background(&app.engine),
        made_up: std::env::var_os("ITERUM_MACHINE").is_some(),
    }
}
#[tauri::command]
fn shown(app: AppHandle) {
    // Started with Windows, it stays in the tray until somebody asks for it.
    if !app.state::<App>().quiet.load(Ordering::Relaxed) {
        shell::show(&app);
    }
}
/// Without `anyway` it only quits when nothing would be cut off.
#[tauri::command(async)]
fn quit(app: AppHandle, anyway: bool) -> bool {
    let a = app.state::<App>();
    if !anyway && (a.engine.is_needed() || a.unsaved.load(Ordering::Relaxed)) {
        return false;
    }
    quit_now(&app);
    true
}
pub fn quit_now(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let a = app.state::<App>();
        if a.quitting.swap(true, Ordering::Relaxed) {
            return;
        }
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.hide();
        }
        update::at_the_end(&app);
        a.engine.close();
        app.exit(0);
    });
}
/// Starts Iterum once more as administrator, to read an old drive. This one ends.
#[tauri::command(async)]
fn relaunch_admin(app: AppHandle) -> Result<()> {
    let a = app.state::<App>();
    if a.engine.is_needed() {
        return Err(Error::new(Code::WaitingOnItem, "wait until the work that is running is over, or stop it"));
    }
    shell::again_as_admin(a.engine.data())?;
    a.quitting.store(true, Ordering::Relaxed);
    a.engine.close();
    app.exit(0);
    Ok(())
}
#[tauri::command]
fn set_unsaved(app: State<App>, on: bool) {
    app.unsaved.store(on, Ordering::Relaxed);
}
/// While secrets are on the screen, screenshots and screen sharing show an empty window.
#[tauri::command]
fn set_private(app: AppHandle, on: bool) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_content_protected(on);
    }
}
#[tauri::command]
fn set_explorer(on: bool) -> Result<()> {
    shell::explorer(on)
}
/// Stays in the tray after the window is closed, and starts with Windows.
#[tauri::command]
fn set_background(app: AppHandle, on: bool) -> Result<()> {
    let a = app.state::<App>();
    a.engine.db().set("background", &on)?;
    if std::env::var_os("ITERUM_MACHINE").is_none() {
        shell::start_with_windows(on)?;
    }
    shell::tray(&app);
    Ok(())
}
/// The title bar wears the colour of the page.
#[tauri::command]
fn bar_colour(app: AppHandle, back: String, text: String, dark: bool) {
    shell::bar_colour(&app, &back, &text, dark);
}
