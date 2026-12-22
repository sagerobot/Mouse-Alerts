import "./usage.css";
import { invoke } from "@tauri-apps/api/core";

/** `Limit` in `usage.rs`. */
export type Limit = { service: string; account: string; label: string; used: number | null; resets: string | number | null };

const LOOK_MS = 5 * 60_000;
/** From here on a limit deserves attention. */
const HIGH = 75;
const FULL = 95;
/** How many rings fit above the bubbles. */
const MOST_RINGS = 4;

function element(tag: string, className: string, ...children: (Node | string)[]): HTMLElement {
  const e = document.createElement(tag);
  e.className = className;
  e.append(...children);
  return e;
}

export function until(resets: Limit["resets"], now: number): string {
  const minutes = resets === null ? NaN : Math.ceil((new Date(resets).getTime() - now) / 60_000);
  if (!(minutes > 0)) return "";
  if (minutes < 60) return `starts over in ${minutes} min`;
  const hours = Math.floor(minutes / 60);
  return hours < 48 ? `starts over in ${hours} h ${minutes % 60} min` : `starts over in ${Math.round(hours / 24)} days`;
}

/** The limit of each service that runs out first, those that are nearly out in front. */
export function tightest(limits: Limit[]): (Limit & { used: number })[] {
  const most = new Map<string, Limit & { used: number }>();
  for (const limit of limits) {
    const { service, used } = limit;
    if (used !== null && used >= (most.get(service)?.used ?? 0)) most.set(service, { ...limit, used });
  }
  return [...most.values()].sort((a, b) => b.used - a.used);
}

const level = (used: number) => (used >= FULL ? "full" : used >= HIGH ? "high" : "fine");

export function renderUsage(limits: Limit[], now: number): HTMLElement[] {
  const accounts = new Map<string, Limit[]>();
  for (const limit of limits) {
    const key = [limit.service, limit.account].filter(Boolean).join(" · ");
    accounts.set(key, [...(accounts.get(key) ?? []), limit]);
  }
  return [...accounts].map(([name, all]) => element("section", "account", element("h3", "", name), ...all.map(({ label, used, resets }) => {
    if (used === null) return element("div", "limit-when", "No numbers right now");
    const bar = element("div", "limit-bar");
    bar.style.setProperty("--part", String(Math.min(100, used) / 100));
    const row = element("div", "limit", element("span", "", label), element("b", "", `${Math.round(used)}% used`), bar,
      element("div", "limit-when", until(resets, now)));
    row.dataset.level = level(used);
    return row;
  })));
}

/** Keep `button` showing how much of each account is used; clicking it shows all in `panel`. Call the result when the chat comes out. */
export function usageMeter(button: HTMLButtonElement, panel: HTMLElement): () => void {
  let limits: Limit[] = [];
  let looked = 0;
  const draw = () => {
    const all = tightest(limits);
    const more = all.length - MOST_RINGS;
    button.replaceChildren(...all.slice(0, MOST_RINGS).map(({ service, used, label }) => {
      const ring = element("span", "ring", String(Math.round(used)));
      ring.style.setProperty("--part", String(Math.min(100, used) / 100));
      ring.dataset.level = level(used);
      ring.title = `${service}: ${Math.round(used)}% of ${label} used`;
      return element("span", "meter", ring, element("small", "", service));
    }), ...(more > 0 ? [element("small", "", `+${more} more`)] : []));
    button.hidden = !button.childElementCount;
    if (!panel.hidden) panel.replaceChildren(...renderUsage(limits, Date.now()));
  };
  const look = async (close: boolean) => {
    looked = Date.now();
    limits = await invoke<Limit[]>("usage", { close }).catch(() => limits);
    draw();
  };
  button.setAttribute("aria-label", "How much of your AI accounts is used");
  button.addEventListener("click", () => {
    panel.hidden = !panel.hidden;
    draw();
    if (!panel.hidden) void look(true);
  });
  document.addEventListener("pointerdown", (e) => {
    if (!panel.contains(e.target as Node) && !button.contains(e.target as Node)) panel.hidden = true;
  });
  return () => { if (Date.now() - looked > LOOK_MS) void look(false); };
}
