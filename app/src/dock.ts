import "./theme.css";
import "./dock.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { showMarkdown } from "./markdown";
import { dragOrClick, name, news, type Message, renderAgents, renderCard, type Agent, type Glimpse } from "./dock-ui";

type State = { agents: Agent[]; right: boolean; theme: string; textScale: number; reduceMotion: boolean };

/** How wide the window is when tucked away: enough to feel the mouse at the edge. */
const EDGE_PX = 4;
/** And with the curve that says someone waits for the user. */
const CURVE_PX = 12;
/** Room for the card next to the bubbles. */
const CARD_PX = 340;
const CARD_MAX_PX = 560;
const LEAVE_MS = 350;
const SLIDE_MS = 200;
const NOTE_MS = 3000;
const LOOK_MS = 1000;
/** Long enough to see that it was sent. */
const SENT_MS = 600;
/** How long an answer shows: longer when there is more to read. */
const PEEK_MS = 4500;
const PEEK_CHAR_MS = 40;
const PEEK_MOST_MS = 16_000;
const PEEK_LEAVE_MS = 1200;
/** What another agent said longer ago than this is no longer worth a pop. */
const STALE_MS = 45_000;
/** The mouse rests on a message this long to mark it read, rather than on its way past it. */
const DWELL_MS = 200;
/** A click on its way to what was there before the answer came still gets there. */
const GUARD_MS = 500;

const dock = document.createElement("div");
dock.className = "dock";
const curve = document.createElementNS("http://www.w3.org/2000/svg", "svg");
curve.classList.add("curve");
curve.setAttribute("viewBox", "0 0 12 130");
curve.setAttribute("preserveAspectRatio", "none");
curve.innerHTML = `<path fill="currentColor" d="M0 0C0 32 12 38 12 65S0 98 0 130Z"/>`;
const card = document.createElement("div");
card.className = "card";
const about = document.createElement("div");
const jot = document.createElement("form");
jot.className = "jot";
const field = document.createElement("textarea");
field.rows = 1;
field.setAttribute("aria-label", "Quick message");
const status = document.createElement("div");
status.setAttribute("role", "status");
jot.append(field, status);
/** The messages the user hasn't seen, and under them the to-do list and helpers. */
const list = Object.assign(document.createElement("div"), { className: "notes" });
const allRead = Object.assign(document.createElement("button"), { className: "all-read", type: "button", textContent: "Mark all read", hidden: true });
const working = document.createElement("div");
card.append(about, allRead, list, working, jot);
dock.append(card);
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
  const done = isPeeking() && agents.find((a) => a.session === peek!.session && a.doing === "done");
  if (done && peek!.messages.at(-1)!.text.slice(0, done.message?.length) === done.message) endPeekIn(0); // the box has it now
  scale = state.textScale;
  const root = document.documentElement;
  root.dataset.theme = state.theme || "default";
  root.style.setProperty("--ma-text-scale", String(scale));
  root.toggleAttribute("data-still", state.reduceMotion);
  document.body.classList.toggle("right", state.right);
  for (const old of dock.querySelectorAll(".agent")) old.remove();
  card.before(...renderAgents(agents, Date.now(), open)); // the card stays put, or its field would lose the keyboard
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
  if (!agent || !bubble) return stopJotting(true);
  const parts = isPeeking() ? [] : renderCard(agent, glimpse, Date.now());
  const isWork = (e: HTMLElement) => e.tagName === "SECTION";
  if (isPeeking()) about.replaceChildren(Object.assign(document.createElement("div"), { className: "who", textContent: name(agent) }));
  else about.replaceChildren(...parts.filter((e) => !isWork(e)));
  working.replaceChildren(...parts.filter(isWork));
  showNotes((isPeeking() ? peek?.messages : glimpse?.unread) ?? []);
  if (jotting) {
    // It stays on: right after a message, the line to the agent is gone for a moment.
    field.placeholder = glimpse?.writable === false ? "To write to this agent from here, restart its session once" : "Quick message, Enter to send";
    field.style.height = "auto";
    field.style.height = `${field.scrollHeight + field.offsetHeight - field.clientHeight}px`;
  }
  if (note) card.querySelector(".what")!.textContent = note;
  // Beside its bubble, as far as the window reaches.
  const above = dock.getBoundingClientRect().top;
  const middle = above + bubble.offsetTop + bubble.offsetHeight / 2;
  const top = Math.max(0, Math.min(middle - card.offsetHeight / 2, window.innerHeight - card.offsetHeight));
  // Not from under the mouse, unless it no longer fits.
  const at = isOver ? Math.min(parseFloat(card.style.top) + above, window.innerHeight - card.offsetHeight) : top;
  card.style.top = `${at - above}px`;
  card.style.setProperty("--tail", `${middle - at}px`);
  if (isPeeking() && aimed) aim();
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
  if (peek && session !== peek.session) endPeek();
  notes.clear();
  list.replaceChildren();
  looking = session;
  glimpse = note = undefined;
  showCard();
  look();
}

