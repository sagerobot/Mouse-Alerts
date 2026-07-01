import { describe, it, expect, vi, beforeEach } from "vitest";
import { CHIMES, playChime } from "./sound";

describe("CHIMES", () => {
  it("exposes the four named recipes", () => {
    expect(Object.keys(CHIMES).sort()).toEqual(["chime", "marimba", "ping", "soft"]);
    // Each recipe is a non-empty list of notes.
    for (const name of Object.keys(CHIMES)) expect(CHIMES[name].length).toBeGreaterThan(0);
  });
});

describe("playChime", () => {
  beforeEach(() => {
    const osc = { type: "", frequency: { value: 0 }, connect: () => osc, start: vi.fn(), stop: vi.fn() };
    const gain = { gain: { setValueAtTime: vi.fn(), linearRampToValueAtTime: vi.fn(), exponentialRampToValueAtTime: vi.fn() }, connect: () => gain };
    (globalThis as any).AudioContext = vi.fn(() => ({
      currentTime: 0, destination: {}, close: vi.fn(),
      createOscillator: () => osc, createGain: () => gain,
    }));
    (globalThis as any).__gain = gain;
  });

  it("creates oscillators for the selected chime", () => {
    playChime("ping", 0.6);
    expect((globalThis as any).AudioContext).toHaveBeenCalled();
  });

  it("plays nothing at volume 0", () => {
    (globalThis as any).AudioContext.mockClear?.();
    playChime("chime", 0);
    expect((globalThis as any).AudioContext).not.toHaveBeenCalled();
  });

  it("does not throw on an unknown chime name (falls back to default)", () => {
    expect(() => playChime("nope", 0.6)).not.toThrow();
  });
});
