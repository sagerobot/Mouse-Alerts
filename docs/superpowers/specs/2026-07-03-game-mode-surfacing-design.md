# Game mode: surface in the command center + tray menu

**Date:** 2026-07-03
**Status:** Approved

## Problem

Game mode lives at the bottom of the tray panel's **Media** drawer. It's the
one setting a user toggles situationally (starting/ending a gaming session),
and it now also gates AI reply suggestions — but reaching it means opening
the panel, opening the drawer, and scrolling. It should be one click away.

## Fix

Two surfaces, one setting:

1. **Command center row** — move the toggle from the Media drawer into the
   panel's upper `sp-cc` area, as a fifth `sp-master` row.
2. **Tray menu check item** — a "Game mode" `CheckMenuItem` in the tray
   right-click menu, toggling the same `classify::Config.game_mode`.

## Design

### Part 1 — command center (frontend only)

In `settings-ui.ts`:

- Remove `row("Game mode", …)` from the Media drawer.
- Add to `sp-cc`, after "Hide in VS Code":
  `<div class="sp-master sp-master-toggle"><span class="sp-master-label">Game mode + info tip</span>` +
  `toggle("game_mode")`.
- Reword `TIPS.gameMode` — it can no longer say "the two options above":
  *"Playing a game? Alerts never pause media or touch your fullscreen window
  while this is on (the Media drawer's pause and exit-fullscreen options are
  ignored, and AI reply suggestions pause to keep the GPU free)."*

**Move, not duplicate.** `reflect()` applies toggle state via
`querySelectorAll(".sp-toggle")`, which would sync duplicates — but the
change handler and `settings.ts:242`'s game-mode read use singular
`querySelector`, so two toggles for one setting would desync between
refreshes. One toggle, new home.

Unaffected, position-independent: `setGameModeLock` (greys the Media
drawer's pause/exit-fullscreen rows while on) keys off the setting change,
and `setSpotifyLock` reads state from `reflect`.

### Part 2 — tray menu check item (Rust)

- `updater::tray_labels` gains a `("game_mode", "Game mode")` entry between
  "ai" and the update/quit tail. Its unit tests pin the new order.
- `lib.rs`'s tray-menu builder special-cases the `"game_mode"` id into a
  `CheckMenuItem` (checked = current `config.game_mode`); all other ids stay
  plain `MenuItem`s. The builder already reads state at build time and is
  used for initial build and rebuilds.
- `on_menu_event("game_mode")`: flip `config.game_mode`, persist via the
  existing config-save path, then **rebuild the tray menu** (same rebuild
  used when an update arrives) rather than holding a `CheckMenuItem` handle
  in `AppState` — no new state, no handle lifetime questions. Reads the
  stored update info so the "Install update" item survives the rebuild.
- Panel → tray sync: in the `set_setting` handler, when the key is
  `game_mode`, rebuild the tray menu.
- Tray → panel sync: after a tray toggle, emit `ma://settings-changed` to
  the settings window; `settings.ts` adds
  `listen("ma://settings-changed", () => invoke("get_settings").then(reflect))`.
  The panel webview persists across shows, so without this it would show a
  stale toggle after a tray-menu flip.

### Behavior notes

- Toggling from either surface has identical effect: media pause /
  exit-fullscreen suppressed and their rows greyed, AI suggestion
  generation skipped (existing guard in `spawn_suggestion_generation`).
- Panel height: the command center grows one row (~30px) and the Media
  drawer shrinks one; verify the 600px panel window still fits the fixed
  (non-scrolling) upper area during implementation and bump the window
  height if the command center is clipped.

## Testing

- `updater.rs` unit tests: `tray_labels` id order includes `game_mode`
  with and without update info.
- `settings-ui.test.ts`: game mode toggle present in `.sp-cc`, absent from
  the Media drawer; `setGameModeLock` tests unchanged and green.
- `settings.ts` listener: covered by existing test patterns if present;
  otherwise exercised manually.
- Manual: toggle in tray menu → panel reflects (open while toggling) and
  media rows grey; toggle in panel → tray checkmark matches on next open;
  with game mode on, prime a turn and confirm no AI generation; flip off,
  MB5 → retry generates (regression check on the retry feature).
