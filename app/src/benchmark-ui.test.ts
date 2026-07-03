import { describe, expect, it } from "vitest";
import { buildBenchCard, buildBenchPanel, latencyClass } from "./benchmark-ui";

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

  it("done card shows timings, score, suggestions and a use-this button", () => {
    const el = buildBenchCard({
      model: "m1", status: "done", coldMs: 8000, warmMs: 1500, score: 7.5, verdict: "fine",
      suggestions: [{ scenario: "s1", replies: ["commit it"] }],
    });
    expect(el.textContent).toContain("m1");
    expect(el.querySelector("[data-speed]")!.getAttribute("data-speed")).toBe("fast");
    expect(el.textContent).toContain("7.5");
    expect(el.textContent).toContain("commit it");
    expect(el.querySelector(".bench-use")!.getAttribute("data-model")).toBe("m1");
  });

  it("error card shows the error and no use-this button", () => {
    const el = buildBenchCard({ model: "m", status: "error", error: "HTTP 404" });
    expect(el.textContent).toContain("HTTP 404");
    expect(el.querySelector(".bench-use")).toBeNull();
  });

  it("escapes model-provided text", () => {
    const el = buildBenchCard({
      model: "m", status: "done", coldMs: 1, warmMs: 1, score: null, verdict: null,
      suggestions: [{ scenario: "s", replies: ["<img src=x>"] }],
    });
    expect(el.innerHTML).toContain("&lt;img");
  });
});
