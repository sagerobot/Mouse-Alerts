//! Prompt clarifier: capture the Claude Code draft, Q&A the vague points, append the answers.
//! Pure parsing/formatting here is unit-tested; Win32 keystrokes live in `foreground`.

/// Longest clarifications block we will type (keystroke-burst / undo sanity cap).
pub const MAX_BLOCK_CHARS: usize = 400;

/// The `display` text of the newest history.jsonl entry at/after `since_epoch_ms`.
/// `jsonl_tail` is the tail of the file (one JSON object per line); unparseable lines skip.
pub fn latest_draft_since(jsonl_tail: &str, since_epoch_ms: u64) -> Option<String> {
    jsonl_tail.lines().rev().find_map(|line| {
        let v: serde_json::Value = serde_json::from_str(line).ok()?;
        (v["timestamp"].as_u64()? >= since_epoch_ms)
            .then(|| v["display"].as_str().map(String::from))
            .flatten()
    })
}

/// Build the appended block: `\n\nClarifications: key = answer; ...` — or "" when empty.
pub fn clarifications_block(answers: &[(String, String)]) -> String {
    let one_line = |s: &str| -> String {
        s.chars()
            // Skip non-BMP chars first (emoji & surrogates would type as 2 UTF-16 units
            // but undo as 1 backspace — prevent undo replay mismatch).
            .filter(|c| c.len_utf16() == 1)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let parts: Vec<String> = answers
        .iter()
        .filter_map(|(k, a)| {
            let (k, a) = (one_line(k), one_line(a));
            (!k.is_empty() && !a.is_empty()).then(|| format!("{k} = {a}"))
        })
        .collect();
    if parts.is_empty() {
        return String::new();
    }
    format!("\n\nClarifications: {}.", parts.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINES: &str = concat!(
        r#"{"display":"older draft","pastedContents":{},"timestamp":100,"project":"C:\\p","sessionId":"s"}"#, "\n",
        r#"not json at all"#, "\n",
        r#"{"display":"the draft [Image #1]","pastedContents":{},"timestamp":2000,"project":"C:\\p","sessionId":"s"}"#, "\n",
    );

    #[test]
    fn picks_newest_entry_at_or_after_cutoff() {
        assert_eq!(latest_draft_since(LINES, 1500).as_deref(), Some("the draft [Image #1]"));
        assert_eq!(latest_draft_since(LINES, 2000).as_deref(), Some("the draft [Image #1]"));
    }

    #[test]
    fn none_when_nothing_new_or_input_empty() {
        assert!(latest_draft_since(LINES, 3000).is_none());
        assert!(latest_draft_since("", 0).is_none());
        assert!(latest_draft_since("garbage\nmore garbage", 0).is_none());
    }

    #[test]
    fn last_matching_line_wins() {
        let two = format!(
            "{}{}",
            r#"{"display":"first","pastedContents":{},"timestamp":500,"project":"p","sessionId":"s"}"#
                .to_owned()
                + "\n",
            r#"{"display":"second","pastedContents":{},"timestamp":600,"project":"p","sessionId":"s"}"#
        );
        assert_eq!(latest_draft_since(&two, 400).as_deref(), Some("second"));
    }

    #[test]
    fn block_formats_pairs_and_flattens_newlines() {
        let b = clarifications_block(&[
            ("timer duration".into(), "30 s".into()),
            ("trigger\nbutton".into(), "MB4".into()),
        ]);
        assert_eq!(b, "\n\nClarifications: timer duration = 30 s; trigger button = MB4.");
    }

    #[test]
    fn block_empty_for_no_answers_and_skips_blank_answers() {
        assert_eq!(clarifications_block(&[]), "");
        assert_eq!(clarifications_block(&[("k".into(), "  ".into())]), "");
    }

    #[test]
    fn block_strips_non_bmp_chars() {
        // Emoji would type as 2 UTF-16 units but undo as 1 backspace — never let them through.
        let b = clarifications_block(&[("mood 😀".into(), "ok 🚀!".into())]);
        assert_eq!(b, "\n\nClarifications: mood = ok !.");
    }
}

use crate::settings_window::AppState;
use serde_json::json;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};

pub struct EnhanceSession {
    pub hwnd: isize,
    pub points: Vec<suggest::VaguePoint>,
    /// Position the window at the cursor only on the FIRST enhance_ready of a session; later
    /// re-measures (per-card) only resize in place, so the window can't chase the cursor.
    pub positioned: bool,
}

/// Whether the palette's "Undo enhance" row should show. Not yet called from this task's own
/// code — it's the interface the palette wiring (a later task) reads to decide the row's
/// visibility.
#[allow(dead_code)]
pub fn has_undo(app: &AppHandle) -> bool {
    app.state::<AppState>().enhance_undo.lock().unwrap().is_some()
}

fn emit(app: &AppHandle, payload: serde_json::Value) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app2.get_webview_window("enhance") {
            let _ = win.emit("ma://enhance", payload);
        }
    });
}

