import { describe, expect, it } from "vitest";
import {
  applyEnabledState, buildAiCard, buildAiConfigStrip, buildAiDrawerCard, readAiCard,
} from "./ai-settings";

const data = {
  enabled: true, baseUrl: "http://localhost:1234/v1", model: "", apiKey: "",
  judgeBaseUrl: "", judgeModel: "", judgeApiKey: "",
};

describe("AI settings card", () => {
  it("round-trips values through build + read", () => {
    const d = { ...data, model: "qwen3-8b", apiKey: "k", judgeBaseUrl: "http://j/v1" };
    const el = buildAiCard(d, ["qwen3-8b", "llama3.1"]);
    expect(readAiCard(el)).toEqual(d);
  });

  it("model dropdown has auto first and keeps unknown pinned models", () => {
    const el = buildAiCard({ ...data, model: "gemini-2.5-flash" }, ["local-a"]);
    const opts = [...el.querySelectorAll<HTMLOptionElement>(".ai-model option")];
    expect(opts[0].value).toBe("");
    expect(opts[0].textContent).toContain("auto");
    expect(opts.some((o) => o.value === "gemini-2.5-flash" && o.selected)).toBe(true);
  });

  it("greys fields out when disabled", () => {
    const el = buildAiCard({ ...data, enabled: false }, []);
    expect(el.querySelector<HTMLInputElement>(".ai-base-url")!.disabled).toBe(true);
    expect(el.querySelector<HTMLInputElement>(".ai-enabled")!.disabled).toBe(false);
    expect(readAiCard(el).enabled).toBe(false);
  });

  it("api key is a password field", () => {
    const el = buildAiCard(data, []);
    expect(el.querySelector<HTMLInputElement>(".ai-api-key")!.type).toBe("password");
  });

  it("applyEnabledState toggles fields in place, sparing the enable checkbox", () => {
    const el = buildAiCard(data, []);
    applyEnabledState(el, false);
    expect(el.querySelector<HTMLInputElement>(".ai-base-url")!.disabled).toBe(true);
    expect(el.querySelector<HTMLButtonElement>(".ai-test")!.disabled).toBe(true);
    expect(el.querySelector<HTMLInputElement>(".ai-enabled")!.disabled).toBe(false);
    applyEnabledState(el, true);
    expect(el.querySelector<HTMLInputElement>(".ai-base-url")!.disabled).toBe(false);
    expect(el.querySelector<HTMLButtonElement>(".ai-test")!.disabled).toBe(false);
  });
});

describe("AI config strip", () => {
  it("round-trips all 7 fields through build + read", () => {
    const d = { ...data, model: "qwen3-8b", apiKey: "k", judgeBaseUrl: "http://j/v1" };
    const el = buildAiConfigStrip(d, ["qwen3-8b", "llama3.1"]);
    expect(readAiCard(el)).toEqual(d);
  });

  it("keeps unknown pinned models selectable and auto first", () => {
    const el = buildAiConfigStrip({ ...data, model: "gemini-2.5-flash" }, ["local-a"]);
    const opts = [...el.querySelectorAll<HTMLOptionElement>(".ai-model option")];
    expect(opts[0].value).toBe("");
    expect(opts.some((o) => o.value === "gemini-2.5-flash" && o.selected)).toBe(true);
  });

  it("greys fields when disabled and applyEnabledState round-trips", () => {
    const el = buildAiConfigStrip({ ...data, enabled: false }, []);
    expect(el.querySelector<HTMLInputElement>(".ai-base-url")!.disabled).toBe(true);
    expect(el.querySelector<HTMLInputElement>(".ai-enabled")!.disabled).toBe(false);
    applyEnabledState(el, true);
    expect(el.querySelector<HTMLInputElement>(".ai-base-url")!.disabled).toBe(false);
  });

  it("has no bench mount (the window owns benchmark placement)", () => {
    expect(buildAiConfigStrip(data, []).querySelector("[data-bench-mount]")).toBeNull();
  });
});

describe("AI drawer card", () => {
  it("renders toggle + open button only", () => {
    const el = buildAiDrawerCard(true);
    expect(el.querySelector<HTMLInputElement>(".ai-enabled")!.checked).toBe(true);
    expect(el.querySelector(".ai-open")!.textContent).toContain("Open AI settings");
    expect(el.querySelectorAll("input, button").length).toBe(2);
  });
});
