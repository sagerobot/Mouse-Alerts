// Shared HTML-escaping helper for building innerHTML from untrusted/dynamic strings
// (quick-reply text, update manifest fields, etc.). Escapes quotes too, so the result
// is also safe to drop inside an HTML attribute.
export function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => (
    { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c] as string
  ));
}
