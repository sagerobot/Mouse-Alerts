/**
 * Transparent margin (px) around the box inside the window, so the drop shadow,
 * rotating-gradient glow, and entrance-overshoot frames are not clipped by the OS
 * window edge. MUST stay in sync with the `body` padding in theme.css.
 */
export const STAGE = 40;

/** Window size (incl. the stage margin) for a box of the given measured size. */
export function windowSizeForBox(box: { width: number; height: number }): { width: number; height: number } {
  return {
    width: Math.ceil(box.width) + 2 * STAGE,
    height: Math.ceil(box.height) + 2 * STAGE,
  };
}
