// The edge of the screen swells for each chat that has something for the user, while the bubbles are tucked away. Each is where
// its bubble comes out, has a color of its own, and breathes: the more it matters, the bigger and the more often. The mouse
// pulls at them like a magnet at ferrofluid, and what comes out furthest shows what waits there. Drawn by hand, and only while
// something moves.
import "./swell.css";
import type { Agent } from "./dock-ui";

/** 0 nothing; 1 it said something; 2 it finished; 3 it needs the user, or they left the box that said it finished; 4 they left
 *  the box in which it asks something. */
export type Level = 0 | 1 | 2 | 3 | 4;

export function levelOf(a: Agent): Level {
  if (a.resting) return 0;
  if (a.doing === "asking") return a.ignored ? 4 : 3;
  if (a.doing === "done" && !a.seen) return a.ignored ? 3 : 2;
  return a.unread ? 1 : 0;
}

/** How far each level sticks out and how much further with a breath, in px; how long that takes, and how often it does, in ms. */
const LEVELS = [
  { wide: 0, more: 0, takes: 0, every: 0 },
  { wide: 5, more: 1.5, takes: 3200, every: 10_000 },
  { wide: 7, more: 2.5, takes: 3000, every: 7000 },
  { wide: 9, more: 4, takes: 2400, every: 4500 },
  { wide: 11, more: 4, takes: 2200, every: 3400 },
];
/** Room for the ripple that goes out from the last level. */
const RIPPLE_PX = 1;
/** From the middle of a swell to where it ends. */
const HALF_PX = 55;
/** From one to the next in the sample, which has no bubbles. */
const APART_PX = 34;
/** The same for those of one stack, all of them together within `STACK_PX`. */
const LAYER_PX = 16;
const STACK_PX = 40;
/** The edge goes on this far past the bubbles, for the feet of the first and the last. */
export const ENDS_PX = 30;
/** In a corner they lie around it, on an arc with this radius. */
const ARC_PX = 34;
const ARC_HALF_PX = 24;
const ARC_LAYER_PX = 5;
const ARC_BASE_PX = 8;

/** How the user wants them: `Curves` in `classify`. */
export type Curves = { style: "still" | "calm" | "normal" | "lively"; shape: "soft" | "round" | "sharp"; size: number; pull: number };
/** How much further and faster they breathe, how soon a spring comes to rest, and the push that something new gives. */
const STYLES = {
  still: { more: 0, takes: 1, every: 1, damp: 30, rest: 26, push: 0 },
  calm: { more: .6, takes: 1.3, every: 1.6, damp: 28, rest: 24, push: 25 },
  normal: { more: 1, takes: 1, every: 1, damp: 20, rest: 15, push: 55 },
  lively: { more: 1.7, takes: .8, every: .55, damp: 11, rest: 8, push: 95 },
};
/** The foot of one, from its middle (0) to where it ends (1), and how broad the part is that the mouse pulls out. */
const SHAPES = {
  soft: { foot: (u: number) => (1 - u * u) ** 2, broad: 1 },
  round: { foot: (u: number) => (1 - u ** 4) ** 1.5, broad: 1.5 },
  sharp: { foot: (u: number) => (1 - u) ** 2 * (1 + .6 * u), broad: .6 },
};
let curves: Curves = { style: "normal", shape: "soft", size: 1, pull: 1 };
export function setCurves(to: Curves | undefined): void {
  if (to) curves = to;
}
const sized = (level: Level) => ({ wide: LEVELS[level].wide * curves.size, more: LEVELS[level].more * curves.size * STYLES[curves.style].more });
const timed = (level: Level) => ({ takes: LEVELS[level].takes * STYLES[curves.style].takes, every: LEVELS[level].every * STYLES[curves.style].every });

/** How wide the edge has to feel the mouse for these. */
export const roomFor = (agents: Agent[]): number => {
  const { wide, more } = sized(Math.max(0, ...agents.map(levelOf)) as Level);
  return wide && Math.ceil(wide + more + RIPPLE_PX);
};
/** How far the window reaches from the edge, for what the mouse pulls out. */
export const REACH_PX = 100;

