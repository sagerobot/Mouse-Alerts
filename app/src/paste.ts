import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const FIELDS = "textarea, input:not([type]), input[type=text], input[type=search]";

/** Right-clicking a field of this page pastes into it, where the cursor is. On selected text or a misspelled word it keeps
 *  the usual menu, to copy or correct it: `spelling.rs` knows which it is, and says when to paste. */
export function rightClickPastes(): void {
  let clicked: { field: HTMLInputElement; cursor: number | null } | undefined;
  document.addEventListener("mousedown", (e) => {
    if (e.button !== 2) return;
    const field = (e.target as Element).closest<HTMLInputElement>(FIELDS);
    const { selectionStart: start, selectionEnd: end } = field ?? {};
    // The click moves the cursor to the mouse, and has to: that is how a word gets picked.
    clicked = field && !field.disabled ? { field, cursor: start === end ? start ?? null : null } : undefined;
  }, true);
  listen("ma://paste-here", () => {
    if (!clicked?.field.isConnected) return;
    const { field, cursor } = clicked;
    field.focus();
    if (cursor !== null) field.setSelectionRange(cursor, cursor);
    invoke("paste").catch(console.error);
  });
}
