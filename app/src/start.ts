// Starting an agent, a step at a time: the folder, the program, and what the agent is.
// Names and briefs are the user's own, and go in as text.
import { invoke } from "@tauri-apps/api/core";
import "./start.css";
import { hue, type Icon } from "./dock-ui";
import { folderName } from "./home";

type Program = "omp" | "claude" | "codex";
/** `Role` in `roles.rs`. */
type Role = { id: string; name: string; icon: string; about: string; brief: string; only: "" | Program };
type Choices = { programs: Record<Program, "ready" | "setup" | "missing">; ours: Role[]; own: Role[]; error: string | null };

const PROGRAMS: Record<Program, { name: string; about: string; hue: number; mark: string }> = {
  omp: { name: "OMP", about: "Runs in the background. You chat with it right here.", hue: 265, mark: `<path d="M5 8h14M9.2 8v9M15 8v6.5c0 1.8.8 2.5 2.3 2.5"/>` },
  claude: { name: "Claude Code", about: "Opens in a terminal, and gets its bubble here.", hue: 16, mark: `<path d="M12 4v16M4 12h16M6.4 6.400l11.2 11.200M17.6 6.400L6.4 17.6"/>` },
  codex: { name: "Codex", about: "Opens in a terminal. It has no bubble yet.", hue: 170, mark: `<path d="M12 3.500l7.4 4.300v8.400L12 20.500l-7.4-4.300V7.800z"/><path d="M9 10l2.2 2L9 14M12.8 14.200h2.7"/>` },
};
const ICONS = ["🎨", "🧪", "📝", "🚀", "🎮", "🧹", "🔬", "📊", "🌐", "🎬", "🎵", "🧱", "🛡️", "💡", "🤖", "🦊"];
const FOLDER = `<path d="M3.5 7.500a2 2 0 0 1 2-2h4l2 2.500h7a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>`;
const PLUS = `<path d="M12 5v14M5 12h14"/>`;
const LAST = "last-program";

function element(tag: string, className: string, ...children: (Node | string)[]): HTMLElement {
  const e = document.createElement(tag);
  e.className = className;
  e.append(...children);
  return e;
}

