import "./theme.css";
import "./dock.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { showMarkdown } from "./markdown";
import { fan, mostIn } from "./fan";
import { applyLook, applyPlace, dragOrClick, name, type Message, nameRoom, pitch, type Place, renderAgents, renderCard, renderTools, type Agent, type Glimpse, type Look } from "./dock-ui";
import { icons, loadIcons, onIconChange } from "./icons";
import { halfAt, inOrder, onCard, shown as shownHalves, SHOWS_NAMES, type Half, type Halves, type Shows } from "./halves";
import { openedIn, renderWorkPanel, workStamp } from "./work";
import { micButton, stopListening } from "./voice";
import { faceAt, fannedIn, fanOut, groups, makeRoom, movedBy, renderStacks, spots, type Reach } from "./stack";
import { ENDS_PX, feel, onGrip, pause, pulledOut, REACH_PX, roomFor, setCurves, showSwells, swells, talks, tipOf, wake, type Area } from "./swell";
import * as drafts from "./drafts";
import { lookPicker } from "./look-picker";
import { rightClickPastes } from "./paste";

type State = Look & { agents: Agent[]; place: Place | null; halves: Halves; halfShows: [Shows, Shows] };

/** How wide the window is when tucked away: enough to feel the mouse at the edge. */
const EDGE_PX = 4;
/** The same in a corner, where only part of the window counts. */
const EDGE_CORNER_PX = 7;
const CURVE_CORNER_PX = 24;
/** From the middle of a bubble to its far side, and a bit. */
const HALF_PX = 30;
/** From the end of the card to its tail, in a corner: it stays clear of the bubbles next to its own. */
const TAIL_PX = 17;
/** Room for the card next to the bubbles. */
const CARD_PX = 340;
const CARD_MAX_PX = 560;
const LEAVE_MS = 350;
const SLIDE_MS = 200;
/** How big a bubble is while it is a drop in the tip of its swell, and what its ring reaches from its middle at full size. */
const DROP = .35;
const RING_PX = 26;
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
/** The mouse rests on the other half of a bubble this long to switch: on its way to the card it only passes. */
const HALF_MS = 140;
const SHIFT_MS = 120;

const dock = document.createElement("div");
dock.className = "dock";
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
const remove = Object.assign(document.createElement("button"), { type: "button", textContent: "Remove bubble" });
const end = Object.assign(document.createElement("button"), { type: "button" });
const restyle = Object.assign(document.createElement("button"), { type: "button", textContent: "Name and color" });
const looks = Object.assign(document.createElement("div"), { className: "looks" });
const jotTools = Object.assign(document.createElement("div"), { className: "jot-tools" });
jotTools.append(restyle, remove, end);
jot.append(field, micButton(field, (text, failed) => { if (jotting) say(text, failed); }), status, jotTools, looks);
/** The messages the user hasn't seen, and under them the to-do list and helpers. */
const list = Object.assign(document.createElement("div"), { className: "notes" });
const allRead = Object.assign(document.createElement("button"), { className: "all-read", type: "button", textContent: "Mark all read", hidden: true });
const working = Object.assign(document.createElement("div"), { className: "card-work" });
/** Which of the two the card shows. */
const tabs = Object.assign(document.createElement("div"), { className: "halves" });
card.append(about, tabs, allRead, list, working, jot);
/** What to drag the dock by. */
const handle = Object.assign(document.createElement("div"), { className: "handle", title: "Drag it along the edge, to another edge, or into a corner" });
dock.append(card, handle);
document.body.append(swells, dock);

let agents: Agent[] = [];
let scale = 1;
let leaving: number | undefined;
/** The window has room for the bubbles. */
let roomy = false;

const isIn = (name: string) => document.body.classList.contains(name);

let clicked = "";
/** `clicked` while an answer has only just come up. */
const NOWHERE = JSON.stringify([[], false]);
/** Where the window takes the mouse; `null`: everywhere. With `feels`, it hears where the mouse is when that comes near. */
async function clicks(only: Area[] | null, feels = false): Promise<void> {
  if (clicked === (clicked = JSON.stringify([only, feels]))) return;
  if (!feels) feel(null);
  await invoke("dock_clicks", { only, feels });
}
listen<boolean>("ma://popped", ({ payload }) => pause(payload));
listen<[number, number] | null>("ma://near", ({ payload }) => feel(payload));

