// Pure builders for the model benchmark (AI card footer). settings.ts wires invoke/events.
export type BenchResult = {
  model: string;
  // "cancelled" and "judge_done" are non-model control events on the same `ma://benchmark`
  // stream (model: "") — handled before results.set, never stored in the results map.
  status: "running" | "done" | "error" | "cancelled" | "judge_done";
  coldMs?: number;
  warmMs?: number;
  score?: number | null;
  verdict?: string | null;
  suggestions?: { scenario: string; replies: string[] }[];
  error?: string;
};

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => (
    { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c] as string
  ));
}

/// Warm-latency band vs. how fast a suggestion must land to beat the MB5 press.
export function latencyClass(ms: number): "fast" | "ok" | "slow" {
  return ms < 2000 ? "fast" : ms < 5000 ? "ok" : "slow";
}

export function buildBenchPanel(models: string[]): HTMLElement {
  const root = document.createElement("div");
  root.className = "bench-panel";
  root.innerHTML =
    `<div class="bench-head">Benchmark models</div>` +
    models.map((m) =>
      `<label class="bench-pick"><input class="bench-model" type="checkbox" value="${esc(m)}"/> ${esc(m)}</label>`
    ).join("") +
    `<label class="bench-pick"><input class="bench-judge" type="checkbox"/> Judge results with a frontier model</label>` +
    `<button class="bench-run" type="button"${models.length ? "" : " disabled"}>Run benchmark</button>` +
    `<div class="bench-results"></div>`;
  return root;
}
