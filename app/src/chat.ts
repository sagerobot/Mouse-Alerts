import "./theme.css";
import "./chat.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { groups, merge, replies, show, unread, type ChatHandlers, type Item, type News } from "./chat-ui";
import { describe, doingNow, name, renderAgents, renderWork, type Agent } from "./dock-ui";
import { readPicture, type Picture } from "./picture";

type State = { agents: Agent[]; right: boolean; theme: string; textScale: number; reduceMotion: boolean };
type Draft = { text: string; pictures: Picture[] };

const LOOK_MS = 1000;
const SLIDE_MS = 230;
/** A long conversation may come in after the window is out, rather than hold it up. */
const WAIT_MS = 300;
/** How many groups to show at first, and to add each time. */
const PAGE = 60;
const NEAR_END_PX = 80;
/** Long enough to stop a click that was on its way to whatever was there before. */
const GUARD_MS = 600;

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const [talk, work, note, thumbs, big] = [$("talk"), $<HTMLDetailsElement>("work"), $("note"), $("thumbs"), $("big")];
const field = document.querySelector("textarea")!;

let agents: Agent[] = [];
let session = "";
let version = 0;
let items: Item[] = [];
let shown = PAGE;
let writable: boolean | undefined;
let sent: { text: string; after: number }[] = [];
const drafts = new Map<string, Draft>();
let draft: Draft = { text: "", pictures: [] };

const handlers: ChatHandlers = {
  openLink: (url) => { invoke("open_link", { url }); },
  picture: async (path) => URL.createObjectURL(new Blob([await invoke<ArrayBuffer>("chat_picture", { session, name: path })])),
  enlarge: (url) => {
    big.querySelector("img")!.src = url;
    big.hidden = false;
    big.focus();
  },
};

// ---- the agents ----

async function refresh(): Promise<void> {
  const state = await invoke<State>("dock_state");
  agents = state.agents;
  const root = document.documentElement;
  root.dataset.theme = state.theme || "default";
  root.style.setProperty("--ma-text-scale", String(state.textScale));
  root.toggleAttribute("data-still", state.reduceMotion);
  document.body.classList.toggle("right", state.right);
  const bubbles = renderAgents(agents, Date.now(), (which) => (which === session ? tuck(true) : pick(which)));
  for (const b of bubbles) {
    b.title = b.getAttribute("aria-label")!;
    b.classList.toggle("picked", b.dataset.session === session);
    b.addEventListener("contextmenu", () => { pick(b.dataset.session!).then(() => field.focus()); });
  }
  $("agents").replaceChildren(...bubbles);
  document.body.style.setProperty("--count", String(bubbles.length));
}

/** Show the conversation of `which`; resolves once it is there. */
async function pick(which: string): Promise<void> {
  if (which === session) return look();
  drafts.set(session, draft);
  session = which;
  [version, items, shown, writable, sent] = [0, [], PAGE, undefined, []];
  draft = drafts.get(session) ?? { text: "", pictures: [] };
  field.value = draft.text;
  note.textContent = "";
  talk.replaceChildren();
  work.hidden = true;
  showDraft();
  refresh();
  await look();
}

// ---- the conversation ----

const isAtEnd = () => talk.scrollHeight - talk.scrollTop - talk.clientHeight < NEAR_END_PX;

function draw(): void {
  const follow = isAtEnd();
  const all = groups(items);
  show(list, all.slice(-shown), handlers);
  earlier.hidden = all.length <= shown;
  sent = unread(sent, items);
  waiting.replaceChildren(...sent.map(({ text }) => {
    const bubble = Object.assign(document.createElement("div"), { className: "bubble", textContent: text });
    const time = Object.assign(document.createElement("time"), { textContent: "Sent. It reads this at its next step." });
    const you = Object.assign(document.createElement("div"), { className: "you" });
    you.append(bubble, time);
    return you;
  }));
  if (follow) talk.scrollTop = talk.scrollHeight;
}

const list = document.createElement("div");
const waiting = document.createElement("div");
const earlier = Object.assign(document.createElement("button"), { className: "earlier", textContent: "Show earlier messages", hidden: true });
earlier.addEventListener("click", () => {
  const fromEnd = talk.scrollHeight - talk.scrollTop;
  shown += PAGE;
  draw();
  talk.scrollTop = talk.scrollHeight - fromEnd;
});
// Pictures come in later, and push the end away from under someone who is reading there.
let followed = true;
talk.addEventListener("scroll", () => { followed = isAtEnd(); });
const following = new ResizeObserver(() => { if (followed) talk.scrollTop = talk.scrollHeight; });
following.observe(list);
following.observe(talk);

