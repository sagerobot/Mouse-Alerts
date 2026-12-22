import { describe, it, expect } from "vitest";
import { buildPanel, setGameModeLock, setSpotifyLock, setSoundLock, aiCardView } from "./settings-ui";

describe("buildPanel", () => {
  it("has a way to every page and back", () => {
    const el = buildPanel();
    const pages = [...el.querySelectorAll<HTMLElement>(".sp-view")].map((v) => v.dataset.page).filter((p) => p !== "home");
    expect([...el.querySelectorAll<HTMLElement>("[data-nav]")].map((r) => r.dataset.nav)).toEqual(pages);
    expect(el.querySelectorAll("[data-nav-back]").length).toBe(pages.length);
  });

  it("renders every bound control exactly once", () => {
    const el = buildPanel();
    const keys = [
      "sound_enabled", "sound_volume", "suppress_in_vscode", "game_mode",
      "text_scale", "reduce_motion", "theme_faithful",
      "sound_chime", "sound_only_when_away",
      "suppress_on_background_tasks", "subagent_alerts", "pause_on_alert", "exit_fullscreen_on_alert",
      "keep_spotify_playing", "answer_from_box", "dock", "dock_messages", "dock_halves", "theme", "codex_cloud_enabled",
      "qr_enabled", "qr_button", "agent_choices", "enhance_enabled", "launch_at_login",
    ];
    for (const key of keys) {
      expect(el.querySelectorAll(`[data-setting="${key}"]`).length, key).toBe(1);
    }
  });
});

describe("lock helpers", () => {
  it("setGameModeLock disables the two media toggles", () => {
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

  it("setSoundLock dims the volume row", () => {
    const el = buildPanel();
    const sel = '.sp-slider[data-setting="sound_volume"]';
    setSoundLock(el, true);
    const slider = el.querySelector<HTMLElement>(sel)!;
    expect(slider.hasAttribute("disabled")).toBe(true);
    expect(slider.closest(".sp-row")!.classList.contains("sp-row-disabled")).toBe(true);
    setSoundLock(el, false);
    expect(el.querySelector<HTMLElement>(sel)!.hasAttribute("disabled")).toBe(false);
    expect(slider.closest(".sp-row")!.classList.contains("sp-row-disabled")).toBe(false);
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
