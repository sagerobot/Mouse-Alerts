// Pure builder for the "Updates" panel section. Buttons carry data-action; settings.ts binds
// them. State drives what renders; no invoke/IO here so it stays unit-testable.

export type UpdateState =
  | "disabled" | "idle" | "uptodate" | "available"
  | "checking" | "downloading" | "ready" | "error";

export type UpdateStatus = {
  enabled: boolean;
  currentVersion: string;
  state: UpdateState;
  version?: string | null;
  notes?: string | null;
  progress?: number; // 0..100 while downloading
};

export function updateStatusText(s: UpdateStatus): string {
  switch (s.state) {
    case "disabled": return "Updates are managed by your dev build.";
    case "checking": return "Checking for updates…";
    case "downloading": return `Downloading… ${Math.round(s.progress ?? 0)}%`;
    case "ready": return "Update ready — restart to finish.";
    case "available": return `Update available: v${s.version ?? "?"}`;
    case "error": return "Update check failed. Try again later.";
    case "uptodate": return "You are up to date.";
    default: return "";
  }
}

function btn(action: string, label: string): string {
  return `<button class="sp-action" data-action="${action}">${label}</button>`;
}

export function buildUpdatesSection(s: UpdateStatus): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "sp-updates";

  const version = `<div class="sp-row"><span class="sp-row-label">Current version</span><span class="sp-updates-ver">v${s.currentVersion}</span></div>`;
  const status = `<div class="sp-updates-status">${updateStatusText(s)}</div>`;

  let controls = "";
  if (!s.enabled) {
    // dev build: status line only, no buttons
    controls = "";
  } else if (s.state === "available") {
    const notes = s.notes ? `<pre class="sp-updates-notes">${escapeHtml(s.notes)}</pre>` : "";
    controls = notes + btn("update_install", `Install v${s.version ?? ""}`) + btn("update_check", "Check again");
  } else if (s.state === "downloading" || s.state === "checking") {
    controls = ""; // in-progress: buttons hidden to prevent double-trigger
  } else if (s.state === "ready") {
    controls = btn("update_restart", "Restart now") + btn("update_later", "Later");
  } else {
    // idle / uptodate / error
    controls = btn("update_check", "Check now");
  }

  wrap.innerHTML = version + status + controls;
  return wrap;
}

function escapeHtml(s: string): string {
  return s.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" }[c] as string));
}
