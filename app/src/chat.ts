import "./theme.css";
import "./chat.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { renderAsk } from "./ask";
import { askedLine, renderAsked } from "./asked";
import { answerTo, catchUp, groups as groupsOf, isRead, merge, openSteps, replies, show, unread, type ChatHandlers, type Detail, type Item, type News, type Replies, type Shown } from "./chat-ui";
import { commandMenu, renderLive, renderModels, type Live, type Model } from "./controls";
import { badgePicker } from "./badges";
import { applyLook, applyPlace, badge, cacheLeft, doingNow, isHome, name, pitch, renderAgents, renderTools, type Place as DockPlace, type Agent, type Home, type Icon, type Look, type View } from "./dock-ui";
import * as drafts from "./drafts";
import { folderName, renderPast, titleOf, type Hit, type Past } from "./home";
import { aboutForm, PEN, Projects, USUAL_ICON } from "./projects";
import { panel, refreshSettings } from "./settings";
import { openedIn, renderWorkBar, renderWorkPanel, workStamp } from "./work";
import { folderIcon, icons, loadIcons, onIconChange } from "./icons";
import { quickAnswers } from "./question";
import { usageMeter } from "./usage";
import { loadMeter } from "./load";
import { pictureButton, readPicture } from "./picture";
import { mediaButton } from "./media";
import { micButton, speakButton, stopListening } from "./voice";
import { popFrom } from "./zoom";
import { fannedIn, fanOut, groups, makeRoom as layOut, renderStacks, spots, type Reach } from "./stack";
import { drop, isDropped, OpenQuestions } from "./open-questions";
import { projectDrawer } from "./drawer";
import { frostBehind } from "./frost";
import { rightClickPastes } from "./paste";
import { linkMenu } from "./link-menu";
import { Stay } from "./stay";
import { lookPicker } from "./look-picker";

type State = Look & { agents: Agent[]; place: DockPlace | null };

const LOOK_MS = 1000;
/** How often to read the project's drawer. */
const DRAWER_MS = 1500;
/** How often to see what is on the screen. */
const SEE_MS = 250;
/** The user goes on typing within this, so searching can wait. */
const TYPING_MS = 200;
const SLOW_MS = 500;
/** How long a quick message says that it was sent. */
const SENT_MS = 900;
const SLIDE_MS = 230;
/** A long conversation may come in after the window is out, rather than hold it up. */
const WAIT_MS = 300;
/** How many groups to show at first, and to add each time. */
const PAGE = 60;
const NEAR_END_PX = 80;
/** With more unread messages than this, the chat offers to sum them up. */
const MANY_UNREAD = 10;
/** Long enough to stop a click that was on its way to whatever was there before. */
const GUARD_MS = 600;
/** The mouse can slip out for a moment without the chat going away. */
const LEAVE_MS = 350;
/** A chat smaller than this costs little to read again. */
const LARGE_TOKENS = 30_000;

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const [talk, work, note, thumbs] = [$("talk"), $<HTMLDetailsElement>("work"), $("note"), $("thumbs")];
const field = document.querySelector<HTMLTextAreaElement>("#write textarea")!;

let agents: Agent[] = [];
let session = "";
let version = 0;
let items: Item[] = [];
let shown = PAGE;
let writable: boolean | undefined;
let sent: { text: string; after: number }[] = [];
let draft: drafts.Draft = { text: "", pictures: [] };

const handlers: ChatHandlers = {
  openLink: (url) => { invoke("open_link", { url }); },
  findPlace: (text) => invoke("find_place", { session, text }),
  showPlace: (path) => { invoke("show_place", { path }).catch((error) => tell(String(error), true)); },
  picture: async (path) => {
    const url = URL.createObjectURL(new Blob([await invoke<ArrayBuffer>("chat_picture", { session, name: path })]));
    invoke("viewer_prepare").catch(console.error);
    return url;
  },
  enlarge: (name, from) => {
    isLeaving = false; // the picture lies between the mouse and the chat, and they come back from it
    invoke("chat_view_picture", { session, name, opening: popFrom(from, talk) }).catch(console.error);
  },
  step: (number) => invoke<Detail>("chat_step", { session, number }),
  speak: speakButton,
};
const inMessage = { openLink: handlers.openLink, loadPicture: handlers.picture, viewPicture: handlers.enlarge };

// ---- the agents ----

async function refresh(): Promise<void> {
  const state = await invoke<State>("dock_state");
  agents = state.agents;
  applyLook(state);
  applyPlace(state.place);
  document.body.classList.remove("corner"); // here they are in the strip at that side
  const bubbles = renderAgents(agents, Date.now(), (which) => {
    if (which === here()) return tuck(true);
    // From the page of its next chat, its bubble leads back to the last one.
    if (isHome(view) && homeOf(agents.find((a) => a.session === which)) === view) pick(which);
    else visit(which);
  }, icons);
  loadIcons(agents.map((a) => a.session), refresh);
  for (const b of bubbles) {
    b.title = b.getAttribute("aria-label")!;
    b.classList.toggle("picked", b.dataset.session === (isHome(view) ? agents.find((a) => homeOf(a) === view)?.session : session));
    b.addEventListener("contextmenu", () => bubbleMenu(b));
  }
  isUnfolded = !!state.unfolded;
  const places = spots(agents, isUnfolded, most());
  drawn = places.length;
  stacked = groups(agents).length;
  const isGrouped = stacked < agents.length;
  const tools = renderTools((which) => (which === view ? tuck(true) : goHome(which)), state.update,
    isGrouped ? { isOpen: isUnfolded, set: (value) => { invoke("set_setting", { key: "dock_unfolded", value }); } } : undefined);
  tools.querySelector(`[data-view="${view}"]`)?.classList.add("picked");
  const nav = $("agents");
  const fanned = fannedIn(nav);
  nav.replaceChildren(...renderStacks(places, bubbles, fanned, session), tools);
  document.body.style.setProperty("--count", String(places.length));
  settle();
  uncover(true);
  if (view === "new") projects.load();
}

let isUnfolded = false;
/** How many places the bubbles have now. */
let drawn = 0;
/** And with all projects stacked. */
let stacked = 0;
/** How far the middle of the dock would be from that of the window then. */
let dockAt = 0;
/** How far the middle of the bubbles is from it. */
let below = 0;
const isFlat = () => document.body.classList.contains("flat");
/** How far the strip of bubbles goes, from their middle. */
function stripRoom(): Reach {
  const half = (isFlat() ? innerWidth : innerHeight) / 2;
  return [-half - below, half - below];
}
const scaleOf = (name: string) => parseFloat(document.documentElement.style.getPropertyValue(name)) || 1;
/** How long a bubble is along the edge, and what else is in the strip. */
const bubblePx = () => pitch() * scaleOf("--bubble-scale");
const othersPx = () => (isFlat() ? 129 : 67) * scaleOf("--button-scale") + 12;
/** How many bubbles there is room for in it. */
const most = () => Math.floor(((isFlat() ? innerWidth : innerHeight) - othersPx()) / bubblePx());

/** Put the first bubble where the dock has it, as far as the window goes. */
function settle(): void {
  const HANDLE_PX = 18; // only the dock has one, at its end
  const spare = Math.max(0, ((isFlat() ? innerWidth : innerHeight) - othersPx() - drawn * bubblePx()) / 2);
  const wanted = dockAt + (drawn - stacked) * bubblePx() / 2 - HANDLE_PX * scaleOf("--button-scale") / 2;
  below = Math.max(-spare, Math.min(spare, wanted));
  document.body.style.setProperty("--below", `${below}px`);
}

/** The bubbles go before what is at the ends of their strip. */
function uncover(isNew = false): void {
  const [from, to] = layOut($("agents"), stripRoom(), isNew);
  const middle = (isFlat() ? innerWidth : innerHeight) / 2 + below;
  const { classList } = document.body;
  classList.remove("tight", "tighter");
  const isCovered = () => {
    return [$("meters"), $("media")].map((e) => e.getBoundingClientRect())
      .some((r) => r.width && middle + from < (isFlat() ? r.right : r.bottom) && middle + to > (isFlat() ? r.left : r.top));
  };
  for (const how of ["tight", "tighter"]) if (isCovered()) classList.add(how);
}
/** The strip got longer or shorter. */
function refill(): void {
  if (spots(agents, isUnfolded, most()).length !== drawn) return void refresh();
  settle();
  uncover();
}
window.addEventListener("resize", refill);
function point(at: Element | null): void {
  fanOut($("agents"), at, stripRoom());
  uncover();
}
$("agents").addEventListener("mouseover", (e) => {
  const at = (e.target as Element).closest(".agent");
  if (at) point(at);
});
$("agents").addEventListener("mouseleave", () => point(null));

