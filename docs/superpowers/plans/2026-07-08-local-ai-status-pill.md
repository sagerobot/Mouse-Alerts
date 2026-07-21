# Local AI Status Pill Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a tray-panel header pill that shows whether the configured local LLM endpoint is reachable (blue online / gray offline), and starts LM Studio on click when the endpoint is a local LM Studio server.

**Architecture:** A backend-agnostic reachability probe (`GET {base_url}/models`) drives the pill's blue/gray state for any OpenAI-compatible endpoint. A small backend registry (`local_ai.rs`) recognizes LM Studio from the `base_url` and offers a one-click `lms server start`. Two Tauri commands bridge Rust to a vanilla-TS pill that polls while the panel is visible. No new config — reads the existing `quick_reply.ai`.

**Tech Stack:** Rust (Tauri v2 commands, `reqwest` via `crates/suggest`, `std::process`), vanilla TypeScript + CSS frontend, Vitest + `cargo test`.

## Global Constraints

- Windows-only. `app` crate is Tauri — for a real daemon build use `cd app && npx tauri build --no-bundle` (NEVER bare `cargo build -p app`), and stop the running daemon first (`Get-Process app | Stop-Process -Force`). Plain `cargo test`/`cargo build -p suggest` are fine for crate-level checks and unit tests.
- No new config keys. The pill reads `classify::Config.quick_reply.ai` (fields: `enabled`, `base_url`, `model`, `api_key`).
- `AiPillState` fields are single words (`enabled`/`online`/`startable`) → serde JSON already matches the frontend camelCase expectation; no case mapping needed.
- Best-effort, quiet: the probe NEVER surfaces an error (unreachable = gray). Start failure returns `Err(String)` shown as a brief inline state only.
- Follow existing patterns: async commands look like `ai_list_models` (`state: tauri::State<'_, AppState>) -> Result<T, String>`), header markup lives in `app/src/settings-ui.ts`, pill styling reuses `.sp-pill`/`.sp-dot`/`.sp-status`.

---

## File Structure

- **Create** `app/src-tauri/src/local_ai.rs` — backend registry: `detect_backend`, `host_port`, `lms_available`, `start_lm_studio` (+ unit tests).
- **Modify** `crates/suggest/src/client.rs` — add `endpoint_reachable` (short-timeout `GET /models`).
- **Modify** `app/src-tauri/src/settings_window.rs` — `AiPillState` + `probe_local_ai` + `start_local_ai` commands.
- **Modify** `app/src-tauri/src/lib.rs` — `mod local_ai;` + register the two commands.
- **Modify** `app/src/settings-ui.ts` — header pill markup + exported pure `aiPillView`.
- **Modify** `app/src/settings.ts` — probe/poll/click wiring.
- **Modify** `app/src/settings.css` — `--sp-ai` token + `.sp-ai-pill` states.
- **Modify** `app/src/settings-ui.test.ts` — Vitest for `aiPillView` + pill presence.

---

## Task 1: Backend-agnostic reachability probe

**Files:**
- Modify: `crates/suggest/src/client.rs` (add after `list_models`, ~line 61)
- Test: `crates/suggest/src/client.rs` (inline `#[cfg(test)]` — add module if absent)

**Interfaces:**
- Consumes: existing `Endpoint`, `client_with_timeout`, `auth`, `url` (all in `client.rs`).
- Produces: `pub async fn endpoint_reachable(ep: &Endpoint) -> bool`

- [ ] **Step 1: Write the failing test**

Add to `crates/suggest/src/client.rs` (append an inline test module; if a `#[cfg(test)] mod tests` already exists there, add the test into it):

```rust
#[cfg(test)]
mod reachable_tests {
    use super::*;

    #[tokio::test]
    async fn unreachable_endpoint_is_false() {
        // Nothing listens on port 1 -> connection refused -> false (fast, deterministic).
        let ep = Endpoint { base_url: "http://127.0.0.1:1/v1".into(), model: String::new(), api_key: String::new() };
        assert!(!endpoint_reachable(&ep).await);
    }
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p suggest reachable`
Expected: FAIL to compile — `cannot find function 'endpoint_reachable'`.