export const HUES = [205, 330, 45, 155, 268, 12, 85, 182];
const KEPT = "tints";

/** A color for each chat, which it keeps for as long as it is open. No two have the same while there are enough; `taken` are
 *  those the user gave to others. */
export function tints(sessions: string[], known: Record<string, number>, taken: number[] = []): Record<string, number> {
  const out = Object.fromEntries(sessions.filter((s) => s in known).map((s) => [s, known[s]]));
  for (const s of sessions) {
    if (s in out) continue;
    const used = [...Object.values(out), ...taken];
    const times = (hue: number) => used.filter((u) => u === hue).length;
    out[s] = HUES.reduce((best, hue) => (times(hue) < times(best) ? hue : best));
  }
  return out;
}

let colors: Record<string, number> | undefined;
function colorsOf(agents: Agent[]): Record<string, number> {
  const own = agents.filter((a) => a.tint != null);
  const others = agents.filter((a) => a.tint == null).map((a) => a.session);
  if (others.length) {
    const before = colors ?? JSON.parse(localStorage.getItem(KEPT) ?? "{}") as Record<string, number>;
    colors = tints(others, before, own.map((a) => a.tint!));
    if (JSON.stringify(colors) !== JSON.stringify(before)) localStorage.setItem(KEPT, JSON.stringify(colors));
  }
  return { ...(others.length && colors), ...Object.fromEntries(own.map((a) => [a.session, a.tint!])) };
}

export type Swell = { session: string; level: Level; asks: boolean; unread: number; at: number; wide: number };

/** Where each goes along the edge, from its middle: where its bubble is, by `spots`. Those of one stack lie side by side there. */
export function layOut(agents: Agent[], spots: Map<string, number>, isCorner: boolean): Swell[] {
  const waiting = agents.filter(levelOf);
  return waiting.map((a) => {
    const spot = spots.get(a.session) ?? 0;
    const same = waiting.filter((b) => (spots.get(b.session) ?? 0) === spot);
    const apart = Math.min(isCorner ? ARC_LAYER_PX : LAYER_PX, STACK_PX / Math.max(1, same.length - 1));
    const level = levelOf(a);
    return { session: a.session, level, asks: a.doing === "asking", unread: a.unread, at: spot + (same.indexOf(a) - (same.length - 1) / 2) * apart, wide: sized(level).wide };
  });
}

/** The mouse pulls from this far, in px from the edge. */
const PULL_FROM_PX = 170;
/** From here on it pulls as hard as it can. */
const PULL_FULL_PX = 45;
const PULL_PX = 64;
/** The beam ends this many swells away: one is pulled, and those beside it a little. */
const BEAM = 1.5;
/** What counts as the way to the next one, however near or far that is. */
const [NEXT_PX, ARC_NEXT_PX] = [[20, 44], [8, 14]];

/** How far the mouse pulls each of those `at` out, when it is at `along` and `out` from the edge. */
export function pulls(at: number[], along: number, out: number, isCorner: boolean): number[] {
  const [least, most] = isCorner ? ARC_NEXT_PX : NEXT_PX;
  const apart = (i: number) => Math.max(least, Math.min(most, at[i] - (at[i - 1] ?? -Infinity), (at[i + 1] ?? Infinity) - at[i]));
  const near = Math.min(1, Math.max(0, (PULL_FROM_PX - out) / (PULL_FROM_PX - PULL_FULL_PX)));
  return at.map((a, i) => PULL_PX * curves.pull * near * near * (3 - 2 * near) * Math.max(0, 1 - ((along - a) / apart(i) / BEAM) ** 2) ** 3);
}

// ---- drawing them ----

export const swells = Object.assign(document.createElement("canvas"), { className: "swells" });

