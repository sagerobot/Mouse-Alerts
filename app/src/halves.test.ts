import { describe, expect, it } from "vitest";
import { halfAt, inOrder, onCard } from "./halves";

const bubble = { x: 100, y: 100, width: 40, height: 40 } as DOMRect;
const at = { flat: false, corner: false, right: false, bottom: false };
const [left, right, top, bottom] = [[105, 120], [135, 120], [120, 105], [120, 135]] as const;

describe("halfAt", () => {
  it("has the first half by the edge, wherever the dock is", () => {
    expect([halfAt("edge", at, bubble, ...left), halfAt("edge", at, bubble, ...right)]).toEqual(["first", "second"]);
    const onRight = { ...at, right: true };
    expect([halfAt("edge", onRight, bubble, ...left), halfAt("edge", onRight, bubble, ...right)]).toEqual(["second", "first"]);
    const onTop = { ...at, flat: true };
    expect([halfAt("edge", onTop, bubble, ...top), halfAt("edge", onTop, bubble, ...bottom)]).toEqual(["first", "second"]);
    const below = { ...onTop, bottom: true };
    expect([halfAt("edge", below, bubble, ...top), halfAt("edge", below, bubble, ...bottom)]).toEqual(["second", "first"]);
    const corner = { ...at, corner: true, right: true, bottom: true };
    expect([halfAt("edge", corner, bubble, 135, 135), halfAt("edge", corner, bubble, 105, 105)]).toEqual(["first", "second"]);
  });

  it("keeps left on the left when asked to", () => {
    const onRight = { ...at, right: true };
    expect([halfAt("left", onRight, bubble, ...left), halfAt("left", onRight, bubble, ...right)]).toEqual(["first", "second"]);
    expect([inOrder("left", onRight), inOrder("edge", onRight)]).toEqual([["first", "second"], ["second", "first"]]);
  });

  it("doesn't flicker in the middle", () => {
    expect(halfAt("edge", at, bubble, 121, 120)).toBeUndefined();
  });
});

describe("onCard", () => {
  it("shows what was chosen for that half, and with Shift what either has", () => {
    expect(onCard("left", ["chat", "work"], "first", false)).toEqual({ work: false, words: true, chat: true });
    expect(onCard("left", ["chat", "work"], "second", false)).toEqual({ work: true, words: false, chat: false });
    expect(onCard("left", ["chat", "work"], "second", true)).toEqual({ work: true, words: true, chat: true });
    expect(onCard("shift", ["chat", "work"], "first", false)).toEqual({ work: false, words: true, chat: true });
    expect(onCard("shift", ["chat", "work"], "first", true)).toEqual({ work: true, words: false, chat: false });
    expect(halfAt("shift", at, bubble, ...right)).toBe("first");
    expect(onCard("both", ["chat", "chat"], "first", false)).toEqual({ work: true, words: true, chat: false });
  });
});
