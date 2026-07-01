# Alert Polish Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A visual + copy polish pass on the alert box (color rebalance, wording, question-option cards, two new themes with a colorful/faithful toggle) plus alert-sound controls (volume + chime).

**Architecture:** Mostly frontend (vanilla TS + CSS in `app/src`), with backend changes for three new `classify::Config` keys and for threading structured AskUserQuestion options over the pipe. Settings reach the box via the existing `ma://show` payload and live `ma://settings` event; the box is pure DOM built by `render.ts`, skinned by `theme.css`.

**Tech Stack:** Rust (Tauri v2, `classify`/`protocol`/`hook`/`server` crates), vanilla TypeScript + CSS, Vitest + happy-dom.

## Global Constraints

- **Windows-only.** PowerShell 5.1 default shell — keep any `.ps1` ASCII-only.
- **Never run the app from `cargo build`.** `cargo test`/`cargo build` are for compile-checks + unit tests only. Frontend commands run from `app/`: `npx vitest run`, `npx tsc --noEmit`.
- **Config casing:** snake_case in Rust/`config.toml`/`set_setting`; camelCase in `get_settings` JSON and the frontend.
- **Config field pattern:** each `Config` field has `#[serde(default = "default_x")]` + a `fn default_x()` + an entry in `impl Default for Config`.
- **Theme convention:** a theme's `.ma-box` override must be scoped `:not(.ma-danger)` for any `border-color`/`background` change, so the rotating danger beacon survives (see the header comment in `theme.css`).
- **Backward compatibility:** new wire fields use `#[serde(default)]`; the box must render correctly when a new field is absent (older hook / test payloads).
- **Exact new names (use verbatim across tasks):** CSS var `--ambient` (peacock-or-category ambient color), CSS var `--accent` (per-theme faithful accent), box attribute `data-faithful="1"`. Config keys `theme_faithful` (bool, default `false`), `sound_volume` (f64, default `0.6`), `sound_chime` (String, default `"chime"`). Frontend keys `themeFaithful`, `soundVolume`, `soundChime`. Chime names: `"chime" | "soft" | "ping" | "marimba"`. Theme names added: `"vscode"`, `"claude"`.
- **Click-to-answer for questions is OUT of scope** (deferred spike). This plan styles options only; they are non-interactive.

---

## File Structure

- `app/src/render.ts` — box DOM: wording, `--ambient`, question option cards, `data-faithful` (unchanged responsibility, extended).
- `app/src/theme.css` — skin: `--ambient` rebalance, `.ma-option` cards, `vscode`/`claude` themes, per-theme `--accent`, `[data-faithful]` remap.
- `app/src/sound.ts` — `playChime(chime, volume)` synthesized variants.
- `app/src/main.ts` — pass `soundChime`/`soundVolume` to `playChime`; apply `themeFaithful`.
- `app/src/settings-ui.ts` / `settings.ts` / `settings.css` — theme swatches, faithful toggle, volume slider, chime select + preview.
- `crates/protocol/src/lib.rs` — `QuestionOption` type + `Request.options`.
- `crates/hook/src/main.rs` — parse AskUserQuestion options (label + description).
- `app/src-tauri/src/presenter.rs` — forward `options` + new settings into the `ma://show` payload.
- `crates/classify/src/lib.rs` — three new `Config` fields.
- `app/src-tauri/src/settings_window.rs` — `apply_setting` / `get_settings` / live `ma://settings` for the new keys.

---

## Task 1: Wording pass (render.ts)

**Files:**
- Modify: `app/src/render.ts` (`CATEGORY_LABELS`, `glanceLine`)
- Test: `app/src/render.test.ts`

**Interfaces:**
- Produces: `glanceLine` returns "Waiting for you" for `kind==="notification"` (always) and `p.summary || "Claude has a question"` for `kind==="question"`; `categoryMeta("wait").label === "Waiting"`, `categoryMeta("ask").label === "Question"`.

- [ ] **Step 1: Update the failing tests**

In `app/src/render.test.ts`, change the notification/question assertions to the new copy and add label assertions.

Replace the `glanceLine` "handles notification and question" test (currently lines ~157-160):

```ts
  it("handles notification and question", () => {
    expect(glanceLine({ ...base, kind: "notification", summary: "" })).toBe("Waiting for you");
    expect(glanceLine({ ...base, kind: "notification", summary: "anything" })).toBe("Waiting for you");
    expect(glanceLine({ ...base, kind: "question", summary: "Which DB?" })).toBe("Which DB?");
    expect(glanceLine({ ...base, kind: "question", summary: "" })).toBe("Claude has a question");
  });
```

In the `renderBox` "renders a notification" test (currently line ~73), change the glance assertion:

```ts
    expect(el.querySelector(".ma-glance")?.textContent).toContain("Waiting for you");
```

Add to the `helpers` `categoryMeta` describe block:

```ts
  it("categoryMeta labels the attention types", () => {
    expect(categoryMeta("wait")).toEqual({ label: "Waiting", icon: "wait" });
    expect(categoryMeta("ask")).toEqual({ label: "Question", icon: "ask" });
  });
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cd app && npx vitest run src/render.test.ts`
Expected: FAIL (glance/label assertions mismatch, e.g. "Claude is waiting" ≠ "Waiting for you").

- [ ] **Step 3: Implement the wording change**

In `app/src/render.ts`, update `CATEGORY_LABELS` (line ~40):

```ts
const CATEGORY_LABELS: Record<string, string> = {
  git: "Git", run: "Run", edit: "Edit", read: "Read",
  web: "Web", ask: "Question", wait: "Waiting", tool: "Tool",
};
```

Update `glanceLine` (lines ~27-38) — the first two lines:

```ts
export function glanceLine(p: Payload): string {
  if (p.kind === "notification") return "Waiting for you";
  if (p.kind === "question") return p.summary || "Claude has a question";
  if (p.summary) return p.summary;
```

