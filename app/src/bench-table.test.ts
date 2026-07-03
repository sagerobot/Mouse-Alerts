import { describe, expect, it } from "vitest";
import { buildBenchTable, sortResults } from "./bench-table";
import type { BenchResult } from "./benchmark-ui";

const done = (model: string, warm: number, cold: number, score: number | null): BenchResult => ({
  model, status: "done", warmMs: warm, coldMs: cold, score, verdict: score == null ? null : "ok",
  suggestions: [{ scenario: "s1", replies: [`${model}-r1`] }],
});

describe("sortResults", () => {
  const rows = [done("b", 3000, 9, 5), done("a", 1000, 8, 9), { model: "err", status: "error", error: "x" } as BenchResult];

  it("sorts warm ascending with errors last and is non-mutating", () => {
    const sorted = sortResults(rows, "warm");
    expect(sorted.map((r) => r.model)).toEqual(["a", "b", "err"]);
    expect(rows[0].model).toBe("b"); // original untouched
  });

  it("sorts score DESCENDING, nulls/errors last", () => {
    const withNull = [...rows, done("c", 500, 1, null)];
    expect(sortResults(withNull, "score").map((r) => r.model)).toEqual(["a", "b", "c", "err"]);
  });

  it("null key preserves insertion order", () => {
    expect(sortResults(rows, null).map((r) => r.model)).toEqual(["b", "a", "err"]);
  });
});

describe("buildBenchTable", () => {
  it("renders a sortable header and one row per result with speed bands", () => {
    const el = buildBenchTable([done("m1", 1500, 9000, 7.5)], null, new Set());
    expect(el.querySelector('th[data-sort="warm"]')).not.toBeNull();
    const row = el.querySelector('tr.bench-row[data-model="m1"]')!;
    expect(row.querySelector("[data-speed]")!.getAttribute("data-speed")).toBe("fast");
    expect(row.querySelector(".bench-use")!.getAttribute("data-model")).toBe("m1");
  });

  it("expanded rows show per-scenario suggestions", () => {
    const el = buildBenchTable([done("m1", 1, 2, 3)], null, new Set(["m1"]));
    expect(el.querySelector("tr.bench-detail")!.textContent).toContain("m1-r1");
    expect(buildBenchTable([done("m1", 1, 2, 3)], null, new Set()).querySelector("tr.bench-detail")).toBeNull();
  });

  it("error and running rows render without use-buttons and escape text", () => {
    const el = buildBenchTable(
      [{ model: "<b>m</b>", status: "error", error: "<img src=x>" } as BenchResult,
       { model: "r", status: "running" } as BenchResult],
      null, new Set(),
    );
    expect(el.innerHTML).toContain("&lt;img");
    expect(el.innerHTML).toContain("&lt;b&gt;");
    expect(el.querySelector(".bench-use")).toBeNull();
    expect(el.textContent).toContain("running…");
  });
});
