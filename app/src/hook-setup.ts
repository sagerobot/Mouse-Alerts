// Pure builder for a General-drawer agent hook status + button. No IO here.

export type HookStatus = "notSetUp" | "connected" | "repliesOff" | "stalePath" | "noHook";
export type HookProvider = "claude" | "codex" | "omp";

export const LABEL: Record<HookProvider, string> = { claude: "Claude Code", codex: "Codex", omp: "OMP" };

const STATUS_TEXT: Record<HookStatus, string> = {
  connected: "Connected ✓",
  repliesOff: "Alerts on, replies off",
  notSetUp: "Not set up",
  stalePath: "Needs a repair: the app has moved",
  noHook: "Hook file not found",
};

/** What is left to do after setting up or removing an integration. */
export const restartNote = (provider: HookProvider): string => provider === "codex"
  ? "Restart Codex, then run /hooks once to review and trust it."
  : `Restart your ${LABEL[provider]} sessions to apply.`;

export function buildHookSetup(
  status: HookStatus,
  justChanged: boolean = false,
  provider: HookProvider = "claude",
): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "sp-hook";
  wrap.dataset.status = status;

  const label = LABEL[provider];
  const [setup, remove] = provider === "omp" ? ["setup_omp", "remove_omp"]
    : provider === "codex" ? ["setup_codex_hook", "remove_codex_hook"] : ["setup_hook", "remove_hook"];
  const line = `<div class="sp-hook-status">${label}<span class="sp-hook-state">${STATUS_TEXT[status]}</span></div>`;

  let control = "";
  if (status === "connected") {
    control = `<button class="sp-action" data-action="${remove}">Disconnect</button>`;
  } else if (status === "repliesOff") {
    control = `<button class="sp-action" data-action="setup_hook">Turn on replies</button>`;
  } else if (status === "notSetUp" || status === "stalePath") {
    control = `<button class="sp-action" data-action="${setup}">${status === "stalePath" ? "Repair" : "Connect"} ${label}</button>`;
  } else {
    // noHook: no button; explain.
    control = `<div class="sp-hook-note">mouse-alerts-hook.exe wasn't found next to the app — rebuild the hook.</div>`;
  }

  const note = justChanged ? `<div class="sp-hook-note">${restartNote(provider)}</div>` : "";

  wrap.innerHTML = line + control + note;
  return wrap;
}
