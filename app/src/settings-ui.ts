// Pure builder for the settings panel. Controls carry data-setting/data-type/data-action;
// settings.ts binds them generically. No behavior here.
const THEMES = ["default", "glass", "brutal", "terminal", "panel", "vscode", "claude"];
const THEME_LABEL: Record<string, string> = {
  default: "Default", glass: "Glass", brutal: "Brutalist", terminal: "Terminal", panel: "Panel",
  vscode: "VS Code", claude: "Claude",
};

function toggle(setting: string): string {
  return `<button class="sp-toggle" role="switch" data-setting="${setting}" data-type="toggle"></button>`;
}
// A small hover-info marker. Uses the native title tooltip so it is never clipped by the
// (small, scrollable) panel window. All text is hard-coded here — no untrusted input — and
// deliberately avoids " and < > so it is safe inside the attribute.
function info(text: string): string {
  return ` <span class="sp-info" title="${text}" aria-label="${text}">&#9432;</span>`;
}
function row(label: string, control: string, tip?: string): string {
  return `<div class="sp-row"><span class="sp-row-label">${label}${tip ? info(tip) : ""}</span>${control}</div>`;
}

const TIPS = {
  app: "Mouse Alerts pops a small box near your cursor when Claude Code needs you — to approve a command, answer a question, or because it finished and is waiting.",
  status: "How many Claude Code sessions have asked for your attention in the last few minutes.",
  alerts: "The master switch. When off, no alert boxes appear at all and Mouse Alerts stays quiet until you turn it back on.",
  sound: "Play a short chime when an alert appears, so you notice even if you have looked away from the screen.",
  vscode: "Skip the pop-up while you are already looking at that agent: its project's VS Code window, or its OMP terminal tab. Leave this off to always get the box.",
  ompSetup: "Add the Mouse Alerts extension to OMP (in ~/.omp/agent/extensions/mouse-alerts): a box when OMP is done, asks a question or needs an approval, and your reply goes back to it. Restart OMP sessions after changing this.",
  theme: "Pick how the alert boxes and this panel look. Click a swatch to apply it instantly.",
  test: "Pop a sample alert so you can check the current theme, colours and text size.",
  textSize: "Make the text in the alert boxes bigger or smaller — handy if the default is hard to read.",
  reduceMotion: "Turn off the pulsing glow and spinning border on alerts. It also turns off automatically if your system has reduce-motion enabled.",
  onlyAway: "Only chime when you are not already focused on the project's window, so it stays quiet when you are right there watching.",
  launch: "Start Mouse Alerts automatically each time you sign in to Windows, so it is always ready.",
  patterns: "Opens the config file where you can customise which commands get flagged as risky. For advanced users.",
  quit: "Close Mouse Alerts completely. You will not get any alerts until you start it again.",
  pauseOnAlert: "When you click OK on a waiting or question alert, pause whatever video or music is playing so you can focus on Claude.",
  exitFullscreenOnAlert: "When you click OK on a waiting or question alert, drop the fullscreen video out of fullscreen so it stops covering your screen.",
  gameMode: "Playing a game? Alerts never pause media or touch your fullscreen window while this is on (the Focus page's pause and exit-fullscreen options are ignored, and AI reply suggestions pause to keep the GPU free).",
  keepSpotifyPlaying: "Leave Spotify playing when an alert pauses media — only a video or other player gets paused, your music keeps going. Turn off to pause Spotify too.",
  answerFromBox: "When Claude Code or OMP asks you something, pick or type the answer in the box and it goes straight back. Turn this off to see questions there but answer them in the terminal.",
  suppressBg: "Silence the 'waiting for you' alert when Claude only paused to wait on a background task it started. You'll still be alerted when it actually needs you. (Requires a recent Claude Code.)",
  subagents: "Off: only the agent you are talking to can pop a box. If a helper it started needs permission, that waits in the terminal without telling you, so turn this on if your helpers get stuck.",
  quickReplies: "Press your side mouse button in VS Code to pop canned replies near the cursor; click one to type it and send. Set which replies appear based on Claude's last message.",
  dock: "A bubble for each Claude Code and OMP session: working, needs you, or finished. They stay hidden until you push the mouse to the edge. A small curve shows there while someone is waiting for you. Point at one to see what it is doing, click it to read and write in its chat, right-click it to send a quick message, drag them to another edge. They work over fullscreen videos and stay out of fullscreen games. Sessions show up once they have been restarted.",
  dockMessages: "Each message pops up beside its agent's bubble for a few seconds. Point at it to mark it as read, click it for the whole chat. Off: only the answer to something you wrote pops up. Either way, the number on the bubble counts what you haven't seen, and pointing at the bubble lists it.",
  agentChoices: "Asks Claude Code and OMP to end a question to you with a few short replies, which the box turns into buttons. It adds a short instruction to each session and no extra AI requests. Applies to sessions you start after changing it.",
  updates: "Check for a newer version of Mouse Alerts and install it. Your app tells you when one is available.",
  faithful: "Theme faithful: use the theme's single accent color instead of the per-type category colors. Off = colorful (git/run/edit each have their own color).",
  volume: "How loud the alert chime plays. Slide to the left to make it quieter.",
  chime: "Which sound plays when an alert appears. Click Preview to hear the selected one.",
  hookSetup: "Register Mouse Alerts with Claude Code (writes the hook into ~/.claude/settings.json) so alerts fire, and add the small plugin in ~/.claude/skills/mouse-alerts that lets you reply from the box. One click instead of editing JSON. Restart Claude Code sessions after changing this.",
  codexHookSetup: "Register Mouse Alerts with the Codex CLI and VS Code extension (writes ~/.codex/hooks.json). Codex shares this configuration across both surfaces; review the hook with /hooks after setup.",
  codexCloud: "Poll your signed-in Codex CLI for cloud tasks and alert when a task completes, fails, or needs input. This uses the experimental 'codex cloud list --json' command every 30 seconds.",
  aiSuggest: "Suggest quick-reply text from a local (or OpenAI-compatible) model server, based on Claude's last message, in addition to the rules above. Configure models and run benchmarks in the AI window.",
  enhancePrompt: "Clarify vague prompts with the local AI before sending",
};