let looking = false;
async function look(): Promise<void> {
  if (!session || looking || !isOut) return;
  looking = true;
  const from = session;
  const news = await invoke<News>("chat_read", { session, since: version }).catch(() => undefined);
  looking = false;
  if (from !== session) return look();
  if (!talk.contains(list)) talk.replaceChildren(earlier, list, waiting);
  if (!news) return tell("This conversation can't be read any more.", true);
  const first = !version;
  if (news.version !== version) {
    items = merge(news.all ? [] : items, news);
    version = news.version;
    draw();
  }
  if (first) talk.scrollTop = talk.scrollHeight;
  about(news);
}

function about(news: News): void {
  const agent = agents.find((a) => a.session === session);
  $("name").textContent = agent ? name(agent) : "This session has ended";
  $("doing").textContent = agent ? doingNow(agent, news.work, Date.now()) : "";
  $("doing").dataset.doing = agent?.doing ?? "";
  $("terminal").hidden = !agent;
  const parts = agent ? renderWork(news.work, Date.now(), Infinity) : [];
  work.hidden = !parts.length;
  work.querySelector("summary")!.textContent = parts.map((p) => p.querySelector("h3")!.textContent).join("   ");
  const panel = work.querySelector(".work")!;
  const at = panel.scrollTop;
  panel.replaceChildren(...parts);
  panel.scrollTop = at;
  if (writable !== news.writable) {
    writable = news.writable;
    field.disabled = !writable;
    field.placeholder = writable ? "Write to this agent, or paste a picture…"
      : agent ? "To write to this agent from here, restart its session once" : "";
  }
  $("asking").hidden = agent?.doing !== "asking";
  if (agent?.doing === "asking") $("asking").querySelector("span")!.textContent = describe(agent, Date.now());
  offer(sent.length ? { answers: [], guess: "" } : replies(agent, items, news));
}

let offered = "";
let guess = "";
function offer(now: { answers: string[]; guess: string }): void {
  const key = JSON.stringify(now);
  if (key === offered) return;
  offered = key;
  guess = now.guess;
  const follow = isAtEnd();
  const all = [...now.answers, ...(guess ? [guess] : [])];
  $("answers").replaceChildren(...all.map((text) => {
    const button = Object.assign(document.createElement("button"), { type: "button", className: "ma-quick", textContent: text });
    button.classList.toggle("ma-guess", text === guess);
    button.addEventListener("click", () => send(text));
    button.disabled = true;
    window.setTimeout(() => { button.disabled = false; }, GUARD_MS);
    return button;
  }));
  if (follow) talk.scrollTop = talk.scrollHeight;
}

// ---- writing ----

function tell(text: string, failed = false): void {
  note.textContent = text;
  note.classList.toggle("failed", failed);
}

function showDraft(): void {
  thumbs.hidden = !draft.pictures.length;
  thumbs.replaceChildren(...draft.pictures.map((p) => {
    const thumb = Object.assign(document.createElement("button"), { type: "button", title: "Remove this picture" });
    thumb.append(Object.assign(document.createElement("img"), { src: p.thumb, alt: "Attached picture" }));
    thumb.addEventListener("click", () => {
      draft.pictures = draft.pictures.filter((other) => other !== p);
      showDraft();
    });
    return thumb;
  }));
  field.style.height = "auto";
  field.style.height = `${field.scrollHeight + 2}px`;
}

async function attach(files: File[]): Promise<void> {
  if (!writable) return;
  const to = draft;
  for (const file of files) {
    try {
      const { bytes, thumb } = await readPicture(file);
      to.pictures.push({ path: await invoke<string>("save_picture", bytes), thumb });
    } catch {
      tell("Only pictures can be attached.", true);
    }
  }
  showDraft();
}

let sending = false;
/** Send what is in the field, or `quick` instead, with the pictures. */
async function send(quick?: string): Promise<void> {
  const [text, pictures, to] = [quick ?? field.value.trim(), draft.pictures, session];
  if (sending || !writable || (!text && !pictures.length)) return;
  sending = true;
  tell("Sending…");
  try {
    await invoke("chat_write", { session: to, text, pictures: pictures.map((p) => p.path) });
    const kept = quick === undefined ? "" : field.value; // half-written text stays
    drafts.delete(to);
    if (to === session) {
      draft = { text: kept, pictures: [] };
      field.value = kept;
      offer({ answers: [], guess: "" });
      if (text) sent.push({ text, after: items.length });
      tell("");
      showDraft();
      draw();
      talk.scrollTop = talk.scrollHeight;
      if (!isPinned) tuck(true);
    }
  } catch (error) {
    tell(`Not sent. ${error}`, true);
  } finally {
    sending = false;
  }
}

