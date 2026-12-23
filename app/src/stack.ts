// Agents in the same folder share one spot: equals, lying over each other until the mouse is on them.
import type { Agent } from "./dock-ui";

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

/** The two letters that tell chats of one project apart, by what they are called. */
export function letters(a: Agent, among: Agent[]): string {
  const words = a.title === a.project ? [] : a.title.match(/[\p{L}\p{N}]+/gu) ?? [];
  if (!words.length) return String(among.indexOf(a) + 1);
  return (words.length > 1 ? [...words[0]][0] + [...words[1]][0] : [...words[0]].slice(0, 2).join("")).toUpperCase();
}

/** The stacks of `bubbles`, one for each of `agents`. The one that is `fanned` (by a session in it) is laid out.
 *  The one the user has open lies on top, unless another waits for them. */
export function renderStacks(agents: Agent[], bubbles: HTMLElement[], fanned?: string, picked?: string): HTMLElement[] {
  const place = (a: Agent) => a.session === picked && a.doing !== "asking" ? 1.5 : rank(a);
  const bubbleOf = new Map(agents.map((a, i) => [a.session, bubbles[i]]));
  return groups(agents).map((group, i) => {
    const stack = Object.assign(document.createElement("div"), { className: "stack" });
    stack.style.setProperty("--i", String(i));
    stack.style.setProperty("--n", String(group.length));
    stack.classList.toggle("many", group.length > 1);
    stack.classList.toggle("fanned", group.length > 1 && group.some((a) => a.session === fanned));
    const layers = [...group].sort((a, b) => place(a) - place(b));
    for (const [at, a] of group.entries()) {
      const bubble = bubbleOf.get(a.session)!;
      const layer = layers.indexOf(a);
      bubble.style.setProperty("--layer", String(Math.min(layer, LAYERS)));
      bubble.style.setProperty("--at", String(at)); // laid out they keep their order, so none moves under the mouse
      bubble.style.zIndex = String(group.length - layer);
      bubble.classList.toggle("under", layer > 0);
      if (group.length > 1 && !a.room && !a.crew && !bubble.querySelector(".tag")) {
        bubble.append(Object.assign(document.createElement("span"), { className: "tag letters", textContent: letters(a, group) }));
      }
      stack.append(bubble);
    }
    return stack;
  });
}

/** Lay out the stack that `bubble` is in, and no other. */
export function fanOut(dock: HTMLElement, bubble: HTMLElement | null): void {
  for (const stack of dock.querySelectorAll<HTMLElement>(".stack")) {
    const isIt = !!bubble && stack.contains(bubble) && stack.classList.contains("many");
    if (isIt && !stack.classList.contains("fanned")) stayInside(stack);
    stack.classList.toggle("fanned", isIt);
  }
}

/** Laid out it starts at its own place, unless the window ends before it does. */
export function stayInside(stack: HTMLElement): void {
  if (document.body.classList.contains("corner")) return; // away from the corner, where there is room
  const flat = document.body.classList.contains("flat");
  const box = stack.getBoundingClientRect();
  const [start, size, room] = flat ? [box.left, box.width, window.innerWidth] : [box.top, box.height, window.innerHeight];
  const over = start + size * stack.children.length - room;
  stack.style.setProperty("--back", `${-Math.max(0, Math.min(over, start))}px`);
}