// ---- inline icons (24x24, currentColor) ----
const STROKE = `fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"`;
const ICONS: Record<string, string> = {
  bell: `<svg viewBox="0 0 24 24" ${STROKE}><path d="M6 8a6 6 0 0 1 12 0c0 7 3 8 3 8H3s3-1 3-8"/><path d="M10.3 21a1.9 1.9 0 0 0 3.4 0"/></svg>`,
  speaker: `<svg viewBox="0 0 24 24" ${STROKE}><polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.5 8.5a5 5 0 0 1 0 7"/><path d="M18.5 5.5a9 9 0 0 1 0 13"/></svg>`,
  wave: `<svg viewBox="0 0 24 24" ${STROKE}><path d="M3 10v4"/><path d="M7 7v10"/><path d="M11 4v16"/><path d="M15 7v10"/><path d="M19 10v4"/></svg>`,
  vscode: `<svg viewBox="0 0 24 24" fill="currentColor" stroke="none"><path d="M17 3 8.2 10.8 4.2 7.7 2 8.8v6.4l2.2 1.1 4-3.1L17 21l5-2V5l-5-2zm0 4.9v8.2L11.1 12 17 7.9z"/></svg>`,
  gamepad: `<svg viewBox="0 0 24 24" ${STROKE}><path d="M6 11h4"/><path d="M8 9v4"/><circle cx="15.5" cy="10" r="1"/><circle cx="18" cy="13" r="1"/><path d="M17.3 6H6.7a4.7 4.7 0 0 0-4.6 5.6l.8 4.3A2.9 2.9 0 0 0 7.8 17.4L9.4 16h5.2l1.6 1.4a2.9 2.9 0 0 0 4.9-1.5l.8-4.3A4.7 4.7 0 0 0 17.3 6z"/></svg>`,
  palette: `<svg viewBox="0 0 24 24" ${STROKE}><path d="M12 3a9 9 0 1 0 0 18 2 2 0 0 0 2-2v-1a2 2 0 0 1 2-2h1a4 4 0 0 0 4-4c0-5-4-9-9-9z"/><circle cx="7.5" cy="11" r="1"/><circle cx="10.5" cy="7.5" r="1"/><circle cx="15" cy="8.5" r="1"/></svg>`,
  target: `<svg viewBox="0 0 24 24" ${STROKE}><circle cx="12" cy="12" r="7"/><path d="M12 2v4"/><path d="M12 18v4"/><path d="M2 12h4"/><path d="M18 12h4"/></svg>`,
  chat: `<svg viewBox="0 0 24 24" ${STROKE}><path d="M21 11.5a8.4 8.4 0 0 1-8.5 8.4 8.6 8.6 0 0 1-3.6-.8L3 21l1.9-5.9a8.4 8.4 0 1 1 16.1-3.6z"/></svg>`,
  gear: `<svg viewBox="0 0 24 24" ${STROKE}><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.9l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.9-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1-1.6 1.7 1.7 0 0 0-1.9.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.9 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.6-1 1.7 1.7 0 0 0-.3-1.9l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.9.3h.1a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5h.1a1.7 1.7 0 0 0 1.9-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.9v.1a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/></svg>`,
  power: `<svg viewBox="0 0 24 24" ${STROKE}><path d="M12 2v9"/><path d="M18.4 6.6a9 9 0 1 1-12.8 0"/></svg>`,
  chip: `<svg viewBox="0 0 24 24" ${STROKE}><rect x="7" y="7" width="10" height="10" rx="2"/><path d="M9 3v2M12 3v2M15 3v2M9 19v2M12 19v2M15 19v2M3 9h2M3 12h2M3 15h2M19 9h2M19 12h2M19 15h2"/></svg>`,
};
function ico(name: string, colorCls: string): string {
  return `<span class="sp-ico ${colorCls}">${ICONS[name]}</span>`;
}
function card(icon: string, colorCls: string, label: string, control: string, extraCls = "", tip?: string): string {
  return `<div class="sp-card${extraCls ? " " + extraCls : ""}">${ico(icon, colorCls)}<span class="sp-card-label">${label}${tip ? info(tip) : ""}</span>${control}</div>`;
}
// The Local AI status card (home). data-state / data-startable + the status word are driven
// live from settings.ts (aiCardView): blue "online" when reachable, a Start button when an
// offline LM Studio can be launched, a muted "offline" otherwise. Hidden when AI is disabled.
function aiCard(): string {
  return `<div class="sp-card sp-ai-card" data-state="hidden" data-startable="false">` +
    ico("chip", "sp-c-code") +
    `<span class="sp-card-label">Local AI</span>` +
    `<button class="sp-ai-start" type="button">Start</button>` +
    `<span class="sp-ai-status"></span>` +
    `</div>`;
}
function navRow(id: string, icon: string, colorCls: string, label: string): string {
  return `<button class="sp-nav-row" data-nav="${id}">${ico(icon, colorCls)}<span class="sp-nav-label">${label}</span><span class="sp-chevron">›</span></button>`;
}
function page(id: string, title: string, body: string): string {
  return `<section class="sp-view" data-page="${id}"><div class="sp-page-head"><button class="sp-back" data-nav-back aria-label="Back">‹</button><span class="sp-page-title">${title}</span></div><div class="sp-page-body">${body}</div></section>`;
}

