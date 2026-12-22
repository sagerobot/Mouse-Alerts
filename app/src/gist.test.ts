import { describe, it, expect, vi } from "vitest";
import { answersFor, gist } from "./gist";
import { offerGuess, renderBox, retarget, type Payload } from "./render";

const long = "Some more about how it went, and what was tested along the way, in enough words to be worth summing up. ".repeat(8);

describe("gist", () => {
  it("puts the outcome in the headline", () => {
    expect(gist(`**Dragging works.** Hold the bar.\n\n${long}`).headline).toBe("Dragging works. Hold the bar");
    expect(gist(`Both are fixed, and you don't need to restart: the box for this message, and every one after it, shows pictures now.\n\n${long}`).headline)
      .toBe("Both are fixed, and you don't need to restart");
    expect(gist(`### Status\n\nThe \`viewer.ts\` fix is in [main](https://e.com).\n\n${long}`).headline).toBe("The viewer.ts fix is in main");
    expect(gist("Done. Shall I push?").headline).toBeUndefined();
    expect(gist(`\`\`\`\n${long}\n\`\`\``).headline).toBeUndefined();
  });

  it("offers the choices a question leads into", () => {
    const next = "What would you like next?\n\n1. **Publish it:** on GitHub.\n2. Fix the bug: it is small.\n3. Start the dock";
    expect(gist(`Done.\n\n${next}\n\nI'd do 2 first.`).answers).toEqual(["1. Publish it", "2. Fix the bug", "3. Start the dock"]);
    expect(gist("Then tell me which is closest:\n\n1. It works.\n2. It doesn't.").answers).toEqual(["1. It works", "2. It doesn't"]);
  });

  it("does not take any list for choices", () => {
    expect(gist("What changed:\n\n- One\n- Two").answers).toEqual([]);
    expect(gist("Which parts changed?\n\n- One\n- Two\n\nShould I push?")).toMatchObject({ answers: [], asks: "go-ahead" });
  });

  it("offers what it says you can say", () => {
    expect(gist('Just say "publish it".').answers).toEqual(["publish it"]);
    expect(gist("If it feels off, tell me “wider”, “taller” or “smaller”.").answers).toEqual(["wider", "taller", "smaller"]);
    expect(gist('Don\'t say "stop" yet. It should say "Cantaris". They say "no".').answers).toEqual([]);
  });

  it("splits an either-or question", () => {
    expect(gist("Should I fix the bug first, or publish now?").answers).toEqual(["Fix the bug first", "Publish now"]);
    expect(gist("Should I merge, retry or drop them?").answers).toEqual(["Merge", "Retry", "Drop them"]);
    expect(gist("Should it pick by itself, or should Shift+Q or Shift+E force the second one?")).toMatchObject({ headline: undefined, answers: [], asks: undefined });
  });

  it("tells a go-ahead from other questions, and both from none", () => {
    const asks = (m: string) => gist(m).asks;
    expect(asks("All done. Want me to push?")).toBe("go-ahead");
    expect(asks("So, should I start?")).toBe("go-ahead");
    expect(asks("Does it work now?")).toBe("yes-no");
    expect(asks("What should it be called?")).toBeUndefined();
    expect(asks("Why did it break? A typo.\n\nFixed.\n\nPushed.\n\nAll green.")).toBeUndefined();
  });

  it("copes with anything", () => {
    for (const m of ["", "?", "or?", "Should I or?", "1.", "- \n- ", "**", "```", "say \"\"", "?\n\n1. \n2. "]) expect(() => gist(m)).not.toThrow();
  });
});

describe("answersFor", () => {
  it("keeps the user's own replies for a phrase, and the general ones for when nothing fits", () => {
    expect(answersFor("Want me to push?", ["yes please"], false)).toEqual(["yes please"]);
    expect(answersFor("Want me to push?", ["sounds good"], true)).toEqual(["Yes, go ahead", "Not yet"]);
    expect(answersFor("All done.", ["sounds good"], true)).toEqual(["sounds good"]);
    expect(answersFor('Say "go".', ["sounds good"], true)).toEqual(["go"]);
  });
});

describe("the agent's guess", () => {
  const payload: Payload = {
    id: 1, kind: "notification", project: "p", source: "s", tool: "", summary: "", detail: "", dangerous: false, reasons: [],
    canReply: true, message: "Want me to push?", quickReplies: ["ok"], quickDefault: true,
  };
  const setup = (more: Partial<Payload> = {}) => {
    const send = vi.fn(async (_t: string, _p: string[]) => {});
    const box = renderBox({ ...payload, ...more }, vi.fn(), undefined, undefined, undefined, { send });
    document.body.replaceChildren(box);
    const labels = () => [...box.querySelectorAll(".ma-quick")].map((b) => b.textContent);
    return { box, send, labels, guess: () => box.querySelector<HTMLButtonElement>(".ma-guess"), field: box.querySelector("textarea")! };
  };

  it("goes above the other answers, and can't catch a click meant for something else", () => {
    vi.useFakeTimers();
    const s = setup();
    offerGuess(s.box, "yeah push it");
    expect(s.labels()).toEqual(["yeah push it", "Yes, go ahead", "Not yet"]);
    s.guess()!.click();
    expect(s.send).not.toHaveBeenCalled();
    vi.advanceTimersByTime(700);
    s.guess()!.click();
    expect(s.send.mock.calls).toEqual([["yeah push it", []]]);
    vi.useRealTimers();
  });

  it("goes into an empty field on Tab, to be edited", () => {
    const s = setup({ guess: "yeah push it" });
    const tab = () => new KeyboardEvent("keydown", { key: "Tab", cancelable: true });
    s.field.dispatchEvent(tab());
    expect(s.field.value).toBe("yeah push it");
    s.field.value = "my own words";
    const second = tab();
    s.field.dispatchEvent(second);
    expect(s.field.value).toBe("my own words");
    expect(second.defaultPrevented).toBe(false);
  });

  it("goes, with the old answers, when the session has moved on", () => {
    const s = setup({ guess: "yeah push it" });
    retarget(s.box, { ...payload }, { source: "s", turn: 2, message: "Should I merge, or wait?", quickReplies: ["ok"], quickDefault: true });
    expect(s.labels()).toEqual(["Merge", "Wait"]);
  });

  it("stays away with quick replies turned off", () => {
    expect(setup({ quickReplies: null }).labels()).toEqual([]);
  });
});
