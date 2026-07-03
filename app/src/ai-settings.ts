// Pure builder/reader for the AI-suggestions card (Quick Replies drawer). settings.ts wires
// events (save on change, test button, dropdown refresh) — no invoke() calls here.
export type AiData = {
  enabled: boolean;
  baseUrl: string;
  model: string;
  apiKey: string;
  judgeBaseUrl: string;
  judgeModel: string;
  judgeApiKey: string;
};

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => (
    { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c] as string
  ));
}

function modelOptions(model: string, models: string[]): string {
  const all = models.includes(model) || model === "" ? models : [...models, model];
  return (
    `<option value="">(auto — first available)</option>` +
    all.map((m) => `<option value="${esc(m)}">${esc(m)}</option>`).join("")
  );
}

/** Window layout: horizontal config strip. Field classes match the old drawer card so
 *  readAiCard/applyEnabledState work unchanged. No bench mount — ai-window.ts owns layout. */
export function buildAiConfigStrip(data: AiData, models: string[]): HTMLElement {
  const dis = data.enabled ? "" : " disabled";
  const root = document.createElement("div");
  root.className = "ai-strip";
  root.innerHTML =
    `<div class="ai-strip-row">` +
    `<label><input class="ai-enabled" type="checkbox"${data.enabled ? " checked" : ""}/> AI suggestions</label>` +
    `<label>endpoint <input class="ai-base-url" type="text" value="${esc(data.baseUrl)}"${dis}/></label>` +
    `<label>model <select class="ai-model"${dis}>${modelOptions(data.model, models)}</select></label>` +
    `<button class="ai-refresh" type="button" title="Refresh model list"${dis}>↻</button>` +
    `<label>API key <input class="ai-api-key" type="password" value="${esc(data.apiKey)}"${dis}/></label>` +
    `<button class="ai-test" type="button"${dis}>Test connection</button><span class="ai-status"></span>` +
    `</div>` +
    `<details class="ai-judge"><summary>Judging (benchmark only)</summary><div class="ai-strip-row">` +
    `<label>judge endpoint <input class="ai-judge-base-url" type="text" value="${esc(data.judgeBaseUrl)}"${dis}/></label>` +
    `<label>judge model <input class="ai-judge-model" type="text" value="${esc(data.judgeModel)}"${dis}/></label>` +
    `<label>judge API key <input class="ai-judge-api-key" type="password" value="${esc(data.judgeApiKey)}"${dis}/></label>` +
    `</div></details>`;
  root.querySelector<HTMLSelectElement>(".ai-model")!.value = data.model; // imperative: happy-dom-safe
  return root;
}

/** Drawer keeps a two-control card: the enable toggle + the door to the real window. */
export function buildAiDrawerCard(enabled: boolean): HTMLElement {
  const root = document.createElement("div");
  root.className = "qr-card ai-card";
  root.innerHTML =
    `<div class="qr-card-head"><label><input class="ai-enabled" type="checkbox"${enabled ? " checked" : ""}/> AI suggestions</label></div>` +
    `<button class="ai-open" type="button">Open AI settings…</button>`;
  return root;
}

// DELETE in ai-window wiring task (Task 6)
export function buildAiCard(data: AiData, models: string[]): HTMLElement {
  const dis = data.enabled ? "" : " disabled";
  const all = models.includes(data.model) || data.model === "" ? models : [...models, data.model];
  // Note: the "selected" attribute is deliberately NOT written into this markup — happy-dom
  // (the test-environment DOM) mis-resolves initial selectedness when a <select> with 3+
  // <option>s is parsed in one innerHTML assignment (picks the wrong index). Setting
  // `select.value` imperatively after the innerHTML assignment below is reliable everywhere
  // (real browsers included) and sidesteps that quirk.
  const options =
    `<option value="">(auto — first available)</option>` +
    all.map((m) => `<option value="${esc(m)}">${esc(m)}</option>`).join("");
  const root = document.createElement("div");
  root.className = "qr-card ai-card";
  root.innerHTML =
    `<div class="qr-card-head"><label><input class="ai-enabled" type="checkbox"${data.enabled ? " checked" : ""}/> AI suggestions</label></div>` +
    `<label class="ai-row">endpoint <input class="ai-base-url" type="text" value="${esc(data.baseUrl)}"${dis}/></label>` +
    `<label class="ai-row">model <select class="ai-model"${dis}>${options}</select>` +
    `<button class="ai-refresh" type="button" title="Refresh model list"${dis}>↻</button></label>` +
    `<label class="ai-row">API key <input class="ai-api-key" type="password" value="${esc(data.apiKey)}"${dis}/></label>` +
    `<div class="ai-row"><button class="ai-test" type="button"${dis}>Test connection</button><span class="ai-status"></span></div>` +
    `<details class="ai-judge"><summary>Judging (benchmark only)</summary>` +
    `<label class="ai-row">judge endpoint <input class="ai-judge-base-url" type="text" value="${esc(data.judgeBaseUrl)}"${dis}/></label>` +
    `<label class="ai-row">judge model <input class="ai-judge-model" type="text" value="${esc(data.judgeModel)}"${dis}/></label>` +
    `<label class="ai-row">judge API key <input class="ai-judge-api-key" type="password" value="${esc(data.judgeApiKey)}"${dis}/></label>` +
    `</details>` +
    `<div data-bench-mount></div>`;
  root.querySelector<HTMLSelectElement>(".ai-model")!.value = data.model;
  return root;
}

/** Toggle the card's field disabled state in place (everything except the enable checkbox). */
export function applyEnabledState(root: HTMLElement, enabled: boolean): void {
  root.querySelectorAll<HTMLInputElement | HTMLSelectElement | HTMLButtonElement>(
    "input:not(.ai-enabled), select, button",
  ).forEach((el) => { el.disabled = !enabled; });
}

export function readAiCard(root: HTMLElement): AiData {
  const val = (sel: string) => root.querySelector<HTMLInputElement>(sel)!.value;
  return {
    enabled: root.querySelector<HTMLInputElement>(".ai-enabled")!.checked,
    baseUrl: val(".ai-base-url"),
    model: root.querySelector<HTMLSelectElement>(".ai-model")!.value,
    apiKey: val(".ai-api-key"),
    judgeBaseUrl: val(".ai-judge-base-url"),
    judgeModel: val(".ai-judge-model"),
    judgeApiKey: val(".ai-judge-api-key"),
  };
}
