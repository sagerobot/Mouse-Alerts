import "./theme.css";
import "./settings.css";
import { buildPanel, setGameModeLock, setSpotifyLock, setSoundLock } from "./settings-ui";
import { invoke } from "@tauri-apps/api/core";
import { buildQuickReplyEditor, readQuickReplyEditor, type QuickReplyData } from "./qr-editor";
import { applyEnabledState, buildAiCard, readAiCard, type AiData } from "./ai-settings";
import { buildBenchCard, buildBenchPanel, type BenchResult } from "./benchmark-ui";
import { buildUpdatesSection, type UpdateStatus } from "./updates-ui";
import { buildHookSetup, type HookStatus } from "./hook-setup";
import { listen } from "@tauri-apps/api/event";
import { playChime } from "./sound";

type Settings = {
  theme: string; suppressInVscode: boolean; reduceMotion: boolean; textScale: number;
  soundEnabled: boolean; soundOnlyWhenAway: boolean; launchAtLogin: boolean; paused: boolean;
  pauseOnAlert: boolean; exitFullscreenOnAlert: boolean; gameMode: boolean; keepSpotifyPlaying: boolean;
  answerFromBox: boolean;
  suppressOnBackgroundTasks: boolean;
  themeFaithful: boolean;
  soundVolume: number; soundChime: string;
};

const CAMEL: Record<string, keyof Settings> = {
  theme: "theme", suppress_in_vscode: "suppressInVscode", reduce_motion: "reduceMotion",
  text_scale: "textScale", sound_enabled: "soundEnabled", sound_only_when_away: "soundOnlyWhenAway",
  launch_at_login: "launchAtLogin",
  pause_on_alert: "pauseOnAlert", exit_fullscreen_on_alert: "exitFullscreenOnAlert", game_mode: "gameMode", keep_spotify_playing: "keepSpotifyPlaying",
  answer_from_box: "answerFromBox",
  suppress_on_background_tasks: "suppressOnBackgroundTasks",
  theme_faithful: "themeFaithful",
  sound_volume: "soundVolume", sound_chime: "soundChime",
};

const panel = buildPanel();
document.getElementById("panel-root")!.replaceChildren(panel);

function reflect(s: Settings) {
  document.documentElement.dataset.theme = s.theme || "default";
  panel.querySelectorAll<HTMLButtonElement>(".sp-toggle").forEach((t) => {
    const key = t.dataset.setting!;
    if (!CAMEL[key]) return;   // skip toggles not backed by the Settings object (e.g. qr_enabled)
    t.setAttribute("aria-checked", String(!!s[CAMEL[key]]));
  });
  setGameModeLock(panel, !!s.gameMode);
  setSpotifyLock(panel, !!s.gameMode || !s.pauseOnAlert);
  setSoundLock(panel, !s.soundEnabled);
  const slider = panel.querySelector<HTMLInputElement>('.sp-slider[data-setting="text_scale"]');
  if (slider) slider.value = String(s.textScale ?? 1);
  const vol = panel.querySelector<HTMLInputElement>('.sp-slider[data-setting="sound_volume"]');
  if (vol) vol.value = String(s.soundVolume ?? 0.6);
  const chime = panel.querySelector<HTMLSelectElement>('.sp-select[data-setting="sound_chime"]');
  if (chime) chime.value = s.soundChime ?? "chime";
  panel.querySelectorAll<HTMLButtonElement>(".sp-swatch").forEach((sw) => {
    sw.setAttribute("aria-pressed", String(sw.dataset.value === s.theme));
  });
  const master = panel.querySelector<HTMLElement>('.sp-master[data-action="pause"]');
  if (master) master.dataset.paused = String(s.paused);
}

invoke<Settings>("get_settings").then(reflect).catch(() => {
  document.documentElement.dataset.theme = "default";
});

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
}).catch(() => {});

// ---- AI suggestions card (Quick Replies drawer) ----
// Pure builder/reader live in ai-settings.ts; all invoke() wiring is here. Change events save
// and toggle the greyed-out state IN PLACE (applyEnabledState) — they never rebuild the card,
// because mountAiCard's ai_list_models round-trip can take seconds (offline server) and a late
// replaceChildren would rebuild from stale data, silently discarding whatever the user typed
// meanwhile. mountAiCard() re-runs ONLY on the explicit refresh button (guarded by aiMountSeq
// so a stale slow mount can't clobber a newer one). Note for Task 14: mountAiCard can still run
// more than once, so keep listen() calls OUT of it — a listener registered inside would stack a
// new subscription on every refresh.
const aiMount = panel.querySelector<HTMLElement>("[data-ai-mount]");
let aiMountSeq = 0;

// Benchmark result cards stream in over ma://benchmark, keyed by model. mountAiCard can re-run
// (refresh button), so the listener is registered ONCE at module scope and re-pointed at the
// current mount's .bench-results div/card map — never inside mountAiCard, or re-mounts would
// stack duplicate subscriptions.
let currentResults: HTMLElement | null = null;
let currentBenchCards = new Map<string, HTMLElement>();

listen<BenchResult>("ma://benchmark", (e) => {
  if (!currentResults) return;
  const el = buildBenchCard(e.payload);
  const prev = currentBenchCards.get(e.payload.model);
  if (prev) prev.replaceWith(el); else currentResults.appendChild(el);
  currentBenchCards.set(e.payload.model, el);
});

