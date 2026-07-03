# AI Settings & Benchmark Window — Design

**Date:** 2026-07-03
**Status:** Approved (pending implementation plan; builds on the merged AI quick replies feature)

## Summary

Move all AI quick-replies configuration and the model benchmark out of the
cramped tray-panel drawer into a **dedicated, decorated, resizable window** —
the first concrete slice of the pinned settings-panel overhaul. The drawer
keeps only the AI enable toggle and an "Open AI settings…" button. The window
adds three benchmark upgrades the drawer never had room for: a **sortable
comparison table**, a **side-by-side per-scenario suggestions view**, and
**persistence of the last run** to disk.

Sequencing (agreed): `feat/ai-quick-replies` merges first (feature is final-
review-clean; live checklist is the gate). This window is the next cycle, on a
fresh branch.

## Window & plumbing

- New window `ai` in `tauri.conf.json` beside `settings`/`box`/`palette`:
  decorated, resizable, default ~900×640, `visible: false` at startup,
  close = hide (not destroy) — same warm-lifecycle as the settings panel.
  New Vite entry `app/ai.html` → `app/src/ai-window.ts` (wiring only; pure
  builders stay in their own modules per repo convention).
- Opened via a new tray context-menu item **"AI settings & benchmark"** and an
  **"Open AI settings…"** button in the drawer, both invoking a new
  `show_ai_window` command. First show centers; position persists thereafter
  (default Tauri behavior on `show()`).
- **Drawer keeps:** the AI enable toggle (writes through `set_ai_settings`,
  passing the other fields through unchanged) + the open button. Everything
  else AI leaves the drawer.
- **Backend deltas:** `show_ai_window` command; `benchmark.rs` emits
  `ma://benchmark` to the `ai` window instead of `settings`; a capability file
  for the `ai` window mirroring the settings window's permissions; per-model
  result persistence (below). All existing commands (`get_quick_replies`,
  `set_ai_settings`, `ai_list_models`, `ai_test_connection`, `run_benchmark`)
  are window-agnostic and unchanged.

## Window UI layout

Two zones:

**Config strip (top, compact):** existing AI card content arranged
horizontally — endpoint, model dropdown + refresh, API key, Test connection +
inline status on one row; judge endpoint fields in a collapsible second row;
the enable toggle mirrored here. The window refreshes its view on window
`focus`, keeping drawer and window toggles consistent without new plumbing.
`readAiCard`/`applyEnabledState` are reused as-is; the window gets its own
layout builder (`buildAiConfigStrip`) in `ai-settings.ts` beside the existing
card builder, and the drawer's card builder shrinks to toggle + open button.

**Benchmark workbench (remainder):**

- Model checkboxes (all installed), judge checkbox, **Run**. Run disables
  while a run is in progress and re-enables when every picked model has
  reported done/error — closes the known double-click/double-GPU-load minor
  from the 1.0 review.
- **Comparison table** (replaces stacked cards): one row per model — model,
  warm ms (colored by the existing `latencyClass` bands), cold ms, judge
  score, verdict. Sortable by warm/cold/score column headers (pure, stable
  sort; nulls last). A `running…` row appears per model and is replaced in
  place (keyed-by-model map, as today). Clicking a row expands per-scenario
  suggestions. **use this** per row sets the config strip's model + saves.
- **Side-by-side view:** scenario picker (the 6 scenario names) over a column
  grid — one column per model showing its suggestions for the selected
  scenario. Reads the same in-memory results; no extra backend calls.
- Table and side-by-side are two view modes (simple toggle) over one
  `Map<model, BenchResult>` feeding two pure renderers.

## Results persistence

- **File:** `%APPDATA%\mouse-alerts\benchmark.json` — data, not settings
  (never touches `Config`/TOML). Shape:
  `{ "savedAt": "<ISO 8601>", "results": [ <BenchResult payloads> ] }`.
- **Write:** `benchmark.rs` upserts each model's terminal result (done OR
  error) into the file as it is emitted; best-effort (`let _ =` on IO error).
  Per-model writes preserve finished models across a crash/close mid-run.
  A new run resets `savedAt` and replaces the results — **last run only**, no
  history accumulation.