/** Where the agent that stays is without a chat: `Home`. */
const homeOf = (a: Agent | undefined): Home | undefined => (a?.pc ? "pc" : a?.crew ? `crew:${a.crew.id}` : undefined);
/** The session that shows, or the home of an agent whose next chat hasn't begun. */
const here = () => (isHome(view) ? view : session);
const isPcHere = () => (isHome(view) ? view : homeOf(agents.find((a) => a.session === session))) === "pc";
/** What the drawer beside it belongs to. */
const drawerOf = () => (view === "new" && projects.folder ? `project:${projects.folder}` : here());
const keepDraft = () => { if (here()) drafts.set(here(), draft); };

/** The agents whose next chat the user was about to begin when they last had them open. */
const begun = new Set<string>(drafts.all().filter((which) => isHome(which as View)));

/** Go to the agent of `which`: to the message the user was writing for a new chat with it, unless this one has something for them. */
function visit(which: string): Promise<void> {
  const agent = agents.find((a) => a.session === which);
  const home = homeOf(agent);
  const unsent = home && (home === here() ? draft : drafts.get(home));
  const isBegun = !!home && begun.has(home) && !!unsent && (!!unsent.text.trim() || !!unsent.pictures.length);
  return isBegun && agent!.doing !== "asking" && !agent!.unread ? goHome(home) : pick(which);
}

/** Show the conversation of `which`; resolves once it is there. */
async function pick(which: string): Promise<void> {
  if (isHome(which)) return goHome(which); // it has no chat now
  begun.delete(homeOf(agents.find((a) => a.session === which)) ?? "");
  if (which === session) return look();
  keepDraft();
  session = which;
  setView("");
  [version, items, shown, writable, sent] = [0, [], PAGE, undefined, []];
  [live, last, asking, resumeFolder] = [undefined, undefined, "", undefined];
  $("controls").hidden = true;
  openSteps.clear();
  $("asking").replaceChildren();
  draft = drafts.get(session);
  field.value = draft.text;
  note.textContent = "";
  for (const part of [list, waiting, liveBlock, notes, talk]) part.replaceChildren();
  work.hidden = true;
  arrive();
  showDraft();
  refresh();
  drawer.look(session);
  invoke<Live | null>("omp_live", { session: which }).then((now) => {
    if (which !== session || !now) return;
    const last = now.notes.at(-1);
    notesFrom = last ? last.id - (now.working && last.failed ? 1 : 0) : 0; // older ones were about something else
    takeLive(now);
  });
  await look();
}

// ---- starting an agent, and the chats of before ----

let view: View | "" = "";
let pasts: Past[] = [];
const unfolded = new Set<string>();
const search = $<HTMLInputElement>("search");
$("settings").append(panel);

function setView(which: View | ""): void {
  view = which;
  closeSheet();
  $("home").hidden = !which || which === "settings";
  $("settings").hidden = which !== "settings";
  talk.hidden = !!which;
  $("guide").hidden = !!which;
  $("write").hidden = !!which && !isHome(which);
  if (!which) return;
  resumeFolder = undefined;
  $("restyle").hidden = !agentHere();
  for (const id of ["asking", "started", "ended", "terminal", "more", "cache", "asked", "fresh", "stale"]) $(id).hidden = true;
  work.hidden = true;
}

/** `folder`: of the project to show, or of none. */
async function goHome(which: View, folder = ""): Promise<void> {
  keepDraft();
  if (isHome(which)) begun.add(which);
  session = "";
  setView(which);
  refresh();
  drawer.look(here());
  $("name").classList.remove("tinted");
  const whose = agents.find((a) => homeOf(a) === which);
  $("name").textContent = isHome(which) ? (whose && name(whose)) ?? "My PC" : { new: "Projects", past: "Earlier chats", settings: "Settings" }[which];
  $("doing").textContent = isHome(which) ? "New chat" : { new: "Where your agents work", past: "", settings: "Mouse Alerts" }[which];
  $("doing").dataset.doing = "";
  if (which === "settings") return refreshSettings();
  $("home-note").textContent = "";
  search.hidden = which !== "past";
  search.value = "";
  hits = undefined;
  if (isHome(which)) {
    [live, last, items, sent, writable] = [undefined, undefined, [], [], true];
    drawLive();
    if (which === "pc") {
      const changed = pcModel;
      invoke<string>("pc_model").then((model) => {
        if (pcModel === changed) pcModel = model;
        if (view === "pc") drawModel();
      }).catch((error) => { if (view === "pc") tell(String(error), true); });
    }
    offer(NOTHING);
    tell("");
    draft = drafts.get(which);
    field.value = draft.text;
    field.disabled = false;
    field.placeholder = "Ask anything, or paste a picture…";
    showDraft();
    field.focus();
  }
  $("home-list").replaceChildren();
  if (which === "new") projects.show(folder).catch((error) => homeNote(String(error), true));
  else drawHome();
  if (!search.hidden) {
    search.focus();
    invoke("search_chats", { query: "" }).catch(() => {}); // so that the first search is quick
  }
  await loadPasts();
  if (view === which) drawHome();
}

async function loadPasts(): Promise<void> {
  pasts = await invoke<Past[]>("past_chats").catch(() => pasts);
}

function drawHome(): void {
  if (isHome(view)) {
    const mine = pasts.filter((p) => p.home === view);
    if (mine.length) renderPast($("home-list"), mine, "", unfolded, openPast);
    else $("home-list").replaceChildren();
    const title = $("home-list").querySelector("h2");
    if (title) title.textContent = "Earlier chats";
    const crew = agents.find((a) => homeOf(a) === view)?.crew;
    const intro = Object.assign(document.createElement("p"), { className: "intro",
      textContent: crew ? `${crew.job}\nA new chat begins with its job and its notes. ` : "Ask me anything: a question, a file you can't find, or what your other chats are doing. I ask before I change or run something." });
    if (crew) {
      const notes = Object.assign(document.createElement("button"), { type: "button", className: "in-text", textContent: "See its notes" });
      notes.addEventListener("click", () => { invoke("crew_notes", { id: crew.id }).catch((error) => homeNote(String(error), true)); });
      intro.append(notes);
    }
    return $("home-list").prepend(intro);
  }
  if (view === "past") renderPast($("home-list"), pasts, search.value, unfolded, openPast, hits);
  else projects.draw();
}

const projects = new Projects($("home-list"), {
  agents: () => agents,
  pasts: () => pasts,
  icon: (folder) => folderIcon(folder, () => { if (view === "new") projects.draw(); }),
  open(which) { invoke("dock_open", { session: which }).catch((error) => homeNote(String(error), true)); },
  openPast,
  title(title, about) {
    if (view !== "new") return;
    $("name").textContent = title;
    $("doing").textContent = about;
  },
  moved() { drawer.look(drawerOf()); },
  begin(saying, run) { start("", run, saying); },
  async choose() {
    isBusy = true; // the window to choose in takes the keyboard, which is not leaving
    return await invoke<string | null>("pick_folder").finally(() => { isBusy = false; });
  },
  note: homeNote,
  chat(folder, program) {
    start(folder, () => invoke<string>("start_agent", { folder, program, role: "" }), `Starting it in ${folderName(folder)}…`);
  },
});

/** For `not_logged_in` in `kinds.rs`: opens a terminal where the user logs in. */
function logInButton(text: string): HTMLElement[] {
  const name = /^(.{1,20}?) isn't logged in on this PC/.exec(text)?.[1];
  if (!name) return [];
  const button = Object.assign(document.createElement("button"), { type: "button", className: "ma-btn ma-btn-allow log-in", textContent: `Log in to ${name}` });
  button.addEventListener("click", () => { invoke("log_in", { name }).catch((error) => { button.replaceWith(String(error)); }); });
  return [button];
}

function homeNote(text: string, failed = false): void {
  $("home-note").replaceChildren(text, ...logInButton(text));
  $("home-note").classList.toggle("failed", failed);
}

/** The message to go to once its chat is here. */
let goal: { session: string; start: string } | undefined;

/** One that runs gets its bubble back. */
function openPast(past: Past, hit?: Hit): void {
  goal = hit;
  begun.delete(past.home ?? "");
  if (past.open) invoke("dock_open", { session: past.session }).catch((error) => { $("home-note").textContent = String(error); });
  else pick(past.session);
}

