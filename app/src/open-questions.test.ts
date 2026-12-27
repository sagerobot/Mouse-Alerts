import { beforeEach, describe, expect, it, vi } from "vitest";
import { answerTo, openQuestions, REMIND, type Item, type Open } from "./chat-ui";
import { drop, isDropped, OpenQuestions } from "./open-questions";

let minute = 0;
const item = (who: Item["who"], text: string, more: Partial<Item> = {}): Item =>
  ({ who, text, at: new Date(2026, 11, 26, 9, minute++).toISOString(), pictures: [], failed: false, ...more });
const now = new Date(2026, 11, 26, 12);
beforeEach(() => { minute = 0; localStorage.clear(); });

const chat = () => [
  item("user", "go"),
  item("agent", "Built. Should I publish it?"),
  item("agent", "The helper is back.\n\nWhich color should the button be?\n\n1. Blue\n2. Green"),
  item("agent", "One more thing. What should it be called?"),
  item("agent", "All tests pass."),
];

describe("open questions", () => {
  it("are all since the user last wrote, with what was said after them", () => {
    expect(openQuestions(chat(), false).map((o) => [o.question, o.answers.length, o.since])).toEqual([
      ["Should I publish it?", 2, 3], ["Which color should the button be?", 2, 2], ["What should it be called?", 0, 1]]);
    expect(openQuestions([...chat(), item("user", "blue, and yes")], false)).toEqual([]);
  });

  it("leave out what an agent only wonders about", () => {
    const wonders = [item("user", "go"), item("agent", "What broke it?"), item("step", "Reading")];
    expect(openQuestions(wonders, true)).toEqual([]);
    expect(openQuestions([item("user", "go"), item("agent", "What broke it?")], true)).toEqual([]);
    expect(openQuestions([item("user", "go"), item("agent", "What broke it?")], false)).toHaveLength(1);
  });

  it("stay open when an answer was for another one", () => {
    const items = chat();
    const [, color] = openQuestions(items, false);
    items.push(item("user", answerTo([{ open: color, answer: "1. Blue" }], now)), item("agent", "Blue it is."));
    expect(openQuestions(items, false).map((o) => o.question)).toEqual(["Should I publish it?", "What should it be called?"]);
    items.push(item("agent", "So: which color should the button be?"), item("agent", "Which color should the button be?")); // it may ask again
    expect(openQuestions(items, false).at(-1)!.question).toBe("Which color should the button be?");
  });

  it("can be taken off the list", () => {
    const items = chat();
    drop("s", items[1].at);
    expect(openQuestions(items, false, isDropped("s"))).toHaveLength(2);
    expect(openQuestions(items, false, isDropped("other"))).toHaveLength(3);
  });

  it("can have quotes in them", () => {
    const items = [item("user", "go"), item("agent", 'Should I name it "Fox"?'), item("agent", "Done.")];
    const [open] = openQuestions(items, false);
    items.push(item("user", answerTo([{ open, answer: "Yes" }], now)));
    expect(openQuestions(items, false)).toEqual([]);
  });
});

describe("a late answer", () => {
  const open: Open = { question: "Should I publish it?", answers: [], at: new Date(2026, 11, 26, 9, 5).toISOString(), since: 5 };

  it("says what it is an answer to", () => {
    expect(answerTo([{ open, answer: "Yes" }], now)).toMatch(/^About your question from .*9:05.* \(5 messages ago\): "Should I publish it\?"\n\nYes$/);
  });

  it("is one message for several questions", () => {
    const text = answerTo([{ open, answer: "Yes" }, { open: { ...open, question: "Which color?" }, answer: "Blue" }], now);
    expect(text).toMatch(/^My answers to your open questions:\n\n1\. "Should I publish it\?" \(.*\)\nYes\n\n2\. "Which color\?" \(.*\)\nBlue$/);
  });
});

describe("the list to answer them", () => {
  const press = (list: HTMLElement, text: string, at = 0) =>
    [...list.querySelectorAll<HTMLButtonElement>("button")].filter((b) => b.textContent === text)[at].click();

  it("sends only what was answered, and keeps the rest when more comes in", async () => {
    const send = vi.fn(async () => true);
    const on = new OpenQuestions({ send, drop: vi.fn() });
    const all = openQuestions(chat(), false);
    let list = on.render(all, now);
    const button = () => list.querySelector<HTMLButtonElement>(".open-send button")!;
    expect(button().disabled).toBe(true);
    press(list, "2. Green");
    const field = list.querySelectorAll("textarea")[1];
    field.value = "a dark one";
    field.dispatchEvent(new Event("input"));
    list = on.render(all, now);
    press(list, "I don't remember, remind me", 2);
    expect(button().textContent).toBe("Send 2 answers");
    button().click();
    expect(send).toHaveBeenCalledWith([{ open: all[1], answer: "2. Green\na dark one" }, { open: all[2], answer: REMIND }]);
    await Promise.resolve();
    list = on.render(all, now);
    expect(list.querySelectorAll('[aria-pressed="true"]')).toHaveLength(0);
  });

  it("keeps the answers when they couldn't be sent", async () => {
    const on = new OpenQuestions({ send: async () => false, drop: vi.fn() });
    const all = openQuestions(chat(), false);
    const list = on.render(all, now);
    press(list, "1. Blue");
    press(list, "Send answer");
    await Promise.resolve();
    await Promise.resolve();
    expect(on.render(all, now).querySelectorAll('[aria-pressed="true"]')).toHaveLength(1);
  });
});
