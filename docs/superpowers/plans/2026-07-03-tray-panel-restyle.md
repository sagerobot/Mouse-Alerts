# Tray Panel Restyle (Neon Cards + Sub-Page Navigation) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Restyle the tray settings panel to the approved dark-neon mockup — status pill header, glowing Alerts hero card, per-control cards with colored SVG icons, custom Game Mode power switch, and five consolidated sections behind iOS-style sub-page navigation replacing the accordion drawers.

**Architecture:** `buildPanel()` (pure builder, `app/src/settings-ui.ts`) pre-renders the home view plus all five section pages into one `.sp-views` container; a tiny pure-DOM module (`app/src/panel-nav.ts`) slides pages in/out by toggling `data-view`/`.sp-active`. `settings.ts`'s one-pass generic `data-setting` binding and the four dynamic mounts (QR editor, AI card, updates, hook) are unchanged — everything is in the DOM at startup. CSS carries the neon skin via new `--sp-*` tokens in `theme.css`; existing themes keep overriding tokens.

**Tech Stack:** Vanilla TypeScript + CSS (no framework), Vitest (jsdom), Tauri v2 config. No Rust changes except none — only `tauri.conf.json` window size.

**Spec:** `docs/superpowers/specs/2026-07-03-tray-panel-restyle-design.md` (approved). Work on branch `feat/tray-panel-restyle` (already created; spec committed).

## Global Constraints

- Windows-only repo; default shell is PowerShell. All frontend commands run from `app/`.
- Frontend test/typecheck commands: `npx vitest run`, `npx tsc --noEmit` (from `app/`).
- NEVER rebuild the daemon with plain cargo; the real build is `npx tauri build --no-bundle` from `app/` (stop the running daemon first: `Get-Process app | Stop-Process -Force`). Manual verification during development uses `npx tauri dev`.
- No new config keys; no changes to `config.toml`, `classify::Config`, or any Rust file.
- Existing selectors that MUST keep working (Rust/other modules depend on the events, `settings.ts` on the mounts): `[data-qr-mount]`, `[data-ai-mount]`, `[data-updates-mount]`, `[data-hook-mount]`, `[data-setting]`/`[data-type]` control attributes, `[data-action]` action names (`pause`, `test`, `quit`, `open_config`, `preview_chime`, `update_*`, `setup_hook`, `remove_hook`), `.sp-status` (status text target), theme swatch structure (`.sp-swatches`/`.sp-swatch[data-value]`).
- Page ids (used in `data-page`, `data-nav`, `data-view`): `appearance`, `sound`, `focus`, `quick-replies`, `general`. Home is `home`.
- Commit after every task (small commits, `feat:`/`refactor:`/`chore:` prefixes) on `feat/tray-panel-restyle`.

---

### Task 1: `panel-nav.ts` — pure navigation module

**Files:**
- Create: `app/src/panel-nav.ts`
- Test: `app/src/panel-nav.test.ts`

**Interfaces:**
- Consumes: nothing (pure DOM; works on any element that has `.sp-view[data-page]` children).
- Produces: `navigateTo(panel: HTMLElement, page: string): void` and `goBack(panel: HTMLElement): void`. Contract: `panel.dataset.view` names the active view; exactly the active non-home view carries class `sp-active`; unknown page ids are a no-op; `goBack` = `navigateTo(panel, "home")`. Task 2's builder must emit `.sp-view[data-page]` sections and root `data-view="home"`; Task 3 wires clicks to these functions.

- [ ] **Step 1: Write the failing test**

Create `app/src/panel-nav.test.ts`:

```ts
import { describe, it, expect } from "vitest";
import { navigateTo, goBack } from "./panel-nav";

function fakePanel(): HTMLElement {
  const p = document.createElement("div");
  p.dataset.view = "home";
  p.innerHTML =
    `<div class="sp-views">` +
    `<section class="sp-view" data-page="home"></section>` +
    `<section class="sp-view" data-page="focus"></section>` +
    `<section class="sp-view" data-page="general"></section>` +
    `</div>`;
  return p;
}

describe("panel navigation", () => {
  it("navigateTo activates the target page and records it on the root", () => {
    const p = fakePanel();
    navigateTo(p, "focus");
    expect(p.dataset.view).toBe("focus");
    expect(p.querySelector('.sp-view[data-page="focus"]')!.classList.contains("sp-active")).toBe(true);
    expect(p.querySelector('.sp-view[data-page="general"]')!.classList.contains("sp-active")).toBe(false);
  });

  it("switching pages deactivates the previous one", () => {
    const p = fakePanel();
    navigateTo(p, "focus");
    navigateTo(p, "general");
    expect(p.dataset.view).toBe("general");
    expect(p.querySelector('.sp-view[data-page="focus"]')!.classList.contains("sp-active")).toBe(false);
    expect(p.querySelector('.sp-view[data-page="general"]')!.classList.contains("sp-active")).toBe(true);
  });

  it("ignores unknown pages", () => {
    const p = fakePanel();
    navigateTo(p, "nope");
    expect(p.dataset.view).toBe("home");
    expect(p.querySelectorAll(".sp-active").length).toBe(0);
  });

  it("goBack returns to home and clears sp-active (home never gets it)", () => {
    const p = fakePanel();
    navigateTo(p, "focus");
    goBack(p);
    expect(p.dataset.view).toBe("home");
    expect(p.querySelectorAll(".sp-active").length).toBe(0);
  });
});
```

- [ ] **Step 2: Run test to verify it fails**

Run (from `app/`): `npx vitest run src/panel-nav.test.ts`
Expected: FAIL — `Cannot find module './panel-nav'` (or equivalent resolve error).

- [ ] **Step 3: Write minimal implementation**

Create `app/src/panel-nav.ts`:

```ts
// Sub-page navigation for the settings panel. The panel root carries data-view
// ("home" or a page id); the matching .sp-view[data-page] gets .sp-active and CSS
// slides it in over home (home is the base layer and never gets .sp-active).
// Pure DOM — no Tauri imports — so it is unit-testable; settings.ts wires events.
export function navigateTo(panel: HTMLElement, page: string): void {
  if (!panel.querySelector(`.sp-view[data-page="${page}"]`)) return;
  panel.dataset.view = page;
  panel.querySelectorAll<HTMLElement>(".sp-view").forEach((v) => {
    v.classList.toggle("sp-active", v.dataset.page === page && page !== "home");
  });
}

export function goBack(panel: HTMLElement): void {
  navigateTo(panel, "home");
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `npx vitest run src/panel-nav.test.ts`
Expected: PASS (4 tests).

- [ ] **Step 5: Commit**

```bash
git add app/src/panel-nav.ts app/src/panel-nav.test.ts
git commit -m "feat(panel): pure sub-page navigation module"
```

---

### Task 2: Rewrite the panel builder — home view, five pages, icons

**Files:**
- Modify: `app/src/settings-ui.ts` (full rewrite of the DRAWERS/buildPanel region; TIPS/THEMES/helpers kept)
- Test: `app/src/settings-ui.test.ts` (full rewrite)

**Interfaces:**
- Consumes: nothing new.
- Produces (Task 3 and CSS depend on these exact names):
  - `buildPanel(): HTMLElement` — root `.sp-panel` with `data-view="home"`, containing `.sp-tail`, `.sp-head` (with `.sp-pill` > `.sp-dot` + `.sp-status`), and `.sp-views` holding six `.sp-view[data-page]` sections (`home` + the five page ids).
  - Home view contains: `.sp-hero[data-action="pause"]` (with `.sp-hero-title`, `.sp-hero-sub`, `.sp-master-tog`), four `.sp-card`s (Sound toggle, Volume slider + `.sp-vol-val`, Hide in VS Code, Game Mode with `.sp-gm-switch` which is ALSO `.sp-toggle[data-setting="game_mode"]`), `.sp-nav` with five `.sp-nav-row[data-nav="<page-id>"]` buttons, and `.sp-quit[data-action="quit"]`.
  - Every non-home page starts with `.sp-page-head` containing `.sp-back[data-nav-back]`.
  - `setGameModeLock`, `setSpotifyLock` unchanged signatures; `setSoundLock` now dims the volume `.sp-card` (looks up `closest(".sp-card, .sp-row")`).

- [ ] **Step 1: Rewrite the test file (failing tests)**

Replace the entire contents of `app/src/settings-ui.test.ts` with:

```ts
import { describe, it, expect } from "vitest";
import { buildPanel, setGameModeLock, setSpotifyLock, setSoundLock } from "./settings-ui";

