export type Payload = {
  /** Which alert this is; every click reports it back. 0 = the "Test box" preview. */
  id: number;
  kind: "approval" | "question" | "notification";
  project: string;
  tool: string;
  summary: string;
  detail: string;
  dangerous: boolean;
  reasons: string[];
  category?: string;
  peacockColor?: string | null;
  theme?: string;
  textScale?: number;
  reduceMotion?: boolean;
  themeFaithful?: boolean;
  playSound?: boolean;
  soundChime?: string;
  soundVolume?: number;
  options?: { label: string; description: string }[];
  answerable?: boolean;
  summaryPending?: boolean;
  aiSummary?: string | null;
  turn?: number;
  /** Which session (or project, if unknown) a notification is about. */
  source?: string;
  /** This alert, across every time it is put in the box (`id` changes each time). */
  alert?: number;
  /** The session can take a reply typed here. */
  canReply?: boolean;
  /** The end of what the agent said; only sent along with `canReply`. */
  message?: string | null;
  quickReplies?: string[];
};

export type ReplyHandlers = {
  /** Rejects with a message to show when the reply was not delivered. */
  send: (text: string) => Promise<void>;
  /** Called when the field is entered, edited or left. `active`: it has the cursor or text in it. */
  draft?: (text: string, active: boolean) => void;
  /** What was already written before an approval took the box over. */
  initial?: string;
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
  if (p.kind === "notification") return "Waiting for you";
  if (p.kind === "question") return p.summary || "Claude has a question";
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
  web: "Web", ask: "Question", wait: "Waiting", tool: "Tool",
};
export function categoryMeta(cat: string): { label: string; icon: string } {
  const key = CATEGORY_LABELS[cat] ? cat : "tool";
  return { label: CATEGORY_LABELS[key], icon: key };
}

const ICONS: Record<string, string> = {
  git: '<line x1="6" y1="3" x2="6" y2="15"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/>',
  run: '<polyline points="5 7 10 12 5 17"/><line x1="13" y1="17" x2="19" y2="17"/>',
  edit: '<path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"/>',
  read: '<path d="M4 4h11l5 5v11a0 0 0 0 1 0 0H4z"/><polyline points="14 4 14 9 19 9"/>',
  web: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a15 15 0 0 1 0 18M12 3a15 15 0 0 0 0 18"/>',
  ask: '<path d="M9.1 9a3 3 0 1 1 4.5 2.6c-.9.5-1.6 1.2-1.6 2.4"/><line x1="12" y1="18" x2="12" y2="18.01"/>',
  wait: '<path d="M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9"/><path d="M13.7 21a2 2 0 0 1-3.4 0"/>',
  tool: '<circle cx="12" cy="12" r="3"/>',
  media: '<rect x="6" y="5" width="4" height="14" rx="1"/><rect x="14" y="5" width="4" height="14" rx="1"/>',
};

const SUMMARY_DOTS = '<span class="ma-summary-dots"><span></span><span></span><span></span></span>';

function svgIcon(key: string): string {
  const body = ICONS[key] ?? ICONS.tool;
  return `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">${body}</svg>`;
}

