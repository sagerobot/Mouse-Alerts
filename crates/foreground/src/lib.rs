#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundInfo {
    pub process_name: String,
    pub title: String,
}

pub fn is_vscode(process_name: &str) -> bool {
    process_name.eq_ignore_ascii_case("Code.exe")
}

pub fn title_matches_project(title: &str, project: &str) -> bool {
    !project.is_empty() && title.to_lowercase().contains(&project.to_lowercase())
}

/// Terminals that show the running program's title in their own, and only for the active tab.
const TERMINALS: [&str; 6] = [
    "WindowsTerminal.exe", "conhost.exe", "OpenConsole.exe", "wezterm-gui.exe", "alacritty.exe", "Code.exe",
];

/// Browsers and players: full screen, they show a video.
const VIDEO_APPS: [&str; 29] = [
    "chrome.exe", "msedge.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe", "arc.exe", "zen.exe",
    "chromium.exe", "thorium.exe", "librewolf.exe", "waterfox.exe", "floorp.exe", "discord.exe",
    "vlc.exe", "mpv.exe", "mpvnet.exe", "mpc-hc.exe", "mpc-hc64.exe", "mpc-be.exe", "mpc-be64.exe",
    "PotPlayer64.exe", "PotPlayerMini64.exe", "wmplayer.exe", "Microsoft.Media.Player.exe", "Plex.exe", "Plex HTPC.exe",
    "stremio.exe", "kodi.exe",
];

/// Whether a full-screen window of this program is a video rather than a game.
pub fn is_video_app(process_name: &str) -> bool {
    VIDEO_APPS.iter().any(|app| process_name.eq_ignore_ascii_case(app))
}

/// Whether the user is already looking at the agent: the foreground window is its project's VS Code
/// window, or the terminal tab titled `window_title` (empty when the agent didn't say).
pub fn is_watching(fg: Option<&ForegroundInfo>, project: &str, window_title: &str) -> bool {
    is_matching_vscode(fg, project)
        || matches!(fg, Some(info)
            if TERMINALS.iter().any(|t| info.process_name.eq_ignore_ascii_case(t))
                && title_matches_project(&info.title, window_title))
}

/// True when the foreground window is the matching project's VS Code window.
pub fn is_matching_vscode(fg: Option<&ForegroundInfo>, project: &str) -> bool {
    matches!(fg, Some(info) if is_vscode(&info.process_name) && title_matches_project(&info.title, project))
}

/// The single cached project whose name appears (case-insensitively) in `title`. None for
/// zero or 2+ matches — an ambiguous title must fall back rather than guess. Pure → unit-tested.
pub fn match_project_by_title(title: &str, projects: &[String]) -> Option<String> {
    let mut it = projects.iter().filter(|p| !p.is_empty() && title_matches_project(title, p));
    match (it.next(), it.next()) {
        (Some(p), None) => Some(p.clone()),
        _ => None,
    }
}

/// Title of an arbitrary window handle (for resolving which project's VS Code window the
/// quick-reply trigger fired over). Best-effort; `None` on any failure.
#[cfg(windows)]
pub fn window_title(hwnd: isize) -> Option<String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowTextW;
    unsafe {
        let h = HWND(hwnd as *mut core::ffi::c_void);
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(h, &mut buf);
        if n == 0 { return None; }
        Some(String::from_utf16_lossy(&buf[..n as usize]))
    }
}

#[cfg(not(windows))]
pub fn window_title(_hwnd: isize) -> Option<String> { None }

/// True when the foreground window belongs to VS Code (`Code.exe`), regardless of project.
/// The quick-reply palette is not project-specific, so any VS Code window qualifies.
pub fn is_vscode_foreground(fg: Option<&ForegroundInfo>) -> bool {
    matches!(fg, Some(info) if is_vscode(&info.process_name))
}

/// Map a configured trigger-button name to its Win32 XBUTTON code: 1 = MB4 (XBUTTON1),
/// 2 = MB5 (XBUTTON2). Unknown values default to MB5. Pure → unit-tested everywhere.
pub fn trigger_button_code(name: &str) -> u16 {
    match name.to_lowercase().as_str() {
        "mb4" | "xbutton1" => 1,
        _ => 2,
    }
}

/// A pixel rectangle in virtual-screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// True when `(cx, cy)` lies outside `rect` expanded by `buffer` px on every side.
/// Hovering on or within `buffer` of the box counts as "inside" (keeps it up).
pub fn cursor_outside(cx: i32, cy: i32, rect: Rect, buffer: i32) -> bool {
    cx < rect.left - buffer
        || cx > rect.right + buffer
        || cy < rect.top - buffer
        || cy > rect.bottom + buffer
}