// The five sections behind the nav rows (consolidated from the old seven drawers).
const PAGES: { id: string; title: string; icon: string; color: string; body: string }[] = [
  { id: "appearance", title: "Appearance", icon: "palette", color: "sp-c-media", body:
      `<div class="sp-row sp-row-col"><span class="sp-row-label">Theme${info(TIPS.theme)}</span>` +
      `<div class="sp-swatches" data-setting="theme" data-type="swatches">` +
      THEMES.map((t) => `<button class="sp-swatch" data-value="${t}" title="${THEME_LABEL[t]}"><span class="sp-swatch-prev sp-prev-${t}"></span><span class="sp-swatch-name">${THEME_LABEL[t]}</span></button>`).join("") +
      `</div></div>` +
      `<button class="sp-action" data-action="test" title="${TIPS.test}">▶ Preview a test alert</button>` +
      row("Text size", `<input type="range" class="sp-slider" data-setting="text_scale" data-type="slider" min="0.9" max="1.4" step="0.05">`, TIPS.textSize) +
      row("Reduce motion", toggle("reduce_motion"), TIPS.reduceMotion) +
      row("Theme-faithful colors", toggle("theme_faithful"), TIPS.faithful),
  },
  { id: "sound", title: "Sound", icon: "speaker", color: "sp-c-media", body:
      `<div class="sp-row"><span class="sp-row-label">Chime${info(TIPS.chime)}</span>` +
      `<select class="sp-select" data-setting="sound_chime" data-type="select">` +
      `<option value="chime">Chime</option><option value="soft">Soft</option><option value="ping">Ping</option><option value="marimba">Marimba</option>` +
      `</select></div>` +
      `<button class="sp-action" data-action="preview_chime">▶ Preview chime</button>` +
      row("Only play when I'm away", toggle("sound_only_when_away"), TIPS.onlyAway),
  },
  { id: "focus", title: "Focus", icon: "target", color: "sp-c-warn", body:
      row("Show agents at the screen edge", toggle("dock"), TIPS.dock) +
      row("Show what they say as they work", toggle("dock_messages"), TIPS.dockMessages) +
      row("Silence during background tasks", toggle("suppress_on_background_tasks"), TIPS.suppressBg) +
      row("Alerts from sub-agents", toggle("subagent_alerts"), TIPS.subagents) +
      row("Pause media on alert", toggle("pause_on_alert"), TIPS.pauseOnAlert) +
      row("Exit fullscreen on alert", toggle("exit_fullscreen_on_alert"), TIPS.exitFullscreenOnAlert) +
      row("Keep Spotify playing", toggle("keep_spotify_playing"), TIPS.keepSpotifyPlaying) +
      row("Answer questions from the box", toggle("answer_from_box"), TIPS.answerFromBox),
  },
  { id: "quick-replies", title: "Quick Replies", icon: "chat", color: "sp-c-ok", body:
      row("Enable quick replies", toggle("qr_enabled"), TIPS.quickReplies) +
      `<div class="sp-row"><span class="sp-row-label">Trigger button</span>` +
      `<select class="sp-select" data-setting="qr_button" data-type="select">` +
      `<option value="mb5">MB5 (front side)</option><option value="mb4">MB4 (back side)</option>` +
      `</select></div>` +
      row("Ask agents to suggest replies", toggle("agent_choices"), TIPS.agentChoices) +
      `<div data-qr-mount></div>` +
      `<div class="sp-row sp-row-col"><span class="sp-row-label">AI-suggested replies${info(TIPS.aiSuggest)}</span><div data-ai-mount></div></div>` +
      row("Enhance prompt (MB5 row)", toggle("enhance_enabled"), TIPS.enhancePrompt),
  },
  { id: "general", title: "General", icon: "gear", color: "sp-c-code", body:
      `<div class="sp-row sp-row-col"><span class="sp-row-label">Claude Code integration${info(TIPS.hookSetup)}</span><div data-hook-mount></div></div>` +
      `<div class="sp-row sp-row-col"><span class="sp-row-label">OMP integration${info(TIPS.ompSetup)}</span><div data-omp-mount></div></div>` +
      `<div class="sp-row sp-row-col"><span class="sp-row-label">Codex integration${info(TIPS.codexHookSetup)}</span><div data-codex-hook-mount></div></div>` +
      row("Watch Codex Cloud", toggle("codex_cloud_enabled"), TIPS.codexCloud) +
      `<div class="sp-hook-note" data-codex-cloud-status>Cloud watcher: disabled</div>` +
      row("Launch at login", toggle("launch_at_login"), TIPS.launch) +
      `<div class="sp-row sp-row-col"><span class="sp-row-label">Updates${info(TIPS.updates)}</span><div data-updates-mount></div></div>` +
      row("Welcome window", `<button class="sp-action" data-action="show_welcome">Show…</button>`) +
      row("Advanced patterns", `<button class="sp-action" data-action="open_config">Edit config…</button>`, TIPS.patterns),
  },
];

