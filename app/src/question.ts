import { deck } from "./deck";
import { picture, type MessageHandlers } from "./markdown";

/** A change to files, whose lines begin with `+`, `-` or a space, in the colors for that. */
export function diffLines(diff: string, className = ""): HTMLElement {
  const all = el("pre", `diff ${className}`.trim());
  all.append(...diff.split("\n").map((line) => el("span", line.startsWith("+") ? "added" : line.startsWith("-") ? "removed" : "", `${line}\n`)));
  return all;
}

/** One question; mirrors `QuestionSpec` in crates/protocol. */
export type Question = {
  question: string;
  /** Empty when the answer is typed. */
  options: { label: string; description: string }[];
  multi_select: boolean;
  /** Options (by index) the agent picked in advance. */
  selected: number[];
  value: string;
  /** What it is about: files on this PC, web pages, or drawings as `data:` URLs. */
  pictures?: string[];
  /** A password or the like: it isn't shown while it is typed. */
  secret?: boolean;
  /** Only the options will do. */
  closed?: boolean;
  /** It can't stay empty, though it is one of several. */
  required?: boolean;
  /** One of a stack to swipe through: yes, no, or skipped. */
  card?: boolean;
};

export type QuestionHandlers = {
  /** One answer per question. Rejects with a message to show when they were not delivered. */
  send: (answers: string[]) => Promise<void>;
  /** The user started answering. */
  started: () => void;
};

export const SEND_HINT = "Enter sends, Shift+Enter for a new line";
export const GUESS_HINT = "Tab puts the suggestion in the field, Enter sends";

/** Run `deliver`, telling the user in `note` how it goes. False when it didn't arrive. */
export async function sendWith(note: HTMLElement, deliver: () => Promise<void>): Promise<boolean> {
  note.classList.remove("ma-reply-failed");
  note.textContent = "Sending…";
  try {
    await deliver();
    return true;
  } catch (e) {
    note.classList.add("ma-reply-failed");
    note.textContent = typeof e === "string" ? e : "That didn't send. Nothing you entered is lost.";
    return false;
  }
}

/** From how many answers on the user may want more than one. */
const SEVERAL = 3;

/** One-click answers. `send` gets the one that was clicked, or several of them as a list. */
export function quickAnswers(texts: string[], send: (text: string) => void): HTMLButtonElement[] {
  const several = el("button", "ma-several", "Pick several") as HTMLButtonElement;
  let picked: Set<string> | undefined;
  const chips = texts.map((text) => {
    const chip = el("button", "ma-quick", text) as HTMLButtonElement;
    chip.title = `Send: ${text}`;
    chip.addEventListener("click", () => {
      if (!picked) return send(text);
      if (!picked.delete(text)) picked.add(text);
      chip.setAttribute("aria-checked", String(picked.has(text)));
      several.disabled = !picked.size;
      several.textContent = picked.size ? `Send ${picked.size} picked` : "Pick some";
    });
    return chip;
  });
  several.addEventListener("click", () => {
    if (picked) return send(texts.filter((t) => picked!.has(t)).map((t, _, all) => (all.length > 1 ? `- ${t}` : t)).join("\n"));
    picked = new Set();
    several.disabled = true;
    several.textContent = "Pick some";
    for (const chip of chips) {
      chip.setAttribute("role", "checkbox");
      chip.setAttribute("aria-checked", "false");
      chip.removeAttribute("title");
    }
  });
  const all = texts.length < SEVERAL ? chips : [...chips, several];
  for (const button of all) button.type = "button";
  return all;
}

/** The longest options that still fit next to each other. */
const PAIR_CHARS = 24;

function el(tag: string, className: string, text = ""): HTMLElement {
  const e = document.createElement(tag);
  e.className = className;
  e.textContent = text;
  return e;
}

