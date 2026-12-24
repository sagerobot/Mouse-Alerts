// The projects: a list of them, and a page for each with the agents that work there.
// Names and jobs are the user's own or an agent's, and go in as text.
import { invoke } from "@tauri-apps/api/core";
import "./projects.css";
import { renderAsked, type Asked } from "./asked";
import { describe, hue, type Agent, type Icon } from "./dock-ui";
import { folderName, renderPast, type Past } from "./home";

type Program = "omp" | "antigravity" | "claude" | "codex" | "opencode";
/** Those that run in the background, so that an agent can last in them. */
const LASTING: Program[] = ["omp", "claude", "codex", "antigravity", "opencode"];
/** `Role` in `roles.rs`. */
type Role = { id: string; name: string; icon: string; about: string; brief: string };
type Choices = { programs: Record<Program, "ready" | "setup" | "missing">; ours: Role[]; own: Role[]; error: string | null };
/** `Member` in `crew.rs`, and the session that opens it. */
export type Member = { id: string; name: string; icon: string; folder: string; job: string; by: string; program: string; session: string; leads: boolean; resting: boolean; gone: boolean };
/** `projects` in `crew.rs`. */
export type Project = { folder: string; name: string; exists: boolean; members: Member[]; kept?: boolean; asked?: Asked };
/** `program`: empty is OMP. */
export type About = { name: string; icon: string; job: string; program: string };

const PROGRAMS: Record<Program, { name: string; about: string; hue: number; mark: string }> = {
  omp: { name: "OMP", about: "Runs in the background. You chat with it right here.", hue: 265, mark: `<path d="M5 8h14M9.2 8v9M15 8v6.5c0 1.8.8 2.5 2.3 2.5"/>` },
  antigravity: { name: "Antigravity", about: "Runs in the background. You chat with it right here.", hue: 215, mark: `<path d="M4 19C7 19 8.500 5 12 5s5 14 8 14M8 14h8"/>` },
  claude: { name: "Claude Code", about: "Runs in the background. You chat with it right here.", hue: 16, mark: `<path d="M12 4v16M4 12h16M6.4 6.400l11.2 11.200M17.6 6.400L6.4 17.6"/>` },
  codex: { name: "Codex", about: "Runs in the background. You chat with it right here.", hue: 170, mark: `<path d="M12 3.500l7.4 4.300v8.400L12 20.500l-7.4-4.300V7.800z"/><path d="M9 10l2.2 2L9 14M12.8 14.200h2.7"/>` },
  opencode: { name: "OpenCode", about: "Runs in the background. You chat with it right here.", hue: 95, mark: `<path d="M9 7l-5 5 5 5M15 7l5 5-5 5"/>` },
};
const ICONS = ["🤖", "🧭", "🛒", "🎨", "🎮", "🧪", "🔧", "📝", "🚀", "🧹", "🔬", "📊", "🌐", "🎬", "🎵", "🧱", "🛡️", "💡", "🐛", "🦊"];
const FOLDER = `<path d="M3.5 7.500a2 2 0 0 1 2-2h4l2 2.500h7a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>`;
const PLUS = `<path d="M12 5v14M5 12h14"/>`;
export const PEN = `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"><path d="M12.5 4.500l3 3L7 16l-3.5.5L4 13z"/></svg>`;
/** So many can be hired together: also in `crew.rs`. */
const MOST_AT_ONCE = 8;
/** So many recent folders. */
const MOST_RECENT = 9;

function element<T extends HTMLElement = HTMLElement>(tag: string, className: string, ...children: (Node | string)[]): T {
  const e = document.createElement(tag) as T;
  e.className = className;
  e.append(...children);
  return e;
}

