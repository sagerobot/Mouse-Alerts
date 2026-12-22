import { describe, it, expect } from "vitest";
import { buildPanel, setGameModeLock, setSpotifyLock, setSoundLock, aiCardView } from "./settings-ui";

const PAGE_IDS = ["appearance", "sound", "focus", "quick-replies", "general"];

const pageByid = (panel: HTMLElement, id: string) =>
  panel.querySelector<HTMLElement>(`.sp-view[data-page="${id}"]`);

describe("buildPanel structure", () => {
  it("starts on home with a header status pill", () => {
    const el = buildPanel();
    expect(el.dataset.view).toBe("home");
    expect(el.querySelector(".sp-head .sp-pill .sp-dot")).toBeTruthy();
    expect(el.querySelector(".sp-head .sp-pill .sp-status")).toBeTruthy();
    // Local AI status lives in a home-body card now, not a header pill.
    expect(el.querySelector(".sp-head .sp-ai-pill")).toBeNull();
    expect(el.querySelector(".sp-ai-card .sp-ai-start")).toBeTruthy();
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
      "suppress_on_background_tasks", "subagent_alerts", "pause_on_alert", "exit_fullscreen_on_alert",
      "keep_spotify_playing", "answer_from_box", "dock", "dock_messages",
      "qr_enabled", "qr_button", "agent_choices", "enhance_enabled", "launch_at_login",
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
    expect(page.querySelector('.sp-toggle[data-setting="enhance_enabled"]')).toBeTruthy();
  });

  it("General page: hook mount, launch at login, updates mount, config editor", () => {
    const page = pageByid(buildPanel(), "general")!;
    expect(page.querySelector("[data-hook-mount]")).toBeTruthy();
    expect(page.querySelector("[data-codex-hook-mount]")).toBeTruthy();
    expect(page.querySelector('[data-setting="codex_cloud_enabled"]')).toBeTruthy();
    expect(page.querySelector("[data-codex-cloud-status]")).toBeTruthy();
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

describe("aiCardView", () => {
  it("hides when AI is disabled", () => {
    expect(aiCardView({ enabled: false, online: false, startable: false }).state).toBe("hidden");
  });
  it("online: blue state, 'online' word, plain tooltip", () => {
    const v = aiCardView({ enabled: true, online: true, startable: false });
    expect(v.state).toBe("online");
    expect(v.statusWord).toBe("online");
    expect(v.title).toBe("Local AI online");
    expect(v.startable).toBe(false);
  });
  it("offline + startable prompts to start LM Studio", () => {
    const v = aiCardView({ enabled: true, online: false, startable: true });
    expect(v.state).toBe("offline");
    expect(v.statusWord).toBe("offline");
    expect(v.startable).toBe(true);
    expect(v.title).toBe("LM Studio isn't running - click Start");
  });
  it("offline + not startable shows the generic hint", () => {
    const v = aiCardView({ enabled: true, online: false, startable: false });
    expect(v.state).toBe("offline");
    expect(v.startable).toBe(false);
    expect(v.title).toBe("Local AI unreachable - start your AI server");
  });
});
