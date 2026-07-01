// Pure builder for the General-drawer "Claude Code hook" status + button. Buttons carry
// data-action (setup_hook / remove_hook); settings.ts binds them. No IO here.

export type HookStatus = "notSetUp" | "connected" | "stalePath" | "noHook";

const STATUS_TEXT: Record<HookStatus, string> = {
  connected: "Connected ✓",
  notSetUp: "Not set up",
  stalePath: "Needs re-link",
  noHook: "Hook file not found",
};

export function buildHookSetup(status: HookStatus, justChanged: boolean = false): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "sp-hook";
  wrap.dataset.status = status;

  const line = `<div class="sp-hook-status">Claude Code hook: <span class="sp-hook-state">${STATUS_TEXT[status]}</span></div>`;

  let control = "";
  if (status === "connected") {
    control = `<button class="sp-action" data-action="remove_hook">Remove integration</button>`;
  } else if (status === "notSetUp" || status === "stalePath") {
    control = `<button class="sp-action" data-action="setup_hook">Set up Claude Code integration</button>`;
  } else {
    // noHook: no button; explain.
    control = `<div class="sp-hook-note">mouse-alerts-hook.exe wasn't found next to the app — rebuild the hook.</div>`;
  }

  const note = justChanged ? `<div class="sp-hook-note">Restart your Claude Code sessions to apply.</div>` : "";

  wrap.innerHTML = line + control + note;
  return wrap;
}