// Game mode overrides the two media-action toggles, so grey them out (and block clicks) while
// it is on. Pure DOM mutation over the given panel so it can be unit-tested.
export function setGameModeLock(panel: HTMLElement, on: boolean): void {
  for (const key of ["pause_on_alert", "exit_fullscreen_on_alert"]) {
    const t = panel.querySelector<HTMLElement>(`.sp-toggle[data-setting="${key}"]`);
    if (t) t.toggleAttribute("disabled", on);
    const rowEl = t?.closest<HTMLElement>(".sp-row");
    if (rowEl) rowEl.classList.toggle("sp-row-disabled", on);
  }
}

// "Keep Spotify playing" only matters while we pause on alert and game mode is off; grey it out
// (and block clicks) otherwise. Caller passes the combined condition. Pure DOM so it is testable.
export function setSpotifyLock(panel: HTMLElement, disabled: boolean): void {
  const t = panel.querySelector<HTMLElement>('.sp-toggle[data-setting="keep_spotify_playing"]');
  if (t) t.toggleAttribute("disabled", disabled);
  const rowEl = t?.closest<HTMLElement>(".sp-row");
  if (rowEl) rowEl.classList.toggle("sp-row-disabled", disabled);
}

// The volume slider only matters while Sound is on; grey out its home card (and block
// interaction) otherwise. Pure DOM so it is unit-testable.
export function setSoundLock(panel: HTMLElement, disabled: boolean): void {
  const slider = panel.querySelector<HTMLInputElement>('.sp-slider[data-setting="sound_volume"]');
  if (slider) slider.toggleAttribute("disabled", disabled);
  const container = slider?.closest<HTMLElement>(".sp-card, .sp-row");
  if (container) container.classList.toggle("sp-row-disabled", disabled);
}

