import "./theme.css";
import "./palette.css";
import { buildPalette } from "./palette-ui";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const root = document.getElementById("palette-root")!;

listen<{ responses: string[]; theme?: string; textScale?: number }>("ma://palette", (e) => {
  document.documentElement.dataset.theme = e.payload.theme || "default";
  document.documentElement.style.fontSize = `${(e.payload.textScale ?? 1) * 100}%`;
  root.replaceChildren(buildPalette(e.payload.responses));
  // Measure on the next frame, then ask the backend to size + place + show the window.
  requestAnimationFrame(() => {
    const r = root.getBoundingClientRect();
    invoke("palette_ready", { width: Math.ceil(r.width), height: Math.ceil(r.height) });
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