- **Read:** new `get_benchmark_results` command returns the file's contents
  (empty on absence/parse failure). `ai-window.ts` hydrates both views on open
  with a "from <date>" caption so stale results read as stale.
- **Accepted limitation:** results are keyed by model name only — no endpoint
  fingerprint. Re-pointing `base_url` between runs makes the caption's date
  the only staleness hint. Fine for a single-user, one-endpoint-at-a-time
  tool; revisit only if it bites.

## Testing

Unit (Vitest, pure builders — repo pattern): comparison-table builder (rows,
`data-speed` bands, running-row replacement, expandable detail, use-this
attrs); sort function (warm/cold/score, stable, nulls last); side-by-side
builder (picker options, column per model, escaping of ALL model-provided
text); slimmed drawer card; Run-button enable-state function (picked set +
terminal events received → enabled?). Rust: `get_benchmark_results` read
(missing/garbage → empty) + upsert write helpers, tested with temp dirs
(pattern: `hook_setup.rs`).

Verified by running: window lifecycle (open/hide/reopen), tray menu + drawer
button, live streaming into the table, persistence across daemon restart,
drawer/window toggle mirroring via focus refresh.

## Cleanup this buys

Drawer sheds the AI card + benchmark (the 2400px animation cap from `723d7d2`
stays as safety; content shrinks back). `settings.ts` sheds the AI/benchmark
wiring to `ai-window.ts` — one window, one `ma://benchmark` listener, and the
card no longer lives inside a re-renderable drawer, removing the re-mount
subtleties documented there.

## Non-goals

- No benchmark history beyond the last run; no endpoint fingerprinting.
- No other drawers move (that's the broader settings overhaul, still pinned).
- No changes to generation, the palette, the turn cache, or config keys.

## Visual pass (2026-07-03, approved)

The window shipped functional but unthemed (default browser chrome). This pass gives it the
same panel look as the tray settings window: the shared `--sp-*` surface tokens (base + all
per-theme overrides) moved from `settings.css` into `theme.css` under one commented section, so
both windows draw from a single source and stay in sync as themes evolve. `ai-window.ts` now
fetches `get_theme` at module init and again on window `focus` (mirroring the drawer/window
toggle-mirroring pattern already used for AI-enabled state), applying it as `data-theme` on
`<html>`. The layout became a workbench: a config-strip card up top, a 230px sidebar card for
the benchmark controls (model picks scroll under a sticky head/run via `.bench-panel`, no DOM
change needed), and a results pane with a small tabbed view toggle and a themed comparison
table/side-by-side view. Pure builders (`ai-settings.ts`, `bench-table.ts`, `benchmark-ui.ts`)
were untouched — only their container markup and CSS changed.

## Post-review additions (2026-07-03, approved)

- **Benchmark timeouts:** `suggest::chat`'s hard-coded 15s reqwest timeout blew up on cold LM
  Studio JIT model loads; `chat_with_timeout` takes a caller timeout (`chat` keeps 15s for the
  live path), and `benchmark.rs` uses a 360s cold / 120s warm budget; `judge` uses a 60s budget.
- **Error causes:** reqwest's `Display` hides the cause; a new `err_chain` walks
  `Error::source()` so failures read "...: operation timed out" / "...: connection refused"
  instead of a bare URL.
- **Stop button:** `AppState.bench_abort` holds the in-flight run/judge's `AbortHandle`; a new
  `stop_benchmark` command cancels it and emits a `cancelled` control event. The Run button is
  now a Run/Stop toggle.
- **Open results file:** `open_benchmark_file` command + a small button opens `benchmark.json`
  in the OS default viewer, mirroring `open_config`.
- **Judge UX:** the judge `<details>` section gained placeholders, an explanatory help line, and
  a "Use Gemini" preset button that fills the endpoint/model (without clobbering existing values).
- **Post-hoc judging:** a new `judge_results` command re-scores every already-`done` result
  against the current judge endpoint without re-running generation, sharing the `bench_abort`
  slot with the run command (so Stop also cancels a judge pass); a "Judge results" button
  triggers it and a `judge_done` control event reports the summary in the caption.
