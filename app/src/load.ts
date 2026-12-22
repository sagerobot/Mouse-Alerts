import "./load.css";
import { invoke } from "@tauri-apps/api/core";
import { level } from "./usage";

/** Percent of the whole PC, and bytes. */
export type Use = { cpu: number; gpu: number; ram: number; vram: number };
/** `Load` in `load.rs`. */
export type Load = {
  all: Use; ram_total: number; vram_total: number;
  projects: [string, Use][];
  turns: { project: string; label: string; used: number; of: number }[];
  /** How far agents may push the PC, and until when (ms since 1970; 0 for good). */
  push: Push; push_until: number; on_battery: boolean; turns_on: boolean;
  /** Everything heavy is held back, because the PC was about to freeze. */
  is_holding: boolean;
  jobs: Job[];
};
export type Push = "light" | "normal" | "all_out";
type Job = { id: number; project: string; what: string; why: string; is_waiting: boolean; secs: number; cpu: number; ram: number; waits_for: string };
/** What the buttons in the panel do. */
export type Does = { push: (push: Push, minutes: number) => void; job: (id: number, what: "stop" | "first") => void };

const LOOK_MS = 2000;
const GB = 1024 ** 3;

function element(tag: string, className: string, ...children: (Node | string)[]): HTMLElement {
  const e = document.createElement(tag);
  e.className = className;
  e.append(...children);
  return e;
}

const gb = (bytes: number) => (bytes / GB).toFixed(bytes < 10 * GB ? 1 : 0);
const share = (used: number, total: number) => (total ? Math.min(100, used * 100 / total) : 0);

function row(label: string, value: string, percent: number, mark = level(percent)): HTMLElement {
  const bar = element("div", "limit-bar");
  bar.style.setProperty("--part", String(percent / 100));
  const e = element("div", "limit", element("span", "", label), element("b", "", value), bar);
  e.dataset.level = mark;
  return e;
}

/** What nobody's agents started: games, the browser, Windows itself. */
export function others({ all, projects }: Load): Use {
  const left = (of: keyof Use) => Math.max(0, projects.reduce((sum, [, use]) => sum - use[of], all[of]));
  return { cpu: left("cpu"), gpu: left("gpu"), ram: left("ram"), vram: left("vram") };
}

const PUSHES: [Push, string, string][] = [
  ["light", "Light", "Agents use less than half of the PC, so it stays quick for you"],
  ["normal", "Normal", "Agents use most of the PC, behind your own programs"],
  ["all_out", "All out", "Agents may use all of it. Your PC can lag"],
];
const HOUR = 60;

function button(className: string, text: string, title: string, click: () => void): HTMLButtonElement {
  const e = element("button", className, text) as HTMLButtonElement;
  Object.assign(e, { type: "button", title });
  e.addEventListener("click", click);
  return e;
}

const time = (secs: number) => (secs < 60 ? `${secs} s` : secs < 5400 ? `${Math.round(secs / 60)} min` : `${(secs / 3600).toFixed(1)} h`);

/** How far agents may go, as three buttons. */
function pushes({ push, push_until, on_battery }: Load, does: Does): HTMLElement {
  const hint = PUSHES.find(([id]) => id === push)![2];
  const isUp = push === "all_out" && !push_until;
  const clock = new Date(push_until).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  return element("section", "account", element("h3", "", "How far agents may push it"),
    element("div", "pushes", ...PUSHES.map(([id, text, title]) => {
      const e = button("", text, title, () => does.push(id, 0));
      e.setAttribute("aria-pressed", String(id === push));
      return e;
    })),
    element("div", "limit-when", push_until ? `${hint}. Until ${clock}.` : on_battery && push === "light" ? `${hint}. On battery it always is.` : `${hint}.`),
    ...(isUp ? [button("link", "Only for an hour", "Then it goes back to Normal", () => does.push("all_out", HOUR))] : []));
}