const PAGE_IDS = ["appearance", "sound", "focus", "quick-replies", "general"];

const pageByid = (panel: HTMLElement, id: string) =>
  panel.querySelector<HTMLElement>(`.sp-view[data-page="${id}"]`);

describe("buildPanel structure", () => {
  it("starts on home with a header status pill", () => {
    const el = buildPanel();
    expect(el.dataset.view).toBe("home");
    expect(el.querySelector(".sp-head .sp-pill .sp-dot")).toBeTruthy();
    expect(el.querySelector(".sp-head .sp-pill .sp-status")).toBeTruthy();
  });

  it("renders home plus the five section pages, each page with a back button", () => {
    const el = buildPanel();
    expect(pageByid(el, "home")).toBeTruthy();
    for (const id of PAGE_IDS) {
      const page = pageByid(el, id);
      expect(page, id).toBeTruthy();
      expect(page!.querySelector(".sp-back[data-nav-back]"), id).toBeTruthy();
    }
    expect(el.querySelectorAll(".sp-view").length).toBe(6);
  });

  it("has a nav row for every page, with an icon", () => {
    const el = buildPanel();
    for (const id of PAGE_IDS) {
      const row = el.querySelector(`.sp-nav-row[data-nav="${id}"]`);
      expect(row, id).toBeTruthy();
      expect(row!.querySelector(".sp-ico svg"), id).toBeTruthy();
    }
  });

  it("home has the hero, the four control cards, and the quit button", () => {
    const el = buildPanel();
    const home = pageByid(el, "home")!;
    expect(home.querySelector('.sp-hero[data-action="pause"] .sp-master-tog')).toBeTruthy();
    expect(home.querySelector(".sp-hero .sp-hero-sub")).toBeTruthy();
    expect(home.querySelector('.sp-card .sp-toggle[data-setting="sound_enabled"]')).toBeTruthy();
    expect(home.querySelector('.sp-card .sp-slider[data-setting="sound_volume"]')).toBeTruthy();
    expect(home.querySelector(".sp-card .sp-vol-val")).toBeTruthy();
    expect(home.querySelector('.sp-card .sp-toggle[data-setting="suppress_in_vscode"]')).toBeTruthy();
    expect(home.querySelector('.sp-quit[data-action="quit"]')).toBeTruthy();
  });

  it("game mode is a styled power switch on home that still binds as a toggle", () => {
    const el = buildPanel();
    const gm = pageByid(el, "home")!.querySelector<HTMLElement>(".sp-gm-switch");
    expect(gm).toBeTruthy();
    expect(gm!.classList.contains("sp-toggle")).toBe(true);
    expect(gm!.dataset.setting).toBe("game_mode");
    expect(gm!.dataset.type).toBe("toggle");
    expect(gm!.getAttribute("role")).toBe("switch");
  });

  it("renders every bound control exactly once", () => {
    const el = buildPanel();
    const keys = [
      "sound_enabled", "sound_volume", "suppress_in_vscode", "game_mode",
      "text_scale", "reduce_motion", "theme_faithful",
      "sound_chime", "sound_only_when_away",
      "suppress_on_background_tasks", "pause_on_alert", "exit_fullscreen_on_alert",
      "keep_spotify_playing", "answer_from_box",
      "qr_enabled", "qr_button", "launch_at_login",
    ];
    for (const key of keys) {
      expect(el.querySelectorAll(`[data-setting="${key}"]`).length, key).toBe(1);
    }
    expect(el.querySelectorAll('.sp-swatches[data-setting="theme"]').length).toBe(1);
    expect(el.querySelectorAll(".sp-swatch").length).toBe(7);
  });

  it("keeps plain-language hover tooltips", () => {
    const el = buildPanel();
    const infos = [...el.querySelectorAll<HTMLElement>(".sp-info[title]")];
    expect(infos.length).toBeGreaterThanOrEqual(6);
    expect(infos.every((i) => (i.getAttribute("title")?.length ?? 0) > 20)).toBe(true);
  });
});

describe("page contents", () => {
  it("Appearance: swatches, test alert, text size, motion, faithful colors", () => {
    const page = pageByid(buildPanel(), "appearance")!;
    expect(page.querySelector('.sp-swatches[data-setting="theme"]')).toBeTruthy();
    expect(page.querySelector('.sp-action[data-action="test"]')).toBeTruthy();
    expect(page.querySelector('[data-setting="text_scale"]')).toBeTruthy();
    expect(page.querySelector('[data-setting="reduce_motion"]')).toBeTruthy();
    expect(page.querySelector('[data-setting="theme_faithful"]')).toBeTruthy();
  });

  it("Sound page: chime select, preview, only-when-away (enable+volume live on home)", () => {
    const page = pageByid(buildPanel(), "sound")!;
    expect(page.querySelector('.sp-select[data-setting="sound_chime"]')).toBeTruthy();
    expect(page.querySelector('[data-action="preview_chime"]')).toBeTruthy();
    expect(page.querySelector('[data-setting="sound_only_when_away"]')).toBeTruthy();
    expect(page.querySelector('[data-setting="sound_enabled"]')).toBeNull();
    expect(page.querySelector('[data-setting="sound_volume"]')).toBeNull();
  });

  it("Focus page merges Attention + Media toggles", () => {
    const page = pageByid(buildPanel(), "focus")!;
    for (const key of ["suppress_on_background_tasks", "pause_on_alert",
      "exit_fullscreen_on_alert", "keep_spotify_playing", "answer_from_box"]) {
      expect(page.querySelector(`.sp-toggle[data-setting="${key}"]`), key).toBeTruthy();
    }
  });

  it("Quick Replies page: enable, trigger select, editor + AI mounts", () => {
    const page = pageByid(buildPanel(), "quick-replies")!;
    expect(page.querySelector('.sp-toggle[data-setting="qr_enabled"]')).toBeTruthy();
    expect(page.querySelector('.sp-select[data-setting="qr_button"]')).toBeTruthy();
    expect(page.querySelector("[data-qr-mount]")).toBeTruthy();
    expect(page.querySelector("[data-ai-mount]")).toBeTruthy();
  });

  it("General page: hook mount, launch at login, updates mount, config editor", () => {
    const page = pageByid(buildPanel(), "general")!;
    expect(page.querySelector("[data-hook-mount]")).toBeTruthy();
    expect(page.querySelector('[data-setting="launch_at_login"]')).toBeTruthy();
    expect(page.querySelector("[data-updates-mount]")).toBeTruthy();
    expect(page.querySelector('.sp-action[data-action="open_config"]')).toBeTruthy();
  });
});