/** Start an agent, or go on with an old chat. `run` starts it and gives its session. */
async function start(folder: string, run: () => Promise<string>, saying = `Starting it in ${folderName(folder)}…`,
  note = (text: string, failed = false) => view ? homeNote(text, failed) : tell(text, failed)): Promise<void> {
  if (isBusy) return;
  isBusy = true;
  const from = here();
  note(saying);
  try {
    const started = await run();
    if (here() === from) note("");
    await refresh();
    if (here() !== from) return;
    if (started === session) {
      drafts.set(session, draft);
      session = ""; // it has more to show now
    }
    await pick(started);
    field.focus();
  } catch (error) {
    if (here() === from) note(String(error), true);
  } finally {
    isBusy = false;
  }
}

/** One without a terminal in `folder`, going on with `before` if there is one. */
const startOmp = (folder: string, before?: string) => start(folder, () => invoke<string>("omp_start", { folder, session: before ?? null }));

/** Where the words in the search field were said. */
let hits: ReadonlyMap<string, Hit> | undefined;
let searching: number | undefined;
search.addEventListener("input", () => {
  window.clearTimeout(searching);
  const query = search.value.trim();
  homeNote("");
  if (query.length < 2) hits = undefined;
  else searching = window.setTimeout(async () => {
    const slow = window.setTimeout(() => homeNote("Looking through all that was said…"), SLOW_MS);
    const found = await invoke<Hit[]>("search_chats", { query }).catch(() => undefined);
    window.clearTimeout(slow);
    if (view !== "past" || search.value.trim() !== query) return;
    homeNote(found ? "" : "The chats couldn't be searched. This only looked at their names.", !found);
    hits = found && new Map(found.map((hit) => [hit.session, hit]));
    drawHome();
  }, TYPING_MS);
  drawHome();
});

// ---- one that runs without a terminal ----

let live: Live | undefined;
let notesFrom = 0;
const liveBlock = document.createElement("div");
const notes = document.createElement("div");
const MOST_SAID = 8;
let pcModel: string | undefined;
let pcModelChanging = false;
let resumeFolder: string | undefined;
let resumingWithModel: string | undefined;

function drawModel(): void {
  $("controls").hidden = !live && view !== "pc" && !resumeFolder;
  $("model").textContent = view === "pc" ? (pcModel ? `Model: ${pcModel}` : pcModel === "" ? "Model: OMP default" : "Choose a model")
    : resumeFolder ? "Resume with a model" : live?.modelName || "Choose a model";
}

function takeLive(now: Live): void {
  const isMore = !live || live.done !== now.done || live.working !== now.working;
  live = now;
  drawLive();
  drawEmpty();
  if (isMore) look();
}

function drawLive(): void {
  const follow = isAtEnd();
  const said = items.slice(-MOST_SAID).filter((i) => i.who === "agent").map((i) => i.text);
  renderLive(liveBlock, live, said, inMessage);
  notes.replaceChildren(...(live?.notes ?? []).filter((n) => n.id > notesFrom).map(({ text, failed }) => {
    const notice = Object.assign(document.createElement("div"), { className: failed ? "notice failed" : "notice", textContent: text });
    notice.append(...logInButton(text));
    return notice;
  }));
  drawModel();
  const level = $<HTMLSelectElement>("level");
  level.hidden = !live?.levels.length;
  $("context").textContent = live?.context ? `${Math.round(live.context)}% full` : "";
  $("stop").hidden = !live?.working;
  if (live) {
    if (document.activeElement !== level) {
      const all = [...new Set([...(last?.agent === "omp" ? ["auto"] : []), ...live.levels, live.level])].filter(Boolean);
      level.replaceChildren(...all.map((l) => new Option(l === "auto" ? "Thinks: automatic" : `Thinks: ${l}`, l, false, l === live!.level)));
    }
  }
  if (follow) talk.scrollTop = talk.scrollHeight;
}

/** Do something with the agent; what goes wrong is told. */
async function ask<T>(what: string, args: Record<string, unknown> = {}): Promise<T | undefined> {
  try {
    return await invoke<T>("omp_do", { session, what, with: args });
  } catch (error) {
    tell(String(error), true);
  }
}

listen<Live>("ma://live", ({ payload }) => { if (payload.session === session) takeLive(payload); });
$("stop").addEventListener("click", async () => {
  type Queued = { text: string }[];
  const back = await ask<{ steering?: Queued; followUp?: Queued }>("abort_and_restore_queue");
  // What it hadn't read yet comes back to change.
  const texts = [...(back?.steering ?? []), ...(back?.followUp ?? [])].map((m) => m.text);
  if (!texts.length) return;
  sent = [];
  field.value = draft.text = [...texts, field.value].filter(Boolean).join("\n");
  showDraft();
  draw();
});
$("level").addEventListener("change", (e) => {
  ask("set_thinking_level", { level: (e.target as HTMLSelectElement).value });
  field.focus();
});
$("model").addEventListener("click", chooseModel);
$("resume-model").addEventListener("click", chooseModel);

async function chooseModel(): Promise<void> {
  const [from, active, folder, program] = [here(), live && !resumeFolder ? session : null, resumeFolder, last?.agent ?? "omp"];
  const pc = isPcHere() || last?.home === "pc";
  if ((!active && !folder && !pc) || pcModelChanging || sending || isBusy) return;
  const query = Object.assign(document.createElement("input"), { type: "search", placeholder: "Search models…", ariaLabel: "Search models" });
  const models = document.createElement("div");
  const status = Object.assign(document.createElement("p"), { role: "status", textContent: "Loading models…" });
  openSheet(pc ? "My PC model" : folder ? "Resume with a model" : "Model", query, models, status);
  query.focus();
  const stillOpen = () => !sheet.hidden && sheet.contains(models) && from === here();
  const resume = async (folder: string, model: string | null) => {
    if (isBusy || sending) return;
    resumingWithModel = from;
    models.inert = true;
    status.hidden = false;
    try {
      await start(folder, () => invoke<string>("omp_start", { folder, session: from, model }), "Resuming this chat…", (text) => {
        status.textContent = text;
      });
    } finally {
      resumingWithModel = undefined;
      models.inert = false;
    }
  };
  const pickPc = async (model: string) => {
    pcModelChanging = models.inert = true;
    status.hidden = false;
    status.textContent = active ? "Switching model…" : "Saving model…";
    try {
      await invoke("pc_set_model", { session: active, model });
      pcModel = model;
      if (view === "pc") drawModel();
      if (stillOpen()) {
        closeSheet();
        if (active || view === "pc") field.focus();
        else $("continue").focus();
      }
    } catch (error) {
      status.textContent = String(error);
    } finally {
      pcModelChanging = models.inert = false;
    }
  };
  try {
    const all = active
      ? (await invoke<{ rows?: Model[] }>("omp_do", { session: active, what: "get_model_picker", with: {} })).rows ?? []
      : await invoke<Model[]>("program_models", { program: pc ? "omp" : program });
    if (!stillOpen()) return;
    status.textContent = all.length || active ? "" : pc || program === "omp"
      ? "No models are available in OMP. Connect a provider in OMP, then try again."
      : "This program only lists models while it is running. Resume without sending a message, then choose a model.";
    status.hidden = !status.textContent;
    const usual = pc && !active
      ? Object.assign(document.createElement("button"), { type: "button", className: "past", textContent: "Use OMP default" })
      : folder && !all.length
        ? Object.assign(document.createElement("button"), { type: "button", className: "past", textContent: "Resume without sending" })
        : undefined;
    usual?.addEventListener("click", () => { if (pc) void pickPc(""); else if (folder) void resume(folder, null); });
    if (!active) for (const model of all) model.current = pc && `${model.provider}/${model.id}` === pcModel;
    const drawModels = () => {
      if (active || all.length) renderModels(models, all, query.value, (m) => {
        if (pc) return void pickPc(`${m.provider}/${m.id}`);
        if (folder) return void resume(folder, `${m.provider}/${m.id}`);
        closeSheet();
        ask("set_model", { provider: m.provider, modelId: m.id });
        field.focus();
      });
      else models.replaceChildren();
      if (usual && !query.value.trim()) models.prepend(usual);
    };
    query.addEventListener("input", drawModels);
    drawModels();
  } catch (error) {
    status.hidden = false;
    status.textContent = String(error);
  }
}

// ---- what else can be done with a session ----

const sheet = $("sheet");

function openSheet(title: string, ...content: HTMLElement[]): void {
  sheet.replaceChildren(Object.assign(document.createElement("h2"), { textContent: title }), ...content);
  sheet.hidden = false;
}
function closeSheet(): void {
  sheet.hidden = true;
  sheet.removeAttribute("style");
  delete sheet.dataset.of;
}
document.addEventListener("pointerdown", (e) => {
  // A second right-click on its bubble closes it by itself.
  const isItsBubble = e.button === 2 && !!sheet.dataset.of && (e.target as Element).closest<HTMLElement>(".agent")?.dataset.session === sheet.dataset.of;
  if (!isItsBubble && !sheet.contains(e.target as Node) && !$("restyle").contains(e.target as Node) && !$("more").contains(e.target as Node) && !$("cache").contains(e.target as Node)) closeSheet();
});