/// True when `rect` has a meaningful overlap (>= 48px in both axes, enough to see and click)
/// with at least one of `monitors`. Used after showing the alert box to detect a window left
/// at coordinates that no longer map to a live monitor (DisplayPort monitors detach while the
/// displays sleep, so a stale position can point at a monitor that no longer exists). An empty
/// `monitors` list means enumeration itself failed — report visible rather than relocate blind.
pub fn rect_on_any_monitor(rect: Rect, monitors: &[Rect]) -> bool {
    const MIN_OVERLAP: i32 = 48;
    if monitors.is_empty() {
        return true;
    }
    monitors.iter().any(|m| {
        let w = rect.right.min(m.right) - rect.left.max(m.left);
        let h = rect.bottom.min(m.bottom) - rect.top.max(m.top);
        w >= MIN_OVERLAP && h >= MIN_OVERLAP
    })
}

/// True when `window` covers `monitor`'s full bounds (real fullscreen). A merely *maximized*
/// window stops at the work area (taskbar still visible), so its bottom/right fall short and it
/// returns false. `<=`/`>=` (not `==`) so windows that overshoot the monitor edge still count.
pub fn rect_is_fullscreen(window: Rect, monitor: Rect) -> bool {
    window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom
}

/// How long ago the user last touched the mouse or keyboard.
#[cfg(windows)]
pub fn idle() -> std::time::Duration {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut last = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    let ms = unsafe { if GetLastInputInfo(&mut last).as_bool() { GetTickCount().wrapping_sub(last.dwTime) } else { 0 } };
    std::time::Duration::from_millis(ms.into())
}

#[cfg(not(windows))]
pub fn idle() -> std::time::Duration { std::time::Duration::ZERO }

/// Current mouse position in virtual-screen pixels. Thread-safe (`GetCursorPos`).
#[cfg(windows)]
pub fn cursor_position() -> Option<(i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    unsafe {
        let mut p = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut p).is_ok() {
            Some((p.x, p.y))
        } else {
            None
        }
    }
}

#[cfg(windows)]
pub fn current_foreground() -> Option<ForegroundInfo> {
    window_info(foreground_window_handle()?)
}

/// The title of window `hwnd`, and the program it belongs to.
#[cfg(windows)]
fn window_info(hwnd: isize) -> Option<ForegroundInfo> {
    use windows::Win32::Foundation::{CloseHandle, HWND, MAX_PATH};
    use windows::Win32::System::ProcessStatus::GetModuleFileNameExW;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowTextW, GetWindowThreadProcessId,
    };

    unsafe {
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        let mut title_buf = [0u16; 512];
        let n = GetWindowTextW(hwnd, &mut title_buf);
        let title = String::from_utf16_lossy(&title_buf[..n as usize]);

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return Some(ForegroundInfo { process_name: String::new(), title });
        }

        let handle = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid).ok()?;
        let mut path_buf = [0u16; MAX_PATH as usize];
        let len = GetModuleFileNameExW(handle, None, &mut path_buf);
        let _ = CloseHandle(handle);
        let full = String::from_utf16_lossy(&path_buf[..len as usize]);
        let process_name = full.rsplit(['\\', '/']).next().unwrap_or("").to_string();

        Some(ForegroundInfo { process_name, title })
    }
}

/// When process `pid` started (in 100 ns units), or `None` if it isn't running.
#[cfg(windows)]
pub fn process_started(pid: u32) -> Option<u64> {
    use windows::Win32::Foundation::{CloseHandle, FILETIME, STILL_ACTIVE};
    use windows::Win32::System::Threading::{
        GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let [mut started, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
        let mut code = 0;
        let read = GetProcessTimes(handle, &mut started, &mut exited, &mut kernel, &mut user)
            .and_then(|()| GetExitCodeProcess(handle, &mut code));
        let _ = CloseHandle(handle);
        (read.is_ok() && code == STILL_ACTIVE.0 as u32)
            .then(|| (started.dwHighDateTime as u64) << 32 | started.dwLowDateTime as u64)
    }
}

/// The process that started this one.
#[cfg(windows)]
pub fn parent_process() -> Option<u32> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W { dwSize: core::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut next = Process32FirstW(all, &mut entry);
        while next.is_ok() && entry.th32ProcessID != std::process::id() {
            next = Process32NextW(all, &mut entry);
        }
        let _ = CloseHandle(all);
        next.is_ok().then_some(entry.th32ParentProcessID)
    }
}

