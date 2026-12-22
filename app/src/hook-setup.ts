// Pure builder for a General-drawer agent hook status + button. No IO here.

export type HookStatus = "notSetUp" | "connected" | "repliesOff" | "stalePath" | "noHook";
export type HookProvider = "claude" | "codex";

const STATUS_TEXT: Record<HookStatus, string> = {
  connected: "Connected ✓",
  repliesOff: "Alerts on, replies off",
  notSetUp: "Not set up",
  stalePath: "Needs re-link",
  noHook: "Hook file not found",
};

export function buildHookSetup(
  status: HookStatus,
  justChanged: boolean = false,
  provider: HookProvider = "claude",
): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "sp-hook";
  wrap.dataset.status = status;

  const label = provider === "codex" ? "Codex" : "Claude Code";
  const actionSuffix = provider === "codex" ? "_codex" : "";
  const line = `<div class="sp-hook-status">${label} hook: <span class="sp-hook-state">${STATUS_TEXT[status]}</span></div>`;

  let control = "";
  if (status === "connected") {
    control = `<button class="sp-action" data-action="remove${actionSuffix}_hook">Remove integration</button>`;
  } else if (status === "repliesOff") {
    control = `<button class="sp-action" data-action="setup_hook">Turn on replies from the box</button>`;
  } else if (status === "notSetUp" || status === "stalePath") {
    control = `<button class="sp-action" data-action="setup${actionSuffix}_hook">Set up ${label} integration</button>`;
  } else {
    // noHook: no button; explain.
    control = `<div class="sp-hook-note">mouse-alerts-hook.exe wasn't found next to the app — rebuild the hook.</div>`;
  }

  const restart = provider === "codex"
    ? "Restart Codex, then run /hooks once to review and trust it."
    : "Restart your Claude Code sessions to apply.";
  const note = justChanged ? `<div class="sp-hook-note">${restart}</div>` : "";

  wrap.innerHTML = line + control + note;
  return wrap;
}
