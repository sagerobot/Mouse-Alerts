import { expect, test } from "vitest";
import { others, renderLoad, type Load } from "./load";

const use = (cpu: number, ram = 0) => ({ cpu, gpu: 0, ram: ram * 1024 ** 3, vram: 0 });
const load: Load = {
  all: use(60, 30), ram_total: 64 * 1024 ** 3, vram_total: 0,
  projects: [["Small", use(5, 2)], ["Big", use(50, 30)]],
  turns: [{ project: "Big", label: "Runs", used: 3, of: 10 }],
};

test("what is left is never less than nothing", () => {
  expect(others(load)).toEqual(use(5));
});

test("the busiest project comes first, the rest of the PC last", () => {
  const [pc, who, turns] = renderLoad(load);
  expect(pc.textContent).toContain("30 of 64 GB");
  expect([...who.querySelectorAll("td:first-child")].map((td) => td.textContent)).toEqual(["Big", "Small", "Everything else"]);
  expect(turns.textContent).toContain("Runs3 of 10");
});
