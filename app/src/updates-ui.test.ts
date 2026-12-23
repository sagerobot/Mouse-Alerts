import { describe, it, expect } from "vitest";
import { buildUpdatesSection, updateStatusText, type UpdateStatus } from "./updates-ui";

const base: UpdateStatus = { enabled: true, currentVersion: "0.1.0", state: "idle" };

describe("updateStatusText", () => {
  it("summarizes each state", () => {
    expect(updateStatusText({ ...base, state: "disabled" })).toMatch(/GitHub/);
    expect(updateStatusText({ ...base, state: "uptodate" })).toMatch(/up to date/i);
    expect(updateStatusText({ ...base, state: "available", version: "0.2.0" })).toMatch(/0\.2\.0/);
    expect(updateStatusText({ ...base, state: "downloading", progress: 42 })).toMatch(/42/);
    expect(updateStatusText({ ...base, state: "downloading", progress: 100 })).toMatch(/installing/i);
    expect(updateStatusText({ ...base, state: "failed" })).toMatch(/GitHub/);
    expect(updateStatusText({ ...base, state: "error" })).toMatch(/error|failed/i);
  });
});

describe("buildUpdatesSection", () => {
  it("shows a muted note and no buttons without the updater", () => {
    const el = buildUpdatesSection({ ...base, enabled: false, state: "disabled" });
    expect(el.querySelector("[data-action='update_check']")).toBeNull();
    expect(el.textContent).toMatch(/GitHub/);
  });

  it("shows Check now when enabled and up to date", () => {
    const el = buildUpdatesSection({ ...base, state: "uptodate" });
    expect(el.querySelector("[data-action='update_check']")).not.toBeNull();
    expect(el.querySelector("[data-action='update_install']")).toBeNull();
    expect(el.textContent).toContain("0.1.0"); // current version shown
  });

  it("shows Install + notes when an update is available", () => {
    const el = buildUpdatesSection({ ...base, state: "available", version: "0.2.0", notes: "Cool stuff" });
    expect(el.querySelector("[data-action='update_install']")).not.toBeNull();
    expect(el.textContent).toContain("Cool stuff");
  });

  it("offers another try when installing failed", () => {
    const el = buildUpdatesSection({ ...base, state: "failed" });
    expect(el.querySelector("[data-action='update_install']")).not.toBeNull();
  });

  it("shows no buttons while checking", () => {
    const el = buildUpdatesSection({ ...base, state: "checking" });
    expect(el.querySelectorAll("[data-action]").length).toBe(0);
  });

  it("shows no buttons while downloading", () => {
    const el = buildUpdatesSection({ ...base, state: "downloading", progress: 42 });
    expect(el.querySelectorAll("[data-action]").length).toBe(0);
  });
});
