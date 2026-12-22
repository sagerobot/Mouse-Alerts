import { opening, outcome } from "./gist";

export type Agent = {
  session: string;
  project: string;
  /** What the session is called; may be empty, or the same as the project. */
  title: string;
  doing: "working" | "asking" | "done" | "stopped";
  /** When it started doing that, in ms since 1970. */
  since: number;
  /** The user closed what it said last. */
  seen: boolean;
  /** How many of its messages the user hasn't seen. */
  unread: number;
  /** What it finished with. */
  message?: string | null;
  /** What it is asking. */
  about?: string | null;
};

/** One shape each, so they can be told apart without the colors. */
const MARKS: Record<Agent["doing"], string> = {
  working: `<circle cx="10" cy="10" r="6.5" stroke-dasharray="29 12" stroke-linecap="round"/>`,
  asking: `<circle cx="10" cy="10" r="8" class="fill"/><path d="M10 5.8v5M10 14v.1" class="on"/>`,
  done: `<circle cx="10" cy="10" r="8" class="fill"/><path d="M6.6 10.3l2.3 2.3 4.5-4.9" class="on"/>`,
  stopped: `<rect x="5.5" y="5.5" width="9" height="9" rx="2"/>`,
};

function ago(ms: number): string {
  const minutes = Math.floor(ms / 60_000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? `${hours} h` : `${Math.floor(hours / 24)} d`;
}

export function describe(a: Agent, now: number): string {
  const time = ago(now - a.since);
  switch (a.doing) {
    case "working": return time === "just now" ? "Working" : `Working for ${time}`;
    case "asking": return a.about ? `Needs you: ${a.about.replace(/\s+/g, " ")}` : "Needs you";
    case "done": return (a.message && outcome(a.message)) || "Waiting for you";
    case "stopped": return `Stopped, ${time}`;
  }
}

export function name(a: Agent): string {
  return a.title && a.title !== a.project ? `${a.project} · ${a.title}` : a.project;
}

/** What goes on its bubble: the emoji its title starts with, else the project's initials. */
export function face(a: Agent): string {
  const emoji = a.title.trim().match(/^\p{Extended_Pictographic}(?:\p{Emoji_Modifier}|\uFE0F|\u200D\p{Extended_Pictographic})*/u);
  if (emoji) return emoji[0];
  const words = a.project.match(/[\p{L}\p{N}]+/gu) ?? ["?"];
  return (words.length > 1 ? [...words[0]][0] + [...words[1]][0] : [...words[0]].slice(0, 2).join("")).toUpperCase();
}

/** A project keeps its color. */
function hue(project: string): number {
  let hash = 0;
  for (const c of project) hash = (hash * 31 + c.codePointAt(0)!) % 360;
  return hash;
}

/** Whether someone waits for the user: with a question, or with something finished they haven't seen. */
export function news(agents: Agent[]): "asking" | "done" | "" {
  if (agents.some((a) => a.doing === "asking")) return "asking";
  return agents.some((a) => a.doing === "done" && !a.seen) ? "done" : "";
}

const MOST_COUNTED = 99;

/** A bubble for each agent. Everything an agent wrote goes in as text, never as HTML. */
export function renderAgents(agents: Agent[], now: number, open: (session: string) => void): HTMLElement[] {
  return agents.map((a, i) => {
    const row = document.createElement("button");
    row.className = "agent";
    row.style.setProperty("--i", String(i));
    row.style.setProperty("--hue", String(hue(a.project)));
    row.dataset.session = a.session;
    row.dataset.doing = a.doing;
    row.classList.toggle("seen", a.doing === "done" && a.seen);
    const bubble = document.createElement("span");
    bubble.className = "face";
    bubble.textContent = face(a);
    bubble.classList.toggle("emoji", /\p{Extended_Pictographic}/u.test(bubble.textContent));
    const mark = document.createElement("span");
    mark.className = "mark";
    mark.innerHTML = `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="2.2">${MARKS[a.doing]}</svg>`;
    const news = a.unread ? [element("span", "count", a.unread > MOST_COUNTED ? `${MOST_COUNTED}+` : String(a.unread))] : [];
    row.setAttribute("aria-label", `${name(a)}: ${describe(a, now)}${a.unread ? `, ${a.unread} unread` : ""}`);
    row.append(bubble, mark, ...news);
    row.addEventListener("click", () => open(a.session));
    return row;
  });
}

export type Todo = { text: string; progress: "todo" | "doing" | "done" | "dropped" };
export type Step = { text: string; at: string };
/** What an agent is up to, from its own files. */
/** Something an agent said. */
export type Message = { id: string; text: string };

export type Glimpse = {
  now?: Step | null;
  /** The last thing it said. */
  said?: string | null;
  todos: Todo[];
  /** The helpers at work; `now` is empty while one thinks. */
  agents: { name: string; now?: Step | null }[];
  agents_done: number;
  /** Whether a message would reach it now. */
  writable?: boolean;
  /** The messages the user hasn't seen, oldest first. */
  unread?: Message[];
};

const MOST_TODOS = 5;
const MOST_HELPERS = 6;

function element(tag: string, className: string, ...children: (Node | string)[]): HTMLElement {
  const e = document.createElement(tag);
  e.className = className;
  e.append(...children);
  return e;
}

/** `Running the tests`, and for how long once that is worth telling. */
function step(s: Step | null | undefined, now: number): string {
  if (!s) return "Thinking";
  const time = ago(now - Date.parse(s.at));
  return time === "just now" ? s.text : `${s.text} (${time})`;
}

/** The part of the list around what is being done now. */
export function nearby(todos: Todo[], most = MOST_TODOS): { shown: Todo[]; more: number } {
  const at = todos.findIndex((t) => t.progress === "doing" || t.progress === "todo");
  const from = Math.max(0, Math.min((at < 0 ? todos.length : at) - 1, todos.length - most));
  const shown = todos.slice(from, from + most);
  return { shown, more: todos.length - from - shown.length };
}

function todoList(todos: Todo[], most?: number): HTMLElement {
  const counted = todos.filter((t) => t.progress !== "dropped");
  const done = counted.filter((t) => t.progress === "done").length;
  const bar = element("div", "bar");
  bar.style.setProperty("--part", String(counted.length ? done / counted.length : 1));
  const { shown, more } = nearby(todos, most);
  const rows = shown.map((t) => {
    const row = element("div", "todo", t.text);
    row.dataset.progress = t.progress;
    return row;
  });
  return element("section", "todos", element("h3", "", `To do: ${done} of ${counted.length} done`), bar, ...rows,
    ...(more ? [element("div", "more", `and ${more} more`)] : []));
}

function helpers(g: Glimpse, now: number, most = MOST_HELPERS): HTMLElement {
  const rows = g.agents.slice(0, most).map((a) =>
    element("div", "helper", element("b", "", a.name), ` ${step(a.now, now)}`));
  const more = g.agents.length - rows.length;
  const count = [`${g.agents.length} at work`, g.agents_done && `${g.agents_done} done`].filter(Boolean).join(", ");
  return element("section", "helpers", element("h3", "", `Helpers: ${count}`), ...rows,
    ...(more ? [element("div", "more", `and ${more} more`)] : []));
}

/** Its to-do list and helpers, as far as it has any: up to `most` of each, or else a few. Everything
 *  goes in as text. */
export function renderWork(g: Glimpse, now: number, most?: number): HTMLElement[] {
  return [...(g.todos.length ? [todoList(g.todos, most)] : []), ...(g.agents.length ? [helpers(g, now, most)] : [])];
}

/** What `a` is doing at this moment. */
export function doingNow(a: Agent, g: Glimpse | undefined, now: number): string {
  return a.doing === "working" && g ? step(g.now, now) : describe(a, now);
}

/** The card next to the bubble of `a`. `g` comes a moment later. */
export function renderCard(a: Agent, g: Glimpse | undefined, now: number): HTMLElement[] {
  const what = element("div", "what", doingNow(a, g, now));
  what.dataset.doing = a.doing;
  const said = a.doing === "working" && g?.said && !g.unread?.length ? opening(g.said) : undefined;
  return [element("div", "who", name(a)), what, ...(said ? [element("div", "said", said)] : []), ...(g ? renderWork(g, now) : [])];
}

/** Tell a drag from a click. `drag` gets the spot that is held, on every move. */
export function dragOrClick(target: HTMLElement, drag: (x: number, y: number) => void, drop: () => void): void {
  const SLOP = 5;
  target.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    const [x, y] = [e.clientX, e.clientY];
    let dragging = false;
    const move = (m: PointerEvent) => {
      if (!dragging && Math.hypot(m.clientX - x, m.clientY - y) < SLOP) return;
      if (!dragging) target.setPointerCapture(e.pointerId); // not sooner, or no row would get its click
      dragging = true;
      drag(x, y);
    };
    const up = () => {
      target.removeEventListener("pointermove", move);
      target.removeEventListener("pointerup", up);
      target.removeEventListener("pointercancel", up);
      if (!dragging) return;
      drop();
      // The click that ends a drag is not meant for the row under it.
      const swallow = (c: Event) => c.stopPropagation();
      target.addEventListener("click", swallow, { capture: true, once: true });
      window.setTimeout(() => target.removeEventListener("click", swallow, true), 0);
    };
    target.addEventListener("pointermove", move);
    target.addEventListener("pointerup", up);
    target.addEventListener("pointercancel", up);
  });
}