function choice(label: string, about: string, act: () => void, sure = ""): HTMLElement {
  const row = Object.assign(document.createElement("button"), { className: "past" });
  const title = Object.assign(document.createElement("span"), { className: "past-title", textContent: label });
  row.append(title, Object.assign(document.createElement("span"), { className: "past-about", textContent: about }));
  row.addEventListener("click", () => {
    if (sure && title.textContent !== sure) {
      title.textContent = sure;
      return;
    }
    closeSheet();
    act();
  });
  return row;
}

/** The agent whose chat or page is here. */
const agentHere = () => agents.find((a) => (isHome(view) ? homeOf(a) === view : a.session === session));

/** What right-clicking `bubble` offers, the same as when the chat is away: a quick message, its look, and to end it. */
function bubbleMenu(bubble: HTMLElement): void {
  const agent = agents.find((a) => a.session === bubble.dataset.session);
  const isOpen = sheet.dataset.of === agent?.session;
  closeSheet();
  if (!agent || isOpen) return;
  const which = agent.session;
  const isHere = agent === agentHere();
  const parts: HTMLElement[] = isHere ? [] : jot(which);
  parts.push(choice("Name, color and icon…", "", () => chooseLook(agent)),
    choice(agent.crew ? "Send it to rest" : "Remove bubble", agent.pc ? "the settings bring it back" : agent.crew ? "you find it on the page of its project" : "it goes on; you find it under earlier chats", async () => {
      await invoke("dock_hide", { session: which });
      if (isHere) tuck(true);
    }));
  if (!agent.resting) parts.push(choice("End session", "you find it under earlier chats", async () => {
    if (which === session) return void (await end() && homeOf(agent) && goHome(homeOf(agent)!));
    invoke("session_end", { session: which, forGood: true }).then(refresh, (error) => tell(String(error), true));
  }, agent.doing === "working" || agent.doing === "asking" ? "It is still busy. Sure?" : "Sure? End it"));
  openSheet(name(agent), ...parts);
  sheet.dataset.of = which;
  // Beside its bubble, as far as it fits.
  const [all, at, own] = [sheet.offsetParent!.getBoundingClientRect(), bubble.getBoundingClientRect(), sheet.getBoundingClientRect()];
  const within = (start: number, size: number, most: number) => `${Math.max(12, Math.min(start, most - size - 12))}px`;
  if (document.body.classList.contains("flat")) Object.assign(sheet.style, { right: "auto", left: within(at.left - all.left, own.width, all.width) });
  else {
    sheet.style.top = within(at.top - all.top, own.height, all.height);
    if (!document.body.classList.contains("right")) Object.assign(sheet.style, { right: "auto", left: `${at.right - all.left + 12}px` });
  }
  sheet.querySelector("textarea")?.focus();
}

/** A field for a message to `which`, whose chat isn't here. What isn't sent waits in that chat. */
function jot(which: string): HTMLElement[] {
  const about = Object.assign(document.createElement("div"), { className: "jotted" });
  about.setAttribute("role", "status");
  const say = (text: string, failed = false) => {
    about.textContent = text;
    about.classList.toggle("failed", failed);
  };
  const input = Object.assign(document.createElement("textarea"), { rows: 2, value: drafts.get(which).text, placeholder: "Quick message… Enter sends it" });
  input.setAttribute("aria-label", "Quick message");
  const keep = (text: string) => drafts.set(which, { ...drafts.get(which), text });
  input.addEventListener("input", () => { keep(input.value); say(""); });
  input.addEventListener("keydown", async (e) => {
    if (e.key !== "Enter" || e.shiftKey || e.isComposing) return;
    e.preventDefault();
    const text = input.value.trim();
    if (!text || input.readOnly) return;
    input.readOnly = true;
    say("Sending…");
    try {
      await invoke("chat_write", { session: which, text, pictures: [] });
      input.value = "";
      keep("");
      say("Sent");
      window.setTimeout(() => { if (sheet.contains(input) && !input.value) closeSheet(); }, SENT_MS);
    } catch (error) {
      say(`Not sent. ${error}`, true);
    } finally {
      input.readOnly = false;
    }
  });
  return [input, about];
}

$("more").addEventListener("click", () => {
  const agent = agents.find((a) => a.session === session);
  if (!sheet.hidden || !agent || !last) return closeSheet();
  const busy = agent.doing === "working" || agent.doing === "asking" ? "It is still busy. Sure?" : "";
  // One in a terminal can't hire, or be hired.
  const isClaude = last.agent === "claude" && !agent.background;
  const all = [
    choice(agent.crew ? "Send it to rest" : "Remove bubble", agent.pc ? "the settings bring it back" : agent.crew ? "you find it on the page of its project" : "it goes on; you find it under earlier chats", async () => {
      await invoke("dock_hide", { session });
      tuck(true);
    }, agent.crew ? busy : ""),
  ];
  if (!agent.pc && last.folder) all.unshift(choice("Project page", "its agents, chats and new ones", () => { goHome("new", last!.folder); }));
  if (!isClaude && !agent.pc) all.push(choice("Hire an agent…", "for something that needs its own", () => {
    field.value = draft.text = "Hire an agent that is in charge of ";
    showDraft();
    field.focus();
  }));
  if (!isClaude && !agent.pc && !agent.crew) all.push(choice("Make this a lasting agent…", "it gets a job, and stays when the chat ends", makeLasting));
  if (agent.crew && !agent.crew.leads) all.push(choice("Make it the lead", "it gets most of what you ask for; the one before writes it a handover", () => {
    invoke("crew_lead", { id: agent.crew!.id }).then(refresh, (error) => tell(String(error), true));
  }));
  if (agent.crew) all.push(choice("Its notes", "what it remembers; you can change it", () => { invoke("crew_notes", { id: agent.crew!.id }).catch((error) => tell(String(error), true)); }));
  if (!homeOf(agent)) all.push(choice("Start a fresh chat", "in the same folder", () => {
    const [folder, program] = [last!.folder!, last!.agent ?? "omp"];
    start(folder, () => invoke<string>("start_agent", { folder, program, role: "" }));
  }));
  if (agent.pc) all.push(choice("Its notes", "what it remembers; you can change it", () => { invoke("pc_notes").catch((error) => tell(String(error), true)); }));
  all.push(choice(agent.background ? "Restart" : "Move here, close the terminal", agent.background ? "same chat, started again" : "same chat, without a window", () => restart(false), busy));
  if (isClaude || (agent.background && !agent.pc && (last!.agent === "omp" || (last!.agent === "claude" && !agent.crew)))) all.push(choice(isClaude ? "Restart in a new terminal" : "Move to a terminal", "same chat", () => restart(true), busy));
  all.push(choice("End session", "you find it under earlier chats", async () => { if (await end() && homeOf(agent)) goHome(homeOf(agent)!); }, busy || "Sure? End it"));
  openSheet(name(agent), ...all);
});

function makeLasting(): void {
  const [which, folder] = [session, last?.folder];
  const agent = agents.find((a) => a.session === which);
  const fields = aboutForm({ name: agent?.name ?? "", icon: USUAL_ICON, job: "", program: last?.agent ?? "omp", model: live?.model ? `${live.provider}/${live.model}` : "", level: live?.level ?? "" }, 3);
  const form = Object.assign(document.createElement("form"), { className: "start-form" });
  const save = Object.assign(document.createElement("button"), { type: "submit", className: "start-save", textContent: "Make it lasting" });
  const buttons = Object.assign(document.createElement("div"), { className: "start-buttons" });
  buttons.append(save);
  form.append(...fields.parts, buttons);
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    save.disabled = true;
    try {
      await invoke("crew_hire", { asks: [{ folder, session: which, ...fields.get() }] });
      closeSheet();
      tell("");
    } catch (error) {
      tell(String(error), true);
    }
    save.disabled = false;
  });
  openSheet("Make this a lasting agent", form);
  fields.name.focus();
}

async function makeDrawer(): Promise<boolean> {
  if (isPcHere()) {
    return send(`Make a drawer for this chat: buttons beside it for things on my whole PC. ${await invoke<string>("drawer_guide")} says how; the file goes in your own folder. `
      + "Ask me first what I'd like in it, with a few ideas.");
  }
  return send(`Make a drawer for this project: buttons and controls beside this chat that I can use. Read ${await invoke<string>("drawer_guide")} for how, and check there that the project's icon is in the right place. `
    + "Look at what there is to launch, open or adjust here, put the few most useful things in, and tell me what they do.");
}

