# Answer From Any Window Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make click-to-answer work from any focused window (over a fullscreen video, in Firefox) by sending the option digit to the *project's* VS Code window found by enumeration — not the current foreground — then returning focus to where you were.

**Architecture:** A new `EnumWindows`-based finder locates the unique `Code.exe` window whose title matches the project (reusing the existing pure `is_vscode`/`title_matches_project` predicates via a pure `unique_match` selector). `present()` uses it to gate `answerable` (replacing the old `engage_is_code` current-foreground gate). `answer_question` types the digit into that window, then restores the pre-box window (`engage_hwnd`). The return hop is gated behind a spike-locked constant with a land-on-VS-Code fallback.

**Tech Stack:** Rust (`foreground` crate: Win32 via the `windows` crate; `app/src-tauri` Tauri commands + `AppState`).

**Base:** builds on the answer-from-box branch head (`ebe3681`); the v1 VS-Code-focused click-to-answer is already merged into this branch and verified.

## Global Constraints

- **Windows-only.** Win32 glue is `#[cfg(windows)]` with non-windows stubs; pure predicates/selectors always compile + unit-test.
- **Rebuild the daemon with `cd app && npx tauri build --no-bundle`** (never `cargo build --release` for the app). **Stop the daemon first:** `Get-Process app | Stop-Process -Force`. Relaunch: `Start-Process "target\release\app.exe"`. **The hook does NOT need rebuilding for this plan** (no hook changes) — but note the answer-from-box branch already required a hook rebuild (`cargo build --release -p hook`), which is done.
- Subagent compile gate for app changes: `cargo check -p app` + whole-workspace `cargo test`. The `EnumWindows`/`SetForegroundWindow`/`SendInput` glue and real picker behavior are **not unit-testable** → batched LIVE verification with the user (the controller runs these; a subagent cannot).
- **Safety principle (unchanged):** synthetic keystroke fires only when exactly one project VS Code window is found; 0 or >1 → `answerable=false` → read-and-defer. Never mis-answer.

---

### Task 1: Pure `unique_match` window selector

**Files:**
- Modify: `crates/foreground/src/lib.rs` (add pure fn near `is_matching_vscode`)
- Test: same file

**Interfaces:**
- Produces: `pub fn unique_match(candidates: &[(isize, String, String)], project: &str) -> Option<isize>` — each candidate is `(hwnd, process_name, title)`; returns the hwnd iff exactly one candidate is a VS Code window matching the project.

- [ ] **Step 1: Write the failing test.** Add to the tests module:

```rust
#[test]
fn unique_match_returns_the_sole_matching_vscode_window() {
    let cands = vec![
        (10isize, "chrome.exe".to_string(), "Mouse Alerts — whatever".to_string()),
        (20isize, "Code.exe".to_string(), "main.rs — Mouse Alerts — Visual Studio Code".to_string()),
    ];
    assert_eq!(unique_match(&cands, "Mouse Alerts"), Some(20));
}

#[test]
fn unique_match_none_when_zero_or_multiple() {
    // none
    let none = vec![(1isize, "Code.exe".to_string(), "Other Repo — Visual Studio Code".to_string())];
    assert_eq!(unique_match(&none, "Mouse Alerts"), None);
    // multiple matches → ambiguous → None (never guess)
    let two = vec![
        (1isize, "Code.exe".to_string(), "a — Mouse Alerts — Visual Studio Code".to_string()),
        (2isize, "Code.exe".to_string(), "b — Mouse Alerts — Visual Studio Code".to_string()),
    ];
    assert_eq!(unique_match(&two, "Mouse Alerts"), None);
}
```

- [ ] **Step 2: Run to verify it fails.** `cargo test -p foreground` → FAIL (`unique_match` undefined).

- [ ] **Step 3: Implement (pure, always compiled).** Add near `is_matching_vscode`:

