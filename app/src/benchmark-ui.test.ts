import { describe, expect, it } from "vitest";
import { buildBenchPanel, latencyClass } from "./benchmark-ui";

describe("benchmark UI", () => {
  it("latency bands: <2s fast, <5s ok, else slow", () => {
    expect(latencyClass(1200)).toBe("fast");
    expect(latencyClass(3500)).toBe("ok");
    expect(latencyClass(9000)).toBe("slow");
  });

  it("panel renders a checkbox per model and a run button", () => {
    const el = buildBenchPanel(["a", "b"]);
    expect(el.querySelectorAll(".bench-model").length).toBe(2);
    expect(el.querySelector(".bench-run")).not.toBeNull();
    expect(el.querySelector(".bench-judge")).not.toBeNull();
  });
});
