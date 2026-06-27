# Glanceable Alert Redesign (Phase 1A) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Redesign the alert box for glanceability — a plain-language glance line, action-category colors/icons, a Peacock project-identity band, a danger alarm-beacon, and stronger pulse motion — on a CSS-variable foundation ready for additional themes.

**Architecture:** The daemon classifies each request into an **action category** (string) and resolves the project's **Peacock color**, both added to the existing `ma://show` payload. The frontend renderer (`render.ts`) builds the new DOM (header band → glance line → detail → actions), tagging the box with `data-category` and an inline `--peacock` color. `theme.css` holds the category→color palette (via `[data-category]` selectors, so future themes can override it), the structure, and the motion. This is the full "Default" theme; the variable structure is the seam later themes plug into.

**Tech Stack:** Rust (Tauri 2 daemon, `classify` crate), TypeScript + vanilla DOM, vitest + happy-dom for frontend tests, CSS custom properties + `@property` conic gradients.

## Global Constraints

- Target platform: **Windows** (primary). Paths in tests use Windows separators where relevant.
- Frontend tests run with **vitest + happy-dom**; happy-dom does **not** compute styles from stylesheets, so CSS tests are **text-based regression guards** (see `theme.test.ts`).
- Legibility floors: nothing below **14px**; glance line **~24px** bold; buttons **≥44px** tall, 16px text. Body/background contrast must stay high (default fg `#e6e6f0` on bg `#1e1e2e`).
- **Never color alone:** every category renders **icon + color + label**; danger adds **icon + word + motion**.
- The rotating gradient must render as a **thin edge ring only** — box interior stays fully opaque.
- All motion must be disabled under `@media (prefers-reduced-motion: reduce)`, falling back to a static glow.
- Category palette (category → color, exact hex), shared by backend strings and frontend CSS:
  `git #fab387` · `run #74c7ec` · `edit #cba6f7` · `read #89dceb` · `web #94e2d5` · `ask #89b4fa` · `wait #a6e3a1` · `tool #9399b2` · `danger #f38ba8` (+ amber `#fab387` in the beacon).
- Keep all existing tests green (`crates/*` cargo tests, `app` vitest, `tsc` typecheck).
- Commit after every task with the message shown in its final step.

---

## File structure

**Backend (Rust):**
- `crates/classify/src/lib.rs` — add `Category` enum + `category(tool, detail)` (pure, tested).
- `app/src-tauri/src/peacock.rs` — **new**: `parse_peacock_color(json)` (pure, tested) + `resolve(project_dir)` (reads `.vscode/settings.json`).
- `app/src-tauri/src/presenter.rs` — add `category` + `peacock_color` to the emitted payload; register `mod peacock`.

**Frontend (TS/CSS):**
- `app/src/render.ts` — extend `Payload`; add `glanceLine()`, `categoryMeta()`, `basename()`, `hostname()`; rebuild the DOM.
- `app/src/render.test.ts` — update/extend DOM assertions.
- `app/src/theme.css` — rewrite: category palette via `[data-category]`, header band, glance line, edge-ring gradient, ≥44px buttons, pulse + beacon, reduced-motion.
- `app/src/theme.test.ts` — update CSS contract guards.
- `app/src/layout.ts` — unchanged logic, but verify sizing with the taller layout (no code change expected; a test guards the contract).

---

## Task 1: Action-category derivation (backend)

**Files:**
- Modify: `crates/classify/src/lib.rs`
- Test: `crates/classify/src/lib.rs` (inline `#[cfg(test)]`)

**Interfaces:**
- Produces: `pub enum Category { Git, Run, Edit, Read, Web, Ask, Wait, Tool }` with `pub fn as_str(&self) -> &'static str`; `pub fn category(tool: &str, detail: &str) -> Category`. Mapping: a Bash command whose trimmed, lowercased text starts with `git ` (or equals `git`) → `Git`; other `Bash` → `Run`; `Edit`/`Write`/`MultiEdit`/`NotebookEdit` → `Edit`; `Read`/`Glob`/`Grep` → `Read`; `WebFetch`/`WebSearch` → `Web`; `AskUserQuestion` → `Ask`; empty tool `""` → `Wait`; anything else → `Tool`. (`as_str` returns the lowercase name, e.g. `"git"`.)

- [ ] **Step 1: Write the failing tests**

Add to the `tests` module in `crates/classify/src/lib.rs`:

```rust
#[test]
fn category_maps_tools_and_git() {
    assert_eq!(category("Bash", "git push origin main").as_str(), "git");
    assert_eq!(category("Bash", "  GIT status ").as_str(), "git");
    assert_eq!(category("Bash", "npm test").as_str(), "run");
    assert_eq!(category("Write", "/p/a.rs").as_str(), "edit");
    assert_eq!(category("MultiEdit", "/p/a.rs").as_str(), "edit");
    assert_eq!(category("Read", "/p/a.rs").as_str(), "read");
    assert_eq!(category("Grep", "foo").as_str(), "read");
    assert_eq!(category("WebFetch", "https://x.com").as_str(), "web");
    assert_eq!(category("AskUserQuestion", "").as_str(), "ask");
    assert_eq!(category("", "").as_str(), "wait");
    assert_eq!(category("SomeMcpTool", "x").as_str(), "tool");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p classify category_maps_tools_and_git`
