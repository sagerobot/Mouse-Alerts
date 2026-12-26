import { describe, expect, it } from "vitest";
import { fan, mostIn } from "./fan";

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
  it("has room for a name under each", () => {
    expect(mostIn()).toBe(18);
    expect(mostIn(14)).toBeGreaterThan(10);
    for (let n = 1; n <= mostIn(14); n++) {
      const spots = fan(n, 14);
      expect(spots).toHaveLength(n);
      spots.forEach((a, i) => {
        expect(Math.min(a.x, a.y), `${n} bubbles`).toBeGreaterThan(39); // the name ends that far from the middle
        for (const b of spots.slice(i + 1)) expect(Math.hypot(a.x - b.x, a.y - b.y), `${n} bubbles`).toBeGreaterThan(64);
      });
    }
  });
  it("is no larger than it has to be", () => {
    const reach = (n: number) => Math.max(...fan(n).map((s) => Math.hypot(s.x, s.y)));
    expect(reach(2)).toBeLessThan(130);
    expect(reach(12)).toBeLessThan(300);
  });
});
