// What the user wrote and didn't send, by session. It is in the browser's storage, which the dock and the chat share,
// so it is still there after a restart.
import type { Picture } from "./picture";

export type Draft = { text: string; pictures: Picture[] };

const KEY = "draft ";
/** The app deletes pictures after 7 days. Their names begin with when they were saved. */
const PICTURE_MS = 6.5 * 86_400_000;
const KEEP_MS = 60 * 86_400_000;

type Kept = Draft & { at: number };
const isThere = (p: Picture) => Date.now() - Number(p.path.match(/(\d+)-\d+\.\w+$/)?.[1] ?? 0) < PICTURE_MS;

export function get(session: string): Draft {
  const kept: Kept | null = JSON.parse(localStorage.getItem(KEY + session) ?? "null");
  return { text: kept?.text ?? "", pictures: (kept?.pictures ?? []).filter(isThere) };
}

export function set(session: string, { text, pictures }: Draft): void {
  if (!text.trim() && !pictures.length) return remove(session);
  const kept = (what: Picture[]) => JSON.stringify({ text, pictures: what, at: Date.now() } satisfies Kept);
  try {
    localStorage.setItem(KEY + session, kept(pictures));
  } catch {
    localStorage.setItem(KEY + session, kept([])); // no room for so many
  }
}

export function remove(session: string): void {
  localStorage.removeItem(KEY + session);
}

/** The sessions that have one. Forgets those nobody came back to. */
export function all(): string[] {
  const keys = Object.keys(localStorage).filter((key) => key.startsWith(KEY));
  const isOld = (key: string) => Date.now() - (JSON.parse(localStorage.getItem(key)!) as Kept).at > KEEP_MS;
  for (const key of keys.filter(isOld)) localStorage.removeItem(key);
  return keys.filter((key) => localStorage.getItem(key)).map((key) => key.slice(KEY.length));
}

/** Another window changed the one of `session`. */
export function onChange(changed: (session: string) => void): void {
  window.addEventListener("storage", (e) => { if (e.key?.startsWith(KEY)) changed(e.key.slice(KEY.length)); });
}
