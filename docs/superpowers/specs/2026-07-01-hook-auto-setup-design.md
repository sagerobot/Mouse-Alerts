# Claude Code Hook Auto-Setup — Design

**Date:** 2026-07-01
**Status:** Approved (brainstorm), pending spec review
**Branch:** `feat/hook-auto-setup`

## Goal

Let a user register (and remove) the Mouse Alerts Claude Code hook from the tray
panel with one click, instead of hand-editing `~/.claude/settings.json`. This is
the #1 blocker to a shareable 1.0 — a normal person will not edit JSON by hand.
Includes a live "is the hook connected?" status indicator.

## Scope

- **In:** a `Set up / Remove` button + status line in the tray panel's **General**
  drawer, backed by pure settings.json-merge functions and thin Tauri commands.
- **Out (later polish):** a first-run auto-prompt/wizard (this feature is the
  underlying action a wizard would call); the installer packaging change that
  bundles the hook exe (flagged below as the follow-up that makes it fully
  shareable for *installed* users).

## Background

Today (per `docs/INSTALL.md`) the user must add this to `~/.claude/settings.json`:

```json
{
  "hooks": {
    "PermissionRequest": [
      { "matcher": "Bash|PowerShell|Write|Edit|NotebookEdit|WebFetch|AskUserQuestion",
        "hooks": [ { "type": "command", "command": "<abs path>\\mouse-alerts-hook.exe", "args": [] } ] }
    ],
    "Stop": [
      { "hooks": [ { "type": "command", "command": "<abs path>\\mouse-alerts-hook.exe", "args": [] } ] }
    ]
  }
}
```

Two non-obvious details that MUST be reproduced exactly: the **`"args": []`**
(forces exec-form so a spaced/backslashed path isn't mangled by Git Bash → hook
exits 127) and the **PermissionRequest matcher** string (adds `PowerShell`, added
2026-06). `Stop` takes no matcher.

---

## 1. Core: pure settings.json functions (`app/src-tauri/src/hook_setup.rs`, new)

No filesystem — operate on a parsed `serde_json::Value` so they're fully
unit-testable. `~/.claude/settings.json` is plain JSON (not JSONC).

- `pub fn register(settings: &mut Value, hook_exe: &str)` — ensures our two hook
  entries exist under `settings["hooks"]["PermissionRequest"]` and
  `settings["hooks"]["Stop"]` (creating `hooks`/the arrays if absent). **Merge, not
  replace:** appends our entry to each event's array without touching the user's
  other entries. **Idempotent:** an entry is "ours" iff its `hooks[].command`
  contains the marker substring `mouse-alerts-hook`; if one already exists for an
  event, update its `command` (to the current path) + `args`/matcher rather than
  appending a duplicate.
- `pub fn remove(settings: &mut Value)` — removes only our entries (by the
  `mouse-alerts-hook` marker) from both event arrays; prunes now-empty arrays and a
  now-empty `hooks` object. Leaves all other settings/hooks intact.
- `pub fn status(settings: &Value, hook_exe: &str) -> HookStatus` where
  `enum HookStatus { NotSetUp, Connected, StalePath }`:
  - `NotSetUp` — no `mouse-alerts-hook` entry under `PermissionRequest` (the
    load-bearing event).
  - `Connected` — our entry exists and its `command` resolves to the same path as
    `hook_exe` (case-insensitive, normalized separators).
  - `StalePath` — our entry exists but points at a *different* location (e.g. the
    repo moved, or an old install). The UI offers a one-click "re-link" (which is
    just `register` again with the current path).

Marker + canonical values live as consts in this module:
`HOOK_MARKER = "mouse-alerts-hook"`,
`PERMISSION_MATCHER = "Bash|PowerShell|Write|Edit|NotebookEdit|WebFetch|AskUserQuestion"`.
A small helper builds the `{ "type":"command", "command":<path>, "args":[] }` object.

## 2. Tauri commands (`app/src-tauri/src/settings_window.rs`)

Thin I/O wrappers around the pure functions:

- `hook_exe_path() -> Option<PathBuf>` — `std::env::current_exe().parent() /
  "mouse-alerts-hook.exe"`; returns `None` if that file doesn't exist (so we never
  register a broken path).
- `settings_json_path() -> PathBuf` — `dirs::home_dir()/".claude"/"settings.json"`.
- `#[tauri::command] get_hook_status() -> String` — read+parse settings.json (absent
  or unparseable → treat as empty `{}`), return `status(..)` as `"notSetUp" |
  "connected" | "stalePath" | "noHook"` (the last when the hook exe is missing, so
  the panel can say "build/at not found" rather than offer a broken setup).
