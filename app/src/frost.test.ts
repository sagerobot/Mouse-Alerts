import { expect, test } from "vitest";
import { paneOf } from "./frost";

const box = { x: 0, y: 14, width: 700, height: 500 };

test("glass at the edge of the screen has round corners only on its free side", () => {
  expect(paneOf(box, [0, 20, 20, 0], 1)).toEqual({ x: -20, y: 14, width: 720, height: 500, radius: 20 });
  expect(paneOf(box, [20, 0, 0, 20], 1)).toEqual({ x: 0, y: 14, width: 720, height: 500, radius: 20 });
  expect(paneOf(box, [0, 0, 20, 20], 1)).toEqual({ x: 0, y: -6, width: 700, height: 520, radius: 20 });
});

test("it is in the pixels of the screen", () => {
  expect(paneOf({ x: 10, y: 10, width: 340, height: 160 }, [18, 18, 18, 18], 1.5)).toEqual({ x: 15, y: 15, width: 510, height: 240, radius: 27 });
});
