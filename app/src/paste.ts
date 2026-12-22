import { invoke } from "@tauri-apps/api/core";

const FIELDS = "textarea, input:not([type]), input[type=text], input[type=search]";

/** Right-clicking a field of this page pastes into it, where the cursor is. With text selected it keeps the
 *  usual menu, to copy it. */
export function rightClickPastes(): void {
  const field = (e: Event) => {
    const at = (e.target as Element).closest<HTMLInputElement>(FIELDS);
    return at && !at.disabled && at.selectionStart === at.selectionEnd ? at : undefined;
  };
  document.addEventListener("mousedown", (e) => {
    if (e.button === 2 && field(e)) e.preventDefault(); // or the cursor moves to the mouse
  });
  document.addEventListener("contextmenu", (e) => {
    const at = field(e);
    if (!at) return;
    e.preventDefault();
    at.focus();
    invoke("paste").catch(console.error);
  });
}