(Rest of `glanceLine` unchanged.)

- [ ] **Step 4: Run tests to verify they pass**

Run: `cd app && npx vitest run src/render.test.ts && npx tsc --noEmit`
Expected: PASS; tsc clean.

- [ ] **Step 5: Commit**

```bash
git add app/src/render.ts app/src/render.test.ts
git commit -m "feat(box): reword attention alerts (Waiting for you / Question)"
```

---

## Task 2: Color rebalance to `--ambient` (render.ts + theme.css)

**Files:**
- Modify: `app/src/render.ts` (set `--ambient` instead of `--peacock`)
- Modify: `app/src/theme.css` (glow/border/band use `--ambient`; update theme overrides)
- Test: `app/src/render.test.ts`

**Interfaces:**
- Consumes: `Payload.peacockColor` (existing).
- Produces: `renderBox` sets inline CSS var `--ambient` to `peacockColor` when present (not set otherwise). CSS defines `.ma-box { --ambient: var(--cat); }` so absent peacock falls back to the category color.

- [ ] **Step 1: Update the failing test**

In `app/src/render.test.ts`, the "renders a header band" test asserts the old `--peacock` var (line ~36). Change it:

```ts
    expect(el.style.getPropertyValue("--ambient")).toBe("#2aa889");
```

Add a fallback assertion in the same `describe("renderBox")` block:

```ts
  it("does not set --ambient when there is no peacock color (falls back to category via CSS)", () => {
    const el = renderBox({ ...base, category: "git" }, () => {});
    expect(el.style.getPropertyValue("--ambient")).toBe("");
  });
```

- [ ] **Step 2: Run to verify it fails**

Run: `cd app && npx vitest run src/render.test.ts`
Expected: FAIL (`--ambient` empty because render.ts still sets `--peacock`).

- [ ] **Step 3: Implement**

In `app/src/render.ts`, change the peacock line (currently line ~82):

```ts
  if (p.peacockColor) box.style.setProperty("--ambient", p.peacockColor);
```

In `app/src/theme.css`:

Add the fallback default to the `.ma-box` rule (line ~35-41), first declaration inside the block:

```css
.ma-box {
  --ambient: var(--cat);   /* peacock when set (inline), else the category color */
  position: relative; background: var(--ma-bg); color: var(--ma-fg);
```

Change the normal pulse glow (lines ~48-51) from `--cat` to `--ambient`:

```css
@keyframes ma-pulse {
  0%,100% { box-shadow: 0 0 8px  color-mix(in srgb, var(--ambient) 40%, transparent), 0 6px 22px rgba(0,0,0,.45); }
  50%     { box-shadow: 0 0 32px color-mix(in srgb, var(--ambient) 95%, transparent), 0 6px 22px rgba(0,0,0,.45); }
}
```

Change the reduced-motion static glow (line ~144) from `--cat` to `--ambient`:

```css
  .ma-box { animation: ma-fade 160ms ease-out both; box-shadow: 0 0 14px color-mix(in srgb, var(--ambient) 55%, transparent), 0 6px 22px rgba(0,0,0,.45); }
```

Change the box border (line ~37) and band (lines ~54-64) from `--cat`/`--peacock` to `--ambient`:

```css
  border: var(--ma-border-w) solid var(--ambient); border-radius: var(--ma-radius);
```
```css
.ma-band {
  display: flex; align-items: center; gap: 9px; padding: 10px 13px;
  background: color-mix(in srgb, var(--ambient) 18%, transparent);
  border-bottom: 1px solid color-mix(in srgb, var(--ambient) 35%, transparent);
  border-radius: calc(var(--ma-radius) - var(--ma-border-w)) calc(var(--ma-radius) - var(--ma-border-w)) 0 0;
}
.ma-project {
  font-size: calc(16px * var(--ma-text-scale)); font-weight: 700;
  color: color-mix(in srgb, var(--ambient) 70%, var(--ma-fg));
  white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
}
```

Update the theme overrides that referenced `--peacock` to `--ambient`: in the `glass` theme (`.ma-band` background/border, lines ~174-177) and the `panel` theme (`.ma-band` border-bottom, line ~254) replace `var(--peacock)` with `var(--ambient)`. Remove the now-unused `--peacock` declaration from `:root` (line ~11).

- [ ] **Step 4: Run to verify it passes**

Run: `cd app && npx vitest run src/render.test.ts && npx tsc --noEmit`
Expected: PASS; tsc clean. (CSS look is verified manually later.)

- [ ] **Step 5: Commit**

```bash
git add app/src/render.ts app/src/theme.css app/src/render.test.ts
git commit -m "feat(box): peacock drives ambient glow/border/band, category fallback"
```

---

## Task 3: Question options over the wire (backend)

**Files:**
- Modify: `crates/protocol/src/lib.rs` (`QuestionOption` + `Request.options`)
- Modify: `crates/hook/src/main.rs` (parse label + description)
- Modify: `app/src-tauri/src/presenter.rs` (forward `options` into payload)
- Test: inline `#[cfg(test)]` in protocol + hook

**Interfaces:**
- Produces: `protocol::QuestionOption { label: String, description: String }`; `Request.options: Vec<QuestionOption>` (`#[serde(default)]`). Hook fills it from `tool_input.questions[0].options` for AskUserQuestion. Presenter adds `"options"` to the `ma://show` payload.

- [ ] **Step 1: Write the failing protocol + hook tests**

In `crates/protocol/src/lib.rs`, add to the `#[cfg(test)] mod tests`:

```rust
    #[test]
    fn request_defaults_options_when_absent() {
        let json = br#"{"kind":"question","project":"p","project_dir":"d","tool":"AskUserQuestion","summary":"q","detail":"A\nB"}"#;
        let mut framed = Vec::new();
        framed.extend_from_slice(&(json.len() as u32).to_le_bytes());
        framed.extend_from_slice(json);
        let back: Request = read_frame(&mut Cursor::new(framed)).unwrap();
        assert!(back.options.is_empty());
    }
```