async function mountAiCard() {
  if (!aiMount) return;
  const seq = ++aiMountSeq;
  const qr = await invoke<any>("get_quick_replies");
  if (seq !== aiMountSeq) return;
  const data: AiData = {
    enabled: qr.ai.enabled, baseUrl: qr.ai.baseUrl, model: qr.ai.model, apiKey: qr.ai.apiKey,
    judgeBaseUrl: qr.judge.baseUrl, judgeModel: qr.judge.model, judgeApiKey: qr.judge.apiKey,
  };
  let models: string[] = [];
  try { models = await invoke<string[]>("ai_list_models"); } catch { /* server down: empty list */ }
  if (seq !== aiMountSeq) return;
  const card = buildAiCard(data, models);
  aiMount.replaceChildren(card);

  const benchMount = card.querySelector<HTMLElement>("[data-bench-mount]")!;
  const benchPanel = buildBenchPanel(models);
  benchMount.replaceChildren(benchPanel);
  currentResults = benchPanel.querySelector<HTMLElement>(".bench-results")!;
  currentBenchCards = new Map();

  benchPanel.querySelector(".bench-run")!.addEventListener("click", () => {
    const picked = [...benchPanel.querySelectorAll<HTMLInputElement>(".bench-model:checked")].map((i) => i.value);
    if (!picked.length) return;
    currentResults!.replaceChildren();
    currentBenchCards.clear();
    invoke("run_benchmark", {
      models: picked,
      useJudge: benchPanel.querySelector<HTMLInputElement>(".bench-judge")!.checked,
    }).catch(() => {});
  });

  benchPanel.querySelector(".bench-results")!.addEventListener("click", (ev) => {
    const btn = (ev.target as HTMLElement).closest<HTMLButtonElement>(".bench-use");
    if (!btn) return;
    const sel = card.querySelector<HTMLSelectElement>(".ai-model")!;
    sel.value = btn.dataset.model ?? "";
    sel.dispatchEvent(new Event("change", { bubbles: true }));
  });

  card.addEventListener("change", async () => {
    const d = readAiCard(card);
    // Grey in place — buildAiCard renders the same disabled state from data on a fresh mount,
    // so the two paths agree.
    applyEnabledState(card, d.enabled);
    await invoke("set_ai_settings", {
      enabled: d.enabled, baseUrl: d.baseUrl, model: d.model, apiKey: d.apiKey,
      judgeBaseUrl: d.judgeBaseUrl, judgeModel: d.judgeModel, judgeApiKey: d.judgeApiKey,
    }).catch(() => {});
  });
  card.querySelector(".ai-refresh")?.addEventListener("click", () => mountAiCard());
  card.querySelector(".ai-test")?.addEventListener("click", async () => {
    const status = card.querySelector<HTMLElement>(".ai-status")!;
    status.removeAttribute("data-err");
    status.textContent = "testing…";
    try {
      status.textContent = "✓ " + (await invoke<string>("ai_test_connection"));
    } catch (e) {
      status.dataset.err = "1";
      status.textContent = String(e);
    }
  });
}
mountAiCard().catch(() => {});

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

// Tray "Install update" opens the panel to this drawer.
listen("ma://focus-updates", () => {
  const drawer = updMount.closest<HTMLElement>(".sp-drawer");
  if (drawer && !drawer.classList.contains("open")) drawer.classList.add("open");
  setTimeout(() => drawer?.scrollIntoView({ behavior: "smooth", block: "nearest" }), 60);
});

// ---- Claude Code hook setup (General drawer) ----
const hookMount = panel.querySelector<HTMLElement>("[data-hook-mount]")!;
function renderHook(status: HookStatus, justChanged = false) {
  hookMount.replaceChildren(buildHookSetup(status, justChanged));
}
invoke<HookStatus>("get_hook_status").then((s) => renderHook(s)).catch(() => renderHook("noHook"));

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
    const master = panel.querySelector<HTMLElement>('.sp-master[data-action="pause"]');
    if (!master) return;
    const paused = master.dataset.paused !== "true";
    master.dataset.paused = String(paused);
    await invoke("set_paused", { paused });
  } else if (action === "test") { await invoke("trigger_test"); }
  else if (action === "quit") { await invoke("quit_app"); }
  else if (action === "open_config") { await invoke("open_config"); }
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
  }
});

// Slider is an input event, not click.
panel.addEventListener("input", async (e) => {
  const slider = (e.target as HTMLElement).closest<HTMLInputElement>(".sp-slider");
  if (slider) await setSetting(slider.dataset.setting!, Number(slider.value));
});

panel.addEventListener("change", async (e) => {
  const sel = (e.target as HTMLElement).closest<HTMLSelectElement>('.sp-select[data-setting="qr_button"]');
  if (sel) { qrData.button = sel.value; await saveQr(); return; }
  const chimeSel = (e.target as HTMLElement).closest<HTMLSelectElement>('.sp-select[data-setting="sound_chime"]');
  if (chimeSel) { await setSetting("sound_chime", chimeSel.value); return; }
  // Editing a trigger/response text field: persist on change (fires on blur/Enter).
  if ((e.target as HTMLElement).closest(".qr-editor")) { await saveQr(); }
});
