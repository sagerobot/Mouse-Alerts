import "./theme.css";
import "./ai-window.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { applyEnabledState, buildAiConfigStrip, readAiCard, type AiData } from "./ai-settings";
import { buildBenchPanel, type BenchResult } from "./benchmark-ui";
import { buildBenchTable, buildSideBySide, runButtonState, runComplete, scenarioNames, sortResults, type SortKey } from "./bench-table";

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => (
    { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c] as string
  ));
}

invoke<string>("get_theme").then((t) => { document.documentElement.dataset.theme = t || "default"; }).catch(() => {});

const root = document.getElementById("ai-root")!;
root.innerHTML =
  `<div class="aiw-config" data-strip-mount></div>` +
  `<div class="aiw-body">` +
  `<aside class="aiw-sidebar bench-controls" data-controls-mount></aside>` +
  `<section class="aiw-results">` +
  `<div class="bench-view-toggle"><button class="view-table" type="button">Table</button>` +
  `<button class="view-sbs" type="button">Side by side</button>` +
  `<select class="sbs-scenario"></select>` +
  `<button class="bench-open-file" type="button">Open results file</button>` +
  `<button class="bench-judge-now" type="button">Judge results</button>` +
  `<span class="bench-caption"></span></div>` +
  `<div data-results-mount></div>` +
  `</section>` +
  `</div>`;

const stripMount = root.querySelector<HTMLElement>("[data-strip-mount]")!;
const controlsMount = root.querySelector<HTMLElement>("[data-controls-mount]")!;
const resultsMount = root.querySelector<HTMLElement>("[data-results-mount]")!;
const caption = root.querySelector<HTMLElement>(".bench-caption")!;
const scenarioPick = root.querySelector<HTMLSelectElement>(".sbs-scenario")!;
const judgeBtn = root.querySelector<HTMLButtonElement>(".bench-judge-now")!;

// ---- state ----
const results = new Map<string, BenchResult>();
let picked = new Set<string>();
let sortKey: SortKey = null;
let view: "table" | "sbs" = "table";
const expanded = new Set<string>();
let running = false;
let stripSeq = 0;

/** Re-applies the Run/Stop button's label + disabled state from current `running` +
 *  live-checked model count. Reassigned by mountControls each time the panel is rebuilt. */
let syncRunButton: () => void = () => {};

function renderResults() {
  const list = [...results.values()];
  const names = scenarioNames(list);
  const prev = scenarioPick.value;
  scenarioPick.innerHTML = names
    .map((s) => `<option value="${esc(s)}">${esc(s)}</option>`)
    .join("");
  if (names.includes(prev)) scenarioPick.value = prev;
  scenarioPick.style.display = view === "sbs" ? "" : "none";
  resultsMount.replaceChildren(
    view === "table"
      ? buildBenchTable(list, sortKey, expanded)
      : buildSideBySide(sortResults(list, sortKey), scenarioPick.value || scenarioNames(list)[0] || ""),
  );
  if (running && runComplete(picked, results)) {
    running = false;
    syncRunButton();
  }
}

// ---- benchmark event stream (module-level: registered exactly once) ----
listen<BenchResult>("ma://benchmark", (e) => {
  const { status } = e.payload;
  // Non-model control events on the same stream (model: "") — handled before results.set,
  // never stored in the results map.
  if (status === "cancelled") {
    running = false;
    syncRunButton();
    return;
  }
  if (status === "judge_done") {
    const p = e.payload as unknown as { judged: number; failed: number; error: string | null };
    caption.textContent = p.failed
      ? `judged ${p.judged}, ${p.failed} failed: ${p.error}`
      : `judged ${p.judged} models`;
    // Defense-in-depth: if a judge pass ever superseded a run (shared abort slot on the
    // backend), un-wedge the Run/Stop button; harmless when already idle.
    running = false;
    syncRunButton();
    return;
  }
  results.set(e.payload.model, e.payload);
  renderResults();
});

// ---- config strip ----
async function mountStrip() {
  const seq = ++stripSeq;
  const qr = await invoke<any>("get_quick_replies");
  if (seq !== stripSeq) return;
  const data: AiData = {
    enabled: qr.ai.enabled, baseUrl: qr.ai.baseUrl, model: qr.ai.model, apiKey: qr.ai.apiKey,
    judgeBaseUrl: qr.judge.baseUrl, judgeModel: qr.judge.model, judgeApiKey: qr.judge.apiKey,
  };
  let models: string[] = [];
  try { models = await invoke<string[]>("ai_list_models"); } catch { /* server down */ }
  if (seq !== stripSeq) return;

  const strip = buildAiConfigStrip(data, models);
  stripMount.replaceChildren(strip);

  const save = async () => {
    const d = readAiCard(strip);
    applyEnabledState(strip, d.enabled);
    await invoke("set_ai_settings", {
      enabled: d.enabled, baseUrl: d.baseUrl, model: d.model, apiKey: d.apiKey,
      judgeBaseUrl: d.judgeBaseUrl, judgeModel: d.judgeModel, judgeApiKey: d.judgeApiKey,
    }).catch(() => {});
  };
  strip.addEventListener("change", save); // in place — never re-mounts (mid-edit safety)
  strip.querySelector(".ai-refresh")?.addEventListener("click", () => { mountStrip(); });
  strip.querySelector(".ai-judge-preset")?.addEventListener("click", () => {
    const url = strip.querySelector<HTMLInputElement>(".ai-judge-base-url")!;
    const model = strip.querySelector<HTMLInputElement>(".ai-judge-model")!;
    if (!url.value) url.value = "https://generativelanguage.googleapis.com/v1beta/openai";
    if (!model.value) model.value = "gemini-2.5-flash";
    strip.dispatchEvent(new Event("change", { bubbles: true }));
  });
  strip.querySelector(".ai-test")?.addEventListener("click", async () => {
    const status = strip.querySelector<HTMLElement>(".ai-status")!;
    status.removeAttribute("data-err");
    status.textContent = "testing…";
    try { status.textContent = "✓ " + (await invoke<string>("ai_test_connection")); }
    catch (e) { status.dataset.err = "1"; status.textContent = String(e); }
  });

  mountControls(models);
}

