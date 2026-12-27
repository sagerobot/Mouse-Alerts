#[cfg(windows)]
pub mod frost;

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

/// Whether someone who works with this program in full screen wants no alerts over it: not over a video, where they are
/// welcome, nor where agents run.
pub fn is_game_like(process_name: &str) -> bool {
    !is_video_app(process_name) && !is_vscode(process_name) && !TERMINALS.iter().any(|t| process_name.eq_ignore_ascii_case(t))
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

/// The title of a window; `None` without one.
#[cfg(windows)]
fn window_title(hwnd: isize) -> Option<String> {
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

/// Have Windows tell the window under the mouse that it is there, without moving it.
#[cfg(windows)]
pub fn nudge_mouse() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT};
    let input = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: MOUSEEVENTF_MOVE, ..Default::default() } } };
    unsafe { SendInput(&[input], core::mem::size_of::<INPUT>() as i32) };
}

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

/// The ids of the processes above this one, the nearest first.
#[cfg(windows)]
pub fn processes_above() -> Vec<u32> {
    ancestors(std::process::id()).into_iter().map(|(pid, _)| pid).collect()
}

/// Whether the window in front is a terminal, or otherwise the program that process `pid` runs in.
#[cfg(windows)]
pub fn is_at_terminal_of(pid: u32) -> bool {
    let Some(ForegroundInfo { process_name: front, .. }) = current_foreground() else { return false };
    let is_front = |name: &str| front.eq_ignore_ascii_case(name);
    // The desktop starts programs too, but nothing runs in it.
    TERMINALS.iter().any(|t| is_front(t)) || !is_front("explorer.exe") && ancestors(pid).iter().any(|(_, name)| is_front(name))
}

/// The process that started this one, not counting shells in between: agents run a hook through one.
#[cfg(windows)]
pub fn agent_process() -> Option<u32> {
    ancestors(std::process::id()).into_iter().find(|(_, name)| !is_shell(name)).map(|(pid, _)| pid)
}

fn is_shell(name: &str) -> bool {
    const SHELLS: [&str; 6] = ["cmd.exe", "powershell.exe", "pwsh.exe", "bash.exe", "sh.exe", "conhost.exe"];
    SHELLS.contains(&name.to_lowercase().as_str())
}

/// Who may have started the agent in process `pid` without the user seeing it: the processes above, the nearest first, up to a
/// window with a terminal, for what runs in there is the user's.
#[cfg(windows)]
pub fn started_by(pid: u32) -> Vec<u32> {
    unseen(ancestors(pid).into_iter())
}

/// The same for the agent that runs this process as a hook.
#[cfg(windows)]
pub fn hook_started_by() -> Vec<u32> {
    unseen(ancestors(std::process::id()).into_iter().skip_while(|(_, name)| is_shell(name)).skip(1))
}

fn unseen(above: impl Iterator<Item = (u32, String)>) -> Vec<u32> {
    above.take_while(|(_, name)| !TERMINALS.iter().any(|t| t.eq_ignore_ascii_case(name))).map(|(pid, _)| pid).collect()
}

/// The processes above `pid`, the nearest first, with the names of their programs.
#[cfg(windows)]
fn ancestors(mut pid: u32) -> Vec<(u32, String)> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    let mut all = std::collections::HashMap::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Vec::new() };
        let mut entry = PROCESSENTRY32W { dwSize: core::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut next = Process32FirstW(snapshot, &mut entry);
        while next.is_ok() {
            let name = entry.szExeFile.split(|c| *c == 0).next().unwrap_or_default();
            all.insert(entry.th32ProcessID, (entry.th32ParentProcessID, String::from_utf16_lossy(name)));
            next = Process32NextW(snapshot, &mut entry);
        }
        let _ = CloseHandle(snapshot);
    }
    let mut found = Vec::new();
    while let Some((parent, _)) = all.remove(&pid) {
        let Some((_, name)) = all.get(&parent) else { break };
        found.push((parent, name.clone()));
        pid = parent;
    }
    found
}

/// The process that started this one.
#[cfg(windows)]
pub fn parent_process() -> Option<u32> {
    ancestors(std::process::id()).first().map(|(pid, _)| *pid)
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

/// The user can't see the screen: it is locked, someone else is logged in, or a screen saver runs.
#[cfg(windows)]
pub fn is_away() -> bool {
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_NOT_PRESENT};
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|state| state == QUNS_NOT_PRESENT)
}

/// A slide show of PowerPoint runs, or Windows is in its presentation mode.
#[cfg(windows)]
pub fn is_presenting() -> bool {
    use windows::core::w;
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_PRESENTATION_MODE};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindowVisible};
    unsafe {
        SHQueryUserNotificationState().is_ok_and(|state| state == QUNS_PRESENTATION_MODE)
            || FindWindowW(w!("screenClass"), None).is_ok_and(|slides| IsWindowVisible(slides).as_bool())
    }
}

/// Minutes since midnight, on the user's clock.
#[cfg(windows)]
pub fn time_of_day() -> u16 {
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    now.wHour * 60 + now.wMinute
}

/// Whether the user is in a full-screen window (a game or video, not the desktop) that covers the
/// point (`x`, `y`).
#[cfg(windows)]
pub fn fullscreen_at(x: i32, y: i32) -> bool {
    fullscreen_window().is_some_and(|r| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y))
}

/// Where the full-screen window is that the user is in.
#[cfg(windows)]
pub fn fullscreen_window() -> Option<Rect> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowRect};
    let window = foreground_window_handle().filter(|h| is_fullscreen(*h))?;
    let hwnd = HWND(window as *mut core::ffi::c_void);
    let mut rect = RECT::default();
    let mut class = [0u16; 64];
    let length = unsafe {
        GetWindowRect(hwnd, &mut rect).ok()?;
        GetClassNameW(hwnd, &mut class) as usize
    };
    let desktop = ["Progman", "WorkerW"].contains(&String::from_utf16_lossy(&class[..length]).as_str());
    (!desktop).then_some(Rect { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom })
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