- `#[tauri::command] setup_hook() -> Result<String, String>` — resolve the hook exe
  (error if missing), read settings.json, **back up to `settings.json.bak`**, run
  `register`, write back (pretty-printed, 2-space), return the new status.
- `#[tauri::command] remove_hook() -> Result<String, String>` — read, back up, run
  `remove`, write back, return new status.

Writes are best-effort-safe: back up first; on any write error return `Err` with a
message the panel surfaces. If `~/.claude/` doesn't exist yet, create it.

## 3. Panel UI (General drawer — `settings-ui.ts` / `settings.ts` / `settings.css`)

In the **General** drawer (currently: Launch-at-login + Edit-config), add at the
top:

- A **status line**: `Claude Code hook: ` + one of
  *Connected ✓* (green) / *Not set up* / *Needs re-link* / *Hook not found* (muted).
- A **button** whose label/action depends on status:
  - `notSetUp` / `stalePath` → **"Set up Claude Code integration"** → `setup_hook`.
  - `connected` → **"Remove integration"** → `remove_hook`.
  - `noHook` → button disabled, tip explains the hook exe is missing.
- After a successful `setup_hook`/`remove_hook`, re-render the status and show a
  one-line note: **"Restart your Claude Code sessions to apply."** (hook changes only
  take effect in new/resumed sessions).

Wiring follows the existing panel pattern: `get_hook_status` on load + after each
action; the button is a `data-action` handled in the delegated click handler
(`setup_hook` / `remove_hook`), then `invoke` + re-render. A small `hook-setup.ts`
pure builder (like `updates-ui.ts`) renders the status+button from a status string,
so it's Vitest-testable.

## 4. Path resolution & edge cases

- **Hook exe location:** sibling of the daemon exe. True for the dev build
  (`target/release/{app.exe,mouse-alerts-hook.exe}`) and for a future installer that
  bundles the hook next to the daemon. If absent → `noHook` status, no write.
- **Stale path:** repo moved / reinstalled elsewhere → `StalePath` → "re-link"
  rewrites the command to the current sibling path.
- **Concurrent writes:** Claude Code may also write settings.json (e.g. via
  `/config`). We read-modify-write; the `.bak` backup is the safety net. Low-risk,
  documented.
- **Preserve unrelated content:** merge semantics + the marker-based identification
  guarantee we never disturb the user's own hooks or other settings keys.

## 5. Testing

- **Rust (`cargo test -p app`)** — the pure functions carry the weight:
  - `register` from empty `{}` → correct structure (both events, matcher, `args:[]`,
    path).
  - `register` idempotent — running twice yields ONE entry per event.
  - `register` preserves an existing unrelated `PermissionRequest`/`Stop` hook and
    other top-level settings keys.
  - `register` on a stale entry updates the command path in place (no dup).
  - `remove` strips only ours; a co-existing user hook survives; empty
    arrays/`hooks` pruned.
  - `status` → NotSetUp / Connected / StalePath (incl. case/separator normalization).
  - malformed/absent settings → treated as empty, no panic.
- **Frontend (Vitest)** — `hook-setup.ts` builder renders the right label/action per
  status string (notSetUp/connected/stalePath/noHook) + the restart note.
- **Manual** — click Set up (fresh machine / after removing the block), confirm
  `settings.json` gets the block + `.bak` is created, start a new Claude Code
  session, confirm an alert fires; click Remove, confirm only our block is gone.

## Config / files

No `classify::Config` change (this edits Claude Code's settings, not our config).

- `app/src-tauri/src/hook_setup.rs` *(new)* — pure register/remove/status + consts.
- `app/src-tauri/src/settings_window.rs` — `get_hook_status`/`setup_hook`/
  `remove_hook` commands + path helpers.
- `app/src-tauri/src/lib.rs` — register the 3 commands in `generate_handler!`; `mod hook_setup;`.
- `app/src/hook-setup.ts` *(new)* + `hook-setup.test.ts` *(new)* — status→UI builder.
- `app/src/settings-ui.ts` / `settings.ts` / `settings.css` — General-drawer status
  line + button + actions + tips.
- `docs/INSTALL.md` — note the one-click setup as the recommended path (manual JSON
  kept as the fallback/reference).

## Open questions / risks

- **Installer packaging (out of scope, flagged):** to make this work for *installed*
  users, the hook exe must be bundled beside the daemon (Tauri `externalBin` or a
  resource + install step). This spec makes the daemon-side logic correct now; the
  packaging is the companion task before a real shared release.
- **settings.json write race** with Claude Code — mitigated by the `.bak` backup;
  acceptable given how rarely both write at once.
- **Pretty-print reformatting:** writing back pretty-printed JSON may reflow the
  user's existing formatting. Acceptable (it stays valid JSON); the `.bak` preserves
  the original.
