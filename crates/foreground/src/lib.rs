#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundInfo {
    pub process_name: String,
    pub title: String,
}

pub fn is_vscode(process_name: &str) -> bool {
    process_name.eq_ignore_ascii_case("Code.exe")
}

pub fn title_matches_project(title: &str, project: &str) -> bool {
    title.to_lowercase().contains(&project.to_lowercase())
}

/// Returns true if the box should be SHOWN. Suppress (false) only when the
/// foreground window is the same project's VS Code window.
pub fn decide_show(fg: Option<&ForegroundInfo>, project: &str) -> bool {
    match fg {
        Some(info) if is_vscode(&info.process_name) && title_matches_project(&info.title, project) => false,
        _ => true,
    }
}

#[cfg(windows)]
pub fn current_foreground() -> Option<ForegroundInfo> {
    use windows::Win32::Foundation::{CloseHandle, HWND, MAX_PATH};
    use windows::Win32::System::ProcessStatus::GetModuleFileNameExW;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
    };

    unsafe {
        let hwnd: HWND = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }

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
    fn title_match_is_case_insensitive_substring() {
        assert!(title_matches_project("main.rs — Mouse Alerts — Visual Studio Code", "Mouse Alerts"));
        assert!(!title_matches_project("Other Repo — Visual Studio Code", "Mouse Alerts"));
    }

    #[test]
    fn suppress_only_when_same_project_vscode_is_foreground() {
        // Same project's VS Code in front → do NOT show.
        assert!(!decide_show(Some(&fg("Code.exe", "x — Mouse Alerts — Visual Studio Code")), "Mouse Alerts"));
        // A DIFFERENT project's VS Code in front → show (direct the user over).
        assert!(decide_show(Some(&fg("Code.exe", "y — Other Repo — Visual Studio Code")), "Mouse Alerts"));
        // A browser/video in front → show.
        assert!(decide_show(Some(&fg("chrome.exe", "YouTube")), "Mouse Alerts"));
        // Unknown foreground → show (safe direction).
        assert!(decide_show(None, "Mouse Alerts"));
    }
}