type Edge = { isCorner: boolean; isFlat: boolean; isRight: boolean; isLow: boolean; length: number;
  /** In the settings, where no bubbles come out over them. */
  isSample?: boolean };
type Fluid = Swell & {
  hue: number;
  /** How far the mouse pulls it, how far it has come and how fast; and how far its tip leans to one side. */
  target: number; pull: number; speed: number; tip: number;
  /** Where it belongs along the edge. */
  home: number;
  /** How far it sticks out by now, and how fast that changes. */
  size: number; growth: number; isLeaving: boolean;
  breath: number; next: number;
};

let edge: Edge = { isCorner: false, isFlat: false, isRight: false, isLow: false, length: 0 };
const fluids = new Map<string, Fluid>();
let mouse: [number, number] | null = null;

const width = () => (edge.isFlat ? edge.length : REACH_PX);
const height = () => (edge.isFlat || edge.isCorner ? REACH_PX : edge.length);

/** From along the edge and out of it, to a spot on the canvas. */
function spot(along: number, out: number): [number, number] {
  if (edge.isCorner) {
    const [angle, r] = [Math.PI / 4 + along / ARC_PX, ARC_BASE_PX + out];
    const [x, y] = [r * Math.cos(angle), r * Math.sin(angle)];
    return [edge.isRight ? REACH_PX - x : x, edge.isLow ? REACH_PX - y : y];
  }
  const [middle, across] = [edge.length / 2 + along, edge.isLow || edge.isRight ? REACH_PX - out : out];
  return edge.isFlat ? [middle, across] : [across, middle];
}

/** And back. */
function place([x, y]: [number, number]): [number, number] {
  if (edge.isCorner) {
    const [cx, cy] = [Math.max(0, edge.isRight ? REACH_PX - x : x), Math.max(0, edge.isLow ? REACH_PX - y : y)];
    return [(Math.atan2(cy, cx) - Math.PI / 4) * ARC_PX, Math.hypot(cx, cy) - ARC_BASE_PX];
  }
  const [along, across] = edge.isFlat ? [x, y] : [y, x];
  return [along - edge.length / 2, edge.isLow || edge.isRight ? REACH_PX - across : across];
}

/** How far out the fluid is `along` from the middle of the edge. The pulled part is a peak with a wide foot. */
function surface(f: Fluid, along: number, wide: number, stretch: number): number {
  const half = (edge.isCorner ? ARC_HALF_PX : HALF_PX) * stretch;
  const u = Math.min(1, Math.abs(along - f.at) / half);
  const { foot, broad } = SHAPES[curves.shape];
  const peak = 1 + ((along - f.at - f.tip) / (edge.isCorner ? 12 : 21) / broad) ** 2;
  return Math.min(REACH_PX - 2, wide * foot(u) + f.pull * (1 - u * u) * peak ** -1.5);
}

function shape(f: Fluid, wide: number, stretch = 1): Path2D {
  const path = new Path2D();
  const half = (edge.isCorner ? ARC_HALF_PX : HALF_PX) * stretch;
  path.moveTo(...spot(f.at - half, -ARC_BASE_PX));
  for (let along = -half; along <= half; along += 2) path.lineTo(...spot(f.at + along, surface(f, f.at + along, wide, stretch)));
  path.lineTo(...spot(f.at + half, -ARC_BASE_PX));
  path.closePath();
  return path;
}

/** Pulled out this far, one shows what waits in it, and a click opens it. */
const opensAt = () => Math.max(12, Math.min(28, PULL_PX * curves.pull * .44));
const furthest = () => [...fluids.values()].filter((f) => !f.isLeaving && f.pull > opensAt()).sort((a, b) => b.pull - a.pull).at(0);

/** The chat that is pulled out now. */
export const pulledOut = () => (isOut() ? undefined : furthest()?.session);

