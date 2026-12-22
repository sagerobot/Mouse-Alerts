import { describe, it, expect } from "vitest";
import { buildHookSetup } from "./hook-setup";

describe("buildHookSetup", () => {
  it("offers Set up when not set up", () => {
    const el = buildHookSetup("notSetUp");
    expect(el.textContent).toMatch(/not set up/i);
    expect(el.querySelector('[data-action="setup_hook"]')).not.toBeNull();
    expect(el.querySelector('[data-action="remove_hook"]')).toBeNull();
  });

  it("offers Remove when connected", () => {
    const el = buildHookSetup("connected");
    expect(el.textContent).toMatch(/connected/i);
    expect(el.querySelector('[data-action="remove_hook"]')).not.toBeNull();
    expect(el.querySelector('[data-action="setup_hook"]')).toBeNull();
  });

  it("offers to turn on replies when only alerts are connected", () => {
    const el = buildHookSetup("repliesOff");
    expect(el.querySelector('[data-action="setup_hook"]')?.textContent).toMatch(/replies/i);
  });

  it("offers Set up (re-link) when the path is stale", () => {
    const el = buildHookSetup("stalePath");
    expect(el.textContent).toMatch(/re-link|needs/i);
    expect(el.querySelector('[data-action="setup_hook"]')).not.toBeNull();
  });

  it("disables the button and explains when the hook exe is missing", () => {
    const el = buildHookSetup("noHook");
    expect(el.textContent).toMatch(/not found/i);
    expect(el.querySelector("[data-action]")).toBeNull();
  });

  it("shows the restart note after a change", () => {
    const el = buildHookSetup("connected", true);
    expect(el.textContent).toMatch(/restart/i);
  });

  it("sets up and removes OMP separately", () => {
    expect(buildHookSetup("notSetUp", false, "omp").querySelector('[data-action="setup_omp"]')?.textContent).toMatch(/OMP/);
    const on = buildHookSetup("connected", true, "omp");
    expect(on.querySelector('[data-action="remove_omp"]')).not.toBeNull();
    expect(on.textContent).toMatch(/restart your OMP sessions/i);
  });

  it("uses Codex-specific actions and trust guidance", () => {
    const el = buildHookSetup("notSetUp", true, "codex");
    expect(el.textContent).toMatch(/codex/i);
    expect(el.textContent).toMatch(/\/hooks/i);
    expect(el.querySelector('[data-action="setup_codex_hook"]')).not.toBeNull();
    expect(el.querySelector('[data-action="setup_hook"]')).toBeNull();
  });
});