/// Press Ctrl+V: what is on the clipboard goes in as when the user pastes it, pictures too.
#[cfg(windows)]
pub fn paste() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_V,
    };
    let key = |vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: flags, ..Default::default() } },
    };
    let (down, up) = (KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP);
    let inputs = [key(VK_CONTROL, down), key(VK_V, down), key(VK_V, up), key(VK_CONTROL, up)];
    unsafe { SendInput(&inputs, core::mem::size_of::<INPUT>() as i32) };
}

#[cfg(not(windows))]
pub fn paste() {}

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

/// What Windows calls the microphone that programs get when they don't choose one.
#[cfg(windows)]
pub fn default_microphone() -> Option<String> {
    use windows::Devices::Enumeration::DeviceInformation;
    use windows::Media::Devices::{AudioDeviceRole, MediaDevice};
    let id = MediaDevice::GetDefaultAudioCaptureId(AudioDeviceRole::Default).ok()?;
    let name = DeviceInformation::CreateFromIdAsync(&id).ok()?.get().ok()?.Name().ok()?.to_string();
    (!name.is_empty()).then_some(name)
}

#[cfg(not(windows))]
pub fn default_microphone() -> Option<String> {
    None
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
/// its pages is playing, and only names the page in front. `Some(None)`: it is there, but on no site we know.
fn site_showing(title: &str, windows: &[String]) -> Option<Option<&'static str>> {
    const SITES: [&str; 3] = ["youtube", "twitch", "netflix"];
    let title = title.trim();
    if title.is_empty() {
        return None;
    }
    let mut showing = windows.iter().filter_map(|w| w.split_once(title)).map(|(before, after)| {
        let rest = format!("{before} {after}").to_lowercase();
        SITES.into_iter().find(|site| rest.contains(site))
    }).peekable();
    showing.peek()?;
    Some(showing.flatten().next())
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
    /// The app and the site it was last seen playing from: the next video mostly starts there too, with another page in front.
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
                *seen = site.map(|site| (app.clone(), site));
            }
            seen.as_ref().filter(|(of, _)| *of == app).map(|(_, site)| *site)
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

/// How large `app_icon` is, in pixels each way.
pub const ICON_PX: i32 = 64;

/// The icon of `app` as the Start menu shows it, for the name Windows calls it by: its pixels as RGBA, row by row.
#[cfg(windows)]
pub fn app_icon(app: &str) -> Option<Vec<u8>> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY};
    let mut pixels = vec![0u8; (ICON_PX * ICON_PX * 4) as usize];
    let rows = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED); // fails if this thread has it already
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(format!("shell:AppsFolder\\{app}")), None).ok()?;
        let picture = item.GetImage(SIZE { cx: ICON_PX, cy: ICON_PX }, SIIGBF_ICONONLY).ok()?;
        let mut format = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: core::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: ICON_PX, biHeight: -ICON_PX, biPlanes: 1, biBitCount: 32, ..Default::default()
            },
            ..Default::default()
        };
        let screen = GetDC(None);
        let rows = GetDIBits(screen, picture, 0, ICON_PX as u32, Some(pixels.as_mut_ptr().cast()), &mut format, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        let _ = DeleteObject(picture);
        rows
    };
    // It comes as BGRA, with the colors multiplied by how solid they are.
    for p in pixels.chunks_exact_mut(4) {
        p.swap(0, 2);
        let solid = p[3] as u32;
        if solid > 0 {
            p[..3].iter_mut().for_each(|c| *c = (*c as u32 * 255 / solid).min(255) as u8);
        }
    }
    (rows == ICON_PX && pixels.iter().any(|b| *b != 0)).then_some(pixels)
}

#[cfg(not(windows))]
pub fn app_icon(_app: &str) -> Option<Vec<u8>> { None }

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

/// Whether the user holds down what they switch windows with: a mouse button, Alt or the Windows key.
#[cfg(windows)]
pub fn is_switching() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_LWIN, VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_RWIN};
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|key| unsafe { GetAsyncKeyState(key.0 as i32) < 0 })
}

/// Give `hwnd` the foreground back that another program took. Windows only lets the program in front do that, so
/// this speaks for it a moment. Not for the main thread: that program may be slow to answer.
#[cfg(windows)]
pub fn take_back(hwnd: isize) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, IsHungAppWindow, PeekMessageW, SetForegroundWindow, MSG, PM_NOREMOVE,
    };
    let target = HWND(hwnd as *mut core::ffi::c_void);
    unsafe {
        let _ = SetForegroundWindow(target);
        let front = GetForegroundWindow();
        if front == target {
            return true;
        }
        if front.is_invalid() || IsHungAppWindow(front).as_bool() {
            return false;
        }
        let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE); // only a thread with messages can be attached
        let (own, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(front, None));
        let attached = AttachThreadInput(own, other, true).as_bool();
        let _ = SetForegroundWindow(target);
        if attached {
            let _ = AttachThreadInput(own, other, false);
        }
        GetForegroundWindow() == target
    }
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
        assert_eq!(site_showing("Cheese Heist 👀", &windows), Some(Some("youtube")));
        assert_eq!(site_showing("Another song", &windows), None);
        assert_eq!(site_showing("The youtube of cheese", &windows), Some(None)); // only in the title of the video itself
        assert_eq!(site_showing("Not in front", &windows), None);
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

}
