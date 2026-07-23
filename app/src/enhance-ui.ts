// Pure builders for the prompt-clarifier Q&A window. enhance.ts wires events + state.
import { escapeHtml } from "./escape";

export type VaguePoint = { point: string; key: string; options: string[] };

export function buildStatus(label: string, spinner: boolean): HTMLElement {
  const root = document.createElement("div");
  root.className = "eh-card eh-status";
  root.innerHTML =
    (spinner ? `<span class="eh-spinner"></span>` : "") +
    `<span class="eh-label">${escapeHtml(label)}</span>`;
  return root;
}

export function buildCard(p: VaguePoint, index: number, total: number): HTMLElement {
  const root = document.createElement("div");
  root.className = "eh-card";
  root.innerHTML =
    `<div class="eh-head"><span class="eh-key">${escapeHtml(p.key)}</span>` +
    `<span class="eh-progress">${index + 1} of ${total}</span></div>` +
    `<div class="eh-question">${escapeHtml(p.point)}</div>` +
    `<div class="eh-options">` +
    p.options.map((o) => `<button class="eh-option" type="button">${escapeHtml(o)}</button>`).join("") +
    `</div>` +
    `<div class="eh-foot">` +
    `<input class="eh-custom" type="text" placeholder="or type your own + Enter" />` +
    `<button class="eh-skip" type="button">skip</button>` +
    `</div>`;
  return root;
}
