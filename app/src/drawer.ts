// The drawer beside the chat: buttons and controls that the agents of a project made for the user, from a
// file of theirs (`drawer.rs`). Everything they wrote goes in as text, never as HTML.
import "./drawer.css";
import { invoke } from "@tauri-apps/api/core";
import { ago } from "./dock-ui";

export type Entry = {
  type: string;
  label?: string;
  icon?: string;
  hint?: string;
  /** What is wrong with it. */
  problem?: string;
  run?: string;
  in?: string;
  terminal?: boolean;
  target?: string;
  /** The user has agreed to this command or file; undefined when there is nothing to agree to. */
  agreed?: boolean;
  state?: "running" | "worked" | "failed";
  output?: string;
  text?: string;
  file?: string;
  key?: string;
  value?: unknown;
  min?: number;
  max?: number;
  step?: number;
  options?: (string | number)[];
  at?: number;
  path?: string;
};
export type Drawer = { project: string; title?: string; error?: string; items: Entry[]; /** There is no file yet. */ missing?: boolean };

export type DrawerHandlers = {
  /** To the agent whose chat is open. */
  send(text: string): void;
  /** Ask that agent to make a drawer. False if it didn't get that. */
  make(): Promise<boolean>;
  /** What a drawer of that chat is for. Null: nothing here could make one. */
  about(): "project" | "pc" | null;
  /** Put this in the field, for the user to go on with. */
  write(text: string): void;
  /** Make room of so many px beside the chat. */
  room(px: number): Promise<void>;
  picture(path: string): Promise<string>;
  enlarge(path: string, from: HTMLImageElement): void;
};

const WIDE_PX = 290;
const TALL_PX = 230;
const SLIDE_MS = 240;
const OPEN = "open-drawers";

function element<T extends HTMLElement = HTMLElement>(tag: string, className: string, ...children: (Node | string)[]): T {
  const e = document.createElement(tag) as T;
  e.className = className;
  e.append(...children);
  return e;
}
function button(className: string, act: () => void, ...children: (Node | string)[]): HTMLButtonElement {
  const b = element<HTMLButtonElement>("button", className, ...children);
  b.type = "button";
  b.addEventListener("click", act);
  return b;
}
const words = (text: unknown) => (typeof text === "string" || typeof text === "number" ? String(text) : "");

/** The same item again, after the file was read again. */
const keyOf = (e: Entry) => JSON.stringify([e.type, e.run, e.in, e.terminal, e.target, e.file, e.key, e.label]);

