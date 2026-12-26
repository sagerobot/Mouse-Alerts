// The settings, in the window of the chat (`chat.ts`).
import "./settings.css";
import { buildPanel, setGameModeLock, setSpotifyLock, setSoundLock } from "./settings-ui";
import { invoke } from "@tauri-apps/api/core";
import { buildQuickReplyEditor, readQuickReplyEditor, type QuickReplyData } from "./qr-editor";
import { buildUpdatesSection, type UpdateStatus } from "./updates-ui";
import { buildHookSetup, type HookStatus } from "./hook-setup";
import { listen } from "@tauri-apps/api/event";
import { playChime } from "./sound";
import { navigateTo, goBack } from "./panel-nav";
import { feel, pause, setCurves, showSwells, swells, type Curves } from "./swell";
import type { Agent } from "./dock-ui";

type Settings = {
  theme: string; suppressInVscode: boolean; reduceMotion: boolean; textScale: number; bubbleScale: number; buttonScale: number;
  soundEnabled: boolean; soundOnlyWhenAway: boolean; launchAtLogin: boolean; paused: boolean;
  quietHours: boolean; quietFrom: string; quietTo: string; quietPresenting: boolean; closeWhenLeft: boolean;
  /** In seconds since 1970. */
  mutedUntil: number;
  /** Why it is quiet now, if it is one of these. */
  isMuted: boolean; isQuietHour: boolean;
  pauseOnAlert: boolean; exitFullscreenOnAlert: boolean; gameMode: boolean; keepSpotifyPlaying: boolean;
  answerFromBox: boolean;
  alertShortcut: string;
  agentChoices: boolean;
  turns: boolean; lightOnBattery: boolean; mostJobs: string; mostGames: string; tellOdd: boolean; safety: boolean;
  dock: boolean;
  dockMessages: boolean;
  dockUnfolded: boolean;
  ownFaces: string;
  bubbleNames: boolean;
  pcAgent: boolean;
  dockHalves: string; halfFirst: string; halfSecond: string;
  curveStyle: Curves["style"]; curveShape: Curves["shape"]; curveSize: number; curvePull: number;
  suppressOnBackgroundTasks: boolean;
  subagentAlerts: boolean;
  codexCloudEnabled: boolean;
  themeFaithful: boolean;
  soundVolume: number; soundChime: string;
  voice: boolean; voiceName: string; voiceSpeed: number;
};

const CAMEL: Record<string, keyof Settings> = {
  theme: "theme", suppress_in_vscode: "suppressInVscode", reduce_motion: "reduceMotion",
  text_scale: "textScale", bubble_scale: "bubbleScale", button_scale: "buttonScale", voice: "voice", voice_name: "voiceName", voice_speed: "voiceSpeed", sound_enabled: "soundEnabled", sound_only_when_away: "soundOnlyWhenAway",
  launch_at_login: "launchAtLogin",
  pause_on_alert: "pauseOnAlert", exit_fullscreen_on_alert: "exitFullscreenOnAlert", game_mode: "gameMode", keep_spotify_playing: "keepSpotifyPlaying",
  answer_from_box: "answerFromBox",
  quiet_hours: "quietHours", quiet_from: "quietFrom", quiet_to: "quietTo", quiet_presenting: "quietPresenting", close_when_left: "closeWhenLeft",
  alert_shortcut: "alertShortcut",
  agent_choices: "agentChoices",
  turns: "turns", light_on_battery: "lightOnBattery", most_jobs: "mostJobs", most_games: "mostGames", tell_odd: "tellOdd", safety: "safety",
  dock: "dock",
  dock_messages: "dockMessages",
  dock_unfolded: "dockUnfolded",
  own_faces: "ownFaces",
  bubble_names: "bubbleNames",
  pc_agent: "pcAgent",
  dock_halves: "dockHalves", half_first: "halfFirst", half_second: "halfSecond",
  curve_style: "curveStyle", curve_shape: "curveShape", curve_size: "curveSize", curve_pull: "curvePull",
  suppress_on_background_tasks: "suppressOnBackgroundTasks",
  subagent_alerts: "subagentAlerts",
  codex_cloud_enabled: "codexCloudEnabled",
  theme_faithful: "themeFaithful",
  sound_volume: "soundVolume", sound_chime: "soundChime",
};

