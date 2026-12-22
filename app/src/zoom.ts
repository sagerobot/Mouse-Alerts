/** Where things are while a picture is popped out of the box. All in CSS px on the overlay. */
export type Rect = { x: number; y: number; width: number; height: number };
type Point = { x: number; y: number };

/** How a picture pops out, for `view_picture`: from the element that shows it, which may be scrolled half out of `scroller`. */
export function popFrom(from: Element, scroller: Element | null) {
  const { x, y, width, height } = from.getBoundingClientRect();
  const picture = { x, y, width, height };
  const root = document.documentElement.dataset;
  return {
    picture,
    visible: scroller ? overlap(picture, scroller.getBoundingClientRect()) : picture,
    accent: getComputedStyle(from).getPropertyValue("--cat"),
    still: "still" in root || "reduceMotion" in root || matchMedia("(prefers-reduced-motion: reduce)").matches,
  };
}

/** The smallest rect of shape `ratio` (width / height) that covers `area`, centered on it. */
export function cover(area: Rect, ratio: number): Rect {
  const width = Math.max(area.width, area.height * ratio);
  const height = width / ratio;
  return { x: area.x + (area.width - width) / 2, y: area.y + (area.height - height) / 2, width, height };
}

/** Along one axis: inside the room when it fits there, else leaving no gap at either end. */
function slide(at: number, size: number, start: number, room: number): number {
  const end = start + room - size;
  return Math.min(Math.max(at, Math.min(start, end)), Math.max(start, end));
}

export function keepIn(rect: Rect, room: Rect): Rect {
  return { ...rect, x: slide(rect.x, rect.width, room.x, room.width), y: slide(rect.y, rect.height, room.y, room.height) };
}

/** All of a picture, no larger than it is, as near as possible to where it popped out. */
export function fit(natural: { width: number; height: number }, from: Rect, room: Rect): Rect {
  const scale = Math.min(1, room.width / natural.width, room.height / natural.height);
  const [width, height] = [natural.width * scale, natural.height * scale];
  return keepIn({ x: from.x + (from.width - width) / 2, y: from.y + (from.height - height) / 2, width, height }, room);
}

/** Make `rect` `width` wide, keeping what is at `point` there as far as `room` allows. */
export function zoomTo(rect: Rect, width: number, point: Point, room: Rect): Rect {
  const by = width / rect.width;
  return keepIn({
    x: point.x - (point.x - rect.x) * by,
    y: point.y - (point.y - rect.y) * by,
    width,
    height: rect.height * by,
  }, room);
}

/** The part of `a` inside `b`. */
export function overlap(a: Rect, b: Rect): Rect {
  const [x, y] = [Math.max(a.x, b.x), Math.max(a.y, b.y)];
  return {
    x, y,
    width: Math.max(0, Math.min(a.x + a.width, b.x + b.width) - x),
    height: Math.max(0, Math.min(a.y + a.height, b.y + b.height) - y),
  };
}

/** Part of the way from `a` to `b`. */
export function between(a: Rect, b: Rect, part: number): Rect {
  const mix = (from: number, to: number) => from + (to - from) * part;
  return { x: mix(a.x, b.x), y: mix(a.y, b.y), width: mix(a.width, b.width), height: mix(a.height, b.height) };
}

export function isNear(a: Rect, b: Rect): boolean {
  return Math.abs(a.x - b.x) + Math.abs(a.y - b.y) + Math.abs(a.width - b.width) + Math.abs(a.height - b.height) < 0.6;
}
