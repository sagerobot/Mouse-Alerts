import { describe, it, expect } from "vitest";
import { buildPanel, setGameModeLock, setSpotifyLock, setSoundLock } from "./settings-ui";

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
      "text_scale", "bubble_scale", "button_scale", "voice", "voice_name", "voice_speed", "reduce_motion", "theme_faithful",
      "sound_chime", "sound_only_when_away",
      "suppress_on_background_tasks", "subagent_alerts", "pause_on_alert", "exit_fullscreen_on_alert",
      "keep_spotify_playing", "answer_from_box", "quiet_hours", "quiet_from", "quiet_to", "quiet_presenting", "close_when_left", "alert_shortcut", "dock", "dock_messages", "dock_unfolded", "own_faces", "bubble_names", "pc_agent", "dock_halves", "half_first", "half_second", "curve_style", "curve_shape", "curve_size", "curve_pull", "theme", "codex_cloud_enabled",
      "qr_enabled", "agent_choices", "launch_at_login",
      "turns", "most_jobs", "most_games", "light_on_battery", "tell_odd", "safety",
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