export const panel = buildPanel();
/** Whether the user has it in front of them. */
const isShown = () => !document.hidden && !panel.closest("[hidden]");
/** Look again at what can change without us; call it when it comes into view. */
export function refreshSettings(): void {
  refreshCodexCloudStatus();
  if (updStatus.state === "available") showUpdates();
}

function reflect(s: Settings) {
  panel.querySelectorAll<HTMLButtonElement>(".sp-toggle").forEach((t) => {
    const key = t.dataset.setting!;
    if (!CAMEL[key]) return;   // skip toggles not backed by the Settings object (e.g. qr_enabled)
    t.setAttribute("aria-checked", String(!!s[CAMEL[key]]));
  });
  setGameModeLock(panel, !!s.gameMode);
  setSpotifyLock(panel, !!s.gameMode || !s.pauseOnAlert);
  setSoundLock(panel, !s.soundEnabled);
  for (const slider of panel.querySelectorAll<HTMLInputElement>(".sp-slider")) {
    slider.value = String(s[CAMEL[slider.dataset.setting!]]);
    showValue(slider);
  }
  for (const select of panel.querySelectorAll<HTMLSelectElement>(".sp-select")) select.value = String(s[CAMEL[select.dataset.setting!]]);
  panel.querySelectorAll<HTMLButtonElement>(".sp-swatch").forEach((sw) => {
    sw.setAttribute("aria-pressed", String(sw.dataset.value === s.theme));
  });
  showQuiet(s);
  drawSample();
  nameHalves();
}

/** The two choices under how a bubble is split. */
function nameHalves() {
  const split = panel.querySelector<HTMLSelectElement>('[data-setting="dock_halves"]')!.value;
  panel.querySelector<HTMLElement>("[data-halves]")!.hidden = split === "both";
  const names = split === "left" ? ["Left half shows", "Right half shows"] : split === "shift" ? ["It shows", "While you hold Shift"] : ["Half by the screen edge shows", "Other half shows"];
  panel.querySelector("[data-shift]")!.textContent = split === "both" ? "The to-do list and new messages together."
    : split === "shift" ? "The whole bubble shows one thing. Hold Shift to see the other." : "Each half can show something else. Hold Shift to see both.";
  names.forEach((name, i) => { panel.querySelector(`[data-half="${i}"]`)!.textContent = name; });
}

// ---- a sample of the curves ----

const sample = panel.querySelector<HTMLElement>("[data-curves-mount]")!;
sample.append(swells);
/** One chat for each of what they tell: something was said, it is finished, it asks and was left. */
const SAMPLE: Agent[] = [
  { doing: "working" as const, unread: 2, tint: 155 }, { doing: "done" as const, unread: 1, tint: 45 }, { doing: "asking" as const, unread: 0, ignored: true, tint: 330 },
].map((a, i) => ({ session: `sample ${i}`, project: "", title: "", since: 0, seen: false, ...a }));

function drawSample() {
  const value = (key: string) => panel.querySelector<HTMLInputElement | HTMLSelectElement>(`[data-setting="${key}"]`)!.value;
  if (!sample.clientWidth || !value("curve_style")) return; // out of sight, or the settings aren't here yet
  setCurves({ style: value("curve_style") as Curves["style"], shape: value("curve_shape") as Curves["shape"], size: Number(value("curve_size")), pull: Number(value("curve_pull")) });
  showSwells(SAMPLE, sample, { isCorner: false, isFlat: true, isRight: false, isLow: true, length: sample.clientWidth, isSample: true });
}
sample.addEventListener("mousemove", (e) => feel([e.clientX, e.clientY]));
sample.addEventListener("mouseleave", () => feel(null));
new IntersectionObserver(([seen]) => {
  pause(!seen.isIntersecting);
  if (seen.isIntersecting) drawSample();
}).observe(sample);
new ResizeObserver(drawSample).observe(sample);

