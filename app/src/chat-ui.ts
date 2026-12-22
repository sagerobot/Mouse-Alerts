import type { Agent, Glimpse } from "./dock-ui";
import { answersFor } from "./gist";
import { showMarkdown, type MessageHandlers } from "./markdown";

/** One thing in a conversation: `Item` in `transcript`. */
export type Item = {
  who: "user" | "agent" | "step";
  at: string;
  text: string;
  pictures: string[];
  failed: boolean;
};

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
};

export type ChatHandlers = Pick<MessageHandlers, "openLink"> & {
  /** Get a picture as a URL to show. */
  picture: (name: string) => Promise<string>;
  /** Show a picture large. */
  enlarge: (url: string) => void;
};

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

/** One-click replies, as in the box, while it is the user's turn. */
export function replies(agent: Agent | undefined, items: Item[], news: Omit<News, "items">): { answers: string[]; guess: string } {
  const last = items.at(-1);
  if (!agent || agent.doing === "working" || agent.doing === "asking" || !news.writable || !news.quickReplies || last?.who !== "agent") {
    return { answers: [], guess: "" };
  }
  const answers = answersFor(last.text, news.quickReplies, news.quickDefault);
  return { answers, guess: news.guess && !answers.includes(news.guess) ? news.guess : "" };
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
    button.addEventListener("click", () => { if (img.src) on.enlarge(img.src); });
    return button;
  }));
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
      const line = element("li", s.failed ? "failed" : "", s.text);
      if (s.failed) line.title = "This didn't work";
      return line;
    })));
    return element("div", "steps", list, ...shots);
  }
  const time = element("time", "", when(first.at, now));
  if (first.who === "user") {
    return element("div", "you", ...shots, ...(first.text ? [element("div", "bubble", first.text)] : []), time);
  }
  const said = element("div", "ma-md");
  showMarkdown(said, first.text, {
    openLink: on.openLink, loadPicture: on.picture, viewPicture: (path) => { on.picture(path).then(on.enlarge, () => {}); },
  });
  return element("div", "agent-said", said, time);
}

/** Put `groups` in `target`, reusing what is there already so that open lists, selections and pictures
 *  stay as they are. */
export function show(target: HTMLElement, list: Item[][], on: ChatHandlers): void {
  let at = target.firstElementChild as (HTMLElement & { group?: Item[] }) | null;
  for (const group of list) {
    const same = at?.group?.length === group.length && group.every((item, i) => at!.group![i] === item);
    if (same) {
      at = at!.nextElementSibling as typeof at;
      continue;
    }
    const fresh: HTMLElement & { group?: Item[] } = renderGroup(group, on);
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
