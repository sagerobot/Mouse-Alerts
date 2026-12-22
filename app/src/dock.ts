import "./theme.css";
import "./dock.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { describe, dragOrClick, renderDock, type Agent } from "./dock-ui";

type State = { agents: Agent[]; right: boolean; theme: string; textScale: number; reduceMotion: boolean };

const LEAVE_MS = 250;
const NOTE_MS = 3000;

let agents: Agent[] = [];
let leaving: number | undefined;

/** Make the window fit what the page shows, or is about to show. */
function fit(): Promise<unknown> {
  const dock = document.querySelector<HTMLElement>(".dock");
  return dock ? invoke("dock_fit", { width: dock.offsetWidth, height: dock.offsetHeight }) : Promise.resolve();
}

async function refresh(): Promise<void> {
  const state = await invoke<State>("dock_state");
  const before = new Map(agents.map((a) => [a.session, a.doing]));
  agents = state.agents;
  const root = document.documentElement;
  root.dataset.theme = state.theme || "default";
  root.style.setProperty("--ma-text-scale", String(state.textScale));
  root.toggleAttribute("data-still", state.reduceMotion);
  document.body.classList.toggle("right", state.right);
  const dock = renderDock(agents, Date.now(), open);
  for (const row of dock.querySelectorAll<HTMLElement>(".agent")) {
    const { session, doing } = row.dataset;
    // Only what changed draws the eye, and only for a moment: a dock that always moves is a nuisance.
    if (before.get(session!) !== doing && (doing === "asking" || doing === "done")) row.classList.add("news");
  }
  document.querySelector(".dock")?.remove();
  document.body.append(dock);
  await fit();
}

async function open(session: string): Promise<void> {
  try {
    await invoke("dock_open", { session });
  } catch (error) {
    const what = [...document.querySelectorAll<HTMLElement>(".agent")].find((r) => r.dataset.session === session)?.querySelector(".what");
    if (!what) return;
    what.textContent = String(error);
    window.setTimeout(retell, NOTE_MS);
  }
}

/** The times move on while the dock is open. */
function retell(): void {
  for (const a of agents) {
    const row = [...document.querySelectorAll<HTMLElement>(".agent")].find((r) => r.dataset.session === a.session);
    if (row) row.querySelector(".what")!.textContent = describe(a, Date.now());
  }
}

document.documentElement.addEventListener("mouseenter", () => {
  window.clearTimeout(leaving);
  if (document.body.classList.contains("wide")) return;
  retell();
  document.body.classList.add("wide");
  fit();
});
document.documentElement.addEventListener("mouseleave", () => {
  leaving = window.setTimeout(() => {
    document.body.classList.remove("wide");
    fit();
  }, LEAVE_MS);
});
dragOrClick(document.body, (x, y) => { invoke("dock_drag", { x, y }); }, () => { invoke("dock_drop"); });
document.addEventListener("contextmenu", (e) => e.preventDefault());

listen("ma://dock", refresh).then(refresh);
