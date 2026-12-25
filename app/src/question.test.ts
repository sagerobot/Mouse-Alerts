import { describe, it, expect, vi } from "vitest";
import { renderBox, type Payload } from "./render";
import type { Question } from "./question";

const q = (question: string, labels: string[], more: Partial<Question> = {}): Question =>
  ({ question, options: labels.map((label) => ({ label, description: "" })), multi_select: false, selected: [], value: "", ...more });

function show(questions: Question[], more: Partial<Payload> = {}, send = vi.fn(async (_: string[]) => {})) {
  const onDecision = vi.fn();
  const busy = vi.fn();
  const box = renderBox({
    id: 1, kind: "question", project: "p", tool: "AskUserQuestion", summary: "", detail: "",
    dangerous: false, reasons: [], answerable: true, questions, ...more,
  }, onDecision, undefined, send, undefined, { send: async () => {}, busy });
  const cards = [...box.querySelectorAll<HTMLElement>(".ma-option")];
  const fields = [...box.querySelectorAll("textarea")];
  const type = (i: number, text: string) => { fields[i].value = text; fields[i].dispatchEvent(new Event("input")); };
  const enter = (i: number) => fields[i].dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
  const button = box.querySelector<HTMLButtonElement>('[data-action="answer"]');
  return { box, cards, fields, type, enter, button, send, onDecision, busy };
}

describe("cards to swipe", () => {
  const card = (question: string) => q(question, ["Fix", "Ignore"], { card: true });
  const deck = (n = 3) => {
    const s = show(Array.from({ length: n }, (_, i) => card(`Card ${i + 1}\nmore`)));
    document.body.replaceChildren(s.box);
    const all = s.box.querySelector<HTMLElement>(".ma-deck")!;
    const press = (key: string) => all.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
    const swipe = (dx: number) => {
      const top = all.querySelector<HTMLElement>(".ma-deck-card:not(.behind, .flying)")!;
      top.setPointerCapture = () => {};
      const at = (type: string, x: number) => top.dispatchEvent(new PointerEvent(type, { clientX: x, button: 0, bubbles: true }));
      at("pointerdown", 100);
      at("pointermove", 100 + dx);
      at("pointerup", 100 + dx);
    };
    return { ...s, press, swipe, title: () => all.querySelector(".ma-deck-card:not(.behind, .flying) .ma-deck-title")?.textContent, all };
  };

  it("go right for yes, left for no, or are skipped, and are sent together", () => {
    const { box, press, swipe, title, button, send } = deck();
    expect(box.querySelector(".ma-glance")!.textContent).toBe("3 cards for you");
    swipe(200);
    expect(title()).toBe("Card 2");
    swipe(-200);
    press("Enter");
    expect(send).not.toHaveBeenCalled(); // one is left
    press("s");
    expect(button!.disabled).toBe(false);
    press("Enter");
    expect(send).toHaveBeenCalledWith(["Fix", "Ignore", "skipped"]);
  });

  it("can be changed after a look back, and carry a note", () => {
    const { box, all, press, title, button, send } = deck(2);
    press("ArrowRight");
    press("ArrowDown");
    expect(title()).toBe("Card 1");
    press("ArrowUp");
    const note = all.querySelector("textarea")!;
    note.value = "only on Windows";
    note.dispatchEvent(new Event("input"));
    press("ArrowLeft");
    press("ArrowLeft");
    box.querySelectorAll<HTMLElement>(".ma-deck-row")[1].click();
    expect(title()).toBe("Card 2");
    press("ArrowRight");
    button!.click();
    expect(send).toHaveBeenCalledWith(["Ignore (my note: only on Windows)", "Fix"]);
  });

  it("stay where they are after a small move", () => {
    const { swipe, title, button } = deck(1);
    swipe(3);
    expect([title(), button!.disabled]).toEqual(["Card 1", true]);
  });
});

describe("answering questions", () => {
  it("one question: a click on an option is the answer", () => {
    const { box, cards, send, onDecision, busy } = show([q("Which database?", ["SQLite", "Redis"], { selected: [0] })]);
    expect(box.querySelector(".ma-glance")?.textContent).toBe("Which database?");
    expect(cards.map((c) => c.getAttribute("aria-checked"))).toEqual(["true", "false"]);
    cards[1].click();
    cards[0].click(); // a double-click must not send twice
    expect(send.mock.calls).toEqual([[["Redis"]]]);
    expect(onDecision).not.toHaveBeenCalled();
    expect(busy).toHaveBeenCalledWith(true); // so the box doesn't close on its own from here
  });

  it("one question: something else can be typed", () => {
    const { type, enter, send, button } = show([q("Which database?", ["SQLite", "Redis"])]);
    expect(button!.disabled).toBe(true);
    type(0, "  neither ");
    enter(0);
    expect(send.mock.calls).toEqual([[["neither"]]]);
  });

  it("several questions are sent together, once each has an answer", () => {
    const { box, cards, type, button, send } = show([
      q("Store?", ["A", "B"]), q("Extras?", ["C", "D", "E"], { multi_select: true }), q("Days?", [], { value: "30" }), q("Note?", []),
    ]);
    expect(box.querySelector(".ma-glance")?.textContent).toBe("4 questions for you");
    expect(button!.disabled).toBe(true);
    expect(box.querySelector(".ma-reply-note")?.textContent).toBe("1 left to answer");
    cards[0].click();
    cards[1].click(); // changed their mind: A no longer counts
    cards[4].click();
    cards[2].click();
    type(1, "and F");
    expect(send).not.toHaveBeenCalled();
    button!.click();
    expect(send.mock.calls).toEqual([[["B", "C, E, and F", "30", "left blank"]]]);
  });

  it("typing replaces a picked option, and picking one clears what was typed", () => {
    const { cards, fields, type, button, send } = show([q("Store?", ["A", "B"]), q("More?", ["C"], { multi_select: true })]);
    cards[0].click();
    type(0, "neither");
    expect(cards[0].getAttribute("aria-checked")).toBe("false");
    cards[1].click();
    expect(fields[0].value).toBe("");
    button!.click();
    expect(send.mock.calls).toEqual([[["B", "none"]]]);
  });

  it("keeps everything when it could not be delivered", async () => {
    const send = vi.fn(async (_: string[]) => { throw "That question has already closed."; });
    const { box, cards, button } = show([q("Store?", ["A"])], {}, send);
    cards[0].click();
    await vi.waitFor(() => expect(box.querySelector(".ma-reply-failed")?.textContent).toBe("That question has already closed."));
    expect(button!.disabled).toBe(false);
  });

  it("only shows them when answering here is turned off", () => {
    const { box, cards, fields, button, send } = show([q("Store?\nIt holds sessions.", ["A"])], { answerable: false, detail: "Some context." });
    cards[0].click();
    expect([fields.length, button, send.mock.calls.length]).toEqual([0, null, 0]);
    expect(box.querySelector(".ma-question-help")?.textContent).toBe("It holds sessions.");
    expect(box.querySelector(".ma-message")?.textContent).toBe("Some context.");
    expect(box.querySelector(".ma-btn-ask")?.textContent).toBe("Answer in terminal");
  });
});
