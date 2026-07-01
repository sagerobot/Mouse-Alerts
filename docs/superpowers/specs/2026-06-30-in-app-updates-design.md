# In-App Updates — Design

**Date:** 2026-06-30
**Status:** Approved (brainstorm), pending spec review
**Branch:** `feat/in-app-updates`

## Goal

Let people the app is shared with discover and install new versions from GitHub
Releases without rebuilding from source — a **notify + one-click install** flow —
while leaving the author's day-to-day dev/dogfood workflow (running the repo's
`target/release/app.exe`) completely untouched.

Mechanism: Tauri v2's official **`tauri-plugin-updater`**, reading a signed
`latest.json` manifest published to the repo's GitHub Releases.

## Decisions (from brainstorming)

| Question | Decision |
|---|---|
| Update UX | **Notify + one-click install** (Tauri updater plugin, signed) |
| Release pipeline | **Manual first**, automate (script/CI) later |
| Notify surface | **Both** — settings-panel section *and* a tray menu item |
| Install flow | **Prompt, then restart** (no restart until the user confirms) |

## Non-goals (YAGNI)

- No CI/GitHub Actions in v1 (the first release is done by hand to learn the pieces).
- No auto-download-and-silently-install; the user always confirms the restart.
- No delta/patch updates — full installer each time (Tauri default).
- No update channel selection (stable/beta); a single stable channel only.
- No changes to the `hook` binary — updates cover the **daemon** only. (The hook
  is a tiny, rarely-changing stdin/stdout exe registered by absolute path; it is
  out of scope here and updated by rebuilding, as today.)

---

## 1. Distribution model — the dev/dogfood safety mechanism

The core design choice. Split the **dev build** from the **shared build** with a
Cargo feature flag `updater`, **off by default**:

- **Dev / daily driver** — `cd app && npx tauri build --no-bundle` (unchanged from
  today). Feature off → the updater plugin and all update code are **not compiled
  in**. The repo build never checks, never nags, never touches the install
  location. Dogfooding is byte-for-byte the same as before this feature existed.
- **Shared / release build** — `cd app && npx tauri build --features updater`
  (a distinct command run only when cutting a release). Feature on → auto-checks
  GitHub on startup and offers updates.

Rationale for a compile-time feature over runtime "am I installed?" detection:
the dev binary literally lacks the updater, so there is zero chance it self-updates
or fights the installed copy. The existing singleton concerns (HKCU autostart +
the `\\.\pipe\mouse-alerts` named pipe) stay entirely under the author's control —
the guidance is simply "keep running the repo build as your daily driver; don't
install the shared build on the dev machine."

`RELEASING.md` (see §7) documents the two commands and this rule.

### Frontend awareness of the split

The `get_update_status` command reports whether the updater is compiled in. When
off, the panel's Updates section shows a quiet "Updates are managed by your dev
build" note instead of check/install controls. No tray update item ever appears in
a dev build.

---

## 2. Versioning & release artifacts (GitHub side)

- **Version source of truth:** `app/src-tauri/tauri.conf.json` `version` (currently
  `0.1.0`). Bumping it defines a new release. The updater compares the running
  app's version against the manifest's.
