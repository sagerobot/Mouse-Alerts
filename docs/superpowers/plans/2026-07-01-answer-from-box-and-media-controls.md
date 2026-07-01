# Answer-from-Box & Media Controls Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let the user answer a single Claude Code question by clicking an option in the at-cursor box (via synthesized keystrokes to the live terminal picker), and give the box media control (auto-pause on appearance with resume-on-ignore, plus a manual pause/play button).

**Architecture:** The answer is committed by the daemon sending a digit keystroke to the live picker with `foreground::type_text` (reusing the Quick-Replies plumbing), gated on the captured window being VS Code — NOT via the hook, which cannot inject answers. Auto-pause is a small `auto_paused` state machine in the presenter: pause on box appearance, resume only if the box is ignored (any engage clears the flag).

**Tech Stack:** Rust (Cargo workspace: `protocol`, `hook`, `classify`, `foreground`, `server`), Tauri v2 (`app/src-tauri`), vanilla TS + Vitest (`app/src`).

**Scope of THIS plan:** the live keystroke spike (Task 1) + the two **Solid** reliability tiers (single-select single-question click-to-answer; auto-pause/resume + pause/play button). The **best-effort** tiers — multi-select and multi-question — are intentionally **deferred to a follow-up plan written after Task 1**, because their keystroke choreography (toggle keys, the "Submit answers" commit row, inter-question timing) can only be specified once the spike measures them. See the design spec's reliability tiers.

## Global Constraints

- **Windows-only.** Win32/WinRT glue is `#[cfg(windows)]`; pure predicates always compile + unit-test.
- **Rebuild the daemon with `cd app && npx tauri build --no-bundle`** — never `cargo build --release` for the app (produces a dev-mode blank-webview binary). **Stop the running daemon first:** `Get-Process app | Stop-Process -Force`. Relaunch: `Start-Process "target\release\app.exe"`.
- The **hook** is a normal crate: `cargo build --release -p hook`.
- Config keys: **snake_case** in `config.toml`/`set_setting`; **camelCase** in `get_settings` JSON/frontend.
- `.ps1` files ASCII-only (PowerShell 5.1).
- Rust tests: `cargo test` (repo root). Frontend: `cd app && npx vitest run`; typecheck `npx tsc --noEmit`.
- Branch: `feat/answer-from-box` (already created).
- **Safety principle:** never send a keystroke we aren't confident about — when click-to-answer isn't confidently supported, fall back to today's read-and-defer (OK button). A wrong answer is worse than no answer.

---

### Task 1: Live keystroke spike (manual — gates everything)

**Files:**
- Modify (append results): `docs/superpowers/specs/2026-07-01-answer-from-box-and-media-controls-design.md`

**Purpose:** Empirically lock the keystroke facts. No code ships here; its deliverable is a recorded results table that later tasks (and the follow-up plan) hardcode. Run WITH the user.

