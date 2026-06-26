export type Payload = {
  kind: "approval" | "question";
  project: string;
  tool: string;
  summary: string;
  detail: string;
  dangerous: boolean;
  reasons: string[];
};

export function renderBox(p: Payload, onDecision: (d: "allow" | "deny" | "ask") => void): HTMLElement {
  const box = document.createElement("div");
  box.className = "ma-box" + (p.dangerous ? " ma-danger" : "");

  const project = document.createElement("div");
  project.className = "ma-project";
  project.textContent = p.project;
  box.appendChild(project);

  if (p.kind === "question") {
    const msg = document.createElement("div");
    msg.className = "ma-summary";
    msg.textContent = "Claude has a question for you";
    box.appendChild(msg);

    const ok = button("allow", "OK");
    ok.addEventListener("click", () => onDecision("allow"));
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
