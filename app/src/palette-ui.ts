// Pure builder for the quick-reply palette. Canned responses first, then an optional
// AI-suggestions section (.qr-ai-head + .qr-item.qr-ai). Text is escaped everywhere.
import { escapeHtml } from "./escape";

const item = (text: string, extra = "") =>
  `<button class="qr-item${extra}" type="button">${escapeHtml(text)}</button>`;

export function buildPalette(
  responses: string[],
  ai: string[] = [],
  extras: { canEnhance: boolean; canUndo: boolean } = { canEnhance: false, canUndo: false },
): HTMLElement {
  const root = document.createElement("div");
  root.className = "qr-palette";
  root.innerHTML =
    responses.map((r) => item(r)).join("") +
    (ai.length
      ? `<div class="qr-ai-head">AI suggestions</div>` + ai.map((r) => item(r, " qr-ai")).join("")
      : "") +
    (extras.canUndo ? item("↩ Undo enhance", " qr-undo") : "") +
    (extras.canEnhance ? item("✨ Enhance prompt…", " qr-enhance") : "");
  return root;
}