Expected: FAIL — `cannot find function category`.

- [ ] **Step 3: Implement**

Add near the top of `crates/classify/src/lib.rs` (after the `use` line):

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category { Git, Run, Edit, Read, Web, Ask, Wait, Tool }

impl Category {
    pub fn as_str(&self) -> &'static str {
        match self {
            Category::Git => "git",
            Category::Run => "run",
            Category::Edit => "edit",
            Category::Read => "read",
            Category::Web => "web",
            Category::Ask => "ask",
            Category::Wait => "wait",
            Category::Tool => "tool",
        }
    }
}

/// Map a tool (and, for Bash, its command text) to a display category.
pub fn category(tool: &str, detail: &str) -> Category {
    match tool {
        "Bash" => {
            let c = detail.trim_start().to_lowercase();
            if c == "git" || c.starts_with("git ") { Category::Git } else { Category::Run }
        }
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => Category::Edit,
        "Read" | "Glob" | "Grep" => Category::Read,
        "WebFetch" | "WebSearch" => Category::Web,
        "AskUserQuestion" => Category::Ask,
        "" => Category::Wait,
        _ => Category::Tool,
    }
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p classify`
Expected: PASS (all classify tests, including the new one).

- [ ] **Step 5: Commit**

```bash
git add crates/classify/src/lib.rs
git commit -m "feat(classify): derive action category from tool + command"
```

---

## Task 2: Peacock color resolution (backend)

**Files:**
- Create: `app/src-tauri/src/peacock.rs`
- Test: `app/src-tauri/src/peacock.rs` (inline `#[cfg(test)]`)

**Interfaces:**
- Produces: `pub fn parse_peacock_color(json: &str) -> Option<String>` — returns the first present of `peacock.color`, `workbench.colorCustomizations["titleBar.activeBackground"]`, `workbench.colorCustomizations["activityBar.background"]`, as a string; `None` if absent or unparseable. `pub fn resolve(project_dir: &str) -> Option<String>` — reads `<project_dir>/.vscode/settings.json` and calls `parse_peacock_color`; `None` on any IO/parse failure.

- [ ] **Step 1: Write the failing tests**

Create `app/src-tauri/src/peacock.rs`:

```rust
//! Resolve a project's Peacock color (VS Code's per-workspace accent) from its
//! `.vscode/settings.json`, used to tint the alert's project band.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_peacock_color_key() {
        let j = r#"{ "peacock.color": "#42b883", "other": 1 }"#;
        assert_eq!(parse_peacock_color(j).as_deref(), Some("#42b883"));
    }

    #[test]
    fn falls_back_to_titlebar_then_activitybar() {
        let j = r#"{ "workbench.colorCustomizations": { "titleBar.activeBackground": "#112233" } }"#;
        assert_eq!(parse_peacock_color(j).as_deref(), Some("#112233"));
        let j2 = r#"{ "workbench.colorCustomizations": { "activityBar.background": "#445566" } }"#;
        assert_eq!(parse_peacock_color(j2).as_deref(), Some("#445566"));
    }

    #[test]
    fn none_when_absent_or_garbage() {
        assert_eq!(parse_peacock_color(r#"{ "x": 1 }"#), None);
        assert_eq!(parse_peacock_color("not json"), None);
    }
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p app peacock` (from repo root) — or `cargo test` in `app/src-tauri`.
Expected: FAIL — `cannot find function parse_peacock_color` / module not compiled in yet (it is compiled once `mod peacock;` is added in Step 3 of Task 3; to fail-test now, temporarily add `mod peacock;` to `lib.rs` — Task 3 Step 3 makes it permanent).

> Note: if the module is not yet referenced, add `mod peacock;` to `app/src-tauri/src/lib.rs` now (Task 3 also lists it; adding it once is enough).

- [ ] **Step 3: Implement**

Add above the `#[cfg(test)]` block in `app/src-tauri/src/peacock.rs`:

```rust
use serde_json::Value;

pub fn parse_peacock_color(json: &str) -> Option<String> {
    let v: Value = serde_json::from_str(json).ok()?;
    if let Some(c) = v.get("peacock.color").and_then(Value::as_str) {
        return Some(c.to_string());
    }
    let cc = v.get("workbench.colorCustomizations")?;
    for key in ["titleBar.activeBackground", "activityBar.background"] {
        if let Some(c) = cc.get(key).and_then(Value::as_str) {
            return Some(c.to_string());
        }
    }
    None
}

pub fn resolve(project_dir: &str) -> Option<String> {
    let path = std::path::Path::new(project_dir).join(".vscode").join("settings.json");
    let text = std::fs::read_to_string(path).ok()?;
    parse_peacock_color(&text)
}
```

Ensure `app/src-tauri/src/lib.rs` contains `mod peacock;` (near the other `mod` lines).

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p app peacock` (or `cargo test` in `app/src-tauri`).
Expected: PASS (3 peacock tests).

- [ ] **Step 5: Commit**

```bash
git add app/src-tauri/src/peacock.rs app/src-tauri/src/lib.rs
git commit -m "feat(daemon): resolve project Peacock color from .vscode/settings.json"
```

---

## Task 3: Add category + peacock to the payload (backend)

**Files:**
- Modify: `app/src-tauri/src/presenter.rs:53-68`
- Modify: `app/src-tauri/src/lib.rs` (confirm `mod peacock;`)

**Interfaces:**
- Consumes: `classify::category` (Task 1), `peacock::resolve` (Task 2).
- Produces: the `ma://show` JSON payload gains `"category": <string>` and `"peacock_color": <string|null>`. Category is `"wait"` for notifications (empty tool), otherwise `classify::category(&req.tool, &req.detail).as_str()`.

- [ ] **Step 1: Implement (no new unit test — covered by frontend + existing build)**

In `app/src-tauri/src/presenter.rs`, **replace** the existing `use classify::Classification;` (line 1) with:

```rust
use classify::{Classification, category};
```

Replace the `let payload = json!({ ... });` block (currently lines ~60-68) with:

```rust
let cat = category(&req.tool, &req.detail).as_str();
let peacock = crate::peacock::resolve(&req.project_dir);
let payload = json!({
    "kind":         kind,
    "project":      req.project,
    "tool":         req.tool,
    "summary":      req.summary,
    "detail":       req.detail,
    "dangerous":    class.dangerous,
    "reasons":      class.reasons,
    "category":     cat,
    "peacockColor": peacock,
});
```

(Use camelCase `peacockColor` so the frontend `Payload` field needs no rename.)

- [ ] **Step 2: Build to verify it compiles**

Run: `cargo build -p app` (or `cargo build` in `app/src-tauri`).
Expected: builds clean. (`req.project_dir` and `req.tool` are already on `Request`.)

- [ ] **Step 3: Run the full backend test suite**

Run: `cargo test` (repo root).
Expected: PASS — all crates, including classify + peacock.

- [ ] **Step 4: Commit**

```bash
git add app/src-tauri/src/presenter.rs app/src-tauri/src/lib.rs
git commit -m "feat(daemon): include category + peacock color in the box payload"
```

---

## Task 4: Frontend payload type + glance-line / category helpers

**Files:**
- Modify: `app/src/render.ts` (top of file: `Payload` type + new pure helpers)
- Test: `app/src/render.test.ts`

**Interfaces:**
- Produces (exported from `render.ts`):
  - `type Payload` gains `category?: string` and `peacockColor?: string | null`.
  - `export function basename(p: string): string` — last `/` or `\` segment, trimmed of trailing slashes.
  - `export function hostname(u: string): string` — host of a URL, or the raw string if it doesn't parse.
  - `export function glanceLine(p: Payload): string` — the big plain-language line (rules below).
  - `export function categoryMeta(cat: string): { label: string; icon: string }` — display label + icon key. Icon keys: `git,run,edit,read,web,ask,wait,tool`.
- Consumed by Task 5 (the renderer).

glanceLine rules:
- `notification` → `p.summary || "Claude is waiting"`.
- `question` → `p.summary || "Claude has a question for you"`.
- `approval`: if `p.summary` is non-empty → `p.summary`; else by tool: Edit/Write/MultiEdit/NotebookEdit → `"Edit " + basename(detail)`; Read/Glob/Grep → `"Read " + basename(detail)`; WebFetch/WebSearch → `"Fetch " + hostname(detail)`; otherwise → `(p.tool || "Run") + " " + basename(detail)` (trimmed).

- [ ] **Step 1: Write the failing tests**

Add to `app/src/render.test.ts`:

```ts
import { glanceLine, basename, hostname, categoryMeta } from "./render";

describe("glanceLine", () => {
  it("uses the Bash description when present", () => {
    expect(glanceLine({ ...base, summary: "Push to origin/main" })).toBe("Push to origin/main");
  });
  it("synthesizes for Write/Read/WebFetch when no description", () => {
    expect(glanceLine({ ...base, tool: "Write", summary: "", detail: "C:/p/src/auth.rs" })).toBe("Edit auth.rs");
    expect(glanceLine({ ...base, tool: "Read", summary: "", detail: "/p/render.ts" })).toBe("Read render.ts");
    expect(glanceLine({ ...base, tool: "WebFetch", summary: "", detail: "https://api.github.com/x" })).toBe("Fetch api.github.com");
  });
  it("handles notification and question", () => {
    expect(glanceLine({ ...base, kind: "notification", summary: "" })).toBe("Claude is waiting");
    expect(glanceLine({ ...base, kind: "question", summary: "Which DB?" })).toBe("Which DB?");
  });
});

describe("helpers", () => {
  it("basename strips path", () => {
    expect(basename("C:/a/b/c.rs")).toBe("c.rs");
    expect(basename("/a/b/")).toBe("b");
  });
  it("hostname extracts host", () => {
    expect(hostname("https://x.com/y")).toBe("x.com");
    expect(hostname("not a url")).toBe("not a url");
  });
  it("categoryMeta gives label + icon", () => {
    expect(categoryMeta("git")).toEqual({ label: "Git", icon: "git" });
    expect(categoryMeta("run")).toEqual({ label: "Run", icon: "run" });
  });
});
```

- [ ] **Step 2: Run test to verify it fails**

Run (in `app/`): `npm test -- render`
Expected: FAIL — `glanceLine is not exported` / undefined.

- [ ] **Step 3: Implement**

At the top of `app/src/render.ts`, extend the `Payload` type:

```ts
export type Payload = {
  kind: "approval" | "question" | "notification";
  project: string;
  tool: string;
  summary: string;
  detail: string;
  dangerous: boolean;
  reasons: string[];
  category?: string;
  peacockColor?: string | null;
};
```

Add these exported helpers (below the type):

```ts
export function basename(p: string): string {
  const t = p.replace(/[\\/]+$/, "");
  const i = Math.max(t.lastIndexOf("/"), t.lastIndexOf("\\"));
  return i >= 0 ? t.slice(i + 1) : t;
}

export function hostname(u: string): string {
  try { return new URL(u).hostname; } catch { return u; }
}

export function glanceLine(p: Payload): string {
  if (p.kind === "notification") return p.summary || "Claude is waiting";
  if (p.kind === "question") return p.summary || "Claude has a question for you";
  if (p.summary) return p.summary;
  const b = basename(p.detail);
  switch (p.tool) {
    case "Edit": case "Write": case "MultiEdit": case "NotebookEdit": return `Edit ${b}`;
    case "Read": case "Glob": case "Grep": return `Read ${b}`;
    case "WebFetch": case "WebSearch": return `Fetch ${hostname(p.detail)}`;
    default: return `${p.tool || "Run"} ${b}`.trim();
  }
}

const CATEGORY_LABELS: Record<string, string> = {
  git: "Git", run: "Run", edit: "Edit", read: "Read",
  web: "Web", ask: "Ask", wait: "Wait", tool: "Tool",
};
export function categoryMeta(cat: string): { label: string; icon: string } {
  const key = CATEGORY_LABELS[cat] ? cat : "tool";
  return { label: CATEGORY_LABELS[key], icon: key };
}
```

- [ ] **Step 4: Run test to verify it passes**

Run (in `app/`): `npm test -- render`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add app/src/render.ts app/src/render.test.ts
git commit -m "feat(render): payload category/peacock fields + glance-line synthesis"
```

---

## Task 5: Rebuild the alert DOM (frontend)

**Files:**
- Modify: `app/src/render.ts` (the `renderBox` function + icon helper)
- Test: `app/src/render.test.ts`

**Interfaces:**
- Consumes: `glanceLine`, `categoryMeta` (Task 4); CSS classes/attrs from Task 6.
- Produces DOM contract: root `.ma-box` carries `data-category="<cat>"`; when dangerous it also has class `ma-danger`. Structure: `.ma-band` (contains `.ma-project` + `.ma-chip` with `.ma-chip-icon` + label), `.ma-glance` (the glance line), optional `.ma-detail` (mono), optional `.ma-reasons` (danger ⚠), `.ma-actions` (Approve `.ma-btn-allow` then Deny `.ma-btn-deny`, OR a single OK/ask button). The Peacock color is set as inline `--peacock` on `.ma-box` when present. **Approve stays first; never swapped.**

- [ ] **Step 1: Write the failing tests**

Replace the existing `renderBox` describe-block assertions in `app/src/render.test.ts` with updated structure (keep the behavior tests for clicks/ask). Add/modify:

```ts
it("renders a header band with project and a category chip", () => {
  const el = renderBox({ ...base, category: "git", peacockColor: "#2aa889",
    summary: "Push to origin/main", detail: "git push origin main" }, () => {});
  expect(el.dataset.category).toBe("git");
  expect(el.querySelector(".ma-band .ma-project")?.textContent).toContain("Mouse Alerts");
  expect(el.querySelector(".ma-chip")?.textContent).toContain("Git");
  expect(el.querySelector(".ma-glance")?.textContent).toBe("Push to origin/main");
  expect(el.querySelector(".ma-detail")?.textContent).toContain("git push origin main");
  expect(el.style.getPropertyValue("--peacock")).toBe("#2aa889");
});

it("keeps Approve before Deny and marks danger", () => {
  const el = renderBox({ ...base, category: "run", dangerous: true,
    detail: "rm -rf build", reasons: ["Destructive file operation"] }, () => {});
  expect(el.classList.contains("ma-danger")).toBe(true);
  expect(el.querySelector(".ma-reasons")?.textContent).toContain("Destructive");
  const btns = [...el.querySelectorAll(".ma-actions .ma-btn")];
  expect((btns[0] as HTMLElement).dataset.action).toBe("allow");
  expect((btns[1] as HTMLElement).dataset.action).toBe("deny");
  expect((el.querySelector('[data-action="allow"]') as HTMLButtonElement).disabled).toBe(true);
});
```

Update the two old assertions that referenced `.ma-summary` for the approval/danger cases to use `.ma-glance` (the question/notification tests already match if they read `.ma-glance`). Keep the close-button, question, notification, and click tests, switching any `.ma-summary` lookups to `.ma-glance`.

- [ ] **Step 2: Run test to verify it fails**

Run (in `app/`): `npm test -- render`
Expected: FAIL — `.ma-band` / `.ma-glance` not found.

- [ ] **Step 3: Implement**

Rewrite `renderBox` and add an icon helper in `app/src/render.ts`. Replace the whole `renderBox` function and the `button`/`actions` helpers with:

```ts
import { glanceLine, categoryMeta } from "./render"; // (already in this file; no import needed)

const ICONS: Record<string, string> = {
  git: '<line x1="6" y1="3" x2="6" y2="15"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/>',
  run: '<polyline points="5 7 10 12 5 17"/><line x1="13" y1="17" x2="19" y2="17"/>',
  edit: '<path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"/>',
  read: '<path d="M4 4h11l5 5v11a0 0 0 0 1 0 0H4z"/><polyline points="14 4 14 9 19 9"/>',
  web: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a15 15 0 0 1 0 18M12 3a15 15 0 0 0 0 18"/>',
  ask: '<path d="M9.1 9a3 3 0 1 1 4.5 2.6c-.9.5-1.6 1.2-1.6 2.4"/><line x1="12" y1="18" x2="12" y2="18.01"/>',
  wait: '<path d="M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9"/><path d="M13.7 21a2 2 0 0 1-3.4 0"/>',
  tool: '<circle cx="12" cy="12" r="3"/>',
};

function svgIcon(key: string): string {
  const body = ICONS[key] ?? ICONS.tool;
  return `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">${body}</svg>`;
}

