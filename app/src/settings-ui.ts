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
  vscode: "When you are already working in this project's VS Code window, skip the pop-up — you will see the request in the terminal instead. Leave this off to always get the box.",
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
  gameMode: "Playing a game? Alerts never pause media or touch your fullscreen window while this is on (the Media drawer's pause and exit-fullscreen options are ignored, and AI reply suggestions pause to keep the GPU free).",
  keepSpotifyPlaying: "Leave Spotify playing when an alert pauses media — only a video or other player gets paused, your music keeps going. Turn off to pause Spotify too.",
  answerFromBox: "Click a question's option to answer it without leaving the mouse (single questions only).",
  suppressBg: "Silence the 'waiting for you' alert when Claude only paused to wait on a background task it started. You'll still be alerted when it actually needs you. (Requires a recent Claude Code.)",
  quickReplies: "Press your side mouse button in VS Code to pop canned replies near the cursor; click one to type it and send. Set which replies appear based on Claude's last message.",
  updates: "Check for a newer version of Mouse Alerts and install it. Your app tells you when one is available.",
  faithful: "Theme faithful: use the theme's single accent color instead of the per-type category colors. Off = colorful (git/run/edit each have their own color).",
  volume: "How loud the alert chime plays. Slide to the left to make it quieter.",
  chime: "Which sound plays when an alert appears. Click Preview to hear the selected one.",
  hookSetup: "Register Mouse Alerts with Claude Code (writes the hook into ~/.claude/settings.json) so alerts fire. One click instead of editing JSON. Restart Claude Code sessions after changing this.",
  aiSuggest: "Suggest quick-reply text from a local (or OpenAI-compatible) model server, based on Claude's last message, in addition to the rules above. Configure models and run benchmarks in the AI window.",
};