/** `forGood`: its next chat, if it is one that stays, begins without this one. */
async function end(forGood = true): Promise<boolean> {
  tell(forGood && agentHere()?.crew ? "Its notes are being saved, then it ends…" : "Ending it…");
  try {
    await invoke("session_end", { session, forGood });
    tell("");
    live = undefined;
    drawLive();
    await refresh();
    await look();
    return true;
  } catch (error) {
    tell(String(error), true);
    return false;
  }
}

async function restart(inTerminal: boolean): Promise<void> {
  const [which, folder] = [session, last?.folder];
  if (!folder || !await end(false) || session !== which) return;
  if (inTerminal) openInTerminal();
  else await startOmp(folder, which);
}

function openInTerminal(): void {
  invoke("open_in_terminal", { session, folder: last?.folder ?? "", agent: last?.agent ?? "omp" })
    .catch((error) => tell(String(error), true));
}

$("restyle").innerHTML = PEN;
$("restyle").addEventListener("click", () => {
  const agent = agentHere();
  if (!sheet.hidden || !agent) return closeSheet();
  chooseLook(agent);
});

function chooseLook(agent: Agent): void {
  const picker = lookPicker(agent, (error) => tell(error, true));
  const { crew } = agent;
  const parts: HTMLElement[] = [];
  const failed = (error: unknown) => tell(String(error), true);
  if (crew || !agent.pc) {
    const save = (icon: string) => crew ? invoke("crew_icon", { id: crew.id, icon }) : invoke("set_chat_badge", { session: agent.session, badge: icon });
    parts.push(heading("Badge: the small icon in the corner of this bubble only"), badgePicker(badge(agent), (icon) => { save(icon).catch(failed); }));
    if (agent.badge) parts.push(choice("Without a badge of its own", "back to the letters", () => { save("").catch(failed); }));
  }
  if (!agent.resting) parts.push(choice(agent.pc ? "Its picture…" : "Picture of the project…", agent.pc ? "" : "the large one, the same on all its bubbles", () => projectPicture(agent)));
  openSheet(agent === agentHere() ? "Name, color and icon" : name(agent), picker, ...parts);
  picker.querySelector("input")!.focus();
}

const heading = (textContent: string) => Object.assign(document.createElement("h3"), { textContent });

/** What all bubbles of the project of `agent` have on them. Nothing changes before the user has seen it on them. */
function projectPicture(agent: Agent): void {
  const [which, mine] = [agent.session, agents.filter((a) => (agent.pc ? a.pc : !a.pc && a.project === agent.project))];
  const all = agent.pc ? "" : mine.length === 1 ? "its bubble" : `all ${mine.length} bubbles`;
  const preview = Object.assign(document.createElement("div"), { className: "preview" });
  /** What is chosen, as it is saved, and how it looks. */
  let next: { icon: string; look: Icon } | undefined;
  const draw = () => {
    preview.replaceChildren(...renderAgents(mine, Date.now(), () => {}, new Map(mine.map((a) => [a.session, next?.look ?? icons.get(a.session) ?? {}]))));
    for (const b of preview.querySelectorAll("button")) b.tabIndex = -1;
    use.disabled = !next;
  };
  const choose = (icon: string, look: Icon) => {
    next = { icon, look };
    draw();
  };
  const save = (icon: string) => invoke<string>("set_agent_icon", { session: which, icon });
  const button = (textContent: string, act: () => void) => {
    const b = Object.assign(document.createElement("button"), { type: "button", textContent });
    b.addEventListener("click", act);
    return b;
  };
  const use = button(agent.pc ? "Use it" : `Use it for ${all}`, async () => {
    try {
      const before = await save(next!.icon);
      closeSheet();
      tell(agent.pc ? "Its picture changed." : `The picture of ${agent.project} changed on ${all}.`);
      const undo = button("Undo", () => { save(before).then(() => tell(""), (error) => tell(String(error), true)); });
      undo.className = "undo";
      note.append(undo);
    } catch (error) {
      tell(String(error), true);
    }
  });
  const file = Object.assign(document.createElement("input"), { type: "file", accept: "image/*", hidden: true });
  file.addEventListener("cancel", () => { isBusy = false; });
  file.addEventListener("change", async () => {
    isBusy = false;
    try {
      const { bytes } = await readPicture(file.files![0]);
      const icon = await invoke<string>("save_icon", bytes);
      choose(icon, { url: URL.createObjectURL(new Blob([bytes])) });
    } catch {
      tell("That isn't a picture this can use.", true);
    }
  });
  const buttons = Object.assign(document.createElement("div"), { className: "sheet-buttons" });
  buttons.append(use, button("Cancel", closeSheet));
  const more = Object.assign(document.createElement("div"), { className: "sheet-buttons plain" });
  more.append(button("Choose a picture…", () => {
    isBusy = true;
    file.click();
  }), button(agent.pc ? "Its usual one" : "The project's own icon", async () => {
    choose("", await invoke<Icon | null>("own_icon", { session: which }).catch(() => null) ?? {});
  }));
  const about = Object.assign(document.createElement("p"), { textContent: agent.pc ? "" : `This changes ${all} of ${agent.project}. For a badge on one bubble, use the pencil beside its name.` });
  openSheet(agent.pc ? "Its picture" : `Picture of ${agent.project}`, ...(agent.pc ? [] : [about]), preview, more, badgePicker(icons.get(which)?.emoji, (icon) => choose(icon, { emoji: icon })), file, buttons);
  draw();
}

$("continue").addEventListener("click", () => {
  if (last?.folder && resumingWithModel !== session && !(last.home === "pc" && pcModelChanging)) startOmp(last.folder, session);
});
$("in-terminal").addEventListener("click", openInTerminal);
$("stale").querySelector("button")!.addEventListener("click", () => {
  if (last?.home) nextChat(last.home);
  else if (last?.folder) startOmp(last.folder);
});
$("fresh").addEventListener("click", () => { if (last?.home) nextChat(last.home); });

/** Go on to a new chat with the agent of `home`. */
function nextChat(home: Home): void {
  goHome(home);
  if (home !== "pc") saveNotes(home);
}

/** The agents that are writing down what their next chat has to know. */
const noting = new Set<string>();
const NOTING = "Its notes are being saved, so the new chat knows what this one did. You can type already.";

async function saveNotes(home: Home): Promise<void> {
  if (noting.has(home)) return;
  noting.add(home);
  const say = (text: string, failed = false) => { if (view === home) homeNote(text, failed); };
  const slow = window.setTimeout(() => say(NOTING), SLOW_MS); // most of the time there is nothing to save
  try {
    const saved = await invoke<boolean>("save_notes", { session: home });
    say(saved ? "Its notes are saved." : "");
  } catch (error) {
    say(`Its notes couldn't be saved. ${error}`, true);
  } finally {
    window.clearTimeout(slow);
    noting.delete(home);
  }
}

// ---- the conversation ----

const isAtEnd = () => talk.scrollHeight - talk.scrollTop - talk.clientHeight < NEAR_END_PX;

function draw(): void {
  const follow = isAtEnd();
  const all = groupsOf(items);
  const start = all.findIndex((group) => group[0] === line);
  if (start >= 0) shown = Math.max(shown, all.length - start);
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
  drawLive();
  drawEmpty();
  if (follow) talk.scrollTop = talk.scrollHeight;
}

/** Nothing was said yet: tell whether that is up to the user. */
function drawEmpty(): void {
  const agent = agents.find((a) => a.session === session);
  empty.hidden = !agent || !version || items.length > 0 || sent.length > 0 || !!live?.text;
  empty.textContent = agent?.pc ? "Ask me anything: a question, a file you can't find, or what your other chats are doing. I ask before I change or run something." : live?.working ? "It is having a look around, and will say hello." : "It is ready. Write below what you want to do.";
}

// ---- what the user hasn't seen ----

let isArriving = false;
let isAway = false;
let news = new Set<Item>();
/** Where the news begins, for as long as the chat is out: a line above it says so. */
let line: Item | undefined;
/** The first of many unread messages. It stays while the user reads some of them. */
let missed: Item | undefined;
/** Seen here; the app may not know it yet. */
const seen = new WeakSet<Item>();
const looks = new WeakMap<Element, { start: number; end: number }>();
const said = () => [...list.children] as Shown[];

/** The chat came out, or shows another agent: begin at what is new. */
function arrive(): void {
  [isArriving, line, missed, news] = [true, undefined, undefined, new Set()];
}

