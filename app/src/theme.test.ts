import { describe, it, expect } from "vitest";
import { readFileSync } from "node:fs";
import { join } from "node:path";

// Read the stylesheet as text and assert its contracts. happy-dom does not compute
// styles from a stylesheet, so these are deliberately text-based regression guards.
// (__dirname is provided by the Vitest runtime; new URL(import.meta.url) is not a
// file: URL here, so the ESM fileURLToPath form does not work in this runner.)
const css = readFileSync(join(__dirname, "theme.css"), "utf8");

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

describe("theme.css entrance animation", () => {
  it("defines the pop keyframes and applies them to the box", () => {
    expect(css).toMatch(/@keyframes\s+ma-pop/);
    expect(css).toMatch(/\.ma-box[^{]*\{[^}]*animation[^}]*ma-pop/);
  });

  it("disables the overshoot under reduced motion", () => {
    expect(css).toMatch(/@media\s*\(prefers-reduced-motion:\s*reduce\)/);
  });
});

describe("theme.css rotating edge gradient", () => {
  it("registers the angle property and animates a conic gradient", () => {
    expect(css).toMatch(/@property\s+--ma-angle/);
    expect(css).toMatch(/conic-gradient/);
    expect(css).toMatch(/@keyframes\s+ma-rotate/);
  });

  it("replaces the static danger outline with a state-colored treatment", () => {
    // The old static outline must be gone.
    expect(css).not.toMatch(/\.ma-box\.ma-danger\s*\{\s*outline:\s*2px solid var\(--ma-danger\)/);
    // Danger gradient/glow vars exist.
    expect(css).toMatch(/--ma-glow-danger\s*:/);
  });
});
