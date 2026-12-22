// The settings, in the window of the chat (`chat.ts`).
import "./settings.css";
import { buildPanel, setGameModeLock, setSpotifyLock, setSoundLock, aiCardView, type AiPillState } from "./settings-ui";
import { invoke } from "@tauri-apps/api/core";
import { buildQuickReplyEditor, readQuickReplyEditor, type QuickReplyData } from "./qr-editor";
import { buildAiDrawerCard } from "./ai-settings";
import { buildUpdatesSection, type UpdateStatus } from "./updates-ui";
import { buildHookSetup, type HookStatus } from "./hook-setup";
import { listen } from "@tauri-apps/api/event";
import { playChime } from "./sound";
import { navigateTo, goBack } from "./panel-nav";

type Settings = {
  theme: string; suppressInVscode: boolean; reduceMotion: boolean; textScale: number;
  soundEnabled: boolean; soundOnlyWhenAway: boolean; launchAtLogin: boolean; paused: boolean;
  pauseOnAlert: boolean; exitFullscreenOnAlert: boolean; gameMode: boolean; keepSpotifyPlaying: boolean;
  answerFromBox: boolean;
  agentChoices: boolean;
  dock: boolean;
  dockMessages: boolean;
  dockHalves: string;
  suppressOnBackgroundTasks: boolean;
  subagentAlerts: boolean;
  codexCloudEnabled: boolean;
  themeFaithful: boolean;
  soundVolume: number; soundChime: string;
};

const CAMEL: Record<string, keyof Settings> = {
  theme: "theme", suppress_in_vscode: "suppressInVscode", reduce_motion: "reduceMotion",
  text_scale: "textScale", sound_enabled: "soundEnabled", sound_only_when_away: "soundOnlyWhenAway",
  launch_at_login: "launchAtLogin",
  pause_on_alert: "pauseOnAlert", exit_fullscreen_on_alert: "exitFullscreenOnAlert", game_mode: "gameMode", keep_spotify_playing: "keepSpotifyPlaying",
  answer_from_box: "answerFromBox",
  agent_choices: "agentChoices",
  dock: "dock",
  dock_messages: "dockMessages",
  dock_halves: "dockHalves",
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
  refreshAiCard();
  refreshCodexCloudStatus();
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
  const chime = panel.querySelector<HTMLSelectElement>('.sp-select[data-setting="sound_chime"]');
  if (chime) chime.value = s.soundChime ?? "chime";
  const halves = panel.querySelector<HTMLSelectElement>('.sp-select[data-setting="dock_halves"]');
  if (halves) halves.value = s.dockHalves ?? "edge";
  panel.querySelectorAll<HTMLButtonElement>(".sp-swatch").forEach((sw) => {
    sw.setAttribute("aria-pressed", String(sw.dataset.value === s.theme));
  });
  panel.dataset.paused = String(s.paused);
  syncPaused();
}

function showValue(slider: HTMLInputElement) {
  panel.querySelector(`.sp-val[data-for="${slider.dataset.setting}"]`)!.textContent = `${Math.round(Number(slider.value) * 100)}%`;
}

function syncPaused() {
  const isPaused = panel.dataset.paused === "true";
  panel.querySelector(".sp-hero")!.setAttribute("aria-checked", String(!isPaused));
  panel.querySelector(".sp-hero-sub")!.textContent = isPaused ? "Paused. No box will show." : "On";
}

invoke<Settings>("get_settings").then(reflect).catch(console.error);

const qrMount = panel.querySelector<HTMLElement>("[data-qr-mount]")!;
let qrData: QuickReplyData = { enabled: true, button: "mb5", default: [], rules: [] };

function renderQr() {
  const editor = buildQuickReplyEditor(qrData);
  editor.dataset.enabled = String(qrData.enabled);
  editor.dataset.button = qrData.button;
  qrMount.replaceChildren(editor);
}

async function saveQr() {
  const editor = qrMount.querySelector<HTMLElement>(".qr-editor");
  if (editor) {
    const read = readQuickReplyEditor(editor);
    qrData = { ...read, enabled: qrData.enabled, button: qrData.button };
  }
  await invoke("set_quick_replies", {
    enabled: qrData.enabled,
    button: qrData.button,
    default: qrData.default,
    rules: qrData.rules,
  });
}

invoke<QuickReplyData>("get_quick_replies").then((d) => {
  qrData = d;
  renderQr();
  // reflect enable toggle + button select
  const t = panel.querySelector<HTMLButtonElement>('.sp-toggle[data-setting="qr_enabled"]');
  if (t) t.setAttribute("aria-checked", String(d.enabled));
  const sel = panel.querySelector<HTMLSelectElement>('.sp-select[data-setting="qr_button"]');
  if (sel) sel.value = d.button;
  const enhanceToggle = panel.querySelector<HTMLButtonElement>('.sp-toggle[data-setting="enhance_enabled"]');
  if (enhanceToggle) enhanceToggle.setAttribute("aria-checked", String(!!d.enhance?.enabled));
}).catch(() => {});