export type Area = { x: number; y: number; width: number; height: number };
const CELL_PX = 6;
/** Where in the window that one is, a row at a time. */
function grip(): Area[] {
  const f = furthest();
  if (!f || isOut()) return [];
  const box = swells.getBoundingClientRect();
  const rows: Area[] = [];
  for (let y = 0; y < height(); y += CELL_PX) {
    let row: Area | undefined;
    for (let x = 0; x < width(); x += CELL_PX) {
      const [along, out] = place([x + CELL_PX / 2, y + CELL_PX / 2]);
      if (out >= surface(f, along, f.size, 1)) row = undefined;
      else if (row) row.width += CELL_PX;
      else rows.push(row = { x: box.x + x, y: box.y + y, width: CELL_PX, height: CELL_PX });
    }
  }
  return rows;
}

const INK = "#11131a";
/** What waits in the one that is pulled out: whether it needs the user or is finished, and how many messages are new. */
function label(pen: CanvasRenderingContext2D, f: Fluid): void {
  const shows = Math.min(1, Math.max(0, (f.pull - opensAt()) / 12));
  if (!shows) return;
  const parts = [f.level > 1 ? (f.asks ? "!" : "✓") : "", f.unread ? (f.unread > 99 ? "99+" : String(f.unread)) : ""].filter(Boolean);
  pen.globalAlpha = shows;
  pen.textAlign = "center";
  pen.textBaseline = "middle";
  parts.forEach((text, i) => {
    const [x, y] = spot(f.at + f.tip, (f.pull + f.wide) * (parts.length > 1 ? .26 + i * .36 : .42));
    const isMark = i === 0 && f.level > 1;
    if (isMark) {
      pen.fillStyle = INK;
      pen.beginPath();
      pen.arc(x, y, 7.5, 0, 2 * Math.PI);
      pen.fill();
    }
    pen.fillStyle = isMark ? `hsl(${f.hue} 90% 74%)` : INK;
    pen.font = `700 ${isMark ? 11 : 13}px "Segoe UI", sans-serif`;
    pen.fillText(text, x, y + .5);
  });
}

function draw(now: number): void {
  const pen = swells.getContext("2d");
  if (!pen) return;
  const scale = window.devicePixelRatio;
  const [w, h] = [Math.round(width() * scale), Math.round(height() * scale)];
  if (swells.width !== w || swells.height !== h) {
    [swells.width, swells.height] = [w, h];
    Object.assign(swells.style, { width: `${width()}px`, height: `${height()}px` });
  }
  pen.setTransform(scale, 0, 0, scale, 0, 0);
  pen.clearRect(0, 0, width(), height());
  // The narrow lie over the wide, and what the mouse pulls out over all.
  const all = [...fluids.values()].sort((a, b) => a.pull - b.pull || b.wide - a.wide);
  for (const f of all) {
    const { more } = sized(f.level);
    const t = f.breath && Math.min(1, (now - f.breath) / timed(f.level).takes);
    const size = Math.max(0, f.size);
    if (size < .1 && f.pull < .1) continue;
    const wide = size + more * Math.min(1, size / f.wide) * Math.sin(Math.PI * t) ** 2;
    pen.fillStyle = `hsl(${f.hue} 85% 66%)`;
    if (f.level === 4 && t > .25) {
      const gone = (t - .25) / .75;
      pen.globalAlpha = .5 * (1 - gone);
      pen.fill(shape(f, size + (more + RIPPLE_PX) * gone, 1 + .4 * gone));
    }
    pen.globalAlpha = f.session === talking || isOut() ? 1 : .88; // of one piece with the bubble that comes out of it
    pen.fill(shape(f, wide));
  }
  const out = all.at(-1);
  if (out) label(pen, out);
}

// ---- moving them ----

/** Springs that go a little too far, as a fluid would: to the mouse, and to the size it should have. */
const STIFF = 280;
const GROW_STIFF = 160;
/** What is new shows by itself first, and breathes after this. */
const GROW_MS = 600;
/** Between frames, while they only breathe: that is slow, and goes on all day. */
const BREATH_FRAME_MS = 60;

