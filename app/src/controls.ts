import { showMarkdown, withLinks, type MessageHandlers } from "./markdown";

/** What a session that runs in the background is at: `Live` in `omp.rs`. */
export type Live = {
  session: string;
  name: string;
  provider: string;
  model: string;
  modelName: string;
  level: string;
  levels: string[];
  context: number;
  working: boolean;
  compacting: boolean;
  text: string;
  thought: string;
  message: number;
  done: boolean;
  output: string;
  commands: Command[];
  notes: { id: number; text: string; failed: boolean }[];
};
export type Command = { name: string; description?: string; input?: { hint?: string } | null; aliases?: string[] };
/** A row of OMP's model picker. */
export type Model = { provider: string; id: string; name: string; roles?: string[]; current?: boolean };

const THOUGHT_CHARS = 400;
const MOST_COMMANDS = 8;
const MOST_MODELS = 60;

function element(tag: string, className: string, ...children: (Node | string)[]): HTMLElement {
  const e = document.createElement(tag);
  e.className = className;
  e.append(...children);
  return e;
}

/** What the agent is saying, thinking or running now. `said`: what is in the conversation already. */
export function renderLive(target: HTMLElement, live: Live | undefined, said: string[], on: MessageHandlers): void {
  const parts: HTMLElement[] = [];
  if (live) {
    const start = live.text.trimStart().slice(0, 60);
    const isThere = live.done && said.some((text) => text.trimStart().startsWith(start));
    if (live.text && !isThere) {
      const text = element("div", "ma-md");
      showMarkdown(text, live.text, on);
      parts.push(element("div", "agent-said live", text));
    } else if (live.working && live.thought) {
      parts.push(element("div", "thought", live.thought.length > THOUGHT_CHARS ? `…${live.thought.slice(-THOUGHT_CHARS)}` : live.thought));
    }
    if (live.output) parts.push(element("pre", "output", ...withLinks(live.output, on)));
    if (live.compacting) parts.push(element("div", "thought", "Making room in its memory of this chat…"));
  }
  target.replaceChildren(...parts);
}

/** The commands that start with what is typed, or that have it in their name. */
export function commandsFor(text: string, all: Command[]): Command[] {
  const typed = text.match(/^\/(\S*)$/)?.[1].toLowerCase();
  if (typed === undefined) return [];
  const rank = ({ name, aliases }: Command) =>
    [name, ...(aliases ?? [])].some((n) => n.toLowerCase().startsWith(typed)) ? 0 : name.toLowerCase().includes(typed) ? 1 : 2;
  return all.filter((c) => rank(c) < 2).sort((a, b) => rank(a) - rank(b)).slice(0, MOST_COMMANDS);
}

/** Offer the commands under what the user types in `field`. */
export function commandMenu(menu: HTMLElement, field: HTMLTextAreaElement, all: () => Command[], typed: () => void) {
  let found: Command[] = [];
  let at = 0;
  const take = (command: Command) => {
    field.value = `/${command.name}${command.input?.hint ? " " : ""}`;
    typed();
    menu.hidden = true;
    found = [];
    field.focus();
  };
  const draw = () => {
    menu.hidden = !found.length;
    menu.replaceChildren(...found.map((command, i) => {
      const row = element("button", "command", element("b", "", `/${command.name}`), ` ${command.input?.hint ?? ""}`, element("span", "", command.description ?? "")) as HTMLButtonElement;
      row.type = "button";
      row.classList.toggle("on", i === at);
      row.addEventListener("mousedown", (e) => e.preventDefault());
      row.addEventListener("click", () => take(command));
      return row;
    }));
  };
  return {
    update(): void {
      [found, at] = [commandsFor(field.value, all()), 0];
      draw();
    },
    /** True if the key was for the menu. */
    key(e: KeyboardEvent): boolean {
      if (!found.length) return false;
      if (e.key === "ArrowDown" || e.key === "ArrowUp") at = (at + (e.key === "ArrowDown" ? 1 : found.length - 1)) % found.length;
      else if (e.key === "Escape") found = [];
      else if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey && field.value !== `/${found[at].name}`)) {
        take(found[at]);
        return true;
      } else return false;
      draw();
      return true;
    },
  };
}

/** The models to choose from, with the words of `query` in them. */
export function renderModels(target: HTMLElement, all: Model[], query: string, pick: (model: Model) => void): void {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const found = all.filter((m) => words.every((w) => `${m.provider} ${m.id} ${m.name}`.toLowerCase().includes(w)));
  target.replaceChildren(...found.slice(0, MOST_MODELS).map((m) => {
    const row = element("button", "past", element("span", "past-title", m.name || m.id), element("span", "past-about", [m.provider, ...(m.roles ?? [])].join(" · ")));
    row.classList.toggle("running", !!m.current);
    row.addEventListener("click", () => pick(m));
    return row;
  }));
  if (!found.length) target.append(element("p", "nothing", "No model with that name."));
}