- [ ] **Step 3: Write minimal implementation**

Add after `list_models` (after line ~61) in `crates/suggest/src/client.rs`:

```rust
/// Short timeout for the status-pill probe — a liveness check, not a real request.
const PROBE_TIMEOUT: Duration = Duration::from_millis(1500);

/// Backend-agnostic reachability: true iff `GET {base_url}/models` answers 2xx within a short
/// timeout. Any failure (server down, connection refused, timeout, non-2xx) -> false. Used by
/// the Local AI status pill; never surfaces an error.
pub async fn endpoint_reachable(ep: &Endpoint) -> bool {
    match auth(client_with_timeout(PROBE_TIMEOUT).get(url(ep, "models")), ep).send().await {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p suggest reachable`
Expected: PASS (`unreachable_endpoint_is_false ... ok`).

- [ ] **Step 5: Commit**

```bash
git add crates/suggest/src/client.rs
git commit -m "feat(suggest): add endpoint_reachable probe for the status pill"
```

---

## Task 2: LM Studio backend registry (`local_ai.rs`)

**Files:**
- Create: `app/src-tauri/src/local_ai.rs`
- Test: same file (inline `#[cfg(test)]`)

**Interfaces:**
- Consumes: nothing (std only).
- Produces:
  - `pub enum Backend { LmStudio, Other }`
  - `pub fn detect_backend(base_url: &str) -> Backend`
  - `pub fn lms_available() -> bool`
  - `pub fn start_lm_studio(model: &str) -> Result<(), String>`

- [ ] **Step 0: Declare the module so the test binary compiles it**

In `app/src-tauri/src/lib.rs`, alongside the other `mod` declarations (e.g. near `mod settings_window;`), add:

```rust
mod local_ai;
```