// ---- AI drawer stub: enable toggle + door to the dedicated window ----
async function mountAiDrawer() {
  const mount = panel.querySelector<HTMLElement>("[data-ai-mount]");
  if (!mount) return;
  const qr = await invoke<any>("get_quick_replies");
  const card = buildAiDrawerCard(qr.ai.enabled);
  mount.replaceChildren(card);
  card.querySelector(".ai-enabled")!.addEventListener("change", async (ev) => {
    const enabled = (ev.target as HTMLInputElement).checked;
    const q = await invoke<any>("get_quick_replies"); // pass other fields through unchanged
    await invoke("set_ai_settings", {
      enabled, baseUrl: q.ai.baseUrl, model: q.ai.model, apiKey: q.ai.apiKey,
      judgeBaseUrl: q.judge.baseUrl, judgeModel: q.judge.model, judgeApiKey: q.judge.apiKey,
    }).catch(() => {});
  });
  card.querySelector(".ai-open")!.addEventListener("click", () => invoke("show_ai_window"));
}
mountAiDrawer();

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
  updStatus = { ...updStatus, state: e.payload >= 100 ? "ready" : "downloading", progress: e.payload };
  renderUpdates();
});

// Tray "Install update" opens the panel to the General page (updates live there now).
listen("ma://focus-updates", () => {
  navigateTo(panel, "general");
  setTimeout(() => updMount.scrollIntoView({ behavior: "smooth", block: "nearest" }), 60);
});

// Tray-originated setting change (currently just Game mode) — re-read and reflect.
listen("ma://settings-changed", () => {
  invoke<Settings>("get_settings").then(reflect).catch(() => {});
});

// ---- Local agent hook setup (General drawer) ----
const hookMount = panel.querySelector<HTMLElement>("[data-hook-mount]")!;
function renderHook(status: HookStatus, justChanged = false) {
  hookMount.replaceChildren(buildHookSetup(status, justChanged));
}
invoke<HookStatus>("get_hook_status").then((s) => renderHook(s)).catch(() => renderHook("noHook"));

// ---- Local AI status card (home body) ----
// True while a start_local_ai click is in flight: suppresses the 3s poll from clobbering the
// transient "Starting..." button and re-arming it mid-start (which could double-start).
let aiStartInFlight = false;

function applyAiCard(s: AiPillState) {
  if (aiStartInFlight) return;
  const card = panel.querySelector<HTMLElement>(".sp-ai-card");
  if (!card) return;
  const v = aiCardView(s);
  card.dataset.state = v.state;
  card.dataset.startable = String(v.startable);
  card.title = v.title;
  const status = card.querySelector<HTMLElement>(".sp-ai-status");
  if (status) status.textContent = v.statusWord;
  const startBtn = card.querySelector<HTMLElement>(".sp-ai-start");
  if (startBtn) startBtn.textContent = "Start"; // self-heal after a prior "Starting..."/"Failed"
}

function refreshAiCard() {
  invoke<AiPillState>("probe_local_ai").then(applyAiCard).catch(() => {});
}

// Click Start (offline + local LM Studio) to launch the server; re-probe after.
panel.querySelector<HTMLElement>(".sp-ai-start")?.addEventListener("click", async () => {
  const card = panel.querySelector<HTMLElement>(".sp-ai-card");
  const startBtn = panel.querySelector<HTMLElement>(".sp-ai-start");
  if (!card || card.dataset.startable !== "true" || aiStartInFlight) return;
  if (startBtn) startBtn.textContent = "Starting...";
  aiStartInFlight = true;
  try {
    await invoke("start_local_ai");
    aiStartInFlight = false;
    refreshAiCard(); // success: reflect the now-running server promptly
  } catch {
    if (startBtn) startBtn.textContent = "Failed";
    aiStartInFlight = false; // let the next visible poll (<=3s) reset the button
  }
});

refreshAiCard();
setInterval(() => { if (isShown()) refreshAiCard(); }, 3000);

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
    qrData = { ...read, enabled: qrData.enabled, button: qrData.button };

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
    await setSetting("theme", theme);
    return;
  }

  const action = el.closest<HTMLElement>("[data-action]")?.dataset.action;
  if (action === "pause") {
    const paused = panel.dataset.paused !== "true";
    panel.dataset.paused = String(paused);
    syncPaused();
    await invoke("set_paused", { paused });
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
      updStatus = { ...updStatus, state: "error" };
    }
    renderUpdates();
  } else if (action === "update_restart") {
    await invoke("restart_app");
  } else if (action === "update_later") {
    updStatus = { ...updStatus, state: "available" };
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
  await setSetting(slider.dataset.setting!, Number(slider.value));
});

panel.addEventListener("change", async (e) => {
  const sel = (e.target as HTMLElement).closest<HTMLSelectElement>('.sp-select[data-setting="qr_button"]');
  if (sel) { qrData.button = sel.value; await saveQr(); return; }
  const other = (e.target as HTMLElement).closest<HTMLSelectElement>('.sp-select:is([data-setting="sound_chime"], [data-setting="dock_halves"])');
  if (other) { await setSetting(other.dataset.setting!, other.value); return; }
  // Editing a trigger/response text field: persist on change (fires on blur/Enter).
  if ((e.target as HTMLElement).closest(".qr-editor")) { await saveQr(); }
});
