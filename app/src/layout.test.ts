import { describe, it, expect } from "vitest";
import { STAGE, windowSizeForBox } from "./layout";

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
