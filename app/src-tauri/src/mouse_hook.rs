//! Global low-level mouse hook (WH_MOUSE_LL). While enabled AND VS Code is the foreground
//! window, the configured side button (MB4=XBUTTON1=1 / MB5=XBUTTON2=2) is SWALLOWED and its
//! press shows the quick-reply palette at the cursor. Everywhere else the button passes through.

use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::OnceLock;
use tauri::AppHandle;

static ENABLED: AtomicBool = AtomicBool::new(false);
static BUTTON: AtomicU16 = AtomicU16::new(2); // default MB5 (XBUTTON2)
static TRIGGER_TX: OnceLock<std::sync::mpsc::Sender<isize>> = OnceLock::new();

/// Live-update the gate (called when the user changes the quick-reply settings).
pub fn update(enabled: bool, button_code: u16) {
    ENABLED.store(enabled, Ordering::Relaxed);
    BUTTON.store(button_code, Ordering::Relaxed);
}

/// Pure decision: should this xbutton event be swallowed (and, on down, trigger the palette)?
/// Extracted so the gating logic is unit-testable without Win32.
pub fn should_act(enabled: bool, configured: u16, pressed: u16, vscode_foreground: bool) -> bool {
    enabled && vscode_foreground && pressed == configured
}

#[cfg(windows)]
pub fn install(app: AppHandle, enabled: bool, button_code: u16) {
    update(enabled, button_code);
    let (tx, rx) = std::sync::mpsc::channel::<isize>();
    let _ = TRIGGER_TX.set(tx);

    // Receiver: turn each trigger into a palette show on the Tauri side.
    std::thread::spawn(move || {
        for hwnd in rx {
            crate::palette::request_show(&app, hwnd);
        }
    });

    // Hook thread: install WH_MOUSE_LL and pump messages (LL hooks require a message loop).
    std::thread::spawn(run_hook_thread);
}

#[cfg(not(windows))]
pub fn install(_app: AppHandle, enabled: bool, button_code: u16) {
    update(enabled, button_code);
}

#[cfg(windows)]
fn run_hook_thread() {
    use windows::Win32::Foundation::HINSTANCE;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetMessageW, SetWindowsHookExW, MSG, WH_MOUSE_LL,
    };
    unsafe {
        let hmod = GetModuleHandleW(None).unwrap_or_default();
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(hook_proc), HINSTANCE(hmod.0), 0);
        if hook.is_err() {
            eprintln!("mouse-alerts: failed to install WH_MOUSE_LL hook");
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            // LL hook callbacks are delivered while this thread pumps messages.
        }
    }
}

#[cfg(windows)]
unsafe extern "system" fn hook_proc(
    code: i32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, MSLLHOOKSTRUCT, WM_XBUTTONDOWN, WM_XBUTTONUP,
    };
    if code >= 0 {
        let msg = wparam.0 as u32;
        if msg == WM_XBUTTONDOWN || msg == WM_XBUTTONUP {
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let pressed = ((info.mouseData >> 16) & 0xFFFF) as u16; // XBUTTON1=1 / XBUTTON2=2
            let enabled = ENABLED.load(Ordering::Relaxed);
            let configured = BUTTON.load(Ordering::Relaxed);
            let vscode = enabled && pressed == configured
                && foreground::is_vscode_foreground(foreground::current_foreground().as_ref());
            if should_act(enabled, configured, pressed, vscode) {
                // Trigger on the DOWN edge only; swallow both edges so VS Code never sees them.
                if msg == WM_XBUTTONDOWN {
                    if let Some(h) = foreground::foreground_window_handle() {
                        if let Some(tx) = TRIGGER_TX.get() {
                            let _ = tx.send(h);
                        }
                    }
                }
                return LRESULT(1); // swallow
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acts_only_when_enabled_in_vscode_for_the_configured_button() {
        assert!(should_act(true, 2, 2, true));    // enabled, MB5, in VS Code → act
        assert!(!should_act(false, 2, 2, true));  // disabled
        assert!(!should_act(true, 2, 1, true));   // wrong button (MB4 pressed)
        assert!(!should_act(true, 2, 2, false));  // not in VS Code
        assert!(should_act(true, 1, 1, true));    // configured MB4, MB4 pressed
    }
}
