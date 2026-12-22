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
};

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

export function renderLoad(load: Load): HTMLElement[] {
  const { all, ram_total, vram_total, projects, turns } = load;
  const parts = [element("section", "account", element("h3", "", "This PC"),
    row("Processor (CPU)", `${Math.round(all.cpu)}%`, all.cpu),
    row("Memory (RAM)", `${gb(all.ram)} of ${gb(ram_total)} GB`, share(all.ram, ram_total)),
    row("Graphics (GPU)", `${Math.round(all.gpu)}%`, all.gpu),
    ...(vram_total ? [row("Graphics memory", `${gb(all.vram)} of ${gb(vram_total)} GB`, share(all.vram, vram_total))] : []))];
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
    if (!panel.hidden) panel.replaceChildren(...renderLoad(load));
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
