import { describe, it, expect, vi } from "vitest";
import { dragByBand, renderBox, type Payload } from "./render";

const payload: Payload = { id: 1, kind: "approval", project: "p", tool: "Bash", summary: "", detail: "ls", dangerous: false, reasons: [] };

function setup() {
  const box = renderBox(payload, vi.fn());
  const drag = vi.fn();
  dragByBand(box, drag);
  const band = box.querySelector<HTMLElement>(".ma-band")!;
  band.setPointerCapture = () => {};
  const send = (type: string, x: number, target: Element = band, button = 0) =>
    target.dispatchEvent(Object.assign(new Event(type, { bubbles: true }), { clientX: x, clientY: 0, button, pointerId: 1 }));
  return { box, drag, send };
}

describe("dragByBand", () => {
  it("starts one drag when the held bar moves", () => {
    const { drag, send } = setup();
    send("pointerdown", 1);
    send("pointermove", 2);
    expect(drag).not.toHaveBeenCalled();
    send("pointermove", 6);
    send("pointermove", 20);
    expect(drag.mock.calls).toEqual([[1, 0]]);
  });

  it("ignores clicks, other buttons, and the close button", () => {
    const { box, drag, send } = setup();
    send("pointerdown", 0);
    send("pointerup", 0);
    send("pointermove", 50);
    send("pointerdown", 0, undefined, 2);
    send("pointermove", 50);
    send("pointerdown", 0, box.querySelector(".ma-close")!);
    send("pointermove", 50);
    expect(drag).not.toHaveBeenCalled();
  });
});
