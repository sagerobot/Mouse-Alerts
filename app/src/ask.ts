import type { MessageHandlers } from "./markdown";
import { questionForm, sendWith, type Question } from "./question";

/** What an agent asks the user: `whole` in `dock.rs`. */
export type Ask = {
  alert: number;
  kind: "approval" | "question" | "notification";
  tool: string;
  summary: string;
  detail: string;
  questions: Question[];
  dangerous: boolean;
  reasons: string[];
  /** What saying yes for the rest of the session would allow; empty when that isn't offered. */
  forSession: string;
};

export type Answer = (decision: "allow" | "deny", answers: string[]) => Promise<void>;

/** Long enough to stop a click that was on its way to whatever was there before. */
const GUARD_MS = 600;
const DANGER_MS = 1200;

function element(tag: string, className: string, text = ""): HTMLElement {
  return Object.assign(document.createElement(tag), { className, textContent: text });
}

/** `ask` with the buttons to answer it. Everything the agent wrote goes in as text. */
export function renderAsk(ask: Ask, answer: Answer, show: MessageHandlers): HTMLElement {
  const card = element("section", "ask");
  card.classList.toggle("ma-danger", ask.dangerous);
  const buttons = element("div", "ask-buttons");
  if (ask.kind === "question") {
    if (ask.questions.length === 1) card.append(element("h2", "", ask.questions[0].question.split("\n")[0]));
    if (ask.detail) card.append(element("div", "ask-detail", ask.detail));
    const send = questionForm(card, ask.questions, { send: (answers) => answer("allow", answers), started: () => {} }, show);
    buttons.append(send!);
  } else {
    if (ask.dangerous && ask.reasons.length) card.append(element("div", "ask-why", `⚠ ${ask.reasons.join(", ")}`));
    card.append(element("h2", "", ask.summary || `${ask.tool} needs your OK`));
    if (ask.detail) card.append(element("pre", "ask-detail", ask.detail));
    const note = element("div", "ma-reply-note");
    note.setAttribute("role", "status");
    const button = (label: string, className: string, decision: "allow" | "deny", answers: string[] = []) => {
      const b = element("button", `ma-btn ${className}`, label) as HTMLButtonElement;
      b.addEventListener("click", async () => {
        const all = [...buttons.querySelectorAll("button")];
        for (const each of all) each.disabled = true;
        if (!await sendWith(note, () => answer(decision, answers))) for (const each of all) each.disabled = false;
      });
      return b;
    };
    const yes = [button("Approve", "ma-btn-allow", "allow")];
    if (ask.forSession) {
      const always = button("Approve for this session", "ma-btn-ask", "allow", ["session"]);
      always.title = `Don't ask again in this session: ${ask.forSession}`;
      yes.push(always);
    }
    if (ask.dangerous) {
      for (const b of yes) {
        b.disabled = true;
        window.setTimeout(() => { b.disabled = false; }, DANGER_MS);
      }
    }
    buttons.append(...yes, button("Deny", "ma-btn-deny", "deny"));
    card.append(note);
  }
  card.append(buttons);
  // It comes in by itself, where the user may be about to click something else.
  card.inert = true;
  window.setTimeout(() => { card.inert = false; }, GUARD_MS);
  return card;
}
