import { describe as suite, it, expect, vi } from "vitest";
import { inset } from "./icons";
import { JOBS, kept } from "./badges";
import { describe, dragOrClick, face, nearby, news, renderAgents, renderCard, type Agent, type Glimpse, type Todo } from "./dock-ui";

const agent = (more: Partial<Agent> = {}): Agent =>
  ({ session: "s", project: "Mouse Alerts", title: "", doing: "working", since: 0, seen: false, unread: 0, ...more });

suite("describe", () => {
  it("says what each agent is doing", () => {
    const MIN = 60_000;
    expect(describe(agent(), 30_000)).toBe("Working");
    expect(describe(agent(), 5 * MIN)).toBe("Working for 5 min");
    expect(describe(agent(), 125 * MIN)).toBe("Working for 2 h");
    expect(describe(agent({ doing: "stopped" }), 26 * 60 * MIN)).toBe("Stopped, 1 d");
    expect(describe(agent({ doing: "asking", about: "git push\n  origin" }), 0)).toBe("Needs you: git push origin");
    expect(describe(agent({ doing: "done", message: "**The dock works.** Try it.\n\nMore." }), 0)).toBe("The dock works. Try it");
    expect(describe(agent({ doing: "done" }), 0)).toBe("Waiting for you");
  });
});

suite("face", () => {
  it("is the title's emoji, else the project's initials", () => {
    expect(face(agent({ title: "🗂️ REPOS: Build the dock" }))).toBe("🗂️");
    expect(face(agent({ title: "Build the dock 🗂️" }))).toBe("MA");
    expect(face(agent({ project: "gridworks" }))).toBe("GR");
    expect(face(agent({ project: "color-designer" }))).toBe("CD");
    expect(face(agent({ project: "" }))).toBe("?");
  });
});

suite("news", () => {
  it("puts who needs the user before who is finished, and forgets what was seen", () => {
    const [done, seen, asking] = [agent({ doing: "done" }), agent({ doing: "done", seen: true }), agent({ doing: "asking" })];
    expect([news([done, asking]), news([agent(), done]), news([agent(), seen])]).toEqual(["asking", "done", ""]);
  });
});

suite("renderAgents", () => {
  it("names sessions by project and title, and opens the one clicked", () => {
    const open = vi.fn();
    const [first, second] = renderAgents([
      agent({ title: "Mouse Alerts" }),
      agent({ session: "b", title: "Fix the login", doing: "done", seen: true }),
    ], 0, open);
    expect([first, second].map((a) => a.getAttribute("aria-label"))).toEqual(["Mouse Alerts: Working", "Mouse Alerts · Fix the login: Waiting for you"]);
    expect([first.className, second.className]).toEqual(["agent", "agent seen"]);
    second.click();
    expect(open.mock.calls).toEqual([["b"]]);
  });

  it("shows what agents write as text", () => {
    const evil = "<img src=x onerror=alert(1)>";
    const a = agent({ project: evil, title: evil, doing: "asking", about: evil });
    const card = document.createElement("div");
    card.append(...renderAgents([a], 0, vi.fn()), ...renderCard(a, {
      said: evil, todos: [{ text: evil, progress: "doing" }], agents: [{ name: evil, now: { text: evil, at: "" } }], agents_done: 0,
    }, 0));
    expect(card.querySelector("img")).toBeNull();
    expect([".what", ".todo", ".helper"].map((c) => card.querySelector(c)!.textContent!.includes(evil))).toEqual([true, true, true]);
  });
});

suite("renderCard", () => {
  const NOW = Date.parse("2026-01-01T00:10:00Z");
  const glimpse = (more: Partial<Glimpse> = {}): Glimpse => ({ todos: [], agents: [], agents_done: 0, ...more });
  const lines = (a: Agent, g?: Glimpse) => renderCard(a, g, NOW).map((e) => e.textContent);

  it("says what a working agent does this moment", () => {
    const now = { text: "Running the tests", at: "2026-01-01T00:07:00Z" };
    expect(lines(agent(), glimpse({ now, said: "**Found it.** Fixing it now.\n\nThe rest follows." }))).toEqual(["Mouse Alerts", "Running the tests (3 min)", "Found it. Fixing it now."]);
    expect(lines(agent(), glimpse())).toEqual(["Mouse Alerts", "Thinking"]);
    expect(lines(agent({ doing: "asking", about: "Red or blue?" }), glimpse({ now, said: "x" }))).toEqual(["Mouse Alerts", "Needs you: Red or blue?"]);
  });

  it("counts what is done, without what was dropped", () => {
    const todos: Todo[] = [{ text: "A", progress: "done" }, { text: "B", progress: "dropped" }, { text: "C", progress: "doing" }];
    const [, , list] = renderCard(agent(), glimpse({ todos }), NOW);
    expect(list.querySelector("h3")!.textContent).toBe("To do: 1 of 2 done");
    expect(list.querySelector<HTMLElement>(".bar")!.style.getPropertyValue("--part")).toBe("0.5");
  });

  it("lists the helpers at work, up to a point", () => {
    const agents = Array.from({ length: 8 }, (_, i) => ({ name: `Helper ${i}`, now: null }));
    const [, , list] = renderCard(agent(), glimpse({ agents, agents_done: 2 }), NOW);
    expect(list.querySelector("h3")!.textContent).toBe("Helpers: 8 at work, 2 done");
    expect(list.querySelectorAll(".helper").length).toBe(6);
    expect(list.querySelector(".more")!.textContent).toBe("and 2 more");
  });

  it("puts a helper that needs the user before the others", () => {
    const agents = Array.from({ length: 8 }, (_, i) => ({ name: `Helper ${i}`, now: null, asks: i === 7 }));
    const [, , list] = renderCard(agent(), glimpse({ agents }), NOW);
    expect(list.querySelector(".helper")!.textContent).toBe("Helper 7 Needs your OK");
  });
});

