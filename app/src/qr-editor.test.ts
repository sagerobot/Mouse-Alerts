import { describe, it, expect } from "vitest";
import { buildQuickReplyEditor, readQuickReplyEditor, type QuickReplyData } from "./qr-editor";

const data: QuickReplyData = {
  enabled: true,
  button: "mb5",
  default: ["sounds good", "approved"],
  rules: [{ when_contains: "Subagent-Driven", responses: ["1. Subagent"] }],
};

describe("buildQuickReplyEditor", () => {
  it("renders a Default card and one card per rule", () => {
    const el = buildQuickReplyEditor(data);
    expect(el.querySelector('.qr-card[data-default]')).toBeTruthy();
    expect(el.querySelectorAll('.qr-card[data-rule]').length).toBe(1);
    // Default responses appear as editable inputs.
    const defResp = el.querySelectorAll<HTMLInputElement>('.qr-card[data-default] .qr-response');
    expect([...defResp].map((i) => i.value)).toEqual(["sounds good", "approved"]);
    // Rule trigger + response render.
    expect(el.querySelector<HTMLInputElement>('.qr-card[data-rule] .qr-trigger')!.value).toBe("Subagent-Driven");
  });

  it("round-trips through read", () => {
    const el = buildQuickReplyEditor(data);
    expect(readQuickReplyEditor(el)).toEqual(data);
  });
});
