import { drawBadge } from "./badges";
import { opening, outcome } from "./gist";
import type { Curves } from "./swell";

export type Agent = {
  session: string;
  project: string;
  /** What the session is called; may be empty, or the same as the project. */
  title: string;
  /** What the user calls it, and the color they gave it: a hue. */
  name?: string | null;
  tint?: number | null;
  /** What the user put at the bottom left of its bubble. A lasting agent has its icon there. */
  badge?: string | null;
  doing: "working" | "asking" | "done" | "stopped";
  /** When it started doing that, in ms since 1970. */
  since: number;
  /** The user closed what it said last. */
  seen: boolean;
  /** How many of its messages the user hasn't seen. */
  unread: number;
  /** The box that said so came up, and the user left it. */
  ignored?: boolean;
  /** What it finished with. */
  message?: string | null;
  /** What it is asking. */
  about?: string | null;
  /** It runs without a terminal. */
  background?: boolean;
  /** It is there for the whole PC. */
  pc?: boolean;
  /** That one, or a lasting one, without a chat: clicking it leads to a new one. */
  resting?: boolean;
  /** A lasting agent of its project: `crew.rs`. */
  crew?: { id: string; name: string; icon: string; job: string; leads?: boolean };
  /** One that isn't running, and wakes up when it is written to. */
  asleep?: boolean;
};

/** What the user or the project put on its bubble. */
export type Icon = { emoji?: string; url?: string | null; chosen?: boolean;
  /** The part of the picture that has something on it: a CSS `inset()`. */
  crop?: string };

/** One shape each, so they can be told apart without the colors. */
const MARKS: Record<Agent["doing"], string> = {
  working: `<circle cx="10" cy="10" r="6.5" stroke-dasharray="29 12" stroke-linecap="round"/>`,
  asking: `<circle cx="10" cy="10" r="8" class="fill"/><path d="M10 5.8v5M10 14v.1" class="on"/>`,
  done: `<circle cx="10" cy="10" r="8" class="fill"/><path d="M6.6 10.3l2.3 2.3 4.5-4.9" class="on"/>`,
  stopped: `<rect x="5.5" y="5.5" width="9" height="9" rx="2"/>`,
};