function showValue(slider: HTMLInputElement) {
  panel.querySelector(`.sp-val[data-for="${slider.dataset.setting}"]`)!.textContent = `${Math.round(Number(slider.value) * 100)}%`;
}

function showQuiet(s: Settings) {
  const time = (at: Date) => at.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const [hours, minutes] = s.quietTo.split(":").map(Number);
  panel.querySelector(".sp-hero")!.setAttribute("aria-checked", String(!s.isMuted));
  panel.querySelector<HTMLElement>(".sp-quiet")!.hidden = s.isMuted;
  panel.querySelector(".sp-hero-sub")!.textContent = s.paused ? "Off until you turn them on"
    : s.isMuted ? `Quiet until ${time(new Date(s.mutedUntil * 1000))}`
    : s.isQuietHour ? `Quiet until ${time(new Date(2000, 0, 1, hours, minutes))}, as every day` : "On";
}

/** How many minutes until it is next 8 in the morning. */
function toMorning(now = new Date()): number {
  const morning = new Date(now);
  morning.setHours(8, 0, 0, 0);
  if (morning <= now) morning.setDate(morning.getDate() + 1);
  return Math.ceil((morning.getTime() - now.getTime()) / 60_000);
}

invoke<Settings>("get_settings").then(reflect).catch(console.error);

const qrMount = panel.querySelector<HTMLElement>("[data-qr-mount]")!;
let qrData: QuickReplyData = { enabled: true, default: [], rules: [] };

function renderQr() {
  const editor = buildQuickReplyEditor(qrData);
  editor.dataset.enabled = String(qrData.enabled);
  qrMount.replaceChildren(editor);
}

async function saveQr() {
  const editor = qrMount.querySelector<HTMLElement>(".qr-editor");
  if (editor) {
    const read = readQuickReplyEditor(editor);
    qrData = { ...read, enabled: qrData.enabled };
  }
  await invoke("set_quick_replies", {
    enabled: qrData.enabled,
    default: qrData.default,
    rules: qrData.rules,
  });
}

invoke<QuickReplyData>("get_quick_replies").then((d) => {
  qrData = d;
  renderQr();
  const t = panel.querySelector<HTMLButtonElement>('.sp-toggle[data-setting="qr_enabled"]');
  if (t) t.setAttribute("aria-checked", String(d.enabled));
}).catch(() => {});

// ---- Updates section ----
const updMount = panel.querySelector<HTMLElement>("[data-updates-mount]")!;
let updStatus: UpdateStatus = { enabled: false, currentVersion: "0.0.0", state: "idle" };

function renderUpdates() {
  updMount.replaceChildren(buildUpdatesSection(updStatus));
}

invoke<UpdateStatus>("get_update_status").then((s) => {
  updStatus = s;
  renderUpdates();
}).catch(() => { /* leave disabled default */ });

// Backend found an update on its startup check.
listen<{ version: string; notes: string }>("ma://update-available", (e) => {
  updStatus = { ...updStatus, enabled: true, state: "available", version: e.payload.version, notes: e.payload.notes };
  renderUpdates();
});

// Download progress during install.
listen<number>("ma://update-progress", (e) => {
  updStatus = { ...updStatus, state: "downloading", progress: e.payload };
  renderUpdates();
});

// Tray "Install update" opens the panel to the General page (updates live there now).
function showUpdates() {
  navigateTo(panel, "general");
  setTimeout(() => updMount.scrollIntoView({ behavior: "smooth", block: "nearest" }), 60);
}
listen("ma://focus-updates", showUpdates);

// Changed in the tray, or it got quiet or loud by itself: re-read and reflect.
listen("ma://settings-changed", () => {
  invoke<Settings>("get_settings").then(reflect).catch(() => {});
});

// ---- Local agent hook setup (General drawer) ----
const hookMount = panel.querySelector<HTMLElement>("[data-hook-mount]")!;
function renderHook(status: HookStatus, justChanged = false) {
  hookMount.replaceChildren(buildHookSetup(status, justChanged));
}
invoke<HookStatus>("get_hook_status").then((s) => renderHook(s)).catch(() => renderHook("noHook"));

