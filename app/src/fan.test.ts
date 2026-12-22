import { describe, expect, it } from "vitest";
import { fan } from "./fan";

describe("fan", () => {
  it("keeps every bubble on the screen, clear of the others and of the buttons in the corner", () => {
    for (let n = 1; n <= 16; n++) {
      const spots = fan(n);
      expect(spots).toHaveLength(n);
      spots.forEach((a, i) => {
        expect(Math.min(a.x, a.y), `${n} bubbles`).toBeGreaterThan(30);
        expect(Math.hypot(a.x, a.y)).toBeGreaterThan(105);
        for (const b of spots.slice(i + 1)) expect(Math.hypot(a.x - b.x, a.y - b.y), `${n} bubbles`).toBeGreaterThan(50);
      });
    }
  });
  it("is no larger than it has to be", () => {
    const reach = (n: number) => Math.max(...fan(n).map((s) => Math.hypot(s.x, s.y)));
    expect(reach(2)).toBeLessThan(130);
    expect(reach(12)).toBeLessThan(300);
  });
});
