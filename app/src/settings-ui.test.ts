import { describe, it, expect } from "vitest";
import { buildPanel } from "./settings-ui";

describe("buildPanel", () => {
  it("renders the command center actions", () => {
    const el = buildPanel();
    expect(el.querySelector('.sp-master[data-action="pause"]')).toBeTruthy();
    for (const a of ["test", "mute", "quit"]) {
      expect(el.querySelector(`.sp-tile[data-action="${a}"]`)).toBeTruthy();
    }
  });
  it("renders every setting control with its data-setting key", () => {
    const el = buildPanel();
    for (const key of ["text_scale", "reduce_motion", "sound_enabled", "sound_only_when_away", "launch_at_login", "suppress_in_vscode"]) {
      expect(el.querySelector(`[data-setting="${key}"]`), key).toBeTruthy();
    }
    expect(el.querySelector('.sp-swatches[data-setting="theme"]')).toBeTruthy();
    expect(el.querySelectorAll('.sp-swatch').length).toBe(5);
    expect(el.querySelector('.sp-action[data-action="open_config"]')).toBeTruthy();
  });
});