describe("lock helpers on the new DOM", () => {
  it("setGameModeLock disables the two media toggles (now on the Focus page)", () => {
    const el = buildPanel();
    setGameModeLock(el, true);
    for (const key of ["pause_on_alert", "exit_fullscreen_on_alert"]) {
      expect(el.querySelector<HTMLElement>(`.sp-toggle[data-setting="${key}"]`)!.hasAttribute("disabled")).toBe(true);
    }
    setGameModeLock(el, false);
    for (const key of ["pause_on_alert", "exit_fullscreen_on_alert"]) {
      expect(el.querySelector<HTMLElement>(`.sp-toggle[data-setting="${key}"]`)!.hasAttribute("disabled")).toBe(false);
    }
  });

  it("setSpotifyLock disables/enables the keep-Spotify toggle", () => {
    const el = buildPanel();
    const sel = '.sp-toggle[data-setting="keep_spotify_playing"]';
    setSpotifyLock(el, true);
    expect(el.querySelector<HTMLElement>(sel)!.hasAttribute("disabled")).toBe(true);
    setSpotifyLock(el, false);
    expect(el.querySelector<HTMLElement>(sel)!.hasAttribute("disabled")).toBe(false);
  });

  it("setSoundLock dims the volume card", () => {
    const el = buildPanel();
    const sel = '.sp-slider[data-setting="sound_volume"]';
    setSoundLock(el, true);
    const slider = el.querySelector<HTMLElement>(sel)!;
    expect(slider.hasAttribute("disabled")).toBe(true);
    expect(slider.closest(".sp-card")!.classList.contains("sp-row-disabled")).toBe(true);
    setSoundLock(el, false);
    expect(el.querySelector<HTMLElement>(sel)!.hasAttribute("disabled")).toBe(false);
    expect(slider.closest(".sp-card")!.classList.contains("sp-row-disabled")).toBe(false);
  });
});
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `npx vitest run src/settings-ui.test.ts`
Expected: FAIL — old builder has no `.sp-view`, `.sp-pill`, `.sp-nav-row`, etc.

- [ ] **Step 3: Rewrite the builder**

In `app/src/settings-ui.ts`: KEEP the file header comment, `THEMES`, `THEME_LABEL`, `toggle()`, `info()`, `row()`, and the whole `TIPS` object exactly as they are. REPLACE everything from `const DRAWERS` down to the end of `buildPanel()` (keeping `setGameModeLock`/`setSpotifyLock` as-is and updating `setSoundLock`) with:

```ts
// ---- inline icons (24x24, currentColor) ----
const STROKE = `fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"`;
const ICONS: Record<string, string> = {
  bell: `<svg viewBox="0 0 24 24" ${STROKE}><path d="M6 8a6 6 0 0 1 12 0c0 7 3 8 3 8H3s3-1 3-8"/><path d="M10.3 21a1.9 1.9 0 0 0 3.4 0"/></svg>`,
  speaker: `<svg viewBox="0 0 24 24" ${STROKE}><polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/><path d="M18.5 5.5a9 9 0 0 1 0 13"/></svg>`,
  wave: `<svg viewBox="0 0 24 24" ${STROKE}><path d="M3 10v4"/><path d="M7 7v10"/><path d="M11 4v16"/><path d="M15 7v10"/><path d="M19 10v4"/></svg>`,
  vscode: `<svg viewBox="0 0 24 24" fill="currentColor" stroke="none"><path d="M17 3 8.2 10.8 4.2 7.7 2 8.8v6.4l2.2 1.1 4-3.1L17 21l5-2V5l-5-2zm0 4.9v8.2L11.1 12 17 7.9z"/></svg>`,
  gamepad: `<svg viewBox="0 0 24 24" ${STROKE}><path d="M6 11h4"/><path d="M8 9v4"/><circle cx="15.5" cy="10" r="1"/><circle cx="18" cy="13" r="1"/><path d="M17.3 6H6.7a4.7 4.7 0 0 0-4.6 5.6l.8 4.3A2.9 2.9 0 0 0 7.8 17.4L9.4 16h5.2l1.6 1.4a2.9 2.9 0 0 0 4.9-1.5l.8-4.3A4.7 4.7 0 0 0 17.3 6z"/></svg>`,
  palette: `<svg viewBox="0 0 24 24" ${STROKE}><path d="M12 3a9 9 0 1 0 0 18 2 2 0 0 0 2-2v-1a2 2 0 0 1 2-2h1a4 4 0 0 0 4-4c0-5-4-9-9-9z"/><circle cx="7.5" cy="11" r="1"/><circle cx="10.5" cy="7.5" r="1"/><circle cx="15" cy="8.5" r="1"/></svg>`,
  target: `<svg viewBox="0 0 24 24" ${STROKE}><circle cx="12" cy="12" r="7"/><path d="M12 2v4"/><path d="M12 18v4"/><path d="M2 12h4"/><path d="M18 12h4"/></svg>`,
  chat: `<svg viewBox="0 0 24 24" ${STROKE}><path d="M21 11.5a8.4 8.4 0 0 1-8.5 8.4 8.6 8.6 0 0 1-3.6-.8L3 21l1.9-5.9a8.4 8.4 0 1 1 16.1-3.6z"/></svg>`,
  gear: `<svg viewBox="0 0 24 24" ${STROKE}><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.9l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.9-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1-1.6 1.7 1.7 0 0 0-1.9.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.9 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.6-1 1.7 1.7 0 0 0-.3-1.9l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.9.3h.1a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5h.1a1.7 1.7 0 0 0 1.9-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.9v.1a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/></svg>`,
  power: `<svg viewBox="0 0 24 24" ${STROKE}><path d="M12 2v9"/><path d="M18.4 6.6a9 9 0 1 1-12.8 0"/></svg>`,
};
function ico(name: string, colorCls: string): string {
  return `<span class="sp-ico ${colorCls}">${ICONS[name]}</span>`;
}
function card(icon: string, colorCls: string, label: string, control: string, extraCls = "", tip?: string): string {
  return `<div class="sp-card${extraCls ? " " + extraCls : ""}">${ico(icon, colorCls)}<span class="sp-card-label">${label}${tip ? info(tip) : ""}</span>${control}</div>`;
}
function navRow(id: string, icon: string, colorCls: string, label: string): string {
  return `<button class="sp-nav-row" data-nav="${id}">${ico(icon, colorCls)}<span class="sp-nav-label">${label}</span><span class="sp-chevron">›</span></button>`;
}
function page(id: string, title: string, body: string): string {
  return `<section class="sp-view" data-page="${id}"><div class="sp-page-head"><button class="sp-back" data-nav-back aria-label="Back">‹</button><span class="sp-page-title">${title}</span></div><div class="sp-page-body">${body}</div></section>`;
}

