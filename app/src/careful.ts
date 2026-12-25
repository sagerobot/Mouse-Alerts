// What keeps the user from approving something they haven't seen.

/** As `is_hidden` in `crates/classify`. */
const HIDDEN = /([\0-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f\xad\u200b\u200e\u200f\u202a-\u202e\u2060-\u2069\ufeff\u{e0000}-\u{e007f}])/u;

/** `text`, with a mark in place of each character that can't be seen or that turns the text around. */
export function plainly(text: string): (Node | string)[] {
  return text.split(new RegExp(HIDDEN, "gu")).filter(Boolean).map((part) => {
    if (!HIDDEN.test(part)) return part;
    const mark = document.createElement("mark");
    mark.className = "ma-hidden";
    mark.textContent = `U+${part.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0")}`;
    mark.title = "A character you wouldn't see";
    return mark;
  });
}

/** How far a mouse goes when it is really moved, in px. A window that opens under it also makes it "move". */
const NUDGE = 4;

/** Keep the buttons for a yes off for `ms`, and until `command` was scrolled to its end. `moved`: also until the user
 *  did something, for they may be right under the mouse. */
export function holdUntilRead(yes: HTMLButtonElement[], command: HTMLElement | null, ms: number, moved = false): void {
  const [labels, titles] = [yes.map((b) => b.textContent), yes.map((b) => b.title)];
  let [isEarly, isRead, hasMoved] = [true, false, !moved];
  const update = () => {
    if (command && !isRead) isRead = command.scrollTop + command.clientHeight >= command.scrollHeight - 4;
    yes.forEach((b, i) => {
      b.disabled = isEarly || !isRead || !hasMoved;
      b.textContent = isRead || i ? labels[i] : "Scroll ↓"; // as short as "Approve", so nothing moves
      b.title = isRead ? titles[i] : "Read the command to its end first";
    });
  };
  for (const b of yes) b.disabled = true;
  command?.addEventListener("scroll", update, { passive: true });
  if (!command) isRead = true;
  window.setTimeout(update); // once it has a size
  window.setTimeout(() => { isEarly = false; update(); }, ms);
  if (!moved) return;
  let from: [number, number] | undefined;
  const [watch, stop] = [["pointermove", "pointerdown", "keydown"], new AbortController()];
  const act = (e: Event) => {
    if (!yes[0].isConnected) return stop.abort();
    if (e instanceof PointerEvent && e.pointerType === "mouse") {
      from ??= [e.screenX, e.screenY];
      if (Math.hypot(e.screenX - from[0], e.screenY - from[1]) < NUDGE) return;
    }
    stop.abort();
    hasMoved = true;
    update();
  };
  for (const type of watch) document.addEventListener(type, act, { capture: true, signal: stop.signal });
}