function showNews(): void {
  for (const message of said()) {
    const first = message.group![0];
    message.classList.toggle("unread", news.has(first));
    message.classList.toggle("first-new", first === line);
  }
  guide();
}

const goTo = (message: Element) => {
  talk.scrollTop += message.getBoundingClientRect().top - talk.getBoundingClientRect().top - 12;
  followed = isAtEnd();
};

/** How much is unread, and the way to it when it is out of sight. The number is all of it: scrolling doesn't change it, reading does. */
function guide(): void {
  const view = talk.getBoundingClientRect();
  const tops = said().filter((m) => m.classList.contains("unread")).map((m) => m.getBoundingClientRect().top);
  $("up").hidden = !tops.some((top) => top < view.top - 4);
  $("seen").hidden = !news.size;
  $("seen").textContent = `${news.size} unread · Mark all read`;
  if (!news.size || (missed && !items.includes(missed))) missed = undefined;
  if (news.size > MANY_UNREAD) missed ??= items.find((item) => news.has(item));
  // A message would take the place of an answer to what it asks.
  $("catch-up").hidden = !missed || !writable || !!asking || agents.find((a) => a.session === session)?.doing === "asking";
  $("down").hidden = isAtEnd();
  $("down").textContent = tops.some((top) => top >= view.bottom) ? "↓ Unread" : "↓ Latest";
}

function markSeen(which: Item[]): void {
  if (!which.length) return;
  for (const item of which) {
    seen.add(item);
    news.delete(item);
  }
  invoke("chat_seen", { session, version, places: which.map((item) => items.indexOf(item)) }).catch(console.error);
  showNews();
}

$("up").addEventListener("click", () => { goTo(said().find((m) => m.classList.contains("unread"))!); });
$("down").addEventListener("click", () => { talk.scrollTop = talk.scrollHeight; });
$("seen").addEventListener("click", () => markSeen([...news]));
$("catch-up").addEventListener("click", async () => {
  if (!missed) return;
  const [from, isWorking] = [session, agents.find((a) => a.session === session)?.doing === "working"];
  if (await send(catchUp(items, missed, isWorking, new Date()), []) && from === session) markSeen([...news]);
});
window.setInterval(() => {
  if (!news.size || isAway || !document.body.classList.contains("popped")) return;
  const view = talk.getBoundingClientRect();
  markSeen(said().filter((m) => news.has(m.group![0]) && isRead(m, view, SEE_MS, looks)).map((m) => m.group![0]));
}, SEE_MS);

/** What the mouse rests on is read, as in the dock; not what only passes under it while scrolling. */
const DWELL_MS = 250;
const DWELL_SCROLLED_MS = 900;
let dwelling: number | undefined;
function dwell(ms: number): void {
  window.clearTimeout(dwelling);
  if (!news.size) return;
  dwelling = window.setTimeout(() => {
    const message = list.querySelector<Shown>(":scope > .unread:hover");
    if (message && !isAway) markSeen([message.group![0]]);
  }, ms);
}

const list = document.createElement("div");
list.addEventListener("mousemove", (e) => { if (e.movementX || e.movementY) dwell(DWELL_MS); }); // the browser sends one without a move after scrolling
const waiting = document.createElement("div");
const empty = Object.assign(document.createElement("div"), { className: "empty", hidden: true });
const earlier = Object.assign(document.createElement("button"), { className: "earlier", textContent: "Show earlier messages", hidden: true });
earlier.addEventListener("click", () => {
  const fromEnd = talk.scrollHeight - talk.scrollTop;
  shown += PAGE;
  draw();
  talk.scrollTop = talk.scrollHeight - fromEnd;
});
// Pictures come in later, and push the end away from under someone who is reading there.
let followed = true;
talk.addEventListener("scroll", () => {
  followed = isAtEnd();
  guide();
  dwell(DWELL_SCROLLED_MS);
});
const following = new ResizeObserver(() => { if (followed) talk.scrollTop = talk.scrollHeight; });
following.observe(list);
following.observe(talk);

let looking = false;
async function look(): Promise<void> {
  if (!session || looking || !isOut) return;
  looking = true;
  const from = session;
  const now = await invoke<News>("chat_read", { session, since: version }).catch(() => undefined);
  looking = false;
  if (from !== session) return look();
  if (!talk.contains(list)) talk.replaceChildren(earlier, empty, list, liveBlock, waiting, notes);
  if (!now) return tell("This conversation can't be read any more.", true);
  const first = !version;
  const isChanged = now.version !== version;
  if (isChanged) {
    items = merge(now.all ? [] : items, now);
    version = now.version;
  }
  isAway = now.away;
  news = new Set(now.unread.map((at) => items[at]).filter((item) => !seen.has(item)));
  const begins = isArriving ? items.find((item) => news.has(item)) : undefined;
  line ??= begins;
  if (isChanged || begins) draw();
  if (first) talk.scrollTop = talk.scrollHeight;
  about(now);
  showNews();
  isArriving = false;
  const start = begins && said().find((m) => m.group![0] === begins);
  if (start && start.getBoundingClientRect().top < talk.getBoundingClientRect().top) goTo(start);
  if (goal?.session === session) goToGoal(goal.start);
}

/** Show the message that was searched for. */
function goToGoal(start: string): void {
  goal = undefined;
  const item = items.filter((i) => i.who !== "step" && i.text.startsWith(start)).at(-1);
  if (!item) return;
  const all = groupsOf(items);
  shown = Math.max(shown, all.length - all.findIndex((group) => group.includes(item)));
  draw();
  const message = said().find((m) => m.group!.includes(item));
  if (!message) return;
  goTo(message);
  message.classList.add("goal");
}

let last: News | undefined;
/** The alerts that are up to answer. */
let asking = "";

function about(news: News): void {
  last = news;
  const agent = agents.find((a) => a.session === session);
  const past = pasts.find((p) => p.session === session);
  if (!agent && !past && !pasts.length) loadPasts(); // for its title
  $("name").textContent = agent ? name(agent) : past ? `${folderName(past.cwd)} · ${titleOf(past)}` : folderName(news.folder ?? "");
  $("name").classList.toggle("tinted", agent?.tint != null);
  if (agent?.tint != null) $("name").style.setProperty("--tint-hue", String(agent.tint));
  $("doing").textContent = agent ? `${agent.crew?.leads ? "Leads · " : ""}${doingNow(agent, news.work, Date.now())}` : "Not running";
  $("doing").dataset.doing = agent?.doing ?? "";
  $("terminal").hidden = !agent || !!news.background;
  $("more").hidden = !agent;
  $("restyle").hidden = !agent;
  $("fresh").hidden = !news.home || !items.length;
  $("ended").hidden = !!agent;
  const wasResumable = !!resumeFolder;
  resumeFolder = !agent || agent.asleep ? news.folder : undefined;
  $("resume-model").hidden = !resumeFolder;
  $("in-terminal").hidden = news.home === "pc" || (news.agent !== "omp" && news.agent !== "claude");
  $("write").hidden = !agent;
  if (resumeFolder && live) {
    live = undefined;
    drawLive();
  } else if (wasResumable !== !!resumeFolder) drawModel();
  aboutCache(news, agent);
  drawAsked(news.asked ?? undefined);
  const questions = news.asks ?? [];
  const now = questions.map((a) => `${a.alert}${a.inTerminal ?? ""}`).join();
  if (now !== asking) {
    asking = now;
    $("asking").replaceChildren(...questions.map((a) => renderAsk(a, async (decision, answers) => {
      await invoke("chat_answer", { alert: a.alert, decision, answers });
      window.setTimeout(look, SEE_MS);
    }, inMessage)));
  }
  $("asking").hidden = !questions.length;
  drawStarted();
  drawWork();
  if (writable !== news.writable) {
    writable = news.writable;
    field.disabled = !writable;
    field.placeholder = writable ? "Write to this agent, or paste a picture…"
      : agent ? "To write to this agent from here, restart its session once" : "";
  }
  offer(sent.length ? NOTHING : replies(agent, items, news, isDropped(session)));
}

// ---- the chat that the agent for the PC started ----

let started: { session: string; project: string } | undefined;
function drawStarted(): void {
  const bar = $("started");
  bar.hidden = !agents.some((a) => a.session === started?.session) || !agents.some((a) => a.session === session && a.pc);
  bar.querySelector("span")!.textContent = `${started?.project} has a new chat.`;
}
listen<typeof started>("ma://opened", async ({ payload }) => {
  started = payload;
  await refresh();
  drawStarted();
});
$("started").querySelector("button")!.addEventListener("click", async () => {
  const { session: which } = started!;
  started = undefined;
  drawStarted();
  await refresh();
  await pick(which);
});

// ---- what the user asked for in the project ----

