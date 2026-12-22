import { outcome } from "./gist";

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

function name(a: Agent): string {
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
    const words = document.createElement("span");
    words.className = "words";
    const [who, what] = ["who", "what"].map((c) => Object.assign(document.createElement("span"), { className: c }));
    who.textContent = name(a);
    what.textContent = describe(a, now);
    words.append(who, what);
    row.setAttribute("aria-label", `${who.textContent}: ${what.textContent}`);
    row.append(bubble, mark, words);
    row.addEventListener("click", () => open(a.session));
    return row;
  });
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
