import { describe, it, expect } from "vitest";
import { readFileSync } from "node:fs";
import { join } from "node:path";
const css = readFileSync(join(__dirname, "theme.css"), "utf8");

describe("theme.css category palette", () => {
  it("defines --cat per data-category for every category", () => {
    for (const c of ["git","run","edit","read","web","ask","wait","tool"]) {
      expect(css).toMatch(new RegExp(`\\[data-category="${c}"\\][^{]*\\{[^}]*--cat`));
    }
  });
});

describe("theme.css structure + legibility", () => {
  it("has a header band and a large glance line", () => {
    expect(css).toMatch(/\.ma-band\s*\{/);
    expect(css).toMatch(/\.ma-glance\s*\{[^}]*font-size:[^;]*2[0-9]px/); // >= 20px (calc form)
  });
  it("buttons are tall enough to tap", () => {
    expect(css).toMatch(/\.ma-btn\s*\{[^}]*min-height:\s*4[4-9]px|\.ma-btn\s*\{[^}]*padding:\s*1[3-9]px/);
  });
  it("tints the band with the ambient color", () => {
    expect(css).toMatch(/\.ma-band[^{]*\{[^}]*--ambient|var\(--ambient\)/);
  });
});

describe("theme.css motion", () => {
  it("registers the angle property and a conic-gradient edge ring", () => {
    expect(css).toMatch(/@property\s+--ma-angle/);
    expect(css).toMatch(/conic-gradient/);
  });
  it("pulses non-danger and runs a danger beacon", () => {
    expect(css).toMatch(/@keyframes\s+ma-pulse[^-]/);
    expect(css).toMatch(/@keyframes\s+ma-pulse-danger/);
    expect(css).toMatch(/@keyframes\s+ma-rotate/);
    expect(css).toMatch(/\.ma-danger/);
  });
  it("disables motion under reduced-motion", () => {
    expect(css).toMatch(/@media\s*\(prefers-reduced-motion:\s*reduce\)/);
  });
});

describe("theme.css glass theme", () => {
  it("frosts the box and keeps a translucent background", () => {
    expect(css).toMatch(/\[data-theme="glass"\]\s+\.ma-box[^{]*\{[^}]*backdrop-filter/);
    expect(css).toMatch(/\[data-theme="glass"\][^{]*\{[^}]*--ma-bg:\s*rgba/);
  });
});

describe("theme.css brutalist theme", () => {
  it("uses a solid color header bar and squared, uppercase styling", () => {
    expect(css).toMatch(/\[data-theme="brutal"\]\s+\.ma-band[^{]*\{[^}]*background:\s*var\(--cat\)/);
    expect(css).toMatch(/\[data-theme="brutal"\]\s+\.ma-glance[^{]*\{[^}]*text-transform:\s*uppercase/);
  });
});

describe("theme.css terminal theme", () => {
  it("adds scanlines and window dots and a prompt", () => {
    expect(css).toMatch(/\[data-theme="terminal"\]\s+\.ma-box::after[^{]*\{[^}]*repeating-linear-gradient/);
    expect(css).toMatch(/\[data-theme="terminal"\]\s+\.ma-band::before/);
    expect(css).toMatch(/\[data-theme="terminal"\]\s+\.ma-detail::before[^{]*\{[^}]*content:\s*"\$ "/);
  });
});

describe("theme.css panel theme", () => {
  it("makes the box a grid and reveals the big icon in a colored left column", () => {
    expect(css).toMatch(/\[data-theme="panel"\]\s+\.ma-box[^{]*\{[^}]*display:\s*grid/);
    expect(css).toMatch(/\[data-theme="panel"\]\s+\.ma-bigicon[^{]*\{[^}]*display:\s*grid/);
    expect(css).toMatch(/\[data-theme="panel"\]\s+\.ma-bigicon[^{]*\{[^}]*background:\s*var\(--cat\)/);
  });
});

describe("theme.css reduce-motion toggle", () => {
  it("disables animation when reduce-motion is set via attribute (not just the media query)", () => {
    expect(css).toMatch(/\[data-reduce-motion="1"\][^{]*\.ma-box[^{]*\{[^}]*animation:\s*none|\[data-reduce-motion="1"\]\s+\.ma-box[^{]*\{[^}]*animation/);
  });
});