function button(className: string, click: () => void, ...children: (Node | string)[]): HTMLButtonElement {
  const b = Object.assign(element<HTMLButtonElement>("button", className, ...children), { type: "button" });
  b.addEventListener("click", click);
  return b;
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

function folderFace(folder: string, icon: Icon | undefined, name = folderName(folder)): HTMLElement {
  if (icon?.emoji) return emoji(icon.emoji);
  if (icon?.url) {
    const img = Object.assign(document.createElement("img"), { src: icon.url, alt: "", draggable: false });
    if (icon.crop) img.style.setProperty("object-view-box", icon.crop);
    return element("span", "start-icon picture", img);
  }
  return drawn(FOLDER, hue(name));
}

function card(icon: HTMLElement, name: string, about: string, click: () => void): HTMLButtonElement {
  return button("start-card", click, icon, element("span", "start-text", element("b", "", name), element("small", "", about)));
}

/** What it runs in, when there is a choice. */
export function programs(now: string): { part: HTMLElement; get: () => string; set: (program: string) => void } {
  let chosen = now || "omp";
  const chips = element("div", "starts");
  const part = element("div", "start-field", element("span", "", "Runs in"), chips);
  part.hidden = true;
  const show = () => { for (const chip of chips.children) chip.setAttribute("aria-pressed", String((chip as HTMLElement).dataset.program === chosen)); };
  invoke<Choices>("start_choices").then((there) => {
    const ready = LASTING.filter((id) => there.programs[id] === "ready" || id === now);
    if (!now && !ready.includes("omp") && ready.length) chosen = ready[0];
    chips.append(...ready.map((id) => {
      const chip = button("start-chip", () => { chosen = id; show(); }, PROGRAMS[id].name);
      chip.dataset.program = id;
      return chip;
    }));
    part.hidden = ready.length < 2;
    show();
  }, () => {});
  return { part, get: () => chosen, set: (program) => { chosen = program || "omp"; show(); } };
}

/** Who an agent is, to fill in. `get` gives what is in it. */
export function aboutForm(about: About, rows = 5): { parts: HTMLElement[]; name: HTMLInputElement; job: HTMLTextAreaElement; get: () => About; set: (about: About) => void } {
  const name = Object.assign(document.createElement("input"), { value: about.name, placeholder: "Shop", maxLength: 40 });
  const job = Object.assign(document.createElement("textarea"), { value: about.job, rows, placeholder: "In charge of the shop: what it sells, the prices, and how it looks" });
  const runs = programs(about.program);
  let icon = about.icon;
  const icons = element("div", "start-icons");
  const drawIcons = () => icons.replaceChildren(...[...new Set([icon, ...ICONS])].map((e) => {
    const pick = button("", () => { icon = e; for (const other of icons.children) other.setAttribute("aria-pressed", String(other === pick)); }, emoji(e));
    pick.setAttribute("aria-label", e);
    pick.setAttribute("aria-pressed", String(e === icon));
    return pick;
  }));
  drawIcons();
  return {
    parts: [element("label", "", element("span", "", "Name"), name), element("div", "start-field", element("span", "", "Icon"), icons), element("label", "", element("span", "", "What is it in charge of?"), job), runs.part],
    name, job,
    get: () => ({ name: name.value.trim(), icon, job: job.value.trim(), program: runs.get() }),
    set(next) {
      [name.value, job.value, icon] = [next.name, next.job, next.icon];
      runs.set(next.program);
      drawIcons();
    },
  };
}

export function setLead(chip: HTMLElement, on: boolean): void {
  chip.setAttribute("aria-pressed", String(on));
  chip.textContent = on ? "★ Leads" : "Let it lead";
}

/** Whether an agent leads: a toggle, as `aria-pressed`. */
export function leadChip(on: boolean, changed: () => void): HTMLButtonElement {
  const chip: HTMLButtonElement = button("start-chip lead-chip", () => {
    setLead(chip, chip.getAttribute("aria-pressed") !== "true");
    changed();
  });
  chip.title = "It gets most of what you ask for, hands out the work and puts it together. One leads each project.";
  setLead(chip, on);
  return chip;
}

/** Someone new, while the user fills it in. */
type Newcomer = {
  box: HTMLElement;
  name: HTMLInputElement;
  lead: HTMLElement;
  /** For `crew_hire`. */
  get(): About & { role: string; leads: boolean };
};

type Host = {
  agents(): Agent[];
  pasts(): Past[];
  icon(folder: string): Icon | undefined;
  choose(): Promise<string | null>;
  /** Start a chat that is just a chat. */
  chat(folder: string, program: Program): void;
  /** Run what starts an agent, and go to its chat. */
  begin(saying: string, run: () => Promise<string>): void;
  open(session: string): void;
  openPast(past: Past): void;
  /** What the page is about, for the head of the window. */
  title(name: string, about: string): void;
  /** Another page, or the same: its drawer may be there. */
  moved(): void;
  note(text: string, failed?: boolean): void;
};

const plain = (folder: string) => folder.replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();
export const isIn = (folder: string, project: string) => `${plain(folder)}\\`.startsWith(`${plain(project)}\\`);

/** The projects of earlier chats that aren't in `known`, the newest first. */
export function recentFolders(pasts: Past[], known: string[]): string[] {
  const folders = new Map<string, string>();
  for (const { cwd, project, exists, home } of pasts) {
    if (!project || !exists || home || known.some((k) => isIn(cwd, k) || isIn(project, k))) continue;
    if (!folders.has(plain(project))) folders.set(plain(project), project);
    if (folders.size === MOST_RECENT) break;
  }
  return [...folders.values()];
}

export class Projects {
  private all: Project[] = [];
  private project?: Project;
  private choices?: Choices;
  /** A form is open: drawing again would lose what is being typed. */
  private isEditing = false;
  private unfolded = new Set<string>();

  constructor(private target: HTMLElement, private host: Host) {}

  /** The folder of the page that shows, or empty. */
  get folder(): string {
    return this.project?.folder ?? "";
  }

  /** The list, or the page of the project that `folder` is in. */
  async show(folder = ""): Promise<void> {
    this.isEditing = false;
    this.project = undefined;
    this.host.note("");
    if (folder) this.project = await invoke<Project>("project", { folder });
    this.draw();
    this.host.moved();
    this.target.parentElement!.scrollTop = 0;
    await this.load();
  }

  /** What there is may have changed. */
  async load(): Promise<void> {
    const folder = this.folder;
    const [all, project, choices] = await Promise.all([
      invoke<Project[]>("projects").catch(() => this.all),
      folder ? invoke<Project>("project", { folder }).catch(() => this.project) : undefined,
      this.choices ?? invoke<Choices>("start_choices").catch(() => undefined),
    ]);
    [this.all, this.choices] = [all, choices];
    if (folder === this.folder) this.project = project;
    this.draw();
  }

  draw(): void {
    if (this.isEditing) return;
    if (this.project) this.drawProject(this.project);
    else this.drawList();
  }

  /** Only what is new: a click could be on its way to what is there. */
  private put(...parts: HTMLElement[]): void {
    if (parts.map((e) => e.outerHTML).join("") !== this.target.innerHTML) this.target.replaceChildren(...parts);
  }

  // ---- the list ----

  private drawList(): void {
    this.host.title("Projects", "Where your agents work");
    const recent = recentFolders(this.host.pasts(), this.all.map((p) => p.folder));
    const other = card(drawn(PLUS), "Another folder", "Add a project from this PC", async () => {
      const folder = await this.host.choose();
      if (!folder) return;
      await invoke("project_keep", { folder, keep: true });
      await this.show(folder);
    });
    this.put(
      element("div", "start-cards projects", ...this.all.map((p) => this.projectCard(p)), other),
      ...(recent.length ? [element("h3", "", "Recent folders, not added yet"), element("div", "start-cards", ...recent.map((folder) => {
        const one = card(folderFace(folder, this.host.icon(folder)), folderName(folder), folder.replace(/[\\/][^\\/]*$/, ""), () => { this.show(folder); });
        one.title = folder;
        return one;
      }))] : []));
  }

  private projectCard(p: Project): HTMLElement {
    const open = this.host.agents().filter((a) => a.project === p.name && !a.room && !a.resting && !a.asleep);
    const busy = open.filter((a) => a.doing === "working").length;
    const asks = open.some((a) => a.doing === "asking");
    const count = p.members.length;
    const about = !p.exists ? "Its folder is gone" : asks ? "Someone needs you" : busy ? `${busy} working` : count ? `${count} ${count === 1 ? "agent" : "agents"}` : "No agents yet";
    const one = card(folderFace(p.folder, this.host.icon(p.folder), p.name), p.name, about, () => { this.show(p.folder); });
    if (count) one.querySelector(".start-text")!.append(element("span", "faces", ...p.members.slice(0, 8).map((m) => {
      const face = element("span", m.resting ? "rests" : "", m.icon);
      face.title = m.name;
      return face;
    })));
    one.title = p.folder;
    return one;
  }

  // ---- the page of one ----

  private drawProject(p: Project): void {
    this.host.title(p.name, p.folder);
    const agents = this.host.agents();
    const here = p.members.filter((m) => !m.gone);
    const gone = p.members.filter((m) => m.gone);
    const others = agents.filter((a) => a.project === p.name && !a.crew && !a.room && !a.pc);
    const room = agents.find((a) => a.room && a.project === p.name);
    const back = button("back", () => { this.show(); }, "← All projects");
    const isEmpty = !here.length;
    const drop = async () => { if (await this.act("project_keep", { folder: p.folder, keep: false })) await this.show(); };
    const hire = card(drawn(PLUS), "New agent", "Give someone a job here, or hire a whole team", () => this.hire(p));
    const omp = this.choices?.programs.omp ?? "ready";
    if (!LASTING.some((id) => (this.choices?.programs[id] ?? "ready") === "ready")) {
      hire.disabled = true;
      hire.querySelector("small")!.textContent = omp === "setup" ? "First connect OMP in the settings, under Agents." : "Needs OMP, Claude Code, Codex, OpenCode or Antigravity (its agy program) on this PC.";
    }
    const members = here.map((m) => this.memberCard(m, agents.find((a) => a.crew?.id === m.id)));
    const parts: HTMLElement[] = p.exists ? [back, element("h3", "", "Agents"), element("div", "start-cards", ...members, hire)] : [back,
      element("div", "gone", element("b", "", "Its folder is gone"), element("p", "", isEmpty
        ? "It was moved, renamed or deleted, so nothing can start here. If you only moved it, add it again from its new place."
        : "It was moved, renamed or deleted, so nothing can start here. Let its agents go to take it off the list."),
      ...(isEmpty && p.kept ? [button("ma-btn ma-btn-allow", drop, "Take this project off the list")] : [])),
      ...(isEmpty ? [] : [element("h3", "", "Agents"), element("div", "start-cards", ...members)])];
    if (p.asked?.items.length) {
      parts.push(element("h3", "", "What you asked for"), element("div", "", ...renderAsked(p.asked, agents, (session) => this.host.open(session), (error) => {
        this.host.note(error ? String(error) : "", !!error);
        this.load();
      })));
    }
    if (others.length || room) {
      parts.push(element("h3", "", "Open chats"), element("div", "start-cards", ...(room ? [card(emoji("💬"), "Group chat", describe(room, Date.now()), () => this.host.open(room.session))] : []),
        ...others.map((a) => card(emoji("💭"), a.name || (a.title !== a.project && a.title) || "Chat", describe(a, Date.now()), () => this.host.open(a.session)))));
    }
    if (p.exists) parts.push(element("h3", "", "Just a chat, without a lasting job"), element("div", "start-cards", ...(Object.keys(PROGRAMS) as Program[]).map((id) => {
      const { name, about, hue: color, mark } = PROGRAMS[id];
      const state = this.choices?.programs[id] ?? "ready";
      const one = card(drawn(mark, color), name, { ready: about, setup: "First connect it in the settings, under Agents.", missing: "Not installed on this PC." }[state], () => this.host.chat(p.folder, id));
      one.disabled = state !== "ready";
      return one;
    })));
    const pasts = this.host.pasts().filter((past) => isIn(past.cwd, p.folder));
    if (pasts.length) {
      const list = element("div", "");
      const names = new Map(p.members.map((m) => [`crew:${m.id}`, m]));
      renderPast(list, pasts.map((past) => {
        const whose = names.get(past.home ?? "");
        return whose ? { ...past, title: `${whose.icon} ${whose.name}: ${past.title || past.first}` } : past;
      }), "", this.unfolded, (past) => this.host.openPast(past));
      parts.push(element("h3", "", "Earlier chats"), list);
    }
    if (gone.length) {
      parts.push(element("h3", "", "Let go"), element("div", "start-cards", ...gone.map((m) => {
        const one = card(emoji(m.icon), m.name, "Click to take it back, with its notes and chats", () => { this.act("crew_let_go", { id: m.id, gone: false }); });
        one.classList.add("rests");
        return one;
      })));
    }
    if (isEmpty && p.exists) {
      const keep = button("quiet", () => { this.act("project_keep", { folder: p.folder, keep: !p.kept }); }, p.kept ? "Take this project off the list" : "Keep this project on the list");
      parts.push(keep);
    }
    this.put(...parts);
  }

  private async act(what: string, args: Record<string, unknown>): Promise<boolean> {
    try {
      await invoke(what, args);
      this.host.note("");
      return true;
    } catch (error) {
      this.host.note(String(error), true);
      return false;
    } finally {
      await this.load();
    }
  }

  private memberCard(m: Member, agent: Agent | undefined): HTMLElement {
    const job = m.job.split("\n")[0];
    const one = card(emoji(m.icon), m.name, job, () => this.host.open(m.session));
    const now = m.resting || !agent ? "Resting" : agent.resting ? "No chat open" : agent.asleep ? "Ready" : agent.doing === "done" && agent.seen ? "Ready" : describe(agent, Date.now());
    const state = element("span", "state", now);
    state.dataset.doing = agent?.asleep || agent?.resting ? "" : agent?.doing ?? "";
    one.querySelector(".start-text")!.append(state);
    if (m.leads) one.querySelector("b")!.append(element("span", "leads", "Leads"));
    one.classList.toggle("rests", m.resting);
    one.title = `${m.job}\n\nRuns in ${PROGRAMS[m.program as Program]?.name ?? "OMP"}${m.by ? `\n\nCreated by ${m.by}` : ""}`;
    const edit = button("start-edit", () => this.edit(this.project!, m));
    edit.title = "Change it, read its notes, or let it go";
    edit.setAttribute("aria-label", `${edit.title}: ${m.name}`);
    edit.innerHTML = PEN;
    return element("div", "start-role", one, edit);
  }

  /** Someone new, to fill in. `leading` when it was made to lead. */
  private newcomer(leading: () => void, drop: () => void): Newcomer {
    const fields = aboutForm({ name: "", icon: ICONS[0], job: "", program: "" });
    let role = "";
    const lead = leadChip(false, leading);
    const starts = element("div", "starts");
    const roles = [...(this.choices?.ours ?? []), ...(this.choices?.own ?? [])];
    if (roles.length) {
      const pick = (r: Role | undefined, chip: HTMLElement) => {
        if (r?.id === "lead" || role === "lead") {
          setLead(lead, r?.id === "lead");
          leading();
        }
        role = r?.id ?? "";
        for (const other of starts.children) other.setAttribute("aria-pressed", String(other === chip));
        const now = fields.get();
        // What the user wrote themselves stays.
        const isOurs = (text: string, of: (r: Role) => string) => !text || roles.some((o) => of(o) === text);
        fields.set({ ...now, icon: r?.icon ?? ICONS[0], name: isOurs(now.name, (o) => o.name) ? r?.name ?? "" : now.name, job: isOurs(now.job, (o) => o.about) ? r?.about ?? "" : now.job });
      };
      starts.append(...[undefined, ...roles].map((r) => {
        const chip: HTMLButtonElement = button("start-chip", () => pick(r, chip), r ? `${r.icon} ${r.name}` : "From scratch");
        chip.title = r?.about ?? "";
        chip.setAttribute("aria-pressed", String(!r));
        return chip;
      }));
    }
    const box = element("div", "newcomer", element("div", "newcomer-top", element("b", "", "Agent"), button("in-text", drop, "Take out")),
      ...(starts.childElementCount ? [element("div", "start-field", element("span", "", "Begin with"), starts)] : []), ...fields.parts, lead);
    return { box, name: fields.name, lead, get: () => ({ ...fields.get(), role, leads: lead.getAttribute("aria-pressed") === "true" }) };
  }

  /** Hire one or more at once. */
  private hire(p: Project): void {
    this.isEditing = true;
    this.host.note("");
    const all: Newcomer[] = [];
    const now = p.members.find((m) => m.leads);
    const people = element("div", "start-form");
    const takesOver = element("small", "form-note");
    const save = Object.assign(element<HTMLButtonElement>("button", "start-save"), { type: "submit" });
    const draw = () => {
      people.classList.toggle("many", all.length > 1);
      save.textContent = all.length > 1 ? `Hire all ${all.length}` : "Hire";
      const leads = all.some((n) => n.get().leads);
      takesOver.textContent = leads && now ? `${now.name} leads now. It will write a handover for the new one.`
        : all.length > 1 ? "They share a group chat. The one that leads says hello, the others start when you or it writes to them." : "";
    };
    const add = () => {
      const one = this.newcomer(() => {
        if (one.get().leads) for (const other of all) if (other !== one) setLead(other.lead, false);
        draw();
      }, () => {
        all.splice(all.indexOf(one), 1);
        one.box.remove();
        draw();
      });
      all.push(one);
      people.append(one.box);
      if (all.length === 2 && !now && !all.some((n) => n.get().leads)) setLead(all[0].lead, true);
      draw();
      one.name.focus();
    };
    const more = button("", () => { if (all.length < MOST_AT_ONCE) add(); }, "+ Add another");
    const form = element<HTMLFormElement>("form", "start-form", people, takesOver, element("div", "start-buttons", save, more, button("", () => { this.isEditing = false; this.load(); }, "Cancel")));
    form.addEventListener("submit", (e) => {
      e.preventDefault();
      const asks = all.map((n) => ({ folder: p.folder, ...n.get() }));
      if (asks.some((a) => !a.name || !a.job)) return this.host.note(asks.length > 1 ? "Each needs a name and a job." : "It needs a name and a job.", true);
      save.disabled = true;
      const first = asks.find((a) => a.leads) ?? asks[0];
      this.host.begin(`${first.name} is getting ready…`, () => invoke<string>("crew_hire", { asks }).then((session) => {
        this.isEditing = false;
        return session;
      }).finally(() => { save.disabled = false; }));
    });
    this.host.title("New agent", p.name);
    this.target.replaceChildren(form);
    this.target.parentElement!.scrollTop = 0;
    add();
  }

  /** Change `m`. */
  private edit(p: Project, m: Member): void {
    this.isEditing = true;
    this.host.note("");
    const fields = aboutForm({ ...m, program: m.program || "omp" });
    const close = () => { this.isEditing = false; this.load(); };
    const save = Object.assign(element<HTMLButtonElement>("button", "start-save", "Save"), { type: "submit" });
    const buttons = element("div", "start-buttons", save, button("", close, "Cancel"));
    const go = button("start-delete", async () => {
      if (go.textContent === "Let go") return void (go.textContent = "Sure? Let it go");
      this.isEditing = false;
      await this.act("crew_let_go", { id: m.id, gone: true });
    }, "Let go");
    const lead = button("", async () => { this.isEditing = false; await this.act("crew_lead", { id: m.id }); }, "Make it the lead");
    lead.title = "It gets most of what you ask for, hands out the work and puts it together. The one that leads now writes it a handover.";
    buttons.append(
      button("", () => { invoke("crew_notes", { id: m.id }).catch((e) => this.host.note(String(e), true)); }, "Its notes"),
      ...(m.leads ? [] : [lead]),
      button("", async () => { this.isEditing = false; await this.act("crew_rest", { id: m.id, rest: !m.resting }); }, m.resting ? "Bring its bubble back" : "Send it to rest"), go);
    const form = element<HTMLFormElement>("form", "start-form", ...fields.parts, buttons,
      element("small", "form-note", "A change to its job, or to what it runs in, goes into its next chat."));
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      const about = fields.get();
      if (!about.name || !about.job) return this.host.note("It needs a name and a job.", true);
      await invoke("crew_change", { id: m.id, ...about }).then(close, (error) => this.host.note(String(error), true));
    });
    this.host.title(`Change ${m.name}`, p.name);
    this.target.replaceChildren(form);
    this.target.parentElement!.scrollTop = 0;
    fields.name.focus();
  }
}
