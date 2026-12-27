import { beforeAll, describe, expect, it, vi } from "vitest";
import { catchUp, groups, merge, renderGroup, replies, show, unread, when, type Item } from "./chat-ui";
import type { Agent } from "./dock-ui";

const item = (who: Item["who"], text: string, more: Partial<Item> = {}): Item =>
  ({ who, text, at: "2026-01-01T10:00:00Z", pictures: [], failed: false, ...more });
const on = { picture: vi.fn(async () => "blob:x"), enlarge: vi.fn(), openLink: vi.fn() };

beforeAll(() => {
  vi.stubGlobal("IntersectionObserver", class {
    constructor(private seen: (e: { isIntersecting: boolean }[]) => void) {}
    observe() { queueMicrotask(() => this.seen([{ isIntersecting: true }])); }
    disconnect() {}
  });
});

describe("a conversation that grows", () => {
  it("keeps what did not change and takes in the rest", () => {
    const old = [item("user", "a"), item("step", "b")];
    const now = merge(old, { items: [null, item("step", "b", { failed: true }), item("agent", "c")] });
    expect(now[0]).toBe(old[0]);
    expect(now.map((i) => [i.text, i.failed])).toEqual([["a", false], ["b", true], ["c", false]]);
    expect(merge(now, { items: [null] })).toEqual([old[0]]);
  });

  it("only redraws what changed, and leaves an opened list open", () => {
    const target = document.createElement("div");
    const [ask, one] = [item("user", "go"), item("step", "one", { at: "2" })];
    show(target, groups([ask, one]), on);
    const [first, steps] = target.children;
    steps.querySelector("details")!.open = true;
    show(target, groups([ask, one, item("step", "two"), item("agent", "done")]), on);
    expect(target.children[0]).toBe(first);
    expect(target.children[1].querySelector("details")!.open).toBe(true);
    expect(target.querySelector("summary")!.textContent).toBe("2 steps, last: two");
    expect(target.children.length).toBe(3);
    show(target, groups([item("agent", "earlier"), ask]), on);
    expect(target.children[1]).toBe(first);
    expect([...target.children].map((c) => c.className)).toEqual(["agent-said", "you"]);
  });
});

describe("a message sent from here", () => {
  it("shows as waiting until the agent has read it", () => {
    const items = [item("user", "ok"), item("agent", "hm"), item("user", "ok")];
    const sent = [{ text: "ok", after: 1 }, { text: "ok", after: 1 }, { text: "more", after: 1 }];
    expect(unread(sent, items).map((s) => s.text)).toEqual(["ok", "more"]);
    expect(unread(sent, items.slice(0, 2))).toEqual(sent);
  });
});

describe("catching up", () => {
  const now = new Date("2026-01-01T12:00:00Z");
  const items = [item("user", "go"), item("step", "x", { at: "2026-01-01T11:00:00Z" }), item("agent", "Found\n the spot"), item("step", "y"), item("agent", "Done")];

  it("tells since when, how many and where it begins", () => {
    const text = catchUp(items, items[2], false, now);
    expect(text).toContain(`since ${when(items[0].at, now)}, 2 messages ago. The first one I missed starts with: "Found the spot"`);
    expect(text).not.toContain("go on");
    expect(catchUp(items, items[2], true, now)).toContain("go on with your work");
  });

  it("works for a chat the user never saw, and quotes only the start", () => {
    const long = [item("agent", "word ".repeat(100))];
    expect(catchUp(long, long[0], false, now)).toMatch(/ 1 messages ago.*word…"/);
  });
});

describe("one-click replies", () => {
  const agent = (doing: Agent["doing"]): Agent => ({ session: "s", project: "p", title: "", doing, since: 0, seen: true, unread: 0 });
  const news = { version: 1, all: false, writable: true, work: { todos: [], agents: [], agents_done: 0 }, quickReplies: ["ok"], quickDefault: true, guess: "publish it", unread: [], away: false };
  const asked = [item("user", "go"), item("agent", "Built. What next?\n\n1. Publish it now\n2. Wait a day")];

  it("offers what the box offers, also after it was closed", () => {
    expect(replies(agent("done"), asked, news)).toEqual({ answers: ["1. Publish it now", "2. Wait a day"], guess: "publish it", open: [] });
    expect(replies(agent("done"), asked, { ...news, guess: "2. Wait a day" }).guess).toBe("");
  });

  it("keeps a question open while the agent goes on by itself, until the user answers", () => {
    const answers = ["1. Publish it now", "2. Wait a day"];
    const still = { answers, guess: "", to: expect.objectContaining({ question: "What next?", answers }) };
    const on = [...asked, item("step", "Reading"), item("agent", "Is it the cache? The helper is back.")];
    expect(replies(agent("working"), on, news)).toMatchObject(still);
    expect(replies(agent("done"), [...on, item("agent", "The helper is done.")], { ...news, guess: null })).toMatchObject(still);
    expect(replies(agent("working"), [...on, item("user", "Are you there?", { by: "Shop" })], news)).toMatchObject(still); // that is another agent
    expect(replies(agent("working"), [...on, item("user", "2"), item("agent", "Waiting.")], news).answers).toEqual([]);
  });

  it("offers nothing when it isn't the user's turn, or can't be sent", () => {
    const none = { answers: [], guess: "", open: [] };
    expect(replies(agent("working"), [item("user", "go"), item("agent", "Is it the cache?")], news)).toEqual(none);
    expect(replies(agent("asking"), asked, news)).toEqual(none);
    expect(replies(undefined, asked, news)).toEqual(none);
    expect(replies(agent("done"), [...asked, item("user", "wait")], news)).toEqual(none);
    expect(replies(agent("done"), asked, { ...news, writable: false })).toEqual(none);
    expect(replies(agent("done"), asked, { ...news, quickReplies: null })).toEqual(none);
  });
});

describe("renderGroup", () => {
  it("shows text as text, whoever wrote it", () => {
    const evil = "<img src=x onerror=alert(1)><b>hi</b>";
    for (const who of ["user", "agent", "step"] as const) {
      const e = renderGroup([item(who, evil)], { ...on, picture: vi.fn(async () => { throw new Error("no"); }) });
      expect(e.querySelector("img, b")).toBeNull();
      expect(e.textContent).toContain("hi");
    }
  });

  it("shows what another agent wrote as from that one, not from the user", () => {
    const e = renderGroup([item("user", "Is **it** done?", { by: "Shop" })], on);
    expect([e.className, e.querySelector(".by")!.textContent, e.querySelector("strong")!.textContent]).toEqual(["from-agent", "From Shop", "it"]);
  });

  it("shows the pictures of all steps, and enlarges the one clicked", async () => {
    const e = renderGroup([item("step", "a", { pictures: ["1:0"] }), item("step", "b", { pictures: ["2:0", "2:1"], failed: true })], on);
    document.body.append(e);
    await new Promise((r) => setTimeout(r));
    expect(on.picture.mock.calls.map((c) => (c as unknown[])[0])).toEqual(["1:0", "2:0", "2:1"]);
    expect(e.querySelectorAll(".failed").length).toBe(1);
    e.querySelector<HTMLElement>(".picture")!.click();
    expect(on.enlarge).toHaveBeenCalledWith("1:0", expect.any(HTMLImageElement));
  });
});
