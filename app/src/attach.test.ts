import { describe, it, expect, vi } from "vitest";
import { renderBox, type Draft, type Payload } from "./render";
import type { Picture } from "./picture";

const waiting: Payload = {
  id: 1, kind: "notification", project: "p", tool: "", summary: "", detail: "", dangerous: false, reasons: [],
  canReply: true, message: "Done.", quickReplies: ["ok"],
};
const file = (name: string, type = "image/png") => new File(["x"], name, { type });

function setup(more: { initial?: Draft; attach?: (f: File) => Promise<Picture> } = {}) {
  const send = vi.fn(async (_t: string, _p: string[]) => {});
  const draft = vi.fn();
  const viewPicture = vi.fn();
  const attach = more.attach ?? (async (f: File) => {
    if (!f.type.startsWith("image/")) throw new Error("no");
    return { path: `C:\\pics\\${f.name}`, thumb: "data:," };
  });
  const box = renderBox(waiting, vi.fn(), undefined, undefined, undefined, { send, draft, attach, viewPicture, initial: more.initial });
  document.body.replaceChildren(box);
  const chooser = () => box.querySelector<HTMLButtonElement>(".ma-attach")!;
  const drop = (...files: File[]) => {
    const e = new Event("drop", { bubbles: true, cancelable: true });
    Object.defineProperty(e, "dataTransfer", { value: { files } });
    box.dispatchEvent(e);
  };
  const pasteAt = (target: EventTarget | undefined, ...files: File[]) => {
    const e = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(e, "clipboardData", { value: { files } });
    (target ?? box.querySelector("textarea")!).dispatchEvent(e);
    return e;
  };
  const paste = (...files: File[]) => pasteAt(undefined, ...files);
  return { box, viewPicture, pasteAt, send, draft, drop, paste, chooser, thumbs: () => box.querySelectorAll<HTMLElement>(".ma-thumb"),
    button: box.querySelector<HTMLButtonElement>('[data-action="reply"]')!, note: box.querySelector(".ma-reply-note")! };
}

describe("attaching pictures", () => {
  it("sends pasted and dropped pictures, even without words", async () => {
    const s = setup();
    expect(s.button.disabled).toBe(true);
    expect(s.paste(file("a.png")).defaultPrevented).toBe(true);
    await vi.waitFor(() => expect(s.thumbs().length).toBe(1));
    s.drop(file("b.png"), file("c.png"));
    await vi.waitFor(() => expect(s.thumbs().length).toBe(3));
    s.thumbs()[1].querySelector<HTMLElement>("button")!.click();
    expect(s.viewPicture.mock.calls).toEqual([["C:\\pics\\b.png", s.thumbs()[1].firstChild]]);
    s.thumbs()[1].querySelector<HTMLElement>(".ma-thumb-remove")!.click();
    s.button.click();
    expect(s.send.mock.calls).toEqual([["", ["C:\\pics\\a.png", "C:\\pics\\c.png"]]]);
  });

  it("does not send while a picture is still being read, and keeps the box open meanwhile", async () => {
    let done!: (p: Picture) => void;
    const s = setup({ attach: () => new Promise((r) => { done = r; }) });
    const field = s.box.querySelector("textarea")!;
    field.value = "look";
    s.drop(file("a.png"));
    s.button.click();
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    expect(s.send).not.toHaveBeenCalled();
    expect(s.draft.mock.lastCall?.[1]).toBe(true);
    done({ path: "a", thumb: "data:," });
    await vi.waitFor(() => expect(s.button.disabled).toBe(false));
    s.button.click();
    expect(s.send.mock.calls).toEqual([["look", ["a"]]]);
  });

  it("says so when a file is not a picture, and leaves pasted text alone", async () => {
    const s = setup();
    s.drop(file("notes.txt", "text/plain"), file("a.png"));
    await vi.waitFor(() => expect(s.thumbs().length).toBe(1));
    expect(s.note.textContent).toContain("notes.txt");
    expect(s.paste().defaultPrevented).toBe(false);
  });

  it("brings pictures back after an approval took the box over", () => {
    const s = setup({ initial: { text: "", pictures: [{ path: "a", thumb: "data:," }] } });
    expect(s.thumbs().length).toBe(1);
    s.button.click();
    expect(s.send.mock.calls).toEqual([["", ["a"]]]);
  });

  it("holds the box open while the file window is open", () => {
    const s = setup();
    s.chooser().click();
    expect(s.draft.mock.lastCall?.[1]).toBe(true);
  });

  it("takes a paste anywhere in the box, once, and not in a box that is gone", async () => {
    const old = setup();
    const s = setup();
    s.pasteAt(document.body, file("a.png"));
    await vi.waitFor(() => expect(s.thumbs().length).toBe(1));
    s.paste(file("b.png"));
    await vi.waitFor(() => expect(s.thumbs().length).toBe(2));
    expect(old.thumbs().length).toBe(0);
  });

  it("offers no pictures without a way to save them", () => {
    const box = renderBox(waiting, vi.fn(), undefined, undefined, undefined, { send: async () => {} });
    expect(box.querySelector(".ma-attach")).toBeNull();
  });
});