const isStill = () => !!document.querySelector("[data-still]");
const isBreathing = () => curves.style !== "still" && !isStill();
/** The bubbles are there instead. */
const isOut = () => !edge.isSample && document.body.matches(".out");

/** The chat that talks beside its bubble: that came out of its swell, which is gone meanwhile. */
let talking: string | undefined;
export function talks(session: string | undefined): void {
  if (talking === (talking = session)) return;
  if (fluids.size) wake();
}

/** Where a drop with this radius is hidden in the furthest swell of these chats, in the window: as that is now, or (`rests`) as it
 *  will be once it has come to rest. */
export function tipOf(sessions: string[], radius: number, rests: boolean): [number, number] | undefined {
  const far = (f: Fluid) => (rests ? f.wide : f.size + f.pull);
  const f = sessions.map((s) => fluids.get(s)).filter((f) => f && !f.isLeaving).sort((a, b) => far(b!) - far(a!))[0];
  if (!f) return undefined;
  const [box, [x, y]] = [swells.getBoundingClientRect(), spot(rests ? f.home : f.at + f.tip, Math.min(far(f) - radius, far(f) * .6))]; // a long tip is narrow
  return [box.x + x, box.y + y];
}

/** Take each to where it should be `secs` later. False once nothing moves. */
function move(secs: number): boolean {
  const { damp, rest } = STYLES[curves.style];
  const [still, all] = [isStill(), [...fluids.values()].filter((f) => !f.isLeaving).sort((a, b) => a.at - b.at)];
  const at = mouse && !isOut() ? place(mouse) : undefined;
  const pulled = at && pulls(all.map((f) => f.at), at[0], at[1], edge.isCorner);
  all.forEach((f, i) => { f.target = pulled?.[i] ?? 0; });
  let moves = false;
  for (const f of fluids.values()) {
    if (f.isLeaving) f.target = 0;
    const lean = at && f.target ? Math.max(-1, Math.min(1, (at[0] - f.at) / 30)) * (edge.isCorner ? 6 : 16) : f.tip;
    const size = f.isLeaving || f.session === talking || isOut() ? 0 : f.wide;
    if (still) [f.pull, f.speed, f.tip, f.size, f.growth, f.at] = [f.target, 0, lean, size, 0, f.home];
    else {
      f.speed += (STIFF * (f.target - f.pull) - damp * f.speed) * secs;
      f.pull = Math.max(0, f.pull + f.speed * secs);
      f.tip += (lean - f.tip) * Math.min(1, 14 * secs);
      f.growth += (GROW_STIFF * (size - f.size) - (size ? rest : 25) * f.growth) * secs;
      f.size += f.growth * secs;
      f.at += (f.home - f.at) * Math.min(1, 9 * secs);
      if (Math.abs(size - f.size) < .05 && Math.abs(f.growth) < .5) [f.size, f.growth] = [size, 0];
      else moves = true;
      if (Math.abs(f.home - f.at) < .1) f.at = f.home;
      else moves = true;
      if (Math.abs(f.target - f.pull) < .1 && Math.abs(f.speed) < 1) [f.pull, f.speed] = [f.target, 0];
      else moves = true;
      if (Math.abs(lean - f.tip) > .2) moves = true;
    }
    if (f.isLeaving && !f.size && !f.pull) fluids.delete(f.session);
  }
  return moves;
}

const GRIP_MS = 80;
let gripped = 0;
let tellGrip: (areas: Area[]) => void = () => {};
/** `tell` gets where the pulled out one is, as it changes. */
export function onGrip(tell: (areas: Area[]) => void): void {
  tellGrip = tell;
}

let last = 0;
let frame = 0;
let later: number | undefined;