/// The window an agent runs in, by the same signs as [`is_watching`]: a terminal only has the title of
/// its active tab, so one in a background tab can't be found.
#[cfg(windows)]
pub fn find_terminal(project: &str, title: &str) -> Option<isize> {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, IsWindowVisible};
    struct Search<'a> { project: &'a str, title: &'a str, found: Option<isize> }
    unsafe extern "system" fn check(hwnd: HWND, search: LPARAM) -> BOOL {
        let search = &mut *(search.0 as *mut Search);
        let window = hwnd.0 as isize;
        if IsWindowVisible(hwnd).as_bool() && is_watching(window_info(window).as_ref(), search.project, search.title) {
            search.found = Some(window);
        }
        BOOL(search.found.is_none() as i32)
    }
    let mut search = Search { project, title, found: None };
    // Stopping early counts as an error.
    let _ = unsafe { EnumWindows(Some(check), LPARAM(&mut search as *mut Search as isize)) };
    search.found
}

/// Whether the user is in a full-screen window (a game or video, not the desktop) that covers the
/// point (`x`, `y`).
#[cfg(windows)]
pub fn fullscreen_at(x: i32, y: i32) -> bool {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowRect};
    let Some(window) = foreground_window_handle().filter(|h| is_fullscreen(*h)) else { return false };
    let hwnd = HWND(window as *mut core::ffi::c_void);
    let mut rect = RECT::default();
    let mut class = [0u16; 64];
    let length = unsafe {
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return false;
        }
        GetClassNameW(hwnd, &mut class) as usize
    };
    let desktop = ["Progman", "WorkerW"].contains(&String::from_utf16_lossy(&class[..length]).as_str());
    !desktop && (rect.left..rect.right).contains(&x) && (rect.top..rect.bottom).contains(&y)
}

/// Raw HWND of the current foreground window as an `isize` (so it can be stashed across
/// threads and handed back to `is_fullscreen`/`exit_fullscreen`). `None` if there is none.
#[cfg(windows)]
pub fn foreground_window_handle() -> Option<isize> {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() { None } else { Some(hwnd.0 as isize) }
    }
}

/// True if the window for `hwnd` covers its monitor's full bounds (see `rect_is_fullscreen`).
#[cfg(windows)]
pub fn is_fullscreen(hwnd: isize) -> bool {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    unsafe {
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        let mut wr = RECT::default();
        if GetWindowRect(hwnd, &mut wr).is_err() {
            return false;
        }
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: core::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return false;
        }
        let window = Rect { left: wr.left, top: wr.top, right: wr.right, bottom: wr.bottom };
        let m = mi.rcMonitor;
        let monitor = Rect { left: m.left, top: m.top, right: m.right, bottom: m.bottom };
        rect_is_fullscreen(window, monitor)
    }
}

/// Whether Shift is down right now, whichever window has the keyboard.
#[cfg(windows)]
pub fn shift_held() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
    unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 }
}

/// Send a single key tap (down+up) to whatever has focus, via the system input queue.
#[cfg(windows)]
unsafe fn tap_key(vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    };
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, ..Default::default() } },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: vk, dwFlags: KEYEVENTF_KEYUP, ..Default::default() },
            },
        },
    ];
    SendInput(&inputs, core::mem::size_of::<INPUT>() as i32);
}

/// True if an SMTC session's `SourceAppUserModelId` belongs to Spotify — the desktop
/// `Spotify.exe` or the Store `...SpotifyMusic...!Spotify` AUMID. Case-insensitive substring
/// so it covers both without an exact-id table; pure so it is unit-tested on every platform.
pub fn is_spotify_app_id(id: &str) -> bool {
    id.to_lowercase().contains("spotify")
}

/// Pause the current media session, but only if it is actively `Playing`. Never starts playback
/// (unlike the `VK_MEDIA_PLAY_PAUSE` toggle). Skips the session when `keep_spotify` is true and it
/// belongs to Spotify. Best-effort: any WinRT failure (no session, denied, etc.) simply does
/// nothing — we never fall back to a blind toggle, since that toggle is the bug this replaces.
/// Returns `true` iff a Playing→Paused transition actually happened, so callers (the auto-pause
/// path) can gate "we own this pause, resume it on ignore" on a real state change rather than
/// unconditionally — otherwise a box appearing over media the user already paused themselves
/// would get resumed later, which is wrong.
#[cfg(windows)]
pub fn pause_active_media(keep_spotify: bool) -> bool {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as SessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
    };
    // Closure so `?` short-circuits to a swallowed error. `GetCurrentSession` yields no usable
    // session when nothing is registered; that surfaces as an Err here and is ignored.
    (|| -> windows::core::Result<bool> {
        let manager = SessionManager::RequestAsync()?.get()?;
        let session = manager.GetCurrentSession()?;
        if keep_spotify {
            if let Ok(id) = session.SourceAppUserModelId() {
                if is_spotify_app_id(&id.to_string()) {
                    return Ok(false);
                }
            }
        }
        if session.GetPlaybackInfo()?.PlaybackStatus()? == PlaybackStatus::Playing {
            return Ok(session.TryPauseAsync()?.get()?);
        }
        Ok(false)
    })()
    .unwrap_or(false)
}

