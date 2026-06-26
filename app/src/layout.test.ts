import { describe, it, expect } from "vitest";
import { STAGE, BOX_WIDTH, windowSizeForBox } from "./layout";

describe("windowSizeForBox", () => {
  it("adds the stage margin on all four sides", () => {
    expect(windowSizeForBox(100)).toEqual({
      width: BOX_WIDTH + 2 * STAGE,
      height: 100 + 2 * STAGE,
    });
  });

  it("rounds a fractional measured height up before adding the margin", () => {
    expect(windowSizeForBox(100.2).height).toBe(101 + 2 * STAGE);
  });
});
