// Which half of a bubble the mouse is on, and what its card shows for that.

/** `DockHalves` in `classify`: the to-do list on the half by the screen edge, on the left one, or no halves. */
export type Halves = "edge" | "left" | "both";
export type Half = "work" | "words";
type Edges = { flat: boolean; corner: boolean; right: boolean; bottom: boolean };

/** So near the middle, the half stays what it was. */
const MIDDLE_PX = 2;

export function halfAt(halves: Halves, { flat, corner, right, bottom }: Edges, bubble: DOMRect, x: number, y: number): Half | undefined {
  const across = x - (bubble.x + bubble.width / 2);
  const down = y - (bubble.y + bubble.height / 2);
  // How far past the middle, away from the edge.
  const [inX, inY] = [right ? -across : across, bottom ? -down : down];
  const past = halves === "left" ? across : corner ? (inX + inY) / Math.SQRT2 : flat ? inY : inX;
  return Math.abs(past) < MIDDLE_PX ? undefined : past < 0 ? "work" : "words";
}

/** The two in the order they are in under the mouse. */
export const inOrder = (halves: Halves, { flat, right }: Edges): Half[] =>
  halves === "edge" && right && !flat ? ["words", "work"] : ["work", "words"];
