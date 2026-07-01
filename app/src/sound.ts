// Synthesized alert chimes via Web Audio (no assets). Each recipe is a list of
// { f: frequency Hz, t: start offset s, type: oscillator wave }. Best-effort;
// ignores any audio errors. Volume (0..1) scales the peak gain.

type Note = { f: number; t: number; type?: OscillatorType };

export const CHIMES: Record<string, Note[]> = {
  chime:   [{ f: 880, t: 0 }, { f: 1174.66, t: 0.12 }],                 // A5 -> D6 (current)
  soft:    [{ f: 523.25, t: 0, type: "sine" }],                          // gentle C5
  ping:    [{ f: 1568, t: 0, type: "sine" }],                            // bright G6
  marimba: [{ f: 659.25, t: 0, type: "triangle" }, { f: 987.77, t: 0.09, type: "triangle" }], // E5 -> B5
};

export function playChime(chime: string = "chime", volume: number = 0.6): void {
  if (volume <= 0) return;
  const notes = CHIMES[chime] ?? CHIMES.chime;
  try {
    const Ctx = window.AudioContext || (window as any).webkitAudioContext;
    const ctx = new Ctx();
    const now = ctx.currentTime;
    const peak = 0.18 * Math.max(0, Math.min(1, volume));
    for (const n of notes) {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = n.type ?? "sine";
      osc.frequency.value = n.f;
      const t = now + n.t;
      gain.gain.setValueAtTime(0, t);
      gain.gain.linearRampToValueAtTime(peak, t + 0.02);
      gain.gain.exponentialRampToValueAtTime(0.0001, t + 0.28);
      osc.connect(gain).connect(ctx.destination);
      osc.start(t);
      osc.stop(t + 0.3);
    }
    setTimeout(() => ctx.close(), 800);
  } catch { /* no audio available — ignore */ }
}