#[cfg(not(windows))]
pub fn pause_active_media(_keep_spotify: bool) -> bool {
    false
}

/// Resume the current media session, but only if it is actively `Paused`. Mirrors
/// `pause_active_media`'s WinRT session lookup and Spotify skip, just checking the opposite
/// playback status and calling `TryPlayAsync`. Best-effort: any WinRT failure is a silent no-op.
#[cfg(windows)]
pub fn resume_active_media(keep_spotify: bool) {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as SessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
    };
    let _ = (|| -> windows::core::Result<()> {
        let manager = SessionManager::RequestAsync()?.get()?;
        let session = manager.GetCurrentSession()?;
        if keep_spotify {
            if let Ok(id) = session.SourceAppUserModelId() {
                if is_spotify_app_id(&id.to_string()) {
                    return Ok(());
                }
            }
        }
        if session.GetPlaybackInfo()?.PlaybackStatus()? == PlaybackStatus::Paused {
            session.TryPlayAsync()?.get()?;
        }
        Ok(())
    })();
}

#[cfg(not(windows))]
pub fn resume_active_media(_keep_spotify: bool) {}

/// Manually toggle the current media session from the box's pause/play button: `Playing` →
/// `TryPauseAsync`, `Paused` → `TryPlayAsync`. Mirrors `pause_active_media`/`resume_active_media`'s
/// WinRT session lookup and Spotify skip exactly, just branching on whichever status is current
/// instead of asserting one. Best-effort: any WinRT failure is a silent no-op.
#[cfg(windows)]
pub fn toggle_active_media(keep_spotify: bool) {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as SessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
    };
    let _ = (|| -> windows::core::Result<()> {
        let manager = SessionManager::RequestAsync()?.get()?;
        let session = manager.GetCurrentSession()?;
        if keep_spotify {
            if let Ok(id) = session.SourceAppUserModelId() {
                if is_spotify_app_id(&id.to_string()) {
                    return Ok(());
                }
            }
        }
        match session.GetPlaybackInfo()?.PlaybackStatus()? {
            PlaybackStatus::Playing => { session.TryPauseAsync()?.get()?; }
            PlaybackStatus::Paused => { session.TryPlayAsync()?.get()?; }
            _ => {}
        }
        Ok(())
    })();
}

#[cfg(not(windows))]
pub fn toggle_active_media(_keep_spotify: bool) {}

/// A video or song that an app has on, playing or paused.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Media {
    /// Whose it is, as Windows calls the app.
    pub app: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Where it plays, if that is a place we know.
    pub site: Option<&'static str>,
}

/// The site whose page shows `title`, by the titles of the open windows. A browser doesn't say which of
/// its pages is playing, and only names the page in front.
fn site_showing(title: &str, windows: &[String]) -> Option<&'static str> {
    const SITES: [&str; 3] = ["youtube", "twitch", "netflix"];
    let title = title.trim();
    if title.is_empty() {
        return None;
    }
    windows.iter().filter_map(|w| w.split_once(title)).find_map(|(before, after)| {
        let rest = format!("{before} {after}").to_lowercase();
        SITES.into_iter().find(|site| rest.contains(site))
    })
}

#[cfg(windows)]
fn window_titles() -> Vec<String> {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, IsWindowVisible};
    unsafe extern "system" fn add(hwnd: HWND, titles: LPARAM) -> BOOL {
        if IsWindowVisible(hwnd).as_bool() {
            (*(titles.0 as *mut Vec<String>)).extend(window_title(hwnd.0 as isize));
        }
        BOOL(1)
    }
    let mut titles = Vec::new();
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&mut titles as *mut Vec<String> as isize)) };
    titles
}

/// What plays now, or else what was on last.
#[cfg(windows)]
pub fn now_playing() -> Option<Media> {
    use std::sync::Mutex;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as SessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
    };
    /// The title last seen on a site's page, for when another page is in front of it.
    static SEEN: Mutex<Option<(String, &'static str)>> = Mutex::new(None);

    let is_playing = |s: &Session| s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|s| s == PlaybackStatus::Playing);
    (|| -> windows::core::Result<Media> {
        let manager = SessionManager::RequestAsync()?.get()?;
        let current = manager.GetCurrentSession()?;
        let session = if is_playing(&current) { current } else {
            manager.GetSessions()?.into_iter().find(is_playing).unwrap_or(current)
        };
        let properties = session.TryGetMediaPropertiesAsync()?.get()?;
        let app = session.SourceAppUserModelId()?.to_string();
        let title = properties.Title()?.to_string();
        let site = if is_spotify_app_id(&app) { Some("spotify") } else {
            let mut seen = SEEN.lock().unwrap();
            if let Some(site) = site_showing(&title, &window_titles()) {
                *seen = Some((title.clone(), site));
            }
            seen.as_ref().filter(|(of, _)| *of == title).map(|(_, site)| *site)
        };
        Ok(Media { app, title, artist: properties.Artist()?.to_string(), playing: is_playing(&session), site })
    })().ok()
}

