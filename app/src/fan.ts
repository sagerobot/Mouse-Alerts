/** Where the bubbles go when the dock is in a corner: arcs around it. All in CSS px at text size 1. */
export type Spot = { x: number; y: number };

/** From the middle of one bubble to that of the next, along the arc. */
const PITCH = 56;
/** From the edge of the screen to the middle of a bubble next to it. */
const EDGE = 31;
/** The smallest arc leaves room for the handle and the two buttons in the corner. */
const SMALLEST = 110;
const LARGEST = 296;
const RING = 62;

/** The angle that an arc of radius `r` starts at, for its first bubble to stay on the screen. `more` is the room that each
 *  bubble needs for the name under it. */
const start = (r: number, more: number) => Math.asin((EDGE + more * .65) / r);
const holds = (r: number, more: number) => Math.floor((r * (Math.PI / 2 - 2 * start(r, more))) / (PITCH + more)) + 1;

/** How many fit, all arcs together. */
export function mostIn(more = 0): number {
  let all = 0;
  for (let r = LARGEST; r > SMALLEST; r -= RING + more) all += holds(r, more);
  return all;
}

/** The middles of `n` bubbles, as distances from the two edges of the corner; from the upright edge's far
 *  end to the other's. More than fit on one arc go on others inside it. */
export function fan(n: number, more = 0, largest = LARGEST): Spot[] {
  if (n <= 0) return [];
  let r = SMALLEST;
  while (holds(r, more) < n && r < largest) r += 2;
  const here = r <= SMALLEST ? n : Math.min(n, holds(r, more));
  const [from, to] = [start(r, more), Math.PI / 2 - start(r, more)];
  const arc = Array.from({ length: here }, (_, i) => {
    const angle = here === 1 ? Math.PI / 4 : from + ((to - from) * i) / (here - 1);
    return { x: r * Math.cos(angle), y: r * Math.sin(angle) };
  });
  return [...arc, ...fan(n - here, more, Math.max(SMALLEST, r - RING - more))];
}
