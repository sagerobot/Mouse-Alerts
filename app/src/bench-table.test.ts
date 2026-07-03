import { describe, expect, it } from "vitest";
import { buildBenchTable, sortResults, buildSideBySide, runComplete, runButtonState, scenarioNames } from "./bench-table";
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

describe("side-by-side + run state", () => {
  const m1 = done("m1", 1, 2, 3);
  const m2: BenchResult = {
    model: "m2", status: "done", warmMs: 5, coldMs: 6, score: null, verdict: null,
    suggestions: [{ scenario: "s1", replies: ["m2-a"] }, { scenario: "s2", replies: ["m2-b"] }],
  };

  it("scenarioNames unions in first-seen order, done results only", () => {
    expect(scenarioNames([m1, m2, { model: "e", status: "error" } as BenchResult])).toEqual(["s1", "s2"]);
  });

  it("side-by-side renders a column per done model with that scenario's replies", () => {
    const el = buildSideBySide([m1, m2, { model: "e", status: "error" } as BenchResult], "s2");
    const cols = [...el.querySelectorAll(".bench-sbs-col")];
    expect(cols.length).toBe(2);
    expect(cols[0].textContent).toContain("—");     // m1 lacks s2
    expect(cols[1].textContent).toContain("m2-b");
    expect(el.querySelector('[data-model="e"]')).toBeNull();
  });

  it("runComplete requires a terminal result for every picked model", () => {
    const results = new Map<string, BenchResult>([
      ["a", { model: "a", status: "done" } as BenchResult],
      ["b", { model: "b", status: "error" } as BenchResult],
      ["c", { model: "c", status: "running" } as BenchResult],
    ]);
    expect(runComplete(new Set(["a", "b"]), results)).toBe(true);
    expect(runComplete(new Set(["a", "c"]), results)).toBe(false);
    expect(runComplete(new Set(["a", "missing"]), results)).toBe(false);
    expect(runComplete(new Set(), results)).toBe(true);
  });
});

describe("runButtonState", () => {
  it("shows Stop, enabled, while running regardless of picked count", () => {
    expect(runButtonState(true, 0)).toEqual({ label: "Stop", disabled: false });
    expect(runButtonState(true, 3)).toEqual({ label: "Stop", disabled: false });
  });

  it("shows Run benchmark, disabled only with nothing picked, when idle", () => {
    expect(runButtonState(false, 0)).toEqual({ label: "Run benchmark", disabled: true });
    expect(runButtonState(false, 2)).toEqual({ label: "Run benchmark", disabled: false });
  });
});
