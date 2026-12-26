import { expect, test } from "vitest";
import { fanOut, groups, letters, makeRoom, movedBy, renderStacks, spots, type Reach } from "./stack";
import { renderAgents, type Agent } from "./dock-ui";

const agent = (session: string, project: string, more: Partial<Agent> = {}): Agent =>
  ({ session, project, title: "", doing: "working", since: 0, seen: false, unread: 0, ...more });
const draw = (agents: Agent[], fanned?: string[]) => renderStacks(spots(agents), renderAgents(agents, 0, () => {}), fanned);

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

test("a stack is laid out once the mouse is on it, until the mouse leaves", () => {
  const dock = document.createElement("div");
  dock.append(...draw([agent("a", "Game"), agent("b", "Game"), agent("c", "Site")]));
  const fanned = () => [...dock.querySelectorAll(".fanned")].length;
  fanOut(dock, dock.querySelector('[data-session="b"]'), [-500, 500]);
  expect(fanned()).toBe(1);
  fanOut(dock, dock.querySelector('[data-session="c"]'), [-500, 500]); // alone: nothing to lay out
  expect(fanned()).toBe(1); // the other one stays
  fanOut(dock, null, [-500, 500]);
  expect(fanned()).toBe(0);
  expect(draw([agent("a", "Game"), agent("b", "Game")], ["b"])[0].classList.contains("fanned")).toBe(true); // drawn again under the mouse
});

test("all but the lead of a project have their own icon to show when spread out", () => {
  const all = [agent("a", "Game", { crew: { id: "1", name: "Lead", icon: "🧭", job: "", leads: true }, badge: "🧭" }), agent("b", "Game", { badge: "🦊" }), agent("c", "Game", { title: "Snow slope" }), agent("s", "Site", { badge: "🐱" }), agent("t", "Site")];
  const icons = new Map(all.filter((a) => a.project === "Game").map((a) => [a.session, { url: `${a.project}.png` }]));
  const own = () => renderStacks(spots(all), renderAgents(all, 0, () => {}, icons)).flatMap((s) => [...s.querySelectorAll(".agent")].map((b) =>
    `${b.querySelector(".own")?.textContent ?? "-"} ${b.querySelector(".home img")?.getAttribute("src") ?? "-"}`));
  expect(own()).toEqual(["- -", "🦊 Game.png", "SS Game.png", "- -", "2 -"]);
  document.documentElement.dataset.ownFaces = "all";
  expect(own()[0]).toBe("🧭 Game.png");
  document.documentElement.dataset.ownFaces = "none";
  expect(own().every((o) => o === "- -")).toBe(true);
  delete document.documentElement.dataset.ownFaces;
});

test("each has its name under it, and stacked that of the project", () => {
  document.documentElement.setAttribute("data-names", "");
  const names = (all: Agent[]) => draw(all).map((s) => [...s.querySelectorAll(".caption")].map((n) => n.textContent + (n.classList.contains("of-project") ? "*" : "")));
  expect(names([agent("a", "Game", { title: "🐾 Critters" }), agent("b", "Game"), agent("c", "Site", { title: "Fix the login" }), agent("d", "Shop", { name: "Till" })]))
    .toEqual([["Critters", "Game*", "Game", "Game*"], ["Site"], ["Shop"]]);
  document.documentElement.removeAttribute("data-names");
  expect(names([agent("a", "Game")])).toEqual([[]]);
});

test("spread out for good, each has its own spot, and the largest project stays stacked if not all fit", () => {
  const all = [agent("a", "Game"), agent("b", "Site"), agent("c", "Game"), agent("d", "Site"), agent("e", "Game")];
  const sessions = (most?: number) => spots(all, true, most).map((s) => s.agents.map((a) => a.session).join(""));
  expect(sessions()).toEqual(["a", "c", "e", "b", "d"]);
  expect(sessions(4)).toEqual(["ace", "b", "d"]);
  expect(sessions(1)).toEqual(["ace", "bd"]);
});

/** A dock with three of Game, then Site, then the buttons: 54 px each. */
function dockOf(): HTMLElement {
  const dock = document.createElement("div");
  dock.append(...draw([agent("a", "Game"), agent("b", "Game"), agent("c", "Game"), agent("s", "Site")]), Object.assign(document.createElement("div"), { className: "tools" }));
  Object.defineProperty(dock, "offsetHeight", { value: 162 });
  [...dock.children].forEach((e, i) => Object.defineProperties(e, { offsetTop: { value: i * 54 }, offsetHeight: { value: 54 } }));
  return dock;
}
const places = (dock: HTMLElement) => [...dock.children].map((e) => movedBy(dock, e));

test("a stack that is laid out pushes only those after it, and all go back to where they were", () => {
  const dock = dockOf();
  const [wide, at]: [Reach, (s: string) => Element | null] = [[-500, 500], (s) => dock.querySelector(s)];
  fanOut(dock, at('[data-session="a"]'), wide);
  expect(places(dock)).toEqual([0, 108, 108]);
  fanOut(dock, at('[data-session="s"]'), wide); // on to the next: nothing moves under the mouse
  expect(places(dock)).toEqual([0, 108, 108]);
  makeRoom(dock, wide, true); // drawn again
  expect(places(dock)).toEqual([0, 108, 108]);
  fanOut(dock, null, wide);
  expect(places(dock)).toEqual([0, 0, 0]);
});

test("near the end of the screen all move back, and with too little room it lies over the others", () => {
  const dock = dockOf();
  const first = dock.querySelector('[data-session="a"]');
  fanOut(dock, first, [-300, 100]);
  expect(places(dock)).toEqual([-89, 19, 19]);
  fanOut(dock, first, [-100, 100]);
  expect(places(dock)).toEqual([-19, 19, 19]);
  fanOut(dock, null, [-100, 100]);
  expect(places(dock)).toEqual([0, 0, 0]);
});

test("letters come from what a chat is called", () => {
  const all = [agent("a", "Game", { title: "Fix the trees" }), agent("b", "Game", { title: "Game" })];
  expect(all.map((a) => letters(a, all))).toEqual(["FT", "2"]);
});
