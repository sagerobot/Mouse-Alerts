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
