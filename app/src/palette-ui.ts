// Pure builder for the quick-reply palette. Each response becomes a .qr-item button whose
// visible text is the response. Text is escaped (responses are user-authored). No behavior here.
function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => (
    { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c] as string
  ));
}

export function buildPalette(responses: string[]): HTMLElement {
  const root = document.createElement("div");
  root.className = "qr-palette";
  root.innerHTML = responses
    .map((r) => `<button class="qr-item" type="button">${escapeHtml(r)}</button>`)
    .join("");
  return root;
}
