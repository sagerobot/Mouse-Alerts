import { describe, it, expect } from "vitest";
import { buildPanel, setGameModeLock, setSpotifyLock, setSoundLock } from "./settings-ui";

describe("buildPanel", () => {
  it("has a lean command center (alerts pause + sound + vscode) and test/quit actions", () => {
    const el = buildPanel();
    expect(el.querySelector('.sp-master[data-action="pause"]')).toBeTruthy();
    expect(el.querySelector('.sp-cc .sp-toggle[data-setting="sound_enabled"]')).toBeTruthy();
    expect(el.querySelector('.sp-cc .sp-toggle[data-setting="suppress_in_vscode"]')).toBeTruthy();
    // Test moved next to the theme picker; Quit moved to the footer.
    expect(el.querySelector('.sp-action[data-action="test"]')).toBeTruthy();
    expect(el.querySelector('.sp-foot [data-action="quit"]')).toBeTruthy();
    // No standalone tiles anymore.
    expect(el.querySelector(".sp-tile")).toBeNull();
  });
  it("renders every setting control with its data-setting key", () => {
    const el = buildPanel();
    for (const key of ["text_scale", "reduce_motion", "sound_enabled", "sound_only_when_away", "launch_at_login", "suppress_in_vscode"]) {
      expect(el.querySelector(`[data-setting="${key}"]`), key).toBeTruthy();
    }
    expect(el.querySelector('.sp-swatches[data-setting="theme"]')).toBeTruthy();
    expect(el.querySelectorAll('.sp-swatch').length).toBe(7);
    expect(el.querySelector('.sp-action[data-action="open_config"]')).toBeTruthy();
  });
  it("adds plain-language hover tooltips for new users", () => {
    const el = buildPanel();
    // an info marker on several settings, each carrying real explanatory text
    const infos = [...el.querySelectorAll<HTMLElement>(".sp-info[title]")];
    expect(infos.length).toBeGreaterThanOrEqual(6);
    expect(infos.every((i) => (i.getAttribute("title")?.length ?? 0) > 20)).toBe(true);
  });
});

