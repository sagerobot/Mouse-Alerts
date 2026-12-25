import "./deck.css";
import { picture, type MessageHandlers } from "./markdown";
import { SEND_HINT, sendWith, type Question, type QuestionHandlers } from "./question";

/** Dragged this far, or thrown this fast, a card is decided. */
const FAR_PX = 90;
const FAST_PX_PER_MS = 0.6;
const SLOP_PX = 5;
/** As in `deck.css`. */
const FLY_MS = 260;

/** `yes` is the first option of a card, `no` the second. */
type Verdict = "yes" | "no" | "skip";

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className: string, text = ""): HTMLElementTagNameMap[K] {
  return Object.assign(document.createElement(tag), { className, textContent: text });
}

function button(className: string, text: string, act: () => void): HTMLButtonElement {
  const b = el("button", className, text);
  b.type = "button";
  b.addEventListener("click", act);
  return b;
}

/** Show `cards` one at a time in `box`: to the right for yes, to the left for no, or skipped. Returns the Send button. */
export function deck(box: HTMLElement, cards: Question[], on: QuestionHandlers, show: MessageHandlers = {}): HTMLButtonElement {
  const verdicts: (Verdict | undefined)[] = cards.map(() => undefined);
  const notes = cards.map(() => "");
  let at = 0; // `cards.length`: all of them, to look over
  let sending = false;

  const all = el("div", "ma-deck");
  all.tabIndex = 0;
  all.setAttribute("role", "group");
  all.setAttribute("aria-label", "Cards to decide on");
  const count = el("div", "ma-deck-count");
  count.setAttribute("aria-live", "polite");
  const stack = el("div", "ma-deck-stack");
  const jot = el("textarea", "ma-reply ma-deck-note");
  jot.rows = 1;
  jot.placeholder = "Your note on this card…";
  jot.setAttribute("aria-label", "Note on this card");
  const no = button("ma-deck-no", "", () => decide("no"));
  const skip = button("ma-deck-skip", "Skip", () => decide("skip"));
  const yes = button("ma-deck-yes", "", () => decide("yes"));
  const sides = el("div", "ma-deck-sides");
  sides.append(no, skip, yes);
  const back = button("ma-deck-small", "← Card before", () => go(at - 1));
  const note = button("ma-deck-small", "", () => openNote());
  const small = el("div", "ma-deck-tools");
  small.append(back, note);
  all.append(count, stack, jot, sides, small);

  const status = el("div", "ma-reply-note", "");
  status.setAttribute("role", "status");
  const send = button("ma-btn ma-btn-allow", "Send", () => submit());
  send.dataset.action = "answer";

  const sideOf = (i: number, verdict: Verdict) => (verdict === "skip" ? "Skipped" : cards[i].options[verdict === "yes" ? 0 : 1]?.label ?? verdict);
  const titleOf = (i: number) => cards[i].question.split("\n")[0];
  const left = () => verdicts.filter((v) => !v).length;

  function card(i: number): HTMLElement {
    const c = el("article", "ma-deck-card");
    const [title, ...help] = cards[i].question.split("\n");
    if (cards[i].pictures?.length) {
      const pictures = el("div", "ma-deck-pictures ma-md");
      pictures.append(...cards[i].pictures!.map((source) => picture(source, "", show)));
      c.append(pictures);
    }
    c.append(el("div", "ma-deck-title", title));
    if (help.length) c.append(el("div", "ma-deck-help", help.join("\n")));
    c.append(el("span", "ma-deck-stamp yes", sideOf(i, "yes")), el("span", "ma-deck-stamp no", sideOf(i, "no")));
    c.addEventListener("pointerdown", (e) => drag(c, e));
    c.addEventListener("dragstart", (e) => e.preventDefault()); // a picture on it
    return c;
  }

  function draw(): void {
    const isDone = at === cards.length;
    all.classList.toggle("done", isDone);
    count.textContent = isDone ? "All decided. Click one to change it." : `${at + 1} of ${cards.length}`;
    for (const old of [...stack.children]) if (!old.classList.contains("flying")) old.remove();
    if (isDone) {
      stack.prepend(...cards.map((_, i) => {
        const row = button("ma-deck-row", "", () => go(i));
        const verdict = el("span", `ma-deck-verdict ${verdicts[i] ?? ""}`, sideOf(i, verdicts[i] ?? "skip"));
        const words = el("span", "", titleOf(i));
        if (notes[i].trim()) words.append(el("small", "", notes[i].trim()));
        row.append(verdict, words);
        return row;
      }));
    } else {
      const top = card(at);
      if (verdicts[at]) top.dataset.verdict = verdicts[at];
      // Only their edges show, so they need nothing on them.
      const behind = [2, 1].filter((n) => at + n < cards.length).map((n) => {
        const blank = el("div", "ma-deck-card behind");
        blank.style.setProperty("--n", String(n));
        return blank;
      });
      stack.prepend(...behind, top);
      no.textContent = `✕ ${sideOf(at, "no")}`;
      yes.textContent = `✓ ${sideOf(at, "yes")}`;
    }
    jot.value = notes[at] ?? "";
    jot.hidden = isDone || !notes[at];
    note.textContent = jot.hidden ? "Add a note" : "Remove the note";
    note.hidden = sides.hidden = isDone;
    back.disabled = at === 0;
    back.textContent = isDone ? "← Last card" : "← Card before";
    update();
    show.resized?.();
  }

  function update(): void {
    send.disabled = sending || left() > 0;
    if (!sending) status.textContent = left() ? `${left()} left. Drag the card, or use ← and →` : SEND_HINT.split(",")[0];
  }

  function go(to: number): void {
    at = Math.min(Math.max(to, 0), cards.length);
    draw();
    all.focus({ preventScroll: true });
  }

  function decide(verdict: Verdict, from = 0): void {
    if (sending || at === cards.length) return;
    on.started();
    const top = stack.querySelector<HTMLElement>(".ma-deck-card:not(.behind, .flying)")!;
    verdicts[at] = verdict;
    top.dataset.verdict = verdict;
    top.style.setProperty("--from", `${from}px`);
    top.classList.add("flying");
    top.inert = true;
    window.setTimeout(() => top.remove(), FLY_MS);
    const open = verdicts.findIndex((v, i) => !v && i > at);
    go(open >= 0 ? open : left() ? verdicts.findIndex((v) => !v) : cards.length);
  }

  function openNote(): void {
    if (at === cards.length) return;
    on.started();
    if (!jot.hidden) {
      notes[at] = "";
      return go(at);
    }
    jot.hidden = false;
    note.textContent = "Remove the note";
    show.resized?.();
    jot.focus();
  }

  function drag(top: HTMLElement, down: PointerEvent): void {
    if (down.button !== 0 || sending) return;
    let dx = 0;
    let isDragged = false;
    const move = (e: PointerEvent) => {
      dx = e.clientX - down.clientX;
      if (!isDragged && Math.abs(dx) < SLOP_PX) return;
      if (!isDragged) top.setPointerCapture(down.pointerId);
      isDragged = true;
      top.classList.add("held");
      top.style.setProperty("--dx", `${dx}px`);
      top.style.setProperty("--yes", String(Math.min(1, Math.max(0, dx / FAR_PX))));
      top.style.setProperty("--no", String(Math.min(1, Math.max(0, -dx / FAR_PX))));
    };
    const up = (e: PointerEvent) => {
      top.removeEventListener("pointermove", move);
      top.removeEventListener("pointerup", up);
      top.removeEventListener("pointercancel", up);
      if (!isDragged) return;
      // It isn't a click on the picture it began on.
      top.addEventListener("click", (click) => { click.stopPropagation(); click.preventDefault(); }, { capture: true, once: true });
      const speed = dx / Math.max(1, e.timeStamp - down.timeStamp);
      if (e.type === "pointerup" && (Math.abs(dx) > FAR_PX || Math.abs(speed) > FAST_PX_PER_MS)) return decide(dx > 0 ? "yes" : "no", dx);
      top.classList.remove("held");
      for (const name of ["--dx", "--yes", "--no"]) top.style.removeProperty(name);
    };
    top.addEventListener("pointermove", move);
    top.addEventListener("pointerup", up);
    top.addEventListener("pointercancel", up);
  }

  async function submit(): Promise<void> {
    if (sending || left()) return;
    sending = true;
    send.disabled = true;
    const answers = cards.map((_, i) => {
      const words = verdicts[i] === "skip" ? "skipped" : sideOf(i, verdicts[i]!);
      return notes[i].trim() ? `${words} (my note: ${notes[i].trim()})` : words;
    });
    if (await sendWith(status, () => on.send(answers))) return;
    sending = false;
    send.disabled = false;
  }

  jot.addEventListener("focus", on.started);
  jot.addEventListener("input", () => { notes[at] = jot.value; });
  all.addEventListener("keydown", (e) => {
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    if (e.target === jot) {
      if (e.key !== "Enter" || e.shiftKey || e.isComposing) return;
      e.preventDefault();
      e.stopPropagation();
      return all.focus({ preventScroll: true });
    }
    const acts: Record<string, () => void> = {
      ArrowRight: () => decide("yes"), ArrowLeft: () => decide("no"), ArrowUp: openNote, ArrowDown: () => go(at - 1), s: () => decide("skip"),
      ...(e.target === all ? { Enter: () => void submit() } : {}), // on a button it presses that
    };
    if (!Object.keys(acts).includes(e.key)) return;
    e.preventDefault();
    e.stopPropagation();
    acts[e.key]();
  });

  box.append(all, status);
  draw();
  return send;
}
