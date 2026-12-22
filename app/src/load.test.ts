import { expect, test, vi } from "vitest";
import { others, renderLoad, type Load } from "./load";

const use = (cpu: number, ram = 0) => ({ cpu, gpu: 0, ram: ram * 1024 ** 3, vram: 0 });
const load: Load = {
  all: use(60, 30), ram_total: 64 * 1024 ** 3, vram_total: 0,
  projects: [["Small", use(5, 2)], ["Big", use(50, 30)]],
  turns: [{ project: "Big", label: "Runs", used: 3, of: 10 }],
  push: "normal", push_until: 0, on_battery: false, turns_on: true, is_holding: false, jobs: [],
};
const does = { push: vi.fn(), job: vi.fn() };

test("what is left is never less than nothing", () => {
  expect(others(load)).toEqual(use(5));
});

test("the busiest project comes first, the rest of the PC last", () => {
  const [pc, , who, turns] = renderLoad(load, does);
  expect(pc.textContent).toContain("30 of 64 GB");
  expect([...who.querySelectorAll("td:first-child")].map((td) => td.textContent)).toEqual(["Big", "Small", "Everything else"]);
  expect(turns.textContent).toContain("Runs3 of 10");
});

test("a job can be stopped, and one that waits let go first", () => {
  const job = { id: 4, project: "Big", what: "cargo test", why: "all of them", is_waiting: false, secs: 65, cpu: 40, ram: 2 * 1024 ** 3, waits_for: "" };
  const parts = renderLoad({ ...load, jobs: [{ ...job, id: 5, is_waiting: true, waits_for: "memory" }, job] }, does);
  const rows = [...parts[2].querySelectorAll<HTMLElement>(".job")];
  expect(rows[0].textContent).toContain("1 min · 40% CPU · 2.0 GB");
  expect(rows[1].textContent).toContain("short of memory");
  rows[0].querySelector("button")!.click();
  rows[1].querySelector("button")!.click();
  expect(does.job.mock.calls).toEqual([[4, "stop"], [5, "first"]]);
});

test("how far agents may go shows and changes", () => {
  const [, push] = renderLoad({ ...load, push: "all_out" }, does);
  expect(push.querySelector('[aria-pressed="true"]')!.textContent).toBe("All out");
  push.querySelector<HTMLButtonElement>(".link")!.click();
  push.querySelector<HTMLButtonElement>(".pushes button")!.click();
  expect(does.push.mock.calls).toEqual([["all_out", 60], ["light", 0]]);
});