/** The `thin` edge of the tucked window that brings out the bubbles: along all of them, `long`. */
function strip(thin: number, long: number): Area {
  const [x, y] = [isIn("right") ? REACH_PX - thin : 0, isIn("bottom") ? REACH_PX - thin : 0];
  if (isIn("corner")) return { x, y, width: thin, height: thin };
  return isIn("flat") ? { x: ENDS_PX, y, width: long + 1, height: thin } : { x, y: ENDS_PX, width: thin, height: long + 1 };
}

/** The edge of the tucked window that brings out the bubbles; undefined while it is all of it. */
let rim: Area | undefined;
/** Where the swell is that the mouse pulled out: a click there opens its chat. */
let held: Area[] = [];
const holds = ({ x, y, width, height }: Area, e: MouseEvent) => e.clientX >= x && e.clientX < x + width && e.clientY >= y && e.clientY < y + height;
/** The window has room for what the mouse pulls out, but only takes the mouse on that and at its edge. */
function tuckedClicks(): void {
  if (!roomy && !peek) clicks(rim ? [rim, ...held] : null, !!rim);
}
onGrip((areas) => {
  held = areas;
  tuckedClicks();
});
document.addEventListener("mousemove", (e) => {
  if (roomy || isPeeking()) return;
  if (!rim || holds(rim, e)) return void comeOut();
  document.documentElement.style.cursor = pulledOut() ? "pointer" : "";
});
document.addEventListener("click", (e) => {
  const session = !roomy && !isPeeking() && rim && !holds(rim, e) && pulledOut();
  if (session) open(session);
});

/** Where along the edge both the window and the screen are, from the middle of the dock. */
let room: Reach = [-Infinity, Infinity];

/** How much longer the row is than with all projects stacked. Its first bubble stays where it is then, so its middle moves by half. */
function longer(): number {
  const stacks = [...dock.querySelectorAll<HTMLElement>(".stack")];
  return isIn("corner") || !stacks.length ? 0 : (stacks.length - groups(agents).length) * (isIn("flat") ? stacks[0].offsetWidth : stacks[0].offsetHeight);
}
/** By how much the window has its middle moved for that. */
let shifted = 0;

/** How many bubbles there is room for along the edge. */
function most(): number {
  if (isIn("corner")) return mostIn(nameRoom());
  const size = (name: string) => parseFloat(document.documentElement.style.getPropertyValue(name)) || 1;
  const [whole, others] = isIn("flat") ? [screen.availWidth, 147] : [screen.availHeight, 85]; // the buttons and the handle
  return Math.floor((whole - others * size("--button-scale") - 12) / (pitch() * size("--bubble-scale")));
}

/** Make the window fit what the page shows, or is about to show. */
async function fit(): Promise<void> {
  const shift = longer() / 2;
  // Until the window has moved, the page makes up for it.
  if (roomy && shift !== shifted) dock.style[isIn("flat") ? "marginLeft" : "marginTop"] = `${shift - shifted}px`;
  shifted = shift;
  const ends = await fitWindow();
  dock.style.margin = "";
  if (ends) room = [-ends[0], ends[1]];
  makeRoom(dock, room);
}

function fitWindow(): Promise<[number, number] | null> {
  const swelling = roomFor(agents);
  const [width, height] = [dock.offsetWidth, dock.offsetHeight];
  const [beside, tall] = [CARD_PX * scale, CARD_MAX_PX * scale];
  const tucked = swelling ? REACH_PX : EDGE_PX;
  const long = (isIn("flat") ? width : height) + (swelling && 2 * ENDS_PX);
  rim = !roomy && swelling ? strip(isIn("corner") ? CURVE_CORNER_PX : swelling, isIn("flat") ? width : height) : undefined;
  if (roomy && !peek) clicks(null);
  tuckedClicks();
  if (isIn("corner")) {
    const small = swelling ? REACH_PX : EDGE_CORNER_PX;
    return invoke("dock_fit", roomy ? { width: width + beside, height: Math.max(height, tall), long: 0, room: 0, shift: 0, over: 0 } : { width: small, height: small, long: 0, room: 0, shift: 0, over: 0 });
  }
  // Laying out all stacks pushes the others away by this much.
  const over = roomy ? [...dock.querySelectorAll<HTMLElement>(".many")].reduce((sum, s) => sum + (s.children.length - 1) * (isIn("flat") ? s.offsetWidth : s.offsetHeight), 0) : 0;
  const along = { long, shift: shifted, over };
  if (isIn("flat")) {
    return invoke("dock_fit", { width: roomy ? Math.max(long, beside) : long, height: roomy ? height + tall : tucked, room: Math.max(long - 2 * shifted, beside), ...along });
  }
  return invoke("dock_fit", { width: roomy ? width + beside : tucked, height: roomy ? Math.max(long, tall) : long, room: Math.max(long - 2 * shifted, tall), ...along });
}