fn hide_window(app: &AppHandle) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = app2.get_webview_window("enhance") {
            let _ = win.hide();
        }
    });
}

fn theme_bits(app: &AppHandle) -> (String, f64) {
    let st = app.state::<AppState>();
    let cfg = st.config.lock().unwrap();
    (cfg.theme.clone(), cfg.text_scale)
}

/// Show an informational terminal state (auto-dismissed by the frontend after a beat).
fn finish_with_info(app: &AppHandle, label: &str) {
    let (theme, text_scale) = theme_bits(app);
    emit(app, json!({ "phase": "info", "label": label, "theme": theme, "textScale": text_scale }));
}

/// Kick off a clarifier session against the VS Code window `hwnd`. Runs fully in the
/// background; every failure path clears the session and degrades to an info state.
pub fn start(app: &AppHandle, hwnd: isize) {
    let st = app.state::<AppState>();
    {
        let mut session = st.enhance.lock().unwrap();
        if session.is_some() { return; } // one at a time
        *session = Some(EnhanceSession { hwnd, points: Vec::new(), positioned: false });
    }
    let (theme, text_scale) = theme_bits(app);
    emit(app, json!({ "phase": "busy", "label": "reading your prompt…", "theme": theme, "textScale": text_scale }));

    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        let since_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        // Esc Esc (save draft to history) + Up (restore). Blocking sleeps → blocking pool.
        let _ = tauri::async_runtime::spawn_blocking(move || foreground::capture_draft_keys(hwnd)).await;

        // Poll ~3s for the new history entry.
        let history = dirs::home_dir().map(|h| h.join(".claude").join("history.jsonl"));
        let mut draft: Option<String> = None;
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_millis(150)).await;
            let Some(path) = history.as_ref() else { break };
            if let Ok(s) = std::fs::read_to_string(path) {
                let tail: String = s.lines().rev().take(20).collect::<Vec<_>>().into_iter().rev()
                    .collect::<Vec<_>>().join("\n");
                if let Some(d) = latest_draft_since(&tail, since_ms) {
                    draft = Some(d);
                    break;
                }
            }
        }
        let Some(draft) = draft else {
            // Likely an EMPTY input: Esc Esc there opens Claude Code's rewind menu — close it.
            let _ = tauri::async_runtime::spawn_blocking(move || foreground::capture_esc(hwnd)).await;
            eprintln!("mouse-alerts: enhance capture timed out (no history entry)");
            *app2.state::<AppState>().enhance.lock().unwrap() = None;
            finish_with_info(&app2, "Couldn't grab the prompt");
            return;
        };

        // Context + endpoint from state; LLM analysis.
        let (ep, max_q, exchanges) = {
            let st = app2.state::<AppState>();
            let title = foreground::window_title(hwnd);
            let turns = st.turns.lock().unwrap();
            let exchanges = turns.resolve_project(title.as_deref())
                .and_then(|p| turns.get(&p).map(|e| e.recent_messages.clone()))
                .unwrap_or_default();
            let cfg = st.config.lock().unwrap();
            (crate::settings_window::endpoint_from(&cfg.quick_reply.ai),
             cfg.quick_reply.enhance.max_questions, exchanges)
        };
        let (theme, text_scale) = theme_bits(&app2);
        emit(&app2, json!({ "phase": "busy", "label": "looking for gaps…", "theme": theme, "textScale": text_scale }));
        let points = match suggest::find_vague_points(&ep, &draft, &exchanges, max_q).await {
            Ok(p) => p,
            Err(e) => {
                eprintln!("mouse-alerts: enhance analysis failed: {e}");
                Vec::new() // degrade to "nothing found" — never an error state
            }
        };
        if points.is_empty() {
            *app2.state::<AppState>().enhance.lock().unwrap() = None;
            finish_with_info(&app2, "Nothing vague found ✓");
            return;
        }
        {
            let st = app2.state::<AppState>();
            let mut session = st.enhance.lock().unwrap();
            match session.as_mut() {
                Some(s) => s.points = points.clone(),
                None => return, // cancelled meanwhile
            }
        }
        let (theme, text_scale) = theme_bits(&app2);
        emit(&app2, json!({ "phase": "cards", "points": points, "theme": theme, "textScale": text_scale }));
    });
}

