import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Icon } from "./dock-ui";

/** What the app found for each session. */
export const icons = new Map<string, Icon>();
const asked = new Set<string>();

/** Get the icons of `sessions` that aren't here yet; `changed` when some came in. */
export async function loadIcons(sessions: string[], changed: () => void): Promise<void> {
  const missing = sessions.filter((s) => !icons.has(s) && !asked.has(s));
  if (!missing.length) return;
  const found = await Promise.all(missing.map(async (session) => {
    asked.add(session);
    const icon = await invoke<Icon | null>("agent_icon", { session }).catch(() => null);
    asked.delete(session); // one without a folder yet is asked for again
    if (icon?.url) icon.crop = await crop(icon.url);
    if (icon) icons.set(session, icon);
    return icon;
  }));
  if (found.some((icon) => icon?.url || icon?.emoji)) changed();
}

const folderIcons = new Map<string, Icon>();
/** The icon of the project in `folder`, as far as it is here yet; `changed` when it came in. */
export function folderIcon(folder: string, changed: () => void): Icon | undefined {
  const known = folderIcons.get(folder);
  if (known) return known;
  folderIcons.set(folder, {}); // asked for
  invoke<Icon | null>("folder_icon", { folder }).then(async (icon) => {
    if (!icon?.url && !icon?.emoji) return;
    if (icon.url) icon.crop = await crop(icon.url);
    folderIcons.set(folder, icon);
    changed();
  }, () => {});
  return undefined;
}

/** The user chose another one. */
export function onIconChange(changed: () => void): void {
  listen("ma://icon", () => {
    icons.clear();
    folderIcons.clear();
    changed();
  });
}

/** How much of the picture's own width goes at each side besides its empty margin, so it fills a round shape. */
const ZOOM = 0.06;

/** The square around what is on the picture, without the empty room that icons tend to have around it. */
async function crop(url: string): Promise<string | undefined> {
  const SIZE = 64;
  const img = Object.assign(new Image(), { src: url });
  try {
    await img.decode();
  } catch {
    return undefined;
  }
  const canvas = Object.assign(document.createElement("canvas"), { width: SIZE, height: SIZE });
  const c = canvas.getContext("2d", { willReadFrequently: true })!;
  c.drawImage(img, 0, 0, SIZE, SIZE);
  return inset(c.getImageData(0, 0, SIZE, SIZE).data, SIZE, img.naturalWidth / img.naturalHeight || 1);
}

/** `crop` from the pixels of the picture, drawn as a square of `size`; `ratio` is how wide it really is. */
export function inset(pixels: ArrayLike<number>, size: number, ratio = 1): string | undefined {
  const SEEN = 24;
  let [left, top, right, bottom] = [size, size, 0, 0];
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      if (pixels[(y * size + x) * 4 + 3] < SEEN) continue;
      [left, right] = [Math.min(left, x), Math.max(right, x + 1)];
      [top, bottom] = [Math.min(top, y), Math.max(bottom, y + 1)];
    }
  }
  if (right <= left) return undefined;
  // As a square in the real picture, around the middle of what is there.
  const [wide, tall] = [((right - left) / size) * ratio, (bottom - top) / size];
  const side = Math.max(wide, tall) * (1 - 2 * ZOOM);
  const [x, y] = [((left + right) / 2 / size) * ratio - side / 2, (top + bottom) / 2 / size - side / 2];
  const percent = (part: number) => `${(part * 100).toFixed(1)}%`;
  return `inset(${percent(y)} ${percent(1 - (x + side) / ratio)} ${percent(1 - y - side)} ${percent(x / ratio)})`;
}
