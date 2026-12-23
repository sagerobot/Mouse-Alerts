/** A chat of before: `Past` in `transcript`, and what `past_chats` adds. */
export type Past = {
  agent: "omp" | "claude";
  session: string;
  cwd: string;
  title: string;
  /** How it began. */
  first: string;
  /** When it was last used, in ms since 1970. */
  at: number;
  /** Its folder is still there. */
  exists: boolean;
  /** It runs now. */
  open: boolean;
  /** One with My PC. */
  pc?: boolean;
};

const AGENTS = { omp: "OMP", claude: "Claude Code" };
/** How many of a folder show until the user asks for the rest. */
const FEW = 6;
const MOST_FOLDERS = 12;

function element(tag: string, className: string, ...children: (Node | string)[]): HTMLElement {
  const e = document.createElement(tag);
  e.className = className;
  e.append(...children);
  return e;
}

export const folderName = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
export const titleOf = (past: Past) => past.title || past.first || "Untitled chat";

function day(at: number, now: number): string {
  const days = Math.round((new Date(now).setHours(0, 0, 0, 0) - new Date(at).setHours(0, 0, 0, 0)) / 86_400_000);
  if (days < 1) return new Date(at).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  if (days === 1) return "Yesterday";
  return days < 7 ? `${days} days ago` : new Date(at).toLocaleDateString([], { month: "short", day: "numeric" });
}

/** The chats with every word of `query` in them, by folder, the newest first. */
export function byFolder(all: Past[], query: string): [string, Past[]][] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const folders = new Map<string, Past[]>();
  for (const past of all) {
    const text = `${past.title}\n${past.first}\n${past.cwd}`.toLowerCase();
    if (!words.every((word) => text.includes(word))) continue;
    const key = past.cwd.toLowerCase();
    folders.set(key, [...(folders.get(key) ?? []), past]);
  }
  return [...folders.values()].map((chats) => [chats[0].cwd, chats]);
}

/** Put the list in `target`. `unfolded`: the folders that show everything. */
export function renderPast(target: HTMLElement, all: Past[], query: string, unfolded: Set<string>, open: (past: Past) => void, now = Date.now()): void {
  const draw = () => renderPast(target, all, query, unfolded, open, now);
  target.replaceChildren(...byFolder(all, query).map(([folder, chats]) => {
    const shown = unfolded.has(folder) ? chats : chats.slice(0, FEW);
    const rows = shown.map((past) => {
      const row = element("button", "past", element("span", "past-title", titleOf(past)),
        element("span", "past-about", [day(past.at, now), AGENTS[past.agent], past.open ? "running" : ""].filter(Boolean).join(" · ")));
      row.title = past.first;
      row.classList.toggle("running", past.open);
      row.addEventListener("click", () => open(past));
      return row;
    });
    const title = element("h2", "", folderName(folder));
    title.title = folder;
    const more = element("button", "earlier", `Show all ${chats.length}`);
    more.addEventListener("click", () => { unfolded.add(folder); draw(); });
    return element("section", "folder", title, ...rows, ...(shown.length < chats.length ? [more] : []));
  }));
  if (!target.childElementCount) target.append(element("p", "nothing", query ? "Nothing found." : "No chats yet."));
}

/** The folders the user had agents in, the latest first. */
export const recentFolders = (all: Past[]): string[] => byFolder(all.filter((p) => p.exists), "").map(([folder]) => folder).slice(0, MOST_FOLDERS);
