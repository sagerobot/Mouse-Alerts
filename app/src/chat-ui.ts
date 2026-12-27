import type { Ask } from "./ask";
import type { Asked } from "./asked";
import { hue, type Agent, type Cache, type Glimpse, type Home } from "./dock-ui";
import { answersFor, gist, outcome } from "./gist";
import { showMarkdown, withLinks, type MessageHandlers } from "./markdown";
import { diffLines } from "./question";

/** One thing in a conversation: `Item` in `transcript`. */
export type Item = {
  who: "user" | "agent" | "step";
  at: string;
  text: string;
  pictures: string[];
  failed: boolean;
  /** To ask for what a step did exactly. */
  number?: number;
  /** The agent that sent it, when it is a message to this one. */
  by?: string | null;
};

/** What a step did: `Detail` in `transcript`. */
export type Detail = { input: string; output: string | null; diff: string | null };

/** What `chat_read` answers. */
export type News = {
  version: number;
  /** Everything is here, not only what changed. */
  all: boolean;
  /** `null` where nothing changed. */
  items: (Item | null)[];
  work: Glimpse;
  /** The agent takes messages. */
  writable: boolean;
  /** The user's own quick replies to what it said last; null when they turned those off. */
  quickReplies: string[] | null;
  /** They are the general ones: no phrase of the user's is in it. */
  quickDefault: boolean;
  /** What the agent expects the user to say. */
  guess?: string | null;
  /** The places in the conversation of what the user hasn't seen. */
  unread: number[];
  /** Nobody has touched the PC for a while. */
  away: boolean;
  /** What it asks the user. */
  asks?: Ask[];
  /** What they asked for in the project, for the one that leads. */
  asked?: Asked | null;
  /** It runs without a terminal. */
  background?: boolean;
  agent?: "omp" | "antigravity" | "claude" | "codex" | "opencode";
  folder?: string;
  /** It is with an agent that stays: `pc`, or `crew:` and its id. */
  home?: Home | null;
  cache?: Cache | null;
};

export type ChatHandlers = Pick<MessageHandlers, "openLink" | "findPlace" | "showPlace"> & {
  /** Get a picture as a URL to show. */
  picture: (name: string) => Promise<string>;
  /** Show a picture large, starting from the element it is shown in. */
  enlarge: (name: string, from: HTMLElement) => void;
  /** Get what step `number` did. */
  step?: (number: number) => Promise<Detail>;
  /** A button to have what an agent said read out. */
  speak?: (said: HTMLElement) => HTMLElement;
};

/** How much of a message is quoted, to find it by. */
const MOST_QUOTED = 80;

/** The conversation with `news` in it. Unchanged items stay the same objects. */
export function merge(items: Item[], news: Pick<News, "items">): Item[] {
  return news.items.map((item, i) => item ?? items[i]).filter(Boolean);
}

/** What goes together on the page: a message, or all that was done between two. */
export function groups(items: Item[]): Item[][] {
  const out: Item[][] = [];
  for (const item of items) {
    const last = out.at(-1);
    if (item.who === "step" && last?.[0].who === "step") last.push(item);
    else out.push([item]);
  }
  return out;
}

/** Something the agent asked and the user hasn't answered. */
export type Open = {
  question: string;
  /** What it offers to answer; empty when that has to be written. */
  answers: string[];
  /** When it was asked. */
  at: string;
  /** How many messages came after it. */
  since: number;
};

/** `answers` are for what the agent said last, or for the question `to` when that is an older one. `open`: all that is open,
 *  first to last, when there is more than what was said last. */
export type Replies = { answers: string[]; guess: string; open: Open[]; to?: Open };

/** So many are kept: who has more waiting won't answer the first ones anymore. */
const MOST_OPEN = 8;
const MOST_ASKED = 200;

