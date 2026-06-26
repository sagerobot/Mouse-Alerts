# Mouse Alerts — Smart Dismiss (Feature #1)

**Date:** 2026-06-26
**Status:** Approved, ready to implement

## Goal

Make the at-cursor approval box unobtrusive: never show it when the user is already
at the project's VS Code window, and close it automatically the moment the user moves
on — so a box is never left stale. The underlying approval always survives in the
terminal prompt (which shows in parallel), so closing the box never loses anything.

## Behavior

1. **Suppress when in the project's VS Code.** When an approval fires and the foreground
   window is the matching project's VS Code window, do **not** show the box at all — the
   terminal prompt is right there. (Flip the existing `suppress_in_vscode` config to
   default **on**; it remains a toggle.)

2. **The box only appears when the user is away** from the project window (e.g. watching
   video on another monitor). When shown, it closes on any of:
   - **Focus into the project's VS Code window** (you've gone to answer in the terminal).
     Because the box is only shown when *not* in VS Code, any transition of the foreground
     into the matching VS Code window is the dismiss signal.
   - **Mouse away for 5 s** — the cursor is outside the box's on-screen rectangle plus a
     ~40px buffer continuously for 5 seconds. Hovering on/near the box keeps it up
     indefinitely; re-entering the buffer resets the timer.
   - **The X button** — a manual close on the box, as a safety hatch if anything ever
     gets stuck.

3. **All close paths resolve as `ask`**: the box hides, the hook emits nothing (defers to
   the terminal prompt), and the daemon's queue lock releases for the next alert. A long
   absolute timeout (minutes) remains as a final backstop.

## Architecture

- **`classify::Config`**: `suppress_in_vscode` default becomes `true` (custom serde default
  + `Default` impl). The server's `handle_request` already gates suppression on this flag.
- **Dismiss watcher** in `presenter::present`: after the box is shown, race the box-click
  receiver against a watcher future. The watcher polls ~every 150 ms and completes (→ `ask`)
  when either dismiss condition is met. Because suppression means the box is only shown when
  *not* in the matching VS Code, the foreground-transition check needs no captured baseline:
  foreground == matching VS Code ⇒ dismiss.
- **`foreground` crate**: add a thread-safe `cursor_position()` (Win32 `GetCursorPos`) and a
  pure `cursor_outside(cursor, rect, buffer) -> bool` helper (unit-tested). Reuse the
  existing `is_vscode` / `title_matches_project` for the VS Code match.
- **Frontend (`render.ts`)**: add an X close button that calls `onDecision("ask")`.
- Constants: `DISMISS_AFTER = 5s`, `PROXIMITY_BUFFER_PX = 40`, `POLL_INTERVAL = 150ms`.

## Testing

- Unit-test `cursor_outside` (inside, outside, within-buffer edge cases).
- Unit-test the VS Code match already covered in the `foreground` crate.
- The poll loop is wired in `present()` and verified live (box closes on focus-switch,
  on 5 s mouse-away, and on X; stays while hovered).

## Deferred (not this feature)

- **#2 Bubble dock**: parked, still-answerable alerts at the screen edge; the "move to the
  middle-left edge" animation; multiple alerts at once (real concurrency model); a tiny
  reduced "you have to answer" indicator; and a *sleek in-the-moment choice* of dock-vs-flick
  -aside when dismissing.
- **#3 Peacock color-coding** of boxes/bubbles by per-project window color.
