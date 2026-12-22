import { describe as suite, it, expect, vi } from "vitest";
import { describe, dragOrClick, face, news, renderAgents, type Agent } from "./dock-ui";

const agent = (more: Partial<Agent> = {}): Agent =>
  ({ session: "s", project: "Mouse Alerts", title: "", doing: "working", since: 0, seen: false, ...more });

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
    expect(face(agent({ project: "critterra-design" }))).toBe("CD");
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
    expect([first, second].map((a) => a.querySelector(".who")!.textContent)).toEqual(["Mouse Alerts", "Mouse Alerts · Fix the login"]);
    expect([first.className, second.className]).toEqual(["agent", "agent seen"]);
    second.click();
    expect(open.mock.calls).toEqual([["b"]]);
  });

  it("shows what agents write as text", () => {
    const evil = "<img src=x onerror=alert(1)>";
    const [bubble] = renderAgents([agent({ project: evil, title: evil, doing: "asking", about: evil })], 0, vi.fn());
    expect(bubble.querySelector("img")).toBeNull();
    expect(bubble.querySelector(".what")!.textContent).toContain(evil);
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