const codexHookMount = panel.querySelector<HTMLElement>("[data-codex-hook-mount]")!;
function renderCodexHook(status: HookStatus, justChanged = false) {
  codexHookMount.replaceChildren(buildHookSetup(status, justChanged, "codex"));
}
invoke<HookStatus>("get_codex_hook_status").then((s) => renderCodexHook(s)).catch(() => renderCodexHook("noHook"));

const ompMount = panel.querySelector<HTMLElement>("[data-omp-mount]")!;
function renderOmp(status: HookStatus, justChanged = false) {
  ompMount.replaceChildren(buildHookSetup(status, justChanged, "omp"));
}
invoke<HookStatus>("get_omp_status").then((s) => renderOmp(s)).catch(console.error);

async function refreshCodexCloudStatus() {
  const el = panel.querySelector<HTMLElement>("[data-codex-cloud-status]");
  if (!el) return;
  try {
    const status = await invoke<string>("get_codex_cloud_status");
    el.textContent = `Tells you when a cloud task is done. Now: ${status}.`;
  } catch (error) { el.textContent = String(error); }
}
refreshCodexCloudStatus();
setInterval(() => { if (isShown()) refreshCodexCloudStatus(); }, 5000);

async function setSetting(key: string, value: unknown) {
  if (key === "launch_at_login") await invoke("set_launch_at_login", { on: value });
  else await invoke("set_setting", { key, value });
}

