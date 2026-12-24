// The list of what the user asked for in a project: who has it, and how far it is. Beside the chat of the one that leads, in the
// group chat, and on the page of the project. The words are the agents' and go in as text.
import { invoke } from "@tauri-apps/api/core";
import "./asked.css";
import type { Agent } from "./dock-ui";

/** `Item` in `asked.rs`. */
export type Entry = { id: number; text: string; who: string; state: "open" | "doing" | "asks" | "done" | "dropped"; note: string; session?: string | null };
/** `shown` in `asked.rs`. */
export type Asked = { project: string; items: Entry[] };

const STATES: Record<Entry["state"], string> = { open: "Not started", doing: "Working on it", asks: "Needs you", done: "Done", dropped: "Dropped" };
const isOver = (e: Entry) => e.state === "done" || e.state === "dropped";
/** As names are in the group chat: `as_name` in `room.rs`. */
const plain = (name: string) => name.replace(/[^\p{L}\p{N}]/gu, "").toLowerCase();

function element(tag: string, className: string, ...children: (Node | string)[]): HTMLElement {
  const e = document.createElement(tag);
  e.className = className;
  e.append(...children);
  return e;
}

function button(className: string, label: string, act: () => void, ...children: (Node | string)[]): HTMLElement {
  const b = element("button", className, ...children);
  b.setAttribute("type", "button");
  b.title = label;
  b.setAttribute("aria-label", label);
  b.addEventListener("click", act);
  return b;
}

/** In one line. */
export function askedLine({ items }: Asked): string {
  const open = items.filter((e) => !isOver(e));
  const asks = open.filter((e) => e.state === "asks").length;
  const doing = open.filter((e) => e.state === "doing").length;
  if (!open.length) return "All you asked for is done";
  return [`${open.length} open`, doing && `${doing} in the works`, asks && `${asks} ${asks === 1 ? "needs" : "need"} you`].filter(Boolean).join(", ");
}

/** A row for each. `open` goes to the chat of who has it; `changed` when the user ticked one off or took it back. */
export function renderAsked({ project, items }: Asked, agents: Agent[], open: (session: string) => void, changed: (error?: unknown) => void): HTMLElement[] {
  const set = (e: Entry, state: Entry["state"]) => invoke("asked_set", { project, id: e.id, state }).then(() => changed(), changed);
  return items.map((e) => {
    const has = agents.find((a) => (e.session ? a.session === e.session : a.project === project && !!e.who && plain(a.crew?.name ?? "") === plain(e.who)));
    const who = !e.who ? undefined : has ? button("in-text", "Open its chat", () => open(has.session), e.who) : element("span", "", e.who);
    const about = element("small", "", ...(who ? [who, " · "] : []), STATES[e.state], ...(e.note ? [` · ${e.note}`] : []));
    const row = element("div", "asked-row",
      button("asked-tick", isOver(e) ? "Not done after all" : "Done", () => { set(e, isOver(e) ? "open" : "done"); }),
      element("div", "asked-text", element("span", "", e.text), about),
      ...(isOver(e) ? [] : [button("asked-drop", "Not needed any more", () => { set(e, "dropped"); }, "×")]));
    row.dataset.state = e.state;
    return row;
  });
}