// The five sections behind the nav rows (consolidated from the old seven drawers).
const PAGES: { id: string; title: string; icon: string; color: string; body: string }[] = [
  { id: "appearance", title: "Appearance", icon: "palette", color: "sp-c-media", body:
      `<div class="sp-row sp-row-col"><span class="sp-row-label">Theme${info(TIPS.theme)}</span>` +
      `<div class="sp-swatches" data-setting="theme" data-type="swatches">` +
      THEMES.map((t) => `<button class="sp-swatch" data-value="${t}" title="${THEME_LABEL[t]}"><span class="sp-swatch-prev sp-prev-${t}"></span><span class="sp-swatch-name">${THEME_LABEL[t]}</span></button>`).join("") +
      `</div></div>` +
      `<button class="sp-action" data-action="test" title="${TIPS.test}">▶ Preview a test alert</button>` +
      row("Text size", `<input type="range" class="sp-slider" data-setting="text_scale" data-type="slider" min="0.9" max="1.4" step="0.05">`, TIPS.textSize) +
      row("Reduce motion", toggle("reduce_motion"), TIPS.reduceMotion) +
      row("Theme-faithful colors", toggle("theme_faithful"), TIPS.faithful),
  },
  { id: "sound", title: "Sound", icon: "speaker", color: "sp-c-media", body:
      `<div class="sp-row"><span class="sp-row-label">Chime${info(TIPS.chime)}</span>` +
      `<select class="sp-select" data-setting="sound_chime" data-type="select">` +
      `<option value="chime">Chime</option><option value="soft">Soft</option><option value="ping">Ping</option><option value="marimba">Marimba</option>` +
      `</select></div>` +
      `<button class="sp-action" data-action="preview_chime">▶ Preview chime</button>` +
      row("Only play when I'm away", toggle("sound_only_when_away"), TIPS.onlyAway),
  },
  { id: "focus", title: "Focus", icon: "target", color: "sp-c-warn", body:
      row("Silence during background tasks", toggle("suppress_on_background_tasks"), TIPS.suppressBg) +
      row("Pause media on alert", toggle("pause_on_alert"), TIPS.pauseOnAlert) +
      row("Exit fullscreen on alert", toggle("exit_fullscreen_on_alert"), TIPS.exitFullscreenOnAlert) +
      row("Keep Spotify playing", toggle("keep_spotify_playing"), TIPS.keepSpotifyPlaying) +
      row("Answer questions from the box", toggle("answer_from_box"), TIPS.answerFromBox),
  },
  { id: "quick-replies", title: "Quick Replies", icon: "chat", color: "sp-c-ok", body:
      row("Enable quick replies", toggle("qr_enabled"), TIPS.quickReplies) +
      `<div class="sp-row"><span class="sp-row-label">Trigger button</span>` +
      `<select class="sp-select" data-setting="qr_button" data-type="select">` +
      `<option value="mb5">MB5 (front side)</option><option value="mb4">MB4 (back side)</option>` +
      `</select></div>` +
      `<div data-qr-mount></div>` +
      `<div class="sp-row sp-row-col"><span class="sp-row-label">AI-suggested replies${info(TIPS.aiSuggest)}</span><div data-ai-mount></div></div>`,
  },
  { id: "general", title: "General", icon: "gear", color: "sp-c-code", body:
      `<div class="sp-row sp-row-col"><span class="sp-row-label">Claude Code integration${info(TIPS.hookSetup)}</span><div data-hook-mount></div></div>` +
      row("Launch at login", toggle("launch_at_login"), TIPS.launch) +
      `<div class="sp-row sp-row-col"><span class="sp-row-label">Updates${info(TIPS.updates)}</span><div data-updates-mount></div></div>` +
      row("Advanced patterns", `<button class="sp-action" data-action="open_config">Edit config…</button>`, TIPS.patterns),
  },
];

// Game mode overrides the two media-action toggles, so grey them out (and block clicks) while
// it is on. Pure DOM mutation over the given panel so it can be unit-tested.
export function setGameModeLock(panel: HTMLElement, on: boolean): void {
  for (const key of ["pause_on_alert", "exit_fullscreen_on_alert"]) {
    const t = panel.querySelector<HTMLElement>(`.sp-toggle[data-setting="${key}"]`);
    if (t) t.toggleAttribute("disabled", on);
    const rowEl = t?.closest<HTMLElement>(".sp-row");
    if (rowEl) rowEl.classList.toggle("sp-row-disabled", on);
  }
}

// "Keep Spotify playing" only matters while we pause on alert and game mode is off; grey it out
// (and block clicks) otherwise. Caller passes the combined condition. Pure DOM so it is testable.
export function setSpotifyLock(panel: HTMLElement, disabled: boolean): void {
  const t = panel.querySelector<HTMLElement>('.sp-toggle[data-setting="keep_spotify_playing"]');
  if (t) t.toggleAttribute("disabled", disabled);
  const rowEl = t?.closest<HTMLElement>(".sp-row");
  if (rowEl) rowEl.classList.toggle("sp-row-disabled", disabled);
}

// The volume slider only matters while Sound is on; grey out its home card (and block
// interaction) otherwise. Pure DOM so it is unit-testable.
export function setSoundLock(panel: HTMLElement, disabled: boolean): void {
  const slider = panel.querySelector<HTMLInputElement>('.sp-slider[data-setting="sound_volume"]');
  if (slider) slider.toggleAttribute("disabled", disabled);
  const container = slider?.closest<HTMLElement>(".sp-card, .sp-row");
  if (container) container.classList.toggle("sp-row-disabled", disabled);
}

