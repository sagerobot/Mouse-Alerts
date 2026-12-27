import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { renderAsk, type Ask } from "./ask";
import { askedLine, renderAsked, type Entry } from "./asked";
import { commandsFor, renderLive, type Live } from "./controls";
import { cacheLeft } from "./dock-ui";
import * as drafts from "./drafts";
import { byFolder, renderPast, type Hit, type Past } from "./home";
import { recentFolders } from "./projects";
import { quickAnswers } from "./question";
import { tightest, until, type Limit } from "./usage";

const invoke = vi.hoisted(() => vi.fn(async (what: string, _args?: unknown): Promise<unknown> => what !== "program_models" ? { programs: { omp: "ready", codex: "ready" } } : [
  { provider: "anthropic", id: "opus-5", name: "Opus 5", levels: ["low", "high"] }, { provider: "openai", id: "sol", name: "Sol", levels: ["low"] },
]));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { vi.useRealTimers(); });

const ask = (more: Partial<Ask>): Ask =>
  ({ alert: 1, kind: "approval", tool: "bash", summary: "", detail: "rm -rf x", questions: [], dangerous: false, reasons: [], forSession: "", ...more });

describe("answering in the chat", () => {
  const buttons = (card: HTMLElement) => [...card.querySelectorAll<HTMLButtonElement>(".ask-buttons button")];

  it("a dangerous command can't be approved at once, and is answered only once", async () => {
    const answer = vi.fn(async () => {});
    const card = renderAsk(ask({ dangerous: true, reasons: ["deletes files"], forSession: "rm" }), answer, {});
    expect(card.inert).toBe(true);
    const [once, always, deny] = buttons(card);
    expect([once.disabled, always.disabled, deny.disabled]).toEqual([true, true, false]);
    vi.advanceTimersByTime(1300);
    expect(card.inert).toBe(false);
    always.click();
    once.click();
    deny.click();
    expect(answer.mock.calls).toEqual([["allow", ["session"]]]);
  });

  it("lets the user try again when the answer didn't arrive", async () => {
    const card = renderAsk(ask({}), async () => { throw "That was already answered."; }, {});
    buttons(card)[1].click();
    await vi.waitFor(() => expect(card.querySelector(".ma-reply-failed")?.textContent).toBe("That was already answered."));
    expect(buttons(card).some((b) => b.disabled)).toBe(false);
  });

  it("sends what was ticked, and never runs what an agent wrote", () => {
    const answer = vi.fn(async () => {});
    const options = ["A", "B", "<img src=x onerror=alert(1)>"].map((label) => ({ label, description: "" }));
    const card = renderAsk(ask({ kind: "question", questions: [{ question: "Which?", options, multi_select: true, selected: [0], value: "", pictures: ["data:image/svg+xml;base64,AA=="] }] }), answer, {});
    expect(card.querySelectorAll("img").length).toBe(1);
    card.querySelectorAll<HTMLElement>(".ma-option")[1].click();
    buttons(card)[0].click();
    expect(answer.mock.calls).toEqual([["allow", ["A, B"]]]);
  });
});

describe("a suggested team", () => {
  const agent = (name: string, leads = false) => ({ name, icon: "🤖", job: `${name} things`, program: "", model: "", level: "", leads });
  const card = (hire: Ask["hire"]) => {
    const answer = vi.fn(async (_decision: string, _answers: string[]) => {});
    const all = renderAsk(ask({ kind: "question", hire }), answer, {});
    document.body.replaceChildren(all); // a checkbox only says that it changed when it is in a page
    return { all, answer, yes: all.querySelector<HTMLButtonElement>(".ask-buttons button")! };
  };

  it("hires those the user kept, and one of them leads", () => {
    const { all, answer, yes } = card({ ...agent(""), why: "", team: [agent("Zone", true), agent("Shop"), agent("Snow")] });
    expect(yes.textContent).toBe("Hire all 3");
    all.querySelectorAll<HTMLElement>(".lead-chip")[2].click();
    all.querySelectorAll<HTMLInputElement>(".hire-who > input")[1].click();
    expect(yes.textContent).toBe("Hire 2");
    yes.click();
    expect(JSON.parse(answer.mock.calls[0][1][1]).map((a: { at: number; name: string; leads: boolean }) => [a.at, a.name, a.leads])).toEqual([[0, "Zone", false], [2, "Snow", true]]);
  });

  it("answers an older add-on the way it knows", () => {
    const { answer, yes } = card({ ...agent("Shop"), why: "" });
    yes.click();
    expect(answer.mock.calls).toEqual([["allow", ["hire", "🤖", "Shop", "Shop things", "omp"]]]);
  });
});

