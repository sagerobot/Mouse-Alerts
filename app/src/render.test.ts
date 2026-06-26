import { describe, it, expect, vi } from "vitest";
import { renderBox, type Payload } from "./render";

const base: Payload = {
  kind: "approval", project: "Mouse Alerts", tool: "Bash",
  summary: "Run the test suite", detail: "npm test", dangerous: false, reasons: [],
};

describe("renderBox", () => {
  it("shows project, summary and Approve/Deny for a normal approval", () => {
    const el = renderBox(base, () => {});
    expect(el.querySelector(".ma-project")?.textContent).toContain("Mouse Alerts");
    expect(el.querySelector(".ma-summary")?.textContent).toContain("Run the test suite");
    expect(el.querySelector('[data-action="allow"]')).toBeTruthy();
    expect(el.querySelector('[data-action="deny"]')).toBeTruthy();
    expect(el.classList.contains("ma-danger")).toBe(false);
  });

  it("adds danger class, shows detail, and disables Approve briefly when dangerous", () => {
    const el = renderBox({ ...base, detail: "rm -rf build", dangerous: true, reasons: ["Destructive file operation"] }, () => {});
    expect(el.classList.contains("ma-danger")).toBe(true);
    expect(el.querySelector(".ma-detail")?.textContent).toContain("rm -rf build");
    const approve = el.querySelector('[data-action="allow"]') as HTMLButtonElement;
    expect(approve.disabled).toBe(true); // re-enabled by a timer in the real app
    expect(el.querySelector(".ma-reasons")?.textContent).toContain("Destructive file operation");
  });

  it("renders a question showing its text and options, with an OK that defers to the terminal", () => {
    const onDecision = vi.fn();
    const el = renderBox(
      { ...base, kind: "question", summary: "Which database?", detail: "Postgres\nSQLite" },
      onDecision,
    );
    // Shows the actual question and option labels so the user can read it.
    expect(el.querySelector(".ma-summary")?.textContent).toContain("Which database?");
    expect(el.querySelector(".ma-detail")?.textContent).toContain("Postgres");
    expect(el.querySelector(".ma-detail")?.textContent).toContain("SQLite");
    // Single OK button in the actions row (the × close button also uses "ask").
    const ok = el.querySelector('.ma-actions [data-action="ask"]') as HTMLButtonElement;
    expect(ok?.textContent).toContain("OK");
    expect(el.querySelector('[data-action="deny"]')).toBeNull();
    // OK defers to the terminal ("ask") instead of auto-answering ("allow").
    ok.click();
    expect(onDecision).toHaveBeenCalledWith("ask");
  });

  it("renders a notification as a 'Claude is waiting' alert with an OK that closes", () => {
    const spy = vi.fn();
    const el = renderBox({ ...base, kind: "notification", summary: "Claude is waiting for you" }, spy);
    expect(el.querySelector(".ma-summary")?.textContent).toContain("Claude is waiting for you");
    expect(el.querySelector('[data-action="deny"]')).toBeNull();
    const ok = el.querySelector('.ma-actions [data-action="ask"]') as HTMLButtonElement;
    expect(ok?.textContent).toContain("OK");
    ok.click();
    expect(spy).toHaveBeenCalledWith("ask");
  });

  it("has an X close button that defers to the terminal (ask)", () => {
    const spy = vi.fn();
    const el = renderBox(base, spy);
    const close = el.querySelector(".ma-close") as HTMLButtonElement;
    expect(close).toBeTruthy();
    close.click();
    expect(spy).toHaveBeenCalledWith("ask");
  });

  it("calls onDecision with the clicked action", () => {
    const spy = vi.fn();
    const el = renderBox(base, spy);
    (el.querySelector('[data-action="deny"]') as HTMLButtonElement).click();
    expect(spy).toHaveBeenCalledWith("deny");

    const allowSpy = vi.fn();
    const allowEl = renderBox(base, allowSpy);
    (allowEl.querySelector('[data-action="allow"]') as HTMLButtonElement).click();
    expect(allowSpy).toHaveBeenCalledWith("allow");
  });
});