#[cfg(not(windows))]
pub fn now_playing() -> Option<Media> { None }

#[cfg(windows)]
fn media_of(app: &str) -> windows::core::Result<windows::Media::Control::GlobalSystemMediaTransportControlsSession> {
    let manager = windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.get()?;
    manager.GetSessions()?.into_iter().find(|s| s.SourceAppUserModelId().is_ok_and(|id| id == app))
        .ok_or_else(windows::core::Error::empty)
}

/// The picture that goes with what `app` has on.
#[cfg(windows)]
pub fn media_art(app: &str) -> Option<Vec<u8>> {
    use windows::Storage::Streams::DataReader;
    (|| -> windows::core::Result<Vec<u8>> {
        let stream = media_of(app)?.TryGetMediaPropertiesAsync()?.get()?.Thumbnail()?.OpenReadAsync()?.get()?;
        let reader = DataReader::CreateDataReader(&stream)?;
        let mut bytes = vec![0; reader.LoadAsync(stream.Size()? as u32)?.get()? as usize];
        reader.ReadBytes(&mut bytes)?;
        Ok(bytes)
    })().ok().filter(|bytes| !bytes.is_empty())
}

#[cfg(not(windows))]
pub fn media_art(_app: &str) -> Option<Vec<u8>> { None }

/// Pause what `app` has on, or go on with it.
#[cfg(windows)]
pub fn play_or_pause(app: &str) {
    let _ = (|| media_of(app)?.TryTogglePlayPauseAsync()?.get())();
}

#[cfg(not(windows))]
pub fn play_or_pause(_app: &str) {}

/// Bring `hwnd` to the foreground and wait until it really is there. Windows can refuse or delay
/// the switch, and keystrokes go to whatever has focus, so nothing may be typed on a `false`.
#[cfg(windows)]
unsafe fn focus_confirmed(hwnd: isize) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};
    let target = HWND(hwnd as *mut core::ffi::c_void);
    let _ = SetForegroundWindow(target);
    for _ in 0..25 {
        if GetForegroundWindow() == target {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

/// Bring `hwnd` to the foreground (used to return focus after answering). Best-effort.
#[cfg(windows)]
pub fn focus_window(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    unsafe { let _ = SetForegroundWindow(HWND(hwnd as *mut core::ffi::c_void)); }
}

#[cfg(not(windows))]
pub fn focus_window(_hwnd: isize) {}

/// Move and resize `hwnd` in one go, so it doesn't jump in between. In physical px.
#[cfg(windows)]
pub fn place_window(hwnd: isize, (x, y): (i32, i32), (width, height): (u32, u32)) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    unsafe { let _ = SetWindowPos(hwnd, None, x, y, width as i32, height as i32, SWP_NOACTIVATE | SWP_NOZORDER); }
}

#[cfg(not(windows))]
pub fn place_window(_hwnd: isize, _at: (i32, i32), _size: (u32, u32)) {}

/// Bring `hwnd` to the foreground and send it Esc, to drop a fullscreen video back to windowed.
/// `SetForegroundWindow` is allowed here because the caller fires this right after the user
/// clicked our box, so our process holds the last-input privilege Windows requires.
#[cfg(windows)]
pub fn exit_fullscreen(hwnd: isize) {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
    unsafe {
        if focus_confirmed(hwnd) {
            tap_key(VK_ESCAPE);
        }
    }
}

/// Restore focus to `hwnd`, type `text` as Unicode keystrokes, then optionally press Enter.
/// Used by the quick-reply palette after the user clicks a response. Does NOT touch the
/// clipboard. `SetForegroundWindow` is allowed because this fires right after our palette
/// click (our process holds the last-input privilege). Types nothing if `hwnd` didn't get focus.
#[cfg(windows)]
pub fn type_text(hwnd: isize, text: &str, press_enter: bool) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_RETURN,
    };
    unsafe {
        if !focus_confirmed(hwnd) {
            return;
        }
        for unit in text.encode_utf16() {
            let inputs = [
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 { ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0), wScan: unit, dwFlags: KEYEVENTF_UNICODE,
                        ..Default::default()
                    } },
                },
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 { ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0), wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP, ..Default::default()
                    } },
                },
            ];
            SendInput(&inputs, core::mem::size_of::<INPUT>() as i32);
        }
        if press_enter {
            tap_key(VK_RETURN);
        }
    }
}