describe("what the user asked for", () => {
  const entry = (id: number, state: Entry["state"], more: Partial<Entry> = {}): Entry => ({ id, state, text: `<b>${id}</b>`, who: "", note: "", ...more });
  it("says who has it, and lets the user tick it off", () => {
    const asked = { project: "Game", items: [entry(1, "doing", { who: "BugFixer", note: "half" }), entry(2, "asks"), entry(3, "done")] };
    const shop = { session: "s", project: "Game", title: "", doing: "done" as const, since: 0, seen: true, unread: 0, crew: { id: "c", name: "Bug fixer", icon: "", job: "" } };
    const open = vi.fn();
    const rows = renderAsked(asked, [shop], open, () => {});
    expect(askedLine(asked)).toBe("2 open, 1 in the works, 1 needs you");
    expect(rows[0].querySelector(".asked-text")!.textContent).toBe("<b>1</b>BugFixer · Working on it · half");
    rows[0].querySelector<HTMLElement>(".in-text")!.click();
    expect(open).toHaveBeenCalledWith("s");
    rows[0].querySelector<HTMLElement>(".asked-tick")!.click();
    rows[2].querySelector<HTMLElement>(".asked-tick")!.click();
    expect(invoke.mock.calls.filter(([what]) => what === "asked_set").map(([, args]) => args)).toEqual([{ project: "Game", id: 1, state: "done" }, { project: "Game", id: 3, state: "open" }]);
  });
});

describe("one-click answers", () => {
  it("sends one at once, or several together in their order", () => {
    const send = vi.fn();
    expect(quickAnswers(["a", "b"], send).length).toBe(2);
    const [a, b, c, several] = quickAnswers(["a", "b", "c"], send);
    b.click();
    several.click();
    expect(several.disabled).toBe(true);
    c.click(); a.click(); b.click(); b.click();
    several.click();
    expect(send.mock.calls).toEqual([["b"], ["- a\n- c"]]);
  });
});

describe("the cache timer", () => {
  const at = "2026-01-01T10:00:00Z";
  const after = (seconds: number) => cacheLeft({ at, lasts: 3600, tokens: 1 }, Date.parse(at) + seconds * 1000);
  it("counts down, warns, and says when it is over", () => {
    expect(after(0)).toEqual({ text: "60 min", level: "fine" });
    expect(after(3600 - 65)).toEqual({ text: "1:05", level: "high" });
    expect(after(3600)).toEqual({ text: "ran out", level: "full" });
    expect(cacheLeft(null, 0)).toBeUndefined();
  });
});

describe("usage", () => {
  it("shows the limit of each service that runs out first", () => {
    const limit = (service: string, used: number | null): Limit => ({ service, account: "", label: "", used, resets: null });
    expect(tightest([limit("A", 5), limit("A", 80), limit("B", 0), limit("C", null)]).map((l) => [l.service, l.used])).toEqual([["A", 80], ["B", 0]]);
    expect(until("2026-01-01T12:30:00Z", Date.parse("2026-01-01T10:00:00Z"))).toBe("starts over in 2 h 30 min");
    expect(until(null, 0)).toBe("");
  });
});

describe("messages that weren't sent", () => {
  beforeEach(() => localStorage.clear());

  it("stay until they are sent or emptied, without pictures the app has deleted", () => {
    const day = 86_400_000;
    const picture = (at: number) => ({ path: `C:\\x\\pictures\\${at}-0.png`, thumb: "data:," });
    const [old, fresh] = [picture(Date.now() - 6 * day), picture(Date.now())];
    drafts.set("a", { text: "half a ", pictures: [old, fresh] });
    drafts.set("pc", { text: "", pictures: [fresh] });
    expect(drafts.get("a")).toEqual({ text: "half a ", pictures: [old, fresh] });
    vi.setSystemTime(Date.now() + day);
    expect(drafts.get("a")).toEqual({ text: "half a ", pictures: [fresh] });
    drafts.set("pc", { text: " ", pictures: [] });
    expect(drafts.all()).toEqual(["a"]);
    vi.setSystemTime(Date.now() + 70 * day);
    expect(drafts.all()).toEqual([]);
    expect(drafts.get("a")).toEqual({ text: "", pictures: [] });
  });
});

describe("earlier chats", () => {
  it("finds every word, wherever it is", () => {
    const past = (cwd: string, title: string, first = ""): Past => ({ agent: "omp", session: title, cwd, title, first, at: 0, exists: true, project: cwd, open: false });
    const all = [past("C:\\Bed", "Fix alarm"), past("C:\\Site", "Header"), past("c:\\bed", "Icon", "new ALARM icon")];
    expect(byFolder(all, "").map(([folder, chats]) => [folder, chats.length])).toEqual([["C:\\Bed", 2], ["C:\\Site", 1]]);
    expect(byFolder(all, "bed alarm icon")[0][1].map((p) => p.title)).toEqual(["Icon"]);
    expect(byFolder(all, "nope")).toEqual([]);
  });

  it("shows where the words were said, as text", () => {
    const past: Past = { agent: "omp", session: "a", cwd: "C:\\Bed", title: "Fix alarm", first: "", at: 0, exists: true, project: null, open: false };
    const hit: Hit = { session: "a", part: "…use C++ (not <b>Rust</b>)", start: "We use C++" };
    const [target, open] = [document.createElement("div"), vi.fn()];
    renderPast(target, [past], "c++ (not", new Set(), open, new Map([["a", hit]]));
    expect([...target.querySelectorAll("mark")].map((m) => m.textContent)).toEqual(["C++", "(not"]);
    expect(target.querySelector(".past-said")!.textContent).toBe(hit.part);
    target.querySelector<HTMLElement>(".past")!.click();
    expect(open.mock.calls).toEqual([[past, hit]]);
  });

  it("offers each project once, without temporary folders and those on the list", () => {
    const past = (cwd: string, project: string | null = cwd): Past => ({ agent: "omp", session: cwd, cwd, title: "", first: "", at: 0, exists: true, project, open: false });
    const all = [past("C:\\Temp\\x", null), past("C:\\Git\\Game\\.worktrees\\fix", "C:\\Git\\Game"), past("c:\\git\\game"), past("C:\\Git"), past("C:\\Git\\Site\\app", "C:\\Git\\Site")];
    expect(recentFolders(all, ["C:\\Git\\Site"])).toEqual(["C:\\Git\\Game", "C:\\Git"]);
    // A worktree that is on the list itself doesn't bring its project along.
    expect(recentFolders([all[1]], ["C:\\Git\\Game\\.worktrees\\fix"])).toEqual([]);
  });
});

