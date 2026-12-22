import "./theme.css";
import "./dock.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { describe, dragOrClick, news, renderAgents, type Agent } from "./dock-ui";

type State = { agents: Agent[]; right: boolean; theme: string; textScale: number; reduceMotion: boolean };

/** How wide the window is when tucked away: enough to feel the mouse at the edge. */
const EDGE_PX = 4;
/** And with the curve that says someone waits for the user. */
const CURVE_PX = 12;
/** Room for what an agent has to say, next to its bubble. */
const WORDS_PX = 280;
const LEAVE_MS = 350;
const SLIDE_MS = 200;
const NOTE_MS = 3000;

const dock = document.createElement("div");
dock.className = "dock";
const curve = document.createElementNS("http://www.w3.org/2000/svg", "svg");
curve.classList.add("curve");
curve.setAttribute("viewBox", "0 0 12 130");
curve.setAttribute("preserveAspectRatio", "none");
curve.innerHTML = `<path fill="currentColor" d="M0 0C0 32 12 38 12 65S0 98 0 130Z"/>`;
document.body.append(curve, dock);

let agents: Agent[] = [];
let scale = 1;
let leaving: number | undefined;
/** The window has room for the bubbles. */
let roomy = false;

/** Make the window fit what the page shows, or is about to show. It is as tall when tucked away, so
 *  the bubbles don't move up or down. */
function fit(): Promise<unknown> {
  const tucked = news(agents) ? CURVE_PX : EDGE_PX;
  return invoke("dock_fit", { width: roomy ? dock.offsetWidth + WORDS_PX * scale : tucked, height: dock.offsetHeight });
}

async function refresh(): Promise<void> {
  const state = await invoke<State>("dock_state");
  agents = state.agents;
  scale = state.textScale;
  const root = document.documentElement;
  root.dataset.theme = state.theme || "default";
  root.style.setProperty("--ma-text-scale", String(scale));
  root.toggleAttribute("data-still", state.reduceMotion);
  document.body.classList.toggle("right", state.right);
  dock.replaceChildren(...renderAgents(agents, Date.now(), open));
  await fit();
  const what = news(agents);
  if (what) document.body.dataset.news = what;
  else delete document.body.dataset.news;
}

function whatOf(session: string): HTMLElement | null | undefined {
  return [...dock.querySelectorAll<HTMLElement>(".agent")].find((a) => a.dataset.session === session)?.querySelector(".what");
}

async function open(session: string): Promise<void> {
  try {
    await invoke("dock_open", { session });
  } catch (error) {
    const what = whatOf(session);
    if (!what) return;
    what.textContent = String(error);
    window.setTimeout(retell, NOTE_MS);
  }
}

/** The times move on while the page stays. */
function retell(): void {
  for (const a of agents) {
    const what = whatOf(a.session);
    if (what) what.textContent = describe(a, Date.now());
  }
}

dock.addEventListener("mouseenter", async () => {
  window.clearTimeout(leaving);
  if (!roomy) {
    retell();
    roomy = true;
    await fit(); // or they would slide out of a window that can't show them yet
  }
  document.body.classList.add("out");
});
dock.addEventListener("mouseleave", () => {
  window.clearTimeout(leaving);
  leaving = window.setTimeout(() => {
    document.body.classList.remove("out");
    leaving = window.setTimeout(() => {
      roomy = false;
      fit();
    }, SLIDE_MS);
  }, LEAVE_MS);
});
dragOrClick(dock, (x, y) => { invoke("dock_drag", { x, y }); }, () => { invoke("dock_drop"); });
document.addEventListener("contextmenu", (e) => e.preventDefault());

listen("ma://dock", refresh).then(refresh);