// ---- benchmark controls (model checkboxes + judge + run/stop toggle) ----
async function mountControls(models?: string[]) {
  if (!models) {
    try { models = await invoke<string[]>("ai_list_models"); } catch { models = []; }
  }
  const panel = buildBenchPanel(models);
  panel.querySelector(".bench-results")?.remove(); // results render in [data-results-mount]
  controlsMount.replaceChildren(panel);
  const runBtn = panel.querySelector<HTMLButtonElement>(".bench-run")!;

  const sync = () => {
    const checkedCount = panel.querySelectorAll<HTMLInputElement>(".bench-model:checked").length;
    const { label, disabled } = runButtonState(running, checkedCount);
    runBtn.textContent = label;
    runBtn.disabled = disabled;
    // Judging shares the backend abort slot with the run — starting it mid-run would abort
    // the benchmark, so it's gated while a run is in flight.
    judgeBtn.disabled = running;
  };
  syncRunButton = sync;
  panel.addEventListener("change", (ev) => {
    if ((ev.target as HTMLElement).classList.contains("bench-model")) sync();
  });
  sync();

  runBtn.addEventListener("click", () => {
    if (running) {
      invoke("stop_benchmark").catch(() => {});
      return;
    }
    const pick = [...panel.querySelectorAll<HTMLInputElement>(".bench-model:checked")].map((i) => i.value);
    if (!pick.length) return;
    picked = new Set(pick);
    results.clear();
    expanded.clear();
    running = true;
    caption.textContent = "";
    sync();
    renderResults();
    invoke("run_benchmark", {
      models: pick,
      useJudge: panel.querySelector<HTMLInputElement>(".bench-judge")!.checked,
      savedAt: new Date().toISOString(),
    }).catch(() => { running = false; sync(); });
  });
}

// ---- results-area event delegation ----
resultsMount.addEventListener("click", (ev) => {
  const t = ev.target as HTMLElement;
  const use = t.closest<HTMLButtonElement>(".bench-use");
  if (use) {
    const sel = stripMount.querySelector<HTMLSelectElement>(".ai-model");
    if (sel) { sel.value = use.dataset.model ?? ""; sel.dispatchEvent(new Event("change", { bubbles: true })); }
    return;
  }
  const th = t.closest<HTMLElement>("th[data-sort]");
  if (th) { sortKey = th.dataset.sort as SortKey; renderResults(); return; }
  const rowEl = t.closest<HTMLElement>("tr.bench-row[data-model]");
  if (rowEl) {
    const m = rowEl.dataset.model!;
    if (expanded.has(m)) expanded.delete(m); else expanded.add(m);
    renderResults();
  }
});
const viewTableBtn = root.querySelector<HTMLButtonElement>(".view-table")!;
const viewSbsBtn = root.querySelector<HTMLButtonElement>(".view-sbs")!;
function updateViewButtons() {
  viewTableBtn.classList.toggle("active", view === "table");
  viewSbsBtn.classList.toggle("active", view === "sbs");
}
viewTableBtn.addEventListener("click", () => { view = "table"; updateViewButtons(); renderResults(); });
viewSbsBtn.addEventListener("click", () => { view = "sbs"; updateViewButtons(); renderResults(); });
updateViewButtons();
scenarioPick.addEventListener("change", renderResults);
root.querySelector<HTMLButtonElement>(".bench-open-file")!.addEventListener("click", () => {
  invoke("open_benchmark_file").catch(() => {});
});
judgeBtn.addEventListener("click", () => {
  if (running) return; // judging shares the backend abort slot — it would kill the run
  caption.textContent = "judging…";
  invoke("judge_results").catch(() => {});
});

// ---- hydrate last run from disk ----
invoke<{ savedAt: string | null; results: BenchResult[] }>("get_benchmark_results").then((v) => {
  if (results.size > 0 || !v.results.length) return; // a live run beats stale disk data
  for (const r of v.results) results.set(r.model, r);
  if (v.savedAt) caption.textContent = `from ${new Date(v.savedAt).toLocaleString()}`;
  renderResults();
}).catch(() => {});

// ---- focus refresh: ONLY the enable toggle + greying (never rebuild fields mid-edit) ----
window.addEventListener("focus", async () => {
  invoke<string>("get_theme").then((t) => { document.documentElement.dataset.theme = t || "default"; }).catch(() => {});
  try {
    const qr = await invoke<any>("get_quick_replies");
    const box = stripMount.querySelector<HTMLInputElement>(".ai-enabled");
    if (box && box.checked !== qr.ai.enabled) {
      box.checked = qr.ai.enabled;
      applyEnabledState(stripMount.firstElementChild as HTMLElement, qr.ai.enabled);
    }
  } catch { /* daemon busy: skip */ }
});

mountStrip();
