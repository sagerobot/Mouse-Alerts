import { describe, it, expect } from "vitest";
import { cover, fit, keepIn, overlap, zoomTo } from "./zoom";

const room = { x: 50, y: 50, width: 1000, height: 600 };

describe("a popped-out picture", () => {
  it("starts out filling the preview it came from", () => {
    expect(cover({ x: 10, y: 10, width: 64, height: 64 }, 2)).toEqual({ x: -22, y: 10, width: 128, height: 64 });
    expect(cover({ x: 0, y: 0, width: 64, height: 64 }, 0.5)).toEqual({ x: 0, y: -32, width: 64, height: 128 });
  });

  it("opens near where it was, whole, and never larger than it is", () => {
    const corner = { x: 1000, y: 600, width: 64, height: 64 };
    expect(fit({ width: 400, height: 300 }, corner, room)).toEqual({ x: 650, y: 350, width: 400, height: 300 });
    expect(fit({ width: 4000, height: 1200 }, corner, room)).toEqual({ x: 50, y: 350, width: 1000, height: 300 });
  });

  it("zooms toward the cursor", () => {
    const start = { x: 50, y: 50, width: 1000, height: 600 };
    const point = { x: 300, y: 200 };
    const zoomed = zoomTo(start, 2000, point, room);
    expect(zoomed).toEqual({ x: -200, y: -100, width: 2000, height: 1200 });
    expect((point.x - zoomed.x) / zoomed.width).toBeCloseTo((point.x - start.x) / start.width);
  });

  it("can't be dragged or zoomed out of reach", () => {
    const big = { x: 900, y: -5000, width: 2000, height: 1200 };
    expect(keepIn(big, room)).toMatchObject({ x: 50, y: -550 });
    expect(keepIn({ x: -500, y: 900, width: 100, height: 100 }, room)).toMatchObject({ x: 50, y: 550 });
  });

  it("shows only the part inside the frame", () => {
    expect(overlap({ x: 0, y: 0, width: 100, height: 100 }, room)).toEqual({ x: 50, y: 50, width: 50, height: 50 });
    expect(overlap({ x: 0, y: 0, width: 10, height: 10 }, room)).toMatchObject({ width: 0, height: 0 });
  });
});