const DRAWERS: { name: string; body: string }[] = [
  { name: "Appearance", body:
      `<div class="sp-row sp-row-col"><span class="sp-row-label">Theme${info(TIPS.theme)}</span>` +
      `<div class="sp-swatches" data-setting="theme" data-type="swatches">` +
      THEMES.map((t) => `<button class="sp-swatch" data-value="${t}" title="${THEME_LABEL[t]}"><span class="sp-swatch-prev sp-prev-${t}"></span><span class="sp-swatch-name">${THEME_LABEL[t]}</span></button>`).join("") +
      `</div></div>` +
      `<button class="sp-action" data-action="test" title="${TIPS.test}">▶ Preview a test alert</button>` +
      row("Text size", `<input type="range" class="sp-slider" data-setting="text_scale" data-type="slider" min="0.9" max="1.4" step="0.05">`, TIPS.textSize) +
      row("Reduce motion", toggle("reduce_motion"), TIPS.reduceMotion) +
      row("Theme-faithful colors", toggle("theme_faithful"), TIPS.faithful),
  },
  { name: "Sound", body:
      `<div class="sp-row"><span class="sp-row-label">Chime${info(TIPS.chime)}</span>` +
      `<select class="sp-select" data-setting="sound_chime" data-type="select">` +
      `<option value="chime">Chime</option><option value="soft">Soft</option><option value="ping">Ping</option><option value="marimba">Marimba</option>` +
      `</select></div>` +
      `<button class="sp-action" data-action="preview_chime">▶ Preview chime</button>` +
      row("Only play when I'm away", toggle("sound_only_when_away"), TIPS.onlyAway),
  },
  { name: "Attention", body:
      row("Silence during background tasks", toggle("suppress_on_background_tasks"), TIPS.suppressBg),
  },
  { name: "Media", body:
      row("Pause media on alert", toggle("pause_on_alert"), TIPS.pauseOnAlert) +
      row("Exit fullscreen on alert", toggle("exit_fullscreen_on_alert"), TIPS.exitFullscreenOnAlert) +
      row("Keep Spotify playing", toggle("keep_spotify_playing"), TIPS.keepSpotifyPlaying) +
      row("Answer questions from the box", toggle("answer_from_box"), TIPS.answerFromBox),
  },
  { name: "Quick Replies", body:
      row("Enable quick replies", toggle("qr_enabled"), TIPS.quickReplies) +
      `<div class="sp-row"><span class="sp-row-label">Trigger button</span>` +
      `<select class="sp-select" data-setting="qr_button" data-type="select">` +
      `<option value="mb5">MB5 (front side)</option><option value="mb4">MB4 (back side)</option>` +
      `</select></div>` +
      `<div data-qr-mount></div>` +
      `<div class="sp-row sp-row-col"><span class="sp-row-label">AI-suggested replies${info(TIPS.aiSuggest)}</span><div data-ai-mount></div></div>`,
  },
  { name: "Updates", body:
      `<div class="sp-row sp-row-col"><span class="sp-row-label">Updates${info(TIPS.updates)}</span></div>` +
      `<div data-updates-mount></div>`,
  },
  { name: "General", body:
      `<div class="sp-row sp-row-col"><span class="sp-row-label">Claude Code integration${info(TIPS.hookSetup)}</span><div data-hook-mount></div></div>` +
      row("Launch at login", toggle("launch_at_login"), TIPS.launch) +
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

// The volume slider only matters while Sound is on; grey it out (and block interaction)
// otherwise. The slider lives in the command center (a .sp-master row), not a .sp-row, so we
// dim whichever container holds it. Pure DOM so it is unit-testable.
export function setSoundLock(panel: HTMLElement, disabled: boolean): void {
  const slider = panel.querySelector<HTMLInputElement>('.sp-slider[data-setting="sound_volume"]');
  if (slider) slider.toggleAttribute("disabled", disabled);
  const container = slider?.closest<HTMLElement>(".sp-master, .sp-row");
  if (container) container.classList.toggle("sp-row-disabled", disabled);
}

export function buildPanel(): HTMLElement {
  const panel = document.createElement("div");
  panel.className = "sp-panel";
  panel.innerHTML =
    `<div class="sp-tail"></div>` +
    `<div class="sp-head"><span class="sp-logo" title="${TIPS.app}"></span><span class="sp-title" title="${TIPS.app}">Mouse Alerts</span><span class="sp-status" title="${TIPS.status}">Listening</span></div>` +
    // Command center: the everyday controls — alerts on/off, sound, and hide-in-VS-Code.
    `<div class="sp-cc">` +
      `<div class="sp-master" data-action="pause"><span class="sp-master-label">Alerts Active${info(TIPS.alerts)}</span><span class="sp-master-tog"></span></div>` +
      `<div class="sp-master sp-master-toggle"><span class="sp-master-label">Sound${info(TIPS.sound)}</span>` +
        `<button class="sp-toggle" role="switch" data-setting="sound_enabled" data-type="toggle"></button></div>` +
      `<div class="sp-master sp-master-toggle"><span class="sp-master-label">Volume${info(TIPS.volume)}</span>` +
        `<input type="range" class="sp-slider" data-setting="sound_volume" data-type="slider" min="0" max="1" step="0.05"></div>` +
      `<div class="sp-master sp-master-toggle"><span class="sp-master-label">Hide in VS Code${info(TIPS.vscode)}</span>` +
        `<button class="sp-toggle" role="switch" data-setting="suppress_in_vscode" data-type="toggle"></button></div>` +
      `<div class="sp-master sp-master-toggle"><span class="sp-master-label">Game mode${info(TIPS.gameMode)}</span>` +
        `<button class="sp-toggle" role="switch" data-setting="game_mode" data-type="toggle"></button></div>` +
    `</div>` +
    `<div class="sp-drawers">` +
    DRAWERS.map((d) =>
      `<div class="sp-drawer"><div class="sp-drawer-head"><span class="sp-drawer-title">${d.name}</span><span class="sp-chevron">›</span></div>` +
      `<div class="sp-drawer-body">${d.body}</div></div>`
    ).join("") +
    `</div>` +
    `<div class="sp-foot"><button class="sp-foot-btn" data-action="quit" title="${TIPS.quit}">Quit Mouse Alerts</button></div>`;
  return panel;
}
