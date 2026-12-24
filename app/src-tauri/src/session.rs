//! Locks the vault when Windows locks or goes to sleep.

use iterum_core::engine::Engine;
use serde_json::json;
use std::sync::{Arc, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

static ENGINE: OnceLock<Arc<Engine>> = OnceLock::new();

unsafe extern "system" fn hear(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let away = (m == WM_WTSSESSION_CHANGE && matches!(w.0 as u32, WTS_SESSION_LOCK | WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT)) || (m == WM_POWERBROADCAST && w.0 as u32 == PBT_APMSUSPEND);
    if away && let Some(e) = ENGINE.get() {
        let _ = e.call("vault_lock", json!({}));
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// An unseen window of its own, because only windows are told about this.
pub fn watch(e: Arc<Engine>) {
    if ENGINE.set(e).is_err() {
        return;
    }
    let _ = std::thread::Builder::new().name("iterum-session".into()).spawn(|| unsafe {
        let Ok(me) = GetModuleHandleW(None) else { return };
        let class = WNDCLASSW { lpfnWndProc: Some(hear), hInstance: me.into(), lpszClassName: w!("IterumSession"), ..Default::default() };
        RegisterClassW(&class);
        let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("IterumSession"), w!("Iterum"), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, Some(me.into()), None) else { return };
        let _ = WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    });
}
