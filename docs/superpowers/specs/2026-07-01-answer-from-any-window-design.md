# Answer From Any Window — Design

**Date:** 2026-07-01
**Status:** Approved (brainstorm), pending spec review
**Branch:** `feat/answer-from-box` (folded into the answer-from-box branch, pre-merge)

## Goal

Make question option cards clickable **regardless of which window is focused** — so you
can answer Claude Code from the at-cursor box while watching a fullscreen video or
sitting in Firefox, then return to what you were doing. This is the whole point of
Mouse Alerts (act over fullscreen media), and the shipped v1 gate defeated it.

Emerged from live verification of the base feature: click-to-answer was gated to
"current foreground is `Code.exe`", which only works when you're *already* in VS Code —
exactly when you least need the box. See `2026-07-01-answer-from-box-and-media-controls-design.md`.

## What changes vs. v1

v1 delivered the answer by typing the option digit into the **current foreground**,
gated on it being `Code.exe` (`AppState.engage_is_code`). That capability is verified
working (a digit selects the right picker option and commits, `COMMIT_WITH_ENTER=false`).
This spec changes only **where the digit is sent and how focus is handled** so it works
from any window.

## Decisions (from brainstorming)

| Area | Decision |
|---|---|
| Targeting | Find the **project's** VS Code window by enumeration (not the current foreground). |
| Uniqueness/safety | Answer only when **exactly one** `Code.exe` window matches the project title; 0 or >1 → not answerable (read-and-defer). Preserves "never mis-answer". |
| Focus after answering | **Return to the pre-box window** (the video/Firefox): send digit to VS Code, then restore `engage_hwnd`. |
| Fallback | If the return hop is unreliable (Windows foreground-lock), **degrade to "land on VS Code"** (skip the restore) — still fully functional. |
| Gate replaced | `engage_is_code` (current-foreground-is-Code) → `answer_target.is_some()` (unique project VS Code window found). Strictly more permissive, still safe. |
| Media | Unchanged — answering is an engage, so media stays paused (existing behavior). Out of scope here. |
| Fullscreen re-entry | Whether a fullscreen video re-fullscreens after the focus bounce is video-app-dependent; we don't force it (spike observes). |

## Non-goals (YAGNI / deferred)

- **Multi-session disambiguation.** Two VS Code windows open on the same project → ambiguous → fall back to defer. No picker/heuristic to choose between them.
- **Media resume-on-answer.** Answering keeps media paused (existing engage semantics); "resume when I return to the video" is a separate future idea, not this spec.
- **Non-VS-Code editors** (Cursor, standalone terminals). Targeting is `Code.exe` only, as with the rest of the app.

## Feasibility spike (gates the return hop)

Before finalizing, a live spike (with the user) against a real `AskUserQuestion` while
focused on a **non-VS-Code** window (video/Firefox):

1. Does `SetForegroundWindow(project VS Code)` + `SendInput(digit)` select & commit the
   picker when VS Code was **backgrounded** (not already focused)? (The v1 spike only
   proved the already-focused case.)
2. Does the **return hop** — a second `SetForegroundWindow(engage_hwnd)` from our process —
   actually restore the prior window, or is it blocked by Windows foreground rules?
3. What **settle delay** between the digit and the return hop is needed for the digit to
   land first?

If (2) proves unreliable, ship the **degrade-to-land-on-VS-Code** fallback (omit the
return hop). (1) is the load-bearing capability; if it fails, answer-from-any-window
isn't possible and we revert to the v1 VS-Code-focused gate.

---

## 1. Window finder (`crates/foreground`)

- Add a **pure** selector `unique_match(candidates: &[(isize, String, String)], project: &str) -> Option<isize>`
  where each candidate is `(hwnd, process_name, title)`: filter by `is_vscode(process_name)
  && title_matches_project(title, project)`, return `Some(hwnd)` iff exactly one remains,
  else `None`. Unit-tested (0 / 1 / 2 matches, non-Code windows, title mismatch).
- Add `#[cfg(windows)] pub fn find_project_vscode_window(project: &str) -> Option<isize>`:
  `EnumWindows` collecting visible top-level windows' `(hwnd, process_name, title)` (reusing
  the existing GetWindowTextW / GetWindowThreadProcessId + module-name lookup used by
  `current_foreground`), then `unique_match(&collected, project)`. Non-windows stub returns
  `None`. The enumeration glue is manual-verify; the selection logic is the pure fn above.

## 2. Present / state (`app/src-tauri`)

- `present()` (Question, single-select, single-question): compute
  `answer_target = foreground::find_project_vscode_window(&req.project)`;
  `answerable = answer_from_box && questions.len()==1 && !multi_select && answer_target.is_some()`.
  Store `answer_target` in `AppState` (`Mutex<Option<isize>>`), cleared on box hide like
  `engage_hwnd`. **Remove** the `engage_is_code` gate/field from the answerable computation
  (the finder supersedes it). `engage_hwnd` stays as-is — it is the pre-box foreground = the
  return-to window.

## 3. Answer flow (`answer_question`)

```
read answer_target (VS Code) and engage_hwnd (return-to); clear auto_paused
if answer_target is None -> return (no-op; frontend defers)
map index -> digit via single_select_input (else return)
SetForegroundWindow(answer_target) + SendInput(digit)   // reuse type_text
sleep(settle delay from the spike)
if RETURN_FOCUS: SetForegroundWindow(engage_hwnd)        // return to video; const gated by spike
```

- Add a `foreground` helper for the two-hop send (or extend the answer path): send the
  digit to `answer_target`, optionally restore `return_to`. Best-effort throughout; any
  failure leaves the picker untouched.
- `RETURN_FOCUS` (and the settle delay) are locked by the spike; `RETURN_FOCUS=false`
  is the safe fallback (land on VS Code).

## 4. Frontend

No change to the card-click contract (still `onAnswer(index)` → `answer_question`, gated by
`p.answerable`). The daemon now sets `answerable` via the finder instead of `engage_is_code`,
so cards light up whenever a unique project VS Code window exists — including from Firefox.

## Testing

- `cargo test`: the pure `unique_match` selector (0/1/2 matches, non-Code, title mismatch).
- Existing suites stay green.
- Live spike + manual: background-window digit-commit; return-hop reliability + settle delay;
  fullscreen re-entry observation. `EnumWindows` / focus dance are not unit-testable.
