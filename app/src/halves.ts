// Which half of a bubble the mouse is on, and what its card shows for that.

/** `DockHalves` in `classify`: the first half is the one by the screen edge, or the left one. Or there are none: with
 *  `shift` the whole bubble is the first, and the second while Shift is held; with `both` it shows everything. */
export type Halves = "edge" | "left" | "shift" | "both";
export type Half = "first" | "second";
/** `HalfShows` in `classify`. */
export type Shows = "work" | "words" | "chat" | "all";
export const SHOWS_NAMES: Record<Shows, string> = { work: "To-do", words: "Messages", chat: "Chat", all: "Everything" };
type Edges = { flat: boolean; corner: boolean; right: boolean; bottom: boolean };

/** So near the middle, the half stays what it was. */
const MIDDLE_PX = 2;

export function halfAt(halves: Halves, { flat, corner, right, bottom }: Edges, bubble: DOMRect, x: number, y: number): Half | undefined {
  if (halves === "shift") return "first";
  const across = x - (bubble.x + bubble.width / 2);
  const down = y - (bubble.y + bubble.height / 2);
  // How far past the middle, away from the edge.
  const [inX, inY] = [right ? -across : across, bottom ? -down : down];
  const past = halves === "left" ? across : corner ? (inX + inY) / Math.SQRT2 : flat ? inY : inX;
  return Math.abs(past) < MIDDLE_PX ? undefined : past < 0 ? "first" : "second";
}

/** The two in the order they are in under the mouse. */
export const inOrder = (halves: Halves, { flat, right }: Edges): Half[] =>
  halves === "edge" && right && !flat ? ["second", "first"] : ["first", "second"];

/** Which halves the card shows. */
export const shown = (halves: Halves, half: Half, shift: boolean): Half[] =>
  halves === "shift" ? [shift ? "second" : "first"] : shift ? ["first", "second"] : [half];

/** What the card has on it. */
export function onCard(halves: Halves, shows: [Shows, Shows], half: Half, shift: boolean): { work: boolean; words: boolean; chat: boolean } {
  const all: Shows[] = halves === "both" ? ["all"] : shown(halves, half, shift).map((h) => shows[h === "first" ? 0 : 1]);
  return { work: all.some((s) => s === "work" || s === "all"), words: all.some((s) => s !== "work"), chat: all.includes("chat") };
}
