// Pure builder/reader for the Quick Replies editor (cards). buildQuickReplyEditor renders the
// data into DOM; readQuickReplyEditor reads the DOM back. settings.ts wires events + save.
export type QuickReplyRule = { when_contains: string; responses: string[] };
export type QuickReplyData = {
  enabled: boolean;
  button: string;
  default: string[];
  rules: QuickReplyRule[];
  enhance?: { enabled: boolean };
};

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => (
    { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c] as string
  ));
}

function responseRow(value: string): string {
  return `<div class="qr-response-row">` +
    `<input class="qr-response" type="text" value="${esc(value)}" placeholder="response text" />` +
    `<button class="qr-del-response" type="button" title="Remove">×</button></div>`;
}

function defaultCard(responses: string[]): string {
  return `<div class="qr-card" data-default>` +
    `<div class="qr-card-head">Default <span class="qr-card-sub">(shown when nothing matches)</span></div>` +
    `<div class="qr-responses">${responses.map(responseRow).join("")}</div>` +
    `<button class="qr-add-response" type="button">+ add response</button>` +
    `</div>`;
}

function ruleCard(rule: QuickReplyRule): string {
  return `<div class="qr-card" data-rule>` +
    `<label class="qr-card-head">when message contains:` +
    `<input class="qr-trigger" type="text" value="${esc(rule.when_contains)}" placeholder="trigger phrase" /></label>` +
    `<div class="qr-responses">${rule.responses.map(responseRow).join("")}</div>` +
    `<div class="qr-card-foot">` +
    `<button class="qr-add-response" type="button">+ add response</button>` +
    `<button class="qr-del-rule" type="button">delete rule</button></div>` +
    `</div>`;
}

export function buildQuickReplyEditor(data: QuickReplyData): HTMLElement {
  const root = document.createElement("div");
  root.className = "qr-editor";
  root.dataset.enabled = String(data.enabled);
  root.dataset.button = data.button;
  root.innerHTML =
    defaultCard(data.default) +
    data.rules.map(ruleCard).join("") +
    `<button class="qr-add-rule" type="button">+ Add rule</button>`;
  return root;
}

export function readQuickReplyEditor(root: HTMLElement): QuickReplyData {
  const readResponses = (card: Element): string[] =>
    [...card.querySelectorAll<HTMLInputElement>(".qr-response")]
      .map((i) => i.value)
      .filter((v) => v.length > 0);

  const def = root.querySelector<HTMLElement>('.qr-card[data-default]');
  const rules: QuickReplyRule[] = [...root.querySelectorAll<HTMLElement>('.qr-card[data-rule]')].map((card) => ({
    when_contains: card.querySelector<HTMLInputElement>(".qr-trigger")!.value,
    responses: readResponses(card),
  }));

  // enabled/button live outside the editor (in the drawer header controls); settings.ts merges
  // them in. Here we report the editor-local fields and leave enabled/button at sensible reads
  // from data-* set by settings.ts.
  return {
    enabled: root.dataset.enabled !== "false",
    button: root.dataset.button || "mb5",
    default: def ? readResponses(def) : [],
    rules,
  };
}