function jobs(load: Load, does: Does): HTMLElement[] {
  if (!load.jobs.length && !load.is_holding) return [];
  const line = (job: Job) => {
    const state = job.is_waiting ? `Waits for ${time(job.secs)}: ${job.waits_for === "its turn" ? "its turn is next" : `short of ${job.waits_for}`}`
      : `${time(job.secs)} · ${Math.round(job.cpu)}% CPU · ${gb(job.ram)} GB`;
    return element("div", job.is_waiting ? "job waiting" : "job",
      element("div", "job-what", element("b", "", job.project), ` ${job.what}`), 
      element("div", "job-do",
        ...(job.is_waiting ? [button("", "Start now", "Don't wait for room", () => does.job(job.id, "first"))] : []),
        button("", job.is_waiting ? "Drop" : "Stop", "Its agent is told", () => does.job(job.id, "stop"))),
      ...(job.why ? [element("div", "job-why", job.why)] : []),
      element("div", "limit-when", job.waits_for === "the PC to recover" ? "Waits for the PC to recover" : state));
  };
  const sorted = [...load.jobs].sort((a, b) => Number(a.is_waiting) - Number(b.is_waiting) || (a.is_waiting ? 0 : b.secs - a.secs)); // those that wait come in line
  return [element("section", "account", element("h3", "", "Heavy jobs"),
    ...(load.is_holding ? [element("div", "holding", "Your PC was about to freeze, so nothing heavy starts until it has recovered.")] : []),
    ...sorted.map(line))];
}

export function renderLoad(load: Load, does: Does): HTMLElement[] {
  const { all, ram_total, vram_total, projects, turns } = load;
  const parts = [element("section", "account", element("h3", "", "This PC"),
    row("Processor (CPU)", `${Math.round(all.cpu)}%`, all.cpu),
    row("Memory (RAM)", `${gb(all.ram)} of ${gb(ram_total)} GB`, share(all.ram, ram_total)),
    row("Graphics (GPU)", `${Math.round(all.gpu)}%`, all.gpu),
    ...(vram_total ? [row("Graphics memory", `${gb(all.vram)} of ${gb(vram_total)} GB`, share(all.vram, vram_total))] : []))];
  parts.push(...(load.turns_on ? [pushes(load, does)] : []), ...jobs(load, does));
  const line = (className: string, name: string, use: Use) => {
    const e = element("tr", className, ...[name, `${Math.round(use.cpu)}%`, `${gb(use.ram)} GB`, `${Math.round(use.gpu)}%`].map((text) => element("td", "", text)));
    e.title = `${name}: ${gb(use.vram)} GB of graphics memory`;
    return e;
  };
  const sorted = [...projects].sort(([, a], [, b]) => b.cpu + b.gpu - a.cpu - a.gpu || b.ram - a.ram);
  parts.push(element("section", "account", element("h3", "", "Who is using it"), element("table", "",
    element("tr", "", ...["", "CPU", "RAM", "GPU"].map((text) => element("th", "", text))),
    ...sorted.map(([name, use]) => line("", name, use)), line("rest", "Everything else", others(load)))));
  for (const project of new Set(turns.map((t) => t.project))) {
    parts.push(element("section", "account", element("h3", "", `${project}: places taken`),
      ...turns.filter((t) => t.project === project).map(({ label, used, of }) => row(label, `${used} of ${of}`, share(used, of), "fine"))));
  }
  return parts;
}

/** Keep `button` showing how busy the PC is while the chat `isOut`. Clicking shows by whom in `panel`. */
export function loadMeter(button: HTMLButtonElement, panel: HTMLElement, isOut: () => boolean): () => void {
  let load: Load | undefined;
  let isLooking = false;
  const draw = () => {
    if (!load) return;
    const { all, ram_total } = load;
    button.replaceChildren(...([["CPU", all.cpu], ["RAM", share(all.ram, ram_total)], ["GPU", all.gpu]] as const).map(([name, used]) => {
      const e = element("span", "", name, element("b", "", String(Math.round(used))), element("i", ""));
      e.style.setProperty("--part", String(used / 100));
      e.dataset.level = level(used);
      return e;
    }));
    button.hidden = false;
    if (!panel.hidden) panel.replaceChildren(...renderLoad(load, does));
    button.classList.toggle("holding", load.is_holding);
  };
  const does: Does = {
    push: (push, minutes) => void invoke("set_push", { push, minutes }).then(look),
    job: (id, what) => void invoke("job_do", { id, what }).then(look),
  };
  const look = async () => {
    if (isLooking || !isOut()) return;
    isLooking = true;
    load = await invoke<Load>("pc_load").catch(() => load);
    isLooking = false;
    draw();
  };
  button.title = "How busy this PC is, in percent. Click to see with what";
  button.addEventListener("click", () => {
    panel.hidden = !panel.hidden;
    draw();
  });
  document.addEventListener("pointerdown", (e) => {
    if (!panel.contains(e.target as Node) && !button.contains(e.target as Node)) panel.hidden = true;
  });
  window.setInterval(look, LOOK_MS);
  return look;
}
