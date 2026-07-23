import "./theme.css";
import "./enhance.css";
import { buildCard, buildStatus, type VaguePoint } from "./enhance-ui";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const root = document.getElementById("enhance-root")!;

let points: VaguePoint[] = [];
let answers: (string | null)[] = [];
let current = 0;
let infoTimer: number | undefined;
let ended = false;

// answer() → showCard() swaps the NEXT card's buttons in at the same cursor position; the
// second click of a double-click would land on a freshly rendered option and answer a
// question the user never read — into the terminal, via type_append. Guard option/Skip
// clicks for a short window after every card render (same class of race palette.ts guards
// after palette_grow). Free-text Enter needs no guard — typing into the input implies intent.
let clickGuardUntil = 0;

function measure() {
  const card = root.firstElementChild as HTMLElement | null;
  if (!card) return;
  const PAD = 10;
  requestAnimationFrame(() => {
    const r = card.getBoundingClientRect();
    invoke("enhance_ready", { width: Math.ceil(r.width) + PAD * 2, height: Math.ceil(r.height) + PAD * 2 });
  });
}

function showCard() {
  if (current >= points.length) {
    ended = true;
    root.replaceChildren();
    invoke("enhance_finish", { answers });
    points = [];
    return;
  }
  const card = buildCard(points[current], current, points.length);
  root.replaceChildren(card);
  clickGuardUntil = performance.now() + 250;
  card.querySelector<HTMLInputElement>(".eh-custom")!.focus();
  measure();
}

function answer(value: string | null) {
  if (ended) return;
  answers[current] = value;
  current += 1;
  showCard();
}

type Payload = { phase: "busy" | "info" | "cards"; label?: string; points?: VaguePoint[]; theme?: string; textScale?: number };

listen<Payload>("ma://enhance", (e) => {
  document.documentElement.dataset.theme = e.payload.theme || "default";
  document.documentElement.style.fontSize = `${(e.payload.textScale ?? 1) * 100}%`;
  window.clearTimeout(infoTimer);
  ended = false;
  if (e.payload.phase === "cards") {
    points = e.payload.points ?? [];
    answers = points.map(() => null);
    current = 0;
    showCard();
    return;
  }
  root.replaceChildren(buildStatus(e.payload.label ?? "", e.payload.phase === "busy"));
  measure();
  if (e.payload.phase === "info") {
    infoTimer = window.setTimeout(() => invoke("enhance_cancel"), 1800);
  }
});

root.addEventListener("click", (ev) => {
  const t = ev.target as HTMLElement;
  const opt = t.closest<HTMLButtonElement>(".eh-option");
  const skip = t.closest(".eh-skip");
  if ((opt || skip) && performance.now() < clickGuardUntil) return;
  if (opt) return answer(opt.textContent || "");
  if (skip) return answer(null);
});

document.addEventListener("keydown", (ev) => {
  if (ev.key === "Escape") {
    if (ended) return;
    window.clearTimeout(infoTimer);
    ended = true;
    root.replaceChildren();
    points = [];
    invoke("enhance_cancel");
    return;
  }
  if (ev.key === "Enter") {
    const input = root.querySelector<HTMLInputElement>(".eh-custom");
    if (input && document.activeElement === input && input.value.trim()) {
      answer(input.value.trim());
    }
  }
});

invoke("enhance_warm_done").catch(() => {});
