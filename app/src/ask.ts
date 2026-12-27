import { showMarkdown, type MessageHandlers } from "./markdown";
import { sayWhy } from "./why";
import { holdUntilRead, plainly } from "./careful";
import { aboutForm, leadChip, runsIn, setLead, type About } from "./projects";
import type { Runs } from "./runs";
import { diffLines, questionForm, sendWith, type Question } from "./question";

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
  /** How it would change files, what a yes is called, and whether `detail` is a plan: as in `Payload`. */
  diff?: string;
  yes?: string;
  plan?: boolean;
  /** The questions can be turned down as a whole. */
  canRefuse?: boolean;
  questions: Question[];
  dangerous: boolean;
  reasons: string[];
  /** What saying yes for the rest of the session would allow; empty when that isn't offered. */
  forSession: string;
  /** A no can come with a reason. */
  takesReason?: boolean;
  /** It suggests lasting agents: `HireCard` in `protocol`. Without a `team` it is only one, from an older add-on. */
  hire?: Suggested & { why: string; team?: Suggested[] } | null;
  /** It wants to start on something in a chat of its own: `StartCard` in `protocol`. */
  start?: { folder: string; is_new: boolean; task: string } & Runs | null;
};

type Suggested = About & { leads?: boolean };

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

/** The chat it wants to start, to look over and change. `get`: the folder, the task and what it runs in; nothing while that can't work. */
function startForm(card: HTMLElement, { folder, is_new, task, ...first }: NonNullable<Ask["start"]>, changed: () => void): () => string[] | undefined {
  const at = folder.replace(/[\\/]+$/, "").search(/[^\\/]*$/);
  const name = Object.assign(document.createElement("input"), { value: folder.replace(/[\\/]+$/, "").slice(at), maxLength: 80 });
  const parent = Object.assign(document.createElement("input"), { value: folder.slice(0, at).replace(/(?<!:)[\\/]+$/, "") });
  const what = Object.assign(document.createElement("textarea"), { value: task, rows: 7 });
  const runs = runsIn(first);
  const who = element("div", "hire-who");
  who.append(element("b", "", `📁 ${name.value}`), element("span", "", folder));
  const says = element("div", "start-task", task);
  const form = element("div", "start-form");
  form.append(...(is_new ? [field("Name", name), field("In this folder", parent)] : []), field("What should it do?", what));
  form.hidden = true;
  const change = element("button", "in-text", "Change it first");
  change.addEventListener("click", () => {
    [form.hidden, who.hidden, says.hidden, change.hidden] = [false, is_new, true, true];
    (is_new ? name : what).focus();
  });
  for (const each of [name, parent, what]) each.addEventListener("input", changed);
  card.append(who, says, change, form, runs.part);
  return () => {
    const [called, where] = [name.value.trim(), parent.value.trim().replace(/[\\/]+$/, "")];
    if (!what.value.trim() || (is_new && (!called || NO_NAME.test(called) || !where))) return undefined;
    return [is_new ? `${where}\\${called}` : folder, what.value.trim(), ...Object.values(runs.get())];
  };
}

/** The agents it suggests, to look over, change or leave out. `get`: those to hire; `at` is the place each had in `team`. */
function teamForm(card: HTMLElement, team: Suggested[], changed: () => void): () => (Suggested & { at: number })[] {
  const rows = team.map((about, at) => {
    const fields = aboutForm(about, 3);
    const form = element("div", "start-form");
    form.append(...fields.parts.filter((p) => p !== fields.runs));
    form.hidden = true;
    const keep = Object.assign(document.createElement("input"), { type: "checkbox", checked: true, title: "Hire this one" });
    keep.setAttribute("aria-label", `Hire ${about.name}`);
    keep.addEventListener("change", changed);
    const who = element("div", "hire-who");
    const words = element("div", "");
    words.append(element("b", "", `${about.icon} ${about.name}`), element("span", "", about.job.split("\n")[0]));
    const change = element("button", "in-text", team.length > 1 ? "Change" : "Change it first");
    change.addEventListener("click", () => {
      [form.hidden, words.hidden, change.hidden] = [false, true, true];
      fields.name.focus();
    });
    const lead = leadChip(!!about.leads, () => {
      for (const other of rows) if (other.lead !== lead) setLead(other.lead, false);
      changed();
    });
    lead.hidden = team.length < 2 && !about.leads;
    for (const each of [fields.name, fields.job]) each.addEventListener("input", changed);
    who.append(...(team.length > 1 ? [keep] : []), words, lead, change);
    card.append(who, form, fields.runs);
    return { at, fields, keep, lead };
  });
  return () => rows.filter((r) => r.keep.checked).map((r) => ({ at: r.at, ...r.fields.get(), leads: r.lead.getAttribute("aria-pressed") === "true" }));
}