let drawnAsked = "";
function drawAsked(asked: News["asked"]): void {
  $("asked").hidden = !asked?.items.length;
  const stamp = asked ? session + JSON.stringify([asked, agents.map((a) => a.session)]) : "";
  if (stamp === drawnAsked) return;
  drawnAsked = stamp;
  if (!asked) return;
  $("asked").querySelector("summary span")!.textContent = askedLine(asked);
  $("asked").querySelector(".asked-list")!.replaceChildren(...renderAsked(asked, agents, pick, (error) => {
    if (error) tell(String(error), true);
    look();
  }));
}

let drawnWork = "";
function drawWork(): void {
  const g = agents.some((a) => a.session === session) ? last?.work : undefined;
  const state = workStamp(session, g) + work.open;
  if (state === drawnWork) return;
  drawnWork = state;
  const bar = g ? renderWorkBar(g) : [];
  work.hidden = !bar.length;
  work.querySelector("summary")!.replaceChildren(...bar);
  const body = work.querySelector(".work")!;
  const at = body.scrollTop;
  body.replaceChildren(...(g && work.open ? renderWorkPanel(g, Date.now(), openedIn(session, drawWork)) : []));
  body.scrollTop = at;
}
work.addEventListener("toggle", drawWork);

/** How long the AI still remembers this chat, and a way out once it doesn't. */
function aboutCache({ cache, agent: kind }: News, agent: Agent | undefined): void {
  const left = cacheLeft(cache, Date.now());
  const size = `${Math.round((cache?.tokens ?? 0) / 1000)}k tokens`;
  const isGone = left?.level === "full" && agent?.doing !== "working";
  $("cache").hidden = !left;
  if (left) {
    $("cache").textContent = `${cache?.warm?.on ? "♥ " : ""}Cache ${left.text}`;
    $("cache").dataset.level = left.level;
    $("cache").title = isGone ? `Your next message has this whole chat read again: ${size}`
      : `Until then the AI remembers this chat (${size}). After that, your next message has all of it read again, at full price. Click to keep it warm.`;
  }
  if (!sheet.hidden && warmth.isConnected) drawWarmth();
  $("stale").hidden = !isGone || (cache?.tokens ?? 0) < LARGE_TOKENS || !agent;
  $("stale").querySelector("span")!.textContent = `The cache ran out: your next message has ${size} read again, at full price.`;
  $("stale").querySelector("button")!.hidden = kind !== "omp";
}

/** What the sheet of the cache says. It changes while that is open. */
const warmth = document.createElement("div");
warmth.className = "warmth";

function drawWarmth(): void {
  const [which, cache, left] = [session, last?.cache, cacheLeft(last?.cache, Date.now())];
  if (!cache || !left) return closeSheet();
  const { warm } = cache;
  const isGone = left.level === "full";
  const size = `${Math.round(cache.tokens / 1000)}k tokens`;
  const words = (text: string, className = "") => Object.assign(document.createElement("p"), { textContent: text, className });
  const act = async (what: string, args: Record<string, unknown> = {}) => {
    try {
      await invoke(what, { session: which, ...args });
    } catch (error) {
      tell(String(error), true);
    }
    await look();
  };
  const about = words(isGone ? `It ran out, so your next message has the whole chat read again (${size}). After that you can keep it warm.`
    : `The AI still remembers this chat for ${left.text}. After that, your next message has all of it read again (${size}), at full price.`);
  if (!warm?.can) {
    const how = last?.agent === "claude" && !live ? "Restart Claude Code in this chat once to be able to keep it warm." : "Restart this chat once (in the … menu, or in its terminal) to be able to keep it warm.";
    return void warmth.replaceChildren(about, words(how));
  }
  const now = Object.assign(document.createElement("button"), { type: "button", className: "warm-now", textContent: warm.busy ? "Warming it up…" : "Warm it up now", disabled: isGone || warm.busy });
  now.addEventListener("click", () => {
    now.disabled = true;
    act("warm_now");
  });
  const box = Object.assign(document.createElement("input"), { type: "checkbox", checked: warm.on });
  box.addEventListener("change", () => { act("keep_warm", { on: box.checked }); });
  const keep = document.createElement("label");
  keep.append(box, "Keep warm");
  const long = warm.for >= 5400 ? `${Math.round(warm.for / 3600)} hours` : `${Math.round(warm.for / 60)} minutes`;
  const how = warm.on && warm.rests ? "Paused, because you haven't written here for long. It goes on with your next message."
    : `Warms it up by itself, shortly before it runs out. After about ${long} without a message from you it pauses.`;
  warmth.replaceChildren(about, now, keep, words(how, "small"), words("It asks the AI a tiny question on the side, which uses a little of your plan. You won't see it in the chat.", "small"),
    ...(warm.error ? [words(`The last time it didn't work: ${warm.error}`, "failed")] : []));
}

$("cache").addEventListener("click", () => {
  if (!sheet.hidden) return closeSheet();
  openSheet("Cache", warmth);
  drawWarmth();
});

const NOTHING: Replies = { answers: [], guess: "", open: [] };
const questions = new OpenQuestions({
  send: (given) => send(answerTo(given), []),
  drop(open) {
    drop(session, open.at);
    offer(replies(agents.find((a) => a.session === session), items, last!, isDropped(session)));
  },
});
let offered = "";
let guess = "";
/** The chat whose open questions the user has in front of them. */
let answering = "";
function offer(now: Replies): void {
  const key = JSON.stringify([now, answering === session]);
  if (key === offered) return;
  offered = key;
  guess = now.guess;
  const follow = isAtEnd();
  const isList = answering === session && now.open.length > 0;
  if (!now.open.length) answering = "";
  drawOpen(now, isList);
  const all = isList ? [] : [...now.answers, ...(guess ? [guess] : [])];
  // One that isn't for what was said last has to say what it is for. The guess always is.
  const buttons = quickAnswers(all, (text) => { send(now.to && text !== guess ? answerTo([{ open: now.to, answer: text }]) : text); });
  if (guess) buttons[all.length - 1].classList.add("ma-guess");
  $("answers").replaceChildren(...buttons);
  $("answers").inert = true;
  window.setTimeout(() => { $("answers").inert = false; }, GUARD_MS);
  if (follow) talk.scrollTop = talk.scrollHeight;
}

/** What is open: a line above the answers, or all of it to answer at once. */
function drawOpen(now: Replies, isList: boolean): void {
  const toggle = (open: boolean) => {
    answering = open ? session : "";
    offer(now);
  };
  const others = now.open.length;
  const button = Object.assign(document.createElement("button"), { type: "button", className: "ma-quick", textContent: isList ? "Close" : others === 1 ? "Answer" : "Answer them" });
  button.addEventListener("click", () => toggle(!isList));
  const line = now.to && !isList ? now.to.question : others === 1 ? now.open[0]?.question : `${others} questions`;
  $("still").replaceChildren(...(others ? [line, " ", button] : []));
  const at = document.activeElement instanceof HTMLTextAreaElement && $("open").contains(document.activeElement) ? document.activeElement : null;
  const [label, start] = [at?.getAttribute("aria-label"), at?.selectionStart ?? 0];
  $("open").hidden = !isList;
  $("open").replaceChildren(...(isList ? [questions.render(now.open)] : []));
  // More came in while they were writing.
  const same = label && [...$("open").querySelectorAll("textarea")].find((t) => t.getAttribute("aria-label") === label);
  if (same) {
    same.focus();
    same.setSelectionRange(start, start);
  }
}

// ---- writing ----

function tell(text: string, failed = false): void {
  note.replaceChildren(text, ...logInButton(text));
  note.classList.toggle("failed", failed);
}

drafts.onChange((which) => {
  if (which !== here()) return;
  draft = drafts.get(which);
  field.value = draft.text;
  showDraft();
});

/** Show the pictures, and make the field as high as what is in it. Whatever changed the draft calls this, so it is kept here too. */
function showDraft(): void {
  keepDraft();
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
  const [to, which] = [draft, here()];
  for (const file of files) {
    try {
      const { bytes, thumb } = await readPicture(file);
      to.pictures.push({ path: await invoke<string>("save_picture", bytes), thumb });
    } catch {
      tell("Only pictures can be attached.", true);
    }
  }
  if (to !== draft) return drafts.set(which, to); // the user went to another chat meanwhile
  showDraft();
}

