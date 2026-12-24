import type { MessageHandlers } from "./markdown";
import { aboutForm, programs } from "./projects";
import { questionForm, sendWith, type Question } from "./question";

/** What an agent asks the user: `whole` in `dock.rs`. */
export type Ask = {
  alert: number;
  kind: "approval" | "question" | "notification";
  /** The helper that asks; empty when it is the agent itself. */
  helper?: string;
  /** Its terminal asks too, and only takes the answer there. */
  inTerminal?: boolean;
  tool: string;
  summary: string;
  detail: string;
  questions: Question[];
  dangerous: boolean;
  reasons: string[];
  /** What saying yes for the rest of the session would allow; empty when that isn't offered. */
  forSession: string;
  /** It suggests a lasting agent: `HireCard` in `protocol`. */
  hire?: { name: string; icon: string; job: string; why: string; program: string } | null;
  /** It wants to start on something in a chat of its own: `StartCard` in `protocol`. */
  start?: { folder: string; is_new: boolean; task: string; program: string } | null;
};

export type Answer = (decision: "allow" | "deny", answers: string[]) => Promise<void>;

/** Long enough to stop a click that was on its way to whatever was there before. */
const GUARD_MS = 600;
const DANGER_MS = 1200;

function element(tag: string, className: string, text = ""): HTMLElement {
  return Object.assign(document.createElement(tag), { className, textContent: text });
}

const field = (label: string, input: HTMLElement) => {
  const row = element("label", "");
  row.append(element("span", "", label), input);
  return row;
};

/** What Windows doesn't take in the name of a folder. */
const NO_NAME = /[<>:"/\\|?*]|[. ]$/;

/** The chat it wants to start, to look over and change. `get`: the folder, the task and the program; nothing while that can't work. */
function startForm(card: HTMLElement, { folder, is_new, task, program }: NonNullable<Ask["start"]>, changed: () => void): () => string[] | undefined {
  const at = folder.replace(/[\\/]+$/, "").search(/[^\\/]*$/);
  const name = Object.assign(document.createElement("input"), { value: folder.replace(/[\\/]+$/, "").slice(at), maxLength: 80 });
  const parent = Object.assign(document.createElement("input"), { value: folder.slice(0, at).replace(/(?<!:)[\\/]+$/, "") });
  const what = Object.assign(document.createElement("textarea"), { value: task, rows: 7 });
  const runs = programs(program);
  const who = element("div", "hire-who");
  who.append(element("b", "", `📁 ${name.value}`), element("span", "", folder));
  const says = element("div", "start-task", task);
  const form = element("div", "start-form");
  form.append(...(is_new ? [field("Name", name), field("In this folder", parent)] : []), field("What should it do?", what), runs.part);
  form.hidden = true;
  const change = element("button", "in-text", "Change it first");
  change.addEventListener("click", () => {
    [form.hidden, who.hidden, says.hidden, change.hidden] = [false, is_new, true, true];
    (is_new ? name : what).focus();
  });
  for (const each of [name, parent, what]) each.addEventListener("input", changed);
  card.append(who, says, change, form);
  return () => {
    const [called, where] = [name.value.trim(), parent.value.trim().replace(/[\\/]+$/, "")];
    if (!what.value.trim() || (is_new && (!called || NO_NAME.test(called) || !where))) return undefined;
    return [is_new ? `${where}\\${called}` : folder, what.value.trim(), runs.get()];
  };
}

/** `ask` with the buttons to answer it. Everything the agent wrote goes in as text. */
export function renderAsk(ask: Ask, answer: Answer, show: MessageHandlers): HTMLElement {
  const card = element("section", "ask");
  card.classList.toggle("ma-danger", ask.dangerous);
  if (ask.helper) card.append(element("div", "ask-who", `Its helper: ${ask.helper}`));
  const buttons = element("div", "ask-buttons");
  const note = element("div", "ma-reply-note");
  note.setAttribute("role", "status");
  const button = (label: string, className: string, answers: () => string[] = () => [], decision: "allow" | "deny" = "allow") => {
    const b = element("button", `ma-btn ${className}`, label) as HTMLButtonElement;
    b.addEventListener("click", async () => {
      const all = [...buttons.querySelectorAll("button")];
      for (const each of all) each.disabled = true;
      if (!await sendWith(note, () => answer(decision, answers()))) for (const each of all) each.disabled = false;
    });
    return b;
  };
  if (ask.start) {
    card.classList.add("hire");
    card.append(element("h2", "", ask.summary));
    const start = button("Start", "ma-btn-allow", () => ["start", ...get()!]);
    const get = startForm(card, ask.start, () => { start.disabled = !get(); });
    card.append(note);
    buttons.append(start, button("Not now", "ma-btn-ask", () => ["Not now"]));
  } else if (ask.hire) {
    const { why, ...about } = ask.hire;
    const fields = aboutForm(about, 3);
    const form = element("div", "start-form");
    form.append(...fields.parts);
    form.hidden = true;
    const who = element("div", "hire-who");
    who.append(element("b", "", `${about.icon} ${about.name}`), element("span", "", about.job.split("\n")[0]));
    const change = element("button", "in-text", "Change it first") as HTMLButtonElement;
    change.addEventListener("click", () => {
      [form.hidden, who.hidden, change.hidden] = [false, true, true];
      fields.name.focus();
    });
    const hire = button(`Hire ${about.name}`.slice(0, 30), "ma-btn-allow", () => {
      const now = fields.get();
      return ["hire", now.icon, now.name, now.job, now.program];
    });
    const check = () => {
      const now = fields.get();
      hire.textContent = `Hire ${now.name}`.slice(0, 30);
      hire.disabled = !now.name || !now.job;
    };
    for (const each of [fields.name, fields.job]) each.addEventListener("input", check);
    card.classList.add("hire");
    card.append(element("h2", "", ask.summary), who, element("div", "hire-why", why), change, form, note);
    buttons.append(hire, button("Keep it in this chat", "ma-btn-ask", () => ["Keep it in this chat"]));
  } else if (ask.kind === "question") {
    if (ask.questions.length === 1) card.append(element("h2", "", ask.questions[0].question.split("\n")[0]));
    if (ask.detail) card.append(element("div", "ask-detail", ask.detail));
    const send = questionForm(card, ask.questions, { send: (answers) => answer("allow", answers), started: () => {} }, show);
    buttons.append(send!);
  } else {
    if (ask.dangerous && ask.reasons.length) card.append(element("div", "ask-why", `⚠ ${ask.reasons.join(", ")}`));
    card.append(element("h2", "", ask.summary || `${ask.tool} needs your OK`));
    if (ask.detail) card.append(element("pre", "ask-detail", ask.detail));
    const yes = [button("Approve", "ma-btn-allow")];
    if (ask.forSession) {
      const always = button("Approve for this session", "ma-btn-ask", () => ["session"]);
      always.title = `Don't ask again in this session: ${ask.forSession}`;
      yes.push(always);
    }
    if (ask.dangerous) {
      for (const b of yes) {
        b.disabled = true;
        window.setTimeout(() => { b.disabled = false; }, DANGER_MS);
      }
    }
    buttons.append(...yes, button("Deny", "ma-btn-deny", undefined, "deny"));
    card.append(note);
  }
  if (ask.inTerminal) card.append(element("div", "ask-who", "Answer it in its terminal, where it asks now."));
  else card.append(buttons);
  // It comes in by itself, where the user may be about to click something else.
  card.inert = true;
  window.setTimeout(() => { card.inert = false; }, GUARD_MS);
  return card;
}
