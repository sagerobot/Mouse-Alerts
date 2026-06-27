import "./theme.css";
import "./settings.css";
import { buildPanel } from "./settings-ui";
import { invoke } from "@tauri-apps/api/core";

type Settings = {
  theme: string; suppressInVscode: boolean; reduceMotion: boolean; textScale: number;
  soundEnabled: boolean; soundOnlyWhenAway: boolean; launchAtLogin: boolean; paused: boolean;
};

const CAMEL: Record<string, keyof Settings> = {
  theme: "theme", suppress_in_vscode: "suppressInVscode", reduce_motion: "reduceMotion",
  text_scale: "textScale", sound_enabled: "soundEnabled", sound_only_when_away: "soundOnlyWhenAway",
  launch_at_login: "launchAtLogin",
};

const panel = buildPanel();
document.getElementById("panel-root")!.replaceChildren(panel);

function reflect(s: Settings) {
  document.documentElement.dataset.theme = s.theme || "default";
  panel.querySelectorAll<HTMLButtonElement>(".sp-toggle").forEach((t) => {
    const key = t.dataset.setting!;
    t.setAttribute("aria-checked", String(!!s[CAMEL[key]]));
  });
  const slider = panel.querySelector<HTMLInputElement>('.sp-slider[data-setting="text_scale"]');
  if (slider) slider.value = String(s.textScale ?? 1);
  panel.querySelectorAll<HTMLButtonElement>(".sp-swatch").forEach((sw) => {
    sw.setAttribute("aria-pressed", String(sw.dataset.value === s.theme));
  });
  const mute = panel.querySelector<HTMLElement>('.sp-tile[data-action="mute"]');
  if (mute) mute.dataset.on = String(s.soundEnabled);
  const master = panel.querySelector<HTMLElement>(".sp-master");
  if (master) master.dataset.paused = String(s.paused);
}

invoke<Settings>("get_settings").then(reflect).catch(() => {
  document.documentElement.dataset.theme = "default";
});

// Resize the window to fit the panel (so expanded drawers aren't clipped). The window height
// is animated (ease-out) so it grows/shrinks smoothly instead of jumping.
let curH = 0;
let raf = 0;
const measure = () => Math.ceil(panel.getBoundingClientRect().height) + 28; // 14px top + 14px bottom margin
function sizeTo(h: number) { curH = h; invoke("resize_settings", { height: h }).catch(() => {}); }
function animateTo(target: number) {
  cancelAnimationFrame(raf);
  const start = curH || target;
  if (Math.abs(target - start) < 2) { sizeTo(target); return; }
  const t0 = performance.now(), dur = 170;
  document.body.style.overflowY = "hidden"; // avoid a scrollbar flashing mid-grow
  const step = (now: number) => {
    const p = Math.min(1, (now - t0) / dur);
    const e = 1 - Math.pow(1 - p, 3); // ease-out cubic
    sizeTo(Math.round(start + (target - start) * e));
    if (p < 1) raf = requestAnimationFrame(step);
    else document.body.style.overflowY = "auto";
  };
  raf = requestAnimationFrame(step);
}
sizeTo(measure()); // size to the collapsed panel on load (no animation)

async function setSetting(key: string, value: unknown) {
  if (key === "launch_at_login") await invoke("set_launch_at_login", { on: value });
  else await invoke("set_setting", { key, value });
}

// One delegated click handler for the whole panel.
panel.addEventListener("click", async (e) => {
  const el = e.target as HTMLElement;
  const head = el.closest(".sp-drawer-head");
  if (head) { head.parentElement!.classList.toggle("open"); animateTo(measure()); return; }

  const toggle = el.closest<HTMLButtonElement>(".sp-toggle");
  if (toggle) {
    const on = toggle.getAttribute("aria-checked") !== "true";
    toggle.setAttribute("aria-checked", String(on));
    // Keep the command-center Mute tile in sync with the Attention "Sound on alert" toggle.
    if (toggle.dataset.setting === "sound_enabled") {
      const mute = panel.querySelector<HTMLElement>('.sp-tile[data-action="mute"]');
      if (mute) mute.dataset.on = String(on);
    }
    await setSetting(toggle.dataset.setting!, on);
    return;
  }

  const swatch = el.closest<HTMLButtonElement>(".sp-swatch");
  if (swatch) {
    panel.querySelectorAll(".sp-swatch").forEach((s) => s.setAttribute("aria-pressed", "false"));
    swatch.setAttribute("aria-pressed", "true");
    const theme = swatch.dataset.value!;
    document.documentElement.dataset.theme = theme; // re-skin the panel live
    await setSetting("theme", theme);
    return;
  }

  const action = el.closest<HTMLElement>("[data-action]")?.dataset.action;
  if (action === "pause") {
    const master = panel.querySelector<HTMLElement>(".sp-master")!;
    const paused = master.dataset.paused !== "true";
    master.dataset.paused = String(paused);
    await invoke("set_paused", { paused });
  } else if (action === "test") { await invoke("trigger_test"); }
  else if (action === "quit") { await invoke("quit_app"); }
  else if (action === "mute") {
    const tile = el.closest<HTMLElement>('.sp-tile[data-action="mute"]')!;
    const on = tile.dataset.on !== "true"; // toggling sound_enabled
    tile.dataset.on = String(on);
    await setSetting("sound_enabled", on);
    const t = panel.querySelector<HTMLButtonElement>('.sp-toggle[data-setting="sound_enabled"]');
    if (t) t.setAttribute("aria-checked", String(on));
  } else if (action === "open_config") { await invoke("open_config"); }
});

// Slider is an input event, not click.
panel.addEventListener("input", async (e) => {
  const slider = (e.target as HTMLElement).closest<HTMLInputElement>(".sp-slider");
  if (slider) await setSetting("text_scale", Number(slider.value));
});