suite("nearby", () => {
  const list = (marks: string): Todo[] => [...marks].map((m, i) => ({ text: String(i), progress: m === "x" ? "done" : m === ">" ? "doing" : "todo" }));
  const shown = (marks: string) => { const n = nearby(list(marks)); return [n.shown.map((t) => t.text).join(""), n.more]; };
  it("shows the list around what is being done", () => {
    expect(shown("xxxx>.....")).toEqual(["34567", 2]);
    expect(shown(">.......")).toEqual(["01234", 3]);
    expect(shown("xxxxxxx>")).toEqual(["34567", 0]);
    expect(shown("xxxxxx")).toEqual(["12345", 0]);
    expect(shown("x>")).toEqual(["01", 0]);
    expect(nearby(list("xxxx>....."), Infinity).shown.length).toBe(10);
  });
});

suite("dragOrClick", () => {
  const setup = () => {
    const [target, row] = [document.createElement("div"), document.createElement("button")];
    target.append(row);
    target.setPointerCapture = () => {};
    const [drag, drop, click] = [vi.fn(), vi.fn(), vi.fn()];
    row.addEventListener("click", click);
    dragOrClick(target, drag, drop);
    const send = (type: string, y: number) =>
      row.dispatchEvent(Object.assign(new Event(type, { bubbles: true }), { clientX: 3, clientY: y, button: 0, pointerId: 1 }));
    return { row, drag, drop, click, send };
  };

  it("leaves a click alone", () => {
    const s = setup();
    s.send("pointerdown", 10); s.send("pointermove", 12); s.send("pointerup", 12); s.row.click();
    expect([s.drag.mock.calls.length, s.drop.mock.calls.length, s.click.mock.calls.length]).toEqual([0, 0, 1]);
  });

  it("does not also click the row that was dragged", () => {
    const s = setup();
    s.send("pointerdown", 10); s.send("pointermove", 40); s.send("pointermove", 80); s.send("pointerup", 80); s.row.click();
    expect(s.drag.mock.calls).toEqual([[3, 10], [3, 10]]);
    expect([s.drop.mock.calls.length, s.click.mock.calls.length]).toEqual([1, 0]);
    s.row.click();
    expect(s.click).toHaveBeenCalledTimes(1);
  });
});

suite("the crop of an icon", () => {
  /** A picture of 20 by 20 with a filled part. */
  const picture = (left: number, top: number, right: number, bottom: number) => Array.from({ length: 1600 }, (_, i) => {
    const [x, y] = [Math.floor(i / 4) % 20, Math.floor(i / 80)];
    return i % 4 === 3 && x >= left && x < right && y >= top && y < bottom ? 255 : 0;
  });
  it("leaves out the empty margin, and a bit more", () => {
    expect(inset(picture(5, 5, 15, 15), 20)).toBe("inset(28.0% 28.0% 28.0% 28.0%)");
    expect(inset(picture(0, 0, 20, 20), 20)).toBe("inset(6.0% 6.0% 6.0% 6.0%)");
  });
  it("stays square around something off the middle, and leaves an empty picture alone", () => {
    expect(inset(picture(0, 0, 10, 10), 20)).toBe("inset(3.0% 53.0% 53.0% 3.0%)");
    expect(inset(picture(0, 0, 0, 0), 20)).toBeUndefined();
  });
});

suite("badges", () => {
  const drawn = (b: Element) => b.querySelector(".tag")?.innerHTML ?? "";
  it("of our own are drawn, and say something as text", () => {
    const builder = kept(JOBS.find((j) => j.name === "Builder")!);
    expect(face(agent({ name: `${builder} Shop` }))).toBe(builder);
    const [bubble] = renderAgents([agent({ name: `${builder} Shop` })], 0, () => {}, new Map([[agent().session, { url: "x" }]]));
    expect(drawn(bubble)).toContain("<svg");
    expect(builder.startsWith("🔨")).toBe(true);
    expect([...builder].length).toBeLessThanOrEqual(12); // `BADGE_CHARS` in `looks.rs`
  });
  it("stay on the bubble when its project gets an emoji", () => {
    const [bubble] = renderAgents([agent({ badge: "🦊", title: "🗂️ Files" })], 0, () => {}, new Map([[agent().session, { emoji: "🌍" }]]));
    expect(bubble.querySelector(".face")!.firstChild!.textContent).toBe("🌍");
    expect(drawn(bubble)).toBe("🦊");
  });
});
