import "./theme.css";
import { renderBox, primaryButton, applySummary, fadeSummary, guardClicks, dragByBand, offerGuess, retarget, summaryEventMatches, type Draft, type Payload, type RetargetEvent, type SummaryEvent } from "./render";
import { playChime } from "./sound";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import { windowSizeForBox } from "./layout";
import { picturesLoaded, type MessageHandlers } from "./markdown";
import { readPicture } from "./picture";
import { overlap } from "./zoom";

const root = document.getElementById("app")!;

/** How long a box ignores clicks after appearing under the cursor. */
const CLICK_GUARD_MS = 400;
/** One second past the daemon's 15s generation timeout: no summary is coming any more. */
const SUMMARY_TIMEOUT_MS = 16_000;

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

listen<RetargetEvent>("ma://retarget", (e) => {
  if (!current || !retarget(current.box, current.payload, e.payload, messageHandlers(current.payload.id))) return;
  const { box } = current;
  showEndOfMessage(box);
  growToFit(box);
  clearTimeout(summaryTimer);
  summaryTimer = window.setTimeout(() => fadeSummary(box), SUMMARY_TIMEOUT_MS);
});

listen<{ id: number; text: string }>("ma://guess", (e) => {
  if (current?.payload.id === e.payload.id) offerGuess(current.box, e.payload.text);
});

/** The window size `box` needs. Unlike a bounding rect, offset sizes ignore the entrance scaling. */
function measure(box: HTMLElement) {
  return windowSizeForBox({ width: box.offsetWidth, height: box.offsetHeight });
}

/** Content outgrew the window: make it taller, upward, so the buttons stay under the cursor. */
function growToFit(box: HTMLElement) {
  const { height } = measure(box);
  if (height > window.innerHeight + 1) invoke("box_grow", { height });
}

/** A long message opens at its end: that is where the agent asks for something. */
function showEndOfMessage(box: HTMLElement) {
  const said = box.querySelector<HTMLElement>(".ma-message");
  if (said) said.scrollTop = said.scrollHeight;
}

// The unsent reply, and which alert it belongs to: an approval can take the box over for a moment.
let draft: Draft & { alert?: number } = { text: "", pictures: [] };

function messageHandlers(id: number): MessageHandlers {
  return {
    openLink: (url) => { invoke("open_link", { url }); },
    loadPicture: async (path) => URL.createObjectURL(new Blob([await invoke<ArrayBuffer>("load_picture", { id, path })])),
    viewPicture: (path, from) => {
      const { x, y, width, height } = from.getBoundingClientRect();
      const picture = { x, y, width, height };
      const said = from.closest(".ma-message")?.getBoundingClientRect(); // it may be scrolled half out of view
      invoke("view_picture", {
        id, path,
        opening: {
          picture,
          visible: said ? overlap(picture, said) : picture,
          accent: getComputedStyle(from).getPropertyValue("--cat"),
          still: "reduceMotion" in document.documentElement.dataset || matchMedia("(prefers-reduced-motion: reduce)").matches,
        },
      });
    },
    resized: () => { if (current?.payload.id === id) growToFit(current.box); },
  };
}

async function attach(file: File) {
  const { bytes, thumb } = await readPicture(file);
  return { path: await invoke<string>("save_picture", bytes), thumb };
}

// Dropping a file on the page must never open it in place of the box.
for (const event of ["dragover", "drop"]) document.addEventListener(event, (e) => e.preventDefault());

listen<Payload>("ma://show", async (e) => {
  const { id, alert } = e.payload;
  const setDraft = (unsent: Draft, active: boolean) => {
    draft = { alert, ...unsent };
    invoke("set_drafting", { id, drafting: active });
  };
  const unsent = e.payload.canReply && draft.alert === alert && (draft.text || draft.pictures.length) ? draft : undefined;
  if (unsent) setDraft(unsent, true);
  const box = renderBox(
    e.payload,
    (d) => invoke("submit_decision", { id, decision: d }),
    () => invoke("engage_alert"),
    (answers) => invoke("submit_answers", { id, answers }),
    () => invoke("toggle_media"),
    {
      send: (text, pictures) => invoke("submit_reply", { id, text, pictures }),
      draft: setDraft,
      initial: unsent,
      attach,
      ...messageHandlers(id),
    },
  );
  dragByBand(box, (x, y) => invoke("drag_box", { id, x, y }));
  const allowClicks = guardClicks(box);
  clearTimeout(summaryTimer);
  current = { box, payload: e.payload };
  if (e.payload.kind === "notification" && e.payload.summaryPending && !e.payload.aiSummary) {
    summaryTimer = window.setTimeout(() => fadeSummary(box), SUMMARY_TIMEOUT_MS);
  }
  applySettings({ theme: e.payload.theme || "default", textScale: e.payload.textScale, reduceMotion: e.payload.reduceMotion, themeFaithful: e.payload.themeFaithful });
  if (e.payload.playSound) playChime(e.payload.soundChime, e.payload.soundVolume);
  document.documentElement.style.setProperty("--ma-screen", `${screen.availHeight}px`);
  root.replaceChildren(box);
  // The pulsing glow repaints the box every frame, which makes scrolling stutter. Once you are
  // reading, it has done its job.
  box.addEventListener("wheel", () => box.classList.add("ma-calm"), { once: true, passive: true });
  // Pictures are files on this PC, so this is quick; a slow one makes the box grow later.
  const said = box.querySelector<HTMLElement>(".ma-message");
  const pictures = said && picturesLoaded(said);
  if (pictures) {
    await Promise.race([pictures, new Promise((done) => window.setTimeout(done, 300))]);
    if (current?.box !== box) return;
  }
  showEndOfMessage(box);
  // Size the window to the content, then show it. We measure synchronously:
  // reading offsetHeight forces a layout reflow, which works even when the window has
  // never been painted. (requestAnimationFrame does NOT fire on a cold/hidden WebView2
  // window, so depending on it left the very first box hidden forever. The box has a fixed
  // width in theme.css, so its height doesn't depend on the window's current size.)
  const { width, height } = measure(box);
  // Anchor point handed to the backend: the center of the primary button (Approve, or the
  // OK/ask button on question/notification boxes), in CSS px from the window's top-left, so
  // the backend can drop it right under the cursor. Fall back to the box center.
  box.style.animation = "none"; // or the entrance scaling would skew the button's position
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
  try {
    await invoke("box_ready", { id, anchorX, anchorY });
  } finally {
    window.setTimeout(allowClicks, CLICK_GUARD_MS);
  }

  // The synchronous measure above can under-report height on a COLD WebView2 layout, which
  // intermittently clips tall boxes (e.g. the wrapped "Claude is waiting for you" notification).
  // Now that the window is shown (warm), re-measure next frame; if the content is actually
  // taller, grow the window to fit. Only ever grows, so a correctly-measured box never moves.
  requestAnimationFrame(() => growToFit(box));
}).then(() => {
  // Our listener is now registered, so the backend can hide the off-screen warm-up window.
  // The box window is shown off-screen at launch to initialize WebView2 — a window that
  // has never been shown does not run this JS, so the first box would otherwise be lost.
  invoke("warm_done");
});
