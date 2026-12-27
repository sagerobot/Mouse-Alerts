/** Frosted glass: Windows blurs what is behind parts of this page (`frost.rs`). Only for the Glass theme. */
import { invoke } from "@tauri-apps/api/core";

export type Pane = { x: number; y: number; width: number; height: number; radius: number };
type Fade = { shows: boolean; delay: number; ms: number };

/**
 * Where `box` is, with corners of `radii` (top left, top right, bottom right, bottom left). A pane has the same radius at
 * all four corners, so at a side with square ones it reaches past the end of the window.
 */
export function paneOf(box: Omit<Pane, "radius">, radii: number[], scale: number): Pane {
  const [topLeft, topRight, bottomRight, bottomLeft] = radii;
  const radius = Math.max(...radii);
  const left = topLeft || bottomLeft ? 0 : radius, right = topRight || bottomRight ? 0 : radius;
  const top = topLeft || topRight ? 0 : radius, bottom = bottomRight || bottomLeft ? 0 : radius;
  return {
    x: (box.x - left) * scale, y: (box.y - top) * scale,
    width: (box.width + left + right) * scale, height: (box.height + top + bottom) * scale, radius: radius * scale,
  };
}

function measure(part: HTMLElement): Pane {
  const style = getComputedStyle(part);
  const radii = [style.borderTopLeftRadius, style.borderTopRightRadius, style.borderBottomRightRadius, style.borderBottomLeftRadius];
  // Offsets, unlike a bounding rect, are those it has once it has moved into place.
  let [x, y] = [0, 0];
  for (let at: HTMLElement | null = part; at; at = at.offsetParent as HTMLElement | null) [x, y] = [x + at.offsetLeft, y + at.offsetTop];
  return paneOf({ x, y, width: part.offsetWidth, height: part.offsetHeight }, radii.map(parseFloat), devicePixelRatio);
}

/** `parts` says what is glass right now. */
export function frostBehind(parts: () => HTMLElement[]) {
  const root = document.documentElement;
  let isShown = false;
  let last = "";
  const resized = new ResizeObserver(() => { if (isShown) fit(); });
  const fit = (fade?: Fade) => {
    const isGlass = root.dataset.theme === "glass";
    const all = isGlass ? parts().filter((part) => part.offsetWidth > 0) : [];
    for (const part of all) resized.observe(part);
    const panes = all.map(measure);
    const now = JSON.stringify(panes);
    if (!fade && now === last || !panes.length && (last === "[]" || !last)) return;
    last = now;
    invoke<boolean>("frost", { panes, fade: fade ?? null })
      .then((is) => { if (last === now) root.toggleAttribute("data-frost", is); }, () => root.removeAttribute("data-frost"));
  };
  const isStill = () => root.hasAttribute("data-still") || root.dataset.reduceMotion === "1" || matchMedia("(prefers-reduced-motion: reduce)").matches;
  const changed = () => { if (isShown) fit({ shows: true, delay: 0, ms: 0 }); };
  new MutationObserver(changed).observe(root, { attributes: true, attributeFilter: ["data-theme"] });
  return {
    /** It comes in, `delay` ms from now: once what is on it has opened. */
    show(delay: number) {
      isShown = true;
      fit({ shows: true, delay: isStill() ? 0 : delay, ms: isStill() ? 0 : 160 });
    },
    hide() {
      if (isShown) fit({ shows: false, delay: 0, ms: isStill() ? 0 : 80 });
      isShown = false;
    },
    /** A part came or went. */
    fit() { if (isShown) fit(); },
  };
}
