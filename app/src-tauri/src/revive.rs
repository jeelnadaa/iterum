//! The page of the window runs in processes of Microsoft's WebView2, and those can die on their own:
//! memory runs out, a graphics driver stumbles, an update of Edge goes wrong. The engine is not in
//! there and keeps working, so only the window has to come back.

use crate::{App, quit_now, shell};
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, WebviewWindow};
use webview2_com::Microsoft::Web::WebView2::Win32::{COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED, COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED};
use webview2_com::ProcessFailedEventHandler;

/// Three times in a minute is not bad luck any more.
const OFTEN: usize = 3;
static BROKE: Mutex<Vec<Instant>> = Mutex::new(vec![]);

/// Makes the window, now or once more.
pub fn window(app: &AppHandle) -> tauri::Result<()> {
    let config = &app.config().app.windows[0];
    // What the browser part keeps lies with everything else, so that two data folders never meet.
    let data = app.state::<App>().engine.data().join("window");
    let w = tauri::WebviewWindowBuilder::from_config(app, config)?.data_directory(data).build()?;
    watch(&w)
}

fn watch(w: &WebviewWindow) -> tauri::Result<()> {
    let app = w.app_handle().clone();
    w.with_webview(move |v| {
        let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let mut kind = Default::default();
            if let Some(a) = args {
                unsafe { a.ProcessFailedKind(&mut kind)? };
            }
            // Its other processes are started again by WebView2 itself.
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                let app = app.clone();
                let whole = kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED;
                std::thread::spawn(move || again(&app, whole));
            }
            Ok(())
        }));
        let mut token = 0;
        let r = unsafe { v.controller().CoreWebView2().and_then(|c| c.add_ProcessFailed(&handler, &mut token)) };
        if let Err(e) = r {
            eprintln!("The window can't be watched: {e}");
        }
    })
}

fn again(app: &AppHandle, whole: bool) {
    let a = app.state::<App>();
    if a.quitting.load(Ordering::Relaxed) {
        return;
    }
    let often = {
        let mut b = BROKE.lock().unwrap();
        b.retain(|t| t.elapsed() < Duration::from_secs(60));
        b.push(Instant::now());
        b.len() > OFTEN
    };
    a.engine.db().note("window", if whole { "The browser part of the window ended by itself" } else { "The page of the window ended by itself" }, false);
    if often {
        shell::message("Iterum’s window keeps breaking", "Iterum finishes what it is doing and then closes. Your backups are not affected.\n\nThe window needs the WebView2 runtime from Microsoft. If this happens again, repair it in Windows’ settings under Installed apps, or install Iterum with the offline installer.");
        while a.engine.is_busy() {
            std::thread::sleep(Duration::from_secs(1));
        }
        return quit_now(app);
    }
    let old = app.get_webview_window("main");
    let seen = old.as_ref().is_some_and(|w| w.is_visible().unwrap_or(true));
    a.quiet.store(!seen, Ordering::Relaxed);
    a.redrawn.store(true, Ordering::Relaxed);
    // Whatever was being typed or shown went with the page.
    a.unsaved.store(false, Ordering::Relaxed);
    let r = match old {
        Some(w) if !whole => w.set_content_protected(false).and_then(|_| w.reload()),
        old => {
            if let Some(w) = old {
                let _ = w.destroy();
            }
            for _ in 0..100 {
                if app.get_webview_window("main").is_none() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            window(app)
        }
    };
    if let Err(e) = r {
        shell::message("Iterum’s window can’t be opened again", &format!("{e}\n\nIterum finishes what it is doing and then closes. Your backups are not affected."));
        while a.engine.is_busy() {
            std::thread::sleep(Duration::from_secs(1));
        }
        quit_now(app);
    }
}
