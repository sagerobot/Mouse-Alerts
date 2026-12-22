import { expect, test, vi } from "vitest";
import { height, renderBrood } from "./brood";
import type { Agent } from "./dock-ui";

const agent = (helpers?: string[]): Agent => ({ session: "s", project: "Game", title: "", doing: "working", since: 0, seen: false, unread: 0, helpers });

test("shows a few helpers under their agent, and how many more there are", () => {
  expect(renderBrood(agent(), 0, () => {})).toEqual([]);
  const open = vi.fn();
  const texts = (names: string[]) => [...renderBrood(agent(names), 0, open)[0].querySelectorAll<HTMLElement>(".sprout:not(.all-of-them)")].map((b) => (b.click(), b.textContent));
  expect(texts(["Frost Rock", "Scout"])).toEqual(["FR", "SC"]);
  expect(open.mock.calls).toEqual([["s", "Frost Rock"], ["s", "Scout"]]);
  expect(texts(["A1", "B1", "C1", "D1", "E1"])).toEqual(["A1", "B1", "C1", "+2"]);
  expect(height([agent(["A", "B", "C"]), agent()])).toBeCloseTo(2 + 56 / 54);
});