window.setInterval(look, LOOK_MS);
window.addEventListener("resize", showCard);
dock.addEventListener("mouseover", (e) => {
  const bubble = (e.target as Element).closest<HTMLElement>(".agent");
  if (!bubble || jotting) return;
  if (isPeeking()) comeOut();
  lookAt(bubble.dataset.session);
});

// ---- what agents say as they work ----

/** What one agent just said, beside its bubble while the others stay away. */
type Peek = { session: string; messages: Message[]; at: number };
let peek: Peek | undefined;
/** Other agents spoke meanwhile. */
let waiting: Peek[] = [];
/** The same message can be an answer and, a moment later, a step on the way. */
const popped = new Set<string>();
const read = new Set<string>();
const notes = new Map<string, HTMLElement>();
let ending: number | undefined;
let isOver = false;

const isPeeking = () => document.body.classList.contains("peeking");

function makeNote({ id, text }: Message): HTMLElement {
  const note = document.createElement("div");
  note.className = "note ma-md";
  showMarkdown(note, text, { openLink: (url) => { invoke("open_link", { url }); } });
  let dwelling: number | undefined;
  note.addEventListener("mouseenter", () => { dwelling = window.setTimeout(() => markRead([id]), DWELL_MS); });
  note.addEventListener("mouseleave", () => {
    window.clearTimeout(dwelling);
    note.classList.toggle("done", read.has(id));
  });
  return note;
}

/** The messages in the card. One that was read stays until the mouse leaves, so nothing moves under it. */
function showNotes(messages: Message[]): void {
  const now = new Set(messages.map((m) => m.id));
  for (const [id, note] of notes) {
    if (now.has(id) || (read.has(id) && isOver)) continue;
    note.remove();
    notes.delete(id);
  }
  const isAtEnd = list.scrollHeight - list.scrollTop - list.clientHeight < 8;
  let isNew = false;
  for (const message of messages) {
    if (notes.has(message.id) || read.has(message.id)) continue;
    const note = makeNote(message);
    notes.set(message.id, note);
    list.append(note);
    isNew = true;
  }
  if (isNew && isPeeking() && isAtEnd) list.scrollTop = list.scrollHeight;
  allRead.hidden = isPeeking() || messages.filter((m) => !read.has(m.id)).length < 3;
}

function markRead(ids: string[]): void {
  const fresh = ids.filter((id) => !read.has(id));
  if (!fresh.length) return;
  for (const id of fresh) {
    read.add(id);
    notes.get(id)?.classList.add("read");
  }
  invoke("dock_read", { session: looking, ids: fresh });
}

/** Where the window takes clicks meanwhile: the card, the bubble, and the edge that brings out the others. */
let aimed = "";
function aim(): void {
  const all = dock.getBoundingClientRect();
  const edge = new DOMRect(document.body.classList.contains("right") ? innerWidth - EDGE_PX : 0, all.y, EDGE_PX, all.height);
  const only = [card, dock.querySelector(".looking")!].map((e) => e.getBoundingClientRect()).concat(edge)
    .map(({ x, y, width, height }) => ({ x, y, width, height }));
  if (aimed === (aimed = JSON.stringify(only))) return;
  invoke("dock_clicks", { only });
}

function pop({ session, message }: { session: string; message: Message }): void {
  if (popped.has(message.id) || !agents.some((a) => a.session === session)) return;
  popped.add(message.id);
  const said: Peek = { session, messages: [message], at: Date.now() };
  if (document.body.classList.contains("out")) {
    // Another agent's? The number on its bubble tells.
    if (looking !== session) return;
    peek = said; // in case the bubbles are on their way back
    look();
  } else if (!peek) {
    peekAlone(said);
  } else if (peek.session === session) {
    peek.messages.push(message);
    showCard();
    if (!isOver) endPeekIn(readingTime([message]));
  } else {
    const same = waiting.find((w) => w.session === session);
    if (same) same.messages.push(message);
    else waiting.push(said);
  }
}

const readingTime = (messages: Message[]) =>
  Math.min(PEEK_MOST_MS, PEEK_MS + messages.reduce((sum, m) => sum + m.text.length, 0) * PEEK_CHAR_MS);

async function peekAlone(which: Peek): Promise<void> {
  peek = which;
  window.clearTimeout(leaving);
  aimed = "";
  await invoke("dock_clicks", { only: [] }); // before the window grows over what the user is doing
  roomy = true;
  await fit();
  if (peek !== which) return;
  document.body.classList.remove("out");
  document.body.classList.add("peeking");
  lookAt(which.session);
  showCard();
  endPeekIn(readingTime(which.messages));
  window.setTimeout(() => { if (peek === which && isPeeking()) aim(); }, GUARD_MS);
}

