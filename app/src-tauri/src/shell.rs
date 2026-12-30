//! Tray, Explorer, starting with Windows, and other things around the window.

use crate::App;
use iterum_core::engine::Engine;
use iterum_core::format::{Code, Error, Result};
use iterum_core::hands::Here;
use serde_json::json;
use std::path::Path;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::Foundation::{COLORREF, CloseHandle, HWND};
use windows::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MB_YESNO, MESSAGEBOX_STYLE, MessageBoxW, SW_SHOWNORMAL};
use windows::core::{BOOL, HSTRING};
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Only for files.
const VERSIONS: &str = r"Software\Classes\*\shell\IterumVersions";
const MENUS: [&str; 2] = [r"Software\Classes\*\shell\Iterum", r"Software\Classes\Directory\shell\Iterum"];

pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
pub fn message(title: &str, text: &str) {
    ask(title, text, MB_OK | MB_ICONINFORMATION);
}
pub fn yes_or_no(title: &str, text: &str) -> bool {
    ask(title, text, MB_YESNO | MB_ICONINFORMATION) == 6
}
fn ask(title: &str, text: &str, how: MESSAGEBOX_STYLE) -> i32 {
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), how | MB_SETFOREGROUND).0 }
}

// ---- tray ------------------------------------------------------------------------------------

pub fn in_background(e: &Engine) -> bool {
    e.db().get("background").ok().flatten().unwrap_or(false)
}
/// The icon next to the clock, only for people who let Iterum stay.
pub fn tray(app: &AppHandle) {
    let on = in_background(&app.state::<App>().engine);
    match (app.tray_by_id("main"), on) {
        (Some(t), _) => {
            let _ = t.set_visible(on);
        }
        (None, false) => {}
        (None, true) => {
            let r = (|| {
                let items = [("open", "Open Iterum"), ("backup", "Back up now"), ("quit", "Quit")].map(|(id, t)| MenuItem::with_id(app, id, t, true, None::<&str>));
                let [a, b, c] = items;
                let menu = Menu::with_items(app, &[&a?, &b?, &c?])?;
                let mut t = TrayIconBuilder::with_id("main").tooltip("Iterum").menu(&menu).show_menu_on_left_click(false);
                if let Some(i) = app.default_window_icon() {
                    t = t.icon(i.clone());
                }
                t.on_menu_event(|app, e| match e.id.as_ref() {
                    "quit" => {
                        if app.state::<App>().engine.is_needed() {
                            show(app);
                            let _ = app.emit("closing", ());
                        } else {
                            crate::quit_now(app);
                        }
                    }
                    id => {
                        show(app);
                        if id == "backup" {
                            let _ = app.emit("go", "backups/new/run");
                        }
                    }
                })
                .on_tray_icon_event(|t, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        show(t.app_handle());
                    }
                })
                .build(app)
            })();
            if let Err(e) = r {
                app.state::<App>().engine.db().note("window", &format!("no tray icon: {e}"), false);
            }
        }
    }
}

// ---- Windows' own lists, all of this person only ---------------------------------------------

