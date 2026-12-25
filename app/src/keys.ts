import { primaryButton } from "./render";

/** The user came to the alert with the keyboard: begin where one more key does what is most likely, or no harm. */
export function startKeys(box: HTMLElement): void {
  document.documentElement.toggleAttribute("data-keys", true);
  const first = box.querySelector<HTMLElement>(".ma-questions :is(button, textarea, input):not(:disabled), .ma-reply:not([hidden])") ?? primaryButton(box);
  first?.focus();
}

/** Keys in the alert: Esc is its ×. `isIn`: whether the user went into it, for a window can also get the keyboard by accident. */
export function alertKeys(isIn: () => boolean, close: () => void): void {
  document.addEventListener("keydown", (e) => {
    // What is left of a longer press, or of the shortcut, isn't meant for the button it lands on.
    if ((e.key === "Enter" || e.key === " ") && (e.repeat || e.ctrlKey || e.altKey) && document.activeElement instanceof HTMLButtonElement) e.preventDefault();
  }, true);
  document.addEventListener("keydown", (e) => {
    const at = document.activeElement;
    const isWriting = at instanceof HTMLTextAreaElement && !!at.value.trim();
    if (e.key === "Escape" && !e.defaultPrevented && !e.repeat && !isWriting && isIn()) close();
  });
}
