import { expect, it, vi } from "vitest";
import { linkMenu } from "./link-menu";
import { showMarkdown } from "./markdown";

it("opens or copies the link that was right-clicked, and closes before the chat does", async () => {
  const [open, copy, escaped] = [vi.fn(), vi.fn(async () => {}), vi.fn()];
  Object.defineProperty(navigator, "clipboard", { value: { writeText: copy }, configurable: true });
  const text = document.body.appendChild(document.createElement("div"));
  showMarkdown(text, "[docs](https://e.com/a) and more", { openLink: open });
  const showPlace = vi.fn();
  linkMenu(open, showPlace);
  document.addEventListener("keydown", escaped);
  const menu = document.querySelector<HTMLElement>(".link-menu")!;
  const [openIt, copyIt] = menu.querySelectorAll("button");
  const rightClick = (on: Element) => on.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));

  rightClick(text);
  expect(menu.hidden).toBe(true);
  rightClick(text.querySelector(".ma-md-link")!);
  expect([menu.hidden, menu.querySelector(".link-where")!.textContent]).toEqual([false, "https://e.com/a"]);
  openIt.click();
  expect([menu.hidden, open.mock.calls]).toEqual([true, [["https://e.com/a"]]]);

  rightClick(text.querySelector(".ma-md-link")!);
  copyIt.click();
  await vi.waitFor(() => expect(copyIt.textContent).toBe("Copied"));
  expect(copy.mock.calls).toEqual([["https://e.com/a"]]);
  await vi.waitFor(() => expect(menu.hidden).toBe(true), { timeout: 2000 });

  rightClick(text.querySelector(".ma-md-link")!);
  const escape = () => document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  escape();
  expect([menu.hidden, escaped.mock.calls.length]).toEqual([true, 0]);
  escape();
  expect(escaped).toHaveBeenCalledTimes(1);

  showMarkdown(text, "`app/src/`", { openLink: open, findPlace: async (named) => ({ path: "C:\\Game\\app\\src", length: named.length, isFolder: true }), showPlace });
  await vi.waitFor(() => expect(text.querySelector(".ma-md-link")).not.toBeNull());
  rightClick(text.querySelector(".ma-md-link")!);
  expect([openIt.textContent, copyIt.textContent]).toEqual(["Open folder", "Copy path"]);
  openIt.click();
  expect([showPlace.mock.calls, open.mock.calls.length]).toEqual([[["C:\\Game\\app\\src"]], 1]);
});
