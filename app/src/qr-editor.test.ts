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

  it("round-trips through read (enabled:true, button:mb5)", () => {
    const el = buildQuickReplyEditor(data);
    expect(readQuickReplyEditor(el)).toEqual(data);
  });

  it("round-trips through read (enabled:false, button:mb4)", () => {
    const d: QuickReplyData = {
      enabled: false,
      button: "mb4",
      default: ["ok"],
      rules: [{ when_contains: "deploy", responses: ["deploying now", "on it"] }],
    };
    const el = buildQuickReplyEditor(d);
    expect(readQuickReplyEditor(el)).toEqual(d);
  });

  it("HTML-escapes special chars and round-trips the literal string", () => {
    const d: QuickReplyData = {
      enabled: true,
      button: "mb5",
      default: ['<script>alert("xss")</script>', "a & b"],
      rules: [{ when_contains: '<img src=x onerror=alert(1)>', responses: ['"quoted"'] }],
    };
    const el = buildQuickReplyEditor(d);
    // No injected elements.
    expect(el.querySelector("script")).toBeNull();
    expect(el.querySelector("img")).toBeNull();
    // Values round-trip as literal strings (not entities).
    const result = readQuickReplyEditor(el);
    expect(result.default[0]).toBe('<script>alert("xss")</script>');
    expect(result.default[1]).toBe("a & b");
    expect(result.rules[0].when_contains).toBe('<img src=x onerror=alert(1)>');
    expect(result.rules[0].responses[0]).toBe('"quoted"');
  });
});
