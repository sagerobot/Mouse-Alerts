// Agents in the same folder share one spot: equals, lying over each other until the mouse is on them, or side by side if the
// user wants that.
import { badge, nameRoom, pitch, shortName, type Agent } from "./dock-ui";

const URGENT: Agent["doing"][] = ["asking", "done", "working", "stopped"];
/** How many of those under the top one show. */
const LAYERS = 2;

/** Which one lies on top: who needs the user, then who has something to read, then who is at work. */
const rank = (a: Agent) => URGENT.indexOf(a.doing) * 2 + (a.unread ? 0 : 1) + (a.doing === "done" && a.seen ? 4 : 0);

/** The agents of each project, in order of appearance. */
export function groups(agents: Agent[]): Agent[][] {
  const by = new Map<string, Agent[]>();
  for (const a of agents) {
    const key = a.pc ? "" : a.project;
    by.set(key, [...(by.get(key) ?? []), a]);
  }
  return [...by.values()];
}

/** A place along the edge: the agents there, and all of their project. */
export type Spot = { agents: Agent[]; among: Agent[] };

/** One for each project; with `isOpen` one for each agent, as long as there are at most `most`. The largest projects stay
 *  stacked if not all fit. */
export function spots(agents: Agent[], isOpen = false, most = Infinity): Spot[] {
  const all = groups(agents);
  let free = most - all.length;
  const open = new Set(isOpen ? [...all].sort((a, b) => a.length - b.length).filter((g) => (free -= g.length - 1) >= 0) : []);
  return all.flatMap((among) => (open.has(among) ? among.map((a) => ({ agents: [a], among })) : [{ agents: among, among }]));
}

/** The two letters that tell chats of one project apart, by what they are called. */
export function letters(a: Agent, among: Agent[]): string {
  const words = a.title === a.project ? [] : a.title.match(/[\p{L}\p{N}]+/gu) ?? [];
  if (!words.length) return String(among.indexOf(a) + 1);
  return (words.length > 1 ? [...words[0]][0] + [...words[1]][0] : [...words[0]].slice(0, 2).join("")).toUpperCase();
}

/** Where its project is spread out, `bubble` has what is in its corner large, and what was large in the corner: `dock.css`. */
function addOwnFace(bubble: HTMLElement): void {
  const [face, tag] = [bubble.querySelector<HTMLElement>(".face")!, bubble.querySelector(".tag")!];
  const small = face.cloneNode(true) as HTMLElement;
  small.querySelector(".tag")?.remove();
  small.classList.replace("face", "home");
  const own = Object.assign(document.createElement("span"), { className: "own" });
  own.classList.toggle("emoji", !tag.classList.contains("letters"));
  own.append(...tag.cloneNode(true).childNodes);
  face.append(own, small);
  bubble.classList.add("swaps");
}

/** The stacks of `bubbles`, one for each of `spots`. Those with one of the sessions `fanned` are laid out.
 *  The one the user has open lies on top, unless another waits for them. */
export function renderStacks(spots: Spot[], bubbles: HTMLElement[], fanned: (string | undefined)[] = [], picked?: string): HTMLElement[] {
  const place = (a: Agent) => a.session === picked && a.doing !== "asking" ? 1.5 : rank(a);
  const bubbleOf = new Map(bubbles.map((b) => [b.dataset.session, b]));
  const whose = document.documentElement.dataset.ownFaces;
  return spots.map(({ agents: group, among }, i) => {
    const stack = Object.assign(document.createElement("div"), { className: "stack" });
    stack.style.setProperty("--i", String(i));
    stack.style.setProperty("--n", String(group.length));
    stack.classList.toggle("many", group.length > 1);
    stack.classList.toggle("fanned", group.length > 1 && group.some((a) => fanned.includes(a.session)));
    if (group.length < among.length) {
      stack.classList.add("kin");
      stack.classList.toggle("first", group[0] === among[0]);
      stack.classList.toggle("last", group[0] === among.at(-1));
    }
    const layers = [...group].sort((a, b) => place(a) - place(b));
    for (const [at, a] of group.entries()) {
      const bubble = bubbleOf.get(a.session)!;
      const layer = layers.indexOf(a);
      bubble.style.setProperty("--layer", String(Math.min(layer, LAYERS)));
      bubble.style.setProperty("--at", String(at)); // laid out they keep their order, so none moves under the mouse
      bubble.style.zIndex = String(group.length - layer);
      bubble.classList.toggle("under", layer > 0);
      if (among.length > 1 && !a.crew && !bubble.querySelector(".tag")) {
        bubble.append(Object.assign(document.createElement("span"), { className: "tag letters", textContent: letters(a, among) }));
      }
      // In a project without a picture its own icon is large anyway.
      const isSmall = !badge(a) || !!bubble.querySelector(".face .tag");
      if (among.length > 1 && isSmall && whose !== "none" && (whose === "all" || !a.crew?.leads)) addOwnFace(bubble);
      if (nameRoom()) {
        const [own, project] = [shortName(a, among.length === 1), a.project].map((textContent) => Object.assign(document.createElement("span"), { className: "caption", textContent }));
        bubble.append(own);
        if (group.length > 1) {
          project.classList.add("of-project");
          bubble.append(project);
        }
      }
      stack.append(bubble);
    }
    return stack;
  });
}

