import { describe, it, expect } from "vitest";
import { navigateTo, goBack } from "./panel-nav";

function fakePanel(): HTMLElement {
  const p = document.createElement("div");
  p.dataset.view = "home";
  p.innerHTML =
    `<div class="sp-views">` +
    `<section class="sp-view" data-page="home"></section>` +
    `<section class="sp-view" data-page="focus"></section>` +
    `<section class="sp-view" data-page="general"></section>` +
    `</div>`;
  return p;
}

describe("panel navigation", () => {
  it("navigateTo activates the target page and records it on the root", () => {
    const p = fakePanel();
    navigateTo(p, "focus");
    expect(p.dataset.view).toBe("focus");
    expect(p.querySelector('.sp-view[data-page="focus"]')!.classList.contains("sp-active")).toBe(true);
    expect(p.querySelector('.sp-view[data-page="general"]')!.classList.contains("sp-active")).toBe(false);
  });

  it("switching pages deactivates the previous one", () => {
    const p = fakePanel();
    navigateTo(p, "focus");
    navigateTo(p, "general");
    expect(p.dataset.view).toBe("general");
    expect(p.querySelector('.sp-view[data-page="focus"]')!.classList.contains("sp-active")).toBe(false);
    expect(p.querySelector('.sp-view[data-page="general"]')!.classList.contains("sp-active")).toBe(true);
  });

  it("ignores unknown pages", () => {
    const p = fakePanel();
    navigateTo(p, "nope");
    expect(p.dataset.view).toBe("home");
    expect(p.querySelectorAll(".sp-active").length).toBe(0);
  });

  it("goBack returns to home and clears sp-active (home never gets it)", () => {
    const p = fakePanel();
    navigateTo(p, "focus");
    goBack(p);
    expect(p.dataset.view).toBe("home");
    expect(p.querySelectorAll(".sp-active").length).toBe(0);
  });
});