In `crates/hook/src/main.rs`, add a test (near the existing AskUserQuestion test ~line 251):

```rust
    #[test]
    fn parses_askuserquestion_options_with_descriptions() {
        let v = json!({
            "tool_name": "AskUserQuestion",
            "cwd": "/p",
            "tool_input": { "questions": [{
                "question": "Which database should we use?",
                "options": [
                    { "label": "Postgres", "description": "Relational, robust" },
                    { "label": "SQLite", "description": "Embedded, simple" }
                ]
            }]}
        });
        let req = parse_hook_input(&v);
        assert_eq!(req.options.len(), 2);
        assert_eq!(req.options[0].label, "Postgres");
        assert_eq!(req.options[0].description, "Relational, robust");
        assert_eq!(req.options[1].description, "Embedded, simple");
        // detail (label join) is still produced for backward-compat rendering.
        assert_eq!(req.detail, "Postgres\nSQLite");
    }
```

- [ ] **Step 2: Run to verify they fail**

Run: `cargo test -p protocol && cargo test -p hook`
Expected: FAIL to compile (`options` field / `QuestionOption` don't exist yet).

- [ ] **Step 3: Implement protocol + hook + presenter**

In `crates/protocol/src/lib.rs`, add the type (after `Request`):

```rust
/// One selectable answer for an AskUserQuestion, shown as a card in the box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionOption {
    pub label: String,
    pub description: String,
}
```

Add the field to `Request` (after `last_message`):

```rust
    /// Structured AskUserQuestion options (label + description) for card rendering.
    /// `#[serde(default)]` so older frames / non-question tools still deserialize.
    #[serde(default)]
    pub options: Vec<QuestionOption>,
```

Every existing `Request { ... }` literal in the codebase must add `options: Vec::new()` (or `options: vec![...]`). Update: `crates/hook/src/main.rs` (the `Request {...}` at ~line 45 and the notification builder ~line 155-160), and the protocol test literals (~line 68, ~line 97). For the hook's main `parse_hook_input` literal, build options as below.

In `crates/hook/src/main.rs`, in `parse_hook_input`, extend the AskUserQuestion arm to also collect structured options, and return them. Change the arm (lines ~19-32) to compute `options` and thread it out. Simplest: make the `if/else` produce a 4-tuple `(kind, summary, detail, options)`:

```rust
    let (kind, summary, detail, options) = if tool == "AskUserQuestion" {
        let q = &input["questions"][0];
        let summary = q["question"].as_str().unwrap_or("Claude has a question for you").to_string();
        let opts: Vec<protocol::QuestionOption> = q["options"].as_array()
            .map(|arr| arr.iter().map(|o| protocol::QuestionOption {
                label: o["label"].as_str().unwrap_or("").to_string(),
                description: o["description"].as_str().unwrap_or("").to_string(),
            }).collect())
            .unwrap_or_default();
        let detail = opts.iter().map(|o| o.label.as_str()).collect::<Vec<_>>().join("\n");
        (RequestKind::Question, summary, detail, opts)
    } else {
        let detail = input["command"].as_str()
            .or_else(|| input["file_path"].as_str())
            .or_else(|| input["path"].as_str())
            .or_else(|| input["url"].as_str())
            .map(String::from)
            .unwrap_or_else(|| input.to_string());
        let summary = input["description"].as_str().unwrap_or("").to_string();
        (RequestKind::Approval, summary, detail, Vec::new())
    };

    Request { kind, project: basename(&cwd), project_dir: cwd, tool, summary, detail, last_message: String::new(), options }
```

(Ensure `protocol` is referenced by its crate path as elsewhere in the hook.)

In `app/src-tauri/src/presenter.rs`, add `options` to the `ma://show` payload (in the `json!` block ~lines 90-104), after `"detail": req.detail,`:

```rust
                "options":      req.options,
```

- [ ] **Step 4: Run to verify they pass**

Run: `cargo test -p protocol && cargo test -p hook && cargo build -p app`
Expected: PASS; app compiles (payload change).

- [ ] **Step 5: Commit**

```bash
git add crates/protocol/src/lib.rs crates/hook/src/main.rs app/src-tauri/src/presenter.rs
git commit -m "feat(question): thread structured options (label+description) over the pipe"
```

---

## Task 4: Question option cards (frontend)

**Files:**
- Modify: `app/src/render.ts` (`Payload.options`, render cards for questions)
- Modify: `app/src/theme.css` (`.ma-option` styles)
- Test: `app/src/render.test.ts`

**Interfaces:**
- Consumes: payload `options` from Task 3.
- Produces: `Payload.options?: { label: string; description: string }[]`. For `kind==="question"` with a non-empty `options`, `renderBox` renders `.ma-option` cards (`.ma-option-label` + `.ma-option-desc`) instead of the `.ma-detail` block; falls back to `.ma-detail` when `options` absent/empty.

- [ ] **Step 1: Write the failing tests**

Add to `app/src/render.test.ts` inside `describe("renderBox")`:

```ts
  it("renders question options as cards with label + description", () => {
    const el = renderBox({ ...base, kind: "question", summary: "Which database?",
      detail: "Postgres\nSQLite",
      options: [
        { label: "Postgres", description: "Relational, robust" },
        { label: "SQLite", description: "Embedded, simple" },
      ] }, () => {});
    const cards = el.querySelectorAll(".ma-option");
    expect(cards.length).toBe(2);
    expect(cards[0].querySelector(".ma-option-label")?.textContent).toBe("Postgres");
    expect(cards[0].querySelector(".ma-option-desc")?.textContent).toBe("Relational, robust");
    // The plain <pre> detail is not used when structured options are present.
    expect(el.querySelector(".ma-detail")).toBeNull();
  });

  it("falls back to plain detail when a question has no structured options", () => {
    const el = renderBox({ ...base, kind: "question", summary: "Which DB?", detail: "A\nB" }, () => {});
    expect(el.querySelectorAll(".ma-option").length).toBe(0);
    expect(el.querySelector(".ma-detail")?.textContent).toContain("A");
  });
```

- [ ] **Step 2: Run to verify they fail**

Run: `cd app && npx vitest run src/render.test.ts`
Expected: FAIL (no `.ma-option` elements; `options` not on `Payload` type).

- [ ] **Step 3: Implement**

In `app/src/render.ts`, add to the `Payload` type (after `peacockColor`):

```ts
  options?: { label: string; description: string }[];
```

In `renderBox`, replace the detail block (lines ~116-122) so questions with options render cards:

```ts
  // Question options as cards (label + description); else the plain detail block.
  if (p.kind === "question" && p.options && p.options.length) {
    const list = document.createElement("div");
    list.className = "ma-options";
    for (const opt of p.options) {
      const card = document.createElement("div");
      card.className = "ma-option";
      const label = document.createElement("div");
      label.className = "ma-option-label";
      label.textContent = opt.label;
      const desc = document.createElement("div");
      desc.className = "ma-option-desc";
      desc.textContent = opt.description;
      card.appendChild(label);
      if (opt.description) card.appendChild(desc);
      list.appendChild(card);
    }
    box.appendChild(list);
  } else if (p.detail) {
    const detail = document.createElement("pre");
    detail.className = "ma-detail";
    detail.textContent = p.detail;
    box.appendChild(detail);
  }
```

In `app/src/theme.css`, add base styles (after the `.ma-detail` rule, ~line 85):

```css
/* ---- question option cards ---- */
.ma-options { display: flex; flex-direction: column; gap: 6px; margin: 0 14px; }
.ma-option {
  border: 1px solid color-mix(in srgb, var(--cat) 45%, transparent);
  background: color-mix(in srgb, var(--cat) 10%, transparent);
  border-radius: 8px; padding: 8px 10px;
}
.ma-option-label { font-weight: 700; font-size: calc(15px * var(--ma-text-scale)); }
.ma-option-desc {
  font-size: calc(12px * var(--ma-text-scale)); opacity: .75; margin-top: 2px;
}
```

- [ ] **Step 4: Run to verify they pass**

Run: `cd app && npx vitest run src/render.test.ts && npx tsc --noEmit`
Expected: PASS; tsc clean.

- [ ] **Step 5: Commit**

```bash
git add app/src/render.ts app/src/theme.css app/src/render.test.ts
git commit -m "feat(question): render options as label+description cards"
```

---

## Task 5: Config keys — theme_faithful, sound_volume, sound_chime

**Files:**
- Modify: `crates/classify/src/lib.rs` (`Config` + defaults + `Default`)
- Modify: `app/src-tauri/src/settings_window.rs` (`apply_setting`, `get_settings`, live `ma://settings`)
- Modify: `app/src-tauri/src/presenter.rs` (payload carries the new settings)
- Test: inline `#[cfg(test)]` in classify + settings_window

**Interfaces:**
- Produces: `Config.theme_faithful: bool`, `Config.sound_volume: f64`, `Config.sound_chime: String`. `get_settings` JSON adds `themeFaithful`, `soundVolume`, `soundChime`. `apply_setting` handles the three snake_case keys. Payload adds `themeFaithful`, `soundChime`, `soundVolume`; live `ma://settings` adds `themeFaithful`.

- [ ] **Step 1: Write the failing tests**

In `crates/classify/src/lib.rs` `#[cfg(test)]`, add:

```rust
    #[test]
    fn config_defaults_new_polish_keys() {
        let c = Config::default();
        assert_eq!(c.theme_faithful, false);
        assert_eq!(c.sound_volume, 0.6);
        assert_eq!(c.sound_chime, "chime");
    }
```

In `app/src-tauri/src/settings_window.rs` `#[cfg(test)]`, add:

```rust
    #[test]
    fn apply_setting_handles_polish_keys() {
        let mut c = classify::Config::default();
        assert!(apply_setting(&mut c, "theme_faithful", &serde_json::json!(true)));
        assert!(c.theme_faithful);
        assert!(apply_setting(&mut c, "sound_volume", &serde_json::json!(0.25)));
        assert_eq!(c.sound_volume, 0.25);
        assert!(apply_setting(&mut c, "sound_chime", &serde_json::json!("marimba")));
        assert_eq!(c.sound_chime, "marimba");
    }
```

- [ ] **Step 2: Run to verify they fail**

Run: `cargo test -p classify && cargo test -p app settings_window`
Expected: FAIL to compile (fields/keys missing).

- [ ] **Step 3: Implement**

In `crates/classify/src/lib.rs`, add fields to `Config` (after `keep_spotify_playing`, before `quick_reply`):

```rust
    #[serde(default = "default_theme_faithful")]
    pub theme_faithful: bool,
    #[serde(default = "default_sound_volume")]
    pub sound_volume: f64,
    #[serde(default = "default_sound_chime")]
    pub sound_chime: String,
```

Add the default fns (near the other `default_*` fns):

```rust
fn default_theme_faithful() -> bool { false }
fn default_sound_volume() -> f64 { 0.6 }
fn default_sound_chime() -> String { "chime".to_string() }
```

Add the three fields to the `impl Default for Config` literal, using the same default fns:

```rust
            theme_faithful: default_theme_faithful(),
            sound_volume: default_sound_volume(),
            sound_chime: default_sound_chime(),
```

In `app/src-tauri/src/settings_window.rs` `apply_setting` (the `match key` block), add arms:

```rust
        "theme_faithful" => { if let Some(b) = value.as_bool() { cfg.theme_faithful = b; } }
        "sound_volume"   => { if let Some(n) = value.as_f64()  { cfg.sound_volume = n; } }
        "sound_chime"    => { if let Some(s) = value.as_str()  { cfg.sound_chime = s.to_string(); } }
```

In `get_settings` (the `json!` block), add:

```rust
        "themeFaithful": cfg.theme_faithful,
        "soundVolume": cfg.sound_volume,
        "soundChime": cfg.sound_chime,
```

In `set_setting` (the live `ma://settings` emit, ~line 259-262), also push `themeFaithful` so the toggle live-applies. Change the emitted object to include it (read `theme_faithful` alongside `theme`/`text_scale`/`reduce_motion` in the locked block above, then):

```rust
        let _ = box_win.emit("ma://settings", json!({
            "theme": theme, "textScale": text_scale, "reduceMotion": reduce_motion,
            "themeFaithful": theme_faithful,
        }));
```

(Add `theme_faithful` to the tuple destructured from `cfg` earlier in `set_setting`.)

In `app/src-tauri/src/presenter.rs`, extend the config read tuple (line ~48) and the payload:

```rust
            let (theme, text_scale, reduce_motion, suppress_in_vscode, paused, sound_enabled, sound_only_when_away, theme_faithful, sound_chime, sound_volume) = {
                let st = app.state::<crate::settings_window::AppState>();
                crate::settings_window::record_session(&st, &req.project_dir);
                let paused = st.paused.load(std::sync::atomic::Ordering::Relaxed);
                let cfg = st.config.lock().unwrap();
                (cfg.theme.clone(), cfg.text_scale, cfg.reduce_motion, cfg.suppress_in_vscode, paused, cfg.sound_enabled, cfg.sound_only_when_away, cfg.theme_faithful, cfg.sound_chime.clone(), cfg.sound_volume)
            };
```

Add to the `json!` payload (after `"playSound": play_sound,`):

```rust
                "themeFaithful": theme_faithful,
                "soundChime":    sound_chime,
                "soundVolume":   sound_volume,
```

- [ ] **Step 4: Run to verify they pass**

Run: `cargo test -p classify && cargo test -p app && cargo build -p app`
Expected: PASS; app compiles.

- [ ] **Step 5: Commit**

```bash
git add crates/classify/src/lib.rs app/src-tauri/src/settings_window.rs app/src-tauri/src/presenter.rs
git commit -m "feat(config): add theme_faithful, sound_volume, sound_chime"
```

---

## Task 6: Two themes + per-theme `--accent`

**Files:**
- Modify: `app/src/theme.css` (define `--accent` per theme; add `vscode` + `claude` blocks)
- Modify: `app/src/settings-ui.ts` (`THEMES`, `THEME_LABEL`)
- Modify: `app/src/settings.css` (swatch previews `sp-prev-vscode`, `sp-prev-claude`)
- Test: `app/src/settings-ui.test.ts`

**Interfaces:**
- Produces: theme names `"vscode"` and `"claude"` selectable in the panel; each theme (incl. base) defines a CSS var `--accent` (used by Task 7's faithful mode).

- [ ] **Step 1: Write the failing test**

In `app/src/settings-ui.test.ts`, add (matching the existing buildPanel-query style):

```ts
import { buildPanel } from "./settings-ui";
// (reuse existing imports if present)

describe("theme swatches", () => {
  it("offers the vscode and claude themes", () => {
    const panel = buildPanel();
    expect(panel.querySelector('.sp-swatch[data-value="vscode"]')).not.toBeNull();
    expect(panel.querySelector('.sp-swatch[data-value="claude"]')).not.toBeNull();
  });
});
```

- [ ] **Step 2: Run to verify it fails**

Run: `cd app && npx vitest run src/settings-ui.test.ts`
Expected: FAIL (no vscode/claude swatches).

- [ ] **Step 3: Implement**

In `app/src/settings-ui.ts`, extend the theme lists (lines ~3-6):

```ts
const THEMES = ["default", "glass", "brutal", "terminal", "panel", "vscode", "claude"];
const THEME_LABEL: Record<string, string> = {
  default: "Default", glass: "Glass", brutal: "Brutalist", terminal: "Terminal", panel: "Panel",
  vscode: "VS Code", claude: "Claude",
};
```

In `app/src/theme.css`, give the base a default `--accent` (in `:root`, replacing the removed `--peacock` line from Task 2):

```css
  --accent: #89b4fa;            /* per-theme faithful accent; themes override this */
```

Add the two theme blocks at the end of the THEMES section (after the `panel` theme). Starting values (tune live in `tauri dev`):

```css
/* ===================== THEME: VS Code (Claude Code in terminal) ===================== */
[data-theme="vscode"] {
  --ma-bg: #1e1e1e; --ma-bg-solid: #1e1e1e; --ma-fg: #cccccc; --ma-radius: 6px;
  --ma-border-w: 1.5px; --accent: #d98a5e;
  --ma-neutral-bg: #2a2d2e; --ma-neutral-fg: #cccccc;
}
[data-theme="vscode"] .ma-box:not(.ma-danger) { border-color: color-mix(in srgb, var(--ambient) 60%, #333); }
[data-theme="vscode"] .ma-band {
  background: color-mix(in srgb, var(--ambient) 34%, transparent);
  border-bottom-color: color-mix(in srgb, var(--ambient) 45%, transparent);
}
[data-theme="vscode"] .ma-detail { font-family: var(--ma-mono); background: rgba(0,0,0,.35); }

/* ===================== THEME: Claude (desktop app) ===================== */
[data-theme="claude"] {
  --ma-bg: #2b2724; --ma-bg-solid: #2b2724; --ma-fg: #f5efe7; --ma-radius: 14px;
  --accent: #d97757;
  --ma-neutral-bg: #3a352f; --ma-neutral-fg: #f5efe7;
}
[data-theme="claude"] .ma-box:not(.ma-danger) { border-color: color-mix(in srgb, var(--ambient) 55%, transparent); }
[data-theme="claude"] .ma-glance { font-weight: 700; }
```

In `app/src/settings.css`, add swatch preview backgrounds next to the existing `.sp-prev-*` rules (find `sp-prev-default`/`sp-prev-glass` etc. and mirror the pattern):

```css
.sp-prev-vscode { background: #1e1e1e; border: 1px solid #d98a5e; }
.sp-prev-claude { background: #2b2724; border: 1px solid #d97757; }
```

- [ ] **Step 4: Run to verify it passes**

Run: `cd app && npx vitest run src/settings-ui.test.ts && npx tsc --noEmit`
Expected: PASS; tsc clean.

- [ ] **Step 5: Commit**

```bash
git add app/src/theme.css app/src/settings-ui.ts app/src/settings.css app/src/settings-ui.test.ts
git commit -m "feat(themes): add VS Code + Claude themes with per-theme --accent"
```

---

## Task 7: Colorful ↔ theme-faithful toggle

**Files:**
- Modify: `app/src/main.ts` (`applySettings` applies `data-faithful`)
- Modify: `app/src/settings-ui.ts` (Appearance-drawer toggle + tip)
- Modify: `app/src/settings.ts` (`Settings` type + `CAMEL` map for `themeFaithful`)
- Modify: `app/src/theme.css` (`[data-faithful="1"]` remaps `--cat` to `--accent`)
- Test: `app/src/settings-ui.test.ts`

**Interfaces:**
- Consumes: `themeFaithful` from `get_settings`/`ma://show`/`ma://settings` (Task 5).
- Produces: box root carries `data-faithful="1"` when on; under it, `.ma-box { --cat: var(--accent); }` so pill/icon/Approve (and the no-peacock ambient fallback) collapse to the theme accent. The peacock glow (inline `--ambient`) is unaffected.

- [ ] **Step 1: Write the failing test**

In `app/src/settings-ui.test.ts`, add:

```ts
describe("colorful/faithful toggle", () => {
  it("has a theme_faithful toggle in the panel", () => {
    const panel = buildPanel();
    expect(panel.querySelector('.sp-toggle[data-setting="theme_faithful"]')).not.toBeNull();
  });
});
```

- [ ] **Step 2: Run to verify it fails**

Run: `cd app && npx vitest run src/settings-ui.test.ts`
Expected: FAIL (no `theme_faithful` toggle).

- [ ] **Step 3: Implement**

In `app/src/settings-ui.ts`, add a tip and a row in the **Appearance** drawer body (after the "Reduce motion" row):

```ts
  faithful: "Theme faithful: use the theme's single accent color instead of the per-type category colors. Off = colorful (git/run/edit each have their own color).",
```
```ts
      row("Theme-faithful colors", toggle("theme_faithful"), TIPS.faithful),
```

In `app/src/main.ts`, extend `applySettings` to handle `themeFaithful`:

```ts
function applySettings(s: { theme?: string; textScale?: number; reduceMotion?: boolean; themeFaithful?: boolean }) {
  const root = document.documentElement;
  if (s.theme) root.dataset.theme = s.theme;
  if (typeof s.textScale === "number") root.style.setProperty("--ma-text-scale", String(s.textScale));
  if (s.reduceMotion === true) root.dataset.reduceMotion = "1";
  else if (s.reduceMotion === false) delete root.dataset.reduceMotion;
  if (s.themeFaithful === true) root.dataset.faithful = "1";
  else if (s.themeFaithful === false) delete root.dataset.faithful;
}
```

Update both `applySettings` call sites in `main.ts`: the `ma://settings` listener type (add `themeFaithful?: boolean`) and the `ma://show` call (line ~28) to pass `themeFaithful: e.payload.themeFaithful`. Also add `themeFaithful?: boolean` to the `Payload` type in `render.ts` (it's read on the box root, not in `renderBox`, so just the type).

In `app/src/settings.ts`, add `themeFaithful` to the `Settings` type and the `CAMEL` map:

```ts
type Settings = {
  theme: string; suppressInVscode: boolean; reduceMotion: boolean; textScale: number;
  soundEnabled: boolean; soundOnlyWhenAway: boolean; launchAtLogin: boolean; paused: boolean;
  pauseOnAlert: boolean; exitFullscreenOnAlert: boolean; gameMode: boolean; keepSpotifyPlaying: boolean;
  themeFaithful: boolean;
};
```
```ts
  keep_spotify_playing: "keepSpotifyPlaying", theme_faithful: "themeFaithful",
```

(The existing delegated toggle handler routes any `.sp-toggle[data-setting]` through `set_setting`, so `theme_faithful` is persisted automatically. Because the box reads `themeFaithful` from `ma://show`/`ma://settings`, no live re-emit wiring beyond Task 5 is needed.)

In `app/src/theme.css`, add the remap (after the base `.ma-box` rule):

```css
/* Theme-faithful: collapse the per-type category color to the theme's single accent.
   Peacock (inline --ambient) is unaffected — project identity stays on. */
[data-faithful="1"] .ma-box { --cat: var(--accent); }
```

Apply the box-root attribute on the settings panel too so the panel itself can preview? Not required — the attribute lives on `document.documentElement` of the **box** window; the settings window drives it via `set_setting` → box `ma://settings`. No panel-side visual needed.

- [ ] **Step 4: Run to verify it passes**

Run: `cd app && npx vitest run src/settings-ui.test.ts && npx tsc --noEmit`
Expected: PASS; tsc clean.

- [ ] **Step 5: Commit**

```bash
git add app/src/main.ts app/src/settings-ui.ts app/src/settings.ts app/src/theme.css app/src/render.ts app/src/settings-ui.test.ts
git commit -m "feat(themes): colorful/faithful toggle remaps category color to theme accent"
```

---

## Task 8: Alert sound — volume + chime selector

**Files:**
- Modify: `app/src/sound.ts` (`playChime(chime, volume)` variants)
- Modify: `app/src/main.ts` (pass `soundChime`/`soundVolume`)
- Modify: `app/src/settings-ui.ts` (Attention drawer: volume slider + chime select + preview)
- Modify: `app/src/settings.ts` (preview handler; slider persists via `sound_volume`)
- Test: `app/src/sound.test.ts` (new), `app/src/settings-ui.test.ts`

**Interfaces:**
- Consumes: `soundChime`/`soundVolume` from the payload (Task 5).
- Produces: `playChime(chime?: string, volume?: number): void` — selects a synthesized recipe by name (`chime`/`soft`/`ping`/`marimba`, default `chime`) and scales gain by `volume` (0..1, default `0.6`); `volume <= 0` plays nothing.

- [ ] **Step 1: Write the failing tests**

Create `app/src/sound.test.ts`:

```ts
import { describe, it, expect, vi, beforeEach } from "vitest";
import { CHIMES, playChime } from "./sound";

describe("CHIMES", () => {
  it("exposes the four named recipes", () => {
    expect(Object.keys(CHIMES).sort()).toEqual(["chime", "marimba", "ping", "soft"]);
    // Each recipe is a non-empty list of notes.
    for (const name of Object.keys(CHIMES)) expect(CHIMES[name].length).toBeGreaterThan(0);
  });
});

describe("playChime", () => {
  beforeEach(() => {
    const osc = { type: "", frequency: { value: 0 }, connect: () => osc, start: vi.fn(), stop: vi.fn() };
    const gain = { gain: { setValueAtTime: vi.fn(), linearRampToValueAtTime: vi.fn(), exponentialRampToValueAtTime: vi.fn() }, connect: () => gain };
    (globalThis as any).AudioContext = vi.fn(() => ({
      currentTime: 0, destination: {}, close: vi.fn(),
      createOscillator: () => osc, createGain: () => gain,
    }));
    (globalThis as any).__gain = gain;
  });

  it("creates oscillators for the selected chime", () => {
    playChime("ping", 0.6);
    expect((globalThis as any).AudioContext).toHaveBeenCalled();
  });

  it("plays nothing at volume 0", () => {
    (globalThis as any).AudioContext.mockClear?.();
    playChime("chime", 0);
    expect((globalThis as any).AudioContext).not.toHaveBeenCalled();
  });

  it("does not throw on an unknown chime name (falls back to default)", () => {
    expect(() => playChime("nope", 0.6)).not.toThrow();
  });
});
```

- [ ] **Step 2: Run to verify they fail**

Run: `cd app && npx vitest run src/sound.test.ts`
Expected: FAIL (`CHIMES` / new `playChime` signature don't exist).

- [ ] **Step 3: Implement**

Replace `app/src/sound.ts` with:

```ts
// Synthesized alert chimes via Web Audio (no assets). Each recipe is a list of
// { f: frequency Hz, t: start offset s, type: oscillator wave }. Best-effort;
// ignores any audio errors. Volume (0..1) scales the peak gain.

type Note = { f: number; t: number; type?: OscillatorType };

export const CHIMES: Record<string, Note[]> = {
  chime:   [{ f: 880, t: 0 }, { f: 1174.66, t: 0.12 }],                 // A5 -> D6 (current)
  soft:    [{ f: 523.25, t: 0, type: "sine" }],                          // gentle C5
  ping:    [{ f: 1568, t: 0, type: "sine" }],                            // bright G6
  marimba: [{ f: 659.25, t: 0, type: "triangle" }, { f: 987.77, t: 0.09, type: "triangle" }], // E5 -> B5
};

export function playChime(chime: string = "chime", volume: number = 0.6): void {
  if (volume <= 0) return;
  const notes = CHIMES[chime] ?? CHIMES.chime;
  try {
    const Ctx = window.AudioContext || (window as any).webkitAudioContext;
    const ctx = new Ctx();
    const now = ctx.currentTime;
    const peak = 0.18 * Math.max(0, Math.min(1, volume));
    for (const n of notes) {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = n.type ?? "sine";
      osc.frequency.value = n.f;
      const t = now + n.t;
      gain.gain.setValueAtTime(0, t);
      gain.gain.linearRampToValueAtTime(peak, t + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.0001, t + 0.28);
      osc.connect(gain).connect(ctx.destination);
      osc.start(t);
      osc.stop(t + 0.3);
    }
    setTimeout(() => ctx.close(), 800);
  } catch { /* no audio available — ignore */ }
}
```

In `app/src/main.ts`, add `soundChime`/`soundVolume` to the `Payload` (already typed in render.ts — add there) and change the play call (line ~29):

```ts
  if (e.payload.playSound) playChime(e.payload.soundChime, e.payload.soundVolume);
```

Add to the `Payload` type in `render.ts`:

```ts
  soundChime?: string;
  soundVolume?: number;
```

In `app/src/settings-ui.ts`, add to the **Attention** drawer body (the drawer currently has only the "Only play when away" row):

```ts
      row("Volume", `<input type="range" class="sp-slider" data-setting="sound_volume" data-type="slider" min="0" max="1" step="0.05">`, TIPS.volume) +
      `<div class="sp-row"><span class="sp-row-label">Chime${info(TIPS.chime)}</span>` +
      `<select class="sp-select" data-setting="sound_chime" data-type="select">` +
      `<option value="chime">Chime</option><option value="soft">Soft</option><option value="ping">Ping</option><option value="marimba">Marimba</option>` +
      `</select></div>` +
      `<button class="sp-action" data-action="preview_chime">▶ Preview chime</button>`,
```

Add the two tips to `TIPS`:

```ts
  volume: "How loud the alert chime plays. Slide to the left to make it quieter.",
  chime: "Which sound plays when an alert appears. Click Preview to hear the selected one.",
```

In `app/src/settings.ts`:
- Reflect the slider + select on load: after `invoke<Settings>("get_settings")`, set the slider `.sp-slider[data-setting="sound_volume"]` value and the `.sp-select[data-setting="sound_chime"]` value from the settings (extend `reflect`). Add `soundVolume: number; soundChime: string;` to the `Settings` type and `sound_volume: "soundVolume", sound_chime: "soundChime"` to `CAMEL` (note: `CAMEL` is used for toggles; the slider/select are handled separately — see below).
- The generic `input` handler already persists `.sp-slider` via `set_setting("sound_volume", Number(value))` because the slider carries `data-setting`. Confirm the existing `panel.addEventListener("input", …)` routes ANY `.sp-slider` (it currently hardcodes `text_scale` — change it to use the slider's `data-setting`):

```ts
panel.addEventListener("input", async (e) => {
  const slider = (e.target as HTMLElement).closest<HTMLInputElement>(".sp-slider");
  if (slider) await setSetting(slider.dataset.setting!, Number(slider.value));
});
```

- Persist the chime `<select>` in the `change` handler (alongside the qr_button select):

```ts
  const chimeSel = (e.target as HTMLElement).closest<HTMLSelectElement>('.sp-select[data-setting="sound_chime"]');
  if (chimeSel) { await setSetting("sound_chime", chimeSel.value); return; }
```

- Add the preview action in the delegated click handler chain:

```ts
  else if (action === "preview_chime") {
    const vol = Number(panel.querySelector<HTMLInputElement>('.sp-slider[data-setting="sound_volume"]')?.value ?? 0.6);
    const chime = panel.querySelector<HTMLSelectElement>('.sp-select[data-setting="sound_chime"]')?.value ?? "chime";
    playChime(chime, vol);
  }
```

Add `import { playChime } from "./sound";` at the top of `settings.ts`. (The settings webview has Web Audio, so preview plays directly there — the chosen preview path from the spec.)

In `reflect` (settings.ts), set the loaded values:

```ts
  const vol = panel.querySelector<HTMLInputElement>('.sp-slider[data-setting="sound_volume"]');
  if (vol) vol.value = String(s.soundVolume ?? 0.6);
  const chime = panel.querySelector<HTMLSelectElement>('.sp-select[data-setting="sound_chime"]');
  if (chime) chime.value = s.soundChime ?? "chime";
```

- [ ] **Step 4: Add a settings-ui test for the controls**

In `app/src/settings-ui.test.ts`, add:

```ts
describe("alert sound controls", () => {
  it("has a volume slider, chime select, and preview button in the panel", () => {
    const panel = buildPanel();
    expect(panel.querySelector('.sp-slider[data-setting="sound_volume"]')).not.toBeNull();
    expect(panel.querySelector('.sp-select[data-setting="sound_chime"]')).not.toBeNull();
    expect(panel.querySelector('[data-action="preview_chime"]')).not.toBeNull();
  });
});
```

- [ ] **Step 5: Run to verify all passes**

Run: `cd app && npx vitest run && npx tsc --noEmit`
Expected: PASS (all suites incl. `sound.test.ts`); tsc clean.

- [ ] **Step 6: Commit**

```bash
git add app/src/sound.ts app/src/sound.test.ts app/src/main.ts app/src/settings-ui.ts app/src/settings.ts app/src/render.ts app/src/settings-ui.test.ts
git commit -m "feat(sound): volume slider + chime selector with preview"
```

---

## Task 9: Full verification pass

**Files:** none (verification only).

- [ ] **Step 1: Rust — all tests + both feature states compile**

Run: `cargo test`
Expected: PASS (protocol/hook/classify/app updated tests green).

Run: `cargo build -p app --features updater`
Expected: compiles (the updater feature from the prior branch still builds alongside these changes).

- [ ] **Step 2: Frontend — typecheck + tests**

Run: `cd app && npx tsc --noEmit && npx vitest run`
Expected: no type errors; all suites PASS (render, sound, settings-ui, updates-ui, etc.).

- [ ] **Step 3: Manual look (tauri dev)**

Stop the daemon, then:

```powershell
cd app; npm run tauri dev
```

Use the tray **Test box** (cycles git/danger/edit/question/notification) and the settings panel to verify: peacock glow/band (a project with a `.vscode` peacock color), category fallback glow (a project without one), the new wording, question option cards, both new themes, the colorful/faithful toggle flipping category vs accent, and each chime at a couple of volumes via **Preview**. Danger still shows the rotating red beacon.

- [ ] **Step 4: Commit any doc tweaks from verification (if needed)**

```bash
git add -A
git commit -m "chore(alert-polish): verification pass"
```

---

## Self-Review Notes

- **Spec coverage:** §1 color roles → Task 2; §2 wording → Task 1; §3 danger unchanged → (no task, verified in Task 9); §4 question option cards → Tasks 3 (wire) + 4 (render); §5 themes + colorful/faithful → Tasks 6 (themes/`--accent`) + 7 (toggle); §6 alert sound → Tasks 5 (config) + 8 (UI/audio). Config additions table → Task 5. Data-flow (payload + live `ma://settings`) → Tasks 5/7. Testing → per-task + Task 9. Non-goal (click-to-answer) → explicitly excluded.
- **Type consistency:** `--ambient` (Task 2) consumed by Task 6/7 CSS; `--accent` defined per theme in Task 6, consumed by Task 7's `[data-faithful]` remap; `QuestionOption{label,description}` + `Request.options` (Task 3) consumed by Task 4's `Payload.options`; config keys `theme_faithful`/`sound_volume`/`sound_chime` (Task 5) consumed by Tasks 7/8; `playChime(chime, volume)` + `CHIMES` (Task 8) consumed by main.ts + settings.ts. Frontend camelCase (`themeFaithful`/`soundVolume`/`soundChime`) vs snake_case config keys are consistent with the codebase convention.
- **Placeholder scan:** no TBD/TODO; every code step shows concrete code. CSS hex values are concrete starting points explicitly flagged for live tuning (not placeholders).
- **Danger note:** intentionally has no implementation task (spec §3 says unchanged); Task 2 keeps the danger beacon on `--ma-danger` (not `--ambient`), and Task 9 verifies it visually.
