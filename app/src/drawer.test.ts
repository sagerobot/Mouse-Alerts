import { beforeEach, expect, test, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
import { projectDrawer, type Drawer } from "./drawer";

const [aside, tab] = [document.createElement("aside"), document.createElement("button")];
const on = { send: vi.fn(), make: vi.fn(async () => true), about: vi.fn((): "project" | "pc" | null => "project"), write: vi.fn(), room: vi.fn(async () => {}), picture: vi.fn(async () => ""), enlarge: vi.fn() };
let file: Drawer | null;
const button = (text: string) => [...aside.querySelectorAll("button")].find((b) => b.textContent!.includes(text))!;
const doings = () => invoke.mock.calls.filter(([what]) => what !== "drawer");

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  aside.hidden = true;
  invoke.mockImplementation(async (what: string) => (what === "drawer" ? file : undefined));
});

test("a command runs only after the user saw it and agreed", async () => {
  file = { project: "p", items: [{ type: "run", label: "<b>Go</b>", run: "del everything", agreed: false }] };
  await projectDrawer(aside, tab, on).look("s");
  expect(aside.querySelector("b")!.innerHTML).toBe("&lt;b&gt;Go&lt;/b&gt;");
  button("Go").click();
  expect(doings()).toEqual([]);
  expect(aside.querySelector("pre")!.textContent).toBe("del everything");
  button("Run it").click();
  expect(doings()).toEqual([["drawer_do", { session: "s", item: file.items[0], agree: true }]]);
});

test("a request goes to the agent, and mistakes show", async () => {
  file = { project: "p", items: [{ type: "ask", label: "Test it", text: "Please test it" }, { type: "dance", label: "Odd", problem: "There is no type" }] };
  await projectDrawer(aside, tab, on).look("s");
  button("Test it").click();
  expect(on.send).toHaveBeenCalledWith("Please test it");
  expect(aside.textContent).toContain("There is no type");
});

test("a project without a drawer can ask for one, a chat without a project has none", async () => {
  const tab = document.createElement("button");
  const drawer = projectDrawer(aside, tab, on);
  file = { project: "p", items: [], missing: true };
  on.about.mockReturnValueOnce(null);
  await drawer.look("mine");
  expect(tab.hidden).toBe(true);
  await drawer.look("s");
  expect(tab.hidden).toBe(false);
  button("Ask your agent").click();
  await vi.waitFor(() => expect(aside.textContent).toContain("on it"));
  expect(on.make).toHaveBeenCalledOnce();
  file = { project: "p", items: [{ type: "ask", label: "Test it", text: "x" }] };
  await drawer.look("s");
  expect(button("Test it")).toBeTruthy();
});

test("a chat without a project has no arrow, and each drawer stays open or shut", async () => {
  const drawer = projectDrawer(aside, tab, on);
  file = null;
  await drawer.look("none");
  expect(tab.hidden).toBe(true);
  file = { project: "p", items: [] };
  await drawer.look("s");
  expect([tab.hidden, aside.hidden, on.room.mock.calls.length]).toEqual([false, true, 0]);
  tab.click();
  expect(on.room).toHaveBeenCalledWith(290);
  file = { project: "other", items: [] };
  await drawer.look("t");
  expect(on.room).toHaveBeenLastCalledWith(0);
});