export function projectDrawer(drawer: HTMLElement, tab: HTMLElement, on: DrawerHandlers) {
  let session = "";
  let now: Drawer | null = null;
  let drawn = "";
  let room = 0;
  /** The one the user has to agree to first. */
  let sure = "";
  let isHeld = false;
  /** The project whose agent was asked to make one. */
  let asked = "";
  const wrong = new Map<string, string>();
  const pictures = new Map<string, Promise<string>>();

  const opened = (): string[] => JSON.parse(localStorage.getItem(OPEN) ?? "[]");
  const isOpen = () => !!now && opened().includes(now.project);

  async function act(e: Entry, what: string, args: Record<string, unknown> = {}): Promise<void> {
    wrong.delete(keyOf(e));
    try {
      await invoke(what, { session, item: e, ...args });
    } catch (error) {
      wrong.set(keyOf(e), String(error));
    }
    await look(session);
  }

  function start(e: Entry, agree = false): void {
    if (e.type === "ask") return on.send(words(e.text));
    if (e.agreed === false && !agree) {
      sure = keyOf(e);
      return draw();
    }
    sure = "";
    act(e, "drawer_do", { agree });
  }

  function agreement(e: Entry): HTMLElement {
    const what = e.type === "run" ? "This runs on your PC:" : "This file opens in its program:";
    const line = element("pre", "", words(e.run ?? e.target));
    const where = e.in ? [element("small", "", `in the folder ${e.in}`)] : [];
    return element("div", "sure", element("div", "", what), line, ...where, element("small", "", "An agent wrote it. You are asked once, and again when it changes."),
      element("div", "sure-buttons", button("yes", () => start(e, true), e.type === "run" ? "Run it" : "Open it"), button("", () => { sure = ""; draw(); }, "Cancel")));
  }

  function tile(e: Entry): HTMLElement {
    const isSure = sure === keyOf(e);
    const isRunning = e.state === "running";
    const text = element("span", "tile-text", element("b", "", words(e.label)), ...(e.hint ? [element("small", "", words(e.hint))] : []));
    const face = button("tile", () => { if (!isRunning) start(e); }, ...(e.icon ? [element("span", "tile-icon", words(e.icon))] : []), text);
    face.title = words(e.type === "ask" ? `Sends: ${words(e.text)}` : e.run ?? e.target);
    const below = [];
    if (isRunning) below.push(element("div", "run-state", element("span", "", "Running"), button("", () => { act(e, "drawer_stop"); }, "Stop")));
    if (e.state === "failed") below.push(element("div", "wrong", "It stopped with an error."));
    if (e.output && e.state !== "worked") below.push(element("pre", "", e.output));
    if (isSure) below.push(agreement(e));
    const whole = element("div", "entry", face, ...below);
    whole.classList.toggle("wide", below.length > 0);
    return whole;
  }

  function control(e: Entry): HTMLElement {
    const set = (value: unknown) => { act(e, "drawer_set", { value }); };
    const label = element("span", "", words(e.label));
    if (e.type === "switch") {
      const box = Object.assign(element<HTMLInputElement>("input", ""), { type: "checkbox", checked: e.value === true });
      box.addEventListener("change", () => set(box.checked));
      return element("label", "entry wide control", label, box);
    }
    if (e.type === "choice") {
      const list = element<HTMLSelectElement>("select", "");
      const all = e.options!;
      list.append(...all.map((o, i) => new Option(String(o), String(i))));
      list.selectedIndex = all.indexOf(e.value as string);
      list.addEventListener("change", () => set(all[list.selectedIndex]));
      return element("label", "entry wide control", label, list);
    }
    const out = element("output", "", words(e.value));
    const slide = Object.assign(element<HTMLInputElement>("input", ""), { type: "range", min: String(e.min), max: String(e.max), step: String(e.step ?? "any"), value: String(e.value) });
    slide.addEventListener("pointerdown", () => { isHeld = true; });
    slide.addEventListener("input", () => { out.textContent = String(Number(slide.valueAsNumber.toPrecision(4))); });
    slide.addEventListener("change", () => {
      isHeld = false;
      set(Number(slide.valueAsNumber.toPrecision(12)));
    });
    return element("label", "entry wide control slide", label, out, slide);
  }

  function picture(e: Entry): HTMLElement {
    const id = `${e.path} ${e.at}`;
    if (!pictures.has(id)) pictures.set(id, on.picture(e.path!));
    const img = Object.assign(element<HTMLImageElement>("img", ""), { alt: words(e.label) });
    pictures.get(id)!.then((url) => { img.src = url; }, () => { img.replaceWith(element("div", "wrong", "This picture can't be shown.")); });
    return element("div", "entry wide", button("drawer-picture", () => on.enlarge(e.path!, img), img), element("small", "", words(e.label)));
  }

  function entry(e: Entry): HTMLElement {
    const problem = e.problem ?? wrong.get(keyOf(e));
    if (e.problem) return element("div", "entry wide", element("b", "", words(e.label) || "One of the items"), element("div", "wrong", e.problem));
    const whole = (() => {
      switch (e.type) {
        case "heading": return element("h3", "wide", words(e.label));
        case "status": return element("div", "entry wide status", element("small", "", `${words(e.label)}, ${ago(Date.now() - e.at!)}`), element("div", "", e.text || "Empty"));
        case "picture": return picture(e);
        case "run": case "open": case "ask": return tile(e);
        default: return control(e);
      }
    })();
    if (problem) {
      whole.classList.add("wide");
      whole.append(element("div", "wrong", problem));
    }
    return whole;
  }

  function empty(): HTMLElement[] {
    if (asked === now!.project) return [element("p", "", "Your agent is on it. The buttons show up here when they are ready.")];
    const make = button("make", async () => {
      make.disabled = true;
      if (await on.make()) asked = now?.project ?? "";
      drawn = "";
      draw();
    }, "Ask your agent to fill it");
    return [element("p", "", on.about() === "pc" ? "This drawer is empty. My PC can put buttons in it for your whole PC: to start a program, open a folder, or send a request you often make."
      : "This project's drawer is empty. Your agent can put buttons in it: to start your app, open a folder, change a setting, or send a request you often make."), make];
  }

  function draw(): void {
    if (!now || isHeld) return;
    const stamp = JSON.stringify([now, sure, asked, [...wrong], Math.floor(Date.now() / 60_000)]);
    if (stamp === drawn) return;
    drawn = stamp;
    const at = drawer.scrollTop;
    const { error } = now;
    const guide = () => invoke<string>("drawer_guide");
    drawer.replaceChildren(
      element("h2", "", words(now.title) || (now.missing ? "Drawer" : "This project")),
      ...(now.missing ? empty() : error ? [element("div", "wrong", error), button("ask-for", async () => on.send(`The drawer of this project doesn't work: ${error}. Fix it. ${await guide()} says how it should be.`), "Ask the agent to fix it")]
        : [element("div", "entries", ...now.items.map(entry)),
          button("ask-for", async () => on.write(`Change ${on.about() === "pc" ? "your" : "this project's"} drawer (${await guide()} says how): `), "Ask for something else here…")]));
    drawer.scrollTop = at;
  }

  /** Come out or go back, to go with what is shown. The window grows first, and shrinks last. */
  async function settle(): Promise<void> {
    tab.hidden = !now;
    const open = isOpen();
    tab.setAttribute("aria-expanded", String(open));
    tab.title = open ? "Close the drawer" : "Buttons and controls";
    const scale = parseFloat(document.documentElement.style.getPropertyValue("--ma-text-scale")) || 1;
    const wanted = open ? Math.round((document.body.classList.contains("flat") ? TALL_PX : WIDE_PX) * scale) : 0;
    if (wanted === room) return;
    room = wanted;
    if (wanted) {
      drawer.hidden = false;
      await on.room(wanted);
      if (room === wanted) requestAnimationFrame(() => document.body.classList.toggle("drawn", !!room));
      return;
    }
    document.body.classList.remove("drawn");
    await new Promise((done) => window.setTimeout(done, SLIDE_MS));
    if (room) return;
    drawer.hidden = true;
    await on.room(0);
  }

  async function look(which: string): Promise<void> {
    if (which !== session) {
      session = which;
      sure = drawn = "";
      isHeld = false;
      wrong.clear();
    }
    const found = which ? await invoke<Drawer | null>("drawer", { session: which }).catch(() => null) : null;
    if (which !== session) return;
    now = found?.missing && !on.about() ? null : found;
    if (now && !now.missing && asked === now.project) asked = "";
    draw();
    await settle();
  }

  tab.addEventListener("click", () => {
    if (!now) return;
    const others = opened().filter((p) => p !== now!.project);
    localStorage.setItem(OPEN, JSON.stringify(isOpen() ? others : [...others, now.project]));
    settle();
  });
  window.addEventListener("pointerup", () => { isHeld = false; });

  return { look };
}
