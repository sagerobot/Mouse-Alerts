export type Payload = {
  kind: "approval" | "question" | "notification";
  project: string;
  tool: string;
  summary: string;
  detail: string;
  dangerous: boolean;
  reasons: string[];
  category?: string;
  peacockColor?: string | null;
};

export function basename(p: string): string {
  const t = p.replace(/[\\/]+$/, "");
  const i = Math.max(t.lastIndexOf("/"), t.lastIndexOf("\\"));
  return i >= 0 ? t.slice(i + 1) : t;
}

export function hostname(u: string): string {
  try { return new URL(u).hostname; } catch { return u; }
}

export function glanceLine(p: Payload): string {
  if (p.kind === "notification") return p.summary || "Claude is waiting";
  if (p.kind === "question") return p.summary || "Claude has a question for you";
  if (p.summary) return p.summary;
  const b = basename(p.detail);
  switch (p.tool) {
    case "Edit": case "Write": case "MultiEdit": case "NotebookEdit": return `Edit ${b}`;
    case "Read": case "Glob": case "Grep": return `Read ${b}`;
    case "WebFetch": case "WebSearch": return `Fetch ${hostname(p.detail)}`;
    default: return `${p.tool || "Run"} ${b}`.trim();
  }
}

const CATEGORY_LABELS: Record<string, string> = {
  git: "Git", run: "Run", edit: "Edit", read: "Read",
  web: "Web", ask: "Ask", wait: "Wait", tool: "Tool",
};
export function categoryMeta(cat: string): { label: string; icon: string } {
  const key = CATEGORY_LABELS[cat] ? cat : "tool";
  return { label: CATEGORY_LABELS[key], icon: key };
}

export function renderBox(p: Payload, onDecision: (d: "allow" | "deny" | "ask") => void): HTMLElement {
  const box = document.createElement("div");
  box.className = "ma-box" + (p.dangerous ? " ma-danger" : "");

  // Manual close (safety hatch): defers to the terminal, same as an auto-dismiss.
  const close = document.createElement("button");
  close.className = "ma-close";
  close.dataset.action = "ask";
  close.textContent = "×"; // ×
  close.setAttribute("aria-label", "Close");
  close.addEventListener("click", () => onDecision("ask"));
  box.appendChild(close);

  const project = document.createElement("div");
  project.className = "ma-project";
  project.textContent = p.project;
  box.appendChild(project);

  if (p.kind === "notification") {
    // Fire-and-forget "Claude is waiting for you" alert — no decision, just acknowledge.
    const msg = document.createElement("div");
    msg.className = "ma-summary";
    msg.textContent = p.summary || "Claude is waiting for you";
    box.appendChild(msg);

    const ok = button("ask", "OK");
    ok.addEventListener("click", () => onDecision("ask"));
    box.appendChild(actions([ok]));
    return box;
  }

  if (p.kind === "question") {
    const msg = document.createElement("div");
    msg.className = "ma-summary";
    msg.textContent = p.summary || "Claude has a question for you";
    box.appendChild(msg);

    // Show the option labels (read-only) so you know what's being asked at a glance.
    if (p.detail) {
      const opts = document.createElement("pre");
      opts.className = "ma-detail";
      opts.textContent = p.detail;
      box.appendChild(opts);
    }

    const hint = document.createElement("div");
    hint.className = "ma-reasons";
    hint.textContent = "Answer in the terminal";
    box.appendChild(hint);

    // OK must DEFER to the terminal ("ask"), not "allow" — allowing an AskUserQuestion
    // auto-answers it (picks a default) so you never get to choose.
    const ok = button("ask", "OK");
    ok.addEventListener("click", () => onDecision("ask"));
    box.appendChild(actions([ok]));
    return box;
  }

  const summary = document.createElement("div");
  summary.className = "ma-summary";
  summary.textContent = `${p.tool}: ${p.summary || p.detail}`;
  box.appendChild(summary);

  if (p.dangerous) {
    const detail = document.createElement("pre");
    detail.className = "ma-detail";
    detail.textContent = p.detail;
    box.appendChild(detail);

    const why = document.createElement("div");
    why.className = "ma-reasons";
    why.textContent = p.reasons.join(", ");
    box.appendChild(why);
  }

  const approve = button("allow", "Approve");
  const deny = button("deny", "Deny");
  if (p.dangerous) {
    approve.disabled = true;
    setTimeout(() => { approve.disabled = false; }, 1000);
  }
  approve.addEventListener("click", () => onDecision("allow"));
  deny.addEventListener("click", () => onDecision("deny"));
  box.appendChild(actions([approve, deny]));
  return box;
}

function button(action: string, label: string): HTMLButtonElement {
  const b = document.createElement("button");
  b.dataset.action = action;
  b.textContent = label;
  b.className = "ma-btn ma-btn-" + action;
  return b;
}

function actions(children: HTMLElement[]): HTMLElement {
  const row = document.createElement("div");
  row.className = "ma-actions";
  children.forEach((c) => row.appendChild(c));
  return row;
}
