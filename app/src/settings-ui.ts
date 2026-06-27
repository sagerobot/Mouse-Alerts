// Pure builder for the settings panel shell. Controls are inert here (wired in Phase 2B).
const DRAWERS = ["General", "Appearance", "Attention", "Safety"];
const TILES = ["Pause", "Mute", "Test"];

export function buildPanel(): HTMLElement {
  const panel = document.createElement("div");
  panel.className = "sp-panel";

  const tail = document.createElement("div");
  tail.className = "sp-tail";
  panel.appendChild(tail);

  const head = document.createElement("div");
  head.className = "sp-head";
  head.innerHTML =
    `<span class="sp-logo"></span>` +
    `<span class="sp-title">Mouse Alerts</span>` +
    `<span class="sp-status">Listening</span>`;
  panel.appendChild(head);

  const cc = document.createElement("div");
  cc.className = "sp-cc";
  const master = document.createElement("div");
  master.className = "sp-master";
  master.innerHTML = `<span class="sp-master-label">Alerts Active</span><span class="sp-master-tog"></span>`;
  cc.appendChild(master);
  const tiles = document.createElement("div");
  tiles.className = "sp-tiles";
  for (const t of TILES) {
    const tile = document.createElement("div");
    tile.className = "sp-tile";
    tile.textContent = t;
    tiles.appendChild(tile);
  }
  cc.appendChild(tiles);
  panel.appendChild(cc);

  for (const name of DRAWERS) {
    const d = document.createElement("div");
    d.className = "sp-drawer";
    const h = document.createElement("div");
    h.className = "sp-drawer-head";
    h.innerHTML = `<span class="sp-drawer-title">${name}</span><span class="sp-chevron">›</span>`;
    d.appendChild(h);
    panel.appendChild(d);
  }
  return panel;
}
