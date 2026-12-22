import { describe, expect, it } from "vitest";
import { toSay } from "./voice";

const said = (html: string) => {
  const e = document.createElement("div");
  e.innerHTML = html;
  return toSay(e);
};

describe("reading out", () => {
  it("leaves out code, tables and symbols, and gives every line an end", () => {
    expect(said("<h2>✅ Done</h2><p>It works in <code>dock.ts</code> now.</p><pre>rm -rf x</pre><ul><li>One</li><li>Two <ul><li>Inner</li></ul></li></ul><table><tr><td>9</td></tr></table>").join(" "))
      .toBe("Done. It works in dock.ts now. One. Two. Inner.");
    expect(said("<pre>only code</pre>")).toEqual([]);
  });

  it("starts with a short bit, and loses no words of a long text", () => {
    const text = Array.from({ length: 60 }, (_, i) => `This is sentence number ${i}.`).join(" ");
    const bits = said(`<p>${text}</p>`);
    expect(bits.join(" ")).toBe(text);
    expect(bits[0].length).toBeLessThanOrEqual(110);
    expect(Math.max(...bits.map((b) => b.length))).toBeLessThanOrEqual(380);
    const endless = "word ".repeat(300).trim();
    const parts = said(`<p>${endless}</p>`);
    expect(parts.join(" ").replace(/\s+/g, " ")).toBe(`${endless}.`);
    expect(Math.max(...parts.map((b) => b.length))).toBeLessThanOrEqual(380);
  });
});