/** Show `questions` in `box`. With `on`, they can be answered: returns the Send button. */
export function questionForm(box: HTMLElement, questions: Question[], on?: QuestionHandlers, show: MessageHandlers = {}): HTMLButtonElement | null {
  if (on && questions.length && questions.every((q) => q.card)) return deck(box, questions, on, show);
  const list = el("div", "ma-questions");
  const answers: (() => string)[] = [];
  // One pick-one question: clicking an option is the whole answer.
  const oneClick = questions.length === 1 && !questions[0].multi_select;

  const note = el("div", "ma-reply-note", SEND_HINT);
  note.setAttribute("role", "status");
  const send = el("button", "ma-btn ma-btn-allow", "Send") as HTMLButtonElement;
  send.dataset.action = "answer";

  let sending = false;
  // A pick-many question may be left empty, and so may a text field among other questions.
  const unanswered = () => questions.filter((q, i) =>
    !answers[i]() && !q.multi_select && (q.required || q.options.length > 0 || questions.length === 1)).length;
  const update = () => {
    const missing = unanswered();
    send.disabled = sending || missing > 0;
    if (!sending) note.textContent = missing > 0 && questions.length > 1 ? `${missing} left to answer` : SEND_HINT;
  };
  const submit = async () => {
    if (sending || unanswered() > 0) return;
    sending = true;
    send.disabled = true;
    const texts = questions.map((q, i) => answers[i]() || (q.multi_select ? "none" : "left blank"));
    if (await sendWith(note, () => on!.send(texts))) return;
    sending = false;
    send.disabled = false;
  };

  for (const q of questions) {
    const part = el("section", "ma-question");
    const [title, ...help] = q.question.split("\n");
    // A single question is the box's headline already.
    if (questions.length > 1) part.append(el("div", "ma-question-title", title));
    if (help.length) part.append(el("div", "ma-question-help", help.join("\n")));
    if (q.pictures?.length) {
      const pictures = el("div", "ma-question-pictures ma-md");
      pictures.append(...q.pictures.map((source) => picture(source, "", show)));
      part.append(pictures);
    }

    const picked = new Set(q.selected);
    const cards = q.options.map((o) => {
      const card = el(on ? "button" : "div", "ma-option");
      card.append(el("div", "ma-option-label", o.label));
      if (o.description) card.append(el("div", "ma-option-desc", o.description));
      return card;
    });
    const mark = () => cards.forEach((c, i) => c.setAttribute("aria-checked", String(picked.has(i))));
    if (cards.length) {
      const options = el("div", "ma-options");
      const isPair = q.options.length === 2 && q.options.every((o) => !o.description && o.label.length <= PAIR_CHARS);
      options.classList.toggle("ma-pair", isPair);
      options.append(...cards);
      part.append(options);
    }

    if (on) {
      const field = el("textarea", "ma-reply") as HTMLTextAreaElement;
      field.classList.toggle("ma-secret", !!q.secret);
      field.rows = 1;
      field.value = q.value;
      field.placeholder = cards.length ? "Something else…" : "Type your answer…";
      field.setAttribute("aria-label", cards.length ? `Something else: ${title}` : title);
      if (!q.closed) part.append(field);

      cards.forEach((card, i) => {
        card.classList.add("ma-option-clickable");
        card.setAttribute("role", q.multi_select ? "checkbox" : "radio");
        card.addEventListener("click", () => {
          on.started();
          if (!q.multi_select) {
            picked.clear();
            field.value = "";
          }
          if (!picked.delete(i)) picked.add(i);
          mark();
          update();
          if (oneClick) void submit();
        });
      });
      field.addEventListener("focus", on.started);
      field.addEventListener("input", () => {
        if (!q.multi_select && field.value.trim()) picked.clear(); // it's this instead of an option
        mark();
        update();
      });
      field.addEventListener("keydown", (e) => {
        if (e.key !== "Enter" || e.shiftKey || e.isComposing) return;
        e.preventDefault();
        void submit();
      });
      mark();
      answers.push(() => [...[...picked].sort((a, b) => a - b).map((i) => q.options[i].label), field.value.trim()]
        .filter(Boolean).join(", "));
    }
    list.append(part);
  }

  box.append(list);
  if (!on) return null;
  send.addEventListener("click", () => void submit());
  box.append(note);
  update();
  return send;
}
