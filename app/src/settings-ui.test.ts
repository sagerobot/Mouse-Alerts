import { describe, it, expect } from "vitest";
import { buildPanel } from "./settings-ui";

describe("buildPanel", () => {
  it("renders the command center and four drawer headers", () => {
    const el = buildPanel();
    expect(el.querySelector(".sp-head")?.textContent).toContain("Mouse Alerts");
    expect(el.querySelector(".sp-master")).toBeTruthy();
    expect(el.querySelectorAll(".sp-tiles .sp-tile").length).toBeGreaterThanOrEqual(3);
    const drawers = [...el.querySelectorAll(".sp-drawer .sp-drawer-title")].map((d) => d.textContent);
    expect(drawers).toEqual(["General", "Appearance", "Attention", "Safety"]);
    expect(el.querySelector(".sp-tail")).toBeTruthy();
  });
});