export function renderBox(
  p: Payload,
  onDecision: (d: "allow" | "deny" | "ask") => void,
  onEngage?: () => void | Promise<void>,
  onAnswer?: (index: number) => void | Promise<void>,
  onToggleMedia?: () => void | Promise<void>,
  reply?: ReplyHandlers,
): HTMLElement {
  const cat = p.category || (p.kind === "notification" ? "wait" : p.kind === "question" ? "ask" : "run");
  const meta = categoryMeta(cat); // normalise before setting data-attribute
  const box = document.createElement("div");
  box.className = "ma-box" + (p.dangerous ? " ma-danger" : "");
  box.dataset.category = meta.icon; // always a known key; unknown cats map to "tool"

  // Shared large category icon — hidden by default; the "panel" theme reveals it.
  const big = document.createElement("div");
  big.className = "ma-bigicon";
  big.innerHTML = svgIcon(meta.icon);
  box.appendChild(big);

  if (p.peacockColor) box.style.setProperty("--ambient", p.peacockColor);

  // Close (safety hatch) — defers to terminal. Lives at the far right of the header band.
  const close = document.createElement("button");
  close.className = "ma-close"; close.dataset.action = "ask";
  close.textContent = "×"; close.setAttribute("aria-label", "Close");
  close.addEventListener("click", () => onDecision("ask"));

  // Header band: project + category chip + close.
  const band = document.createElement("div");
  band.className = "ma-band";
  const project = document.createElement("div");
  project.className = "ma-project";
  project.textContent = p.project;
  const chip = document.createElement("div");
  chip.className = "ma-chip";
  chip.innerHTML = `<span class="ma-chip-icon">${svgIcon(meta.icon)}</span>${meta.label}`;
  band.appendChild(project); band.appendChild(chip); band.appendChild(close);
  box.appendChild(band);

  // Danger reason chip (above the glance line).
  if (p.dangerous && p.reasons.length) {
    const why = document.createElement("div");
    why.className = "ma-reasons";
    why.textContent = "⚠ " + p.reasons.join(", ");
    box.appendChild(why);
  }

  // Glance line.
  const glance = document.createElement("div");
  glance.className = "ma-glance";
  glance.textContent = glanceLine(p);
  box.appendChild(glance);

  // There is something to read, not just a command to approve.
  box.classList.toggle("ma-wide", p.kind === "question" || !!p.message);

  // AI summary slot (Notification only). Reserved at creation with a fixed two-line height —
  // the window anchors the OK button under the cursor at show time, so content arriving later
  // must never move it. The shimmer swaps to text via applySummary (ma://alert-summary) or
  // fades out via fadeSummary (16s timeout in main.ts); geometry never changes.
  if (p.kind === "notification" && (p.aiSummary || p.summaryPending)) {
    const slot = document.createElement("div");
    slot.className = "ma-summary";
    if (p.aiSummary) {
      slot.classList.add("ma-summary-ready");
      slot.textContent = p.aiSummary;
    } else {
      slot.classList.add("ma-summary-pending");
      slot.innerHTML = SUMMARY_DOTS;
    }
    box.appendChild(slot);
  }

  if (p.kind === "notification" && p.message) {
    const said = document.createElement("div");
    said.className = "ma-message";
    said.textContent = p.message;
    box.appendChild(said);
  }

  // What an agent wrote around its question; for the others `detail` only repeats the options.
  if (p.kind === "question" && p.canReply && p.detail) {
    const context = document.createElement("div");
    context.className = "ma-message";
    context.textContent = p.detail;
    box.appendChild(context);
  }

  // Question options as cards (label + description); else the plain detail block.
  if (p.kind === "question" && p.options && p.options.length) {
    const list = document.createElement("div");
    list.className = "ma-options";
    p.options.forEach((opt, i) => {
      const card = document.createElement("div");
      card.className = "ma-option";
      const label = document.createElement("div");
      label.className = "ma-option-label";
      label.textContent = opt.label;
      const desc = document.createElement("div");
      desc.className = "ma-option-desc";
      desc.textContent = opt.description;
      card.appendChild(label);
      if (opt.description) card.appendChild(desc);
      if (p.answerable) {
        card.classList.add("ma-option-clickable");
        card.addEventListener("click", async () => {
          // Best-effort like onEngage above: the deferral must always run even if the
          // daemon's answer_question call rejects.
          try {
            await onAnswer?.(i + 1); // 1-based option index
          } catch {
            /* best-effort: ignore answer failures */
          }
          onDecision("ask");
        });
      }
      list.appendChild(card);
    });
    box.appendChild(list);
  } else if (p.detail && !(p.kind === "question" && p.canReply)) {
    const detail = document.createElement("pre");
    detail.className = "ma-detail";
    detail.textContent = p.detail;
    box.appendChild(detail);
  }

  // Actions. Notification + question get a single OK that engages then defers ("ask").
  if (p.kind === "notification" || p.kind === "question") {
    const ok = button("ask", p.kind !== "question" ? "OK" : p.canReply ? "In terminal" : "Answer in terminal");
    ok.addEventListener("click", async () => {
      // Engage (pause / exit-fullscreen) is best-effort: if it rejects, swallow it so the
      // deferral below always runs. The user's decision must never hang on a side-effect.
      try {
        await onEngage?.();
      } catch {
        /* best-effort: ignore engage failures */
      }
      onDecision("ask");
    });
    // Secondary manual pause/play control: does NOT decide/defer the alert, just toggles the
    // current media session. Best-effort, same swallow-and-continue pattern as the others —
    // though here there's nothing to defer to, so a rejection is simply ignored.
    const mediaToggle = document.createElement("button");
    mediaToggle.className = "ma-btn ma-btn-media";
    mediaToggle.dataset.action = "toggle-media";
    mediaToggle.setAttribute("aria-label", "Pause or resume media");
    mediaToggle.title = "Pause or resume media";
    mediaToggle.innerHTML = svgIcon("media");
    mediaToggle.addEventListener("click", async () => {
      try {
        await onToggleMedia?.();
      } catch {
        /* best-effort: ignore media-toggle failures */
      }
    });
    const send = p.canReply && reply
      ? replyForm(box, p.quickReplies ?? [], reply) : null;
    box.appendChild(actions(send ? [mediaToggle, ok, send] : [mediaToggle, ok]));
    return box;
  }

  const approve = button("allow", "Approve");
  const deny = button("deny", "Deny");
  if (p.dangerous) {
    approve.disabled = true;
    setTimeout(() => { approve.disabled = false; }, 1000);
  }
  approve.addEventListener("click", () => onDecision("allow"));
  deny.addEventListener("click", () => onDecision("deny"));
  box.appendChild(actions([approve, deny])); // Approve always first.
  return box;
}

