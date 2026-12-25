/** Lets the user say why with a no. `others` make way for the field, so that what was typed can't get lost with a yes. */
export function sayWhy(deny: HTMLButtonElement, others: HTMLElement[], changed?: (open: boolean) => void) {
  const field = document.createElement("textarea");
  field.className = "ma-reply ma-why";
  field.rows = 2;
  field.placeholder = "Why not, or what to do instead?";
  field.setAttribute("aria-label", "Why not");
  field.hidden = true;
  const link = document.createElement("button");
  link.className = "ma-way";
  link.textContent = "Say why";
  link.title = "Say no, and tell the agent why";
  const plain = deny.textContent;
  const open = (is: boolean) => {
    field.hidden = !is;
    for (const each of others) each.hidden = is;
    link.textContent = is ? "Back" : "Say why";
    deny.textContent = is ? "Deny and send" : plain;
    changed?.(is);
    (is ? field : link).focus();
  };
  link.addEventListener("click", () => open(field.hidden));
  field.addEventListener("keydown", (e) => {
    if (e.isComposing) return;
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      if (!e.repeat) deny.click();
    } else if (e.key === "Escape") {
      e.stopPropagation(); // it would close all of it
      open(false);
    }
  });
  /** What goes along with the no. */
  const said = () => (field.hidden || !field.value.trim() ? [] : [field.value.trim()]);
  return { field, link, said };
}
