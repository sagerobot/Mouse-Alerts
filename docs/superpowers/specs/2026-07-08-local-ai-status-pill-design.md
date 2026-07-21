# Local AI status pill — design

**Date:** 2026-07-08
**Status:** Approved (brainstorm), pending spec review

## Problem

The AI summary / quick-reply suggestions silently do nothing when the configured local
LLM endpoint (`quick_reply.ai.base_url`, e.g. LM Studio on `localhost:1234`) isn't
running. All failures log to stderr only, so there is no signal anywhere in the UI. The
original trigger for this work: LM Studio's server doesn't autostart at login, so a reboot
silently disables AI until the user manually runs `lms server start`.

Autostart was rejected as the fix — it causes hard-to-diagnose issues for other users.
Instead: a **status pill** in the tray panel that shows whether Local AI is reachable, and
(for a recognized local backend) doubles as a one-click **start** button.

## Goals

- A header pill, mirroring the existing green "Listening / Claude Code" pill, that shows
  Local AI online (blue) / offline (gray).
- Backend-agnostic status: works for any OpenAI-compatible endpoint (LM Studio, Ollama,
  llama.cpp, remote URL).
- One-click start for LM Studio (the user's backend), structured so other local backends
  can slot in later without rework.
- **Zero new config** — reads the existing `quick_reply.ai`.

## Non-goals (explicitly out of scope)

- Autostart / login registration of any LLM server.
- Ollama (or other) start support in this cut (Ollama already runs as a login service, so
  it rarely needs a manual start — YAGNI). The registry leaves room for it.
- A generic user-configurable "start command" field.
- Any change to how suggestions/summaries are generated.

## The pill — states

Lives in the tray-panel header (`.sp-head`, `app/src/settings-ui.ts`), reusing the existing
`.sp-pill` / `.sp-dot` styling, clustered next to the green Listening pill in the top corner.
A new blue token `--sp-ai` alongside `--sp-ok`.

| Condition | Dot | Label | Tooltip | Click |
|---|---|---|---|---|
| AI enabled + endpoint answers | **blue** (`--sp-ai`) | "Local AI" | "Local AI online" | — |
| AI enabled + unreachable + **startable** (LM Studio + `lms` present) | gray (`--sp-fg-dim`) | "Local AI offline" | "LM Studio isn't running — click to start it" | **start** |
| AI enabled + unreachable + not startable (remote/unknown, or `lms` missing) | gray | "Local AI offline" | "Local AI unreachable — start your AI server" | none |
| AI disabled (`quick_reply.ai.enabled == false`) | — | pill hidden | — | — |

Placement/label are visual details tunable live in `tauri dev`.

## Architecture

### Rust — generic probe (reuse `crates/suggest`)

Add to `suggest` (owns the endpoint shape + reqwest client already):

```rust
/// True if the endpoint answers `GET {base_url}/models` within a short timeout.
/// Backend-agnostic reachability check for any OpenAI-compatible server.
pub async fn endpoint_reachable(ep: &Endpoint) -> bool;
```

Short timeout (~1.5s). Any error → `false` (never surfaces).

### Rust — backend registry (`app/src-tauri/src/local_ai.rs`, new)

```rust
pub enum Backend { LmStudio, Other }

/// Pure: classify the configured endpoint from its base_url.
/// localhost/127.0.0.1 + port 1234 -> LmStudio; everything else (remote, Ollama,
/// unknown) -> Other. Tolerates trailing `/v1`, missing scheme.
pub fn detect_backend(base_url: &str) -> Backend;

/// Is `lms` runnable? (on PATH, or the known ~/.lmstudio/bin/lms.exe)
pub fn lms_available() -> bool;

/// Start LM Studio: run `lms server start` (blocking, quick), then spawn
/// `lms load <model>` in the BACKGROUND so the first suggestion isn't a slow cold
/// JIT load. Returns Err(msg) on spawn failure.
pub fn start_lm_studio(model: &str) -> Result<(), String>;
```

`startable = matches!(detect_backend(url), LmStudio) && lms_available()`.

### Tauri commands (`app/src-tauri/src/settings_window.rs` + registered in `lib.rs`)

```rust
struct AiPillState { enabled: bool, online: bool, startable: bool }

#[tauri::command] async fn probe_local_ai(state) -> AiPillState;
// Reads quick_reply.ai. If !enabled -> {enabled:false,...}. Else:
//   online = suggest::endpoint_reachable(&ep).await
//   startable = local_ai backend is LmStudio && lms_available()

#[tauri::command] async fn start_local_ai(state) -> Result<(), String>;
// Detect backend; if LmStudio -> local_ai::start_lm_studio(&model). Else Err.
```

### Frontend (`app/src/settings.ts` + `settings-ui.ts` + `settings.css`)

- Render the pill in the header markup (hidden by default).
- `refreshAiPill()`: `invoke('probe_local_ai')` → set dot color / label / tooltip / hidden /
  clickable per the state table.
- Poll: on window show, every ~3s **while the panel is visible** (gate on
  `document.visibilityState`), and immediately after a start click.
- Click handler (only when `startable`): `invoke('start_local_ai')`, show a transient
  "starting…" state, then resume polling; pill flips blue when `/models` answers. On Err,
  a brief inline note; pill stays gray.

## Error handling

- Probe never errors to UI — unreachable = gray, full stop.
- Start failure returns `Err(String)` → brief inline note; quiet, best-effort, matching the
  rest of the app.

## Testing

**Rust unit:**
- `detect_backend`: `http://localhost:1234/v1` → LmStudio; `http://127.0.0.1:1234` →
  LmStudio; `http://localhost:11434/v1` → Other; `https://api.example.com/v1` → Other;
  base_url without scheme / with trailing slash parse correctly.
- `startable` gating logic.

**Vitest:** pill renders blue / gray-clickable / gray-static / hidden per `AiPillState`;
gray+startable click invokes `start_local_ai`; disabled → hidden; tooltips match the table.

**Untestable glue (verify by running):** the HTTP probe and the `lms` process spawn.

## Files touched

- `crates/suggest/src/client.rs` — `endpoint_reachable`.
- `app/src-tauri/src/local_ai.rs` — new module (backend detect, lms_available, start).
- `app/src-tauri/src/settings_window.rs` — two commands + `AiPillState`.
- `app/src-tauri/src/lib.rs` — register commands, `mod local_ai`.
- `app/src/settings-ui.ts` — pill markup.
- `app/src/settings.ts` — probe/poll/click wiring.
- `app/src/settings.css` — `--sp-ai` token + pill states.
- Tests alongside each.
