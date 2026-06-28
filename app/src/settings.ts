import "./theme.css";
import "./settings.css";
import { buildPanel, setGameModeLock, setSpotifyLock } from "./settings-ui";
import { invoke } from "@tauri-apps/api/core";

type Settings = {
  theme: string; suppressInVscode: boolean; reduceMotion: boolean; textScale: number;
  soundEnabled: boolean; soundOnlyWhenAway: boolean; launchAtLogin: boolean; paused: boolean;
  pauseOnAlert: boolean; exitFullscreenOnAlert: boolean; gameMode: boolean; keepSpotifyPlaying: boolean;
};

const CAMEL: Record<string, keyof Settings> = {
  theme: "theme", suppress_in_vscode: "suppressInVscode", reduce_motion: "reduceMotion",
  text_scale: "textScale", sound_enabled: "soundEnabled", sound_only_when_away: "soundOnlyWhenAway",
  launch_at_login: "launchAtLogin",
  pause_on_alert: "pauseOnAlert", exit_fullscreen_on_alert: "exitFullscreenOnAlert", game_mode: "gameMode", keep_spotify_playing: "keepSpotifyPlaying",
};

const panel = buildPanel();
document.getElementById("panel-root")!.replaceChildren(panel);

function reflect(s: Settings) {
  document.documentElement.dataset.theme = s.theme || "default";
  panel.querySelectorAll<HTMLButtonElement>(".sp-toggle").forEach((t) => {
    const key = t.dataset.setting!;
    t.setAttribute("aria-checked", String(!!s[CAMEL[key]]));
  });
  setGameModeLock(panel, !!s.gameMode);
  setSpotifyLock(panel, !!s.gameMode || !s.pauseOnAlert);
  const slider = panel.querySelector<HTMLInputElement>('.sp-slider[data-setting="text_scale"]');
  if (slider) slider.value = String(s.textScale ?? 1);
  panel.querySelectorAll<HTMLButtonElement>(".sp-swatch").forEach((sw) => {
    sw.setAttribute("aria-pressed", String(sw.dataset.value === s.theme));
  });
  const master = panel.querySelector<HTMLElement>('.sp-master[data-action="pause"]');
  if (master) master.dataset.paused = String(s.paused);
}

invoke<Settings>("get_settings").then(reflect).catch(() => {
  document.documentElement.dataset.theme = "default";
});

// Show the live count of active Claude Code sessions in the status line; refresh periodically.
async function refreshStatus() {
  try {
    const label = await invoke<string>("get_status");
    const s = panel.querySelector(".sp-status");
    if (s) s.textContent = label;
  } catch { /* ignore */ }
}
refreshStatus();
setInterval(refreshStatus, 5000);

// The window is fixed-size (resizing a transparent WebView2 window flashes); the drawers scroll
// inside it and animate open via CSS — no window resize, so no flash.

async function setSetting(key: string, value: unknown) {
  if (key === "launch_at_login") await invoke("set_launch_at_login", { on: value });
  else await invoke("set_setting", { key, value });
}

// One delegated click handler for the whole panel.
panel.addEventListener("click", async (e) => {
  const el = e.target as HTMLElement;
  const head = el.closest(".sp-drawer-head");
  if (head) {
    const drawer = head.parentElement!;
    const opened = drawer.classList.toggle("open");
    // Scroll the opened drawer into view after the expand animation settles.
    if (opened) setTimeout(() => drawer.scrollIntoView({ behavior: "smooth", block: "nearest" }), 60);
    return;
  }

  const toggle = el.closest<HTMLButtonElement>(".sp-toggle");
  if (toggle) {
    if (toggle.hasAttribute("disabled")) return;
    const on = toggle.getAttribute("aria-checked") !== "true";
    toggle.setAttribute("aria-checked", String(on));
    await setSetting(toggle.dataset.setting!, on);
    if (toggle.dataset.setting === "game_mode") setGameModeLock(panel, on);
    if (toggle.dataset.setting === "game_mode" || toggle.dataset.setting === "pause_on_alert") {
      const gm = panel.querySelector('.sp-toggle[data-setting="game_mode"]')?.getAttribute("aria-checked") === "true";
      const pa = panel.querySelector('.sp-toggle[data-setting="pause_on_alert"]')?.getAttribute("aria-checked") === "true";
      setSpotifyLock(panel, gm || !pa);
    }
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
    const master = panel.querySelector<HTMLElement>('.sp-master[data-action="pause"]');
    if (!master) return;
    const paused = master.dataset.paused !== "true";
    master.dataset.paused = String(paused);
    await invoke("set_paused", { paused });
  } else if (action === "test") { await invoke("trigger_test"); }
  else if (action === "quit") { await invoke("quit_app"); }
  else if (action === "open_config") { await invoke("open_config"); }
});

// Slider is an input event, not click.
panel.addEventListener("input", async (e) => {
  const slider = (e.target as HTMLElement).closest<HTMLInputElement>(".sp-slider");
  if (slider) await setSetting("text_scale", Number(slider.value));
});