function endPeekIn(ms: number): void {
  window.clearTimeout(ending);
  ending = window.setTimeout(() => {
    endPeek();
    lookAt(undefined);
    waiting = waiting.filter((w) => Date.now() - w.at < STALE_MS);
    const next = waiting.shift();
    if (next) peekAlone(next);
    else tuckIn();
  }, ms);
}

function endPeek(): void {
  window.clearTimeout(ending);
  peek = undefined;
  if (!isPeeking()) return;
  document.body.classList.remove("peeking");
  invoke("dock_clicks", { only: null });
}

list.addEventListener("click", (e) => { if (!(e.target as Element).closest("a")) open(looking!); });
allRead.addEventListener("click", () => {
  markRead([...notes.keys()]);
  notes.clear();
  list.replaceChildren();
  allRead.hidden = true;
});
card.addEventListener("mouseenter", () => {
  isOver = true;
  if (isPeeking()) window.clearTimeout(ending); // reading it
});
card.addEventListener("mouseleave", () => {
  isOver = false;
  if (peek) peek.messages = peek.messages.filter((m) => !read.has(m.id));
  if (isPeeking()) endPeekIn(peek!.messages.length ? PEEK_LEAVE_MS : 0);
  else showCard();
});
listen<{ session: string; message: Message }>("ma://pop", ({ payload }) => pop(payload));

// ---- a quick message, by right-clicking a bubble ----

let jotting = false;
let sending = false;
/** What was typed but not sent, by session. */
const drafts = new Map<string, string>();

function say(text: string, failed = false): void {
  status.textContent = text;
  status.classList.toggle("failed", failed);
  showCard();
}

async function startJotting(session: string): Promise<void> {
  lookAt(session);
  jotting = true;
  document.body.classList.add("jotting");
  field.value = drafts.get(session) ?? "";
  say("");
  await invoke("dock_type", { on: true, refocus: false });
  field.focus();
}

function stopJotting(refocus: boolean): void {
  if (!jotting) return;
  jotting = false;
  document.body.classList.remove("jotting");
  invoke("dock_type", { on: false, refocus });
  showCard();
  if (!dock.matches(":hover")) leave();
}

async function send(): Promise<void> {
  const [text, to] = [field.value.trim(), looking];
  if (!text || !to || sending) return;
  sending = true;
  say("Sending…");
  const isHere = () => jotting && looking === to;
  try {
    await invoke("chat_write", { session: to, text, pictures: [] });
    drafts.delete(to);
    if (isHere()) {
      field.value = "";
      say("Sent");
      window.setTimeout(() => { if (isHere() && !field.value) stopJotting(true); }, SENT_MS);
    }
  } catch (error) {
    if (isHere()) say(`Not sent. ${error}`, true);
  } finally {
    sending = false;
  }
}

dock.addEventListener("contextmenu", (e) => {
  const session = (e.target as Element).closest<HTMLElement>(".agent")?.dataset.session;
  if (!session) return;
  if (jotting && session === looking) stopJotting(true);
  else startJotting(session);
});
jot.addEventListener("pointerdown", (e) => e.stopPropagation()); // selecting text doesn't drag the dock
field.addEventListener("input", () => {
  if (looking) drafts.set(looking, field.value);
  say("");
});
field.addEventListener("keydown", (e) => {
  if (e.key === "Escape") stopJotting(true);
  if (e.key !== "Enter" || e.shiftKey || e.isComposing) return;
  e.preventDefault();
  send();
});
listen("ma://dock-away", () => stopJotting(false));

function away(): void {
  stopJotting(false);
  document.body.classList.remove("out");
  lookAt(undefined);
}

dock.addEventListener("mouseenter", () => {
  if (!isPeeking() || !card.matches(":hover")) comeOut();
});
async function comeOut(): Promise<void> {
  window.clearTimeout(leaving);
  const was = isPeeking();
  waiting = [];
  endPeek();
  if (was) {
    showCard();
    look();
  }
  if (!roomy) {
    roomy = true;
    await fit(); // or they would slide out of a window that can't show them yet
  }
  document.body.classList.add("out");
}
dock.addEventListener("mouseleave", leave);
function leave(): void {
  if (jotting || isPeeking()) return;
  window.clearTimeout(leaving);
  leaving = window.setTimeout(() => {
    const fresh = peek?.messages.filter((m) => !read.has(m.id));
    if (fresh?.length && Date.now() - peek!.at < PEEK_MS) return void peekAlone({ ...peek!, messages: fresh }); // it came just now
    away();
    tuckIn();
  }, LEAVE_MS);
}
/** Once the bubbles have slid back, the window can be small again. */
function tuckIn(): void {
  window.clearTimeout(leaving);
  leaving = window.setTimeout(() => {
    roomy = false;
    fit();
  }, SLIDE_MS);
}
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
