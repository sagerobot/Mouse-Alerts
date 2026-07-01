# Suppress "Waiting" Alerts During Background Tasks — Design

**Date:** 2026-07-01
**Status:** Approved (brainstorm), pending spec review
**Branch:** `feat/suppress-bg-alerts`

## Goal

Stop the Stop-hook "Waiting for you" nudge from firing when Claude Code only ended
its turn to **wait on a background task** (a `Task`/`Agent` or `Bash` launched with
`run_in_background`) that will auto-resume it. Those alerts are spurious — Claude
isn't waiting on the *user* — and they're the main day-to-day annoyance.

## The signal (researched 2026-07-01)

As of **Claude Code v2.1.145+**, the `Stop` hook's stdin payload includes a
**`background_tasks` array** listing currently-running background tasks. A non-empty
array means Claude stopped with background work pending. This is the official,
reliable signal — no transcript parsing (the transcript JSONL format is internal and
unstable per the docs). The per-element object shape is **undocumented**, so we only
check emptiness (treat items as opaque). Older Claude Code omits the field → reads as
empty → no suppression (graceful degradation).

## Decisions (from brainstorming)

| Question | Decision |
|---|---|
| User-controllable? | **Yes** — a settings toggle (default **on**). |
| Where detected? | In the **hook** (only it sees the `Stop` payload). |
| Where gated? | In the **daemon** (config + decision live there, like every other setting). |
| Scope | Only the Stop-hook **Notification** ("waiting" nudge). Approvals/Questions never affected. |

## Non-goals (YAGNI)

- No suppression of Approval or Question alerts (the `background_tasks` field only
  exists on `Stop`; those tools never carry it).
- No inspection of the `background_tasks` item contents (shape undocumented) — only
  non-empty vs empty.
- No `session_crons` handling (unconfirmed in the published schema; out of scope).

---

## 1. Detection — hook (`crates/hook`)

- Add a pure helper: `fn has_background_tasks(v: &serde_json::Value) -> bool` —
  returns `true` iff `v["background_tasks"]` is an array with ≥ 1 element. Absent /
  null / empty / non-array → `false`. Pure → unit-tested.
- In `stop_notification` (or `main`'s `Stop` branch), set the new `Request` field
  `has_background_tasks` from that helper on the notification request.
- The hook still *sends* the notification (fire-and-forget as today); the daemon
  decides whether to show it. This keeps config-reading out of the hook (the hook
  stays a thin stdin/stdout + pipe binary; it does not read `config.toml`).

## 2. Wire type — protocol (`crates/protocol`)

- Add to `Request`: `#[serde(default)] pub has_background_tasks: bool`. Defaults to
  `false` so older frames (and every non-Stop request, which never sets it) parse and
  behave exactly as today. All existing `Request { .. }` literals add
  `has_background_tasks: false` (or the computed value in the hook's Stop path).

## 3. Gating — daemon (`crates/classify` + `crates/server`)

- New config field `classify::Config.suppress_on_background_tasks: bool`, default
  **`true`** (follows the existing `#[serde(default = "default_…")]` + `impl Default`
  pattern).
- New pure predicate (in `classify` or `server`, wherever unit-testable):
  `fn suppress_notification(kind: RequestKind, has_bg: bool, flag: bool) -> bool` —
  returns `true` **only** when `kind == Notification && has_bg && flag`. Never
  suppresses Approval/Question. Unit-tested across the truth table.
- In the daemon's request handling (`server::handle_request`, before it presents the
  box — mirroring the existing early short-circuits), when `suppress_notification(..)`
  is true, do **not** present: return the fire-and-forget no-op path for a
  notification (no box, no decision needed). The notification is fire-and-forget, so
  suppression is simply "don't show it."

## 4. Settings (`app/src-tauri` + `app/src`)

- Panel toggle in the **Attention** drawer (`settings-ui.ts`): label ~"Silence
  'waiting' alerts during background tasks", `data-setting="suppress_on_background_tasks"`,
  with a tooltip explaining it.
- Wire the key through `apply_setting` (snake_case `suppress_on_background_tasks`),
  `get_settings` (camelCase `suppressOnBackgroundTasks`), and the frontend `Settings`
  type + `CAMEL` map + `reflect`, exactly like the other boolean toggles. The generic
  `.sp-toggle` click handler persists it via `set_setting` automatically.

## Config addition

| snake_case | type | default | frontend |
|---|---|---|---|
| `suppress_on_background_tasks` | bool | `true` | `suppressOnBackgroundTasks` |

## Data flow

```
Claude ends turn with a background task running
   │
Stop hook → mouse-alerts-hook.exe
   • has_background_tasks(payload) == true
   • Request{ kind: Notification, has_background_tasks: true, .. } over the pipe
   ▼
Daemon handle_request
   • suppress_notification(Notification, true, cfg.suppress_on_background_tasks)==true
   • → no box shown (silent)
```
When the flag is off, or `background_tasks` is empty/absent, the notification shows
exactly as today.

## Testing

- **hook (`cargo test -p hook`)** — `has_background_tasks`: absent, null, `[]`,
  non-array, and `[{...}]` (≥1) → correct bool; the Stop notification carries
  `has_background_tasks` set from the payload.
- **protocol (`cargo test -p protocol`)** — a `Request` frame without the new field
  round-trips with `has_background_tasks == false`; with it set, round-trips true.
- **classify (`cargo test -p classify`)** — `Config` default has
  `suppress_on_background_tasks == true`; `suppress_notification` truth table (only
  Notification+bg+flag suppresses).
- **daemon/settings (`cargo test -p app`)** — `apply_setting` handles the key;
  `get_settings` exposes `suppressOnBackgroundTasks`.
- **frontend (Vitest)** — the Attention drawer contains the
  `suppress_on_background_tasks` toggle.
- **Manual** — start a background agent, confirm no "Waiting for you" box appears; flip
  the toggle off and confirm it returns. (True end-to-end needs a real Stop event, so
  this is the acceptance gate.)

## Affected files

- `crates/hook/src/main.rs` — `has_background_tasks` helper; set the field in the Stop
  notification.
- `crates/protocol/src/lib.rs` — `Request.has_background_tasks` (`#[serde(default)]`);
  update existing literals.
- `crates/classify/src/lib.rs` — `Config.suppress_on_background_tasks` + default;
  `suppress_notification` predicate.
- `crates/server/src/lib.rs` — gate the notification in `handle_request`.
- `app/src-tauri/src/settings_window.rs` — `apply_setting` / `get_settings` for the key.
- `app/src/settings-ui.ts` — Attention-drawer toggle + tip.
- `app/src/settings.ts` — `Settings` type + `CAMEL` + `reflect` for the toggle.

## Open questions / risks

- **`background_tasks` semantics:** we assume non-empty = "background work is pending,
  don't nudge." If a future Claude Code includes *finished* tasks in the array we
  could over-suppress; acceptable given the toggle and the documented "currently
  running" meaning. Revisit if the field's behavior changes.
- **Version:** requires Claude Code ≥ 2.1.145 to have any effect; older versions omit
  the field and the feature is inert (no regression). Worth a one-line note in the
  README/settings tooltip.
- **The "waiting AND has background task" edge case:** the toggle (default on) is the
  escape hatch — a user who wants the nudge in that case turns it off.
