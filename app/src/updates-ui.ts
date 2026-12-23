// Pure builder for the "Updates" panel section. Buttons carry data-action; settings.ts binds
// them. State drives what renders; no invoke/IO here so it stays unit-testable.

import { escapeHtml } from "./escape";

export type UpdateState =
  | "disabled" | "idle" | "uptodate" | "available"
  | "checking" | "downloading" | "failed" | "error";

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
    case "disabled": return "This version doesn't update itself. New ones are on GitHub, under Releases.";
    case "checking": return "Checking for updates…";
    case "downloading": return (s.progress ?? 0) < 100 ? `Downloading… ${Math.round(s.progress ?? 0)}%` : "Installing. Mouse Alerts comes back by itself.";
    case "failed": return "That didn't work. Try again, or get it on GitHub, under Releases.";
    case "available": return `Update available: v${escapeHtml(s.version ?? "?")}`;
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

  const version = `<div class="sp-row"><span class="sp-row-label">Current version</span><span class="sp-updates-ver">v${escapeHtml(s.currentVersion)}</span></div>`;
  const status = `<div class="sp-updates-status">${updateStatusText(s)}</div>`;

  let controls = "";
  if (!s.enabled) {
    // built without the updater: status line only, no buttons
    controls = "";
  } else if (s.state === "available") {
    const notes = s.notes ? `<pre class="sp-updates-notes">${escapeHtml(s.notes)}</pre>` : "";
    controls = notes + btn("update_install", `Install v${escapeHtml(s.version ?? "")}`)
      + `<div class="sp-updates-status">Takes a few seconds. Your agents keep working.</div>`;
  } else if (s.state === "downloading" || s.state === "checking") {
    controls = ""; // in-progress: buttons hidden to prevent double-trigger
  } else if (s.state === "failed") {
    controls = btn("update_install", "Try again");
  } else {
    // idle / uptodate / error
    controls = btn("update_check", "Check now");
  }

  wrap.innerHTML = version + status + controls;
  return wrap;
}
