import { describe, expect, it } from "vitest";
import type { Agent } from "./dock-ui";
import { layOut, levelOf, pulls, roomFor, setCurves, tints } from "./swell";

const agent = (session: string, more: Partial<Agent> = {}): Agent => ({ session, project: "p", title: "", doing: "working", since: 0, seen: false, unread: 0, ...more });
const [asking, done] = [{ doing: "asking" }, { doing: "done" }] as const;

describe("the swells", () => {
  it("matter more when the user left the box", () => {
    const all = [{}, { unread: 3 }, { ...done, seen: true, unread: 1 }, done, { ...done, ignored: true }, asking, { ...asking, ignored: true }, { ...done, resting: true }];
    expect(all.map((more) => levelOf(agent("a", more)))).toEqual([0, 1, 1, 2, 3, 3, 4, 0]);
    expect(roomFor([agent("a")])).toBe(0);
    expect(roomFor([agent("a", { unread: 1 }), agent("b", asking)])).toBeGreaterThan(roomFor([agent("a", { unread: 1 })]));
  });

  it("are where the bubble of each chat is", () => {
    const spots = new Map([["a", -81], ["b", -27], ["c", 27], ["d", 81]]);
    const all = layOut([agent("a", { unread: 1 }), agent("b"), agent("c", asking), agent("d", done)], spots, false);
    expect(all.map((s) => [s.session, s.at])).toEqual([["a", -81], ["c", 27], ["d", 81]]);
  });

  it("lie side by side within their stack", () => {
    const spots = new Map([..."abcdef"].map((s) => [s, 50]));
    const at = (sessions: string, isCorner = false) => layOut([...sessions].map((s) => agent(s, done)), spots, isCorner).map((s) => s.at);
    expect(at("ab")).toEqual([42, 58]);
    expect([Math.min(...at("abcdef")), Math.max(...at("abcdef"))]).toEqual([30, 70]);
    expect(at("ab", true)).toEqual([47.5, 52.5]);
  });

  it("are pulled one at a time also where they aren't evenly apart", () => {
    const near = pulls([-60, 0, 16], 16, 20, false);
    expect(near[2]).toBeGreaterThan(2 * near[1]);
    expect(near[0]).toBe(0);
  });

  it("follow the mouse, one far more than those beside it, and no others", () => {
    const at = [-68, -34, 0, 34, 68];
    const near = pulls(at, 0, 20, false);
    expect(near[2]).toBeGreaterThan(40);
    expect(near[1]).toBeCloseTo(near[3]);
    expect(near[1]).toBeGreaterThan(3);
    expect(near[1] * 4).toBeLessThan(near[2]);
    expect([near[0], near[4]]).toEqual([0, 0]);
    expect(pulls(at, 0, 80, false)[2]).toBeLessThan(near[2]);
    expect(pulls(at, 0, 200, false)).toEqual([0, 0, 0, 0, 0]);
    expect(pulls(at, 17, 20, false).filter((p) => p > 0)).toHaveLength(2);
    expect(pulls([0], 200, 20, false)).toEqual([0]);
  });

  it("keep their colors", () => {
    const first = tints(["a", "b", "c"], {});
    expect(new Set(Object.values(first)).size).toBe(3);
    const later = tints(["d", "c", "a"], first); // b left
    expect([later.a, later.c]).toEqual([first.a, first.c]);
    expect(Object.keys(later).sort()).toEqual(["a", "c", "d"]);
    expect(new Set(Object.values(later)).size).toBe(3);
    expect(Object.values(tints([..."abcdefghij"], {}))).toHaveLength(10);
    expect(Object.values(tints(["a"], {}, [first.a]))).not.toEqual([first.a]); // the user gave that one to another
  });

  it("are as big and as eager as the user wants", () => {
    const [room, pull] = [roomFor([agent("a", asking)]), pulls([0], 0, 20, false)[0]];
    setCurves({ style: "still", shape: "round", size: 1.8, pull: 0 });
    expect(roomFor([agent("a", asking)])).toBeGreaterThan(room);
    expect(pulls([0], 0, 20, false)).toEqual([0]);
    setCurves({ style: "normal", shape: "soft", size: 1, pull: 1 });
    expect(pulls([0], 0, 20, false)).toEqual([pull]);
  });
});
