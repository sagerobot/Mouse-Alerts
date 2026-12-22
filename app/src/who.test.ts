import { expect, it, vi } from "vitest";
import type { Member } from "./chat-ui";
import type { Agent, Glimpse } from "./dock-ui";
import { renderClashes, renderWho } from "./who";

const now = Date.parse("2026-01-01T10:00:00Z");
const agent = (session: string, more: Partial<Agent>): Agent => ({ session, project: "p", title: "", doing: "working", since: now, seen: true, unread: 0, ...more });
const member = (session: string, name: string, more: Partial<Member> = {}): Member => ({ session, name, lead: false, doing: "working", ...more });

it("tells what each is on, from its plan or else its title", () => {
  const glimpse: Glimpse = { now: { text: "Running the tests", at: "2026-01-01T09:58:00Z" }, todos: [{ text: "Old", progress: "done" }, { text: "Fix the <b>dock</b>", progress: "doing" }], agents: [], agents_done: 0 };
  const pick = vi.fn();
  const members = [member("a", "Robin", { files: ["src/a.ts", "b.ts", "c.ts", "d.ts"] }), member("b", "Kit", { doing: "done", files: ["x.rs"] }), member("c", "Ida", { doing: null })];
  const rows = renderWho(members, [agent("a", { title: "Dock" }), agent("b", { title: "Menu", doing: "done" })], new Map([["a", glimpse]]), now, pick);
  expect([...rows[0].children].map((c) => c.textContent)).toEqual(["Robin", "Fix the <b>dock</b>", "Running the tests (2 min)", "Changing d.ts, c.ts, b.ts and 1 more"]);
  expect([...rows[1].children].map((c) => c.textContent)).toEqual(["Kit", "Menu", "Waiting for you", "Changed x.rs"]);
  expect(rows[2].textContent).toBe("Ida");
  rows[1].click();
  expect(pick).toHaveBeenCalledWith("b");
});

it("warns about a file that more than one wants", () => {
  const [two, three] = renderClashes([{ file: "src/a.ts", who: ["Robin", "Kit"] }, { file: "b.ts", who: ["Robin", "Kit", "Ida"] }]);
  expect(two.textContent).toBe("a.ts Robin and Kit both want to change this file.");
  expect(three.textContent).toContain("Robin, Kit and Ida all want");
});
