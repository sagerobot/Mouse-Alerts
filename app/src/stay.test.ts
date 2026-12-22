import { expect, it } from "vitest";
import { Stay } from "./stay";

const button = document.createElement("button");
const field = document.createElement("textarea");

it("only takes back what a program took", () => {
  const stay = new Stay();
  stay.pressed(field, 0);
  stay.key("a", 100);
  expect(stay.isTaken(false, 200)).toBe(true);
  expect(stay.isTaken(true, 300)).toBe(false); // clicked elsewhere
  stay.key("Alt", 10_000);
  expect(stay.isTaken(false, 10_300)).toBe(false);
  expect(stay.isTaken(false, 12_000)).toBe(true);
});

it("lets come what the user opened from the chat, until they type again", () => {
  const stay = new Stay();
  stay.pressed(button, 0);
  expect(stay.isTaken(false, 2000)).toBe(false);
  expect(stay.isTaken(false, 6000)).toBe(true);
  stay.pressed(button, 20_000);
  stay.key("h", 20_500);
  expect(stay.isTaken(false, 21_000)).toBe(true);
});

it("gives in to a program that insists", () => {
  const stay = new Stay();
  expect([0, 100, 200, 300].map((at) => stay.isTaken(false, at))).toEqual([true, true, true, false]);
  expect(stay.isTaken(false, 6000)).toBe(true);
});