export function buildPanel(): HTMLElement {
  const panel = document.createElement("div");
  panel.className = "sp-panel";
  panel.dataset.view = "home";
  const home =
    `<section class="sp-view" data-page="home"><div class="sp-page-body">` +
      `<div class="sp-hero" data-action="pause" title="${TIPS.alerts}">${ico("bell", "sp-c-ok")}<span class="sp-hero-text"><span class="sp-hero-title">Alerts</span><span class="sp-hero-sub"></span></span><span class="sp-master-tog"></span></div>` +
      card("speaker", "sp-c-media", "Sound", toggle("sound_enabled"), "", TIPS.sound) +
      card("wave", "sp-c-media", "Volume",
        `<input type="range" class="sp-slider" data-setting="sound_volume" data-type="slider" min="0" max="1" step="0.05"><span class="sp-vol-val"></span>`,
        "sp-card-volume", TIPS.volume) +
      card("vscode", "sp-c-code", "Hide in VS Code", toggle("suppress_in_vscode"), "", TIPS.vscode) +
      card("gamepad", "sp-c-game", "Game Mode",
        `<button class="sp-toggle sp-gm-switch" role="switch" data-setting="game_mode" data-type="toggle">${ICONS.power}</button>`,
        "sp-card-game", TIPS.gameMode) +
      `<nav class="sp-nav">` + PAGES.map((p) => navRow(p.id, p.icon, p.color, p.title)).join("") + `</nav>` +
      `<button class="sp-quit" data-action="quit" title="${TIPS.quit}">${ICONS.power}<span>Quit Mouse Alerts</span></button>` +
    `</div></section>`;
  panel.innerHTML =
    `<div class="sp-tail"></div>` +
    `<div class="sp-head"><span class="sp-logo" title="${TIPS.app}"></span><span class="sp-title" title="${TIPS.app}">Mouse Alerts</span><span class="sp-pill"><span class="sp-dot"></span><span class="sp-status" title="${TIPS.status}">Listening</span></span></div>` +
    `<div class="sp-views">` + home + PAGES.map((p) => page(p.id, p.title, p.body)).join("") + `</div>`;
  return panel;
}
```

Notes for the implementer:
- The `.sp-gm-switch` button intentionally has NO `::after` knob content in markup — it renders the power SVG; CSS restyles it (Task 4). Because it also has `.sp-toggle` + `data-setting`/`data-type`, all existing binding in `settings.ts` works untouched.
- The generic `toggle()`/`row()`/`info()` helpers and `TIPS` are reused verbatim — do not duplicate or rename them.
- Delete the old `DRAWERS` array and the old `buildPanel` entirely.

- [ ] **Step 4: Run tests to verify they pass**

Run: `npx vitest run src/settings-ui.test.ts`
Expected: PASS (all new tests). Then run `npx vitest run` — expect the OTHER suites still green (nothing else imports the drawer DOM; `layout.test.ts`, `render.test.ts` etc. are independent).

- [ ] **Step 5: Typecheck**

Run: `npx tsc --noEmit`
Expected: clean. (`settings.ts` still compiles — it only queries selectors that still exist; the drawer-head branch now just never matches. It is properly rewired in Task 3.)

- [ ] **Step 6: Commit**

```bash
git add app/src/settings-ui.ts app/src/settings-ui.test.ts
git commit -m "feat(panel): rebuild panel as home view + five section pages with icons"
```

---

### Task 3: Wire navigation + new behaviors in `settings.ts`

**Files:**
- Modify: `app/src/settings.ts`

**Interfaces:**
- Consumes: `navigateTo`/`goBack` from Task 1; `.sp-nav-row[data-nav]`, `[data-nav-back]`, `.sp-vol-val`, panel-root `data-paused` contract from Task 2.
- Produces: nothing new for later tasks; CSS (Task 4) keys off `panel.dataset.paused` and `panel.dataset.reduceMotion` set here.

`settings.ts` is deliberately untested (it imports Tauri APIs); verification is typecheck + full suite + the manual pass in Task 5.

- [ ] **Step 1: Apply the edits**

1. Add the import:

```ts
import { navigateTo, goBack } from "./panel-nav";
```

2. In `reflect(s: Settings)`:
   - Replace the two `master` lines at the end:

```ts
  const master = panel.querySelector<HTMLElement>('.sp-master[data-action="pause"]');
  if (master) master.dataset.paused = String(s.paused);
```

   with:

```ts
  panel.dataset.paused = String(s.paused);
  panel.dataset.reduceMotion = String(!!s.reduceMotion);
  const volOut = panel.querySelector<HTMLElement>(".sp-vol-val");
  if (volOut) volOut.textContent = `${Math.round((s.soundVolume ?? 0.6) * 100)}%`;
```

3. In the delegated click handler, replace the whole `sp-drawer-head` block:

```ts
  const head = el.closest(".sp-drawer-head");
  if (head) {
    const drawer = head.parentElement!;
    const opened = drawer.classList.toggle("open");
    // Scroll the opened drawer into view after the expand animation settles.
    if (opened) setTimeout(() => drawer.scrollIntoView({ behavior: "smooth", block: "nearest" }), 60);
    return;
  }
```

with:

```ts
  if (el.closest("[data-nav-back]")) { goBack(panel); return; }
  const nav = el.closest<HTMLElement>(".sp-nav-row[data-nav]");
  if (nav) { navigateTo(panel, nav.dataset.nav!); return; }
```

4. In the `pause` action branch, replace:

```ts
  if (action === "pause") {
    const master = panel.querySelector<HTMLElement>('.sp-master[data-action="pause"]');
    if (!master) return;
    const paused = master.dataset.paused !== "true";
    master.dataset.paused = String(paused);
    await invoke("set_paused", { paused });
  }
```

with:

```ts
  if (action === "pause") {
    const paused = panel.dataset.paused !== "true";
    panel.dataset.paused = String(paused);
    await invoke("set_paused", { paused });
  }
```

5. Replace the `ma://focus-updates` listener body:

```ts
listen("ma://focus-updates", () => {
  const drawer = updMount.closest<HTMLElement>(".sp-drawer");
  if (drawer && !drawer.classList.contains("open")) drawer.classList.add("open");
  setTimeout(() => drawer?.scrollIntoView({ behavior: "smooth", block: "nearest" }), 60);
});
```

with:

```ts
// Tray "Install update" opens the panel to the General page (updates live there now).
listen("ma://focus-updates", () => {
  navigateTo(panel, "general");
  setTimeout(() => updMount.scrollIntoView({ behavior: "smooth", block: "nearest" }), 60);
});
```

6. Update the volume readout live while sliding — replace the `input` listener:

```ts
panel.addEventListener("input", async (e) => {
  const slider = (e.target as HTMLElement).closest<HTMLInputElement>(".sp-slider");
  if (slider) await setSetting(slider.dataset.setting!, Number(slider.value));
});
```

with:

```ts
panel.addEventListener("input", async (e) => {
  const slider = (e.target as HTMLElement).closest<HTMLInputElement>(".sp-slider");
  if (!slider) return;
  if (slider.dataset.setting === "sound_volume") {
    const out = panel.querySelector<HTMLElement>(".sp-vol-val");
    if (out) out.textContent = `${Math.round(Number(slider.value) * 100)}%`;
  }
  await setSetting(slider.dataset.setting!, Number(slider.value));
});
```

7. At the end of the file, add reset-to-home + Esc handling (the Rust side hides the window on focus loss, so blur is exactly the "panel closed" signal):

```ts
// The window hides on focus loss (Rust side); reset to home so every open starts
// at the top level. Esc steps back from a section page (no-op on home).
window.addEventListener("blur", () => goBack(panel));
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") goBack(panel);
});
```

8. Update the stale comment above `setSetting` (the one about drawers scrolling/animating) to:

```ts
// The window is fixed-size (resizing a transparent WebView2 window flashes); section pages
// slide over the home view via CSS transforms — no window resize, so no flash.
```

- [ ] **Step 2: Typecheck and run the full suite**

Run: `npx tsc --noEmit` then `npx vitest run`
Expected: both clean/green.

- [ ] **Step 3: Commit**

```bash
git add app/src/settings.ts
git commit -m "feat(panel): wire sub-page navigation, volume readout, paused state on root"
```

---

### Task 4: CSS — neon tokens + full layout restyle

**Files:**
- Modify: `app/src/theme.css` (the `--sp-*` token block, ~lines 360-393)
- Modify: `app/src/settings.css` (layout region rewritten; QR/AI/bench/updates/hook sections kept verbatim)