export function renderBox(p: Payload, onDecision: (d: "allow" | "deny" | "ask") => void): HTMLElement {
  const cat = p.category || (p.kind === "notification" ? "wait" : p.kind === "question" ? "ask" : "run");
  const box = document.createElement("div");
  box.className = "ma-box" + (p.dangerous ? " ma-danger" : "");
  box.dataset.category = cat;
  if (p.peacockColor) box.style.setProperty("--peacock", p.peacockColor);

  // Close (safety hatch) — defers to terminal.
  const close = document.createElement("button");
  close.className = "ma-close"; close.dataset.action = "ask";
  close.textContent = "×"; close.setAttribute("aria-label", "Close");
  close.addEventListener("click", () => onDecision("ask"));
  box.appendChild(close);

  // Header band: project + category chip.
  const meta = categoryMeta(cat);
  const band = document.createElement("div");
  band.className = "ma-band";
  const project = document.createElement("div");
  project.className = "ma-project";
  project.textContent = p.project;
  const chip = document.createElement("div");
  chip.className = "ma-chip";
  chip.innerHTML = `<span class="ma-chip-icon">${svgIcon(meta.icon)}</span>${meta.label}`;
  band.appendChild(project); band.appendChild(chip);
  box.appendChild(band);

  // Danger reason chip (above the glance line).
  if (p.dangerous && p.reasons.length) {
    const why = document.createElement("div");
    why.className = "ma-reasons";
    why.textContent = "⚠ " + p.reasons.join(", ");
    box.appendChild(why);
  }

  // Glance line.
  const glance = document.createElement("div");
  glance.className = "ma-glance";
  glance.textContent = glanceLine(p);
  box.appendChild(glance);

  // Detail block: command / path / options (skip for bare notification).
  if (p.detail) {
    const detail = document.createElement("pre");
    detail.className = "ma-detail";
    detail.textContent = p.detail;
    box.appendChild(detail);
  }

  // Actions. Notification + question get a single OK that defers ("ask").
  if (p.kind === "notification" || p.kind === "question") {
    const ok = button("ask", "OK");
    ok.addEventListener("click", () => onDecision("ask"));
    box.appendChild(actions([ok]));
    return box;
  }

  const approve = button("allow", "Approve");
  const deny = button("deny", "Deny");
  if (p.dangerous) {
    approve.disabled = true;
    setTimeout(() => { approve.disabled = false; }, 1000);
  }
  approve.addEventListener("click", () => onDecision("allow"));
  deny.addEventListener("click", () => onDecision("deny"));
  box.appendChild(actions([approve, deny])); // Approve always first.
  return box;
}

