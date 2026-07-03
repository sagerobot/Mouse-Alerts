// Pure builders for the AI window's benchmark comparison table. ai-window.ts wires events.
import { latencyClass, type BenchResult } from "./benchmark-ui";

export type SortKey = "warm" | "cold" | "score" | null;

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => (
    { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c] as string
  ));
}

function getValue(r: BenchResult, key: Exclude<SortKey, null>): number | null {
  if (r.status !== "done") return null;
  const v = key === "warm" ? r.warmMs : key === "cold" ? r.coldMs : r.score;
  return v == null ? null : v;
}

/** Stable, non-mutating. Latencies ascend; score DESCENDS (higher is better); nulls last. */
export function sortResults(results: BenchResult[], key: SortKey): BenchResult[] {
  if (!key) return [...results];
  const dir = key === "score" ? -1 : 1;
  return [...results].sort((a, b) => {
    const av = getValue(a, key);
    const bv = getValue(b, key);
    const aHasValue = a.status === "done" && av != null;
    const bHasValue = b.status === "done" && bv != null;

    // Priority: value > null (done) > error/running
    if (aHasValue && bHasValue) {
      return (av - bv) * dir;
    }
    if (aHasValue) return -1; // a has value, b doesn't
    if (bHasValue) return 1; // b has value, a doesn't

    // Both don't have values: done before non-done
    const aDone = a.status === "done";
    const bDone = b.status === "done";
    if (aDone && !bDone) return -1;
    if (!aDone && bDone) return 1;
    return 0; // both same priority, preserve order
  });
}

function detailRow(r: BenchResult): string {
  const body = (r.suggestions ?? [])
    .map((s) => `<div class="bench-scenario"><span class="bench-scenario-name">${esc(s.scenario)}:</span> ${s.replies.map(esc).join(" · ")}</div>`)
    .join("");
  return `<tr class="bench-detail"><td colspan="6">${body}</td></tr>`;
}

function row(r: BenchResult, expanded: ReadonlySet<string>): string {
  const m = esc(r.model);
  if (r.status === "running") {
    return `<tr class="bench-row" data-model="${m}"><td>${m}</td><td colspan="5">running…</td></tr>`;
  }
  if (r.status === "error") {
    return `<tr class="bench-row" data-model="${m}"><td>${m}</td><td class="bench-error" colspan="5">${esc(r.error ?? "failed")}</td></tr>`;
  }
  const warm = r.warmMs ?? 0;
  const score = r.score == null ? "—" : esc(String(r.score));
  const verdict = r.verdict == null ? "" : esc(r.verdict);
  return (
    `<tr class="bench-row" data-model="${m}"><td>${m}</td>` +
    `<td><span data-speed="${latencyClass(warm)}">${warm} ms</span></td>` +
    `<td>${r.coldMs ?? 0} ms</td><td>${score}</td><td>${verdict}</td>` +
    `<td><button class="bench-use" type="button" data-model="${m}">use this</button></td></tr>` +
    (expanded.has(r.model) ? detailRow(r) : "")
  );
}

export function buildBenchTable(results: BenchResult[], sortKey: SortKey, expanded: ReadonlySet<string>): HTMLElement {
  const root = document.createElement("table");
  root.className = "bench-table";
  root.innerHTML =
    `<thead><tr><th>model</th><th data-sort="warm">warm</th><th data-sort="cold">cold</th>` +
    `<th data-sort="score">score</th><th>verdict</th><th></th></tr></thead>` +
    `<tbody>${sortResults(results, sortKey).map((r) => row(r, expanded)).join("")}</tbody>`;
  return root;
}

/** Union of scenario names across done results, first-seen order. */
export function scenarioNames(results: BenchResult[]): string[] {
  const out: string[] = [];
  for (const r of results) {
    if (r.status !== "done") continue;
    for (const s of r.suggestions ?? []) {
      if (!out.includes(s.scenario)) out.push(s.scenario);
    }
  }
  return out;
}

/** One column per done model: its replies for `scenario` (or an em-dash placeholder). */
export function buildSideBySide(results: BenchResult[], scenario: string): HTMLElement {
  const root = document.createElement("div");
  root.className = "bench-sbs";
  root.innerHTML = results
    .filter((r) => r.status === "done")
    .map((r) => {
      const replies = (r.suggestions ?? []).find((s) => s.scenario === scenario)?.replies;
      const body = replies?.length
        ? replies.map((x) => `<div class="bench-sbs-reply">${esc(x)}</div>`).join("")
        : `<div class="bench-sbs-reply">—</div>`;
      return `<div class="bench-sbs-col" data-model="${esc(r.model)}"><div class="bench-sbs-head">${esc(r.model)}</div>${body}</div>`;
    })
    .join("");
  return root;
}

/** Run-button re-enable condition: every picked model has reported done or error. */
export function runComplete(picked: ReadonlySet<string>, results: ReadonlyMap<string, BenchResult>): boolean {
  for (const m of picked) {
    const r = results.get(m);
    if (!r || r.status === "running") return false;
  }
  return true;
}

/** The Run/Stop toggle button's label + disabled state. While running it's always an enabled
 *  "Stop" (so the user can always cancel); idle it's "Run benchmark", disabled with nothing
 *  picked. */
export function runButtonState(running: boolean, pickedCount: number): { label: string; disabled: boolean } {
  return running
    ? { label: "Stop", disabled: false }
    : { label: "Run benchmark", disabled: pickedCount === 0 };
}