**Interfaces:**
- Consumes: class names and data attributes from Tasks 1-3 (`data-view`, `.sp-active`, `data-paused`, `data-reduce-motion`, `.sp-hero`, `.sp-card`, `.sp-gm-switch`, `.sp-nav-row`, `.sp-quit`, `.sp-pill`, `.sp-vol-val`).
- Produces: `--sp-card`, `--sp-card-border`, `--sp-ok`, `--sp-media`, `--sp-code`, `--sp-game`, `--sp-warn`, `--sp-danger` tokens (the AI window inherits the retuned base tokens automatically — no changes there).

- [ ] **Step 1: Update the token block in `theme.css`**

Replace the current `:root` `--sp-*` block with (keep the explanatory comment above it):

```css
:root {
  --sp-bg: #141420;        /* panel surface (neon default) */
  --sp-bg-2: #1c1c2a;      /* elevated surface */
  --sp-card: var(--sp-bg-2);            /* card surface (themes restyle via --sp-bg-2) */
  --sp-card-border: #2a2a3c;
  --sp-border: #262636;
  --sp-fg: #eceaf4;
  --sp-fg-dim: #8a8a9c;
  --sp-accent: #8b5cf6;    /* toggles / slider / selected swatch */
  /* semantic per-control accents (themes may override) */
  --sp-ok: #4ade80;        /* alerts hero, status pill */
  --sp-media: #8b5cf6;     /* sound / volume */
  --sp-code: #3b82f6;      /* VS Code */
  --sp-game: #f97316;      /* game mode */
  --sp-warn: #fbbf24;      /* focus section */
  --sp-danger: #ef4444;    /* quit */
  --sp-radius: 16px;
  --sp-font: var(--ma-font, "Segoe UI", system-ui, sans-serif);
}
```

Then extend the existing theme override blocks — append inside each existing selector, do not create new blocks:
- `[data-theme="glass"]`: add `--sp-card: rgba(40, 40, 60, .45); --sp-card-border: rgba(180, 190, 254, .25);`
- `[data-theme="brutal"]`: add `--sp-card: #1b1b1b; --sp-card-border: #ffffff;`
- `[data-theme="terminal"]`: add `--sp-card: #0d130d; --sp-card-border: #1d3a1d; --sp-ok: #7CFC9E; --sp-media: #7CFC9E; --sp-code: #7CFC9E; --sp-game: #ffd866; --sp-warn: #ffd866; --sp-danger: #ff6b6b;`
- `[data-theme="vscode"]` and `[data-theme="claude"]` blocks (wherever they set `--sp-*`): no changes required — semantic defaults sit fine on their dark bases.

- [ ] **Step 2: Rewrite the layout region of `settings.css`**

Replace everything from the top of the file down to (but NOT including) the `/* ==== QUICK REPLIES EDITOR ==== */` section with the following. The QR editor, AI card, benchmark, updates, and hook-setup sections at the bottom stay byte-for-byte identical.

