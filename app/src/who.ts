// The group chat's list of who does what, and a warning when two agents are after the same file. Everything they
// wrote goes in as text, never as HTML.
import "./who.css";
import type { Clash, Member } from "./chat-ui";
import { doingNow, hue, type Agent, type Glimpse } from "./dock-ui";

/** So many of an agent's files are named. */
const MOST_FILES = 3;

function element(tag: string, className: string, ...children: (Node | string)[]): HTMLElement {
  const e = document.createElement(tag);
  e.className = className;
  e.append(...children);
  return e;
}

const fileName = (path: string) => path.split("/").at(-1)!;
const list = (words: string[]) => (words.length > 1 ? `${words.slice(0, -1).join(", ")} and ${words.at(-1)}` : words.join());

/** The files that more than one of them wants to change now. */
export function renderClashes(clashes: Clash[]): HTMLElement[] {
  return clashes.map(({ file, who }) => {
    const row = element("div", "clash", element("b", "", fileName(file)), ` ${list(who)} ${who.length > 2 ? "all" : "both"} want to change this file.`);
    row.title = file;
    return row;
  });
}

/** One row for each: what it is on, what it does at this moment, and which files it changed. */
export function renderWho(members: Member[], agents: Agent[], glimpses: Map<string, Glimpse>, now: number, pick: (session: string) => void): HTMLElement[] {
  return members.map((m) => {
    const agent = agents.find((a) => a.session === m.session);
    const glimpse = glimpses.get(m.session);
    const task = glimpse?.todos.find((t) => t.progress === "doing")?.text || agent?.title;
    const row = element("button", "who-row", element("b", "", m.name));
    row.setAttribute("type", "button");
    row.dataset.doing = m.doing ?? "";
    row.style.setProperty("--hue", String(hue(m.name)));
    row.title = "Open its own chat";
    if (task) row.append(element("span", "who-task", task));
    if (agent) row.append(element("small", "who-now", doingNow(agent, glimpse, now)));
    const files = m.files ?? [];
    if (files.length) {
      const named = files.slice(-MOST_FILES).reverse().map(fileName);
      const more = files.length - named.length;
      const isBusy = m.doing === "working" || m.doing === "asking";
      const changed = element("small", "who-files", `${isBusy ? "Changing" : "Changed"} ${list(more ? [...named, `${more} more`] : named)}`);
      changed.title = files.join("\n");
      row.append(changed);
    }
    row.addEventListener("click", () => pick(m.session));
    return row;
  });
}
