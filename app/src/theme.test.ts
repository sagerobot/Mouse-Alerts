import { describe, it, expect } from "vitest";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const css = readFileSync(resolve(__dirname, "./theme.css"), "utf8");

describe("theme.css button contract", () => {
  it("defines the neutral fill vars", () => {
    expect(css).toMatch(/--ma-neutral-bg\s*:/);
    expect(css).toMatch(/--ma-neutral-fg\s*:/);
  });

  it("gives the OK/ask button a real fill (the bug was a missing .ma-btn-ask rule)", () => {
    // A rule whose selector list includes .ma-btn-ask and sets a background.
    const askRule = css.match(/\.ma-btn-ask[^{]*\{[^}]*\}/);
    expect(askRule, ".ma-btn-ask rule must exist").not.toBeNull();
    expect(askRule![0]).toMatch(/background/);
  });

  it("gives buttons hover feedback", () => {
    expect(css).toMatch(/\.ma-btn:hover/);
  });
});