```rust
/// The single VS Code window that matches `project`, from a list of `(hwnd, process_name,
/// title)` candidates. Returns `Some(hwnd)` ONLY when exactly one candidate is a `Code.exe`
/// window whose title matches the project; `None` for zero or multiple — we never guess which
/// of several windows to answer into. Pure → unit-tested.
pub fn unique_match(candidates: &[(isize, String, String)], project: &str) -> Option<isize> {
    let mut it = candidates
        .iter()
        .filter(|(_, proc_name, title)| is_vscode(proc_name) && title_matches_project(title, project))
        .map(|(hwnd, _, _)| *hwnd);
    match (it.next(), it.next()) {
        (Some(h), None) => Some(h),
        _ => None,
    }
}
```

- [ ] **Step 4: Run to verify it passes.** `cargo test -p foreground` → PASS.

- [ ] **Step 5: Commit.**

```bash
git add crates/foreground/src/lib.rs
git commit -m "feat(foreground): pure unique_match project VS Code window selector"
```

---

### Task 2: `find_project_vscode_window` + retarget click-to-answer (land-on-VS-Code)

**Files:**
- Modify: `crates/foreground/src/lib.rs` (add `find_project_vscode_window` glue + non-windows stub; add `focus_window` glue used next task — add both here to keep the Win32 surface in one commit)
- Modify: `app/src-tauri/src/settings_window.rs` (`AppState`: add `answer_target: Mutex<Option<isize>>`; remove `engage_is_code`)
- Modify: `app/src-tauri/src/presenter.rs` (`present()` sets/clears `answer_target`, computes `answerable` via it, drops `engage_is_code`; `answer_question` types into `answer_target`)

**Interfaces:**
- Consumes: `unique_match` (Task 1), existing `type_text`, `single_select_input`.
- Produces: `pub fn find_project_vscode_window(project: &str) -> Option<isize>`; `pub fn focus_window(hwnd: isize)`; `AppState.answer_target`.

> Win32 glue → manual/live verify (no unit test). The load-bearing LIVE check for this task: from a non-VS-Code foreground (Firefox/video), clicking a card selects the correct picker option.

- [ ] **Step 1: Add the `EnumWindows` finder + `focus_window` glue.** In `crates/foreground/src/lib.rs`:

```rust
/// Find the unique visible `Code.exe` top-level window whose title matches `project`.
/// Enumerates all top-level windows, collects `(hwnd, process_name, title)`, and defers the
/// choice to `unique_match` (Some iff exactly one matches). Best-effort; `None` on any failure.
#[cfg(windows)]
pub fn find_project_vscode_window(project: &str) -> Option<isize> {
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, MAX_PATH};
    use windows::Win32::System::ProcessStatus::GetModuleFileNameExW;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    };

    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
        // SAFETY: lparam is a &mut Vec<(isize,String,String)> passed in below.
        let out = &mut *(lparam.0 as *mut Vec<(isize, String, String)>);
        if !IsWindowVisible(hwnd).as_bool() {
            return true.into();
        }
        let mut title_buf = [0u16; 512];
        let n = GetWindowTextW(hwnd, &mut title_buf);
        if n == 0 {
            return true.into();
        }
        let title = String::from_utf16_lossy(&title_buf[..n as usize]);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let process_name = if pid == 0 {
            String::new()
        } else {
            (|| {
                let handle = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid).ok()?;
                let mut path_buf = [0u16; MAX_PATH as usize];
                let len = GetModuleFileNameExW(handle, None, &mut path_buf);
                let _ = CloseHandle(handle);
                Some(String::from_utf16_lossy(&path_buf[..len as usize]).rsplit(['\\', '/']).next().unwrap_or("").to_string())
            })().unwrap_or_default()
        };
        out.push((hwnd.0 as isize, process_name, title));
        true.into()
    }

    let mut candidates: Vec<(isize, String, String)> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut candidates as *mut _ as isize));
    }
    unique_match(&candidates, project)
}

#[cfg(not(windows))]
pub fn find_project_vscode_window(_project: &str) -> Option<isize> { None }

/// Bring `hwnd` to the foreground (used to return focus after answering). Best-effort.
#[cfg(windows)]
pub fn focus_window(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
    unsafe { let _ = SetForegroundWindow(HWND(hwnd as *mut core::ffi::c_void)); }
}

#[cfg(not(windows))]
pub fn focus_window(_hwnd: isize) {}
```

(Exact `windows`-crate return types for the `EnumWindows` callback may need a tiny tweak — the crate version here uses `windows::core::BOOL`; match how other `#[cfg(windows)]` code in this file returns/into-converts. Verify by compiling.)

- [ ] **Step 2: Swap the `AppState` field.** In `settings_window.rs`, replace the `engage_is_code: AtomicBool` field with `pub answer_target: std::sync::Mutex<Option<isize>>` (init `Mutex::new(None)`). Keep `engage_hwnd` and `auto_paused`.

- [ ] **Step 3: Update `present()`.** In `presenter.rs`:
  - In the capture block (currently setting `engage_hwnd`/`engage_is_code`), stop computing `engage_is_code`; instead, for qualifying kinds set `*st.answer_target.lock().unwrap() = foreground::find_project_vscode_window(&req.project);` (and `None` for non-qualifying). Leave `engage_hwnd` capture unchanged.
  - Change the `answerable` computation to:

```rust
            let answerable = answer_from_box
                && matches!(req.kind, RequestKind::Question)
                && req.questions.len() == 1
                && !req.questions.first().map(|q| q.multi_select).unwrap_or(false)
                && app.state::<crate::settings_window::AppState>()
                    .answer_target.lock().unwrap().is_some();
```

  - Where the box is hidden post-decision (near the `engage_hwnd` clear), also clear the target: `*app.state::<crate::settings_window::AppState>().answer_target.lock().unwrap() = None;`.

- [ ] **Step 4: Update `answer_question`.** Replace its body so it types into the found VS Code window (not the current foreground):

