import { describe, it, expect } from "vitest";
import { STAGE, pictureSize, windowSizeForBox } from "./layout";

describe("windowSizeForBox", () => {
  it("adds the stage margin on all four sides", () => {
    expect(windowSizeForBox({ width: 560, height: 100 })).toEqual({
      width: 560 + 2 * STAGE,
      height: 100 + 2 * STAGE,
    });
  });

  it("rounds a fractional measured height up before adding the margin", () => {
    expect(windowSizeForBox({ width: 340, height: 100.2 }).height).toBe(101 + 2 * STAGE);
  });
});

describe("pictureSize", () => {
  it("shrinks a picture to fit, keeping its shape, and never enlarges it", () => {
    expect(pictureSize({ width: 2000, height: 1000 }, { width: 1000, height: 800 })).toEqual({ width: 1000, height: 500 });
    expect(pictureSize({ width: 1000, height: 2000 }, { width: 1000, height: 1000 })).toEqual({ width: 500, height: 1000 });
    expect(pictureSize({ width: 300, height: 200 }, { width: 1000, height: 1000 })).toEqual({ width: 300, height: 200 });
  });
});
