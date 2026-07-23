import { describe, expect, it } from "vitest";
import { buildCard, buildStatus } from "./enhance-ui";

const point = { point: "How long should the timer run?", key: "timer duration", options: ["3 s", "5 s"] };

describe("buildCard", () => {
  it("renders question, progress, one button per option, input, and skip", () => {
    const el = buildCard(point, 1, 3);
    expect(el.querySelector(".eh-question")!.textContent).toBe("How long should the timer run?");
    expect(el.querySelector(".eh-progress")!.textContent).toBe("2 of 3");
    const opts = [...el.querySelectorAll<HTMLButtonElement>(".eh-option")];
    expect(opts.map((b) => b.textContent)).toEqual(["3 s", "5 s"]);
    expect(el.querySelector("input.eh-custom")).not.toBeNull();
    expect(el.querySelector(".eh-skip")).not.toBeNull();
  });

  it("escapes html in point text and options", () => {
    const el = buildCard({ point: "<b>x</b>", key: "k", options: ["<i>o</i>", "b"] }, 0, 1);
    expect(el.querySelector(".eh-question")!.innerHTML).toContain("&lt;b&gt;");
    expect(el.querySelector(".eh-option")!.innerHTML).toContain("&lt;i&gt;");
  });
});

describe("buildStatus", () => {
  it("renders the label, with a spinner only when asked", () => {
    const busy = buildStatus("reading your prompt…", true);
    expect(busy.textContent).toContain("reading your prompt…");
    expect(busy.querySelector(".eh-spinner")).not.toBeNull();
    expect(buildStatus("Nothing vague found ✓", false).querySelector(".eh-spinner")).toBeNull();
  });
});