- [ ] **Step 1: Prepare a real question.** In a live Claude Code session in VS Code, have the assistant call `AskUserQuestion` with one single-select question of 3 options (e.g. this plan's author can trigger one). Confirm the box appears AND the terminal picker is visible concurrently.

- [ ] **Step 2: Test single-select commit.** With the picker focused, manually press `2`. Record: does it (a) commit immediately, or (b) only highlight, needing `Enter`? Then repeat pressing `2` then `Enter`. Record whether a trailing `Enter` after an auto-commit leaks a stray newline into the chat input.

- [ ] **Step 3: Record the answer.** Fill this table into the spec under a new "## Spike results (2026-07-01)" heading:

```
| Fact | Result |
|------|--------|
| Single-select: bare digit commits? | yes / no |
| Single-select: SINGLE_SELECT_COMMIT_WITH_ENTER | true / false |
| Trailing Enter after commit leaks to chat? | yes / no |
| Multi-select toggle key(s) | <arrows+Enter / digit> |
| Multi-select "Submit answers" reachable by | <describe> |
| Multi-question: terminal advances automatically after an answer? | yes / no |
| Multi-question: settle delay before next picker accepts input (ms) | <measure> |
```

- [ ] **Step 4: Commit the recorded facts.**

```bash
git add docs/superpowers/specs/2026-07-01-answer-from-box-and-media-controls-design.md
git commit -m "docs: record answer-from-box keystroke spike results"
```

> The value of `SINGLE_SELECT_COMMIT_WITH_ENTER` recorded here is the one used by Task 6. Default assumption if unknown: `false` (bare digit commits) — Task 6 makes it a one-line constant, and manual verify in Task 6 confirms it live.

---

### Task 2: Protocol — carry all questions + multi-select flag

**Files:**
- Modify: `crates/protocol/src/lib.rs`
- Test: same file (`#[cfg(test)] mod tests`)

**Interfaces:**
- Produces: `QuestionSpec { question: String, options: Vec<QuestionOption>, multi_select: bool }`; `Request.questions: Vec<QuestionSpec>`.

- [ ] **Step 1: Write the failing test.** Add to the tests module:

```rust
#[test]
fn request_defaults_questions_when_absent() {
    let json = br#"{"kind":"question","project":"p","project_dir":"d","tool":"AskUserQuestion","summary":"q","detail":"A\nB"}"#;
    let mut framed = Vec::new();
    framed.extend_from_slice(&(json.len() as u32).to_le_bytes());
    framed.extend_from_slice(json);
    let back: Request = read_frame(&mut Cursor::new(framed)).unwrap();
    assert!(back.questions.is_empty());
}

#[test]
fn question_spec_round_trips() {
    let q = QuestionSpec {
        question: "Which DB?".into(),
        options: vec![QuestionOption { label: "PG".into(), description: "x".into() }],
        multi_select: true,
    };
    let mut buf = Vec::new();
    write_frame(&mut buf, &q).unwrap();
    let back: QuestionSpec = read_frame(&mut Cursor::new(buf)).unwrap();
    assert_eq!(q, back);
}
```

- [ ] **Step 2: Run to verify it fails.** `cargo test -p protocol` → FAIL (`QuestionSpec` / `questions` unknown).

- [ ] **Step 3: Add the type and field.** After the `QuestionOption` struct add:

```rust
/// One question within an AskUserQuestion call (the tool can carry several).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionSpec {
    pub question: String,
    pub options: Vec<QuestionOption>,
    /// True when the user may pick more than one option (per-question `multiSelect`).
    #[serde(default)]
    pub multi_select: bool,
}
```

Add to `Request` (after `options`):

```rust
    /// The full AskUserQuestion question list (label options + multiSelect per question).
    /// `#[serde(default)]` so older frames / non-question tools deserialize. `summary`/`options`
    /// stay derived from `questions[0]` for back-compat rendering.
    #[serde(default)]
    pub questions: Vec<QuestionSpec>,
```

Update the existing `Request { .. }` literals in this file's tests to add `questions: Vec::new(),`.

- [ ] **Step 4: Run to verify it passes.** `cargo test -p protocol` → PASS.

- [ ] **Step 5: Commit.**

```bash
git add crates/protocol/src/lib.rs
git commit -m "feat(protocol): carry full AskUserQuestion question list + multiSelect"
```

---

### Task 3: Hook — populate `questions` from the full tool input

**Files:**
- Modify: `crates/hook/src/main.rs` (`parse_hook_input`, ~lines 42-69)
- Modify: `crates/server/src/lib.rs` (two test `Request { .. }` literals at ~line 106 and ~line 215 — add `questions: Vec::new(),` so the workspace compiles after Task 2's new field)
- Test: same files

**Interfaces:**
- Consumes: `protocol::QuestionSpec`, `Request.questions` (Task 2).

**Why the server edit:** Task 2 added `Request.questions`, a required struct field. `#[serde(default)]` only affects *deserialization*, not struct-literal exhaustiveness, so every `Request { .. }` literal in the workspace must name it. Task 2 fixed protocol's; this task fixes the hook's AND server's two test literals so `cargo test` (whole workspace) compiles again.

- [ ] **Step 1: Write the failing test.** Add:

```rust
#[test]
fn askuserquestion_populates_all_questions_with_multiselect() {
    let v = json!({
        "tool_name": "AskUserQuestion", "cwd": "/p",
        "tool_input": { "questions": [
            { "question": "Pick one", "multiSelect": false,
              "options": [ { "label": "A", "description": "" }, { "label": "B", "description": "" } ] },
            { "question": "Pick many", "multiSelect": true,
              "options": [ { "label": "C", "description": "" } ] }
        ] }
    });
    let req = parse_hook_input(&v);
    assert_eq!(req.questions.len(), 2);
    assert_eq!(req.questions[0].question, "Pick one");
    assert!(!req.questions[0].multi_select);
    assert!(req.questions[1].multi_select);
    // Back-compat: summary/options still derive from questions[0].
    assert_eq!(req.summary, "Pick one");
    assert_eq!(req.detail, "A\nB");
}
```

- [ ] **Step 2: Run to verify it fails.** `cargo test -p hook` → FAIL (`questions` empty).

- [ ] **Step 3: Implement.** In `parse_hook_input`, in the `if tool == "AskUserQuestion"` branch, build the full list and return it. Replace the branch body with:

```rust
        let all = input["questions"].as_array().cloned().unwrap_or_default();
        let build_opts = |q: &Value| -> Vec<protocol::QuestionOption> {
            q["options"].as_array().map(|arr| arr.iter().map(|o| protocol::QuestionOption {
                label: o["label"].as_str().unwrap_or("").to_string(),
                description: o["description"].as_str().unwrap_or("").to_string(),
            }).collect()).unwrap_or_default()
        };
        let questions: Vec<protocol::QuestionSpec> = all.iter().map(|q| protocol::QuestionSpec {
            question: q["question"].as_str().unwrap_or("").to_string(),
            options: build_opts(q),
            multi_select: q["multiSelect"].as_bool().unwrap_or(false),
        }).collect();
        let q0 = &input["questions"][0];
        let summary = q0["question"].as_str().unwrap_or("Claude has a question for you").to_string();
        let opts = build_opts(q0);
        let detail = opts.iter().map(|o| o.label.as_str()).collect::<Vec<_>>().join("\n");
        (RequestKind::Question, summary, detail, opts, questions)
```

Change the tuple binding and the else-branch to thread `questions`:

```rust
    let (kind, summary, detail, options, questions) = if tool == "AskUserQuestion" {
        // ... branch above ...
    } else {
        // ... existing detail/summary logic ...
        (RequestKind::Approval, summary, detail, Vec::new(), Vec::new())
    };
```

And add `questions` to the returned `Request { .. }` literal (also add `questions: Vec::new()` to `stop_notification`'s `Request`).

- [ ] **Step 3b: Fix the server test literals.** In `crates/server/src/lib.rs`, add `questions: Vec::new(),` to the two `Request { .. }` literals in the test module (one in the `req(detail)` helper ~line 106, one in the background-tasks test ~line 215). No behavior change — these are constructor sites that must name the new required field.

- [ ] **Step 4: Run to verify it passes.** `cargo test -p hook` → PASS. Then `cargo test` (whole workspace) → PASS (confirms the server literals were fixed and nothing else regressed).

- [ ] **Step 5: Commit.**

```bash
git add crates/hook/src/main.rs crates/server/src/lib.rs
git commit -m "feat(hook): forward all AskUserQuestion questions + multiSelect"
```

---

### Task 4: Config — `answer_from_box` setting (default on)

**Files:**
- Modify: `crates/classify/src/lib.rs` (Config struct ~68-88, defaults ~160, `Default` impl ~207)
- Test: same file

**Interfaces:**
- Produces: `Config.answer_from_box: bool` (default `true`).

- [ ] **Step 1: Write the failing test.** Add near `keep_spotify_playing_defaults_true_and_round_trips`:

```rust
#[test]
fn answer_from_box_defaults_true_and_round_trips() {
    assert_eq!(Config::default().answer_from_box, true);
    let from_empty: Config = toml::from_str("").unwrap();
    assert_eq!(from_empty.answer_from_box, true);
    let mut c = Config::default();
    c.answer_from_box = false;
    let back: Config = toml::from_str(&toml::to_string(&c).unwrap()).unwrap();
    assert_eq!(back.answer_from_box, false);
}
```

- [ ] **Step 2: Run to verify it fails.** `cargo test -p classify` → FAIL (unknown field).

- [ ] **Step 3: Implement.** Add to `Config` (after `keep_spotify_playing`):

```rust
    /// When true (default), clicking a question option in the box answers it directly by
    /// synthesizing a keystroke to the live terminal picker (single-select single-question only).
    #[serde(default = "default_answer_from_box")]
    pub answer_from_box: bool,
```

Add `fn default_answer_from_box() -> bool { true }` beside `default_keep_spotify_playing`, and `answer_from_box: default_answer_from_box(),` in the `Default` impl.

- [ ] **Step 4: Run to verify it passes.** `cargo test -p classify` → PASS.

- [ ] **Step 5: Commit.**

```bash
git add crates/classify/src/lib.rs
git commit -m "feat(config): add answer_from_box setting (default on)"
```

---

### Task 5: foreground — pure single-select input builder

**Files:**
- Modify: `crates/foreground/src/lib.rs` (add pure fn + test; `type_text` already exists for sending)
- Test: same file

**Interfaces:**
- Produces: `pub fn single_select_input(index_1based: usize) -> Option<String>` — `1..=4` → `Some("1")..Some("4")`, else `None`.

- [ ] **Step 1: Write the failing test.** Add to the tests module:

```rust
#[test]
fn single_select_input_maps_index_to_digit() {
    assert_eq!(single_select_input(1).as_deref(), Some("1"));
    assert_eq!(single_select_input(4).as_deref(), Some("4"));
    assert_eq!(single_select_input(0), None);
    assert_eq!(single_select_input(5), None); // AskUserQuestion caps at 4 options
}
```

- [ ] **Step 2: Run to verify it fails.** `cargo test -p foreground` → FAIL.

- [ ] **Step 3: Implement (pure, always compiled).** Add near the top-level pure predicates:

```rust
/// The keystroke text that selects option `index_1based` in Claude Code's terminal picker.
/// Options are numbered 1..N at the top of the picker (the "Other"/"chat" rows follow), so the
/// digit is the index. AskUserQuestion caps options at 4 → single digit only; out of range → None.
pub fn single_select_input(index_1based: usize) -> Option<String> {
    (1..=4).contains(&index_1based).then(|| index_1based.to_string())
}
```

- [ ] **Step 4: Run to verify it passes.** `cargo test -p foreground` → PASS.

- [ ] **Step 5: Commit.**

```bash
git add crates/foreground/src/lib.rs
git commit -m "feat(foreground): pure single_select_input index->digit mapping"
```

---

### Task 6: daemon — `answer_question` command + Code-window gate

**Files:**
- Modify: `app/src-tauri/src/settings_window.rs` (`AppState` — add `engage_is_code`)
- Modify: `app/src-tauri/src/presenter.rs` (capture `engage_is_code`; add `answer_question` command)
- Modify: `app/src-tauri/src/lib.rs` (register command ~195-199)

**Interfaces:**
- Consumes: `foreground::single_select_input`, `foreground::type_text`, `AppState.engage_hwnd`.
- Produces: Tauri command `answer_question(app, index: usize)`.

> Win32 glue → manual verify (no unit test), per CLAUDE.md.

- [ ] **Step 1: Add the two new `AppState` fields.** In `settings_window.rs`, beside `engage_hwnd` add `pub engage_is_code: std::sync::atomic::AtomicBool` and `pub auto_paused: std::sync::atomic::AtomicBool` (both init `AtomicBool::new(false)`). `auto_paused` is used here (clearing on engage) and by Tasks 8-9.

- [ ] **Step 2: Capture it in `present()`.** In `presenter.rs` where `engage_hwnd` is set (~66-71), also record whether that foreground window is VS Code, using the same `current_foreground()` read that runs there:

```rust
            {
                let st = app.state::<crate::settings_window::AppState>();
                let qualifying = matches!(req.kind, RequestKind::Notification | RequestKind::Question);
                let fg = foreground::current_foreground();
                *st.engage_hwnd.lock().unwrap() =
                    if qualifying { foreground::foreground_window_handle() } else { None };
                st.engage_is_code.store(
                    qualifying && foreground::is_vscode_foreground(fg.as_ref()),
                    std::sync::atomic::Ordering::Relaxed);
            }
```

- [ ] **Step 3: Compute `answerable` and add it to the payload.** Read `answer_from_box` alongside the other settings in `present()` (the up-front settings clone ~48-54), then just before building `payload`:

```rust
            let answerable = answer_from_box
                && matches!(req.kind, RequestKind::Question)
                && req.questions.len() == 1
                && !req.questions.first().map(|q| q.multi_select).unwrap_or(false)
                && app.state::<crate::settings_window::AppState>()
                    .engage_is_code.load(std::sync::atomic::Ordering::Relaxed);
```

Add `"answerable": answerable,` to the `json!({...})` payload.

- [ ] **Step 4: Add the command.** After `engage_alert` in `presenter.rs`:

```rust
/// Answer a single-select question by selecting option `index` (1-based) in the live terminal
/// picker: focus the captured VS Code window and type the digit. Gated to VS Code targets; a
/// no-op otherwise (the frontend then defers to the terminal as usual). Best-effort: any failure
/// just leaves the picker untouched. Clears `auto_paused` — the user engaged.
#[tauri::command]
pub fn answer_question(app: AppHandle, index: usize) {
    let st = app.state::<crate::settings_window::AppState>();
    st.auto_paused.store(false, std::sync::atomic::Ordering::Relaxed); // field defined in Step 1
    if !st.engage_is_code.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let hwnd = { let x = *st.engage_hwnd.lock().unwrap(); x };
    let Some(h) = hwnd else { return };
    let Some(keys) = foreground::single_select_input(index) else { return };
    // SINGLE_SELECT_COMMIT_WITH_ENTER from the Task 1 spike (default false = bare digit commits).
    const COMMIT_WITH_ENTER: bool = false;
    foreground::type_text(h, &keys, COMMIT_WITH_ENTER);
}
```

> If Task 1 recorded `SINGLE_SELECT_COMMIT_WITH_ENTER = true`, set `COMMIT_WITH_ENTER` to `true` here.

- [ ] **Step 5: Register the command.** In `lib.rs` `generate_handler![]`, add `presenter::answer_question,`.

- [ ] **Step 6: Build + manual verify.**

```
Get-Process app | Stop-Process -Force -ErrorAction SilentlyContinue
cd app; npx tauri build --no-bundle
Start-Process "..\target\release\app.exe"
```

Trigger a real single-select `AskUserQuestion`, click an option card (after Task 7 wires the click), confirm the terminal picker selects that option. (Until Task 7, verify via the frontend dev console calling `invoke('answer_question',{index:2})`.)

- [ ] **Step 7: Commit.**

```bash
git add app/src-tauri/src/settings_window.rs app/src-tauri/src/presenter.rs app/src-tauri/src/lib.rs
git commit -m "feat(daemon): answer_question command selects an option in the live picker"
```

---

### Task 7: frontend — clickable single-select option cards

**Files:**
- Modify: `app/src/render.ts` (option cards ~120-160; the `Payload` type ~1-20)
- Test: `app/src/render.test.ts` (or the existing render test file)

**Interfaces:**
- Consumes: payload `answerable: boolean`, the `onAnswer(index)` callback (wired to `invoke('answer_question',{index})`), existing `onDecision`.

- [ ] **Step 1: Write the failing test.** In the render test file:

```ts
it("answerable question: clicking option N answers then defers", async () => {
  const answered: number[] = [];
  const decided: string[] = [];
  const box = renderBox(
    { kind: "question", summary: "Pick", answerable: true,
      options: [{ label: "A", description: "" }, { label: "B", description: "" }] } as any,
    { onDecision: (d: string) => decided.push(d),
      onAnswer: async (i: number) => { answered.push(i); } } as any,
  );
  const cards = box.querySelectorAll(".ma-option");
  (cards[1] as HTMLElement).click();
  await Promise.resolve();
  expect(answered).toEqual([2]); // 1-based
  expect(decided).toEqual(["ask"]);
});

it("non-answerable question: cards are not clickable, OK defers", () => {
  const decided: string[] = [];
  const box = renderBox(
    { kind: "question", summary: "Pick", answerable: false,
      options: [{ label: "A", description: "" }] } as any,
    { onDecision: (d: string) => decided.push(d), onAnswer: async () => {} } as any,
  );
  const card = box.querySelector(".ma-option") as HTMLElement;
  expect(card.classList.contains("ma-option-clickable")).toBe(false);
});
```

Adapt `renderBox`/callback names to the file's actual signature (check the existing OK-button test for how `onEngage`/`onDecision` are passed).

- [ ] **Step 2: Run to verify it fails.** `cd app && npx vitest run` → FAIL.

- [ ] **Step 3: Implement.** Add `answerable?: boolean` to the `Payload` type and `onAnswer?: (index: number) => Promise<void>` to the callbacks type. In the option-cards loop, when `p.answerable`, make each card clickable:

```ts
    for (const [i, opt] of p.options.entries()) {
      const card = document.createElement("div");
      card.className = "ma-option";
      // ... label + desc as today ...
      if (p.answerable) {
        card.classList.add("ma-option-clickable");
        card.addEventListener("click", async () => {
          try { await onAnswer?.(i + 1); } catch { /* best-effort */ }
          onDecision("ask");
        });
      }
      list.appendChild(card);
    }
```

Keep the existing OK button for the `notification` case and for non-answerable questions (so an unanswerable question still has its OK/defer path). Wire `onAnswer` in the box entry point to `invoke('answer_question', { index })` (mirror how `onEngage` calls `invoke('engage_alert')`).

- [ ] **Step 4: Add minimal CSS.** In the box stylesheet, `.ma-option-clickable { cursor: pointer; }` plus a hover affordance consistent with the theme (border/background highlight).

- [ ] **Step 5: Run to verify it passes.** `cd app && npx vitest run` → PASS; `npx tsc --noEmit` clean.

- [ ] **Step 6: Commit.**

```bash
git add app/src/render.ts app/src/render.test.ts app/src/*.css
git commit -m "feat(box): clickable single-select option cards answer via the daemon"
```

---

### Task 8: server — `should_auto_pause` pure policy fn

**Files:**
- Modify: `crates/server/src/lib.rs` (add pure fn beside `suppress_notification`)
- Test: `crates/server/src/lib.rs`

**Interfaces:**
- Produces: `pub fn should_auto_pause(kind: RequestKind, pause_on_alert: bool, game_mode: bool) -> bool`. (`AppState.auto_paused` was already added in Task 6 Step 1.)

- [ ] **Step 1: Write the failing test.** In server tests:

```rust
#[test]
fn auto_pause_only_for_qualifying_kinds_when_enabled() {
    use protocol::RequestKind::*;
    assert!(should_auto_pause(Question, true, false));
    assert!(should_auto_pause(Notification, true, false));
    assert!(!should_auto_pause(Approval, true, false));      // approvals never auto-pause
    assert!(!should_auto_pause(Question, false, false));     // pause disabled
    assert!(!should_auto_pause(Question, true, true));       // game mode master-suppresses
}
```

- [ ] **Step 2: Run to verify it fails.** `cargo test -p server` → FAIL.

- [ ] **Step 3: Implement.** Add to `server/src/lib.rs`:

```rust
/// Whether to auto-pause media when an alert box appears: only for the qualifying kinds
/// (Question/Notification), only when `pause_on_alert` is on and `game_mode` (master switch)
/// is off. Pure → unit-tested; the SMTC pause itself is untestable glue in the presenter.
pub fn should_auto_pause(kind: RequestKind, pause_on_alert: bool, game_mode: bool) -> bool {
    pause_on_alert && !game_mode && matches!(kind, RequestKind::Notification | RequestKind::Question)
}
```

- [ ] **Step 4: Run to verify it passes.** `cargo test -p server` → PASS.

- [ ] **Step 5: Commit.**

```bash
git add crates/server/src/lib.rs
git commit -m "feat(server): should_auto_pause policy fn"
```

---

### Task 9: daemon — auto-pause on appearance + resume-on-ignore

**Files:**
- Modify: `crates/foreground/src/lib.rs` (add `resume_active_media`)
- Modify: `app/src-tauri/src/presenter.rs` (`present()` pause on show, resume after hide; `engage_alert` clears flag)

> SMTC glue → manual verify.

- [ ] **Step 1: Add resume glue.** In `foreground/src/lib.rs`, add a `#[cfg(windows)]` `pub fn resume_active_media(keep_spotify: bool)` mirroring `pause_active_media` but calling the session's `TryPlayAsync` only when its playback status is `Paused` (and skipping Spotify when `keep_spotify`). Add a non-windows stub `pub fn resume_active_media(_keep_spotify: bool) {}`.

- [ ] **Step 2: Pause on appearance.** In `present()`, after capturing `engage_hwnd`/`engage_is_code` and reading settings, before emitting the payload:

```rust
            if server::should_auto_pause(req.kind, pause_on_alert, game_mode) {
                let st = app.state::<crate::settings_window::AppState>();
                foreground::pause_active_media(keep_spotify);
                st.auto_paused.store(true, std::sync::atomic::Ordering::Relaxed);
            }
```

(Read `pause_on_alert`, `game_mode`, `keep_spotify` in the up-front settings clone.)

- [ ] **Step 3: Resume on ignore.** After the box hides (after the `run_on_main_thread` hide, near where `engage_hwnd` is cleared ~139):

```rust
            let st = app.state::<crate::settings_window::AppState>();
            if st.auto_paused.swap(false, std::sync::atomic::Ordering::Relaxed) {
                // Still set → the user never engaged (engage_alert/answer_question clear it). Undo our pause.
                foreground::resume_active_media(keep_spotify);
            }
```

- [ ] **Step 4: Clear the flag on engage.** In `engage_alert`, at the top (after reading config), add `app.state::<AppState>().auto_paused.store(false, Ordering::Relaxed);` so an OK-click counts as engaged and won't auto-resume. (`answer_question` already clears it in Task 6.)

- [ ] **Step 5: Build + manual verify.** Rebuild (Task 6 commands). With a video playing: trigger a Question → media pauses on appearance. (a) Ignore the box (mouse away) → media resumes. (b) Click an option / OK → media stays paused.

- [ ] **Step 6: Commit.**

```bash
git add crates/foreground/src/lib.rs app/src-tauri/src/presenter.rs
git commit -m "feat(daemon): auto-pause media on alert appearance, resume if ignored"
```

---

### Task 10: pause/play button on the box

**Files:**
- Modify: `crates/foreground/src/lib.rs` (add `toggle_active_media`)
- Modify: `app/src-tauri/src/presenter.rs` (add `toggle_media` command)
- Modify: `app/src-tauri/src/lib.rs` (register)
- Modify: `app/src/render.ts` (+ test) — the button

> SMTC glue → manual verify; button render → Vitest.

- [ ] **Step 1: Add toggle glue.** In `foreground`, `pub fn toggle_active_media(keep_spotify: bool)` — SMTC current session: if `Playing` → `TryPauseAsync`, if `Paused` → `TryPlayAsync` (skip Spotify when `keep_spotify`). Non-windows stub.

- [ ] **Step 2: Add the command.** In `presenter.rs`:

```rust
/// Manual media toggle from the box's pause/play button. Clears `auto_paused` — using it means
/// the user took control, so resume-on-ignore won't fight them.
#[tauri::command]
pub fn toggle_media(app: AppHandle) {
    let keep = { app.state::<crate::settings_window::AppState>().config.lock().unwrap().keep_spotify_playing };
    app.state::<crate::settings_window::AppState>().auto_paused.store(false, std::sync::atomic::Ordering::Relaxed);
    foreground::toggle_active_media(keep);
}
```

Register `presenter::toggle_media,` in `lib.rs`.

- [ ] **Step 3: Write the failing frontend test.** Assert a pause/play control renders for `kind: "question"` and `kind: "notification"` and invokes `onToggleMedia` on click. (Mirror the Task 7 test harness.)

- [ ] **Step 4: Implement the button.** In `render.ts`, for `notification`/`question` boxes, add a small pause/play icon button in the actions row wired to `onToggleMedia` → `invoke('toggle_media')`. Keep it visually secondary to the primary action.

- [ ] **Step 5: Verify.** `cd app && npx vitest run` → PASS; `npx tsc --noEmit` clean. Rebuild + manual: clicking the button pauses/resumes the current media session.

- [ ] **Step 6: Commit.**

```bash
git add crates/foreground/src/lib.rs app/src-tauri/src/presenter.rs app/src-tauri/src/lib.rs app/src/render.ts app/src/render.test.ts
git commit -m "feat(box): manual pause/play media button"
```

---

### Task 11: Settings — "Answer questions from the box" toggle (Media drawer)

**Files:**
- Modify: `app/src-tauri/src/settings_window.rs` (`get_settings` JSON + `set_setting` match arm)
- Modify: `app/src/settings*.ts` + settings HTML/CSS (Media drawer control)

**Interfaces:**
- Consumes: `Config.answer_from_box` (Task 4).

- [ ] **Step 1: Expose in `get_settings`.** Add `"answerFromBox": cfg.answer_from_box` to the settings JSON object (camelCase).

- [ ] **Step 2: Handle in `set_setting`.** Add a match arm for `"answer_from_box"` that parses a bool and writes `cfg.answer_from_box` (mirror `pause_on_alert`'s arm), then persists.

- [ ] **Step 3: Add the UI control.** In the **Media** drawer of the settings panel, add a labeled toggle "Answer questions from the box" bound to `answerFromBox`, calling `set_setting('answer_from_box', value)`. Add helper copy: "Click a question's option to answer it without leaving the mouse (single questions only)."

- [ ] **Step 4: Verify.** `cd app && npx vitest run` (if the panel has tests) + `npx tsc --noEmit`. Rebuild + manual: toggle off → question cards become display-only (OK defers); toggle on → cards clickable again.

- [ ] **Step 5: Commit.**

```bash
git add app/src-tauri/src/settings_window.rs app/src/
git commit -m "feat(panel): Answer-from-box toggle in the Media drawer"
```

---

## After the Solid tier

- [ ] Update `docs/ROADMAP.md` (mark question click-to-answer + media controls shipped; note multi-select/multi-question pending) and the roadmap memory.
- [ ] **Write the follow-up plan** `docs/superpowers/plans/<date>-answer-from-box-multi.md` for the best-effort tiers, using the Task 1 spike results: multi-select (toggle set + "Submit answers" commit) and multi-question (collect-then-replay macro), each gated to fall back to defer when unreliable.

## Self-Review notes (coverage vs. spec)

- Spec §1 protocol/hook → Tasks 2-3. §2 answer command → Tasks 5-7. §3 auto-pause/resume → Tasks 8-9. Pause/play button → Task 10. §5 settings → Tasks 4, 11. §6 spike → Task 1. Multi-select/multi-question (best-effort tiers) → explicitly deferred to the follow-up plan (documented above).
- Safety gate (Code.exe + single/single) → Task 6 `answerable`. Exit-fullscreen unchanged (still only in `engage_alert`).