/** In a corner the bubbles fan out around it. */
function arrange(): void {
  const bubbles = [...dock.querySelectorAll<HTMLElement>(".stack")];
  const spots = isIn("corner") ? fan(bubbles.length, nameRoom()) : [];
  bubbles.forEach((b, i) => {
    b.style.setProperty("--x", `${spots[i]?.x ?? 0}px`);
    b.style.setProperty("--y", `${spots[i]?.y ?? 0}px`);
  });
  const reach = Math.max(100, ...spots.map((s) => Math.max(s.x, s.y))) + HALF_PX + nameRoom();
  dock.style.setProperty("--reach", `${reach}px`);
}

async function refresh(): Promise<void> {
  const state = await invoke<State>("dock_state");
  agents = state.agents;
  const done = isPeeking() && agents.find((a) => a.session === peek!.session && a.doing === "done");
  if (done && peek!.messages.at(-1)!.text.slice(0, done.message?.length) === done.message) endPeekIn(0); // the box has it now
  scale = state.textScale;
  halves = state.halves ?? "edge";
  shows = state.halfShows ?? shows;
  applyLook(state);
  setCurves(state.curves);
  applyPlace(state.place);
  const fanned = fannedIn(dock);
  for (const old of dock.querySelectorAll(".stack, .tools")) old.remove();
  // The card stays put, or its field would lose the keyboard.
  const isGrouped = groups(agents).some((g) => g.length > 1);
  card.before(...renderStacks(spots(agents, state.unfolded, most()), renderAgents(agents, Date.now(), open, icons), fanned),
    renderTools((view) => { invoke("chat_home", { view }); }, state.update,
      isGrouped ? { isOpen: !!state.unfolded, set: (value) => { invoke("set_setting", { key: "dock_unfolded", value }); } } : undefined));
  loadIcons(agents.map((a) => a.session), refresh);
  arrange();
  makeRoom(dock, room, true);
  showCard();
  await fit();
  showSwells(agents, dock, {
    isCorner: isIn("corner"), isFlat: isIn("flat"), isRight: isIn("right"), isLow: isIn("bottom"), length: (isIn("flat") ? dock.offsetWidth : dock.offsetHeight) + 2 * ENDS_PX,
  });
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

let halves: Halves = "edge";
let shows: [Shows, Shows] = ["work", "words"];
let half: Half = "first";
let shift = false;
let switching: number | undefined;
let drawnWork = "";

const edges = () => ({ flat: isIn("flat"), corner: isIn("corner"), right: isIn("right"), bottom: isIn("bottom") });

/** What is on the card besides who it is. */
function showHalves(agent: Agent): void {
  const has = onCard(halves, shows, half, shift);
  const unread = glimpse?.unread ?? [];
  tabs.hidden = !!agent.resting || halves === "both" || shows[0] === shows[1] || isPeeking() || jotting;
  tabs.title = halves === "shift" ? "Hold Shift to switch" : "Hold Shift to see both";
  tabs.replaceChildren(...inOrder(halves, edges()).map((which) => {
    const what = shows[which === "first" ? 0 : 1];
    const count = what !== "work" && unread.length ? ` ${unread.length}` : "";
    const tab = Object.assign(document.createElement("span"), { textContent: SHOWS_NAMES[what] + count });
    tab.classList.toggle("on", shownHalves(halves, half, shift).includes(which));
    return tab;
  }));
  const hasWork = !isPeeking() && has.work;
  const stamp = hasWork ? workStamp(agent.session, glimpse) : "";
  if (stamp !== drawnWork) {
    drawnWork = stamp;
    const at = working.scrollTop;
    const parts = hasWork && glimpse ? renderWorkPanel(glimpse, Date.now(), openedIn(agent.session, showCard)) : [];
    if (hasWork && glimpse && !agent.resting && !parts.length && !has.words) parts.push(Object.assign(document.createElement("div"), { className: "none", textContent: "No to-do list or helpers" }));
    working.replaceChildren(...parts);
    working.scrollTop = at;
  }
  if (isPeeking()) return showNotes(peek?.messages ?? []);
  if (!has.words) return showNotes([]);
  if (has.chat) return showNotes(glimpse?.recent ?? [], true);
  // With nothing new, the last thing it said. Not while one that was just read is still there: it is often the same.
  const said = glimpse?.said ?? agent.message;
  const isReading = isOver && [...notes.keys()].some((id) => read.has(id));
  showNotes(unread.length || !said || isReading ? unread : [{ id: `said ${said}`, text: said, seen: true }]);
}

function turnTo(to: Half): void {
  window.clearTimeout(switching);
  switching = undefined;
  if (to === half) return;
  half = to;
  showCard();
}

function showCard(): void {
  const agent = agents.find((a) => a.session === looking);
  const bubble = [...dock.querySelectorAll<HTMLElement>(".agent")].find((b) => b.dataset.session === looking);
  bubble?.classList.add("looking");
  card.classList.toggle("shown", !!agent);
  if (!agent || !bubble) return stopJotting(true);
  const parts = isPeeking() ? [] : renderCard(agent, glimpse, Date.now());
  if (isPeeking()) about.replaceChildren(Object.assign(document.createElement("div"), { className: "who", textContent: name(agent) }));
  else about.replaceChildren(...parts.filter((e) => e.tagName !== "SECTION" && e.className !== "said")); // both are under it
  showHalves(agent);
  if (jotting) {
    // It stays on: right after a message, the line to the agent is gone for a moment.
    field.placeholder = glimpse?.writable === false ? "To write to this agent from here, restart its session once" : "Quick message, Enter to send";
    field.style.height = "auto";
    field.style.height = `${field.scrollHeight + field.offsetHeight - field.clientHeight}px`;
  }
  if (note) card.querySelector(".what")!.textContent = note;
  // Beside its bubble, as far as the window reaches. In a row "beside" is under or over it.
  const home = dock.getBoundingClientRect();
  const flat = isIn("flat");
  const start = flat ? home.left : home.top;
  // Where it will be once its stack is laid out.
  const stack = bubble.parentElement!;
  const [index, back] = stack.classList.contains("fanned") ? [Number(bubble.style.getPropertyValue("--at")), parseFloat(stack.style.getPropertyValue("--back")) || 0] : [0, 0];
  const steps = isIn("corner") && isIn("bottom") ? -index : index;
  const middle = start + back + movedBy(dock, bubble) + (flat ? faceAt(stack)[0] + stack.offsetWidth * steps : faceAt(stack)[1] + stack.offsetHeight * steps);
  const long = flat ? card.offsetWidth : card.offsetHeight;
  // The window can reach past the screen.
  const whole = flat ? window.innerWidth : window.innerHeight;
  const center = start + (flat ? home.width : home.height) / 2;
  const [first, last] = isIn("corner") ? [0, whole - long] : [Math.max(0, center + room[0]), Math.min(whole, center + room[1]) - long];
  // In a corner, on the side of its bubble where the arc has no others.
  const before = isIn("corner") ? (isIn("bottom") ? long - TAIL_PX : TAIL_PX) : long / 2;
  const edge = flat ? "left" : "top";
  const at = Math.max(first, Math.min(isOver ? parseFloat(card.style[edge]) + start : middle - before, last)); // not from under the mouse, unless it no longer fits
  Object.assign(card.style, { left: "", right: "", top: "", [edge]: `${at - start}px` });
  if (isIn("corner")) {
    const far = isIn("right") ? dock.offsetWidth - stack.offsetLeft : stack.offsetLeft + stack.offsetWidth;
    Object.assign(card.style, isIn("right") ? { right: `${far}px` } : { left: `${far}px` });
  }
  card.style.setProperty("--tail", `${middle - at}px`);
  if (isPeeking() && clicked !== NOWHERE) aim();
}

async function look(): Promise<void> {
  const session = looking;
  if (!session) return;
  const found = await invoke<Glimpse>("glimpse", { session, chat: halves !== "both" && shows.includes("chat") }).catch(() => undefined);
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
const bubbleAt = (e: Event) => (e.target as Element).closest<HTMLElement>(".agent");
const halfUnder = (e: MouseEvent, bubble: HTMLElement) =>
  halfAt(halves, edges(), bubble.querySelector(".face")!.getBoundingClientRect(), e.clientX, e.clientY);
dock.addEventListener("mouseover", (e) => {
  if ((e.target as Element).closest(".tools") && !jotting && !isPeeking()) {
    if (isIn("corner")) fanOut(dock, null, room);
    return lookAt(undefined);
  }
  const bubble = bubbleAt(e);
  if (!bubble || jotting) return;
  if (isPeeking()) comeOut();
  fanOut(dock, bubble, room);
  if (bubble.dataset.session !== looking) turnTo(halfUnder(e, bubble) ?? half);
  lookAt(bubble.dataset.session);
});
dock.addEventListener("mousemove", (e) => {
  const bubble = bubbleAt(e);
  const to = bubble && !jotting && !isPeeking() ? halfUnder(e, bubble) : half;
  if (!to) return;
  if (to === half) {
    window.clearTimeout(switching);
    switching = undefined;
  } else switching ??= window.setTimeout(turnTo, HALF_MS, to);
});
// The dock never has the keyboard, so it has to ask.
window.setInterval(async () => {
  const held = !!looking && halves !== "both" && !jotting && !isPeeking() && await invoke<boolean>("shift_held").catch(() => false);
  if (held === shift) return;
  shift = held;
  showCard();
}, SHIFT_MS);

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
/** They are the last ones of the chat, read or not. */
let isChat = false;
let ending: number | undefined;
let isOver = false;

const isPeeking = () => document.body.classList.contains("peeking");

function makeNote({ id, text, seen, mine }: Message): HTMLElement {
  const note = document.createElement("div");
  note.className = "note ma-md";
  note.classList.toggle("mine", !!mine);
  showMarkdown(note, text, { openLink: (url) => { invoke("open_link", { url }); } });
  if (seen) return note;
  let dwelling: number | undefined;
  note.addEventListener("mouseenter", () => { dwelling = window.setTimeout(() => markRead([id]), DWELL_MS); });
  note.addEventListener("mouseleave", () => {
    window.clearTimeout(dwelling);
    note.classList.toggle("done", read.has(id));
  });
  return note;
}

/** The messages in the card. One that was read stays until the mouse leaves, so nothing moves under it.
 *  In a `chat` all of them stay. */
function showNotes(messages: Message[], chat = false): void {
  const now = new Set(messages.map((m) => m.id));
  list.classList.toggle("chat", chat);
  if (chat !== isChat) {
    isChat = chat;
    notes.clear();
    list.replaceChildren();
  }
  for (const [id, note] of notes) {
    if (now.has(id) || (!chat && read.has(id) && isOver)) continue;
    note.remove();
    notes.delete(id);
  }
  const isAtEnd = list.scrollHeight - list.scrollTop - list.clientHeight < 8;
  let isNew = false;
  for (const message of messages) {
    if (notes.has(message.id) || (!chat && read.has(message.id))) continue;
    const note = makeNote({ ...message, seen: message.seen || read.has(message.id) });
    note.classList.toggle("new", chat && !message.seen && !read.has(message.id));
    notes.set(message.id, note);
    list.append(note);
    isNew = true;
  }
  if (isNew && (chat || isPeeking()) && isAtEnd) list.scrollTop = list.scrollHeight;
  allRead.hidden = isPeeking() || messages.filter((m) => !m.seen && !read.has(m.id)).length < 3;
}

function markRead(ids: string[]): void {
  const fresh = ids.filter((id) => !read.has(id));
  if (!fresh.length) return;
  for (const id of fresh) {
    read.add(id);
    notes.get(id)?.classList.replace("new", "read") || notes.get(id)?.classList.add("read");
  }
  invoke("dock_read", { session: looking, ids: fresh });
}

/** Where the window takes clicks meanwhile: the card, the bubble, and the edge that brings out the others. */
function aim(): void {
  const all = dock.getBoundingClientRect();
  const swelling = roomFor(agents);
  const [low, right, thin] = [isIn("bottom"), isIn("right"), isIn("corner") ? (swelling ? CURVE_CORNER_PX : EDGE_CORNER_PX) : Math.max(swelling, EDGE_PX)];
  const edge = isIn("corner") ? new DOMRect(right ? innerWidth - thin : 0, low ? innerHeight - thin : 0, thin, thin)
    : isIn("flat") ? new DOMRect(all.x, low ? innerHeight - thin : 0, all.width, thin)
    : new DOMRect(right ? innerWidth - thin : 0, all.y, thin, all.height);
  const only = [card, dock.querySelector(".looking")!].map((e) => e.getBoundingClientRect()).concat(edge)
    .map(({ x, y, width, height }) => ({ x, y, width, height }));
  clicks(only);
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
  await clicks([]); // before the window grows over what the user is doing
  roomy = true;
  await fit();
  if (peek !== which) return;
  toSwells(isIn("out"));
  document.body.classList.remove("out");
  fanOut(dock, null, room);
  lookAt(which.session);
  document.body.classList.add("peeking");
  talks(which.session);
  showCard();
  endPeekIn(readingTime(which.messages));
  window.setTimeout(() => { if (peek === which && isPeeking()) aim(); }, GUARD_MS);
}

/** The bubbles that have a swell come out of its tip, and with `goBack` into it again. This says where that is; those that are
 *  out stay there until their class changes. */
function toSwells(goBack: boolean): void {
  if (document.querySelector("[data-still]")) return;
  const all = dock.getBoundingClientRect();
  const stacks = [...dock.querySelectorAll<HTMLElement>(".swelled")].filter((s) => goBack || !(isPeeking() && s.querySelector(".looking")));
  for (const stack of stacks) {
    const size = (isIn("flat") ? stack.offsetWidth : stack.offsetHeight) / pitch();
    const sessions = [...stack.querySelectorAll<HTMLElement>(".waits")].map((b) => b.dataset.session!);
    const tip = tipOf(sessions, RING_PX * size * DROP, goBack);
    if (!tip) continue;
    const face = faceAt(stack);
    const [x, y] = [tip[0] - all.x - face[0], tip[1] - all.y - face[1]];
    if (!goBack) stack.style.transition = "none";
    stack.style.setProperty("--away", `translate(${x}px, ${y}px) scale(${DROP})`);
  }
  if (goBack) return;
  void dock.offsetWidth; // they start from there
  for (const stack of stacks) stack.style.transition = "";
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
  talks(undefined);
  if (!isPeeking()) return;
  toSwells(true);
  document.body.classList.remove("peeking");
  clicks(null);
}

list.addEventListener("click", (e) => { if (!(e.target as Element).closest(".ma-md-link")) open(looking!); });
allRead.addEventListener("click", () => {
  markRead((glimpse?.unread ?? []).map((m) => m.id));
  allRead.hidden = true;
  if (isChat) return;
  notes.clear();
  list.replaceChildren();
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

function say(text: string, failed = false): void {
  status.textContent = text;
  status.classList.toggle("failed", failed);
  showCard();
}

async function startJotting(session: string): Promise<void> {
  lookAt(session);
  jotting = true;
  document.body.classList.add("jotting");
  field.value = drafts.get(session).text;
  looks.replaceChildren();
  end.textContent = "End session";
  const agent = agents.find((a) => a.session === session);
  end.hidden = !!agent?.resting;
  remove.title = agent?.pc ? "The settings bring it back, under Bubbles and chat." : agent?.crew ? "It rests, and you find it on the page of its project." : "It goes on working. You find it again under earlier chats.";
  say("");
  await invoke("dock_type", { on: true, refocus: false });
  field.focus();
}

function stopJotting(refocus: boolean): void {
  if (!jotting) return;
  jotting = false;
  stopListening();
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
    drafts.set(to, { ...drafts.get(to), text: "" });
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

restyle.addEventListener("click", () => {
  const agent = agents.find((a) => a.session === looking);
  if (looks.childElementCount || !agent) looks.replaceChildren();
  else {
    looks.append(lookPicker(agent, (error) => say(error, true)));
    looks.querySelector("input")!.focus();
  }
  showCard();
});
looks.addEventListener("keydown", (e) => { if (e.key === "Escape") stopJotting(true); });
remove.addEventListener("click", () => {
  invoke("dock_hide", { session: looking });
  stopJotting(true);
});
end.addEventListener("click", async () => {
  if (end.textContent !== "Sure? End it") {
    end.textContent = "Sure? End it";
    return;
  }
  say("Ending it…");
  await invoke("session_end", { session: looking, forGood: true }).then(() => stopJotting(true), (error) => say(String(error), true));
});
dock.addEventListener("contextmenu", (e) => {
  const session = bubbleAt(e)?.dataset.session;
  if (!session) return;
  if (jotting && session === looking) stopJotting(true);
  else startJotting(session);
});
jot.addEventListener("pointerdown", (e) => e.stopPropagation()); // selecting text doesn't drag the dock
field.addEventListener("input", () => {
  if (looking) drafts.set(looking, { ...drafts.get(looking), text: field.value });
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
  invoke("dock_out", { out: false });
  toSwells(true);
  document.body.classList.remove("out");
  wake();
  fanOut(dock, null, room);
  lookAt(undefined);
}

dock.addEventListener("mouseenter", () => {
  if (rim && !roomy && !isPeeking()) return; // as the mouse moves, by where it is
  if (!isPeeking() || !card.matches(":hover")) comeOut();
});
async function comeOut(): Promise<void> {
  window.clearTimeout(leaving);
  const was = isPeeking();
  if (was) toSwells(false);
  waiting = [];
  endPeek();
  if (was) {
    showCard();
    look();
  }
  invoke("dock_out", { out: true });
  if (!roomy) {
    roomy = true;
    await fit(); // or they would slide out of a window that can't show them yet
    toSwells(false);
  }
  document.body.classList.add("out");
  wake();
}
dock.addEventListener("mouseleave", leave);
function leave(): void {
  if (jotting || isPeeking() || off !== undefined) return;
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

// ---- dragging it to another edge or a corner ----

/** How far from its middle it is held; undefined between drags. */
let off: number | undefined;
let isMoving = false;
/** It is already where it would go when let go, so that shows. */
async function drag(x: number, y: number): Promise<void> {
  if (isMoving) return;
  isMoving = true;
  if (off === undefined) {
    const all = dock.getBoundingClientRect();
    const moved = movedBy(dock, document.elementFromPoint(x, y)); // it goes back to its place
    off = isIn("corner") ? 0 : (isIn("flat") ? x - all.x - all.width / 2 : y - all.y - all.height / 2) - moved + shifted;
    fanOut(dock, null, room);
    document.body.classList.add("dragging");
    lookAt(undefined);
  }
  const place = await invoke<Place | null>("dock_drag", { off });
  if (place) {
    const was = [isIn("flat"), isIn("corner"), isIn("right"), isIn("bottom")].join();
    applyPlace(place);
    if (was !== [isIn("flat"), isIn("corner"), isIn("right"), isIn("bottom")].join()) {
      off = isIn("corner") ? 0 : shifted; // the spot they hold is somewhere else now
      arrange();
      await fit();
    }
  }
  isMoving = false;
}
dragOrClick(dock, drag, () => {
  off = undefined;
  document.body.classList.remove("dragging");
  invoke("dock_drop");
  if (!dock.matches(":hover")) leave();
});
document.addEventListener("contextmenu", (e) => {
  if (e.target !== field) e.preventDefault();
});
rightClickPastes();

// The chat took its place.
listen("ma://tuck", () => {
  window.clearTimeout(leaving);
  away();
  roomy = false;
  fit();
});
onIconChange(refresh);
listen("ma://dock", refresh).then(refresh);