function planOf(ask: Ask, show: MessageHandlers): HTMLElement {
  const plan = element("div", "ask-detail ask-plan ma-md");
  showMarkdown(plan, ask.detail, show);
  return plan;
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
    const { why, team, ...one } = ask.hire;
    card.classList.add("hire");
    card.append(element("h2", "", ask.summary), element("div", "hire-why", why));
    const hire = button("", "ma-btn-allow", () => {
      const now = get();
      return team?.length ? ["hire", JSON.stringify(now)] : ["hire", now[0].icon, now[0].name, now[0].job, now[0].program];
    });
    const check = () => {
      const now = get();
      hire.textContent = now.length === 1 ? `Hire ${now[0].name}`.slice(0, 30) : `Hire ${now.length === team?.length ? "all " : ""}${now.length}`;
      hire.disabled = !now.length || now.some((a) => !a.name || !a.job);
    };
    const get = teamForm(card, team?.length ? team : [one], check);
    check();
    card.append(note);
    buttons.append(hire, button("Keep it in this chat", "ma-btn-ask", () => ["Keep it in this chat"]));
  } else if (ask.kind === "question") {
    if (ask.questions.length === 1 && !ask.questions[0].card) card.append(element("h2", "", ask.questions[0].question.split("\n")[0]));
    else if (ask.canRefuse) card.append(element("h2", "", ask.summary)); // a form of a connected tool
    if (ask.plan) card.append(planOf(ask, show));
    else if (ask.detail) card.append(element("div", "ask-detail", ask.detail));
    const send = questionForm(card, ask.questions, { send: (answers) => answer("allow", answers), started: () => {} }, show);
    buttons.append(send!, ...(ask.canRefuse ? [button("Not now", "ma-btn-ask", undefined, "deny")] : []));
  } else {
    let command: HTMLElement | null = null;
    if (ask.dangerous && ask.reasons.length) card.append(element("div", "ask-why", `⚠ ${ask.reasons.join(", ")}`));
    card.append(element("h2", "", ask.summary || `${ask.tool} needs your OK`));
    if (ask.plan) card.append(planOf(ask, show));
    else if (ask.detail) {
      command = element("pre", "ask-detail");
      command.append(...plainly(ask.detail));
      card.append(command);
    }
    if (ask.diff) card.append(diffLines(ask.diff, "ask-detail"));
    const yes = [button(ask.yes || "Approve", "ma-btn-allow")];
    if (ask.forSession) {
      const always = button("Approve for this session", "ma-btn-ask", () => ["session"]);
      always.title = `Don't ask again in this session: ${ask.forSession}`;
      yes.push(always);
    }
    if (ask.dangerous) holdUntilRead(yes, command, DANGER_MS);
    const deny = button("Deny", "ma-btn-deny", () => why.said(), "deny");
    const why = sayWhy(deny, yes);
    why.link.classList.add("ma-btn", "ma-btn-ask");
    buttons.append(...yes, deny);
    if (ask.takesReason) {
      card.append(why.field);
      buttons.append(why.link);
    }
    card.append(note);
  }
  if (ask.inTerminal) card.append(element("div", "ask-who", "Answer it in its terminal, where it asks now."));
  else card.append(buttons);
  // It comes in by itself, where the user may be about to click something else.
  card.inert = true;
  window.setTimeout(() => { card.inert = false; }, GUARD_MS);
  return card;
}