/// Palette row clicked: read the palette's captured target BEFORE dismissing (dismiss clears
/// it — same ordering as `pick_reply`), then start the session.
#[tauri::command]
pub fn enhance_start(app: AppHandle) {
    let hwnd = *app.state::<AppState>().reply_hwnd.lock().unwrap();
    crate::palette::dismiss(&app);
    if let Some(h) = hwnd {
        start(&app, h);
    }
}

/// Frontend measured a state render: size to content; position at the cursor only once per
/// session (see EnhanceSession.positioned), then show + focus.
#[tauri::command]
pub fn enhance_ready(app: AppHandle, width: f64, height: f64) {
    let first = {
        let st = app.state::<AppState>();
        let mut session = st.enhance.lock().unwrap();
        match session.as_mut() {
            Some(s) if !s.positioned => { s.positioned = true; true }
            Some(_) => false,
            None => true, // info-only states (no session) still need placing
        }
    };
    if let Some(win) = app.get_webview_window("enhance") {
        let _ = win.set_size(tauri::LogicalSize::new(width.max(120.0), height.max(60.0)));
        if first {
            crate::position_box_at_cursor(&app, &win, Some((-6.0, height + 6.0)));
        }
        let _ = win.show();
        let _ = win.set_focus();
        let _ = win.set_always_on_top(true);
    }
}

/// All cards answered (each entry: Some(answer) or None for skipped, in point order):
/// build the block, type it into the captured window, remember the exact undo.
#[tauri::command]
pub fn enhance_finish(app: AppHandle, answers: Vec<Option<String>>) {
    hide_window(&app);
    let session = app.state::<AppState>().enhance.lock().unwrap().take();
    let Some(session) = session else { return };
    let pairs: Vec<(String, String)> = session.points.iter().zip(answers)
        .filter_map(|(p, a)| a.map(|a| (p.key.clone(), a)))
        .collect();
    let block = clarifications_block(&pairs);
    if block.is_empty() || block.chars().count() > MAX_BLOCK_CHARS {
        if !block.is_empty() {
            eprintln!("mouse-alerts: enhance block over {MAX_BLOCK_CHARS} chars, refusing to type");
        }
        return;
    }
    let n = foreground::backspace_count(&block);
    let hwnd = session.hwnd;
    // Window-still-alive guard: a dead hwnd would make SetForegroundWindow fail and the
    // keystrokes land in whatever HAS focus. GetWindowText on a dead handle yields None.
    if foreground::window_title(hwnd).is_none() {
        eprintln!("mouse-alerts: enhance target window gone, aborting type-back");
        return;
    }
    tauri::async_runtime::spawn(async move {
        let block2 = block.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || foreground::type_append(hwnd, &block2)).await;
        *app.state::<AppState>().enhance_undo.lock().unwrap() = Some((hwnd, n));
    });
}

/// Esc / info-state timeout / user closed: drop the session, hide the window, draft untouched.
#[tauri::command]
pub fn enhance_cancel(app: AppHandle) {
    *app.state::<AppState>().enhance.lock().unwrap() = None;
    hide_window(&app);
}

/// Palette "Undo enhance" row: replay the exact backspaces. One-shot — state clears on use.
#[tauri::command]
pub fn enhance_undo_apply(app: AppHandle) {
    crate::palette::dismiss(&app);
    let undo = app.state::<AppState>().enhance_undo.lock().unwrap().take();
    if let Some((hwnd, n)) = undo {
        if foreground::window_title(hwnd).is_none() {
            eprintln!("mouse-alerts: enhance undo target window gone, aborting");
            return;
        }
        tauri::async_runtime::spawn(async move {
            let _ = tauri::async_runtime::spawn_blocking(move || foreground::send_backspaces(hwnd, n)).await;
        });
    }
}

/// Warm-up handshake (same pattern as palette_warm_done).
#[tauri::command]
pub fn enhance_warm_done(app: AppHandle) {
    if let Some(win) = app.get_webview_window("enhance") {
        let _ = win.hide();
    }
}