/** `shape` is one of ours above. */
function drawn(shape: string, color?: number): HTMLElement {
  const e = element("span", "start-icon");
  if (color !== undefined) e.style.setProperty("--hue", String(color));
  e.classList.toggle("colored", color !== undefined);
  e.innerHTML = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${shape}</svg>`;
  return e;
}

function emoji(text: string): HTMLElement {
  const e = element("span", "start-icon colored emoji", text);
  e.style.setProperty("--hue", String(hue(text)));
  return e;
}

function folderFace(folder: string, icon: Icon | undefined): HTMLElement {
  if (icon?.emoji) return emoji(icon.emoji);
  if (icon?.url) {
    const img = Object.assign(document.createElement("img"), { src: icon.url, alt: "", draggable: false });
    if (icon.crop) img.style.setProperty("object-view-box", icon.crop);
    return element("span", "start-icon picture", img);
  }
  const e = drawn(FOLDER, hue(folderName(folder)));
  e.classList.add("folder-icon");
  return e;
}

function card(icon: HTMLElement, name: string, about: string, click: () => void): HTMLButtonElement {
  const button = element("button", "start-card", icon, element("span", "start-text", element("b", "", name), element("small", "", about))) as HTMLButtonElement;
  button.type = "button";
  button.addEventListener("click", click);
  return button;
}

type Host = {
  /** The latest folder first. */
  folders(): string[];
  icon(folder: string): Icon | undefined;
  choose(): Promise<string | null>;
  start(folder: string, program: Program, role: Role | undefined): void;
  note(text: string, failed?: boolean): void;
};

export class Starter {
  private folder = "";
  private program?: Program;
  private choices?: Choices;
  private editing?: Role;

  constructor(private target: HTMLElement, private host: Host) {}

  /** From the first step. */
  async begin(): Promise<void> {
    this.folder = "";
    this.program = this.editing = undefined;
    this.draw();
    await this.load();
  }

  private async load(): Promise<void> {
    this.choices = await invoke<Choices>("start_choices").catch(() => this.choices);
    if (this.choices?.error) this.host.note(this.choices.error, true);
    this.draw();
  }

  draw(): void {
    if (this.editing) return; // or it would lose what is being typed
    const [title, cards] = !this.folder ? ["Where should it work?", this.drawFolders()]
      : !this.program ? ["Which program should run it?", this.drawPrograms()]
      : ["How do you want to start?", this.drawRoles(this.program)];
    this.show(title, cards);
  }

  private show(title: string, body: HTMLElement): void {
    const step = !this.folder ? 0 : !this.program ? 1 : 2;
    if (this.target.dataset.step !== String(step)) this.target.scrollTop = 0;
    this.target.dataset.step = String(step);
    this.target.replaceChildren(this.trail(step), element("h2", "start-title", title), body);
  }

  /** The three steps, with what was chosen; clicking one goes back to it. */
  private trail(at: number): HTMLElement {
    const program = this.program && PROGRAMS[this.program];
    const steps: [HTMLElement, string, () => void][] = [
      [this.folder ? folderFace(this.folder, this.host.icon(this.folder)) : drawn(FOLDER), this.folder ? folderName(this.folder) : "Folder", () => { this.folder = ""; this.program = undefined; }],
      [program ? drawn(program.mark, program.hue) : drawn(`<path d="M5 7l4 5-4 5M12 17h7"/>`), program ? program.name : "Program", () => { this.program = undefined; }],
      [drawn(`<circle cx="12" cy="8.5" r="3.5"/><path d="M5.5 19c.8-3.5 3.2-5 6.5-5s5.7 1.5 6.5 5"/>`), "Agent", () => {}],
    ];
    return element("ol", "trail", ...steps.map(([icon, label, back], i) => {
      const button = element("button", "", icon, element("span", "", label)) as HTMLButtonElement;
      button.type = "button";
      button.disabled = i >= at && !this.editing;
      button.addEventListener("click", () => {
        this.editing = undefined;
        back();
        this.host.note("");
        this.draw();
      });
      const step = element("li", i < at ? "past-step" : i === at ? "this-step" : "", button);
      if (i === at) step.setAttribute("aria-current", "step");
      return step;
    }));
  }

  private drawFolders(): HTMLElement {
    const pick = (folder: string) => { this.folder = folder; this.host.note(""); this.draw(); };
    const other = card(drawn(PLUS), "Another folder", "Choose it on this PC", async () => {
      const folder = await this.host.choose();
      if (folder) pick(folder);
    });
    return element("div", "start-cards", ...this.host.folders().map((folder) => {
      const button = card(folderFace(folder, this.host.icon(folder)), folderName(folder), folder.replace(/[\\/][^\\/]*$/, ""), () => pick(folder));
      button.title = folder;
      return button;
    }), other);
  }

  private drawPrograms(): HTMLElement {
    const last = localStorage.getItem(LAST);
    const all = (Object.keys(PROGRAMS) as Program[]).sort((a, b) => Number(b === last) - Number(a === last));
    return element("div", "start-cards tall", ...all.map((id) => {
      const { name, about, hue: color, mark } = PROGRAMS[id];
      const state = this.choices?.programs[id] ?? "ready";
      const why = { ready: about, setup: "First connect it in the settings, under Agents.", missing: "Not installed on this PC." }[state];
      const button = card(drawn(mark, color), name, why, () => {
        this.program = id;
        localStorage.setItem(LAST, id);
        this.draw();
      });
      button.disabled = state !== "ready";
      if (id === last && state === "ready") button.append(element("span", "start-tag", "Last used"));
      return button;
    }));
  }

  private drawRoles(program: Program): HTMLElement {
    const go = (role?: Role) => this.host.start(this.folder, program, role);
    const plain = card(drawn(`<path d="M20 11.500a7.5 7.5 0 0 1-11 6.700L4 19.500l1.4-4.600A7.5 7.5 0 1 1 20 11.500z"/>`, PROGRAMS[program].hue), "Just chat", `${PROGRAMS[program].name} as it is, nothing added`, () => go());
    plain.classList.add("wide");
    const one = (role: Role, isOwn: boolean) => {
      const start = card(emoji(role.icon), role.name, role.about, () => go(role));
      const edit = element("button", "start-edit") as HTMLButtonElement;
      edit.type = "button";
      edit.title = isOwn ? "Change it" : "See its instructions, or make your own from it";
      edit.setAttribute("aria-label", `${edit.title}: ${role.name}`);
      edit.innerHTML = `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"><path d="M12.5 4.500l3 3L7 16l-3.5.5L4 13z"/></svg>`;
      edit.addEventListener("click", () => this.edit(isOwn ? role : { ...role, id: "", name: `My ${role.name.toLowerCase()}` }));
      return element("div", "start-role", start, edit);
    };
    const make = card(drawn(PLUS), "Make your own", "A name, an icon and what it should know", () => this.edit({ id: "", name: "", icon: "🤖", about: "", brief: "", only: "" }));
    const own = (this.choices?.own ?? []).filter((r) => !r.only || r.only === program);
    return element("div", "",
      element("div", "start-cards", plain),
      element("h3", "", "Or with instructions it reads first"),
      element("div", "start-cards", ...(this.choices?.ours ?? []).map((r) => one(r, false))),
      element("h3", "", "Your own"),
      element("div", "start-cards", ...own.map((r) => one(r, true)), make));
  }

  private edit(role: Role): void {
    this.editing = { ...role };
    const program = PROGRAMS[this.program!];
    const text = (label: string, value: string, hint: string, rows = 0) => {
      const input = (rows ? Object.assign(document.createElement("textarea"), { rows }) : document.createElement("input")) as HTMLInputElement;
      Object.assign(input, { value, placeholder: hint });
      return { input, label: element("label", "", element("span", "", label), input) };
    };
    const name = text("Name", role.name, "Artist");
    const about = text("What it's for", role.about, "Draws the pictures for my game");
    const brief = text("Instructions", role.brief, "What it should know and how it should work. It reads this before your first message.", 12);
    let icon = role.icon;
    const icons = element("div", "start-icons");
    const drawIcons = () => icons.replaceChildren(...[...new Set([role.icon, ...ICONS])].map((e) => {
      const button = element("button", "", emoji(e)) as HTMLButtonElement;
      button.type = "button";
      button.setAttribute("aria-label", e);
      button.setAttribute("aria-pressed", String(e === icon));
      button.addEventListener("click", () => { icon = e; drawIcons(); });
      return button;
    }));
    drawIcons();
    const scope = document.createElement("select");
    const only = role.only || this.program!;
    scope.append(new Option("Every program", "", false, !role.only), new Option(`Only ${PROGRAMS[only].name}`, only, false, !!role.only));
    const save = Object.assign(element("button", "start-save", role.id ? "Save" : "Save as a new agent"), { type: "submit" });
    const cancel = Object.assign(element("button", "", "Cancel"), { type: "button" });
    const close = () => { this.editing = undefined; this.host.note(""); this.draw(); };
    cancel.addEventListener("click", close);
    const buttons = element("div", "start-buttons", save, cancel);
    if (role.id) {
      const remove = Object.assign(element("button", "start-delete", "Delete"), { type: "button" });
      remove.addEventListener("click", async () => {
        if (remove.textContent === "Delete") return void (remove.textContent = "Sure? Delete it");
        await invoke("delete_role", { id: role.id }).then(() => { close(); return this.load(); }, (e) => this.host.note(String(e), true));
      });
      buttons.append(remove);
    }
    const form = element("form", "start-form", name.label, element("div", "start-field", element("span", "", "Icon"), icons), about.label, brief.label,
      element("label", "", element("span", "", "Show it for"), scope), buttons) as HTMLFormElement;
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      const made: Role = { id: role.id, name: name.input.value, icon, about: about.input.value.trim(), brief: brief.input.value, only: scope.value as Role["only"] };
      await invoke("save_role", { role: made }).then(() => { close(); return this.load(); }, (error) => this.host.note(String(error), true));
    });
    this.show(role.id ? `Change ${role.name}` : `A new agent for ${program.name}`, form);
    name.input.focus();
  }
}
