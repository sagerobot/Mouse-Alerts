// Pure builder for the settings panel. Controls carry data-setting/data-type/data-action;
// settings.ts binds them generically. No behavior here.
const THEMES = ["default", "glass", "brutal", "terminal", "panel"];
const THEME_LABEL: Record<string, string> = {
  default: "Default", glass: "Glass", brutal: "Brutalist", terminal: "Terminal", panel: "Panel",
};

function toggle(setting: string): string {
  return `<button class="sp-toggle" role="switch" data-setting="${setting}" data-type="toggle"></button>`;
}
function row(label: string, control: string): string {
  return `<div class="sp-row"><span class="sp-row-label">${label}</span>${control}</div>`;
}

const DRAWERS: { name: string; body: string }[] = [
  { name: "Appearance", body:
      `<div class="sp-row sp-row-col"><span class="sp-row-label">Theme</span>` +
      `<div class="sp-swatches" data-setting="theme" data-type="swatches">` +
      THEMES.map((t) => `<button class="sp-swatch" data-value="${t}" title="${THEME_LABEL[t]}"><span class="sp-swatch-prev sp-prev-${t}"></span><span class="sp-swatch-name">${THEME_LABEL[t]}</span></button>`).join("") +
      `</div></div>` +
      `<button class="sp-action" data-action="test">▶ Preview a test alert</button>` +
      row("Text size", `<input type="range" class="sp-slider" data-setting="text_scale" data-type="slider" min="0.9" max="1.4" step="0.05">`) +
      row("Reduce motion", toggle("reduce_motion")),
  },
  { name: "Attention", body:
      row("Only play when I'm away", toggle("sound_only_when_away")),
  },
  { name: "General", body:
      row("Launch at login", toggle("launch_at_login")) +
      row("Advanced patterns", `<button class="sp-action" data-action="open_config">Edit config…</button>`),
  },
];

export function buildPanel(): HTMLElement {
  const panel = document.createElement("div");
  panel.className = "sp-panel";
  panel.innerHTML =
    `<div class="sp-tail"></div>` +
    `<div class="sp-head"><span class="sp-logo"></span><span class="sp-title">Mouse Alerts</span><span class="sp-status">Listening</span></div>` +
    // Command center: the everyday controls — alerts on/off, sound, and hide-in-VS-Code.
    `<div class="sp-cc">` +
      `<div class="sp-master" data-action="pause"><span class="sp-master-label">Alerts Active</span><span class="sp-master-tog"></span></div>` +
      `<div class="sp-master sp-master-toggle"><span class="sp-master-label">Sound</span>` +
        `<button class="sp-toggle" role="switch" data-setting="sound_enabled" data-type="toggle"></button></div>` +
      `<div class="sp-master sp-master-toggle"><span class="sp-master-label">Hide in VS Code</span>` +
        `<button class="sp-toggle" role="switch" data-setting="suppress_in_vscode" data-type="toggle"></button></div>` +
    `</div>` +
    `<div class="sp-drawers">` +
    DRAWERS.map((d) =>
      `<div class="sp-drawer"><div class="sp-drawer-head"><span class="sp-drawer-title">${d.name}</span><span class="sp-chevron">›</span></div>` +
      `<div class="sp-drawer-body">${d.body}</div></div>`
    ).join("") +
    `</div>` +
    `<div class="sp-foot"><button class="sp-foot-btn" data-action="quit">Quit Mouse Alerts</button></div>`;
  return panel;
}