/// Backspaces per typed newline. `type_append` types '\' + Enter (Claude Code's quick-escape),
/// which leaves ONE newline character in the input buffer. If manual testing shows the '\'
/// survives in the buffer too, bump this to 2 — it is the single knob the undo math turns on.
pub const NEWLINE_BACKSPACES: usize = 1;

/// How many Backspace presses erase exactly the text `type_append` typed. Pure → unit-tested.
pub fn backspace_count(appended: &str) -> usize {
    appended.chars()
        .map(|c| if c == '\n' { NEWLINE_BACKSPACES } else { 1 })
        .sum()
}

/// Capture the Claude Code draft: focus `hwnd`, type one throwaway SPACE, then Esc Esc
/// (Claude Code clears the input and saves the draft to ~/.claude/history.jsonl), Up
/// (restores it, image chips included — verified empirically 2026-07-22), and Backspace
/// (removes the space, restoring the draft exactly).
///
/// The space is load-bearing twice over: Claude Code SKIPS the history save when the draft
/// is identical to the previous history entry (field-observed 2026-07-23 — re-enhancing an
/// unchanged draft after an undo captured nothing), and it also guarantees the input is
/// never empty when Esc Esc fires (an empty-input Esc Esc opens the rewind menu instead).
/// The saved entry therefore carries one trailing space; the daemon trims it before use.
///
/// Pacing sleeps let the TUI process each step; callers run this on a blocking thread.
/// `SetForegroundWindow` is legal here because the palette click granted us the
/// last-input privilege.
#[cfg(windows)]
pub fn capture_draft_keys(hwnd: isize) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_ESCAPE, VK_SPACE, VK_UP};
    unsafe {
        if !focus_confirmed(hwnd) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
        tap_key(VK_SPACE);
        std::thread::sleep(std::time::Duration::from_millis(50));
        tap_key(VK_ESCAPE);
        std::thread::sleep(std::time::Duration::from_millis(60));
        tap_key(VK_ESCAPE);
        std::thread::sleep(std::time::Duration::from_millis(160));
        tap_key(VK_UP);
        std::thread::sleep(std::time::Duration::from_millis(60));
        tap_key(VK_BACK);
    }
}

#[cfg(not(windows))]
pub fn capture_draft_keys(_hwnd: isize) {}

/// Focus `hwnd` and type `text` WITHOUT ever submitting: '\n' is typed as a literal '\' then
/// Enter (Claude Code's works-in-all-terminals quick-escape newline; Ctrl+J is eaten by VS
/// Code's toggle-panel binding). No trailing Enter — the user reviews and submits themselves.
#[cfg(windows)]
pub fn type_append(hwnd: isize, text: &str) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
        KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_RETURN,
    };
    unsafe {
        if !focus_confirmed(hwnd) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
        let send_unit = |unit: u16| {
            let inputs = [
                INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0), wScan: unit, dwFlags: KEYEVENTF_UNICODE, ..Default::default() } } },
                INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0), wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP, ..Default::default() } } },
            ];
            SendInput(&inputs, core::mem::size_of::<INPUT>() as i32);
        };
        for c in text.chars() {
            if c == '\n' {
                send_unit('\\' as u16);
                std::thread::sleep(std::time::Duration::from_millis(20));
                tap_key(VK_RETURN);
                std::thread::sleep(std::time::Duration::from_millis(20));
            } else {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) { send_unit(*unit); }
            }
        }
    }
}

#[cfg(not(windows))]
pub fn type_append(_hwnd: isize, _text: &str) {}

/// Focus `hwnd` and press Backspace `n` times — the exact inverse of a `type_append` (count
/// from `backspace_count`). Backspace on an already-empty input is a harmless no-op.
#[cfg(windows)]
pub fn send_backspaces(hwnd: isize, n: usize) {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_BACK;
    unsafe {
        if !focus_confirmed(hwnd) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
        for _ in 0..n {
            tap_key(VK_BACK);
        }
    }
}

#[cfg(not(windows))]
pub fn send_backspaces(_hwnd: isize, _n: usize) {}

/// Best-effort: focus `hwnd` and press Esc once (closes a dialog our Esc Esc may have opened
/// when the input turned out to be empty).
#[cfg(windows)]
pub fn capture_esc(hwnd: isize) {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
    unsafe {
        if !focus_confirmed(hwnd) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
        tap_key(VK_ESCAPE);
    }
}

