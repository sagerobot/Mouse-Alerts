import { describe, it, expect, vi } from "vitest";
import {
  renderBox, primaryButton, type Payload, glanceLine, basename, hostname, categoryMeta,
  guardClicks, retarget,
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
  const setup = (send: (t: string, pictures: string[]) => Promise<void>, text?: string) => {
    const initial = text === undefined ? undefined : { text, pictures: [] };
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
    expect(send.mock.calls).toEqual([["yes, but keep the tests", []]]);
    expect(b.onDecision).not.toHaveBeenCalled();
    expect(b.draft).toHaveBeenLastCalledWith({ text: "yes, but keep the tests", pictures: [] }, true);
  });

  it("holds the box open while the field is in use, and lets go when it is left empty", () => {
    const b = setup(async () => {});
    b.field.dispatchEvent(new Event("focus"));
    expect(b.draft).toHaveBeenLastCalledWith({ text: "", pictures: [] }, true);
    b.field.dispatchEvent(new Event("blur"));
    expect(b.draft).toHaveBeenLastCalledWith({ text: "", pictures: [] }, false);
    b.type("half a thought");
    b.field.dispatchEvent(new Event("blur"));
    expect(b.draft).toHaveBeenLastCalledWith({ text: "half a thought", pictures: [] }, true);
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
    expect(send.mock.calls).toEqual([["sounds good", []]]);
    expect(el.querySelector(".ma-message")?.textContent).toBe("Shall I <b>merge</b> it?");
    expect(primaryButton(el)?.textContent).toBe("OK");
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
  it("shows the newer message of its own session only", () => {
    const p: Payload = { ...base, kind: "notification", source: "s1", canReply: true, message: "old" };
    const el = renderBox(p, () => {});
    expect(retarget(el, p, { source: "another session", message: "new" })).toBe(false);
    expect(el.querySelector(".ma-message")?.textContent).toBe("old");
    expect(retarget(el, p, { source: "s1", message: "new" })).toBe(true);
    expect(el.querySelector(".ma-message")?.textContent).toBe("new");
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
    const el = renderBox({ ...base, detail: "rm -rf build", dangerous: true, reasons: ["Can delete or overwrite"] }, () => {});
    expect(el.classList.contains("ma-danger")).toBe(true);
    expect(el.querySelector(".ma-detail")?.textContent).toContain("rm -rf build");
    const approve = el.querySelector('[data-action="allow"]') as HTMLButtonElement;
    expect(approve.disabled).toBe(true); // re-enabled by a timer in the real app
    expect(el.querySelector(".ma-reasons")?.textContent).toContain("Can delete or overwrite");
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
      detail: "rm -rf build", reasons: ["Can delete or overwrite"] }, () => {});
    expect(el.classList.contains("ma-danger")).toBe(true);
    expect(el.querySelector(".ma-reasons")?.textContent).toContain("delete");
    const btns = [...el.querySelectorAll(".ma-actions .ma-btn")];
    expect((btns[0] as HTMLElement).dataset.action).toBe("allow");
    expect((btns[1] as HTMLElement).dataset.action).toBe("deny");
    expect((el.querySelector('[data-action="allow"]') as HTMLButtonElement).disabled).toBe(true);
  });

  it("renders a question with no options to show, with an OK that defers to the terminal", async () => {
    const onDecision = vi.fn();
    const el = renderBox(
      { ...base, kind: "question", summary: "Which database?" },
      onDecision,
    );
    expect(el.querySelector(".ma-glance")?.textContent).toContain("Which database?");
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

  it("primaryButton anchors on Deny when it is dangerous", () => {
    const el = renderBox({ ...base, dangerous: true, reasons: ["x"] }, () => {});
    expect(primaryButton(el)).toBe(el.querySelector('[data-action="deny"]'));
  });

  it("a no can say why, and a yes can go for the session", () => {
    const [onDecision, busy] = [vi.fn(), vi.fn()];
    const show = (more: Partial<Payload>) => {
      const el = renderBox({ ...base, takesReason: true, forSession: "Bash npm test:*", ...more }, onDecision, undefined, undefined, undefined, { send: async () => {}, busy });
      document.body.replaceChildren(el);
      return { el, field: el.querySelector<HTMLTextAreaElement>(".ma-why")!, ways: [...el.querySelectorAll<HTMLButtonElement>(".ma-way")],
        allow: el.querySelector<HTMLButtonElement>(".ma-btn-allow")!, deny: el.querySelector<HTMLButtonElement>(".ma-btn-deny")! };
    };
    const press = (at: HTMLElement, key: string) => at.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
    let b = show({});
    b.ways[0].click();
    expect(onDecision).toHaveBeenLastCalledWith("allow", ["session"]);
    b.deny.click();
    expect(onDecision).toHaveBeenLastCalledWith("deny");

    b = show({});
    b.ways[1].click();
    expect([b.field.hidden, b.allow.hidden, b.ways[0].hidden, busy.mock.lastCall]).toEqual([false, true, true, [true]]);
    b.field.value = " use staging ";
    const outer = vi.fn();
    document.addEventListener("keydown", outer, { once: true });
    press(b.field, "Escape"); // only out of the field
    expect([outer.mock.calls.length, b.field.hidden, b.allow.hidden, b.deny.textContent, busy.mock.lastCall]).toEqual([0, true, false, "Deny", [false]]);
    document.removeEventListener("keydown", outer);
    b.ways[1].click();
    press(b.field, "Enter");
    expect(onDecision).toHaveBeenLastCalledWith("deny", ["use staging"]);

    expect(show({ dangerous: true }).ways.length).toBe(1); // each dangerous one is asked
    expect(show({ takesReason: false, forSession: "" }).el.querySelector(".ma-ways, .ma-why")).toBeNull();
  });

  it("Approve on a dangerous one waits for the end of the command and a real move of the mouse", () => {
    vi.useFakeTimers();
    const el = renderBox({ ...base, dangerous: true, reasons: ["x"], detail: "a\u202eb" }, () => {});
    document.body.replaceChildren(el);
    const command = el.querySelector<HTMLElement>(".ma-detail")!;
    expect(command.textContent).toBe("aU+202Eb");
    Object.defineProperties(command, { clientHeight: { value: 100 }, scrollHeight: { value: 300 } });
    const approve = el.querySelector<HTMLButtonElement>('[data-action="allow"]')!;
    const move = (x: number) => document.dispatchEvent(new PointerEvent("pointermove", { pointerType: "mouse", screenX: x, screenY: 0 }));
    vi.advanceTimersByTime(1100);
    move(10); move(11);
    expect([approve.disabled, approve.textContent]).toEqual([true, "Scroll ↓"]);
    command.scrollTop = 200;
    command.dispatchEvent(new Event("scroll"));
    expect([approve.disabled, approve.textContent]).toEqual([true, "Approve"]);
    move(30);
    expect(approve.disabled).toBe(false);
    vi.useRealTimers();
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
    expect(glanceLine({ ...base, kind: "question", summary: "" })).toBe("A question for you");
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
