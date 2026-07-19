import "./theme.css";
import { renderBox, primaryButton, applySummary, fadeSummary, summaryEventMatches, type Payload, type SummaryEvent } from "./render";
import { playChime } from "./sound";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import { windowSizeForBox } from "./layout";

const root = document.getElementById("app")!;

function applySettings(s: { theme?: string; textScale?: number; reduceMotion?: boolean; themeFaithful?: boolean }) {
  const root = document.documentElement;
  if (s.theme) root.dataset.theme = s.theme;
  if (typeof s.textScale === "number") root.style.setProperty("--ma-text-scale", String(s.textScale));
  // Only touch the attribute when reduceMotion is explicitly present, so a partial-key
  // ma://settings update (e.g. just a theme change) doesn't clear an unrelated setting.
  if (s.reduceMotion === true) root.dataset.reduceMotion = "1";
  else if (s.reduceMotion === false) delete root.dataset.reduceMotion;
  if (s.themeFaithful === true) root.dataset.faithful = "1";
  else if (s.themeFaithful === false) delete root.dataset.faithful;
}
listen<{ theme?: string; textScale?: number; reduceMotion?: boolean; themeFaithful?: boolean }>("ma://settings", (e) => applySettings(e.payload));

// The currently rendered box + its payload, for late ma://alert-summary delivery. The box
// window is hidden Rust-side without notifying us, so this may point at a hidden box —
// applying a summary to it is harmless (replaced wholesale on the next ma://show).
let current: { box: HTMLElement; payload: Payload } | null = null;
let summaryTimer: number | undefined;

listen<SummaryEvent>("ma://alert-summary", (e) => {
  if (!current || !summaryEventMatches(current.payload, e.payload)) return;
  clearTimeout(summaryTimer);
  applySummary(current.box, e.payload.summary);
});

listen<Payload>("ma://show", async (e) => {
  const box = renderBox(
    e.payload,
    (d) => invoke("submit_decision", { decision: d }),
    () => invoke("engage_alert"),
    (index) => invoke("answer_question", { index }),
    () => invoke("toggle_media"),
  );
  clearTimeout(summaryTimer);
  current = { box, payload: e.payload };
  if (e.payload.kind === "notification" && e.payload.summaryPending && !e.payload.aiSummary) {
    // One second past the daemon's 15s generation timeout: nothing is coming — fade the shimmer.
    summaryTimer = window.setTimeout(() => fadeSummary(box), 16_000);
  }
  applySettings({ theme: e.payload.theme || "default", textScale: e.payload.textScale, reduceMotion: e.payload.reduceMotion, themeFaithful: e.payload.themeFaithful });
  if (e.payload.playSound) playChime(e.payload.soundChime, e.payload.soundVolume);
  root.replaceChildren(box);
  // Size the window to the content, then show it. We measure synchronously:
  // getBoundingClientRect forces a layout reflow, which works even when the window has
  // never been painted. (requestAnimationFrame does NOT fire on a cold/hidden WebView2
  // window, so depending on it left the very first box hidden forever — the window is
  // created at width 372 (box content 340 after the 16px stage padding) with system fonts,
  // so the reflow height is already accurate.)
  //
  // Suppress the entrance animation during measurement so the scale(.85) start frame doesn't
  // skew the geometry; restore it immediately after so the pop still plays.
  box.style.animation = "none";
  const { width, height } = windowSizeForBox(box.getBoundingClientRect().height);
  // Anchor point handed to the backend: the center of the primary button (Approve, or the
  // OK/ask button on question/notification boxes), in CSS px from the window's top-left, so
  // the backend can drop it right under the cursor. Fall back to the box center.
  const primary = primaryButton(box);
  let anchorX = width / 2;
  let anchorY = height / 2;
  if (primary) {
    const r = primary.getBoundingClientRect();
    anchorX = r.left + r.width / 2;
    anchorY = r.top + r.height / 2;
  }
  box.style.animation = "";
  // The chime has already played by this point, so any failure below would leave the user
  // hearing an alert that never appears. If setSize fails (seen as a risk across display
  // sleep/resume cycles), still call box_ready — a mis-sized box beats an invisible one —
  // and box_ready itself must always be attempted.
  try {
    await getCurrentWindow().setSize(new LogicalSize(width, height));
  } catch {
    /* keep going: show at the window's current size */
  }
  await invoke("box_ready", { anchorX, anchorY });

  // The synchronous measure above can under-report height on a COLD WebView2 layout, which
  // intermittently clips tall boxes (e.g. the wrapped "Claude is waiting for you" notification).
  // Now that the window is shown (warm), re-measure next frame with the entrance animation
  // suppressed; if the content is actually taller, grow the window to fit. Only ever grows, so a
  // correctly-measured box never moves.
  requestAnimationFrame(() => {
    const prev = box.style.animation;
    box.style.animation = "none";
    const again = windowSizeForBox(box.getBoundingClientRect().height);
    box.style.animation = prev;
    if (again.height > height + 1) {
      getCurrentWindow().setSize(new LogicalSize(again.width, again.height));
    }
  });
}).then(() => {
  // Our listener is now registered, so the backend can hide the off-screen warm-up window.
  // The box window is shown off-screen at launch to initialize WebView2 — a window that
  // has never been shown does not run this JS, so the first box would otherwise be lost.
  invoke("warm_done");
});
