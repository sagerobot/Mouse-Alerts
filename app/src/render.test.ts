import { describe, it, expect, vi } from "vitest";
import {
  renderBox, primaryButton, type Payload, glanceLine, basename, hostname, categoryMeta,
  applySummary, fadeSummary, guardClicks, retarget, summaryEventMatches, type SummaryEvent,
} from "./render";

const base: Payload = {
  id: 1, kind: "approval", project: "Mouse Alerts", tool: "Bash",
  summary: "Run the test suite", detail: "npm test", dangerous: false, reasons: [],
};

describe("guardClicks", () => {
  it("ignores clicks already in flight when the box appears, then lets them through", () => {
    const onDecision = vi.fn();
    const el = renderBox(base, onDecision);
    const approve = el.querySelector('[data-action="allow"]') as HTMLButtonElement;
    const allow = guardClicks(el);
    approve.click();
    (el.querySelector(".ma-close") as HTMLButtonElement).click();
    expect(onDecision).not.toHaveBeenCalled();
    allow();
    approve.click();
    expect(onDecision.mock.calls).toEqual([["allow"]]);
  });
});

describe("replying", () => {
  const waiting: Payload = {
    ...base, kind: "notification", summary: "Claude is waiting for you", detail: "",
    canReply: true, message: "Shall I <b>merge</b> it?", quickReplies: ["sounds good"],
  };
  const setup = (send: (t: string) => Promise<void>, initial?: string) => {
    const onDecision = vi.fn();
    const draft = vi.fn();
    const el = renderBox(waiting, onDecision, undefined, undefined, undefined, { send, draft, initial });
    const field = el.querySelector("textarea")!;
    return {
      el, field, onDecision, draft,
      sendButton: el.querySelector<HTMLButtonElement>('[data-action="reply"]')!,
      type: (t: string) => { field.value = t; field.dispatchEvent(new Event("input")); },
      press: (init: KeyboardEventInit) =>
        field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", cancelable: true, ...init })),
    };
  };

  it("sends the typed text once on Enter, without also dismissing the alert", async () => {
    const send = vi.fn(() => new Promise<void>(() => {}));
    const b = setup(send);
    expect(b.sendButton.disabled).toBe(true);
    b.press({});
    b.type("yes, but keep the tests");
    b.press({ shiftKey: true });
    b.press({ isComposing: true });
    expect(send).not.toHaveBeenCalled();
    b.press({});
    b.press({});
    b.sendButton.click();
    expect(send.mock.calls).toEqual([["yes, but keep the tests"]]);
    expect(b.onDecision).not.toHaveBeenCalled();
    expect(b.draft).toHaveBeenLastCalledWith("yes, but keep the tests", true);
  });

  it("holds the box open while the field is in use, and lets go when it is left empty", () => {
    const b = setup(async () => {});
    b.field.dispatchEvent(new Event("focus"));
    expect(b.draft).toHaveBeenLastCalledWith("", true);
    b.field.dispatchEvent(new Event("blur"));
    expect(b.draft).toHaveBeenLastCalledWith("", false);
    b.type("half a thought");
    b.field.dispatchEvent(new Event("blur"));
    expect(b.draft).toHaveBeenLastCalledWith("half a thought", true);
  });

  it("keeps the text and says so when it could not be delivered", async () => {
    const send = vi.fn().mockRejectedValueOnce("Couldn't reach Claude.").mockResolvedValue(undefined);
    const b = setup(send, "half-written");
    b.sendButton.click();
    await vi.waitFor(() => expect(b.el.querySelector(".ma-reply-note")?.textContent).toBe("Couldn't reach Claude."));
    expect(b.field.value).toBe("half-written");
    b.sendButton.click();
    expect(send).toHaveBeenCalledTimes(2);
  });

  it("sends a quick reply in one click, shows the message as plain text, keeps OK under the cursor", () => {
    const send = vi.fn(async () => {});
    const { el } = setup(send);
    (el.querySelector(".ma-quick") as HTMLButtonElement).click();
    expect(send.mock.calls).toEqual([["sounds good"]]);
    expect(el.querySelector(".ma-message")?.textContent).toBe("Shall I <b>merge</b> it?");
    expect(primaryButton(el)?.textContent).toBe("OK");
  });

  it("answers a question by clicking an option or typing something else", () => {
    const question: Payload = {
      ...base, kind: "question", tool: "AskUserQuestion", summary: "Which database?", detail: "It holds sessions.", canReply: true,
      options: [{ label: "SQLite: one file", description: "" }, { label: "Redis", description: "" }],
    };
    for (const act of ["click", "type"]) {
      const send = vi.fn(async () => {});
      const onDecision = vi.fn();
      const el = renderBox(question, onDecision, undefined, undefined, undefined, { send });
      expect(el.querySelector(".ma-message")?.textContent).toBe("It holds sessions.");
      if (act === "click") (el.querySelector(".ma-option") as HTMLElement).click();
      else {
        const field = el.querySelector("textarea")!;
        field.value = "neither";
        field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
      }
      expect(send.mock.calls).toEqual([[act === "click" ? "SQLite: one file" : "neither"]]);
      expect(onDecision).not.toHaveBeenCalled();
    }
  });

  it("is wide only when there is something to read", () => {
    const wide = (p: Payload) => renderBox(p, () => {}).classList.contains("ma-wide");
    expect(wide(waiting)).toBe(true);
    expect(wide({ ...base, kind: "question", summary: "Which database?" })).toBe(true);
    expect(wide(base)).toBe(false);
  });

  it("offers no reply field when the session can't take one", () => {
    const el = renderBox({ ...waiting, canReply: false, message: null }, () => {}, undefined, undefined, undefined, { send: async () => {} });
    expect(el.querySelector("textarea")).toBeNull();
    expect(el.querySelector('[data-action="reply"]')).toBeNull();
  });
});