- **One-time signing setup:**
  - Run `npx tauri signer generate -w <keyfile>` → produces a **private key**
    (secret) and a **public key**.
  - Private key + its password are stored **outside the repo** (e.g. a password
    manager) and backed up. Losing it means existing installs can no longer verify
    future updates (they'd need a manual reinstall of a build carrying a new key).
  - Public key is pasted into `tauri.conf.json` → `plugins.updater.pubkey`.
  - Enable `bundle.createUpdaterArtifacts: true`.
- **Per-release artifacts** (attached to a GitHub Release tagged `vX.Y.Z`):
  1. the **NSIS installer** (`*-setup.exe`) — already produced by `tauri build`,
  2. its **signature** (`*-setup.exe.sig`) — produced when updater artifacts are on,
  3. a **`latest.json`** manifest — version, pub date, notes, and per-platform
     `{ url, signature }` pointing at the installer + its `.sig`.

The updater `endpoint` is the raw URL of `latest.json` on the "latest" GitHub
Release (e.g. `https://github.com/sagerobot/Mouse-Alerts/releases/latest/download/latest.json`),
so the app always resolves to the newest published manifest without hardcoding a
version.

---

## 3. Backend (Rust) — all behind `#[cfg(feature = "updater")]`

### Dependencies / config
- Add `tauri-plugin-updater` (Rust) and `@tauri-apps/plugin-updater` (JS), gated so
  they only build/ship in the `updater` feature.
- `tauri.conf.json` → `plugins.updater`: `endpoints` (the `latest.json` URL),
  `pubkey`. `bundle.createUpdaterArtifacts: true`.
- Add an updater **capability/permission** scoped to the `settings` window (which
  hosts the panel controls) — `updater:default` (check/download/install) plus the
  `core:app` restart permission needed for relaunch.

### State
Extend `AppState` (in `settings_window.rs`) with:
```rust
/// Latest update found by a check, if any. None = up to date / not yet checked.
pub update: Mutex<Option<UpdateInfo>>,   // { version: String, notes: String }
```
And keep a handle to the tray so its menu can be rebuilt (see §4):
```rust
pub tray: Mutex<Option<tauri::tray::TrayIcon>>,   // set in setup()
```
(Both new fields are added unconditionally to keep the struct literal in `lib.rs`
simple; only the code that *populates* them is feature-gated. When the feature is
off, `update` stays `None` forever and `tray` is simply never re-read for updates.)

### Flow / commands
- **Startup auto-check:** after `setup()`, spawn a best-effort task that runs the
  updater check once. On "update available", store `UpdateInfo`, rebuild the tray
  menu (§4), and emit a `ma://update-available` event to the panel. Any network/
  parse failure is swallowed silently (consistent with the app's fail-safe ethos).
- **Commands:**
  - `get_update_status() -> Value` — returns `{ enabled, currentVersion, state,
    version?, notes? }` where `enabled` reflects the feature flag and `state` is
    one of `idle | checking | available | downloading | ready | uptodate | error`.
  - `check_for_update()` — manual re-check (the panel's "Check now"); updates state
    + emits events.
  - `install_update()` — download + install the pending update, reporting progress
    via `ma://update-progress` events; on completion sets state `ready` (does **not**
    restart — see §5).
  - `restart_app()` — calls `app.restart()` (invoked only after the user confirms).

### Pure, unit-testable helpers (feature-independent)
- `is_newer(current: &str, candidate: &str) -> bool` — semver-ish comparison used
  to decide whether a manifest version warrants notifying. (Tauri's check already
  compares, but we keep our own tested helper for the tray/label logic and to guard
  against equal-version edge cases.)
- `tray_menu_items(update: Option<&UpdateInfo>) -> Vec<MenuSpec>` — returns the
  ordered menu spec (Test box, Test palette, optional "Install update — vX.Y.Z",
  Quit) so the assembly is testable without a live `AppHandle`.
- `update_status_label(state, version) -> String` — the panel status text.

---

## 4. Tray integration

The tray menu is built once in `setup()`. To mutate it we store the `TrayIcon`
handle in `AppState.tray` and, when an update is found, rebuild the menu from
`tray_menu_items(Some(info))` and call `tray.set_menu(new_menu)`.

- New item id `update` labeled **"Install update — vX.Y.Z"**, inserted just above
  **Quit**.
- Selecting it opens the settings panel to the Updates section (so the download
  progress and the Restart-now confirmation have a home) — i.e. it shows the panel
  and emits `ma://focus-updates`.
- In a dev build (feature off) the item is never added; the menu is exactly today's
  (Test box, Test palette, Quit).

---

## 5. Panel (frontend) + install flow

### Updates section (new drawer, alongside Appearance / Attention / Media / General)
Shows:
- **Current version** (`vX.Y.Z`, from `get_update_status`).
- **Status line**: `Up to date` / `Checking…` / `Update available: vX.Y.Z` /
  `Downloading… NN%` / `Update ready`.
- **Check now** button (calls `check_for_update`).
- When available: collapsible **release notes** + an **Install** button.
- Dev build (feature off): a single muted line "Updates are managed by your dev
  build" — no buttons.

### Install flow ("prompt, then restart")
1. User clicks **Install** → `install_update()`; button becomes `Downloading…`
   with a percentage fed by `ma://update-progress`.
2. On completion the section swaps to **"Update ready — Restart now?"** with
   **Restart** and **Later** buttons.
3. **Restart** → `restart_app()` (`app.restart()`); the NSIS installer having
   already staged/applied the new binary, the daemon relaunches on the new version.
   **Later** → leaves state `ready`; the tray item and panel keep offering Restart.

Nothing restarts without an explicit confirm, so an in-flight approval box is never
pulled out from under the user.

Event/casing conventions follow the existing code: `ma://…` events, camelCase in
JSON returned to the frontend, snake_case Rust internally.

---

## 6. Testing

- **Rust unit tests** (pure helpers, no live Tauri): `is_newer` across
  greater/lesser/equal/malformed inputs; `tray_menu_items` with and without an
  update; `update_status_label` per state.
- **Vitest** for the Updates panel section rendering across states
  (uptodate / available / downloading / ready / dev-build-disabled), mocking the
  update commands and `ma://` events.
- **Manual end-to-end** (documented in `RELEASING.md`): publish a throwaway release
  with a bumped version, run an *installed* shared build (feature on), and verify
  startup check → tray item appears → panel Install → progress → Restart → relaunch
  on the new version. Win32/installer behavior can't be unit-tested; this is the
  acceptance gate.

---

## 7. Docs

- **`docs/RELEASING.md`** (new): the by-hand release runbook — bump version, the
  two build commands (dev vs `--features updater`), signer setup + key backup,
  building the installer, generating `latest.json`, creating the GitHub Release and
  uploading the three artifacts, and the manual end-to-end verification. Also the
  "don't install the shared build on the dev machine" rule.
- **`README.md` / `docs/INSTALL.md`**: a short "Updating" note for end users (the
  app tells you and installs in place) and, for the author, a pointer to
  `RELEASING.md`.
- **`CLAUDE.md`**: note the dev-vs-release build split (`--features updater` is the
  release-only command) so future work doesn't accidentally ship or break it.

---

## Affected files (anticipated)

- `app/src-tauri/Cargo.toml` — `updater` feature + gated `tauri-plugin-updater` dep.
- `app/src-tauri/tauri.conf.json` — `plugins.updater`, `createUpdaterArtifacts`.
- `app/src-tauri/capabilities/*.json` — updater + restart permissions for `settings`.
- `app/src-tauri/src/lib.rs` — register plugin (gated), store tray handle, startup
  auto-check, wire new commands + `update` menu event.
- `app/src-tauri/src/settings_window.rs` — `AppState` fields, status/label/menu
  helpers, the new commands.
- `app/src-tauri/src/updater.rs` *(new)* — the feature-gated check/download/install
  glue + pure helpers.
- `app/src/settings*.ts` + CSS — the Updates drawer and install flow.
- `docs/RELEASING.md` *(new)*, `README.md`, `docs/INSTALL.md`, `CLAUDE.md`.

## Open questions / risks

- **NSIS vs MSI:** updater works with NSIS on Windows; confirm the bundle emits the
  NSIS `-setup.exe` (current `bundle.targets: "all"` should). If MSI is preferred,
  updater supports it too but NSIS is the smoother in-place path.
- **Key custody:** the private signing key must be backed up before the first
  release; document prominently in `RELEASING.md`.
- **First-release chicken-and-egg:** existing (author-only) installs have no updater
  and no baked pubkey; the *first* build carrying the updater is installed manually.
  Auto-update works from that build forward.
