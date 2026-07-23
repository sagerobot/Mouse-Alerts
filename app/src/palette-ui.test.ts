import { describe, it, expect } from "vitest";
import { buildPalette } from "./palette-ui";

describe("buildPalette", () => {
  it("renders one button per response with its text", () => {
    const el = buildPalette(["sounds good", "approved"]);
    const items = el.querySelectorAll<HTMLButtonElement>(".qr-item");
    expect(items.length).toBe(2);
    expect(items[0].textContent).toBe("sounds good");
    expect(items[1].textContent).toBe("approved");
  });

  it("escapes HTML in responses (no injection)", () => {
    const el = buildPalette(["<img src=x onerror=alert(1)>"]);
    const item = el.querySelector<HTMLButtonElement>(".qr-item")!;
    expect(item.querySelector("img")).toBeNull();
    expect(item.textContent).toBe("<img src=x onerror=alert(1)>");
  });
});

describe("buildPalette AI section", () => {
  it("renders canned replies only when ai is empty", () => {
    const el = buildPalette(["yes", "no"], []);
    expect(el.querySelectorAll(".qr-item").length).toBe(2);
    expect(el.querySelector(".qr-ai-head")).toBeNull();
  });

  it("renders an AI section under the canned replies", () => {
    const el = buildPalette(["yes"], ["commit it", "run tests first"]);
    const items = [...el.querySelectorAll(".qr-item")];
    expect(items.length).toBe(3);
    expect(el.querySelector(".qr-ai-head")?.textContent).toContain("AI");
    expect(items[1].classList.contains("qr-ai")).toBe(true);
    expect(items[2].textContent).toBe("run tests first");
  });

  it("renders ai-only palettes and escapes html", () => {
    const el = buildPalette([], ["<b>bold</b>"]);
    expect(el.querySelectorAll(".qr-item.qr-ai").length).toBe(1);
    expect(el.querySelector(".qr-item")!.innerHTML).toContain("&lt;b&gt;");
  });
});

describe("enhance rows", () => {
  it("renders enhance and undo rows only when flagged", () => {
    const none = buildPalette(["a"], []);
    expect(none.querySelector(".qr-enhance")).toBeNull();
    expect(none.querySelector(".qr-undo")).toBeNull();
    const both = buildPalette(["a"], [], { canEnhance: true, canUndo: true });
    expect(both.querySelector(".qr-enhance")!.textContent).toContain("Enhance prompt");
    expect(both.querySelector(".qr-undo")!.textContent).toContain("Undo enhance");
  });

  it("renders enhance-only palette with no replies", () => {
    const el = buildPalette([], [], { canEnhance: true, canUndo: false });
    expect(el.querySelectorAll(".qr-item").length).toBe(1);
  });
});