/** Where the middle of the picture is on the top bubble of `stack`, in the dock; the name under it is outside of that. */
export function faceAt(stack: HTMLElement): [x: number, y: number] {
  const long = isIn("flat") ? stack.offsetWidth : stack.offsetHeight;
  return [stack.offsetLeft + stack.offsetWidth / 2, stack.offsetTop + (stack.offsetHeight - (long / pitch()) * nameRoom()) / 2];
}

/** From where to where along the edge there is room, or something is, from the middle of the dock. */
export type Reach = [from: number, to: number];

/** How far each is moved from where it is with all of them stacked. */
const moves = new WeakMap<Element, number>();
const isIn = (name: string) => document.body.classList.contains(name);
/** What sits along the edge, in that order. */
const along = (dock: HTMLElement) => [...dock.children].filter((e): e is HTMLElement => e.matches(".stack, .tools, .handle"));

/** How far `inside` is moved now. */
export function movedBy(dock: HTMLElement, inside: Element | null): number {
  const item = along(dock).find((e) => e.contains(inside));
  return (item && moves.get(item)) ?? 0;
}

/** Lay out the stack that `bubble` is in. Those that are laid out already stay so, or what is under the mouse would move.
 *  Without a bubble, all go back to their places. */
export function fanOut(dock: HTMLElement, bubble: Element | null, room: Reach): void {
  for (const stack of dock.querySelectorAll<HTMLElement>(".stack")) {
    const isIt = !!bubble && stack.contains(bubble) && stack.classList.contains("many");
    const stays = !!bubble && !isIn("corner") && stack.classList.contains("fanned"); // in a corner they would lie over each other
    stack.classList.toggle("fanned", isIt || stays);
  }
  makeRoom(dock, room);
}

/** Those after a stack that is laid out move on to make room; the ones before it stay. Only when the end of the `room` is
 *  reached all move back, and when all of it is full the stack lies over the others.
 *  `isNew`: they were just drawn, and belong there at once. Returns where all of it is. */
export function makeRoom(dock: HTMLElement, room: Reach, isNew = false): Reach {
  const items = along(dock);
  const [flat, last] = [isIn("flat"), items.at(-1)];
  if (!last || isIn("corner")) { // there it goes away from the corner, where there is room
    for (const item of items) {
      item.style.translate = "";
      moves.delete(item);
    }
    return [0, 0];
  }
  const middle = (flat ? dock.offsetWidth : dock.offsetHeight) / 2;
  const start = (e: HTMLElement) => (flat ? e.offsetLeft : e.offsetTop) - middle;
  const size = (e: HTMLElement) => (flat ? e.offsetWidth : e.offsetHeight);
  const [from, to] = [start(items[0]), start(last) + size(last)];
  const isFanned = (e: HTMLElement) => e.classList.contains("fanned");
  const free = Math.max(0, room[1] - room[0] - (to - from));
  const more = Math.min(free, items.filter(isFanned).reduce((sum, e) => sum + size(e) * (e.children.length - 1), 0));
  const all = Math.max(room[0] - from, Math.min(0, room[1] - to - more));
  dock.classList.toggle("settling", isNew);
  let pushed = 0;
  for (const item of items) {
    const by = all + pushed;
    moves.set(item, by);
    item.style.translate = by ? (flat ? `${by}px 0` : `0 ${by}px`) : "";
    if (!isFanned(item)) continue;
    const long = size(item) * item.children.length;
    pushed = Math.min(more, pushed + long - size(item));
    const over = start(item) + by + long - room[1];
    item.style.setProperty("--back", `${-Math.max(0, Math.min(over, start(item) + by - room[0]))}px`);
  }
  if (isNew) {
    void dock.offsetWidth; // they are there before anything may move
    dock.classList.remove("settling");
  }
  return [from + all, to + all + more];
}

/** The sessions of those that are laid out. */
export const fannedIn = (dock: HTMLElement) => [...dock.querySelectorAll<HTMLElement>(".fanned .agent")].map((b) => b.dataset.session);