(Without this the new file isn't part of the crate and `cargo test -p app` silently runs zero tests from it.)

- [ ] **Step 1: Write the failing test**

Create `app/src-tauri/src/local_ai.rs` with ONLY the test module first:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_lm_studio_on_localhost_1234() {
        assert!(matches!(detect_backend("http://localhost:1234/v1"), Backend::LmStudio));
        assert!(matches!(detect_backend("http://127.0.0.1:1234/v1"), Backend::LmStudio));
        assert!(matches!(detect_backend("http://localhost:1234"), Backend::LmStudio));
    }

    #[test]
    fn other_for_ollama_remote_and_odd_ports() {
        assert!(matches!(detect_backend("http://localhost:11434/v1"), Backend::Other));
        assert!(matches!(detect_backend("https://api.example.com/v1"), Backend::Other));
        assert!(matches!(detect_backend("http://192.168.1.5:1234/v1"), Backend::Other));
        assert!(matches!(detect_backend("not a url"), Backend::Other));
    }
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p app local_ai`
Expected: FAIL to compile — `detect_backend`/`Backend` not found (the `mod local_ai;` from Step 0 is what makes this a compile error rather than zero tests).

- [ ] **Step 3: Write minimal implementation**

Prepend to `app/src-tauri/src/local_ai.rs` (above the test module):

```rust
//! Recognizing and starting the user's LOCAL AI backend. Status detection itself is
//! backend-agnostic (see `suggest::endpoint_reachable`); only *starting* a server is
//! backend-specific, so this module is a small registry. LM Studio is the only backend
//! wired up today; the shape leaves room for Ollama/others without rework.

use std::path::{Path, PathBuf};
use std::process::Command;

pub enum Backend {
    LmStudio,
    Other,
}

/// Parse `host` and `port` out of a base_url like `http://localhost:1234/v1`. Tolerates a
/// missing scheme, a trailing path, and userinfo. Returns None when there's no explicit port.
fn host_port(base_url: &str) -> Option<(String, u16)> {
    let after = base_url.split_once("://").map(|(_, r)| r).unwrap_or(base_url);
    let authority = after.split('/').next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or(authority); // strip userinfo
    let (host, port) = authority.rsplit_once(':')?;
    Some((host.to_string(), port.parse().ok()?))
}

fn is_localhost(host: &str) -> bool {
    host == "localhost" || host == "127.0.0.1" || host == "::1"
}

/// Classify the configured endpoint. localhost + port 1234 -> LM Studio; everything else
/// (Ollama's 11434, remote URLs, unknown) -> Other. Pure -> unit-tested.
pub fn detect_backend(base_url: &str) -> Backend {
    match host_port(base_url) {
        Some((host, 1234)) if is_localhost(&host) => Backend::LmStudio,
        _ => Backend::Other,
    }
}

/// Locate the `lms` CLI: the known installer path first, then PATH. No subprocess (cheap
/// enough to call on every poll).
fn lms_path() -> Option<PathBuf> {
    if let Some(up) = std::env::var_os("USERPROFILE") {
        let p = Path::new(&up).join(".lmstudio").join("bin").join("lms.exe");
        if p.is_file() {
            return Some(p);
        }
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join("lms.exe")).find(|p| p.is_file())
}

pub fn lms_available() -> bool {
    lms_path().is_some()
}

/// Start LM Studio's local server (`lms server start`, quick & blocking), then preload the
/// configured model in the background so the first suggestion isn't a slow cold JIT load.
/// CREATE_NO_WINDOW avoids a console flash. Best-effort: the model preload is fire-and-forget.
pub fn start_lm_studio(model: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let lms = lms_path().ok_or_else(|| "lms CLI not found".to_string())?;
    let status = Command::new(&lms)
        .args(["server", "start"])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("failed to run lms server start: {e}"))?;
    if !status.success() {
        return Err(format!("lms server start exited with {status}"));
    }
    if !model.is_empty() {
        let (lms, model) = (lms.clone(), model.to_string());
        std::thread::spawn(move || {
            let _ = Command::new(&lms)
                .args(["load", &model, "-y"])
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        });
    }
    Ok(())
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p app local_ai`
Expected: PASS (`detects_lm_studio_on_localhost_1234 ... ok`, `other_for_ollama_remote_and_odd_ports ... ok`). Dead-code warnings for the not-yet-called `pub fn`s are expected until Task 3 wires them in.

- [ ] **Step 5: Commit**

```bash
git add app/src-tauri/src/local_ai.rs app/src-tauri/src/lib.rs
git commit -m "feat(app): local_ai backend registry (detect LM Studio, start server)"
```

---

## Task 3: Tauri commands + registration

**Files:**
- Modify: `app/src-tauri/src/settings_window.rs` (add commands near `ai_list_models`, ~line 355)
- Modify: `app/src-tauri/src/lib.rs` (add commands to `invoke_handler`, ~line 240; `mod local_ai;` was added in Task 2)

**Interfaces:**
- Consumes: `endpoint_from` (settings_window.rs), `suggest::endpoint_reachable` (Task 1), `crate::local_ai::{detect_backend, lms_available, start_lm_studio, Backend}` (Task 2, module already declared in lib.rs), `AppState.config`.
- Produces: `probe_local_ai() -> Result<AiPillState, String>`, `start_local_ai() -> Result<(), String>`, `struct AiPillState { enabled, online, startable }`.

- [ ] **Step 1: Write the commands**

In `app/src-tauri/src/settings_window.rs`, add after `ai_test_connection` (~line 368):

```rust
/// State of the Local AI status pill (see the status-pill design). All fields are single
/// words, so serde JSON already matches the frontend's camelCase reads.
#[derive(serde::Serialize)]
pub struct AiPillState {
    pub enabled: bool,
    pub online: bool,
    pub startable: bool,
}

/// Probe the configured AI endpoint for the status pill. Never errors to the UI: a disabled
/// or unreachable endpoint is just `online: false`. `startable` is true only when the endpoint
/// is an offline *local LM Studio* whose `lms` CLI is present.
#[tauri::command]
pub async fn probe_local_ai(state: tauri::State<'_, AppState>) -> Result<AiPillState, String> {
    let (enabled, ep, base_url) = {
        let cfg = state.config.lock().unwrap();
        let ai = &cfg.quick_reply.ai;
        (ai.enabled, endpoint_from(ai), ai.base_url.clone())
    };
    if !enabled {
        return Ok(AiPillState { enabled: false, online: false, startable: false });
    }
    let online = suggest::endpoint_reachable(&ep).await;
    let startable = !online
        && matches!(crate::local_ai::detect_backend(&base_url), crate::local_ai::Backend::LmStudio)
        && crate::local_ai::lms_available();
    Ok(AiPillState { enabled: true, online, startable })
}

/// Start the local AI server for a recognized local backend (LM Studio today). `lms server
/// start` returns within a few seconds; briefly blocking one async worker on a user click is
/// acceptable (the model preload it kicks off is backgrounded inside `start_lm_studio`).
#[tauri::command]
pub async fn start_local_ai(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let (base_url, model) = {
        let cfg = state.config.lock().unwrap();
        (cfg.quick_reply.ai.base_url.clone(), cfg.quick_reply.ai.model.clone())
    };
    match crate::local_ai::detect_backend(&base_url) {
        crate::local_ai::Backend::LmStudio => crate::local_ai::start_lm_studio(&model),
        crate::local_ai::Backend::Other => Err("no known way to start this endpoint".into()),
    }
}
```

- [ ] **Step 2: Register the commands**

In `app/src-tauri/src/lib.rs` `tauri::generate_handler!` / `invoke_handler` list (near `settings_window::ai_list_models` if present, else with the other `settings_window::*` entries, ~line 240), add:

```rust
            settings_window::probe_local_ai,
            settings_window::start_local_ai,
```

- [ ] **Step 3: Build to verify it compiles**

Run: `cargo build -p app`
Expected: compiles clean (dev-mode binary is fine for a compile check; do NOT run this as the daemon). The Task 2 dead-code warnings for `local_ai`'s functions are gone now that they're called.

- [ ] **Step 4: Commit**

```bash
git add app/src-tauri/src/settings_window.rs app/src-tauri/src/lib.rs
git commit -m "feat(app): probe_local_ai + start_local_ai tauri commands"
```

---

## Task 4: Pill view logic + markup + CSS

**Files:**
- Modify: `app/src/settings-ui.ts` (header markup ~line 171; export `aiPillView`)
- Modify: `app/src/settings.css` (`--sp-ai` token + `.sp-ai-pill` rules)
- Test: `app/src/settings-ui.test.ts`

**Interfaces:**
- Produces:
  - `export type AiPillState = { enabled: boolean; online: boolean; startable: boolean }`
  - `export function aiPillView(s: AiPillState): { state: "hidden" | "online" | "offline"; startable: boolean; label: string; title: string }`
  - Header contains `<span class="sp-pill sp-ai-pill" data-state="hidden">…</span>` before the Listening pill.

- [ ] **Step 1: Write the failing test**

Add to `app/src/settings-ui.test.ts`:

```ts
import { aiPillView } from "./settings-ui";

describe("aiPillView", () => {
  it("hides when AI is disabled", () => {
    expect(aiPillView({ enabled: false, online: false, startable: false }).state).toBe("hidden");
  });
  it("blue online with plain tooltip", () => {
    const v = aiPillView({ enabled: true, online: true, startable: false });
    expect(v.state).toBe("online");
    expect(v.label).toBe("Local AI");
    expect(v.title).toBe("Local AI online");
    expect(v.startable).toBe(false);
  });
  it("gray + startable prompts to start LM Studio", () => {
    const v = aiPillView({ enabled: true, online: false, startable: true });
    expect(v.state).toBe("offline");
    expect(v.label).toBe("Local AI offline");
    expect(v.startable).toBe(true);
    expect(v.title).toBe("LM Studio isn't running - click to start it");
  });
  it("gray + not startable shows the generic hint", () => {
    const v = aiPillView({ enabled: true, online: false, startable: false });
    expect(v.state).toBe("offline");
    expect(v.title).toBe("Local AI unreachable - start your AI server");
  });
});
```

Also assert the pill is in the header (add near the existing `.sp-head .sp-pill` assertion in the render test):

```ts
    expect(el.querySelector(".sp-head .sp-ai-pill")).toBeTruthy();
```

Note: tooltips use an ASCII hyphen `-` (not an em dash) to keep the assertion and source byte-identical.

- [ ] **Step 2: Run test to verify it fails**

Run: `cd app && npx vitest run settings-ui`
Expected: FAIL — `aiPillView is not a function` / `.sp-ai-pill` is null.

- [ ] **Step 3a: Implement `aiPillView` and export the type**

Add to `app/src/settings-ui.ts` (top-level, e.g. above `buildPanel`):

```ts
export type AiPillState = { enabled: boolean; online: boolean; startable: boolean };

/** Pure view model for the Local AI pill — maps daemon state to dot/label/tooltip. */
export function aiPillView(s: AiPillState): {
  state: "hidden" | "online" | "offline";
  startable: boolean;
  label: string;
  title: string;
} {
  if (!s.enabled) return { state: "hidden", startable: false, label: "Local AI", title: "" };
  if (s.online) return { state: "online", startable: false, label: "Local AI", title: "Local AI online" };
  return {
    state: "offline",
    startable: s.startable,
    label: "Local AI offline",
    title: s.startable
      ? "LM Studio isn't running - click to start it"
      : "Local AI unreachable - start your AI server",
  };
}
```

- [ ] **Step 3b: Add the pill markup**

In `app/src/settings-ui.ts`, in the `.sp-head` template (line ~171), insert the AI pill immediately BEFORE the existing `<span class="sp-pill">…Listening…</span>`:

```ts
    `<div class="sp-head"><span class="sp-logo" title="${TIPS.app}"></span><span class="sp-title" title="${TIPS.app}">Mouse Alerts</span><span class="sp-pill sp-ai-pill" data-state="hidden" data-startable="false"><span class="sp-dot"></span><span class="sp-status">Local AI</span></span><span class="sp-pill"><span class="sp-dot"></span><span class="sp-status" title="${TIPS.status}">Listening</span></span></div>` +
```

- [ ] **Step 3c: Add the CSS**

In `app/src/settings.css`, add the token to `:root` (next to `--sp-ok`) and the pill rules (after the `.sp-status` block, ~line 23):

```css
:root { --sp-ai: #89b4fa; }
.sp-ai-pill[data-state="hidden"] { display: none; }
.sp-ai-pill[data-state="online"] .sp-dot { background: var(--sp-ai); box-shadow: 0 0 6px var(--sp-ai); }
.sp-ai-pill[data-state="online"] .sp-status { color: var(--sp-ai); }
.sp-ai-pill[data-state="offline"] .sp-dot { background: var(--sp-fg-dim); box-shadow: none; }
.sp-ai-pill[data-state="offline"] .sp-status { color: var(--sp-fg-dim); }
.sp-ai-pill[data-startable="true"] { cursor: pointer; }
```

(If `:root` already exists in `settings.css`, add `--sp-ai` to it rather than duplicating the selector.)

- [ ] **Step 4: Run tests to verify they pass**

Run: `cd app && npx vitest run settings-ui && npx tsc --noEmit`
Expected: PASS all `aiPillView` cases + `.sp-ai-pill` present; typecheck clean.

- [ ] **Step 5: Commit**

```bash
git add app/src/settings-ui.ts app/src/settings.css app/src/settings-ui.test.ts
git commit -m "feat(panel): Local AI pill view model, markup, and styles"
```

---

## Task 5: Wire probing, polling, and click; end-to-end verify

**Files:**
- Modify: `app/src/settings.ts` (add pill wiring near the `renderHook` block, ~line 178)

**Interfaces:**
- Consumes: `aiPillView`, `AiPillState` (Task 4); `invoke` (already imported in settings.ts); Tauri commands `probe_local_ai`, `start_local_ai` (Task 3).

- [ ] **Step 1: Add the wiring**

In `app/src/settings.ts`, import `aiPillView`/`AiPillState` from `./settings-ui` (extend the existing import from that module if present), then add:

```ts
function applyAiPill(s: AiPillState) {
  const pill = panel.querySelector<HTMLElement>(".sp-ai-pill");
  if (!pill) return;
  const v = aiPillView(s);
  pill.dataset.state = v.state;
  pill.dataset.startable = String(v.startable);
  pill.title = v.title;
  const label = pill.querySelector<HTMLElement>(".sp-status");
  if (label) label.textContent = v.label;
}

function refreshAiPill() {
  invoke<AiPillState>("probe_local_ai").then(applyAiPill).catch(() => {});
}

// Click a startable (gray + LM Studio) pill to start the server; re-probe after.
panel.querySelector<HTMLElement>(".sp-ai-pill")?.addEventListener("click", async () => {
  const pill = panel.querySelector<HTMLElement>(".sp-ai-pill");
  if (!pill || pill.dataset.startable !== "true") return;
  const label = pill.querySelector<HTMLElement>(".sp-status");
  if (label) label.textContent = "Starting...";
  pill.dataset.startable = "false";
  try {
    await invoke("start_local_ai");
  } catch {
    /* leave it gray; next poll reflects reality */
  }
  refreshAiPill();
});

refreshAiPill();
setInterval(() => {
  if (document.visibilityState === "visible") refreshAiPill();
}, 3000);
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") refreshAiPill();
});
```

- [ ] **Step 2: Typecheck + full frontend suite**

Run: `cd app && npx tsc --noEmit && npx vitest run`
Expected: clean typecheck; all tests pass.

- [ ] **Step 3: Full Rust + frontend gate**

Run (repo root): `cargo test`
Expected: all crates pass (includes Task 1 `suggest` + Task 2 `local_ai`).

- [ ] **Step 4: End-to-end verify in the real app**

This exercises the untestable glue (HTTP probe + `lms` spawn). Stop the daemon, then run dev:

```powershell
Get-Process app -ErrorAction SilentlyContinue | Stop-Process -Force
cd app; npx tauri dev
```

Verify by opening the tray panel:
1. With LM Studio **stopped** (`lms server stop`) and AI enabled → pill is **gray** "Local AI offline", tooltip "LM Studio isn't running - click to start it".
2. **Click** the gray pill → within a few seconds it flips **blue** "Local AI online" (server started). Confirm with `lms server status`.
3. Toggle AI **off** in AI settings → pill disappears. Toggle on → reappears.
4. (Optional) point `base_url` at `http://localhost:11434/v1` (Ollama) with it stopped → gray, tooltip "Local AI unreachable - start your AI server", NOT clickable.

- [ ] **Step 5: Commit**

```bash
git add app/src/settings.ts
git commit -m "feat(panel): probe/poll/click wiring for the Local AI pill"
```

---

## Notes for the implementer

- Do NOT run `cargo build --release -p app` or a plain `cargo run` as the daemon — only `npx tauri build --no-bundle` embeds prod assets. For this plan, `cargo build -p app` / `cargo test -p app` are compile/test checks only; `npx tauri dev` is for the live verification in Task 5.
- If a real daemon rebuild is wanted after merge: stop the daemon, `cd app && npx tauri build --no-bundle`, then `Start-Process "target\release\app.exe"`.
- Keep `.css`/`.ts` byte content ASCII where asserted in tests (tooltips use `-`, not em dashes).
