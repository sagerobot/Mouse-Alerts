/** One question; mirrors `QuestionSpec` in crates/protocol. */
export type Question = {
  question: string;
  /** Empty when the answer is typed. */
  options: { label: string; description: string }[];
  multi_select: boolean;
  /** Options (by index) the agent picked in advance. */
  selected: number[];
  value: string;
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

function el(tag: string, className: string, text = ""): HTMLElement {
  const e = document.createElement(tag);
  e.className = className;
  e.textContent = text;
  return e;
}

/** Show `questions` in `box`. With `on`, they can be answered: returns the Send button. */
export function questionForm(box: HTMLElement, questions: Question[], on?: QuestionHandlers): HTMLButtonElement | null {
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
    !answers[i]() && !q.multi_select && (q.options.length > 0 || questions.length === 1)).length;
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
      options.append(...cards);
      part.append(options);
    }

    if (on) {
      const field = el("textarea", "ma-reply") as HTMLTextAreaElement;
      field.rows = 1;
      field.value = q.value;
      field.placeholder = cards.length ? "Something else…" : "Type your answer…";
      field.setAttribute("aria-label", cards.length ? `Something else: ${title}` : title);
      part.append(field);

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