export type AiPillState = { enabled: boolean; online: boolean; startable: boolean };

/** Pure view model for the Local AI status card — maps daemon state to icon color, a
 *  right-aligned status word, the Start-button gate, and a tooltip. */
export function aiCardView(s: AiPillState): {
  state: "hidden" | "online" | "offline";
  startable: boolean;
  statusWord: string;
  title: string;
} {
  if (!s.enabled) return { state: "hidden", startable: false, statusWord: "", title: "" };
  if (s.online) return { state: "online", startable: false, statusWord: "online", title: "Local AI online" };
  return {
    state: "offline",
    startable: s.startable,
    statusWord: "offline",
    title: s.startable
      ? "LM Studio isn't running - click Start"
      : "Local AI unreachable - start your AI server",
  };
}

export function buildPanel(): HTMLElement {
  const panel = document.createElement("div");
  panel.className = "sp-panel";
  panel.dataset.view = "home";
  const home =
    `<section class="sp-view" data-page="home"><div class="sp-page-body">` +
      `<div class="sp-hero" data-action="pause" title="${TIPS.alerts}">${ico("bell", "sp-c-ok")}<span class="sp-hero-text"><span class="sp-hero-title">Alerts</span><span class="sp-hero-sub"></span></span><span class="sp-master-tog"></span></div>` +
      card("gamepad", "sp-c-game", "Game Mode",
        `<button class="sp-toggle sp-gm-switch" role="switch" data-setting="game_mode" data-type="toggle">${ICONS.power}</button>`,
        "sp-card-game", TIPS.gameMode) +
      card("speaker", "sp-c-media", "Sound", toggle("sound_enabled"), "", TIPS.sound) +
      card("wave", "sp-c-media", "Volume",
        `<input type="range" class="sp-slider" data-setting="sound_volume" data-type="slider" min="0" max="1" step="0.05"><span class="sp-vol-val"></span>`,
        "sp-card-volume", TIPS.volume) +
      card("vscode", "sp-c-code", "Hide when I'm there", toggle("suppress_in_vscode"), "", TIPS.vscode) +
      aiCard() +
      `<nav class="sp-nav">` + PAGES.map((p) => navRow(p.id, p.icon, p.color, p.title)).join("") + `</nav>` +
      `<button class="sp-quit" data-action="quit" title="${TIPS.quit}">${ICONS.power}<span>Quit Mouse Alerts</span></button>` +
    `</div></section>`;
  panel.innerHTML =
    `<div class="sp-tail"></div>` +
    `<div class="sp-head"><span class="sp-logo" title="${TIPS.app}"></span><span class="sp-title" title="${TIPS.app}">Mouse Alerts</span><span class="sp-pill"><span class="sp-dot"></span><span class="sp-status" title="${TIPS.status}">Listening</span></span></div>` +
    `<div class="sp-views">` + home + PAGES.map((p) => page(p.id, p.title, p.body)).join("") + `</div>`;
  return panel;
}