let sending = false;
/** Send what is in the field, or `quick` instead, with the pictures. False if it wasn't sent. */
async function send(quick?: string, pictures = draft.pictures): Promise<boolean> {
  const [text, from] = [quick ?? field.value.trim(), here()];
  const isNew = isHome(from);
  if (!from) {
    homeNote("Open a chat of this project first, to have something to ask.", true);
    return false;
  }
  let to = from;
  if (sending || resumingWithModel === from || (pcModelChanging && (isPcHere() || last?.home === "pc")) || !writable || (!text && !pictures.length)) return false;
  sending = true;
  const after = isNew ? 0 : items.length; // the agent can have it before we hear that it was sent
  if (isNew) isBusy = true;
  tell(!isNew ? "Sending…" : noting.has(from) ? "It starts once its notes are saved…" : "Starting a new chat…");
  /** The page of the chat that has just begun, unless the user went somewhere else. */
  const enter = async () => {
    if (to === from || here() !== from) return;
    await refresh();
    drafts.set(to, draft);
    await pick(to);
    drafts.remove(from);
  };
  try {
    if (isNew) to = await invoke<string>(from === "pc" ? "pc_start" : "crew_start", { session: from });
    await invoke("chat_write", { session: to, text, pictures: pictures.map((p) => p.path) });
    const kept = quick === undefined ? "" : field.value; // half-written text stays
    drafts.remove(from);
    await enter();
    drafts.remove(to);
    if (to === session) {
      draft = { text: kept, pictures: draft.pictures.filter((p) => !pictures.includes(p)) };
      field.value = kept;
      offer(NOTHING);
      notesFrom = live?.notes.at(-1)?.id ?? 0;
      if (text && !(live && text.startsWith("/"))) sent.push({ text, after });
      tell("");
      showDraft();
      draw();
      talk.scrollTop = talk.scrollHeight;
      leaveWithMouse();
    }
    return true;
  } catch (error) {
    await enter();
    tell(`Not sent. ${error}`, true);
    return false;
  } finally {
    sending = false;
    if (isNew) isBusy = false;
  }
}

field.after(micButton(field, tell), pictureButton("attach", () => { isBusy = true; }, (files) => { // the microphone first, for it takes some keys from the rest
  isBusy = false;
  attach(files);
  field.focus();
}));
const commands = commandMenu($("commands"), field, () => live?.commands ?? [], () => {
  draft.text = field.value;
  showDraft();
});
field.addEventListener("input", () => {
  isLeaving = false;
  draft.text = field.value;
  showDraft();
  commands.update();
});
field.addEventListener("keydown", (e) => {
  if (commands.key(e)) {
    e.preventDefault();
    return e.stopPropagation(); // Escape only closes the list
  }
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

document.addEventListener("keydown", (e) => {
  if (e.key !== "Escape") return;
  if (sheet.hidden) tuck(true);
  else closeSheet();
});
$("terminal").addEventListener("click", () => {
  invoke("dock_terminal", { session }).catch(() => tell("Its terminal tab is in the background. Open it there.", true));
});
document.addEventListener("contextmenu", (e) => {
  if (!getSelection()?.toString() && !(e.target as Element).closest("textarea, input")) e.preventDefault();
});

rightClickPastes();
linkMenu(handlers.openLink!, handlers.showPlace!);

const drawer = projectDrawer($("drawer"), $("drawer-tab"), {
  send,
  make: makeDrawer,
  about() {
    const agent = agents.find((a) => a.session === session);
    return isPcHere() ? "pc" : isHome(view) || agent ? "project" : null;
  },
  write(text) {
    field.value = draft.text = text;
    showDraft();
    field.focus();
  },
  async room(px) {
    room = px;
    level(await invoke<number>("chat_drawer", { room: px }));
    makeRoom(); // when the window didn't change
  },
  picture: handlers.picture,
  enlarge: (path, from) => handlers.enlarge!(path, from),
});
let room = 0;
const makeRoom = () => document.body.style.setProperty("--d", `${room}px`);
window.addEventListener("resize", makeRoom); // at once with the window, so that the chat keeps its width

// ---- out of the dock and back ----

let isOut = false;
let isPinned = false;
/** A window to choose something in is open, or an agent is starting. */
let isBusy = false;
let tucking: number | undefined;

// Something was sent: the chat goes away, but not from under the mouse.
let isLeaving = false;
let isMouseIn = false;
let leaving: number | undefined;
function leaveWithMouse(): void {
  if (isPinned) return;
  if (isMouseIn) isLeaving = true;
  else tuck(true);
}
document.addEventListener("mousemove", () => {
  isMouseIn = true;
  window.clearTimeout(leaving);
});
document.documentElement.addEventListener("mouseleave", () => {
  isMouseIn = false;
  if (isLeaving) leaving = window.setTimeout(() => { if (isLeaving && !isPinned && !isBusy) tuck(true); }, LEAVE_MS);
});

const frost = frostBehind(() => [document.querySelector("main")!, ...(document.body.classList.contains("drawn") ? [$("drawer")] : [])]);
new MutationObserver(() => frost.fit()).observe(document.body, { attributes: true, attributeFilter: ["class"] });

/** The bubbles stay where the dock had them; the chat slides out from behind them. */
async function pop(): Promise<void> {
  window.clearTimeout(tucking);
  isOut = true;
  isLeaving = false;
  arrive();
  showMedia();
  showUsage();
  showLoad();
  document.body.classList.add("out", "instant");
  const { session: which, view: home } = await invoke<Place>("chat_session");
  await Promise.race([home ? goHome(home) : visit(which), new Promise((done) => window.setTimeout(done, WAIT_MS))]);
  level(await invoke<number>("chat_pop"));
  (view === "past" ? search : field).focus();
  // A hidden window has drawn nothing yet: start from a frame that is on the screen.
  requestAnimationFrame(() => requestAnimationFrame(() => {
    document.body.classList.toggle("popped", isOut);
    if (isOut) frost.show(130);
  }));
}

/** Keep the bubbles where the dock is: its middle, with all projects stacked, is `by` below that of the window. */
function level(by: number): void {
  dockAt = by;
  refill();
}

for (const edge of document.querySelectorAll<HTMLElement>(".edge")) {
  const [side, end] = [edge.classList.contains("side"), Number(edge.dataset.end ?? 0)];
  let held = { x: 0, y: 0 };
  let isHeld = false;
  edge.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    edge.setPointerCapture(e.pointerId); // now: the first move can already be off this narrow strip
    isHeld = true;
    const [flat, low, right] = ["flat", "bottom", "right"].map((c) => document.body.classList.contains(c));
    const [fromLeft, fromTop] = [end < 0 ? e.clientX : innerWidth - e.clientX, end < 0 ? e.clientY : innerHeight - e.clientY];
    held = flat ? { x: low ? e.clientY : innerHeight - e.clientY, y: fromLeft }
      : { x: right ? e.clientX : innerWidth - e.clientX, y: fromTop };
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
  isOut = isLeaving = false;
  stopListening();
  closeSheet();
  frost.hide();
  document.body.classList.remove("popped", "out", "instant");
  tucking = window.setTimeout(() => { invoke("chat_tuck", { refocus }); }, SLIDE_MS);
}

$("tuck").addEventListener("click", () => tuck(true));
$("pin").addEventListener("click", () => {
  isPinned = !isPinned;
  $("pin").setAttribute("aria-pressed", String(isPinned));
});
type Place = { session: string; view: View | "" };
const stay = new Stay();
let isTakingBack = false;
document.addEventListener("pointerdown", (e) => stay.pressed(e.target, performance.now()), true);
document.addEventListener("keydown", (e) => stay.key(e.key, performance.now()), true);
listen<boolean>("ma://chat-away", async ({ payload: byUser }) => {
  if (isBusy || !isOut || isTakingBack) return;
  if (stay.isTaken(byUser, performance.now())) {
    isTakingBack = true;
    const isBack = await invoke<boolean>("chat_take_back").finally(() => { isTakingBack = false; });
    if (!isBack) isLeaving = true; // it stays, until the mouse leaves it
  } else if (!isPinned) tuck(false);
});
listen<number>("ma://level", ({ payload }) => level(payload));
listen("ma://chat-tuck", () => tuck(true));
listen("ma://chat", pop);
onIconChange(refresh);
listen("ma://dock", refresh).then(refresh).then(async () => {
  const place = await invoke<Place>("chat_session");
  if (place.session || place.view) pop(); // clicked before this page was there
});
window.setInterval(look, LOOK_MS);
window.setInterval(() => { if (isOut) drawer.look(drawerOf()); }, DRAWER_MS);
const showMedia = mediaButton($<HTMLButtonElement>("media"));
const showUsage = usageMeter($<HTMLButtonElement>("usage"), $("limits"));
const showLoad = loadMeter($<HTMLButtonElement>("load"), $("loads"), () => isOut);
window.setInterval(() => {
  if (!isOut) return;
  showMedia();
  showUsage();
}, LOOK_MS);