```css
/* Shared panel surface tokens (--sp-*, base + per-theme overrides) live in theme.css, so the
   AI window can use the same panel look without loading settings.css. */

html, body { margin: 0; height: 100%; background: transparent; overflow: hidden; font-family: var(--sp-font); }
/* Fixed-size window (no resizing — a transparent WebView2 window flashes on every resize). The
   panel fills the window; the head is pinned and pages slide inside .sp-views. */
body { padding: 14px; box-sizing: border-box; color: var(--sp-fg); }
#panel-root { height: 100%; }

.sp-panel { position: relative; height: 100%; display: flex; flex-direction: column; background: var(--sp-bg); border: 1px solid var(--sp-border); border-radius: var(--sp-radius); box-shadow: 0 14px 40px rgba(0,0,0,.55); }
.sp-tail { position: absolute; bottom: -8px; right: 34px; width: 18px; height: 18px; background: var(--sp-bg); border-right: 1px solid var(--sp-border); border-bottom: 1px solid var(--sp-border); transform: rotate(45deg); }

/* ---- header ---- */
.sp-head { flex: none; display: flex; align-items: center; gap: 10px; padding: 12px 14px; }
.sp-logo { width: 34px; height: 34px; flex: none; border-radius: 9px; background: var(--sp-card) url("./assets/logo.png") center/contain no-repeat; box-shadow: 0 0 12px color-mix(in srgb, var(--sp-game) 35%, transparent); }
.sp-title { font-size: 16px; font-weight: 700; flex: 1; }
.sp-pill { display: flex; align-items: center; gap: 6px; padding: 5px 11px; border-radius: 999px; background: var(--sp-card); border: 1px solid var(--sp-card-border); }
.sp-dot { width: 8px; height: 8px; border-radius: 50%; background: var(--sp-ok); box-shadow: 0 0 6px var(--sp-ok); }
.sp-status { font-size: 11.5px; color: var(--sp-ok); }
.sp-panel[data-paused="true"] .sp-dot { background: var(--sp-fg-dim); box-shadow: none; }
.sp-panel[data-paused="true"] .sp-status { color: var(--sp-fg-dim); }

/* ---- sliding views ---- */
.sp-views { position: relative; flex: 1 1 auto; min-height: 0; overflow: hidden; border-radius: 0 0 calc(var(--sp-radius) - 1px) calc(var(--sp-radius) - 1px); }
.sp-view { position: absolute; inset: 0; display: flex; flex-direction: column; background: var(--sp-bg); transform: translateX(105%); transition: transform .2s ease; }
.sp-view[data-page="home"] { transform: none; }
.sp-view.sp-active { transform: translateX(0); }
@media (prefers-reduced-motion: reduce) { .sp-view { transition: none; } }
.sp-panel[data-reduce-motion="true"] .sp-view { transition: none; }

.sp-page-head { flex: none; display: flex; align-items: center; gap: 9px; padding: 8px 14px 2px; }
.sp-back { flex: none; width: 28px; height: 28px; border: 1px solid var(--sp-card-border); border-radius: 8px; background: var(--sp-card); color: var(--sp-fg); font-size: 17px; line-height: 1; cursor: pointer; }
.sp-back:hover { color: var(--sp-accent); border-color: var(--sp-accent); }
.sp-page-title { font-size: 14.5px; font-weight: 700; }

.sp-page-body { flex: 1 1 auto; min-height: 0; overflow-y: auto; overflow-x: hidden; padding: 10px 14px 14px; display: flex; flex-direction: column; gap: 10px;
  scrollbar-width: thin; scrollbar-color: color-mix(in srgb, var(--sp-fg) 20%, transparent) transparent; }
.sp-page-body::-webkit-scrollbar { width: 7px; }
.sp-page-body::-webkit-scrollbar-track { background: transparent; }
.sp-page-body::-webkit-scrollbar-thumb { background: color-mix(in srgb, var(--sp-fg) 16%, transparent); border-radius: 4px; border: 2px solid transparent; background-clip: padding-box; }
.sp-page-body::-webkit-scrollbar-thumb:hover { background: color-mix(in srgb, var(--sp-fg) 30%, transparent); background-clip: padding-box; }

/* ---- icon tiles (color set per-instance via sp-c-* classes) ---- */
.sp-ico { flex: none; width: 32px; height: 32px; display: grid; place-items: center; border-radius: 9px; background: color-mix(in srgb, currentColor 12%, transparent); filter: drop-shadow(0 0 6px color-mix(in srgb, currentColor 40%, transparent)); }
.sp-ico svg { width: 19px; height: 19px; }
.sp-c-ok { color: var(--sp-ok); } .sp-c-media { color: var(--sp-media); } .sp-c-code { color: var(--sp-code); }
.sp-c-game { color: var(--sp-game); } .sp-c-warn { color: var(--sp-warn); } .sp-c-danger { color: var(--sp-danger); }

/* ---- alerts hero ---- */
.sp-hero { display: flex; align-items: center; gap: 12px; padding: 16px 14px; border-radius: 14px; cursor: pointer;
  background: linear-gradient(135deg, color-mix(in srgb, var(--sp-ok) 14%, var(--sp-card)), var(--sp-card) 72%);
  border: 1px solid color-mix(in srgb, var(--sp-ok) 45%, var(--sp-card-border));
  box-shadow: 0 0 18px color-mix(in srgb, var(--sp-ok) 20%, transparent), inset 0 0 30px color-mix(in srgb, var(--sp-ok) 6%, transparent); }
.sp-hero .sp-ico { width: 40px; height: 40px; }
.sp-hero .sp-ico svg { width: 24px; height: 24px; }
.sp-hero-text { flex: 1; display: flex; flex-direction: column; gap: 2px; }
.sp-hero-title { font-size: 17px; font-weight: 800; }
.sp-hero-sub { font-size: 12px; color: var(--sp-ok); }
.sp-hero-sub::before { content: "All alerts are active"; }
.sp-panel[data-paused="true"] .sp-hero { background: var(--sp-card); border-color: var(--sp-card-border); box-shadow: none; }
.sp-panel[data-paused="true"] .sp-hero .sp-ico { color: var(--sp-fg-dim); }
.sp-panel[data-paused="true"] .sp-hero-sub { color: var(--sp-danger); }
.sp-panel[data-paused="true"] .sp-hero-sub::before { content: "Alerts are paused"; }
.sp-master-tog { flex: none; width: 52px; height: 30px; border-radius: 16px; background: var(--sp-ok); position: relative; box-shadow: 0 0 12px color-mix(in srgb, var(--sp-ok) 50%, transparent); }
.sp-master-tog::after { content: ""; position: absolute; top: 3px; left: 25px; width: 24px; height: 24px; border-radius: 50%; background: #fff; transition: left .15s; }
.sp-panel[data-paused="true"] .sp-master-tog { background: #3a3a4d; box-shadow: none; }
.sp-panel[data-paused="true"] .sp-master-tog::after { left: 3px; }

/* ---- control cards ---- */
.sp-card { display: flex; align-items: center; gap: 12px; padding: 11px 14px; border-radius: 14px; background: var(--sp-card); border: 1px solid var(--sp-card-border); }
.sp-card-label { flex: 1; font-size: 14px; font-weight: 600; }
.sp-card-volume .sp-card-label { flex: none; }
.sp-card-volume .sp-slider { flex: 1 1 auto; min-width: 0; width: auto; }
.sp-vol-val { flex: none; width: 38px; text-align: right; font-size: 12.5px; color: var(--sp-media); font-variant-numeric: tabular-nums; }

/* ---- section nav list ---- */
.sp-nav { display: flex; flex-direction: column; border-radius: 14px; background: var(--sp-card); border: 1px solid var(--sp-card-border); overflow: hidden; }
.sp-nav-row { display: flex; align-items: center; gap: 12px; padding: 11px 14px; border: 0; background: transparent; color: var(--sp-fg); font: inherit; font-size: 13.5px; font-weight: 600; text-align: left; cursor: pointer; }
.sp-nav-row + .sp-nav-row { border-top: 1px solid var(--sp-card-border); }
.sp-nav-row:hover { background: color-mix(in srgb, var(--sp-fg) 6%, transparent); }
.sp-nav-row .sp-ico { width: 28px; height: 28px; }
.sp-nav-row .sp-ico svg { width: 16px; height: 16px; }
.sp-nav-label { flex: 1; }
.sp-chevron { color: var(--sp-fg-dim); font-size: 15px; }

/* ---- quit ---- */
.sp-quit { display: flex; align-items: center; justify-content: center; gap: 9px; padding: 12px; border-radius: 14px; cursor: pointer; font: inherit; font-size: 13.5px; font-weight: 700; color: var(--sp-danger);
  border: 1px solid color-mix(in srgb, var(--sp-danger) 35%, var(--sp-card-border));
  background: color-mix(in srgb, var(--sp-danger) 9%, var(--sp-card)); }
.sp-quit svg { width: 16px; height: 16px; }
.sp-quit:hover { background: color-mix(in srgb, var(--sp-danger) 16%, var(--sp-card)); box-shadow: 0 0 14px color-mix(in srgb, var(--sp-danger) 25%, transparent); }

/* ---- rows inside section pages (kept from the drawer era) ---- */
.sp-row { display: flex; align-items: center; gap: 10px; padding: 9px 2px; }
.sp-row-label { font-size: 13px; flex: 1; }
/* hover-info marker (native title tooltip — never clipped by the small panel window) */
.sp-info { font-size: 11px; line-height: 1; color: var(--sp-fg-dim); cursor: help; opacity: .55; }
.sp-info:hover { opacity: 1; color: var(--sp-accent); }
.sp-card-label .sp-info, .sp-hero-title .sp-info, .sp-row-label .sp-info { margin-left: 4px; }
.sp-row-col { flex-direction: column; align-items: stretch; gap: 8px; }
/* toggle */
.sp-toggle { flex: none; width: 44px; height: 26px; border: 0; border-radius: 15px; background: #33334a; position: relative; cursor: pointer; }
.sp-toggle[aria-checked="true"] { background: var(--sp-accent); box-shadow: 0 0 10px color-mix(in srgb, var(--sp-accent) 40%, transparent); }
.sp-toggle::after { content: ""; position: absolute; top: 3px; left: 3px; width: 20px; height: 20px; border-radius: 50%; background: #fff; transition: left .12s; }
.sp-toggle[aria-checked="true"]::after { left: 21px; }
/* ---- game mode power switch ---- */
/* must follow the .sp-toggle rules — the button carries both classes and wins by order */
.sp-gm-switch { width: 74px; height: 32px; border: 1px solid var(--sp-card-border); border-radius: 8px; background: var(--sp-bg); color: var(--sp-fg-dim); display: grid; place-items: center; cursor: pointer; clip-path: polygon(12px 0, 100% 0, 100% 100%, 0 100%, 0 12px); }
.sp-gm-switch::after { content: none; }
.sp-gm-switch svg { width: 16px; height: 16px; }
.sp-gm-switch[aria-checked="true"] { color: var(--sp-game); border-color: var(--sp-game);
  background: repeating-linear-gradient(-60deg, transparent 0 6px, color-mix(in srgb, var(--sp-game) 16%, transparent) 6px 9px), var(--sp-bg);
  box-shadow: 0 0 14px color-mix(in srgb, var(--sp-game) 50%, transparent), inset 0 0 10px color-mix(in srgb, var(--sp-game) 22%, transparent); }
.sp-card-game:has(.sp-gm-switch[aria-checked="true"]) { border-color: color-mix(in srgb, var(--sp-game) 45%, var(--sp-card-border)); box-shadow: 0 0 14px color-mix(in srgb, var(--sp-game) 14%, transparent); }
/* slider */
.sp-slider { flex: none; width: 120px; accent-color: var(--sp-accent); }
/* swatches */
.sp-swatches { display: grid; grid-template-columns: repeat(4, 1fr); gap: 6px; }
.sp-swatch { border: 2px solid transparent; border-radius: 8px; background: none; padding: 0; cursor: pointer; overflow: hidden; }
.sp-swatch[aria-pressed="true"] { border-color: var(--sp-accent); }
.sp-swatch-prev { display: block; height: 26px; }
.sp-swatch-name { display: block; font-size: 9px; padding: 2px 1px; background: var(--sp-card); color: var(--sp-fg); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.sp-prev-default { background: #141420; border-bottom: 3px solid #8b5cf6; }
.sp-prev-glass { background: linear-gradient(135deg,#3a4a78,#1a1c2a); border-bottom: 3px solid #94e2d5; }
.sp-prev-brutal { background: #111; border-bottom: 3px solid #fab387; }
.sp-prev-terminal { background: #0b0e0b; border-bottom: 3px solid #7CFC9E; }
.sp-prev-panel { background: linear-gradient(90deg,#fab387 30%,#1e1e2e 30%); }
.sp-prev-vscode { background: #1e1e1e; border: 1px solid #d98a5e; }
.sp-prev-claude { background: #2b2724; border: 1px solid #d97757; }
/* action button + disabled states */
.sp-action { width: 100%; padding: 9px; border: 1px solid var(--sp-card-border); border-radius: 8px; background: var(--sp-card); color: var(--sp-fg); cursor: pointer; font-size: 12.5px; }
.sp-row-disabled { opacity: 0.45; }
.sp-row-disabled .sp-toggle { pointer-events: none; }
.sp-row-disabled .sp-slider { pointer-events: none; }

/* ============================ PER-THEME PANEL SKINS ============================ */

/* Glass HUD — frosted translucent panel over the desktop. (--sp-* tokens: theme.css) */
[data-theme="glass"] .sp-panel { backdrop-filter: blur(18px) saturate(1.3); -webkit-backdrop-filter: blur(18px) saturate(1.3); box-shadow: 0 0 28px rgba(148,226,213,.18), 0 14px 40px rgba(0,0,0,.5); }

/* Brutalist — flat, squared, thick borders, solid color header. (--sp-* tokens: theme.css) */
[data-theme="brutal"] .sp-panel { border-width: 3px; box-shadow: 8px 8px 0 rgba(0,0,0,.5); }
[data-theme="brutal"] .sp-head { background: var(--sp-accent); }
[data-theme="brutal"] .sp-title, [data-theme="brutal"] .sp-status { color: #111111; }
[data-theme="brutal"] .sp-nav-label, [data-theme="brutal"] .sp-card-label, [data-theme="brutal"] .sp-hero-title { text-transform: uppercase; letter-spacing: .5px; }
[data-theme="brutal"] .sp-card, [data-theme="brutal"] .sp-hero, [data-theme="brutal"] .sp-nav, [data-theme="brutal"] .sp-quit, [data-theme="brutal"] .sp-action, [data-theme="brutal"] .sp-ico { border-radius: 0; }

/* Terminal / CRT — phosphor green, mono, scanlines. (--sp-* tokens: theme.css) */
[data-theme="terminal"] .sp-panel { box-shadow: 0 0 22px rgba(120,255,140,.14), 0 14px 40px rgba(0,0,0,.5); }
[data-theme="terminal"] .sp-panel::after { content: ""; position: absolute; inset: 0; pointer-events: none; border-radius: inherit; background: repeating-linear-gradient(rgba(0,0,0,0) 0 2px, rgba(0,0,0,.16) 2px 3px); }
[data-theme="terminal"] .sp-title, [data-theme="terminal"] .sp-status { color: #7CFC9E; }

/* Big-icon panel — keeps the dark surface; --sp-accent override lives in theme.css. */
```

