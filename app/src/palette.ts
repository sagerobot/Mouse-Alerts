import "./theme.css";
import "./palette.css";
import { buildPalette } from "./palette-ui";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const root = document.getElementById("palette-root")!;

listen<{ responses: string[]; theme?: string; textScale?: number }>("ma://palette", (e) => {
  document.documentElement.dataset.theme = e.payload.theme || "default";
  document.documentElement.style.fontSize = `${(e.payload.textScale ?? 1) * 100}%`;
  const palette = buildPalette(e.payload.responses);
  root.replaceChildren(palette);
  // Measure the PALETTE element (it is inline-flex, so it shrink-wraps tightly to the buttons).
  // Measuring #palette-root instead would report the full window width and a line-box descender
  // gap, sizing the window wrong. PAD leaves room so the item drop-shadows aren't clipped by the
  // window edge (the body padding insets the content by the same amount — see palette.css).
  const PAD = 10;
  requestAnimationFrame(() => {
    const r = palette.getBoundingClientRect();
    invoke("palette_ready", {
      width: Math.ceil(r.width) + PAD * 2,
      height: Math.ceil(r.height) + PAD * 2,
    });
  });
});

root.addEventListener("click", (ev) => {
  const btn = (ev.target as HTMLElement).closest<HTMLButtonElement>(".qr-item");
  if (btn) invoke("pick_reply", { text: btn.textContent || "" });
});

document.addEventListener("keydown", (ev) => {
  if (ev.key === "Escape") invoke("palette_dismiss");
});

// Warm-up done: hide the off-screen window the backend showed at startup.
invoke("palette_warm_done").catch(() => {});