function button(action: string, label: string): HTMLButtonElement {
  const b = document.createElement("button");
  b.dataset.action = action; b.textContent = label;
  b.className = "ma-btn ma-btn-" + action;
  return b;
}

function actions(children: HTMLElement[]): HTMLElement {
  const row = document.createElement("div");
  row.className = "ma-actions";
  children.forEach((c) => row.appendChild(c));
  return row;
}
```

Remove the now-unused `import { glanceLine, categoryMeta } from "./render";` line — those are defined in the same file (Task 4), so no self-import is needed. Delete the old `.ma-summary`-based body.

- [ ] **Step 4: Run tests + typecheck**

Run (in `app/`): `npm test -- render` then `npx tsc --noEmit`
Expected: PASS; no type errors.

- [ ] **Step 5: Commit**

```bash
git add app/src/render.ts app/src/render.test.ts
git commit -m "feat(render): header band, glance line, category chip, danger reason chip"
```

---

## Task 6: Rewrite the stylesheet (default theme, structure, motion)

**Files:**
- Modify: `app/src/theme.css` (full rewrite)
- Test: `app/src/theme.test.ts`

**Interfaces:**
- Consumes: DOM contract from Task 5 (`.ma-box[data-category]`, `.ma-band`, `.ma-project`, `.ma-chip`, `.ma-glance`, `.ma-detail`, `.ma-reasons`, `.ma-actions`, `.ma-btn-*`, inline `--peacock`).
- Produces CSS contracts asserted by `theme.test.ts` (Step 1).

- [ ] **Step 1: Write the failing CSS-contract tests**

Replace `app/src/theme.test.ts` body with:

```ts
import { describe, it, expect } from "vitest";
import { readFileSync } from "node:fs";
import { join } from "node:path";
const css = readFileSync(join(__dirname, "theme.css"), "utf8");

