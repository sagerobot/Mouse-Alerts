// Pure builder for the settings panel. Controls carry data-setting/data-type/data-action;
// settings.ts binds them generically. No behavior here.
const THEMES: [string, string][] = [
  ["default", "Default"], ["classic", "Classic"], ["glass", "Glass"], ["claude", "Claude"],
  ["vscode", "VS Code"], ["terminal", "Terminal"], ["panel", "Big icons"], ["brutal", "Brutalist"],
];

/** Those of OMP: `omp say --voice`. */
const VOICES = ["harper", "hadley", "delia", "everly", "easton", "preston", "miles", "trevor", "maeve", "bryony", "edwin", "hugh"];

const toggle = (setting: string) =>
  `<button class="sp-toggle sp-switch" role="switch" aria-label="${setting.replace(/_/g, " ")}" data-setting="${setting}" data-type="toggle"></button>`;
/** A setting, and in a line under it what it does. The text is all ours, so it can go in as HTML. */
const row = (label: string, control: string, hint = "") =>
  `<div class="sp-row"><span class="sp-row-label">${label}${hint ? `<small>${hint}</small>` : ""}</span>${control}</div>`;
const group = (title: string, body: string) =>
  `<section class="sp-group">${title ? `<h2>${title}</h2>` : ""}<div class="sp-card">${body}</div></section>`;
const slider = (setting: string, min: number, max: number) =>
  `<input type="range" class="sp-slider" data-setting="${setting}" data-type="slider" min="${min}" max="${max}" step="0.05"><output class="sp-val" data-for="${setting}"></output>`;
const select = (setting: string, options: [string, string][]) =>
  `<select class="sp-select" data-setting="${setting}" data-type="select">${options.map(([value, label]) => `<option value="${value}">${label}</option>`).join("")}</select>`;
const button = (action: string, label: string) => `<button class="sp-action" data-action="${action}">${label}</button>`;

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
  mic: `<svg viewBox="0 0 24 24" ${STROKE}><rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3"/></svg>`,
  bubbles: `<svg viewBox="0 0 24 24" ${STROKE}><path d="M4 3v18"/><circle cx="12" cy="7" r="3.5"/><circle cx="12" cy="17" r="3.5"/><path d="M19 10v4"/></svg>`,
  plug: `<svg viewBox="0 0 24 24" ${STROKE}><path d="M9 2v5M15 2v5M6 7h12v4a6 6 0 0 1-12 0zM12 17v5"/></svg>`,
};

/** What half a bubble shows: `HalfShows` in `classify`. */
const SHOWS: [string, string][] = [["work", "To-do list"], ["words", "New messages"], ["chat", "Chat so far"], ["all", "To-do list and new messages"]];

/** At most how many; 0 leaves it to the PC. */
const MOST: [string, string][] = [["0", "As many as fit"], ...[1, 2, 3, 4, 6, 8, 12].map((n): [string, string] => [String(n), `At most ${n}`])];

/** A switch as big as its icon and label. */
const tile = (icon: string, color: string, label: string, setting: string, hint: string) =>
  `<button class="sp-toggle sp-tile" role="switch" data-setting="${setting}" data-type="toggle"><span class="sp-ico ${color}">${ICONS[icon]}</span><span class="sp-tile-text">${label}<small>${hint}</small></span></button>`;

/** One of its bubbles and a bit of chat, in that theme's own colors. */
const swatch = ([value, label]: [string, string]) =>
  `<button class="sp-swatch" data-value="${value}"><span class="sp-look" data-theme="${value}" aria-hidden="true"><i class="sp-look-side"><b></b><b></b><b></b></i><i class="sp-look-you"></i><i class="sp-look-line"></i><i class="sp-look-line"></i><i class="sp-look-button"></i></span><span class="sp-swatch-name">${label}</span></button>`;