function step(): void {
  frame = 0;
  later = undefined;
  if (isPaused) return;
  const now = performance.now();
  // Not more than it takes to look smooth, on a screen that draws 240 times a second.
  if (now - last < 12) return wake();
  const moves = move(Math.min(.03, (now - last) / 1000));
  last = now;
  let breathes = false;
  let next = Infinity;
  for (const f of fluids.values()) {
    const { takes, every } = timed(f.level);
    if (f.breath && now - f.breath >= takes) f.breath = 0;
    if (!f.breath && now >= f.next && isBreathing() && !isOut() && !document.hidden) f.breath = now;
    // On a shared beat, or many of them together would never rest.
    if (now >= f.next) f.next = (Math.floor(now / every) + 1) * every;
    breathes ||= !!f.breath;
    next = Math.min(next, f.next);
  }
  draw(now);
  if (!moves || now - gripped > GRIP_MS) {
    gripped = now;
    tellGrip(grip());
  }
  if (moves) wake();
  else if (breathes) later = window.setTimeout(step, BREATH_FRAME_MS);
  else if (fluids.size && isBreathing()) later = window.setTimeout(step, next - now + 1);
}

/** Go on moving them: also for when the bubbles come out or go back. */
export function wake(): void {
  if (isPaused) return;
  window.clearTimeout(later);
  later = undefined;
  frame ||= requestAnimationFrame(step);
}

let isPaused = false;
/** The window is out of sight, or back. */
export function pause(on: boolean): void {
  isPaused = on;
  window.clearTimeout(later);
  if (!on && fluids.size) wake();
}

/** The mouse is at this spot of the window, or no longer near. */
export function feel(at: [number, number] | null): void {
  const box = swells.getBoundingClientRect();
  mouse = at && [at[0] - box.x, at[1] - box.y];
  if (fluids.size) wake();
}

/** Where the bubble of each chat is along the edge. */
function spotsOf(agents: Agent[], dock: HTMLElement): Map<string, number> {
  if (edge.isSample) return new Map(agents.map((a, i) => [a.session, (i - (agents.length - 1) / 2) * APART_PX]));
  return new Map([...dock.querySelectorAll<HTMLElement>(".stack")].flatMap((stack) => {
    const [x, y] = ["--x", "--y"].map((from) => parseFloat(stack.style.getPropertyValue(from)));
    const along = edge.isCorner ? (Math.atan2(y, x) - Math.PI / 4) * ARC_PX
      : edge.isFlat ? stack.offsetLeft + (stack.offsetWidth - dock.offsetWidth) / 2 : stack.offsetTop + (stack.offsetHeight - dock.offsetHeight) / 2;
    return [...stack.querySelectorAll<HTMLElement>(".agent")].map((bubble): [string, number] => [bubble.dataset.session!, along]);
  }));
}

/** Show who waits, and mark their bubbles in `dock` with the same color. */
export function showSwells(agents: Agent[], dock: HTMLElement, where: Edge): void {
  const hues = colorsOf(agents);
  edge = where;
  const now = layOut(agents, spotsOf(agents, dock), where.isCorner);
  for (const f of fluids.values()) f.isLeaving = !now.some((s) => s.session === f.session);
  for (const s of now) {
    const known = fluids.get(s.session);
    const isNews = known?.level !== s.level;
    const isMore = known && (s.level > known.level || s.unread > known.unread);
    fluids.set(s.session, {
      target: 0, pull: 0, speed: 0, tip: 0, size: 0, breath: 0, next: 0, ...known, ...s, hue: hues[s.session], isLeaving: false,
      home: s.at, at: known?.at ?? s.at, growth: (known?.growth ?? 0) + (isMore && !isOut() ? STYLES[curves.style].push * curves.size : 0),
      ...(isNews && { breath: 0, next: performance.now() + GROW_MS }),
    });
  }
  for (const bubble of dock.querySelectorAll<HTMLElement>(".agent")) {
    const agent = agents.find((a) => a.session === bubble.dataset.session);
    bubble.classList.toggle("waits", !!agent && levelOf(agent) > 0);
    bubble.style.setProperty("--tint-hue", String(hues[bubble.dataset.session!]));
  }
  for (const stack of dock.querySelectorAll(".stack")) stack.classList.toggle("swelled", !!stack.querySelector(".waits"));
  wake();
}
