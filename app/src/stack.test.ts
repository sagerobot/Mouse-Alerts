import { expect, test } from "vitest";
import { fanOut, groups, letters, renderStacks } from "./stack";
import { renderAgents, type Agent } from "./dock-ui";

const agent = (session: string, project: string, more: Partial<Agent> = {}): Agent =>
  ({ session, project, title: "", doing: "working", since: 0, seen: false, unread: 0, ...more });
const draw = (agents: Agent[], fanned?: string) => renderStacks(agents, renderAgents(agents, 0, () => {}), fanned);

test("agents of one folder share a spot, and the one for the PC has its own", () => {
  const all = [agent("p", "My PC", { pc: true }), agent("a", "Game"), agent("b", "Site"), agent("c", "Game")];
  expect(groups(all).map((g) => g.map((a) => a.session))).toEqual([["p"], ["a", "c"], ["b"]]);
});

test("who needs the user lies on top, and nobody changes places when laid out", () => {
  const [stack] = draw([agent("a", "Game"), agent("b", "Game", { doing: "done", seen: true }), agent("c", "Game", { doing: "asking" })]);
  const bubbles = [...stack.querySelectorAll<HTMLElement>(".agent")];
  expect(bubbles.map((b) => b.style.getPropertyValue("--at"))).toEqual(["0", "1", "2"]);
  expect(bubbles.filter((b) => !b.classList.contains("under")).map((b) => b.dataset.session)).toEqual(["c"]);
});

test("only the stack under the mouse is laid out", () => {
  const dock = document.createElement("div");
  dock.append(...draw([agent("a", "Game"), agent("b", "Game"), agent("c", "Site")]));
  const fanned = () => [...dock.querySelectorAll(".fanned")].length;
  fanOut(dock, dock.querySelector('[data-session="b"]'));
  expect(fanned()).toBe(1);
  fanOut(dock, dock.querySelector('[data-session="c"]')); // alone: nothing to lay out
  expect(fanned()).toBe(0);
  expect(draw([agent("a", "Game"), agent("b", "Game")], "b")[0].classList.contains("fanned")).toBe(true); // drawn again under the mouse
});

test("letters come from what a chat is called", () => {
  const all = [agent("a", "Game", { title: "Fix the trees" }), agent("b", "Game", { title: "Game" })];
  expect(all.map((a) => letters(a, all))).toEqual(["FT", "2"]);
});
