// Pure builders for the model benchmark (AI card footer). settings.ts wires invoke/events.
export type BenchResult = {
  model: string;
  status: "running" | "done" | "error";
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

export function buildBenchCard(r: BenchResult): HTMLElement {
  const root = document.createElement("div");
  root.className = "bench-card";
  if (r.status === "running") {
    root.innerHTML = `<div class="bench-title">${esc(r.model)} — running…</div>`;
    return root;
  }
  if (r.status === "error") {
    root.innerHTML =
      `<div class="bench-title">${esc(r.model)}</div>` +
      `<div class="bench-error">${esc(r.error ?? "failed")}</div>`;
    return root;
  }
  const warm = r.warmMs ?? 0;
  const score = r.score == null ? "" : ` · score ${esc(String(r.score))}${r.verdict ? ` — ${esc(r.verdict)}` : ""}`;
  root.innerHTML =
    `<div class="bench-title">${esc(r.model)}</div>` +
    `<div class="bench-stats"><span data-speed="${latencyClass(warm)}">warm ${warm} ms</span>` +
    ` · cold ${r.coldMs ?? 0} ms${score}</div>` +
    (r.suggestions ?? []).map((s) =>
      `<div class="bench-scenario"><span class="bench-scenario-name">${esc(s.scenario)}:</span> ${s.replies.map(esc).join(" · ")}</div>`
    ).join("") +
    `<button class="bench-use" type="button" data-model="${esc(r.model)}">use this</button>`;
  return root;
}