/** What a message asks for, read once. `isSure`: it is meant for the user, wherever it is. */
type Asks = { answers: string[]; question: string; isSure: boolean };
const asked = new WeakMap<Item, Asks>();
function asks(item: Item): Asks {
  let found = asked.get(item);
  if (!found) {
    const { answers, asks, question } = gist(item.text);
    // Halfway through its work, an agent may wonder "Is it the cache?" without asking anyone.
    const isSure = answers.length > 0 || asks === "go-ahead";
    const isLast = !!question && /\?[\s*_)"”]*$/.test(item.text);
    found = {
      answers: isSure || asks ? answersFor(item.text, [], true) : [], isSure,
      question: isSure || isLast ? short(question ?? outcome(item.text) ?? "") : "",
    };
    asked.set(item, found);
  }
  return found;
}
const short = (question: string) => (question.length > MOST_ASKED ? `${question.slice(0, MOST_ASKED).trimEnd()}…` : question).replace(/"/g, "'");

const ONE = "About your question from ";
const SEVERAL = "My answers to your open questions:";
/** Whether {@link answerTo} made `text`. Questions it doesn't name stay open. */
const isAnswer = (text: string) => text.startsWith(ONE) || text.startsWith(SEVERAL);

export const REMIND = "I don't remember what this is about. Remind me in a few plain words, say what you suggest and why, and ask me again.";

/** The user's answers to questions that aren't the last thing the agent said: it has to know which ones they are for. */
export function answerTo(given: { open: Open; answer: string }[], now = new Date()): string {
  if (given.length === 1) {
    const [{ open: { question, at, since }, answer }] = given;
    return `${ONE}${when(at, now)}${since ? ` (${since} ${since === 1 ? "message" : "messages"} ago)` : ""}: "${question}"\n\n${answer}`;
  }
  return [SEVERAL, ...given.map(({ open, answer }, i) => `${i + 1}. "${open.question}" (${when(open.at, now)})\n${answer}`)].join("\n\n");
}

/** The open questions in `items`, first to last. What the user writes answers all before it, unless it says which. */
export function openQuestions(items: Item[], isWorking: boolean, isDropped: (at: string) => boolean = () => false): Open[] {
  const open: Open[] = [];
  let answered = "";
  let since = 0;
  for (let i = items.length - 1; i >= 0 && open.length < MOST_OPEN; i--) {
    const item = items[i];
    if (item.who === "step") continue;
    if (item.who === "user" && !item.by) {
      if (!isAnswer(item.text)) break;
      answered += item.text;
    } else if (item.who === "agent") {
      const { answers, question, isSure } = asks(item);
      // One that goes on to do something was only thinking.
      const isEnd = items[i + 1] ? items[i + 1].who !== "step" : !isWorking;
      const isKnown = answered.includes(`"${question}"`) || open.some((o) => o.question === question);
      if (question && (isSure || isEnd) && !isKnown && !isDropped(item.at)) open.unshift({ question, answers, at: item.at, since });
    }
    since++;
  }
  return open;
}

/**
 * One-click replies, as in the box, until the user has answered. An agent that asked something often goes
 * on by itself, when a helper or a job reports back: the question is still open then.
 */
export function replies(agent: Agent | undefined, items: Item[], news: Omit<News, "items">, isDropped?: (at: string) => boolean): Replies {
  if (!agent || agent.doing === "asking" || !news.writable || !news.quickReplies) return { answers: [], guess: "", open: [] };
  const last = items.at(-1);
  const isTurn = agent.doing !== "working" && last?.who === "agent";
  const answers = isTurn ? answersFor(last.text, news.quickReplies, news.quickDefault) : [];
  const guess = isTurn && news.guess && !answers.includes(news.guess) ? news.guess : "";
  const open = openQuestions(items, agent.doing === "working", isDropped);
  const isLast = isTurn && (open.at(-1)?.since === 0 || !!gist(last.text).question);
  if (!open.length || isLast && open.length === 1 && open[0].since === 0) return { answers, guess, open: [] };
  if (isLast) return { answers, guess, open };
  return open.length === 1 ? { answers: open[0].answers, guess, open, to: open[0] } : { answers: [], guess, open };
}

/** Messages the user sent from here that the agent has not read yet: drop those now in `items`. */
export function unread(sent: { text: string; after: number }[], items: Item[]): typeof sent {
  const taken = new Set<number>();
  return sent.filter(({ text, after }) => {
    const at = items.findIndex((item, i) => i >= after && !taken.has(i) && item.who === "user" && item.text.includes(text));
    if (at >= 0) taken.add(at);
    return at < 0;
  });
}

/** What asks the agent to sum up what the user missed, which begins with `from`. */
export function catchUp(items: Item[], from: Item, isWorking: boolean, now: Date): string {
  const at = items.indexOf(from);
  const before = items.slice(0, at).reverse().find((item) => item.who !== "step");
  const count = items.slice(at).filter((item) => item.who === "agent").length;
  const words = from.text.replace(/\s+/g, " ").trim();
  const start = words.length > MOST_QUOTED ? `${words.slice(0, MOST_QUOTED).trimEnd()}…` : words;
  return `I've been away since ${when((before ?? from).at, now)}, ${count} messages ago.${start && ` The first one I missed starts with: "${start}"`}\n\n`
    + "Catch me up in a few short lines: what happened since then, what is done, and what you need from me."
    + (isWorking ? " Then go on with your work." : "");
}

function element(tag: string, className: string, ...children: (Node | string)[]): HTMLElement {
  const e = document.createElement(tag);
  e.className = className;
  e.append(...children);
  return e;
}

export function when(at: string, now: Date): string {
  const date = new Date(at);
  if (Number.isNaN(date.getTime())) return "";
  const time = date.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  return date.toDateString() === now.toDateString() ? time : `${date.toLocaleDateString([], { month: "short", day: "numeric" })}, ${time}`;
}

function pictures(names: string[], on: ChatHandlers): HTMLElement {
  return element("div", "pictures", ...names.map((name) => {
    const img = document.createElement("img");
    img.alt = "";
    const button = element("button", "picture", img);
    button.title = "See it bigger";
    // Only fetched once it comes near the screen: a long chat can hold hundreds.
    const seen = new IntersectionObserver((entries) => {
      if (!entries.some((e) => e.isIntersecting)) return;
      seen.disconnect();
      on.picture(name).then((url) => { img.src = url; }, () => button.replaceWith(element("span", "missing", "[picture is gone]")));
    }, { rootMargin: "600px" });
    seen.observe(button);
    button.addEventListener("click", () => { if (img.src) on.enlarge(name, img); });
    return button;
  }));
}

/** The steps the user has open, which stay open when more come in. */
export const openSteps = new Set<number>();

function detail({ input, output, diff }: Detail, on: ChatHandlers): HTMLElement[] {
  if (diff) return [diffLines(diff)];
  return [
    ...(input ? [element("pre", "", ...withLinks(input, on))] : []),
    ...(output ? [element("pre", "output", ...withLinks(output, on))] : []),
  ];
}

/** A step, which opens to show what it did. */
function stepLine(item: Item, on: ChatHandlers): HTMLElement {
  const { number } = item;
  if (number === undefined || !on.step) return element("li", "", item.text);
  const what = document.createElement("details");
  const body = element("div", "detail");
  what.append(element("summary", "", item.text), body);
  what.addEventListener("toggle", () => {
    if (!what.open) return void openSteps.delete(number);
    openSteps.add(number);
    on.step!(number).then((found) => body.replaceChildren(...detail(found, on)), () => body.replaceChildren("There is nothing more to see."));
  });
  what.open = openSteps.has(number);
  return element("li", "", what);
}

/** A group of items as it shows. What agents write is never parsed as HTML. */
export function renderGroup(group: Item[], on: ChatHandlers, now = new Date()): HTMLElement {
  const [first] = group;
  const all = group.flatMap((i) => i.pictures);
  const shots = all.length ? [pictures(all, on)] : [];
  if (first.who === "step") {
    const count = group.length === 1 ? "" : `${group.length} steps, last: `;
    const list = document.createElement("details");
    list.append(element("summary", "", `${count}${group.at(-1)!.text}`), element("ol", "", ...group.map((s) => {
      const line = stepLine(s, on);
      line.classList.toggle("failed", s.failed);
      if (s.failed) line.title = "This didn't work";
      return line;
    })));
    return element("div", "steps", list, ...shots);
  }
  const time = element("time", "", when(first.at, now));
  if (first.who === "user" && !first.by) {
    return element("div", "you", ...shots, ...(first.text ? [element("div", "bubble", ...withLinks(first.text, on))] : []), time);
  }
  const said = element("div", "ma-md");
  showMarkdown(said, first.text, {
    openLink: on.openLink, findPlace: on.findPlace, showPlace: on.showPlace, loadPicture: on.picture, viewPicture: on.enlarge,
  });
  if (on.speak) time.append(on.speak(said));
  if (!first.by) return element("div", "agent-said", said, time);
  const by = element("div", "by", `From ${first.by}`);
  by.style.setProperty("--hue", String(hue(first.by)));
  return element("div", "from-agent", by, said, time);
}

/** What `show` made, with the items in it. */
export type Shown = HTMLElement & { group?: Item[] };

/** Put `groups` in `target`, reusing what is there already so that open lists, selections and pictures
 *  stay as they are. */
export function show(target: HTMLElement, list: Item[][], on: ChatHandlers): void {
  let at = target.firstElementChild as Shown | null;
  for (const group of list) {
    const same = at?.group?.length === group.length && group.every((item, i) => at!.group![i] === item);
    if (same) {
      at = at!.nextElementSibling as typeof at;
      continue;
    }
    const fresh: Shown = renderGroup(group, on);
    fresh.group = group;
    if (at && at.group?.[0].at === group[0].at && at.group[0].who === group[0].who) { // it grew
      if (at.querySelector("details")?.open) fresh.querySelector("details")!.open = true;
      const next = at.nextElementSibling as typeof at;
      at.replaceWith(fresh);
      at = next;
    } else {
      target.insertBefore(fresh, at);
    }
  }
  while (at) {
    const next = at.nextElementSibling as typeof at;
    at.remove();
    at = next;
  }
}

const READ_MS = 700;
const READ_CHAR_MS = 6;
const READ_MOST_MS = 2500;

/**
 * Whether the user had the time to see `message`: both its first and its last line were in `view` for
 * long enough, together or one after the other. Call it every `passed` ms.
 */
export function isRead(message: Shown, view: DOMRect, passed: number, kept: WeakMap<Element, { start: number; end: number }>): boolean {
  const { top, bottom } = message.getBoundingClientRect();
  const been = kept.get(message) ?? { start: 0, end: 0 };
  if (top >= view.top - 4 && top < view.bottom) been.start += passed;
  if (bottom <= view.bottom + 4 && bottom > view.top) been.end += passed;
  kept.set(message, been);
  const needed = Math.min(READ_MOST_MS, READ_MS + (message.group?.[0].text.length ?? 0) * READ_CHAR_MS);
  return Math.min(been.start, been.end) >= needed;
}
