// What an agent works through and what its helpers do, above the field to write to it. Everything they wrote
// goes in as text, never as HTML.
import "./work.css";
import { ago, hue, type Glimpse, type Helper, type Todo } from "./dock-ui";
import { opening } from "./gist";

/** After this long on one step, say so in another color: it may be stuck. */
const LONG_MS = 5 * 60_000;
const FEW_DONE = 3;

function element(tag: string, className: string, ...children: (Node | string)[]): HTMLElement {
  const e = document.createElement(tag);
  e.className = className;
  e.append(...children);
  return e;
}

const counted = (todos: Todo[]) => todos.filter((t) => t.progress !== "dropped");
const finished = (todos: Todo[]) => todos.filter((t) => t.progress === "done").length;
/** What it is on now, or else comes next. */
export const current = (todos: Todo[]) => todos.find((t) => t.progress === "doing") ?? todos.find((t) => t.progress === "todo");

/** A piece for each task, filled as they get done. */
function pieces(todos: Todo[]): HTMLElement {
  return element("div", "pieces", ...counted(todos).map((t) => {
    const piece = element("i", "");
    piece.dataset.progress = t.progress;
    return piece;
  }));
}

export function avatar(name: string): HTMLElement {
  const words = name.match(/[\p{L}\p{N}]+/gu) ?? ["?"];
  const letters = words.length > 1 ? [...words[0]][0] + [...words[1]][0] : [...words[0]].slice(0, 2).join("");
  const face = element("span", "helper-face", letters.toUpperCase());
  face.style.setProperty("--hue", String(hue(name)));
  return face;
}

const time = (since: number | string, now: number) => ago(now - (typeof since === "number" ? since : Date.parse(since)));

/** The line that always shows: how far it is, what it is on, and who is helping. */
export function renderWorkBar(g: Glimpse): HTMLElement[] {
  const all = counted(g.todos);
  const [done, on] = [finished(all), current(g.todos)];
  const parts: HTMLElement[] = [];
  if (all.length) {
    const ring = element("span", "work-ring", done === all.length ? "✓" : String(done));
    ring.style.setProperty("--part", String(done / all.length));
    parts.push(ring, element("span", "work-on", element("b", "", on?.text ?? "All done"), element("small", "", `${done} of ${all.length} done`)));
  }
  if (g.agents.length) {
    const names = g.agents.map((a) => a.name);
    const faces = element("span", "work-faces", ...names.slice(0, 4).map(avatar));
    const stuck = g.agents.filter((a) => a.asks);
    const said = stuck.length === 1 ? `${stuck[0].name} needs your OK` : stuck.length ? `${stuck.length} helpers need your OK`
      : names.length === 1 ? `${names[0]} is helping` : `${names.length} helpers at work`;
    parts.push(element("span", all.length ? "work-help" : "work-help work-on", faces, all.length ? element("span", "work-said", said) : element("b", "", said)));
  } else if (!all.length && g.agents_done) {
    parts.push(element("span", "work-on", element("b", "", g.agents_done === 1 ? "1 helper is done" : `${g.agents_done} helpers are done`)));
  }
  if (!parts.length) return [];
  return [element("div", "work-line", ...parts, element("span", "work-arrow")), ...(all.length ? [pieces(all)] : [])];
}

/** What is open in the panel: the tasks that are done, a helper, all the ones that are done. */
type Opened = { has(what: string): boolean; toggle(what: string): void };

const unfolded = new Set<string>();
/** That of `session`, kept while the page lives. */
export function openedIn(session: string, redraw: () => void): Opened {
  const key = (what: string) => `${session} ${what}`;
  return {
    has: (what) => unfolded.has(key(what)),
    toggle(what) {
      if (!unfolded.delete(key(what))) unfolded.add(key(what));
      redraw();
    },
  };
}
const STAMP_MS = 10_000;
/** Changes when the panel would look different: drawing it sooner cuts clicks and animations short. */
export const workStamp = (session: string, g: Glimpse | undefined) =>
  JSON.stringify([session, g?.now, g?.todos, g?.agents, g?.finished, [...unfolded], Math.floor(Date.now() / STAMP_MS)]);