describe("starting a project from a prompt", () => {
  const open = (start: Partial<NonNullable<Ask["start"]>> = {}) => {
    const answer = vi.fn(async () => {});
    const card = renderAsk(ask({ kind: "question", start: { folder: "C:\\Git Repos\\Recipe Box", is_new: true, task: "Make a recipe site.", program: "omp", model: "", level: "", ...start } }), answer, {});
    const [begin, no] = card.querySelectorAll<HTMLButtonElement>(".ask-buttons button");
    const fields = [...card.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>(".start-form :is(input, textarea)")];
    const type = (i: number, text: string) => { fields[i].value = text; fields[i].dispatchEvent(new Event("input")); };
    return { card, answer, begin, no, fields, type };
  };

  it("runs in the model and level the user picks, which go when the program changes", async () => {
    const { card, answer, begin } = open({ is_new: false, model: "anthropic/opus-5", level: "high" });
    await vi.advanceTimersByTimeAsync(0);
    const [name, levels] = [card.querySelector<HTMLElement>(".model-name")!, card.querySelector("select")!];
    expect([name.textContent, levels.value]).toEqual(["Opus 5", "high"]);
    name.click();
    [...card.querySelectorAll<HTMLElement>(".model-list button")].find((b) => b.textContent?.includes("Sol"))!.click();
    expect([name.textContent, levels.value]).toEqual(["Sol", "default"]); // it has no high
    begin.click();
    const other = open({ is_new: false, model: "anthropic/opus-5", level: "high" });
    await vi.advanceTimersByTimeAsync(0);
    other.card.querySelector<HTMLElement>("[data-program=codex]")!.click();
    other.begin.click();
    expect([answer, other.answer].map((a) => (a.mock.calls as unknown as [string, string[]][])[0][1].slice(3))).toEqual([["omp", "openai/sol", "default"], ["codex", "default", "default"]]);
  });

  it("starts what the card shows, or what the user made of it", () => {
    const as = open();
    as.begin.click();
    expect(as.answer.mock.calls).toEqual([["allow", ["start", "C:\\Git Repos\\Recipe Box", "Make a recipe site.", "omp", "", ""]]]);
    const own = open();
    own.type(0, " Cook Book ");
    own.type(1, "D:\\");
    own.type(2, "Something else");
    own.begin.click();
    expect(own.answer.mock.calls).toEqual([["allow", ["start", "D:\\Cook Book", "Something else", "omp", "", ""]]]);
  });

  it("can't start with a name that no folder can have, or without a task", () => {
    const { begin, type } = open();
    for (const bad of ["", "a/b", "..", "what?"]) {
      type(0, bad);
      expect(begin.disabled, bad).toBe(true);
    }
    type(0, "Fine");
    expect(begin.disabled).toBe(false);
    type(2, "  ");
    expect(begin.disabled).toBe(true);
  });

  it("keeps the folder of a project that is there already", () => {
    const { answer, begin, no, fields } = open({ is_new: false });
    expect(fields.map((f) => f.tagName)).toEqual(["TEXTAREA"]);
    begin.click();
    no.click();
    expect(answer.mock.calls).toEqual([["allow", ["start", "C:\\Git Repos\\Recipe Box", "Make a recipe site.", "omp", "", ""]]]);
  });
});

describe("an agent without a terminal", () => {
  it("offers commands only while the first word is typed", () => {
    const all = [{ name: "recompact" }, { name: "compact" }, { name: "model" }];
    expect(commandsFor("/comp", all).map((c) => c.name)).toEqual(["compact", "recompact"]);
    expect(commandsFor("/compact now", all)).toEqual([]);
    expect(commandsFor("see /comp", all)).toEqual([]);
  });

  it("shows what it is saying until that is in the conversation", () => {
    const target = document.createElement("div");
    const live = { text: "Hello **there**", done: false, working: true, thought: "", output: "" } as Live;
    renderLive(target, live, ["Hello **there**"], {});
    expect(target.querySelector("strong")?.textContent).toBe("there");
    renderLive(target, { ...live, done: true }, ["Hello **there**"], {});
    expect(target.childElementCount).toBe(0);
  });
});
