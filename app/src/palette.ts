import "./theme.css";
import "./palette.css";
import { buildPalette } from "./palette-ui";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const root = document.getElementById("palette-root")!;

// null = nothing on screen from our perspective; cleared on pick/Esc, replaced on every ma://palette.
let shown: { responses: string[]; ai: string[]; canEnhance: boolean; canUndo: boolean } | null = null;

// The "palette_grow" live pop-in (AI section arriving after the palette is already up) shifts
// every button up under a possibly-hovering cursor. A click racing that reflow lands on a
// button that just moved into place a moment ago, not the one the user meant to hit — clicking
// would type the WRONG reply + Enter into the terminal. Guard clicks for a short window after a
// grow; the initial "palette_ready" render must NOT set this (that appearance is under an
// intentional press, there is no reflow to race).
let clickGuardUntil = 0;

function render(measureCmd: "palette_ready" | "palette_grow") {
  if (!shown) return;
  const palette = buildPalette(shown.responses, shown.ai, { canEnhance: shown.canEnhance, canUndo: shown.canUndo });
  root.replaceChildren(palette);
  // Measure the PALETTE element (it is inline-flex, so it shrink-wraps tightly to the buttons).
  // Measuring #palette-root instead would report the full window width and a line-box descender
  // gap, sizing the window wrong. PAD leaves room so the item drop-shadows aren't clipped by the
  // window edge (the body padding insets the content by the same amount — see palette.css).
  const PAD = 10;
  requestAnimationFrame(() => {
    const r = palette.getBoundingClientRect();
    invoke(measureCmd, {
      width: Math.ceil(r.width) + PAD * 2,
      height: Math.ceil(r.height) + PAD * 2,
    });
  });
}

listen<{ responses: string[]; ai?: string[]; theme?: string; textScale?: number; canEnhance?: boolean; canUndo?: boolean }>(
  "ma://palette",
  (e) => {
    document.documentElement.dataset.theme = e.payload.theme || "default";
    document.documentElement.style.fontSize = `${(e.payload.textScale ?? 1) * 100}%`;
    shown = {
      responses: e.payload.responses,
      ai: e.payload.ai ?? [],
      canEnhance: (e.payload as { canEnhance?: boolean }).canEnhance ?? false,
      canUndo: (e.payload as { canUndo?: boolean }).canUndo ?? false,
    };
    render("palette_ready");
  },
);

// Late generation finished while the palette is up: append the AI section and grow in place.
listen<{ replies: string[] }>("ma://palette-ai", (e) => {
  if (!shown || e.payload.replies.length === 0) return;
  shown.ai = e.payload.replies;
  clickGuardUntil = performance.now() + 300;
  render("palette_grow");
});

root.addEventListener("click", (ev) => {
  const btn = (ev.target as HTMLElement).closest<HTMLButtonElement>(".qr-item");
  if (!btn) return;
  if (performance.now() < clickGuardUntil) return;
  if (btn.classList.contains("qr-enhance")) { shown = null; invoke("enhance_start"); return; }
  if (btn.classList.contains("qr-undo")) { shown = null; invoke("enhance_undo_apply"); return; }
  shown = null;
  invoke("pick_reply", { text: btn.textContent || "" });
});

document.addEventListener("keydown", (ev) => {
  if (ev.key === "Escape") {
    shown = null;
    invoke("palette_dismiss");
  }
});

// Warm-up done: hide the off-screen window the backend showed at startup.
invoke("palette_warm_done").catch(() => {});
