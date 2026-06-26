/**
 * Transparent margin (px) around the box inside the window, so the drop shadow,
 * rotating-gradient glow, and entrance-overshoot frames are not clipped by the OS
 * window edge. MUST stay in sync with the `body` padding in theme.css and with the
 * box window's initial width in tauri.conf.json (width = BOX_WIDTH + 2*STAGE).
 */
export const STAGE = 16;

/** Fixed box content width (px). The box fills the window minus the stage padding. */
export const BOX_WIDTH = 340;

/** Window size (incl. the stage margin) for a box of the given measured content height. */
export function windowSizeForBox(boxHeight: number): { width: number; height: number } {
  return {
    width: BOX_WIDTH + 2 * STAGE,
    height: Math.ceil(boxHeight) + 2 * STAGE,
  };
}