const REPLY_HINT = "Enter sends, Shift+Enter for a new line";

/** Add the reply field and one-click replies to `box`; returns the Send button. */
function replyForm(box: HTMLElement, quick: string[], reply: ReplyHandlers): HTMLButtonElement {
  const field = document.createElement("textarea");
  field.className = "ma-reply";
  field.rows = 2;
  field.placeholder = "Type a reply…";
  field.setAttribute("aria-label", "Reply");
  field.value = reply.initial ?? "";
  const note = document.createElement("div");
  note.className = "ma-reply-note";
  note.setAttribute("role", "status");
  note.textContent = REPLY_HINT;
  const send = button("allow", "Send");
  send.dataset.action = "reply";
  const chips = document.createElement("div");
  chips.className = "ma-replies";

  let sending = false;
  const update = () => { send.disabled = sending || !field.value.trim(); };
  const submit = async (text: string) => {
    if (sending || !text.trim()) return;
    sending = true;
    field.readOnly = true;
    note.classList.remove("ma-reply-failed");
    note.textContent = "Sending…";
    update();
    try {
      await reply.send(text);
    } catch (e) {
      note.classList.add("ma-reply-failed");
      note.textContent = typeof e === "string" ? e : "That didn't send. Your text is still here.";
      sending = false;
      field.readOnly = false;
      update();
    }
  };
  field.addEventListener("input", () => { update(); reply.draft?.(field.value, true); });
  field.addEventListener("focus", () => reply.draft?.(field.value, true));
  field.addEventListener("blur", () => reply.draft?.(field.value, !!field.value.trim()));
  field.addEventListener("keydown", (e) => {
    if (e.key !== "Enter" || e.shiftKey || e.isComposing) return;
    e.preventDefault();
    void submit(field.value);
  });
  send.addEventListener("click", () => submit(field.value));
  // A question's options are complete answers too.
  box.querySelectorAll<HTMLElement>(".ma-option").forEach((card) => {
    card.classList.add("ma-option-clickable");
    card.addEventListener("click", () => submit(card.querySelector(".ma-option-label")!.textContent!));
  });
  for (const text of quick) {
    const chip = document.createElement("button");
    chip.className = "ma-quick";
    chip.textContent = text;
    chip.title = `Send: ${text}`;
    chip.addEventListener("click", () => submit(text));
    chips.appendChild(chip);
  }
  update();
  box.append(field, ...(quick.length ? [chips] : []), note);
  return send;
}

