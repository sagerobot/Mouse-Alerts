import "./usage.css";
import { invoke } from "@tauri-apps/api/core";
import { hue } from "./dock-ui";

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

/** The color each company is known by. */
const BRANDS: Record<string, string> = { Claude: "#d97757", Codex: "#10a37f", Antigravity: "#4285f4", Gemini: "#4285f4" };
const brand = (service: string) => BRANDS[service] ?? `hsl(${hue(service)} 60% 58%)`;

function branded(e: HTMLElement, service: string): HTMLElement {
  e.style.setProperty("--brand", brand(service));
  return e;
}

/** All services in one ring: a part of it for each, as full as that service is. The number is of the fullest. */
function renderTotal(all: { service: string; used: number }[]): HTMLElement {
  const slice = 360 / all.length;
  const gap = all.length > 1 ? 14 : 0;
  const parts = all.flatMap(({ service, used }, i) => {
    const [from, to] = [i * slice + gap / 2, (i + 1) * slice - gap / 2];
    const at = from + (to - from) * Math.min(100, used) / 100;
    return [`transparent 0 ${from}deg`, `${brand(service)} 0 ${at}deg`, `color-mix(in srgb, ${brand(service)} 28%, transparent) 0 ${to}deg`];
  });
  const ring = element("span", "ring", String(Math.round(all[0].used)));
  ring.style.setProperty("--ring", `conic-gradient(${parts.join(", ")}, transparent 0)`);
  ring.dataset.level = level(all[0].used);
  return element("span", "total", ring);
}

export const level = (used: number) => (used >= FULL ? "full" : used >= HIGH ? "high" : "fine");

export function renderUsage(limits: Limit[], now: number): HTMLElement[] {
  const accounts = new Map<string, Limit[]>();
  for (const limit of limits) {
    const key = [limit.service, limit.account].filter(Boolean).join(" · ");
    accounts.set(key, [...(accounts.get(key) ?? []), limit]);
  }
  return [...accounts].map(([name, all]) => branded(element("section", "account", element("h3", "", name), ...all.map(({ label, used, resets }) => {
    if (used === null) return element("div", "limit-when", "No numbers right now");
    const bar = element("div", "limit-bar");
    bar.style.setProperty("--part", String(Math.min(100, used) / 100));
    const row = element("div", "limit", element("span", "", label), element("b", "", `${Math.round(used)}% used`), bar,
      element("div", "limit-when", until(resets, now)));
    row.dataset.level = level(used);
    return row;
  })), all[0].service));
}

/** Keep `button` showing how much of the accounts is used: one ring, and one for each under the mouse. Clicking shows all in `panel`. Call the result when the chat comes out. */
export function usageMeter(button: HTMLButtonElement, panel: HTMLElement): () => void {
  let limits: Limit[] = [];
  let looked = 0;
  const draw = () => {
    const all = tightest(limits);
    const more = all.length - MOST_RINGS;
    const each = element("span", "each", ...all.slice(0, MOST_RINGS).map(({ service, used, label }) => {
      const ring = element("span", "ring", String(Math.round(used)));
      ring.style.setProperty("--part", String(Math.min(100, used) / 100));
      branded(ring, service).dataset.level = level(used);
      ring.title = `${service}: ${Math.round(used)}% of ${label} used`;
      return element("span", "meter", ring, element("small", "", service));
    }), ...(more > 0 ? [element("small", "", `+${more} more`)] : []));
    button.replaceChildren(...(all.length > 1 ? [renderTotal(all), each] : [each]));
    button.classList.toggle("single", all.length < 2);
    button.hidden = !all.length;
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