// One delegated click handler for the whole panel.
panel.addEventListener("click", async (e) => {
  const el = e.target as HTMLElement;
  if (el.closest("[data-nav-back]")) { goBack(panel); return; }
  const nav = el.closest<HTMLElement>(".sp-nav-row[data-nav]");
  if (nav) { navigateTo(panel, nav.dataset.nav!); return; }

  // Quick-reply enable toggle (not a generic set_setting key).
  const qrToggle = el.closest<HTMLButtonElement>('.sp-toggle[data-setting="qr_enabled"]');
  if (qrToggle) {
    const on = qrToggle.getAttribute("aria-checked") !== "true";
    qrToggle.setAttribute("aria-checked", String(on));
    qrData.enabled = on;
    await saveQr();
    return;
  }

  // Quick-reply editor buttons (add/remove rule + response). Mutate qrData, re-render, save.
  if (el.closest(".qr-editor")) {
    const editor = qrMount.querySelector<HTMLElement>(".qr-editor")!;
    // Sync current input values into qrData before structural edits.
    const read = readQuickReplyEditor(editor);
    qrData = { ...read, enabled: qrData.enabled };

    if (el.closest(".qr-add-rule")) {
      qrData.rules.push({ when_contains: "", responses: [""] });
    } else if (el.closest(".qr-del-rule")) {
      const card = el.closest<HTMLElement>('.qr-card[data-rule]')!;
      const idx = [...editor.querySelectorAll('.qr-card[data-rule]')].indexOf(card);
      if (idx >= 0) qrData.rules.splice(idx, 1);
    } else if (el.closest(".qr-add-response")) {
      const card = el.closest<HTMLElement>(".qr-card")!;
      if (card.hasAttribute("data-default")) qrData.default.push("");
      else {
        const idx = [...editor.querySelectorAll('.qr-card[data-rule]')].indexOf(card);
        if (idx >= 0) qrData.rules[idx].responses.push("");
      }
    } else if (el.closest(".qr-del-response")) {
      const row = el.closest<HTMLElement>(".qr-response-row")!;
      const card = el.closest<HTMLElement>(".qr-card")!;
      const rIdx = [...card.querySelectorAll(".qr-response-row")].indexOf(row);
      if (card.hasAttribute("data-default")) qrData.default.splice(rIdx, 1);
      else {
        const idx = [...editor.querySelectorAll('.qr-card[data-rule]')].indexOf(card);
        if (idx >= 0) qrData.rules[idx].responses.splice(rIdx, 1);
      }
    } else {
      return; // click inside the editor but not on a button — let inputs behave normally
    }
    renderQr();
    await saveQr();
    return;
  }

  const toggle = el.closest<HTMLButtonElement>(".sp-toggle");
  if (toggle) {
    if (toggle.hasAttribute("disabled")) return;
    const on = toggle.getAttribute("aria-checked") !== "true";
    toggle.setAttribute("aria-checked", String(on));
    await setSetting(toggle.dataset.setting!, on);
    if (toggle.dataset.setting === "game_mode") setGameModeLock(panel, on);
    if (toggle.dataset.setting === "sound_enabled") setSoundLock(panel, !on);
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
    drawSample();
    await setSetting("theme", theme);
    return;
  }

  const action = el.closest<HTMLElement>("[data-action]")?.dataset.action;
  const quiet = el.closest<HTMLElement>("[data-quiet]")?.dataset.quiet;
  if (quiet) { await invoke("set_quiet", { minutes: quiet === "morning" ? toMorning() : Number(quiet) }); }
  else if (action === "pause") {
    const isOn = panel.querySelector(".sp-hero")!.getAttribute("aria-checked") === "true";
    await invoke("set_quiet", { minutes: isOn ? -1 : 0 }); // it answers with `ma://settings-changed`
  } else if (action === "test") { await invoke("trigger_test"); }
  else if (action === "quit") { await invoke("quit_app"); }
  else if (action === "open_config") { await invoke("open_config"); }
  else if (action === "show_welcome") { await invoke("show_welcome"); }
  else if (action === "update_check") {
    updStatus = { ...updStatus, state: "checking" };
    renderUpdates();
    try {
      updStatus = await invoke<UpdateStatus>("check_for_update");
    } catch {
      updStatus = { ...updStatus, state: "error" };
    }
    renderUpdates();
  } else if (action === "update_install") {
    updStatus = { ...updStatus, state: "downloading", progress: 0 };
    renderUpdates();
    try {
      await invoke("install_update");
    } catch {
      updStatus = { ...updStatus, state: "failed" };
    }
    renderUpdates();
  } else if (action === "preview_chime") {
    const vol = Number(panel.querySelector<HTMLInputElement>('.sp-slider[data-setting="sound_volume"]')?.value ?? 0.6);
    const chime = panel.querySelector<HTMLSelectElement>('.sp-select[data-setting="sound_chime"]')?.value ?? "chime";
    playChime(chime, vol);
  } else if (action === "setup_hook") {
    try {
      const s = await invoke<HookStatus>("setup_hook");
      renderHook(s, true);
    } catch (e) {
      renderHook("noHook");
      console.error(e);
    }
  } else if (action === "remove_hook") {
    try {
      const s = await invoke<HookStatus>("remove_hook");
      renderHook(s, true);
    } catch (e) {
      console.error(e);
    }
  } else if (action === "setup_omp" || action === "remove_omp") {
    invoke<HookStatus>(action).then((s) => renderOmp(s, true)).catch(console.error);
  } else if (action === "setup_codex_hook") {
    try {
      const s = await invoke<HookStatus>("setup_codex_hook");
      renderCodexHook(s, true);
    } catch (e) {
      renderCodexHook("noHook");
      console.error(e);
    }
  } else if (action === "remove_codex_hook") {
    try {
      const s = await invoke<HookStatus>("remove_codex_hook");
      renderCodexHook(s, true);
    } catch (e) {
      console.error(e);
    }
  }
});

panel.addEventListener("input", async (e) => {
  const slider = (e.target as HTMLElement).closest<HTMLInputElement>(".sp-slider");
  if (!slider) return;
  showValue(slider);
  if (slider.dataset.setting!.startsWith("curve_")) drawSample();
  await setSetting(slider.dataset.setting!, Number(slider.value));
});

panel.addEventListener("change", async (e) => {
  const select = (e.target as HTMLElement).closest<HTMLSelectElement>(".sp-select");
  if (select?.dataset.setting!.startsWith("curve_")) drawSample();
  if (select?.dataset.setting === "dock_halves") nameHalves();
  if (select) { await setSetting(select.dataset.setting!, select.value); return; }
  // Editing a trigger/response text field: persist on change (fires on blur/Enter).
  if ((e.target as HTMLElement).closest(".qr-editor")) { await saveQr(); }
});