fn me() -> Result<String> {
    Ok(std::env::current_exe()?.display().to_string())
}
fn hkcu() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}
pub fn start_with_windows(on: bool) -> Result<()> {
    let k = hkcu().create_subkey(RUN)?.0;
    if on {
        k.set_value("Iterum", &format!("\"{}\" --hidden", me()?))?;
    } else if k.get_value::<String, _>("Iterum").is_ok() {
        k.delete_value("Iterum")?;
    }
    Ok(())
}
/// Somebody who had the entry before gets what a newer Iterum adds to it.
pub fn explorer_grows() {
    let ours = || Some(hkcu().open_subkey(format!(r"{}\command", MENUS[1])).ok()?.get_value::<String, _>("").ok()?.contains(&me().ok()?));
    if ours() == Some(true) && hkcu().open_subkey(VERSIONS).is_err() {
        let _ = explorer(true);
    }
}
pub fn explorer_is_on() -> bool {
    hkcu().open_subkey(MENUS[1]).is_ok()
}
/// “Add to Iterum” in the right-click menu of files and folders, and `.iterum` files that open here.
pub fn explorer(on: bool) -> Result<()> {
    let exe = me()?;
    for (m, title, how) in [(MENUS[0], "Add to Iterum", "--add"), (MENUS[1], "Add to Iterum", "--add"), (VERSIONS, "Earlier versions in Iterum", "--versions")] {
        if on {
            let k = hkcu().create_subkey(m)?.0;
            k.set_value("", &title)?;
            k.set_value("Icon", &format!("\"{exe}\""))?;
            hkcu().create_subkey(format!(r"{m}\command"))?.0.set_value("", &format!("\"{exe}\" {how} \"%1\""))?;
        } else if hkcu().open_subkey(m).is_ok() {
            hkcu().delete_subkey_all(m)?;
        }
    }
    if on {
        hkcu().create_subkey(r"Software\Classes\.iterum")?.0.set_value("", &"Iterum.Backup")?;
        let k = hkcu().create_subkey(r"Software\Classes\Iterum.Backup")?.0;
        k.set_value("", &"Iterum backup")?;
        hkcu().create_subkey(r"Software\Classes\Iterum.Backup\DefaultIcon")?.0.set_value("", &format!("\"{exe}\",0"))?;
        hkcu().create_subkey(r"Software\Classes\Iterum.Backup\shell\open\command")?.0.set_value("", &format!("\"{exe}\" \"%1\""))?;
    } else {
        for k in [r"Software\Classes\.iterum", r"Software\Classes\Iterum.Backup"] {
            if hkcu().open_subkey(k).is_ok() {
                hkcu().delete_subkey_all(k)?;
            }
        }
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}
/// “Text size” in Windows' accessibility settings.
pub fn text_size() -> u32 {
    hkcu().open_subkey(r"Software\Microsoft\Accessibility").and_then(|k| k.get_value("TextScaleFactor")).unwrap_or(100u32).clamp(100, 225)
}
pub fn bar_colour(app: &AppHandle, back: &str, text: &str, dark: bool) {
    let rgb = |s: &str| u32::from_str_radix(s.trim_start_matches('#'), 16).ok().map(|c| COLORREF((c & 0xff) << 16 | (c & 0xff00) | c >> 16));
    let (Some(w), Some(back), Some(text)) = (app.get_webview_window("main"), rgb(back), rgb(text)) else { return };
    let Ok(h) = w.hwnd() else { return };
    let h = HWND(h.0);
    unsafe {
        let dark = BOOL::from(dark);
        // Windows 10 knows only the last one of these. The others then change nothing.
        let _ = DwmSetWindowAttribute(h, DWMWA_CAPTION_COLOR, (&raw const back).cast(), 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_TEXT_COLOR, (&raw const text).cast(), 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4);
    }
}

// ---- starting again --------------------------------------------------------------------------

pub fn wait_for(pid: u32) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, 25_000);
            let _ = CloseHandle(p);
        }
    }
}
pub fn again_as_admin(data: &Path) -> Result<()> {
    let args = format!("--rescue --after {} --data \"{}\"", std::process::id(), data.display());
    let r = unsafe { ShellExecuteW(None, &HSTRING::from("runas"), &HSTRING::from(me()?), &HSTRING::from(args), None, SW_SHOWNORMAL) };
    if r.0 as usize > 32 { Ok(()) } else { Err(Error::new(Code::AdminRequired, "Windows did not get a yes, so nothing changed")) }
}

// ---- for the release workflow ----------------------------------------------------------------

/// Opens everything once in an empty folder and writes down what works. Exit code 0 means all of it.
pub fn self_test(to: &Path) -> i32 {
    let at = std::env::temp_dir().join(format!("iterum-self-test-{}", std::process::id()));
    let r = (|| -> Result<serde_json::Value> {
        let e = Engine::open(&at, Arc::new(Here::new()?), Box::new(|_, _| {}))?;
        let state = e.call("state", json!({}))?;
        let beside = std::env::current_exe()?.parent().map(Path::to_path_buf).unwrap_or_default();
        let there = |n: &str| beside.join(n).is_file();
        let v = json!({
            "version": env!("CARGO_PKG_VERSION"), "windows": state["windows"], "engine": true,
            "helper": there("iterum-helper.exe"), "helper_matches": iterum_core::admin::helper_is_ours(&beside.join("iterum-helper.exe")),
            "cli": there("iterum-cli.exe"), "recover": there("iterum-recover.exe"), "webview": tauri::webview_version().ok(),
        });
        e.close();
        Ok(v)
    })();
    let _ = std::fs::remove_dir_all(&at);
    let (v, code) = match r {
        Ok(v) => {
            let good = ["helper", "helper_matches", "cli", "recover"].iter().all(|k| v[k] == true) && v["webview"].is_string();
            (v, i32::from(!good))
        }
        Err(e) => (json!({ "error": e }), 1),
    };
    let _ = std::fs::write(to, format!("{v:#}"));
    code
}