const PAGES: { id: string; title: string; hint: string; icon: string; color: string; body: string }[] = [
  { id: "appearance", title: "Appearance", hint: "Theme, sizes, motion", icon: "palette", color: "sp-c-new", body:
      group("Theme, for every window", `<div class="sp-swatches" data-setting="theme" data-type="swatches">${THEMES.map(swatch).join("")}</div>`) +
      group("", row("Text size", slider("text_scale", 0.9, 1.4), "In alerts and the chat.") +
        row("Bubble size", slider("bubble_scale", 0.8, 1.6), "Your agents at the screen edge.") +
        row("Small button size", slider("button_scale", 0.8, 1.6), "New, history, settings, usage and what's playing.") +
        row("Reduce motion", toggle("reduce_motion"), "No pulsing, sliding or spinning. Always so while Windows' own animation effects are off.") +
        row("One color for every alert", toggle("theme_faithful"), "Off: each kind of alert has its own.")) +
      button("test", "Show a test alert"),
  },
  { id: "bubbles", title: "Bubbles and chat", hint: "Your agents at the screen edge", icon: "bubbles", color: "sp-c-accent", body:
      group("", row("Messages as they work", toggle("dock_messages"), "Off: only answers to what you wrote pop up beside a bubble.") +
        row("Keep projects spread out", toggle("dock_unfolded"), "Off: chats of one project lie on top of each other until you point at them. The small arrows under the bubbles switch this too.") +
        row("Names under the bubbles", toggle("bubble_names"), "What each agent is called. On top of each other they have the name of their project, and so does the only chat of a project.") +
        row("Large icon when spread out", select("own_faces", [["others", "Their own, the lead the project's"], ["all", "Their own, also the lead"], ["none", "The project's"]]), "The other of the two is the small one in the corner. On top of each other they always have the project's.") +
        row("My PC", toggle("pc_agent"), "An agent for anything: questions, finding files, what your other chats do. It asks before it changes or runs something. Needs OMP.")) +
      group("The curves at the edge", `<div class="sp-curves" data-curves-mount title="Move the mouse over it"></div>` +
        row("Movement", select("curve_style", [["still", "Still"], ["calm", "Calm"], ["normal", "Normal"], ["lively", "Lively"]]), "How they breathe, and how much they wobble.") +
        row("Shape", select("curve_shape", [["soft", "Soft"], ["round", "Round"], ["sharp", "Pointed"]]), "VS Code, Big icons and Brutalist have a shape of their own.") +
        row("Size", slider("curve_size", 0.6, 1.8)) +
        row("Pull of the mouse", slider("curve_pull", 0, 1.3), "How far one comes out to it. Click that one to open its chat.")) +
      group("The preview, when you point at one", row("Split a bubble", select("dock_halves", [["left", "Left and right"], ["edge", "Edge and other side"], ["shift", "No, Shift switches"], ["both", "No, show everything"]]), `<span data-shift></span>`) +
        `<div data-halves>${row(`<span data-half="0"></span>`, select("half_first", SHOWS))}${row(`<span data-half="1"></span>`, select("half_second", SHOWS))}</div>`) +
      group("How they work", `<ul class="sp-tips"><li><b>Point</b> at one to see what it is doing</li><li><b>Click</b> it for the whole chat</li><li><b>Right-click</b> to send a quick message, or change its name and color</li><li><b>Drag</b> the small bar beside them to another edge or a corner</li></ul>`),
  },
  { id: "alerts", title: "Alerts and sound", hint: "When an alert shows", icon: "bell", color: "sp-c-ask", body:
      group("Alerts at your mouse", row("Answer questions in them", toggle("answer_from_box"), "Off: they show the question, and you answer in the terminal.") +
        row("Go to one with the keyboard", select("alert_shortcut", [["Ctrl+Alt+Enter", "Ctrl+Alt+Enter"], ["Ctrl+Shift+Enter", "Ctrl+Shift+Enter"], ["Ctrl+Shift+Space", "Ctrl+Shift+Space"], ["", "Off"]]), "Then Enter presses the marked button, Tab goes to the next, and Esc closes it.") +
        row("Close them when I move on", toggle("close_when_left"), "After 5 seconds with the mouse elsewhere. The agent's bubble still shows it.") +
        row("Quiet during background work", toggle("suppress_on_background_tasks"), "No alert while an agent only waits for something it started.") +
        row("Alerts from helpers", toggle("subagent_alerts"), "Off: a helper that needs your OK only shows on its agent's bubble.")) +
      group("Quiet times", row("Every day", `<span class="sp-times"><input type="time" class="sp-select" data-setting="quiet_from" data-type="time" aria-label="Quiet from"> to <input type="time" class="sp-select" data-setting="quiet_to" data-type="time" aria-label="Quiet until"></span>${toggle("quiet_hours")}`) +
        row("During a slide show", toggle("quiet_presenting"), "While PowerPoint presents, or Windows is in presentation mode.") +
        `<p class="sp-note">Bubbles still show who needs you. What waits for your answer comes up when it's over, and alerts wait while the PC is locked.</p>`) +
      group("Sound", row("Volume", slider("sound_volume", 0, 1)) +
        row("Chime", `${select("sound_chime", [["chime", "Chime"], ["soft", "Soft"], ["ping", "Ping"], ["marimba", "Marimba"]])}<button class="sp-action" data-action="preview_chime" aria-label="Play it">▶</button>`) +
        row("Only when I'm away", toggle("sound_only_when_away"), "Quiet while you're in that agent's window.")) +
      group("When you click OK", row("Pause what's playing", toggle("pause_on_alert")) +
        row("Except Spotify", toggle("keep_spotify_playing")) +
        row("Leave fullscreen", toggle("exit_fullscreen_on_alert"), "Takes the video out of fullscreen.")),
  },
  { id: "quick-replies", title: "Quick replies", hint: "One-click answers", icon: "chat", color: "sp-c-ok", body:
      group("", row("Offer my replies", toggle("qr_enabled"), "Under what an agent said, to answer with a click.") +
        row("Agents suggest replies", toggle("agent_choices"), "They end a question with short answers you can click. For sessions started after this.")) +
      `<section class="sp-group"><h2>Your replies</h2><div data-qr-mount></div></section>`,
  },
  { id: "voice", title: "Voice", hint: "Talk to agents, have them read out", icon: "mic", color: "sp-c-new", body:
      group("", row("Voice buttons", toggle("voice"), "A microphone in the message field, and a speaker under what an agent says. Needs OMP, and runs on this PC only.")) +
      group("Reading aloud", row("Voice", select("voice_name", VOICES.map((v): [string, string] => [v, v[0].toUpperCase() + v.slice(1)]))) +
        row("Speed", slider("voice_speed", 0.8, 1.3), "In English only.")) +
      group("Good to know", `<ul class="sp-tips"><li>What you say is typed into the field; <b>you</b> send it</li><li>The first time, OMP downloads what it needs (about 800 MB) and that takes a while</li></ul>`),
  },
  { id: "agents", title: "Agents", hint: "Claude Code, OMP and Codex", icon: "plug", color: "sp-c-accent", body:
      group("Connected to", `<div data-hook-mount></div><div data-omp-mount></div><div data-codex-hook-mount></div>`) +
      group("", row("Watch Codex Cloud", toggle("codex_cloud_enabled"), `<span data-codex-cloud-status>Tells you when a cloud task is done.</span>`)),
  },
  { id: "sharing", title: "Sharing the PC", hint: "Heavy jobs, limits, safety", icon: "target", color: "sp-c-ok", body:
      group("", row("Heavy jobs take turns", toggle("turns"), "Builds, tests, renders and games of all agents wait for each other. How far they may push the PC is in the meter of the chat.") +
        row("Heavy jobs at once", select("most_jobs", MOST)) +
        row("Of those, game windows", select("most_games", MOST)) +
        row("Go easy on battery", toggle("light_on_battery"), "A laptop that isn't plugged in uses Light.")) +
      group("When something goes wrong", row("Tell agents about odd jobs", toggle("tell_odd"), "When one takes far more memory or time than normal. Uses a bit of your AI plan.") +
        row("Safety mode", toggle("safety"), "When the PC is about to freeze, it ends the biggest job of an agent. Never a chat, and never your own programs.")),
  },
  { id: "general", title: "General", hint: "Startup, updates, setup", icon: "gear", color: "sp-c-idle", body:
      group("", row("Start with Windows", toggle("launch_at_login"))) +
      group("Updates", `<div data-updates-mount></div>`) +
      group("", row("Welcome window", button("show_welcome", "Show")) +
        row("Settings file", button("open_config", "Open"), "For which commands count as risky.")),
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
  const container = slider?.closest<HTMLElement>(".sp-row");
  if (container) container.classList.toggle("sp-row-disabled", disabled);
}

export function buildPanel(): HTMLElement {
  const panel = document.createElement("div");
  panel.className = "sp-panel";
  panel.dataset.view = "home";
  const home =
    `<div class="sp-view" data-page="home"><div class="sp-page-body">` +
      `<button class="sp-hero" role="switch" data-action="pause"><span class="sp-ico sp-c-ok">${ICONS.bell}</span><span class="sp-tile-text">Alerts<small class="sp-hero-sub"></small></span><span class="sp-switch"></span></button>` +
      `<div class="sp-quiet"><span>Quiet for</span><button data-quiet="30">30 min</button><button data-quiet="60">1 hour</button><button data-quiet="morning">Until 8 am</button></div>` +
      `<div class="sp-tiles">` +
        tile("speaker", "sp-c-new", "Sound", "sound_enabled", "With each alert") +
        tile("gamepad", "sp-c-ask", "Game mode", "game_mode", "Quiet in full screen") +
        tile("bubbles", "sp-c-accent", "Bubbles", "dock", "At the screen edge") +
        tile("vscode", "sp-c-accent", "Stay hidden", "suppress_in_vscode", "While I'm at its window") +
      `</div>` +
      `<nav class="sp-nav">${PAGES.map((p) => `<button class="sp-nav-row" data-nav="${p.id}"><span class="sp-ico ${p.color}">${ICONS[p.icon]}</span><span class="sp-nav-label">${p.title}<small>${p.hint}</small></span><span class="sp-chevron" aria-hidden="true">›</span></button>`).join("")}</nav>` +
      `<button class="sp-quit" data-action="quit" title="No alerts until you start it again."><span class="sp-ico">${ICONS.power}</span>Quit Mouse Alerts</button>` +
    `</div></div>`;
  const page = (p: typeof PAGES[number]) =>
    `<div class="sp-view" data-page="${p.id}"><div class="sp-page-head"><button class="sp-back" data-nav-back aria-label="Back">‹</button><span class="sp-page-title">${p.title}</span></div><div class="sp-page-body">${p.body}</div></div>`;
  panel.innerHTML = home + PAGES.map(page).join("");
  return panel;
}