describe("retarget", () => {
  it("drops an outdated summary and accepts the newer turn's", () => {
    const p: Payload = {
      ...base, kind: "notification", source: "s1", turn: 1, aiSummary: "old news", canReply: true, message: "old",
    };
    const el = renderBox(p, () => {});
    expect(retarget(el, p, { source: "another session", turn: 9 })).toBe(false);
    expect(el.querySelector(".ma-summary")?.textContent).toBe("old news");
    expect(retarget(el, p, { source: "s1", turn: 2, message: "new" })).toBe(true);
    expect(el.querySelector(".ma-message")?.textContent).toBe("new");
    expect(el.querySelector(".ma-summary")?.textContent).toBe("");
    expect(summaryEventMatches(p, { project: base.project, turn: 1, summary: "old" })).toBe(false);
    expect(summaryEventMatches(p, { project: base.project, turn: 2, summary: "new" })).toBe(true);
  });
});

describe("renderBox", () => {
  it("shows project, summary and Approve/Deny for a normal approval", () => {
    const el = renderBox(base, () => {});
    expect(el.querySelector(".ma-project")?.textContent).toContain("Mouse Alerts");
    expect(el.querySelector(".ma-glance")?.textContent).toContain("Run the test suite");
    expect(el.querySelector('[data-action="allow"]')).toBeTruthy();
    expect(el.querySelector('[data-action="deny"]')).toBeTruthy();
    expect(el.classList.contains("ma-danger")).toBe(false);
  });

  it("adds danger class, shows detail, and disables Approve briefly when dangerous", () => {
    const el = renderBox({ ...base, detail: "rm -rf build", dangerous: true, reasons: ["Destructive file operation"] }, () => {});
    expect(el.classList.contains("ma-danger")).toBe(true);
    expect(el.querySelector(".ma-detail")?.textContent).toContain("rm -rf build");
    const approve = el.querySelector('[data-action="allow"]') as HTMLButtonElement;
    expect(approve.disabled).toBe(true); // re-enabled by a timer in the real app
    expect(el.querySelector(".ma-reasons")?.textContent).toContain("Destructive file operation");
  });

  it("renders a header band with project and a category chip", () => {
    const el = renderBox({ ...base, category: "git", peacockColor: "#2aa889",
      summary: "Push to origin/main", detail: "git push origin main" }, () => {});
    expect(el.dataset.category).toBe("git");
    expect(el.querySelector(".ma-band .ma-project")?.textContent).toContain("Mouse Alerts");
    expect(el.querySelector(".ma-chip")?.textContent).toContain("Git");
    expect(el.querySelector(".ma-glance")?.textContent).toBe("Push to origin/main");
    expect(el.querySelector(".ma-detail")?.textContent).toContain("git push origin main");
    expect(el.style.getPropertyValue("--ambient")).toBe("#2aa889");
  });

  it("does not set --ambient when there is no peacock color (falls back to category via CSS)", () => {
    const el = renderBox({ ...base, category: "git" }, () => {});
    expect(el.style.getPropertyValue("--ambient")).toBe("");
  });

  it("keeps Approve before Deny and marks danger", () => {
    const el = renderBox({ ...base, category: "run", dangerous: true,
      detail: "rm -rf build", reasons: ["Destructive file operation"] }, () => {});
    expect(el.classList.contains("ma-danger")).toBe(true);
    expect(el.querySelector(".ma-reasons")?.textContent).toContain("Destructive");
    const btns = [...el.querySelectorAll(".ma-actions .ma-btn")];
    expect((btns[0] as HTMLElement).dataset.action).toBe("allow");
    expect((btns[1] as HTMLElement).dataset.action).toBe("deny");
    expect((el.querySelector('[data-action="allow"]') as HTMLButtonElement).disabled).toBe(true);
  });

  it("renders a question showing its text and options, with an OK that defers to the terminal", async () => {
    const onDecision = vi.fn();
    const el = renderBox(
      { ...base, kind: "question", summary: "Which database?", detail: "Postgres\nSQLite" },
      onDecision,
    );
    // Shows the actual question and option labels so the user can read it.
    expect(el.querySelector(".ma-glance")?.textContent).toContain("Which database?");
    expect(el.querySelector(".ma-detail")?.textContent).toContain("Postgres");
    expect(el.querySelector(".ma-detail")?.textContent).toContain("SQLite");
    // Single "Answer in terminal" button in the actions row (the × close button also uses "ask").
    const ok = el.querySelector('.ma-actions [data-action="ask"]') as HTMLButtonElement;
    expect(ok?.textContent).toContain("Answer in terminal");
    expect(el.querySelector('[data-action="deny"]')).toBeNull();
    // OK defers to the terminal ("ask") instead of auto-answering ("allow").
    ok.click();
    await new Promise(r => setTimeout(r, 0));
    expect(onDecision).toHaveBeenCalledWith("ask");
  });

  it("renders a notification as a 'Waiting for you' alert with an OK that closes", async () => {
    const spy = vi.fn();
    const el = renderBox({ ...base, kind: "notification", summary: "Claude is waiting for you" }, spy);
    expect(el.querySelector(".ma-glance")?.textContent).toContain("Waiting for you");
    expect(el.querySelector('[data-action="deny"]')).toBeNull();
    const ok = el.querySelector('.ma-actions [data-action="ask"]') as HTMLButtonElement;
    expect(ok?.textContent).toContain("OK");
    ok.click();
    await new Promise(r => setTimeout(r, 0));
    expect(spy).toHaveBeenCalledWith("ask");
  });

  it("has an X close button that defers to the terminal (ask)", () => {
    const spy = vi.fn();
    const el = renderBox(base, spy);
    const close = el.querySelector(".ma-close") as HTMLButtonElement;
    expect(close).toBeTruthy();
    close.click();
    expect(spy).toHaveBeenCalledWith("ask");
  });

  it("includes a hidden big-icon element carrying the category icon", () => {
    const el = renderBox({ ...base, category: "git" }, () => {});
    const big = el.querySelector(".ma-bigicon");
    expect(big).toBeTruthy();
    expect(big!.querySelector("svg")).toBeTruthy(); // reuses the category icon
  });

  it("calls onDecision with the clicked action", () => {
    const spy = vi.fn();
    const el = renderBox(base, spy);
    (el.querySelector('[data-action="deny"]') as HTMLButtonElement).click();
    expect(spy).toHaveBeenCalledWith("deny");

    const allowSpy = vi.fn();
    const allowEl = renderBox(base, allowSpy);
    (allowEl.querySelector('[data-action="allow"]') as HTMLButtonElement).click();
    expect(allowSpy).toHaveBeenCalledWith("allow");
  });

  it("calls onEngage then defers when OK is clicked on a waiting alert", async () => {
    const onDecision = vi.fn();
    const onEngage = vi.fn();
    const el = renderBox({ ...base, kind: "notification", summary: "Claude is waiting for you" }, onDecision, onEngage);
    (el.querySelector('.ma-actions [data-action="ask"]') as HTMLButtonElement).click();
    await new Promise(r => setTimeout(r, 0));
    expect(onEngage).toHaveBeenCalledTimes(1);
    expect(onDecision).toHaveBeenCalledWith("ask");
  });

  it("still defers to the terminal even if onEngage rejects", async () => {
    const onDecision = vi.fn();
    const onEngage = vi.fn().mockRejectedValue(new Error("engage failed"));
    const el = renderBox({ ...base, kind: "notification", summary: "Claude is waiting for you" }, onDecision, onEngage);
    (el.querySelector('.ma-actions [data-action="ask"]') as HTMLButtonElement).click();
    await new Promise((r) => setTimeout(r, 0));
    expect(onEngage).toHaveBeenCalledTimes(1);
    expect(onDecision).toHaveBeenCalledWith("ask");
  });

  it("does NOT call onEngage when the alert is ignored via the X close", () => {
    const onDecision = vi.fn();
    const onEngage = vi.fn();
    const el = renderBox({ ...base, kind: "question", summary: "Which DB?", detail: "A\nB" }, onDecision, onEngage);
    (el.querySelector(".ma-close") as HTMLButtonElement).click();
    expect(onEngage).not.toHaveBeenCalled();
    expect(onDecision).toHaveBeenCalledWith("ask");
  });

  it("does NOT call onEngage for an approval's Approve/Deny", () => {
    const onEngage = vi.fn();
    const el = renderBox(base, () => {}, onEngage);
    (el.querySelector('[data-action="allow"]') as HTMLButtonElement).click();
    (el.querySelector('[data-action="deny"]') as HTMLButtonElement).click();
    expect(onEngage).not.toHaveBeenCalled();
  });

  it("renders question options as cards with label + description", () => {
    const el = renderBox({ ...base, kind: "question", summary: "Which database?",
      detail: "Postgres\nSQLite",
      options: [
        { label: "Postgres", description: "Relational, robust" },
        { label: "SQLite", description: "Embedded, simple" },
      ] }, () => {});
    const cards = el.querySelectorAll(".ma-option");
    expect(cards.length).toBe(2);
    expect(cards[0].querySelector(".ma-option-label")?.textContent).toBe("Postgres");
    expect(cards[0].querySelector(".ma-option-desc")?.textContent).toBe("Relational, robust");
    // The plain <pre> detail is not used when structured options are present.
    expect(el.querySelector(".ma-detail")).toBeNull();
  });

  it("falls back to plain detail when a question has no structured options", () => {
    const el = renderBox({ ...base, kind: "question", summary: "Which DB?", detail: "A\nB" }, () => {});
    expect(el.querySelectorAll(".ma-option").length).toBe(0);
    expect(el.querySelector(".ma-detail")?.textContent).toContain("A");
  });

  it("omits the description element for a question option with an empty description", () => {
    const el = renderBox({ ...base, kind: "question", summary: "Pick one",
      options: [{ label: "Only label", description: "" }] }, () => {});
    const card = el.querySelector(".ma-option");
    expect(card?.querySelector(".ma-option-label")?.textContent).toBe("Only label");
    expect(card?.querySelector(".ma-option-desc")).toBeNull();
  });

  it("answerable question: clicking option N answers then defers", async () => {
    const onDecision = vi.fn();
    const onAnswer = vi.fn();
    const el = renderBox(
      { ...base, kind: "question", summary: "Pick", answerable: true,
        options: [{ label: "A", description: "" }, { label: "B", description: "" }] },
      onDecision,
      undefined,
      onAnswer,
    );
    const cards = el.querySelectorAll(".ma-option");
    (cards[1] as HTMLElement).click();
    await new Promise((r) => setTimeout(r, 0));
    expect(onAnswer).toHaveBeenCalledWith(2); // 1-based
    expect(onDecision).toHaveBeenCalledWith("ask");
  });

  it("answerable question: still defers even if onAnswer rejects", async () => {
    const onDecision = vi.fn();
    const onAnswer = vi.fn().mockRejectedValue(new Error("answer failed"));
    const el = renderBox(
      { ...base, kind: "question", summary: "Pick", answerable: true,
        options: [{ label: "A", description: "" }] },
      onDecision,
      undefined,
      onAnswer,
    );
    (el.querySelector(".ma-option") as HTMLElement).click();
    await new Promise((r) => setTimeout(r, 0));
    expect(onAnswer).toHaveBeenCalledWith(1);
    expect(onDecision).toHaveBeenCalledWith("ask");
  });

  it("non-answerable question: cards are not clickable and don't call onAnswer", async () => {
    const onDecision = vi.fn();
    const onAnswer = vi.fn();
    const el = renderBox(
      { ...base, kind: "question", summary: "Pick", answerable: false,
        options: [{ label: "A", description: "" }] },
      onDecision,
      undefined,
      onAnswer,
    );
    const card = el.querySelector(".ma-option") as HTMLElement;
    expect(card.classList.contains("ma-option-clickable")).toBe(false);
    card.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(onAnswer).not.toHaveBeenCalled();
    expect(onDecision).not.toHaveBeenCalled();
    // OK still defers.
    (el.querySelector('.ma-actions [data-action="ask"]') as HTMLButtonElement).click();
    await new Promise((r) => setTimeout(r, 0));
    expect(onDecision).toHaveBeenCalledWith("ask");
  });

  it("renders a pause/play media control on a waiting alert and invokes onToggleMedia", () => {
    const onToggleMedia = vi.fn();
    const el = renderBox(
      { ...base, kind: "notification", summary: "Claude is waiting for you" },
      () => {},
      undefined,
      undefined,
      onToggleMedia,
    );
    const toggle = el.querySelector('[data-action="toggle-media"]') as HTMLButtonElement;
    expect(toggle).toBeTruthy();
    toggle.click();
    expect(onToggleMedia).toHaveBeenCalledTimes(1);
  });

  it("renders a pause/play media control on a question and invokes onToggleMedia", () => {
    const onToggleMedia = vi.fn();
    const el = renderBox(
      { ...base, kind: "question", summary: "Which DB?", detail: "A\nB" },
      () => {},
      undefined,
      undefined,
      onToggleMedia,
    );
    const toggle = el.querySelector('[data-action="toggle-media"]') as HTMLButtonElement;
    expect(toggle).toBeTruthy();
    toggle.click();
    expect(onToggleMedia).toHaveBeenCalledTimes(1);
  });

  it("does NOT render a media toggle for a plain approval", () => {
    const el = renderBox(base, () => {});
    expect(el.querySelector('[data-action="toggle-media"]')).toBeNull();
  });

  it("primaryButton anchors on OK, not the media toggle, for a notification (media button is first)", () => {
    const el = renderBox(
      { ...base, kind: "notification", summary: "Claude is waiting for you" },
      () => {}, undefined, undefined, () => {},
    );
    const primary = primaryButton(el);
    expect(primary).toBe(el.querySelector('[data-action="ask"].ma-btn'));
    expect(primary?.dataset.action).not.toBe("toggle-media");
  });

  it("primaryButton anchors on OK, not the media toggle, for a question", () => {
    const el = renderBox(
      { ...base, kind: "question", summary: "Which DB?", detail: "A\nB" },
      () => {}, undefined, undefined, () => {},
    );
    const primary = primaryButton(el);
    expect(primary).toBe(el.querySelector('[data-action="ask"].ma-btn'));
    expect(primary?.dataset.action).not.toBe("toggle-media");
  });

  it("primaryButton anchors on Approve for an approval box", () => {
    const el = renderBox(base, () => {});
    const primary = primaryButton(el);
    expect(primary).toBe(el.querySelector('[data-action="allow"]'));
  });
});