#[cfg(not(windows))]
pub fn capture_esc(_hwnd: isize) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn fg(proc: &str, title: &str) -> ForegroundInfo {
        ForegroundInfo { process_name: proc.into(), title: title.into() }
    }

    #[test]
    fn vscode_detected_case_insensitively() {
        assert!(is_vscode("Code.exe"));
        assert!(is_vscode("code.exe"));
        assert!(!is_vscode("chrome.exe"));
    }

    #[test]
    fn tells_videos_from_games() {
        assert!(is_video_app("Firefox.exe") && is_video_app("vlc.exe"));
        assert!(!is_video_app("Wow.exe") && !is_video_app(""));
    }

    #[test]
    fn title_match_is_case_insensitive_substring() {
        assert!(title_matches_project("main.rs — Mouse Alerts — Visual Studio Code", "Mouse Alerts"));
        assert!(!title_matches_project("Other Repo — Visual Studio Code", "Mouse Alerts"));
    }

    #[test]
    fn suppress_only_when_same_project_vscode_is_foreground() {
        // Same project's VS Code in front → do NOT show.
        assert!(is_watching(Some(&fg("Code.exe", "x — Mouse Alerts — Visual Studio Code")), "Mouse Alerts", ""));
        // A DIFFERENT project's VS Code in front → show (direct the user over).
        assert!(!is_watching(Some(&fg("Code.exe", "y — Other Repo — Visual Studio Code")), "Mouse Alerts", ""));
        // A browser/video in front → show.
        assert!(!is_watching(Some(&fg("chrome.exe", "YouTube")), "Mouse Alerts", ""));
        // Unknown foreground → show (safe direction).
        assert!(!is_watching(None, "Mouse Alerts", "Fix the login"));
    }

    #[test]
    fn a_terminal_counts_only_while_this_sessions_tab_is_in_front() {
        let tab = |title: &str| Some(fg("WindowsTerminal.exe", title));
        assert!(is_watching(tab("π > Fix the login").as_ref(), "app", "Fix the login"));
        assert!(!is_watching(tab("π ⠙ Something else").as_ref(), "app", "Fix the login"));
        assert!(!is_watching(tab("app").as_ref(), "app", "")); // the agent didn't say
        assert!(!is_watching(Some(&fg("chrome.exe", "Fix the login - Search")), "app", "Fix the login"));
    }

    #[test]
    fn is_matching_vscode_needs_the_project_in_the_title() {
        assert!(is_matching_vscode(Some(&fg("Code.exe", "a — Mouse Alerts — Visual Studio Code")), "Mouse Alerts"));
        assert!(!is_matching_vscode(Some(&fg("Code.exe", "Other Repo — Visual Studio Code")), "Mouse Alerts"));
        assert!(!is_matching_vscode(Some(&fg("chrome.exe", "Mouse Alerts")), "Mouse Alerts"));
        assert!(!is_matching_vscode(None, "Mouse Alerts"));
    }

    #[test]
    fn cursor_outside_respects_the_buffer() {
        let r = Rect { left: 100, top: 100, right: 300, bottom: 200 };
        // Inside the rect → not outside.
        assert!(!cursor_outside(150, 150, r, 40));
        // Just past the right edge but within the 40px buffer → still "inside".
        assert!(!cursor_outside(330, 150, r, 40));
        assert!(!cursor_outside(300 + 40, 200 + 40, r, 40)); // exactly on the buffer edge
        // Beyond the buffer on each side → outside.
        assert!(cursor_outside(300 + 41, 150, r, 40)); // right
        assert!(cursor_outside(100 - 41, 150, r, 40)); // left
        assert!(cursor_outside(150, 100 - 41, r, 40)); // top
        assert!(cursor_outside(150, 200 + 41, r, 40)); // bottom
    }

    #[test]
    fn box_on_monitor_requires_a_meaningful_overlap() {
        let primary = Rect { left: 0, top: 0, right: 3440, bottom: 1440 };
        let top = Rect { left: 465, top: -1440, right: 3025, bottom: 0 };
        let monitors = [primary, top];
        let boxr = |l: i32, t: i32| Rect { left: l, top: t, right: l + 420, bottom: t + 233 };

        // Fully on the primary / the top monitor → visible.
        assert!(rect_on_any_monitor(boxr(1500, 600), &monitors));
        assert!(rect_on_any_monitor(boxr(800, -900), &monitors));
        // Straddling the seam between the two → visible.
        assert!(rect_on_any_monitor(boxr(1500, -100), &monitors));
        // Parked at the warm-up position / on a detached monitor's old coords → NOT visible.
        assert!(!rect_on_any_monitor(boxr(-32000, -32000), &monitors));
        assert!(!rect_on_any_monitor(boxr(5000, 600), &monitors));
        // Only a sliver (< the 48px minimum) peeking onto a monitor → NOT visible.
        assert!(!rect_on_any_monitor(boxr(-420 + 20, 600), &monitors));
        assert!(!rect_on_any_monitor(boxr(1500, 1440 - 20), &monitors));
        // No monitors known (enumeration failed) → treat as visible; never relocate blind.
        assert!(rect_on_any_monitor(boxr(1500, 600), &[]));
    }

    #[test]
    fn fullscreen_means_window_covers_the_whole_monitor() {
        let monitor = Rect { left: 0, top: 0, right: 1920, bottom: 1080 };
        // Exact monitor coverage → fullscreen.
        assert!(rect_is_fullscreen(Rect { left: 0, top: 0, right: 1920, bottom: 1080 }, monitor));
        // Slight overshoot (some fullscreen windows extend past edges) → still fullscreen.
        assert!(rect_is_fullscreen(Rect { left: -1, top: -1, right: 1921, bottom: 1081 }, monitor));
        // Maximized: taskbar (48px) still visible, so bottom stops short → NOT fullscreen.
        assert!(!rect_is_fullscreen(Rect { left: 0, top: 0, right: 1920, bottom: 1032 }, monitor));
        // A small windowed video → NOT fullscreen.
        assert!(!rect_is_fullscreen(Rect { left: 100, top: 100, right: 900, bottom: 600 }, monitor));
    }

    #[test]
    fn a_site_counts_only_when_its_window_shows_what_plays() {
        let windows = ["(3) Cheese Heist 👀 - YouTube — Mozilla Firefox".to_string(), "The youtube of cheese - Notes".into()];
        assert_eq!(site_showing("Cheese Heist 👀", &windows), Some("youtube"));
        assert_eq!(site_showing("Another song", &windows), None);
        assert_eq!(site_showing("The youtube of cheese", &windows), None); // only in the title of the video itself
        assert_eq!(site_showing("", &windows), None);
    }

    #[test]
    fn spotify_app_id_matches_desktop_and_store_case_insensitive() {
        assert!(is_spotify_app_id("Spotify.exe"));
        assert!(is_spotify_app_id("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
        assert!(is_spotify_app_id("SPOTIFY.EXE"));
        assert!(!is_spotify_app_id("chrome.exe"));
        assert!(!is_spotify_app_id("msedge.exe"));
        assert!(!is_spotify_app_id(""));
    }

    #[test]
    fn vscode_foreground_ignores_project() {
        assert!(is_vscode_foreground(Some(&fg("Code.exe", "anything"))));
        assert!(is_vscode_foreground(Some(&fg("code.exe", "Other Repo — Visual Studio Code"))));
        assert!(!is_vscode_foreground(Some(&fg("chrome.exe", "YouTube"))));
        assert!(!is_vscode_foreground(None));
    }

    #[test]
    fn trigger_button_code_maps_names() {
        assert_eq!(trigger_button_code("mb5"), 2);
        assert_eq!(trigger_button_code("MB5"), 2);
        assert_eq!(trigger_button_code("mb4"), 1);
        assert_eq!(trigger_button_code("xbutton1"), 1);
        assert_eq!(trigger_button_code("garbage"), 2); // default → MB5
    }

    #[test]
    fn match_project_by_title_unique_match_wins() {
        let projects = vec!["Mouse Alerts".to_string(), "other-proj".to_string()];
        assert_eq!(
            match_project_by_title("main.rs - Mouse Alerts - Visual Studio Code", &projects),
            Some("Mouse Alerts".to_string())
        );
    }

    #[test]
    fn match_project_by_title_is_case_insensitive() {
        let projects = vec!["mouse alerts".to_string()];
        assert_eq!(
            match_project_by_title("MOUSE ALERTS - Visual Studio Code", &projects),
            Some("mouse alerts".to_string())
        );
    }

    #[test]
    fn match_project_by_title_none_when_no_or_multiple_matches() {
        let projects = vec!["alpha".to_string(), "alph".to_string()];
        // Both names appear in the title -> ambiguous -> None.
        assert_eq!(match_project_by_title("alpha - Visual Studio Code", &projects), None);
        assert_eq!(match_project_by_title("unrelated window", &projects), None);
        assert_eq!(match_project_by_title("anything", &[]), None);
    }

    #[test]
    fn match_project_by_title_ignores_empty_project_names() {
        let projects = vec![String::new(), "real".to_string()];
        assert_eq!(match_project_by_title("real - VS Code", &projects), Some("real".to_string()));
    }

    #[test]
    fn backspace_count_counts_chars_with_newline_cost() {
        assert_eq!(backspace_count(""), 0);
        assert_eq!(backspace_count("abc"), 3);
        // '\n' costs NEWLINE_BACKSPACES (the '\'+Enter quick escape leaves one newline char).
        assert_eq!(backspace_count("a\nb"), 2 + NEWLINE_BACKSPACES);
        // Chars, not bytes: multi-byte chars are one backspace each.
        assert_eq!(backspace_count("é—"), 2);
    }
}
