/** A chat of before: `Past` in `transcript`, and what `past_chats` adds. */
export type Past = {
  agent: "omp" | "antigravity" | "claude" | "codex" | "opencode";
  session: string;
  cwd: string;
  title: string;
  /** How it began. */
  first: string;
  /** When it was last used, in ms since 1970. */
  at: number;
  /** Its folder is still there. */
  exists: boolean;
  /** The folder of the project it was in, or null when that was only a temporary one. */
  project: string | null;
  /** It runs now. */
  open: boolean;
  /** Whose it is, if it is with an agent that stays: `pc`, or `crew:` and its id. */
  home?: string | null;
};

/** Where the words are in a chat: `search_chats`. */
export type Hit = { session: string; /** What was said around them. */ part: string; /** How that message begins. */ start: string };

const AGENTS = { omp: "OMP", antigravity: "Antigravity", claude: "Claude Code", codex: "Codex", opencode: "OpenCode" };
/** How many of a folder show until the user asks for the rest. */
const FEW = 6;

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

const wordsOf = (query: string) => query.toLowerCase().split(/\s+/).filter(Boolean);

/** The chats that are about every word of `query`, or in `hits`, by folder, the newest first. */
export function byFolder(all: Past[], query: string, hits?: ReadonlyMap<string, Hit>): [string, Past[]][] {
  const words = wordsOf(query);
  const folders = new Map<string, Past[]>();
  for (const past of all) {
    const text = `${past.title}\n${past.first}\n${past.cwd}`.toLowerCase();
    if (!hits?.has(past.session) && !words.every((word) => text.includes(word))) continue;
    const key = past.cwd.toLowerCase();
    folders.set(key, [...(folders.get(key) ?? []), past]);
  }
  return [...folders.values()].map((chats) => [chats[0].cwd, chats]);
}

/** `text` with every one of `words` marked. */
function marked(text: string, words: string[]): (Node | string)[] {
  if (!words.length) return [text];
  const any = new RegExp(`(${words.map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")})`, "gi");
  return text.split(any).map((part, i) => (i % 2 ? element("mark", "", part) : part));
}

/** Put the list in `target`. `unfolded`: the folders that show everything. */
export function renderPast(target: HTMLElement, all: Past[], query: string, unfolded: Set<string>, open: (past: Past, hit?: Hit) => void, hits?: ReadonlyMap<string, Hit>, now = Date.now()): void {
  const draw = () => renderPast(target, all, query, unfolded, open, hits, now);
  target.replaceChildren(...byFolder(all, query, hits).map(([folder, chats]) => {
    const shown = unfolded.has(folder) ? chats : chats.slice(0, FEW);
    const rows = shown.map((past) => {
      const row = element("button", "past", element("span", "past-title", titleOf(past)),
        element("span", "past-about", [day(past.at, now), AGENTS[past.agent], past.open ? "running" : ""].filter(Boolean).join(" · ")));
      row.title = past.first;
      row.classList.toggle("running", past.open);
      const hit = hits?.get(past.session);
      if (hit) row.append(element("span", "past-said", ...marked(hit.part, wordsOf(query))));
      row.addEventListener("click", () => open(past, hit));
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