describe("glanceLine", () => {
  it("uses the Bash description when present", () => {
    expect(glanceLine({ ...base, summary: "Push to origin/main" })).toBe("Push to origin/main");
  });
  it("synthesizes for Write/Read/WebFetch when no description", () => {
    expect(glanceLine({ ...base, tool: "Write", summary: "", detail: "C:/p/src/auth.rs" })).toBe("Edit auth.rs");
    expect(glanceLine({ ...base, tool: "Read", summary: "", detail: "/p/render.ts" })).toBe("Read render.ts");
    expect(glanceLine({ ...base, tool: "WebFetch", summary: "", detail: "https://api.github.com/x" })).toBe("Fetch api.github.com");
  });
  it("handles notification and question", () => {
    expect(glanceLine({ ...base, kind: "notification", summary: "" })).toBe("Waiting for you");
    expect(glanceLine({ ...base, kind: "notification", summary: "anything" })).toBe("Waiting for you");
    expect(glanceLine({ ...base, kind: "question", summary: "Which DB?" })).toBe("Which DB?");
    expect(glanceLine({ ...base, kind: "question", summary: "" })).toBe("Claude has a question");
  });
});

describe("helpers", () => {
  it("basename strips path", () => {
    expect(basename("C:/a/b/c.rs")).toBe("c.rs");
    expect(basename("/a/b/")).toBe("b");
  });
  it("hostname extracts host", () => {
    expect(hostname("https://x.com/y")).toBe("x.com");
    expect(hostname("not a url")).toBe("not a url");
  });
  it("categoryMeta gives label + icon", () => {
    expect(categoryMeta("git")).toEqual({ label: "Git", icon: "git" });
    expect(categoryMeta("run")).toEqual({ label: "Run", icon: "run" });
  });
  it("categoryMeta labels the attention types", () => {
    expect(categoryMeta("wait")).toEqual({ label: "Waiting", icon: "wait" });
    expect(categoryMeta("ask")).toEqual({ label: "Question", icon: "ask" });
  });
  it("categoryMeta maps unknown categories to tool", () => {
    expect(categoryMeta("totally-unknown")).toEqual({ label: "Tool", icon: "tool" });
  });
});