Deleted in this rewrite (verify none remain): `.sp-cc`, `.sp-master` (except `.sp-master-tog`), `.sp-drawer`, `.sp-drawer-head`, `.sp-drawer-title`, `.sp-drawer-body`, the `max-height: 2400px` hack, `.sp-foot`, `.sp-foot-btn`, `.sp-tile`, `.sp-drawers` scrollbar rules (replaced by `.sp-page-body` ones).

- [ ] **Step 3: Verify tests and typecheck still pass**

Run: `npx vitest run && npx tsc --noEmit`
Expected: green/clean (CSS is not under test; this catches accidental TS/test damage).

- [ ] **Step 4: Grep for orphaned class references**

Run from repo root: `grep -rn "sp-drawer\|sp-cc\|sp-foot\|sp-tile" app/src/`
Expected: no matches (if any remain in `.ts` files, fix them — `settings.ts` was cleaned in Task 3).

- [ ] **Step 5: Commit**

```bash
git add app/src/theme.css app/src/settings.css
git commit -m "feat(panel): neon token set + card/hero/nav layout CSS, drop drawer styles"
```

---

### Task 5: Window size + verification pass

**Files:**
- Modify: `app/src-tauri/tauri.conf.json` (settings window entry)

**Interfaces:**
- Consumes: everything above.
- Produces: the finished feature; nothing downstream.

- [ ] **Step 1: Resize the settings window**

In `app/src-tauri/tauri.conf.json`, in the window entry with `"label": "settings"`, change:

```json
        "width": 320,
        "height": 600,
```

to:

```json
        "width": 340,
        "height": 720,
```

(The Rust positioning code reads the live window size via `outer_size()` — no Rust edits.)

- [ ] **Step 2: Full automated verification**

Run from `app/`: `npx vitest run && npx tsc --noEmit`
Run from repo root: `cargo test`
Expected: all green (cargo test unaffected but confirms nothing Rust-side broke).

- [ ] **Step 3: Manual visual pass (with the user, `npx tauri dev` from `app/`)**

Checklist — CSS values are STARTING points, tune live with the user like the alert-polish cycle:
1. Home: header pill, hero glow, four cards, game switch styling, nav rows, quit card.
2. Click each nav row → page slides in; `‹ Back` and Esc return; blur (click away) + reopen → back on home.
3. Pause via hero → subtitle "Alerts are paused", pill grey; unpause restores.
4. Volume slider drags → % readout tracks; Sound off → volume card dims.
5. Game mode on → switch glows orange, Focus page's pause/exit rows dim.
6. Quick Replies page: editor + AI card render and save; General: hook status + updates render; tray "Install update" event opens General.
7. Cycle all 7 theme swatches → each skin legible, cards/hero/nav follow tokens.
8. Reduce motion on → page swap is instant.

- [ ] **Step 4: Commit**

```bash
git add app/src-tauri/tauri.conf.json
git commit -m "feat(panel): grow settings window to 340x720 for the card home view"
```

- [ ] **Step 5: Real build (only after the user is happy with the visuals)**

```powershell
Get-Process app -ErrorAction SilentlyContinue | Stop-Process -Force
cd app; npx tauri build --no-bundle
Start-Process "target\release\app.exe"   # from repo root
```

If the tray panel shows the OLD UI after relaunch, clear the WebView2 cache: delete `%LOCALAPPDATA%\com.sager.mousealerts\EBWebView` (ask the user first).