describe("theme.css category palette", () => {
  it("defines --cat per data-category for every category", () => {
    for (const c of ["git","run","edit","read","web","ask","wait","tool"]) {
      expect(css).toMatch(new RegExp(`\\[data-category="${c}"\\][^{]*\\{[^}]*--cat`));
    }
  });
});

describe("theme.css structure + legibility", () => {
  it("has a header band and a large glance line", () => {
    expect(css).toMatch(/\.ma-band\s*\{/);
    expect(css).toMatch(/\.ma-glance\s*\{[^}]*font-size:[^;]*2[0-9]px/); // >= 20px (calc form)
  });
  it("buttons are tall enough to tap", () => {
    expect(css).toMatch(/\.ma-btn\s*\{[^}]*min-height:\s*4[4-9]px|\.ma-btn\s*\{[^}]*padding:\s*1[3-9]px/);
  });
  it("tints the band with the peacock color", () => {
    expect(css).toMatch(/\.ma-band[^{]*\{[^}]*--peacock|var\(--peacock/);
  });
});

describe("theme.css motion", () => {
  it("registers the angle property and a conic-gradient edge ring", () => {
    expect(css).toMatch(/@property\s+--ma-angle/);
    expect(css).toMatch(/conic-gradient/);
  });
  it("pulses non-danger and runs a danger beacon", () => {
    expect(css).toMatch(/@keyframes\s+ma-pulse/);
    expect(css).toMatch(/@keyframes\s+ma-rotate/);
    expect(css).toMatch(/\.ma-danger/);
  });
  it("disables motion under reduced-motion", () => {
    expect(css).toMatch(/@media\s*\(prefers-reduced-motion:\s*reduce\)/);
  });
});
```

- [ ] **Step 2: Run test to verify it fails**

Run (in `app/`): `npm test -- theme`
Expected: FAIL — new selectors/keyframes not present.

- [ ] **Step 3: Implement — replace `app/src/theme.css` entirely**

```css
:root {
  --ma-bg: #1e1e2e; --ma-fg: #e6e6f0; --ma-radius: 12px;
  --ma-font: "Segoe UI", system-ui, sans-serif;
  --ma-mono: "Cascadia Code", ui-monospace, monospace;
  --ma-neutral-bg: #585b70; --ma-neutral-fg: #e6e6f0;
  --ma-danger: #f38ba8; --ma-danger-2: #fab387;
  --ma-border-w: 2.5px;
  --ma-text-scale: 1;            /* settings window will drive this later */
  --peacock: #585b70;           /* default band tint; overridden inline per project */
}
@property --ma-angle { syntax: "<angle>"; inherits: false; initial-value: 0deg; }

html, body { margin: 0; background: transparent; overflow: hidden; font-family: var(--ma-font); }
/* Stage margin: keep 16px in sync with STAGE in layout.ts and the box width in tauri.conf.json. */
body { padding: 16px; box-sizing: border-box; }

/* ---- category palette (themeable: future themes re-declare these blocks) ---- */
.ma-box[data-category="git"]  { --cat: #fab387; }
.ma-box[data-category="run"]  { --cat: #74c7ec; }
.ma-box[data-category="edit"] { --cat: #cba6f7; }
.ma-box[data-category="read"] { --cat: #89dceb; }
.ma-box[data-category="web"]  { --cat: #94e2d5; }
.ma-box[data-category="ask"]  { --cat: #89b4fa; }
.ma-box[data-category="wait"] { --cat: #a6e3a1; }
.ma-box[data-category="tool"] { --cat: #9399b2; }

.ma-box {
  position: relative; background: var(--ma-bg); color: var(--ma-fg);
  border: var(--ma-border-w) solid var(--cat); border-radius: var(--ma-radius);
  box-shadow: 0 6px 24px rgba(0,0,0,.45); user-select: none; overflow: hidden;
  transform-origin: center;
  animation: ma-pop 320ms cubic-bezier(.22,1.2,.36,1) both, ma-pulse 1.9s ease-in-out infinite;
}
@keyframes ma-pop {
  0%   { opacity: 0; transform: scale(.85) translateY(8px); }
  70%  { opacity: 1; transform: scale(1.04) translateY(0); }
  100% { opacity: 1; transform: scale(1) translateY(0); }
}
/* strong pulse on every alert (glow breathes in the category color) */
@keyframes ma-pulse {
  0%,100% { box-shadow: 0 0 8px  color-mix(in srgb, var(--cat) 40%, transparent), 0 6px 22px rgba(0,0,0,.45); }
  50%     { box-shadow: 0 0 32px color-mix(in srgb, var(--cat) 95%, transparent), 0 6px 22px rgba(0,0,0,.45); }
}

/* ---- header band: project (peacock) + category chip ---- */
.ma-band {
  display: flex; align-items: center; gap: 9px; padding: 10px 13px;
  background: color-mix(in srgb, var(--peacock) 18%, transparent);
  border-bottom: 1px solid color-mix(in srgb, var(--peacock) 35%, transparent);
}
.ma-project {
  font-size: calc(16px * var(--ma-text-scale)); font-weight: 700;
  color: color-mix(in srgb, var(--peacock) 70%, var(--ma-fg));
  white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
}
.ma-chip {
  margin-left: auto; flex: none; display: flex; align-items: center; gap: 6px;
  font-size: calc(11px * var(--ma-text-scale)); font-weight: 700; letter-spacing: .5px;
  text-transform: uppercase; color: var(--cat);
  background: color-mix(in srgb, var(--cat) 18%, transparent);
  padding: 4px 9px; border-radius: 20px;
}
.ma-chip-icon { display: inline-flex; }
.ma-chip-icon svg { width: 14px; height: 14px; }

/* ---- body ---- */
.ma-glance {
  font-size: calc(24px * var(--ma-text-scale)); line-height: 1.15; font-weight: 700;
  margin: 11px 14px 8px;
}
.ma-detail {
  font-family: var(--ma-mono); font-size: calc(13px * var(--ma-text-scale));
  background: rgba(0,0,0,.3); padding: 7px 9px; border-radius: 6px;
  margin: 0 14px; white-space: pre-wrap; overflow-wrap: anywhere;
  max-height: 200px; overflow-y: auto;
}
.ma-reasons {
  display: flex; gap: 6px; align-items: center; margin: 10px 14px 0;
  font-size: calc(12px * var(--ma-text-scale)); font-weight: 700; color: var(--ma-danger);
  background: color-mix(in srgb, var(--ma-danger) 16%, transparent);
  padding: 5px 9px; border-radius: 7px;
}
.ma-close {
  position: absolute; top: 6px; right: 9px; width: 18px; height: 18px; padding: 0;
  line-height: 16px; border: 0; border-radius: 50%; background: transparent;
  color: var(--ma-fg); opacity: .45; font-size: 15px; cursor: pointer; z-index: 3;
}
.ma-close:hover { opacity: 1; }

/* ---- actions: Approve (left) always first, big tap targets ---- */
.ma-actions { display: flex; gap: 9px; margin: 11px 14px 13px; }
.ma-btn {
  flex: 1; border: 0; border-radius: 9px; padding: 13px; min-height: 44px;
  font-size: calc(16px * var(--ma-text-scale)); font-weight: 600; cursor: pointer;
  color: var(--ma-fg);
}
.ma-btn-allow { background: var(--cat); color: #11111b; }
.ma-btn-deny, .ma-btn-ask { background: var(--ma-neutral-bg); color: var(--ma-neutral-fg); }
.ma-btn:hover:not(:disabled) { filter: brightness(1.12); }
.ma-btn:active:not(:disabled) { transform: translateY(1px); }
.ma-btn:disabled { opacity: .4; cursor: default; filter: none; transform: none; }

/* ---- danger: rotating red/amber alarm beacon (edge ring only) + armed Approve ---- */
.ma-box.ma-danger { border-color: var(--ma-danger); animation: ma-pop 320ms cubic-bezier(.22,1.2,.36,1) both, ma-pulse-danger 1.15s ease-in-out infinite; }
.ma-box.ma-danger::before {
  content: ""; position: absolute; z-index: -1; inset: calc(var(--ma-border-w) * -1);
  border-radius: calc(var(--ma-radius) + var(--ma-border-w));
  background: conic-gradient(from var(--ma-angle), var(--ma-danger), var(--ma-danger-2), var(--ma-danger), var(--ma-danger-2), var(--ma-danger));
  filter: drop-shadow(0 0 9px color-mix(in srgb, var(--ma-danger) 70%, transparent));
  animation: ma-rotate 1.15s linear infinite;
}
@keyframes ma-rotate { to { --ma-angle: 360deg; } }
@keyframes ma-pulse-danger {
  0%,100% { box-shadow: 0 0 12px color-mix(in srgb, var(--ma-danger) 55%, transparent), 0 6px 22px rgba(0,0,0,.45); }
  50%     { box-shadow: 0 0 30px color-mix(in srgb, var(--ma-danger) 95%, transparent), 0 6px 22px rgba(0,0,0,.45); }
}
/* On danger, Approve is the deliberate armed action: dim red outline (positions unchanged). */
.ma-box.ma-danger .ma-btn-allow {
  background: transparent; color: var(--ma-danger);
  border: 2px solid var(--ma-danger); opacity: .55;
}
.ma-box.ma-danger .ma-btn-allow:disabled { opacity: .35; }

/* ---- reduced motion: no pulse / spin, static glow only ---- */
@media (prefers-reduced-motion: reduce) {
  .ma-box { animation: ma-fade 160ms ease-out both; box-shadow: 0 0 14px color-mix(in srgb, var(--cat) 55%, transparent), 0 6px 22px rgba(0,0,0,.45); }
  .ma-box.ma-danger { animation: ma-fade 160ms ease-out both; box-shadow: 0 0 16px color-mix(in srgb, var(--ma-danger) 70%, transparent), 0 6px 22px rgba(0,0,0,.45); }
  .ma-box.ma-danger::before { animation: none; }
  @keyframes ma-fade { from { opacity: 0; } to { opacity: 1; } }
}
```

- [ ] **Step 4: Run tests to verify they pass**

Run (in `app/`): `npm test -- theme` then `npm test` (full suite)
Expected: PASS (theme + render + layout).

- [ ] **Step 5: Commit**

```bash
git add app/src/theme.css app/src/theme.test.ts
git commit -m "feat(theme): glanceable default theme — band, glance line, category palette, alarm beacon"
```

---

## Task 7: Verify window sizing with the taller layout

**Files:**
- Modify (if needed): `app/src/layout.ts`
- Test: `app/src/layout.test.ts`

**Interfaces:**
- Consumes: `windowSizeForBox(boxHeight)` from `layout.ts`; `main.ts` measures `.ma-box` height and finds the primary button (`.ma-btn-allow` ?? `.ma-btn`) for the cursor anchor.

The new layout is taller but the measurement path in `main.ts` (measure `getBoundingClientRect().height`, then `windowSizeForBox`) is height-driven and needs no change. This task confirms the contract with a test and verifies the primary-button selector still resolves.

- [ ] **Step 1: Add a guard test**

Add to `app/src/layout.test.ts`:

```ts
import { windowSizeForBox, BOX_WIDTH, STAGE } from "./layout";
it("window width is the fixed box width plus both stage margins", () => {
  expect(windowSizeForBox(300).width).toBe(BOX_WIDTH + 2 * STAGE);
  expect(windowSizeForBox(300).height).toBe(300 + 2 * STAGE);
});
```

- [ ] **Step 2: Run test**

Run (in `app/`): `npm test -- layout`
Expected: PASS (no `layout.ts` change required — this confirms the contract held through the redesign).

- [ ] **Step 3: Confirm the anchor selector in `main.ts`**

Verify `app/src/main.ts` still selects `.ma-btn-allow` (Approve) first, falling back to `.ma-btn`. Both classes exist in the new DOM (Task 5), so no change is needed. If the selector text differs, leave it — it already reads `.ma-btn-allow ?? .ma-btn`.

- [ ] **Step 4: Full suite + typecheck**

Run (in `app/`): `npm test` then `npx tsc --noEmit`; and `cargo test` at repo root.
Expected: all PASS.

- [ ] **Step 5: Commit (only if layout.ts changed; otherwise commit the test)**

```bash
git add app/src/layout.test.ts
git commit -m "test(layout): guard window sizing contract through the redesign"
```

---

## Manual verification (after all tasks)

Build and run the app (`cd app && npm run tauri dev` or the project's run path), then trigger the tray **Test box** and exercise real hooks:

- [ ] A normal Bash approval shows: project band (Peacock-tinted if the project has `.vscode/settings.json`), a "Run"/"Git" chip with icon, a big glance line, the command in the mono block, Approve+Deny ≥44px, a clearly visible pulse.
- [ ] A `git push` shows the **Git** chip (peach) + branch icon; `npm test` shows **Run** (sapphire) + terminal icon.
- [ ] A destructive command (`rm -rf build`) shows the **rotating red/amber beacon at the edge only** (interior solid), the ⚠ reason chip, Approve dim/outlined and disabled for ~1s, Approve still on the **left**.
- [ ] A question and a "Claude is waiting" notification each render with a single OK that defers to the terminal.
- [ ] Toggle OS "reduce motion" → pulse and spin stop, a static glow remains.
- [ ] Single-monitor: a long command scrolls inside `.ma-detail`; the box stays fully on-screen with buttons visible.

---

## Self-review notes (done during planning)

- **Spec coverage:** §3.1 hierarchy → Tasks 5–6; §3.2 legibility floors → Task 6 (sizes/contrast) + tests; §3.3 glance line → Task 4; §3.4 categories → Tasks 1, 4, 6; §3.5 Peacock → Tasks 2, 3, 6; §3.6 danger → Tasks 5, 6; §3.7 motion + reduced-motion → Task 6; §3.8 edge-ring → Task 6 (`::before inset`, opaque box). Risky-git danger already lives in `classify` git patterns (existing tests) — no new task needed; the Git *category* is Task 1.
- **Out of scope here (later plans):** alternate themes (1B), settings window + text-scale UI + theme picker (Plan 2). `--ma-text-scale` is wired in CSS now so Plan 2 only drives the value.
- **Type consistency:** payload field `peacockColor` (camelCase) is identical in `presenter.rs` json and the TS `Payload`. Category strings (`git/run/edit/read/web/ask/wait/tool`) match between `Category::as_str`, `categoryMeta`, and the CSS `[data-category]` blocks.
```
