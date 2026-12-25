import "./viewer.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { between, cover, fit, isNear, keepIn, overlap, zoomTo, type Rect } from "./zoom";

/** The picture pops out of the box: this page is a clear sheet over the whole monitor, and the
 *  picture grows on it from where it was clicked. */
type Opening = {
  /** The clicked picture on this sheet, and the part of it that was in view. */
  picture: Rect;
  visible: Rect;
  screen: { width: number; height: number };
  accent: string;
  still: boolean;
};

const MARGIN = 40;
/** Times its real size. */
const MAX_ZOOM = 8;
/** Movement settles by 63% in this many ms. */
const SETTLE_MS = 60;
const CLICK_SLOP = 4;

const frame = document.getElementById("frame")!;
const img = frame.querySelector("img")!;
const zoomLabel = document.getElementById("zoom")!;

let opening: Opening;
let isOpen = false;
// The picture, and the frame it shows through: where they are, and where they are heading.
let now = { picture: {} as Rect, frame: {} as Rect };
let goal = now;
let settled: (() => void) | undefined;
let moving = false;
let last = 0;

const room = (): Rect => ({
  x: MARGIN, y: MARGIN, width: opening.screen.width - 2 * MARGIN, height: opening.screen.height - 2 * MARGIN,
});
const realSize = () => ({ width: img.naturalWidth / devicePixelRatio, height: img.naturalHeight / devicePixelRatio });
const fitted = () => fit(realSize(), opening.visible, room());
const isRoomy = () => goal.picture.width > fitted().width + 1;

function draw(): void {
  const { picture } = now;
  const shown = overlap(picture, now.frame);
  frame.style.width = `${shown.width}px`;
  frame.style.height = `${shown.height}px`;
  frame.style.transform = `translate(${shown.x}px, ${shown.y}px)`;
  img.style.transform = `translate(${picture.x - shown.x}px, ${picture.y - shown.y}px) scale(${picture.width / img.naturalWidth})`;
}

function step(time: number): void {
  const part = opening.still ? 1 : 1 - Math.exp(-Math.min(time - last, 50) / SETTLE_MS);
  last = time;
  now = { picture: between(now.picture, goal.picture, part), frame: between(now.frame, goal.frame, part) };
  moving = !(isNear(now.picture, goal.picture) && isNear(now.frame, goal.frame));
  if (!moving) now = goal;
  draw();
  if (moving) requestAnimationFrame(step);
  else settled?.();
}

function moveTo(picture: Rect, through: Rect = room()): void {
  goal = { picture, frame: through };
  frame.classList.toggle("roomy", isOpen && isRoomy());
  if (moving) return;
  moving = true;
  last = performance.now();
  requestAnimationFrame(step);
}

let labelTimer: number | undefined;
function zoom(width: number, at: { x: number; y: number }): void {
  const real = realSize().width;
  const smallest = fitted();
  const wanted = Math.min(width, real * MAX_ZOOM);
  moveTo(wanted <= smallest.width ? smallest : zoomTo(goal.picture, wanted, at, room()));
  zoomLabel.textContent = `${Math.round((goal.picture.width / real) * 100)}%`;
  document.body.classList.add("zooming");
  clearTimeout(labelTimer);
  labelTimer = window.setTimeout(() => document.body.classList.remove("zooming"), 900);
}

async function open(): Promise<void> {
  const asked = await invoke<Opening | null>("viewer_opening");
  if (!asked) return; // the window was only made ready
  opening = asked;
  const bytes = await invoke<ArrayBuffer>("viewer_picture");
  const isDrawing = /^\s*</.test(new TextDecoder().decode(new Uint8Array(bytes, 0, Math.min(16, bytes.byteLength))));
  const url = URL.createObjectURL(new Blob([bytes], isDrawing ? { type: "image/svg+xml" } : {})); // others are known by their bytes
  img.src = url;
  await img.decode().finally(() => URL.revokeObjectURL(url));
  document.documentElement.style.setProperty("--accent", opening.accent);
  settled = undefined;
  now = { picture: cover(opening.picture, img.naturalWidth / img.naturalHeight), frame: opening.visible };
  draw();
  frame.hidden = false;
  await invoke("viewer_ready");
  isOpen = true;
  document.body.classList.add("open");
  moveTo(fitted());
}

/** Shrink back into the box. `refocus`: go back to it, rather than to what the user switched to. */
function close(refocus: boolean): void {
  if (!isOpen) return;
  isOpen = false;
  document.body.classList.remove("open", "zooming");
  settled = () => {
    settled = undefined;
    frame.hidden = true;
    img.removeAttribute("src");
    // Let the empty sheet reach the screen, or the next picture would open on a flash of this one.
    requestAnimationFrame(() => requestAnimationFrame(() => invoke("viewer_closed", { refocus })));
  };
  moveTo(cover(opening.picture, img.naturalWidth / img.naturalHeight), opening.visible);
}

window.addEventListener("wheel", (e) => {
  e.preventDefault();
  if (!isOpen) return;
  // A trackpad pinch arrives as small steps with ctrlKey set.
  zoom(goal.picture.width * Math.exp(-e.deltaY * (e.ctrlKey ? 0.01 : 0.002)), { x: e.clientX, y: e.clientY });
}, { passive: false });

frame.addEventListener("pointerdown", (e) => {
  if (e.button !== 0 || !isOpen || (e.target as Element).id === "close") return;
  frame.setPointerCapture(e.pointerId);
  const start = { x: e.clientX, y: e.clientY, picture: goal.picture };
  let dragged = false;
  const move = (m: PointerEvent) => {
    const [dx, dy] = [m.clientX - start.x, m.clientY - start.y];
    dragged ||= Math.hypot(dx, dy) > CLICK_SLOP;
    if (!dragged || !isOpen) return;
    frame.classList.add("dragging");
    moveTo(keepIn({ ...start.picture, x: start.picture.x + dx, y: start.picture.y + dy }, room()));
    now = goal; // under the finger, not catching up with it
  };
  const up = (u: PointerEvent) => {
    frame.removeEventListener("pointermove", move);
    frame.classList.remove("dragging");
    if (dragged || !isOpen || u.type !== "pointerup") return;
    const real = realSize().width;
    zoom(isRoomy() ? 0 : fitted().width < real - 1 ? real : real * 2, { x: u.clientX, y: u.clientY });
  };
  frame.addEventListener("pointermove", move);
  frame.addEventListener("pointerup", up, { once: true });
  frame.addEventListener("pointercancel", up, { once: true });
});

document.getElementById("dim")!.addEventListener("click", () => close(true));
document.getElementById("close")!.addEventListener("click", () => close(true));
window.addEventListener("keydown", (e) => { if (e.key === "Escape") close(true); });
window.addEventListener("blur", () => close(false));

const start = () => open().catch(() => invoke("viewer_closed", { refocus: true })); // no picture after all
listen("ma://picture", start).then(start);