export function ago(ms: number): string {
  const minutes = Math.floor(ms / 60_000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? `${hours} h` : `${Math.floor(hours / 24)} d`;
}

export function describe(a: Agent, now: number): string {
  if (a.crew && (a.resting || a.asleep)) return a.crew.job;
  if (a.resting) return "Ask me anything, or let me find something on this PC";
  const time = ago(now - a.since);
  switch (a.doing) {
    case "working": return time === "just now" ? "Working" : `Working for ${time}`;
    case "asking": return a.about ? `Needs you: ${a.about.replace(/\s+/g, " ")}` : "Needs you";
    case "done": return (a.message && outcome(a.message)) || "Waiting for you";
    case "stopped": return `Stopped, ${time}`;
  }
}

const called = (a: Agent) => a.name || a.title;

export function name(a: Agent): string {
  const title = called(a);
  return title && title !== a.project ? `${a.project} · ${title}` : a.project;
}

/** What goes under its bubble: its own name, without the emoji. The only one of its project has that of the project. */
export function shortName(a: Agent, isAlone: boolean): string {
  if (isAlone) return a.project;
  return (a.crew?.name || a.name || a.title).trim().replace(EMOJI, "").trim() || a.project;
}

const EMOJI = /^\p{Extended_Pictographic}(?:\p{Emoji_Modifier}|\uFE0F|\u200D\p{Extended_Pictographic})*[\u{E0100}-\u{E01EF}]?/u; // the last one: `kept` in `badges.ts`

/** What tells it from others of its project: what the user chose, else the emoji its name starts with. */
export const badge = (a: Agent) => a.badge || called(a).trim().match(EMOJI)?.[0];

/** What goes on its bubble: its badge, else the project's initials. */
export function face(a: Agent): string {
  const own = badge(a);
  if (own) return own;
  const words = a.project.match(/[\p{L}\p{N}]+/gu) ?? ["?"];
  return (words.length > 1 ? [...words[0]][0] + [...words[1]][0] : [...words[0]].slice(0, 2).join("")).toUpperCase();
}

/** A project keeps its color. */
export function hue(project: string): number {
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

/** What each agent last needed the user for, and since when it shows. */
const calls = new Map<string, { what: string; at: number }>();
/** How long its bubble calls for the user: `calling` in `dock.css`. */
const CALL_MS = 9000;

/** For how long the bubble of `a` has been calling for the user; undefined when it has no news. */
function calling(a: Agent, now: number): number | undefined {
  const what = news([a]) && `${a.doing} ${a.since}`;
  const known = calls.get(a.session);
  // One that waited already when the bubbles first came up is no news.
  const call = known?.what === what ? known : { what, at: known ? now : 0 };
  calls.set(a.session, call);
  return what && now - call.at < CALL_MS ? now - call.at : undefined;
}

function faceOf(a: Agent, icon: Icon | undefined): HTMLElement {
  const own = badge(a);
  // Chats of one project share its picture; the badge tells them apart.
  const tag = own ? [element("span", "tag", drawBadge(own))] : [];
  if (!icon?.url) {
    const text = icon?.emoji ?? face(a);
    const bubble = element("span", "face", drawBadge(text), ...(icon?.emoji ? tag : []));
    bubble.classList.toggle("emoji", /\p{Extended_Pictographic}/u.test(text));
    return bubble;
  }
  const img = Object.assign(document.createElement("img"), { src: icon.url, alt: "", draggable: false });
  if (icon.crop) img.style.setProperty("object-view-box", icon.crop);
  return element("span", "face picture-face", img, ...tag);
}

/** A bubble for each agent. Everything an agent wrote goes in as text, never as HTML. */
export function renderAgents(agents: Agent[], now: number, open: (session: string) => void, icons: ReadonlyMap<string, Icon> = new Map()): HTMLElement[] {
  return agents.map((a, i) => {
    const row = document.createElement("button");
    row.className = "agent";
    row.style.setProperty("--i", String(i));
    row.style.setProperty("--hue", String(a.tint ?? hue(a.project)));
    if (a.tint != null) {
      row.classList.add("tinted");
      row.style.setProperty("--tint-hue", String(a.tint));
    }
    row.dataset.session = a.session;
    row.dataset.doing = a.doing;
    row.classList.toggle("resting", !!a.resting);
    row.classList.toggle("seen", a.doing === "done" && a.seen);
    const bubble = faceOf(a, icons.get(a.session));
    const calls = calling(a, now);
    if (calls !== undefined) {
      row.classList.add("calling");
      row.style.setProperty("--called", `${-calls}ms`); // drawn again halfway, it goes on where it was
    }
    const mark = document.createElement("span");
    mark.className = "mark";
    mark.innerHTML = `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="2.2">${MARKS[a.doing]}</svg>`;
    const news = a.unread ? [element("span", "count", a.unread > MOST_COUNTED ? `${MOST_COUNTED}+` : String(a.unread))] : [];
    row.setAttribute("aria-label", `${name(a)}${a.crew?.leads ? " (leads)" : ""}: ${describe(a, now)}${a.unread ? `, ${a.unread} unread` : ""}`);
    mark.style.setProperty("--turned", `${-(now % SPIN_MS)}ms`); // or it would jump back each time these are made
    row.append(bubble, mark, ...news, ...(a.crew?.leads ? [element("span", "leads-mark", "★")] : []));
    row.addEventListener("click", () => open(a.session));
    return row;
  });
}

/** What the user can do besides: start an agent, look at the chats of before, and change the settings. */
export type View = "new" | "past" | "settings" | Home;
/** An agent that stays, while no chat of it shows. */
export type Home = "pc" | `crew:${string}`;
export const isHome = (view: string): view is Home => view === "pc" || view.startsWith("crew:");
const TOOLS: [View, string, string][] = [
  ["new", "Projects", `<path d="M10 4.5v11M4.5 10h11"/>`],
  ["past", "Earlier chats", `<circle cx="10" cy="10" r="6.5"/><path d="M10 6.3V10l2.6 1.7"/>`],
  ["settings", "Settings", `<g transform="translate(.7 .7) scale(.775)"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.9l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.9-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1-1.6 1.7 1.7 0 0 0-1.9.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.9 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.6-1 1.7 1.7 0 0 0-.3-1.9l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.9.3h.1a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5h.1a1.7 1.7 0 0 0 1.9-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.9v.1a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/></g>`],
];

/** Lays the bubbles of each project side by side for good, or stacks them. */
function foldButton(isOpen: boolean, set: (isOpen: boolean) => void): HTMLElement {
  const button = element("button", "tool fold");
  button.title = isOpen ? "Stack the bubbles of a project" : "Keep the bubbles of a project spread out";
  button.setAttribute("aria-label", "Keep the bubbles of a project spread out");
  button.setAttribute("aria-pressed", String(isOpen));
  const shape = isOpen ? "M6.5 3.5 10 7l3.5-3.5M6.5 16.5 10 13l3.5 3.5" : "M6.5 7 10 3.5 13.5 7M6.5 13l3.5 3.5 3.5-3.5";
  button.innerHTML = `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="${shape}"/></svg>`;
  button.addEventListener("click", () => set(!isOpen));
  return button;
}

/** `fold`: whether they are laid out for good, when there are any to lay out. */
export function renderTools(open: (view: View) => void, update?: string | null, fold?: { isOpen: boolean; set(isOpen: boolean): void }): HTMLElement {
  return element("div", "tools", ...TOOLS.map(([view, name, shape]) => {
    const label = view === "settings" && update ? `Settings: version ${update} is ready to install` : name;
    const button = element("button", "tool");
    button.title = label;
    button.dataset.view = view;
    button.setAttribute("aria-label", label);
    button.innerHTML = `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round">${shape}</svg>`;
    button.addEventListener("click", () => open(view));
    return button;
  }), ...(fold ? [foldButton(fold.isOpen, fold.set)] : []));
}

/** Where the dock is: `shown` in `dock.rs`. Null: nowhere special, so on the left. */
export type Place = { shape: "side" | "top" | "bottom" | "corner"; right: boolean; low: boolean };

/** One turn of the ring that says an agent works; also in `dock.css`. */
const SPIN_MS = 1200;

/** How everything looks, from `dock_state`. */
export type Look = { theme: string; textScale: number; bubbleScale?: number; buttonScale?: number; reduceMotion: boolean; voice?: boolean; curves?: Curves;
  /** The bubbles of a project lie side by side for good. */
  unfolded?: boolean;
  /** Who of them has its own icon large then: `OwnFaces` in `classify`. */
  ownFaces?: "others" | "all" | "none";
  /** Their names are under the bubbles. */
  names?: boolean;
  /** The version that can be installed. */
  update?: string | null };

/** Windows' own switch for animations counts too, also when it is changed meanwhile. */
const windowsIsStill = matchMedia("(prefers-reduced-motion: reduce)");
let isStill = false;
const beStill = () => document.documentElement.toggleAttribute("data-still", isStill || windowsIsStill.matches);
windowsIsStill.addEventListener("change", beStill);

export function applyLook(look: Look): void {
  const root = document.documentElement;
  root.dataset.theme = look.theme || "default";
  root.style.setProperty("--ma-text-scale", String(look.textScale));
  root.style.setProperty("--bubble-scale", String(look.bubbleScale ?? 1));
  root.style.setProperty("--button-scale", String(look.buttonScale ?? 1));
  isStill = look.reduceMotion;
  beStill();
  root.dataset.ownFaces = look.ownFaces ?? "others";
  root.toggleAttribute("data-names", !!look.names);
  root.toggleAttribute("data-voice", !!look.voice);
  root.toggleAttribute("data-update", !!look.update);
}

/** How much room the name under a bubble takes, at bubble size 1; also in `dock.css`. */
const NAME_PX = 14;
export const nameRoom = () => (document.documentElement.hasAttribute("data-names") ? NAME_PX : 0);
/** From one bubble along the edge to the next, at bubble size 1. */
export const pitch = () => 54 + (document.body.classList.contains("flat") ? 0 : nameRoom());

/** Let the styles know; they are the same for the dock and the chat. */
export function applyPlace(place: Place | null): void {
  const { shape, right, low } = place ?? { shape: "side", right: false, low: false };
  const set = (name: string, on: boolean) => document.body.classList.toggle(name, on);
  set("flat", shape === "top" || shape === "bottom");
  set("corner", shape === "corner");
  set("right", right);
  set("bottom", shape === "bottom" || (shape === "corner" && low));
}

/** What the AI service still remembers of a chat: `Cache` in `transcript`. */
export type Cache = { at: string; lasts: number; tokens: number; warm?: Warm };
/** How it is kept warm: `shown` in `warm.rs`. */
export type Warm = {
  /** The add-on in that agent knows how to. */
  can: boolean;
  /** The user wants it. */
  on: boolean;
  busy: boolean;
  error?: string | null;
  /** It waits for the user to write something. */
  rests: boolean;
  /** For how many seconds without the user it goes on. */
  for: number;
};

/** How long that lasts. After it, the next message costs a full read of the whole chat. */
export function cacheLeft(cache: Cache | null | undefined, now: number): { text: string; level: "fine" | "high" | "full" } | undefined {
  if (!cache) return undefined;
  const seconds = Math.ceil((Date.parse(cache.at) - now) / 1000 + cache.lasts);
  if (!(seconds > 0)) return { text: "ran out", level: "full" };
  const minutes = Math.floor(seconds / 60);
  if (minutes >= 10) return { text: `${minutes} min`, level: "fine" };
  return { text: `${minutes}:${String(seconds % 60).padStart(2, "0")}`, level: minutes >= 5 ? "fine" : "high" };
}

export type Todo = { text: string; progress: "todo" | "doing" | "done" | "dropped" };
export type Step = { text: string; at: string };
/** Something an agent said. */
export type Message = { id: string; text: string; seen?: boolean; /** The user wrote it. */ mine?: boolean };

/** A helper at work: `SubAgent` in `transcript`. */
export type Helper = {
  name: string;
  /** Empty while it thinks. */
  now?: Step | null;
  task?: string;
  since?: string;
  said?: string | null;
  /** The steps before `now`, the last one first. */
  before?: { text: string; failed: boolean }[];
  todos?: Todo[];
  /** It can't go on without the user's OK. */
  asks?: boolean;
};

/** What an agent is up to, from its own files. */
export type Glimpse = {
  now?: Step | null;
  /** The last thing it said. */
  said?: string | null;
  todos: Todo[];
  agents: Helper[];
  agents_done: number;
  /** The last few of those, the newest first. `at` is in ms since 1970. */
  finished?: { name: string; task: string; said: string; at: number }[];
  /** Whether a message would reach it now. */
  writable?: boolean;
  /** The messages the user hasn't seen, oldest first. */
  unread?: Message[];
  /** What both said last, oldest first, if it was asked for. */
  recent?: Message[] | null;
  cache?: Cache | null;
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
  const inOrder = [...g.agents].sort((a, b) => Number(!!b.asks) - Number(!!a.asks));
  const rows = inOrder.slice(0, most).map((a) =>
    element("div", a.asks ? "helper asks" : "helper", element("b", "", a.name), ` ${a.asks ? "Needs your OK" : step(a.now, now)}`));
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
  const left = cacheLeft(g?.cache, now);
  const cache = left && element("div", "cache", `Cache: ${left.text}${left.level === "full" ? "" : " left"}`);
  if (cache) cache.dataset.level = left.level;
  return [element("div", "who", name(a)), what, ...(cache ? [cache] : []), ...(said ? [element("div", "said", said)] : []), ...(g ? renderWork(g, now) : [])];
}

/** Tell a drag from a click. `drag` gets the spot where it began, on every move. */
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
