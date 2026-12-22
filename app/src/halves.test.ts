import { describe, expect, it } from "vitest";
import { halfAt, inOrder } from "./halves";

const bubble = { x: 100, y: 100, width: 40, height: 40 } as DOMRect;
const at = { flat: false, corner: false, right: false, bottom: false };
const [left, right, top, bottom] = [[105, 120], [135, 120], [120, 105], [120, 135]] as const;

describe("halfAt", () => {
  it("shows the to-do list on the half by the edge, wherever the dock is", () => {
    expect([halfAt("edge", at, bubble, ...left), halfAt("edge", at, bubble, ...right)]).toEqual(["work", "words"]);
    const onRight = { ...at, right: true };
    expect([halfAt("edge", onRight, bubble, ...left), halfAt("edge", onRight, bubble, ...right)]).toEqual(["words", "work"]);
    const onTop = { ...at, flat: true };
    expect([halfAt("edge", onTop, bubble, ...top), halfAt("edge", onTop, bubble, ...bottom)]).toEqual(["work", "words"]);
    const below = { ...onTop, bottom: true };
    expect([halfAt("edge", below, bubble, ...top), halfAt("edge", below, bubble, ...bottom)]).toEqual(["words", "work"]);
    const corner = { ...at, corner: true, right: true, bottom: true };
    expect([halfAt("edge", corner, bubble, 135, 135), halfAt("edge", corner, bubble, 105, 105)]).toEqual(["work", "words"]);
  });

  it("keeps left on the left when asked to", () => {
    const onRight = { ...at, right: true };
    expect([halfAt("left", onRight, bubble, ...left), halfAt("left", onRight, bubble, ...right)]).toEqual(["work", "words"]);
    expect([inOrder("left", onRight), inOrder("edge", onRight)]).toEqual([["work", "words"], ["words", "work"]]);
  });

  it("doesn't flicker in the middle", () => {
    expect(halfAt("edge", at, bubble, 121, 120)).toBeUndefined();
  });
});
