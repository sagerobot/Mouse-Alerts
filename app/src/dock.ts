import "./theme.css";
import "./dock.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { dragOrClick, news, renderAgents, renderCard, type Agent, type Glimpse } from "./dock-ui";

type State = { agents: Agent[]; right: boolean; theme: string; textScale: number; reduceMotion: boolean };

/** How wide the window is when tucked away: enough to feel the mouse at the edge. */
const EDGE_PX = 4;
/** And with the curve that says someone waits for the user. */
const CURVE_PX = 12;
/** Room for the card next to the bubbles. */
const CARD_PX = 340;
const CARD_MAX_PX = 470;
const LEAVE_MS = 350;
const SLIDE_MS = 200;
const NOTE_MS = 3000;
const LOOK_MS = 1000;

const dock = document.createElement("div");
dock.className = "dock";
const curve = document.createElementNS("http://www.w3.org/2000/svg", "svg");
curve.classList.add("curve");
curve.setAttribute("viewBox", "0 0 12 130");
curve.setAttribute("preserveAspectRatio", "none");
curve.innerHTML = `<path fill="currentColor" d="M0 0C0 32 12 38 12 65S0 98 0 130Z"/>`;
const card = document.createElement("div");
card.className = "card";
document.body.append(curve, dock);

let agents: Agent[] = [];
let scale = 1;
let leaving: number | undefined;
/** The window has room for the bubbles. */
let roomy = false;

/** Make the window fit what the page shows, or is about to show. */
function fit(): Promise<unknown> {
  const tucked = news(agents) ? CURVE_PX : EDGE_PX;
  const room = Math.max(dock.offsetHeight, CARD_MAX_PX * scale);
  return invoke("dock_fit", {
    width: roomy ? dock.offsetWidth + CARD_PX * scale : tucked, height: roomy ? room : dock.offsetHeight, room,
  });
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
  dock.replaceChildren(...renderAgents(agents, Date.now(), open), card);
  showCard();
  await fit();
  const what = news(agents);
  if (what) document.body.dataset.news = what;
  else delete document.body.dataset.news;
}

async function open(session: string): Promise<void> {
  try {
    await invoke("dock_open", { session });
  } catch (error) {
    note = String(error);
    showCard();
    window.setTimeout(() => {
      note = undefined;
      showCard();
    }, NOTE_MS);
  }
}

// ---- the card of the bubble under the mouse ----

let looking: string | undefined;
let glimpse: Glimpse | undefined;
/** Why clicking did nothing. */
let note: string | undefined;

function showCard(): void {
  const agent = agents.find((a) => a.session === looking);
  const bubble = [...dock.querySelectorAll<HTMLElement>(".agent")].find((b) => b.dataset.session === looking);
  bubble?.classList.add("looking");
  card.classList.toggle("shown", !!agent);
  if (!agent || !bubble) return;
  card.replaceChildren(...renderCard(agent, glimpse, Date.now()));
  if (note) card.querySelector(".what")!.textContent = note;
  // Beside its bubble, as far as the window reaches.
  const above = dock.getBoundingClientRect().top;
  const middle = above + bubble.offsetTop + bubble.offsetHeight / 2;
  const top = Math.max(0, Math.min(middle - card.offsetHeight / 2, window.innerHeight - card.offsetHeight));
  card.style.top = `${top - above}px`;
  card.style.setProperty("--tail", `${middle - top}px`);
}

async function look(): Promise<void> {
  const session = looking;
  if (!session) return;
  const found = await invoke<Glimpse>("glimpse", { session }).catch(() => undefined);
  if (session !== looking) return;
  glimpse = found;
  showCard();
}

function lookAt(session: string | undefined): void {
  if (session === looking) return;
  dock.querySelector(".looking")?.classList.remove("looking");
  looking = session;
  glimpse = note = undefined;
  showCard();
  look();
}

window.setInterval(look, LOOK_MS);
window.addEventListener("resize", showCard);
dock.addEventListener("mouseover", (e) => {
  const bubble = (e.target as Element).closest<HTMLElement>(".agent");
  if (bubble) lookAt(bubble.dataset.session);
});

function away(): void {
  document.body.classList.remove("out");
  lookAt(undefined);
}

dock.addEventListener("mouseenter", async () => {
  window.clearTimeout(leaving);
  if (!roomy) {
    roomy = true;
    await fit(); // or they would slide out of a window that can't show them yet
  }
  document.body.classList.add("out");
});
dock.addEventListener("mouseleave", () => {
  window.clearTimeout(leaving);
  leaving = window.setTimeout(() => {
    away();
    leaving = window.setTimeout(() => {
      roomy = false;
      fit();
    }, SLIDE_MS);
  }, LEAVE_MS);
});
dragOrClick(dock, (x, y) => { invoke("dock_drag", { x, y }); }, () => { invoke("dock_drop"); });
document.addEventListener("contextmenu", (e) => e.preventDefault());

// The chat took its place.
listen("ma://tuck", () => {
  window.clearTimeout(leaving);
  away();
  roomy = false;
  fit();
});
listen("ma://dock", refresh).then(refresh);
