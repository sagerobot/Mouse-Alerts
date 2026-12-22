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

/** The size at which all of a picture fits in `room`. Never larger than it is. */
export function pictureSize(natural: { width: number; height: number }, room: { width: number; height: number }): { width: number; height: number } {
  const scale = Math.min(1, room.width / natural.width, room.height / natural.height);
  return { width: natural.width * scale, height: natural.height * scale };
}