```rust
#[tauri::command]
pub fn answer_question(app: AppHandle, index: usize) {
    let st = app.state::<crate::settings_window::AppState>();
    st.auto_paused.store(false, std::sync::atomic::Ordering::Relaxed); // engaged
    let target = { *st.answer_target.lock().unwrap() };
    let Some(target) = target else { return }; // no unique VS Code window → no-op (frontend defers)
    let Some(keys) = foreground::single_select_input(index) else { return };
    // Send the option digit to the project's VS Code terminal picker. Return-focus hop is added
    // in the next task. SINGLE_SELECT_COMMIT_WITH_ENTER=false confirmed live (bare digit commits).
    foreground::type_text(target, &keys, false);
}
```

- [ ] **Step 5: Compile + regression.** `cargo check -p app` clean; `cargo test` (workspace) green. (No unit test added — Win32 glue.)

- [ ] **Step 6: LIVE verify (controller + user).** Rebuild daemon (`Get-Process app | Stop-Process -Force`; `cd app && npx tauri build --no-bundle`; relaunch). With **Firefox/a video focused**, fire a real single-select `AskUserQuestion`; click an option card in the box. Confirm: the correct picker option is selected and commits (you land on VS Code for now — return hop is next task). If the digit does NOT reach the picker when VS Code was backgrounded, STOP — the whole approach is blocked; report to the user.

- [ ] **Step 7: Commit.**

```bash
git add crates/foreground/src/lib.rs app/src-tauri/src/settings_window.rs app/src-tauri/src/presenter.rs
git commit -m "feat(answer): target the project's VS Code window, answerable from any focus"
```

---

### Task 3: Return-focus hop + live spike

**Files:**
- Modify: `app/src-tauri/src/presenter.rs` (`answer_question`: add the settle delay + return hop behind a constant)

**Interfaces:**
- Consumes: `foreground::focus_window` (Task 2), `AppState.engage_hwnd`.

> The return hop is the spike-gated part. Its reliability + the settle delay are locked by the LIVE spike in Step 3.

- [ ] **Step 1: Add the return hop.** Extend `answer_question` (after the `type_text` call):

```rust
    // Return focus to the window you were on when the box appeared (the video/Firefox), so
    // answering doesn't yank you out of what you were doing. A short settle lets the digit land
    // in the picker before the foreground changes (an early switch can drop the queued key —
    // the same race the media-pause ordering guards against). RETURN_FOCUS=false is the safe
    // fallback (land on VS Code) if the spike shows the restore is unreliable.
    const RETURN_FOCUS: bool = true;
    const SETTLE_MS: u64 = 60;
    if RETURN_FOCUS {
        let return_to = { *st.engage_hwnd.lock().unwrap() };
        if let Some(back) = return_to {
            std::thread::sleep(std::time::Duration::from_millis(SETTLE_MS));
            foreground::focus_window(back);
        }
    }
```

(Note: `answer_question` is a synchronous Tauri command, so a brief `std::thread::sleep` only blocks this command's worker thread — acceptable for ~60ms. `st` is the `AppState` already bound at the top of the command.)

- [ ] **Step 2: Compile.** `cargo check -p app` clean; `cargo test` (workspace) green.

- [ ] **Step 3: LIVE spike (controller + user).** Rebuild + relaunch. With **a fullscreen video focused**, fire a real `AskUserQuestion`; click an option in the box. Observe and record:
  - Does the picker still select & commit the right option (return hop didn't eat the digit)? If the digit is dropped, increase `SETTLE_MS` (try 120, 200) and rebuild until reliable — record the working value.
  - Does focus actually return to the video, or does it stay on VS Code (Windows foreground-lock blocking the second `SetForegroundWindow`)? If it reliably returns → keep `RETURN_FOCUS=true`. If it's blocked/flaky → set `RETURN_FOCUS=false` (ship land-on-VS-Code) and note it.
  - Note whether the video re-enters fullscreen (informational; not something we force).

- [ ] **Step 4: Lock the constants** to the spike results (`SETTLE_MS`, `RETURN_FOCUS`) in `presenter.rs`.

- [ ] **Step 5: Commit.**

```bash
git add app/src-tauri/src/presenter.rs
git commit -m "feat(answer): return focus to the prior window after answering (spike-locked)"
```

---

## After the tasks

- [ ] Update `docs/ROADMAP.md` + the roadmap memory (click-to-answer now works from any window; note the return-hop outcome).
- [ ] Whole-branch final review (opus) over the full answer-from-box branch (base `2183971`), then finishing-a-development-branch (merge). The final review already run for v1 must be re-run to cover these commits.

## Self-Review notes (coverage vs. spec)

- Spec §1 window finder → Tasks 1-2 (`unique_match` pure + `find_project_vscode_window` glue). §2 present/state → Task 2 (answer_target, drop engage_is_code). §3 answer flow → Task 2 (digit to target) + Task 3 (return hop, spike-locked constants). §4 frontend → no change (card contract unchanged; `answerable` now finder-driven). Feasibility spike → Task 2 Step 6 (background-window keystroke = load-bearing) + Task 3 Step 3 (return hop + settle delay).
- Safety (unique-match-only) → Task 1 selector + Task 2 gate. Fallback (land-on-VS-Code) → Task 3 `RETURN_FOCUS`.