field.addEventListener("input", () => {
  draft.text = field.value;
  showDraft();
});
field.addEventListener("keydown", (e) => {
  if (e.key === "Tab" && !e.shiftKey && guess && !field.value) {
    e.preventDefault();
    field.value = draft.text = guess;
    return showDraft();
  }
  if (e.key !== "Enter" || e.shiftKey || e.isComposing) return;
  e.preventDefault();
  send();
});
document.addEventListener("paste", (e) => {
  const files = [...(e.clipboardData?.files ?? [])];
  if (!files.length) return;
  e.preventDefault();
  attach(files);
});
document.addEventListener("dragover", (e) => e.preventDefault());
document.addEventListener("drop", (e) => {
  e.preventDefault();
  attach([...(e.dataTransfer?.files ?? [])]);
});

// ---- the rest ----

big.addEventListener("click", () => {
  big.hidden = true;
  field.focus();
});
document.addEventListener("keydown", (e) => {
  if (e.key !== "Escape") return;
  if (big.hidden) tuck(true);
  else big.hidden = true;
});
// The box knows how to ask it: with its options, or what is dangerous about it.
$("asking").querySelector("button")!.addEventListener("click", () => {
  invoke("dock_open", { session }).then(() => tuck(false), (error) => tell(String(error), true));
});
$("terminal").addEventListener("click", () => {
  invoke("dock_terminal", { session }).catch(() => tell("Its terminal tab is in the background. Open it there.", true));
});
document.addEventListener("contextmenu", (e) => {
  if (!getSelection()?.toString() && e.target !== field) e.preventDefault();
});

// ---- out of the dock and back ----

let isOut = false;
let isPinned = false;
let tucking: number | undefined;

/** The bubbles stay where the dock had them; the chat slides out from behind them. */
async function pop(): Promise<void> {
  window.clearTimeout(tucking);
  isOut = true;
  document.body.classList.add("out", "instant");
  await Promise.race([pick(await invoke<string>("chat_session")), new Promise((done) => window.setTimeout(done, WAIT_MS))]);
  level(await invoke<number>("chat_pop"));
  field.focus();
  // A hidden window has drawn nothing yet: start from a frame that is on the screen.
  requestAnimationFrame(() => requestAnimationFrame(() => document.body.classList.toggle("popped", isOut)));
}

/** Keep the bubbles where the dock is: `below` the middle of the window. */
function level(below: number): void {
  document.body.style.setProperty("--below", `${below}px`);
}

for (const edge of document.querySelectorAll<HTMLElement>(".edge")) {
  const [side, end] = [edge.classList.contains("side"), Number(edge.dataset.end ?? 0)];
  let held = { x: 0, y: 0 };
  let isHeld = false;
  edge.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    edge.setPointerCapture(e.pointerId); // now: the first move can already be off this narrow strip
    isHeld = true;
    held = {
      x: document.body.classList.contains("right") ? e.clientX : innerWidth - e.clientX,
      y: end < 0 ? e.clientY : innerHeight - e.clientY,
    };
  });
  edge.addEventListener("mousedown", (e) => e.preventDefault()); // or it selects text, and then drags that
  edge.addEventListener("pointermove", () => {
    if (isHeld) invoke<number>("chat_resize", { side, end, ...held }).then(level);
  });
  edge.addEventListener("lostpointercapture", () => {
    isHeld = false;
    invoke("chat_resized");
  });
}

/** Back into the edge. What was being written stays. */
function tuck(refocus: boolean): void {
  if (!isOut) return;
  isOut = false;
  big.hidden = true;
  document.body.classList.remove("popped", "out", "instant");
  tucking = window.setTimeout(() => { invoke("chat_tuck", { refocus }); }, SLIDE_MS);
}

$("tuck").addEventListener("click", () => tuck(true));
$("pin").addEventListener("click", () => {
  isPinned = !isPinned;
  $("pin").setAttribute("aria-pressed", String(isPinned));
});
listen("ma://chat-away", () => { if (!isPinned) tuck(false); });
listen("ma://chat", pop);
listen("ma://dock", refresh).then(refresh).then(async () => {
  if (await invoke<string>("chat_session")) pop(); // clicked before this page was there
});
window.setInterval(look, LOOK_MS);