/** The button the alert window anchors under the cursor: the primary action, never a
 *  secondary control like the media toggle. Approve on approvals, OK on notification/question. */
export function primaryButton(box: HTMLElement): HTMLElement | null {
  return box.querySelector<HTMLElement>(".ma-btn-ask")
    ?? box.querySelector<HTMLElement>(".ma-btn-allow")
    ?? box.querySelector<HTMLElement>(".ma-btn");
}

/** Fill the reserved summary slot with the generated text (late arrival via
 *  ma://alert-summary, after the box is already up). No-op without a slot. */
export function applySummary(box: HTMLElement, text: string): void {
  const slot = box.querySelector<HTMLElement>(".ma-summary");
  if (!slot) return;
  slot.classList.remove("ma-summary-pending", "ma-summary-faded");
  slot.classList.add("ma-summary-ready");
  slot.textContent = text;
}

/** Quietly fade out a shimmer that never got its summary (generation failed or timed out).
 *  The slot keeps its reserved height so the OK button never moves — a disappearing shimmer
 *  is the whole error UX. No-op if the summary already landed. */
export function fadeSummary(box: HTMLElement): void {
  const slot = box.querySelector<HTMLElement>(".ma-summary");
  if (!slot || slot.classList.contains("ma-summary-ready")) return;
  slot.classList.add("ma-summary-faded");
}

export type RetargetEvent = { source: string; turn: number; message?: string | null };

/** The visible notification's session finished another turn: show what it says now, and wait for
 *  that turn's summary. Returns false when the box isn't about that session. */
export function retarget(box: HTMLElement, p: Payload, e: RetargetEvent): boolean {
  if (p.kind !== "notification" || p.source !== e.source) return false;
  p.turn = e.turn;
  const said = box.querySelector<HTMLElement>(".ma-message");
  if (said && e.message) {
    said.style.minHeight = `${said.offsetHeight}px`; // a shorter message must not move the buttons
    said.textContent = e.message;
  }
  const slot = box.querySelector<HTMLElement>(".ma-summary");
  if (slot) {
    slot.className = "ma-summary ma-summary-pending";
    slot.innerHTML = SUMMARY_DOTS;
  }
  return true;
}

/** Swallow every click on `box` until the returned function is called. A new box appears right
 *  under the cursor, so a click already on its way to something else must not approve it. */
export function guardClicks(box: HTMLElement): () => void {
  const swallow = (e: Event) => { e.stopImmediatePropagation(); e.preventDefault(); };
  box.addEventListener("click", swallow, true);
  return () => box.removeEventListener("click", swallow, true);
}

export type SummaryEvent = { project: string; turn: number; summary: string };

/** Gate for a live ma://alert-summary event: only a Notification box for the exact same
 *  project AND turn may consume it (multi-session safety; stale generations no-op). */
export function summaryEventMatches(p: Payload, e: SummaryEvent): boolean {
  return p.kind === "notification" && p.project === e.project && p.turn === e.turn && !!e.summary;
}

function button(action: string, label: string): HTMLButtonElement {
  const b = document.createElement("button");
  b.dataset.action = action; b.textContent = label;
  b.className = "ma-btn ma-btn-" + action;
  return b;
}

function actions(children: HTMLElement[]): HTMLElement {
  const row = document.createElement("div");
  row.className = "ma-actions";
  children.forEach((c) => row.appendChild(c));
  return row;
}