describe("notification AI summary slot", () => {
  const notif: Payload = {
    ...base, kind: "notification", summary: "Claude is waiting for you", detail: "",
    turn: 7, summaryPending: true,
  };

  it("reserves a shimmer slot when a summary is pending", () => {
    const el = renderBox(notif, () => {});
    const slot = el.querySelector(".ma-summary");
    expect(slot).toBeTruthy();
    expect(slot!.classList.contains("ma-summary-pending")).toBe(true);
    expect(slot!.querySelectorAll(".ma-summary-dots span").length).toBe(3);
  });

  it("renders the cached summary text immediately when provided", () => {
    const el = renderBox({ ...notif, summaryPending: false, aiSummary: "Tests pass - asking to commit" }, () => {});
    const slot = el.querySelector(".ma-summary")!;
    expect(slot.classList.contains("ma-summary-ready")).toBe(true);
    expect(slot.textContent).toBe("Tests pass - asking to commit");
  });

  it("renders no slot when neither pending nor cached (AI off / game mode / no context)", () => {
    const el = renderBox({ ...notif, summaryPending: false }, () => {});
    expect(el.querySelector(".ma-summary")).toBeNull();
  });

  it("never renders a slot on approval or question boxes", () => {
    expect(renderBox({ ...base, summaryPending: true, turn: 7 }, () => {}).querySelector(".ma-summary")).toBeNull();
    expect(renderBox({ ...base, kind: "question", summaryPending: true, aiSummary: "x", turn: 7 }, () => {})
      .querySelector(".ma-summary")).toBeNull();
  });

  it("applySummary swaps the shimmer for text; fadeSummary hides an unfilled shimmer", () => {
    const el = renderBox(notif, () => {});
    applySummary(el, "Refactor done - asking whether to commit");
    const slot = el.querySelector(".ma-summary")!;
    expect(slot.classList.contains("ma-summary-pending")).toBe(false);
    expect(slot.classList.contains("ma-summary-ready")).toBe(true);
    expect(slot.textContent).toBe("Refactor done - asking whether to commit");
    fadeSummary(el); // already filled -> must NOT fade the real text
    expect(slot.classList.contains("ma-summary-faded")).toBe(false);
  });

  it("fadeSummary fades a still-pending shimmer (16s timeout path)", () => {
    const el = renderBox(notif, () => {});
    fadeSummary(el);
    expect(el.querySelector(".ma-summary")!.classList.contains("ma-summary-faded")).toBe(true);
  });

  it("applySummary and fadeSummary are no-ops without a slot", () => {
    const el = renderBox({ ...notif, summaryPending: false }, () => {});
    expect(() => { applySummary(el, "x"); fadeSummary(el); }).not.toThrow();
    expect(el.querySelector(".ma-summary")).toBeNull();
  });

  it("summaryEventMatches requires notification kind, project and turn to line up", () => {
    const evt: SummaryEvent = { project: "Mouse Alerts", turn: 7, summary: "s" };
    expect(summaryEventMatches(notif, evt)).toBe(true);
    expect(summaryEventMatches({ ...notif, project: "Other" }, evt)).toBe(false);
    expect(summaryEventMatches({ ...notif, turn: 8 }, evt)).toBe(false);
    expect(summaryEventMatches({ ...notif, kind: "approval" }, evt)).toBe(false);
    expect(summaryEventMatches(notif, { ...evt, summary: "" })).toBe(false);
  });
});