function plan(g: Glimpse, now: number, opened: Opened): HTMLElement {
  const done = g.todos.filter((t) => t.progress === "done" || t.progress === "dropped");
  const folded = done.length > FEW_DONE && !opened.has("done");
  const rows = (folded ? g.todos.filter((t) => !done.includes(t)) : g.todos).map((t) => {
    const row = element("li", "task", element("span", "task-text", t.text));
    row.dataset.progress = t.progress;
    if (t.progress === "doing" && g.now) row.append(element("small", "", `${g.now.text} · ${time(g.now.at, now)}`));
    return row;
  });
  if (done.length > FEW_DONE) {
    const fold = element("button", "task-fold", folded ? `${done.length} done` : "Hide what's done");
    fold.addEventListener("click", () => opened.toggle("done"));
    const row = element("li", "task", fold);
    row.dataset.progress = "done";
    rows.unshift(row);
  }
  return element("section", "plan", element("h3", "", "The plan"), element("ol", "", ...rows));
}

function helperCard(h: Helper, now: number, opened: Opened): HTMLElement {
  const isOpen = opened.has(h.name);
  const card = element("button", "helper-card");
  card.setAttribute("aria-expanded", String(isOpen));
  card.dataset.name = h.name;
  card.append(element("div", "helper-top", avatar(h.name), element("b", "", h.name), ...(h.since ? [element("small", "", time(h.since, now))] : [])));
  if (h.task) card.append(element("div", "helper-task", h.task));
  const doing = element("div", h.asks ? "helper-now asks" : "helper-now", h.asks ? "Needs your OK" : h.now?.text ?? "Thinking");
  const busy = h.now ? now - Date.parse(h.now.at) : 0;
  if (busy >= 60_000) doing.append(element("small", busy > LONG_MS ? "long" : "", ` ${ago(busy)}`));
  card.append(doing);
  const todos = counted(h.todos ?? []);
  if (todos.length) {
    const on = current(todos);
    card.append(pieces(todos), element("small", "helper-on", `${finished(todos)} of ${todos.length}${on ? `: ${on.text}` : " done"}`));
  }
  const before = (h.before ?? []).slice(0, isOpen ? undefined : 1);
  if (before.length) {
    card.append(element("div", "helper-before", ...before.map((s) => element("div", s.failed ? "failed" : "", s.text))));
  }
  const said = h.said && (isOpen ? h.said : opening(h.said));
  if (said) card.append(element("div", "helper-said", said));
  card.addEventListener("click", () => opened.toggle(h.name));
  return card;
}

function helpers(g: Glimpse, now: number, opened: Opened): HTMLElement {
  const all = g.finished ?? [];
  const shown = opened.has("finished") ? all : all.slice(0, FEW_DONE);
  const rows = shown.map((f) => {
    const key = `${f.name} ${f.at}`;
    const row = element("button", "finished", element("b", "", f.name), element("span", "", (opened.has(key) ? f.said : opening(f.said)) || "Done"), element("small", "", time(f.at, now)));
    row.setAttribute("aria-expanded", String(opened.has(key)));
    row.addEventListener("click", () => opened.toggle(key));
    return row;
  });
  if (all.length > FEW_DONE) {
    const more = element("button", "finished-more", opened.has("finished") ? "Show fewer" : `Show ${all.length - FEW_DONE} more`);
    more.addEventListener("click", () => opened.toggle("finished"));
    rows.push(more);
  }
  const title = g.agents.length ? `Helpers, ${g.agents.length} at work` : "Helpers";
  return element("section", "helpers", element("h3", "", title),
    ...(g.agents.length ? [element("div", "helper-cards", ...g.agents.map((h) => helperCard(h, now, opened)))] : []),
    ...(rows.length ? [element("div", "finished-list", ...rows)] : []));
}

/** All of it, once that line is opened. */
export function renderWorkPanel(g: Glimpse, now: number, opened: Opened): HTMLElement[] {
  return [...(g.todos.length ? [plan(g, now, opened)] : []), ...(g.agents.length || g.finished?.length ? [helpers(g, now, opened)] : [])];
}
