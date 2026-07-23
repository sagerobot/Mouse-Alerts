//! Prompt clarifier: capture the Claude Code draft, Q&A the vague points, append the answers.
//! Pure parsing/formatting here is unit-tested; Win32 keystrokes live in `foreground`.

/// Longest clarifications block we will type (keystroke-burst / undo sanity cap). Must fit
/// the worst LEGITIMATE case so real answers are never refused: 4 questions x (40-char key
/// + " = " + 80-char clamped answer) = 492, plus 3 x "; " separators (6), the
/// "\n\nClarifications: " prefix (18) and the trailing "." = 517 < 600.
pub const MAX_BLOCK_CHARS: usize = 600;

/// Per-field cap in `clarifications_block`'s sanitizer. The parser already caps keys (40) and
/// option answers (60), but free-text answers are user-typed and unbounded — clamp them so a
/// legitimate block can never trip MAX_BLOCK_CHARS. Chars, not bytes.
const MAX_FIELD_CHARS: usize = 80;

/// The `display` text of the newest history.jsonl entry at/after `since_epoch_ms`.
/// `jsonl_tail` is the tail of the file (one JSON object per line); unparseable lines skip.
/// With a `project` hint (the resolved project NAME), a line only qualifies when its
/// `project` path's final component matches the hint case-insensitively — another session's
/// concurrent submit must not be mistaken for our draft. A line with no parseable `project`
/// field stays eligible (older Claude Code omits it).
pub fn latest_draft_since(jsonl_tail: &str, since_epoch_ms: u64, project: Option<&str>) -> Option<String> {
    jsonl_tail.lines().rev().find_map(|line| {
        let v: serde_json::Value = serde_json::from_str(line).ok()?;
        if v["timestamp"].as_u64()? < since_epoch_ms {
            return None;
        }
        if let (Some(hint), Some(path)) = (project, v["project"].as_str()) {
            let base = path.rsplit(['\\', '/']).next().unwrap_or(path);
            if !base.eq_ignore_ascii_case(hint) {
                return None;
            }
        }
        v["display"].as_str().map(String::from)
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
            .chars()
            .take(MAX_FIELD_CHARS)
            .collect()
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
        assert_eq!(latest_draft_since(LINES, 1500, None).as_deref(), Some("the draft [Image #1]"));
        assert_eq!(latest_draft_since(LINES, 2000, None).as_deref(), Some("the draft [Image #1]"));
    }

    #[test]
    fn none_when_nothing_new_or_input_empty() {
        assert!(latest_draft_since(LINES, 3000, None).is_none());
        assert!(latest_draft_since("", 0, None).is_none());
        assert!(latest_draft_since("garbage\nmore garbage", 0, None).is_none());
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
        assert_eq!(latest_draft_since(&two, 400, None).as_deref(), Some("second"));
    }

    #[test]
    fn project_hint_matches_path_basename_case_insensitively() {
        let win = r#"{"display":"win","timestamp":100,"project":"C:\\repos\\Mouse Alerts","sessionId":"s"}"#;
        assert_eq!(latest_draft_since(win, 0, Some("mouse alerts")).as_deref(), Some("win"));
        let nix = r#"{"display":"nix","timestamp":100,"project":"/home/u/mouse alerts","sessionId":"s"}"#;
        assert_eq!(latest_draft_since(nix, 0, Some("Mouse Alerts")).as_deref(), Some("nix"));
    }

    #[test]
    fn project_hint_skips_newer_non_matching_line() {
        let two = concat!(
            r#"{"display":"ours","timestamp":100,"project":"C:\\p\\alpha","sessionId":"s"}"#, "\n",
            r#"{"display":"other","timestamp":200,"project":"C:\\p\\beta","sessionId":"s"}"#, "\n",
        );
        assert_eq!(latest_draft_since(two, 0, Some("alpha")).as_deref(), Some("ours"));
    }

    #[test]
    fn project_hint_with_no_match_is_none_but_missing_field_qualifies() {
        let other = r#"{"display":"other","timestamp":100,"project":"C:\\p\\beta","sessionId":"s"}"#;
        assert!(latest_draft_since(other, 0, Some("alpha")).is_none());
        // Older history lines may omit `project` entirely — they must stay eligible.
        let bare = r#"{"display":"bare","timestamp":100}"#;
        assert_eq!(latest_draft_since(bare, 0, Some("alpha")).as_deref(), Some("bare"));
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

    #[test]
    fn block_clamps_overlong_answers() {
        let b = clarifications_block(&[("k".into(), "a".repeat(100))]);
        assert_eq!(b, format!("\n\nClarifications: k = {}.", "a".repeat(80)));
    }

    #[test]
    fn worst_case_block_at_caps_fits_under_max() {
        // 4 questions at the parser/clamp caps (40-char keys, 80-char answers) must never
        // trip the refusal path — recompute the worst case rather than trusting the comment.
        let answers: Vec<(String, String)> =
            (0..4).map(|_| ("k".repeat(40), "a".repeat(80))).collect();
        let b = clarifications_block(&answers);
        assert!(!b.is_empty());
        assert!(
            b.chars().count() <= MAX_BLOCK_CHARS,
            "worst legitimate block is {} chars, cap is {MAX_BLOCK_CHARS}",
            b.chars().count()
        );
    }
}

use crate::settings_window::AppState;
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};

/// Monotonic session generation. The spawned task captures its session's id and re-verifies
/// it before every emit and state write: a slow LLM call (up to 15 s) can outlive an
/// Esc-cancel AND a re-run, and a stale task must neither write the old draft's points into
/// the new session nor emit into the shared window.
static ENHANCE_GEN: AtomicU64 = AtomicU64::new(0);

/// One-shot pass letting `enhance_ready` show the window when there is no live session:
/// terminal info states clear the session BEFORE emitting, so without this flag their render
/// could never surface — and without the session check, any stale render would re-show the
/// hidden window (stuck spinner). Set only on behalf of the current generation.
static INFO_PENDING: AtomicBool = AtomicBool::new(false);

pub struct EnhanceSession {
    /// Generation id (see ENHANCE_GEN) — the identity every async step must re-verify.
    pub id: u64,
    pub hwnd: isize,
    pub points: Vec<suggest::VaguePoint>,
    /// Position the window at the cursor only on the FIRST enhance_ready of a session; later
    /// re-measures (per-card) only resize in place, so the window can't chase the cursor.
    pub positioned: bool,
}

/// Is the current session still generation `id`? False = cancelled or superseded — the
/// caller must go silent (no emits, no keystrokes, no state writes).
fn gen_alive(app: &AppHandle, id: u64) -> bool {
    app.state::<AppState>().enhance.lock().unwrap().as_ref().is_some_and(|s| s.id == id)
}

/// Clear the session only if it is still generation `id`. False = someone else owns the
/// slot now, so the caller must not emit its terminal state either.
fn clear_if_current(app: &AppHandle, id: u64) -> bool {
    let st = app.state::<AppState>();
    let mut session = st.enhance.lock().unwrap();
    match session.as_ref() {
        Some(s) if s.id == id => {
            *session = None;
            true
        }
        _ => false,
    }
}

/// Whether the palette's "Undo enhance" row should show.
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
/// Callers must have cleared the session first (via `clear_if_current` or a `take`) so the
/// INFO_PENDING pass is the ONLY way this render gets shown.
fn finish_with_info(app: &AppHandle, label: &str) {
    let (theme, text_scale) = theme_bits(app);
    INFO_PENDING.store(true, Ordering::Relaxed);
    emit(app, json!({ "phase": "info", "label": label, "theme": theme, "textScale": text_scale }));
}

/// Kick off a clarifier session against the VS Code window `hwnd`. Runs fully in the
/// background; every failure path clears the session and degrades to an info state.
pub fn start(app: &AppHandle, hwnd: isize) {
    let st = app.state::<AppState>();
    let id = {
        let mut session = st.enhance.lock().unwrap();
        if session.is_some() { return; } // one at a time
        let id = ENHANCE_GEN.fetch_add(1, Ordering::Relaxed) + 1;
        *session = Some(EnhanceSession { id, hwnd, points: Vec::new(), positioned: false });
        id
    };
    // Resolve the project name once, up front: it filters which history line may match the
    // draft AND selects the exchange context later. The title read must happen before the
    // capture steals/reshuffles focus.
    let project = {
        let title = foreground::window_title(hwnd);
        st.turns.lock().unwrap().resolve_project(title.as_deref())
    };

    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        let since_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        // Esc Esc (save draft to history) + Up (restore). Blocking sleeps → blocking pool.
        // NOTHING may be emitted before this returns: an emit makes the frontend render +
        // call enhance_ready, whose show/set_focus would steal focus mid-sequence — Esc then
        // lands in our own window (self-cancel) or the split sequence clears the draft.
        let _ = tauri::async_runtime::spawn_blocking(move || foreground::capture_draft_keys(hwnd)).await;
        if !gen_alive(&app2, id) { return; } // cancelled mid-capture: stay fully silent

        let (theme, text_scale) = theme_bits(&app2);
        emit(&app2, json!({ "phase": "busy", "label": "reading your prompt…", "theme": theme, "textScale": text_scale }));

        // Poll ~10s for the new history entry. 3s proved too short in the field: Claude Code
        // flushes history.jsonl asynchronously and a busy session can lag the write several
        // seconds behind the Esc-Esc save event (same flush lag as the Stop-hook transcript).
        // The success path still exits on the first 150ms tick that sees the entry; only the
        // rare genuine-failure case (e.g. empty input) waits the full window.
        let history = dirs::home_dir().map(|h| h.join(".claude").join("history.jsonl"));
        let mut draft: Option<String> = None;
        for _ in 0..66 {
            tokio::time::sleep(Duration::from_millis(150)).await;
            let Some(path) = history.as_ref() else { break };
            if let Ok(s) = std::fs::read_to_string(path) {
                let tail: String = s.lines().rev().take(20).collect::<Vec<_>>().into_iter().rev()
                    .collect::<Vec<_>>().join("\n");
                if let Some(d) = latest_draft_since(&tail, since_ms, project.as_deref()) {
                    draft = Some(d);
                    break;
                }
            }
        }
        let Some(draft) = draft else {
            // The throwaway-space in capture_draft_keys means Esc Esc always had a non-empty
            // input, so this is a genuine save/flush failure. capture_esc stays as a
            // belt-and-braces dialog close; a dead generation must not send even that Esc.
            if !gen_alive(&app2, id) { return; }
            let _ = tauri::async_runtime::spawn_blocking(move || foreground::capture_esc(hwnd)).await;
            eprintln!("mouse-alerts: enhance capture timed out (no history entry)");
            if clear_if_current(&app2, id) {
                finish_with_info(&app2, "Couldn't grab the prompt");
            }
            return;
        };
        // The capture types a throwaway space before Esc Esc (defeats Claude Code's
        // consecutive-duplicate history skip); the saved entry carries it — trim before use.
        let draft = draft.trim_end().to_string();
        if draft.is_empty() {
            // The input really was empty: the entry is just our own space.
            if clear_if_current(&app2, id) {
                finish_with_info(&app2, "Nothing to enhance — the input is empty");
            }
            return;
        }

        let (ep, max_q) = {
            let st = app2.state::<AppState>();
            let cfg = st.config.lock().unwrap();
            (crate::settings_window::endpoint_from(&cfg.quick_reply.ai),
             cfg.quick_reply.enhance.max_questions)
        };
        if !gen_alive(&app2, id) { return; }
        let (theme, text_scale) = theme_bits(&app2);
        emit(&app2, json!({ "phase": "busy", "label": "looking for gaps…", "theme": theme, "textScale": text_scale }));
        // The draft is analyzed ALONE — deliberately no TurnStore conversation context.
        // Measured on qwen3-vl-8b (2026-07-22): the identical draft yields two good points
        // bare, but a consistent [] once a few long recent-exchange messages are attached
        // (even with a "context never answers the draft" system-prompt line). Small models
        // anchor on the context and go silent; the draft's own missing parameters are the
        // whole job. `build_enhance_prompt` still accepts exchanges if a stronger model
        // ever earns them back.
        let points = match suggest::find_vague_points(&ep, &draft, &[], max_q).await {
            Ok(p) => p,
            Err(e) => {
                eprintln!("mouse-alerts: enhance analysis failed: {e}");
                Vec::new() // degrade to "nothing found" — never an error state
            }
        };
        if points.is_empty() {
            if clear_if_current(&app2, id) {
                finish_with_info(&app2, "Nothing vague found ✓");
            }
            return;
        }
        {
            let st = app2.state::<AppState>();
            let mut session = st.enhance.lock().unwrap();
            match session.as_mut() {
                Some(s) if s.id == id => s.points = points.clone(),
                _ => return, // cancelled or superseded meanwhile
            }
        }
        // The session was ours at the points write just above; if a cancel lands between it
        // and this emit, enhance_ready refuses to re-show the hidden window.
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
/// session (see EnhanceSession.positioned), then show + focus. Only a LIVE session or a
/// just-emitted terminal info state (INFO_PENDING) may surface the window — a stale render
/// (cancelled task's late emit) must not resize, show, or focus anything.
#[tauri::command]
pub fn enhance_ready(app: AppHandle, width: f64, height: f64) {
    let first = {
        let st = app.state::<AppState>();
        let mut session = st.enhance.lock().unwrap();
        match session.as_mut() {
            Some(s) if !s.positioned => { s.positioned = true; true }
            Some(_) => false,
            // No session: only a pending info state gets shown (one-shot), and it places
            // itself at the cursor like a session's first render.
            None => {
                if !INFO_PENDING.swap(false, Ordering::Relaxed) { return; }
                true
            }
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
            // Only reachable pathologically (field clamps keep every legitimate block under
            // the cap) — but say WHY nothing appeared instead of vanishing. Session was
            // take()n above, so the info render rides the INFO_PENDING pass.
            eprintln!("mouse-alerts: enhance block over {MAX_BLOCK_CHARS} chars, refusing to type");
            finish_with_info(&app, "Couldn't add clarifications");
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