describe("media action settings", () => {
  it("renders the two media-action toggles in the Media drawer", () => {
    const el = buildPanel();
    for (const key of ["pause_on_alert", "exit_fullscreen_on_alert"]) {
      expect(el.querySelector(`.sp-toggle[data-setting="${key}"]`), key).toBeTruthy();
    }
  });

  it("puts the game-mode toggle in the command center, not the Media drawer", () => {
    const el = buildPanel();
    expect(el.querySelector('.sp-cc .sp-toggle[data-setting="game_mode"]')).toBeTruthy();
    const media = [...el.querySelectorAll<HTMLElement>(".sp-drawer")].find(
      (d) => d.querySelector(".sp-drawer-title")?.textContent === "Media");
    expect(media).toBeTruthy();
    expect(media!.querySelector('[data-setting="game_mode"]')).toBeNull();
  });

  it("setGameModeLock disables the two media toggles while game mode is on", () => {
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

  it("renders the keep-Spotify-playing toggle in the Media drawer", () => {
    const el = buildPanel();
    expect(el.querySelector('.sp-toggle[data-setting="keep_spotify_playing"]')).toBeTruthy();
  });

  it("setSpotifyLock disables/enables the keep-Spotify toggle", () => {
    const el = buildPanel();
    const sel = '.sp-toggle[data-setting="keep_spotify_playing"]';
    setSpotifyLock(el, true);
    expect(el.querySelector<HTMLElement>(sel)!.hasAttribute("disabled")).toBe(true);
    setSpotifyLock(el, false);
    expect(el.querySelector<HTMLElement>(sel)!.hasAttribute("disabled")).toBe(false);
  });

  it("renders the answer-from-box toggle in the Media drawer with helper copy", () => {
    const el = buildPanel();
    const toggle = el.querySelector<HTMLElement>('.sp-toggle[data-setting="answer_from_box"]');
    expect(toggle).toBeTruthy();
    const info = toggle!.closest(".sp-row")!.querySelector<HTMLElement>(".sp-info[title]");
    expect(info).toBeTruthy();
    expect(info!.getAttribute("title")).toMatch(/click a question.s option to answer it/i);
  });
});

describe("Quick Replies drawer", () => {
  it("has a Quick Replies drawer with enable toggle, button select, and a mount point", () => {
    const el = buildPanel();
    expect(el.querySelector('.sp-toggle[data-setting="qr_enabled"]')).toBeTruthy();
    expect(el.querySelector('.sp-select[data-setting="qr_button"]')).toBeTruthy();
    expect(el.querySelector('[data-qr-mount]')).toBeTruthy();
  });
});

describe("background-task suppression", () => {
  it("has a suppress-during-background-tasks toggle in the panel", () => {
    const panel = buildPanel();
    expect(panel.querySelector('.sp-toggle[data-setting="suppress_on_background_tasks"]')).not.toBeNull();
  });
});

describe("theme swatches", () => {
  it("offers the vscode and claude themes", () => {
    const panel = buildPanel();
    expect(panel.querySelector('.sp-swatch[data-value="vscode"]')).not.toBeNull();
    expect(panel.querySelector('.sp-swatch[data-value="claude"]')).not.toBeNull();
  });
});

describe("colorful/faithful toggle", () => {
  it("has a theme_faithful toggle in the panel", () => {
    const panel = buildPanel();
    expect(panel.querySelector('.sp-toggle[data-setting="theme_faithful"]')).not.toBeNull();
  });
});

describe("alert sound controls", () => {
  it("has a volume slider, chime select, and preview button in the panel", () => {
    const panel = buildPanel();
    expect(panel.querySelector('.sp-slider[data-setting="sound_volume"]')).not.toBeNull();
    expect(panel.querySelector('.sp-select[data-setting="sound_chime"]')).not.toBeNull();
    expect(panel.querySelector('[data-action="preview_chime"]')).not.toBeNull();
  });
});

describe("Claude Code hook setup", () => {
  it("has a hook-setup mount point in the General drawer", () => {
    const panel = buildPanel();
    expect(panel.querySelector("[data-hook-mount]")).not.toBeNull();
  });
});

describe("sound settings placement", () => {
  const drawerByTitle = (panel: HTMLElement, title: string) =>
    [...panel.querySelectorAll<HTMLElement>(".sp-drawer")].find(
      (d) => d.querySelector(".sp-drawer-title")?.textContent === title);

  it("puts the volume slider in the command center", () => {
    const panel = buildPanel();
    expect(panel.querySelector('.sp-cc .sp-slider[data-setting="sound_volume"]')).not.toBeNull();
  });

  it("has a Sound drawer with chime select, preview, and only-when-away", () => {
    const panel = buildPanel();
    const drawer = drawerByTitle(panel, "Sound");
    expect(drawer).toBeTruthy();
    expect(drawer!.querySelector('.sp-select[data-setting="sound_chime"]')).not.toBeNull();
    expect(drawer!.querySelector('[data-action="preview_chime"]')).not.toBeNull();
    expect(drawer!.querySelector('.sp-toggle[data-setting="sound_only_when_away"]')).not.toBeNull();
  });

  it("removes sound controls from Attention but keeps bg suppression", () => {
    const panel = buildPanel();
    const attention = drawerByTitle(panel, "Attention");
    expect(attention).toBeTruthy();
    expect(attention!.querySelector('[data-setting="sound_volume"]')).toBeNull();
    expect(attention!.querySelector('[data-setting="sound_chime"]')).toBeNull();
    expect(attention!.querySelector('[data-setting="sound_only_when_away"]')).toBeNull();
    expect(attention!.querySelector('[data-setting="suppress_on_background_tasks"]')).not.toBeNull();
  });

  it("setSoundLock disables and re-enables the volume slider", () => {
    const panel = buildPanel();
    const sel = '.sp-slider[data-setting="sound_volume"]';
    setSoundLock(panel, true);
    const slider = panel.querySelector<HTMLElement>(sel)!;
    expect(slider.hasAttribute("disabled")).toBe(true);
    expect(slider.closest(".sp-master")!.classList.contains("sp-row-disabled")).toBe(true);
    setSoundLock(panel, false);
    expect(panel.querySelector<HTMLElement>(sel)!.hasAttribute("disabled")).toBe(false);
    expect(slider.closest(".sp-master")!.classList.contains("sp-row-disabled")).toBe(false);
  });
});
