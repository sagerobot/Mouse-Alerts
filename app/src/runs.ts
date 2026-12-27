// Which AI model a new chat uses, and how hard it thinks.
import { invoke } from "@tauri-apps/api/core";
import { renderModels, type Model } from "./controls";

/** `Runs` in `protocol`. A model or level that is empty or [`USUAL`] is the one the user set for the program. */
export type Runs = { program: string; model: string; level: string };
/** As from `program_models`; only OMP says which `levels` a model has. */
type Offered = Model & { levels?: string[] | null };

const USUAL = "default";
const LEVELS = ["low", "medium", "high", "xhigh", "max"];

const isUsual = (choice: string) => !choice || choice === USUAL;
const idOf = (m: Model) => `${m.provider}/${m.id}`;

function row(label: string, pick: () => void): HTMLButtonElement {
  const b = Object.assign(document.createElement("button"), { type: "button", className: "past", textContent: label });
  b.addEventListener("click", pick);
  return b;
}

/** `move` is for when the user takes another program. */
export function modelPicker(first: Runs): { part: HTMLElement; get: () => Omit<Runs, "program">; move: (program: string) => void } {
  let { program, model, level } = first;
  let all: Offered[] = [];
  const name = Object.assign(document.createElement("button"), { type: "button", className: "model-name", title: "Choose another model" });
  const levels = Object.assign(document.createElement("select"), { title: "How hard it thinks" });
  levels.setAttribute("aria-label", "How hard it thinks");
  const query = Object.assign(document.createElement("input"), { type: "search", placeholder: "Search models…" });
  const found = Object.assign(document.createElement("div"), { className: "model-list" });
  const list = Object.assign(document.createElement("div"), { hidden: true });
  list.append(query, found);
  const line = Object.assign(document.createElement("div"), { className: "model-line" });
  line.append(name, levels);
  const part = Object.assign(document.createElement("div"), { className: "model-picker" });
  part.append(line, list);

  const now = () => all.find((m) => idOf(m) === model || m.id === model);
  const draw = () => {
    name.textContent = isUsual(model) ? "Usual model" : now()?.name || model;
    name.setAttribute("aria-expanded", String(!list.hidden));
    const some = now()?.levels ?? LEVELS;
    const shown = isUsual(level) || some.includes(level) ? some : [...some, level];
    levels.replaceChildren(...[USUAL, ...shown].map((l) => Object.assign(document.createElement("option"), { value: l, textContent: l === USUAL ? "Usual thinking" : l })));
    levels.value = isUsual(level) ? USUAL : level;
  };
  const pick = (id: string) => {
    model = id;
    const its = now()?.levels;
    if (its && !isUsual(level) && !its.includes(level)) level = USUAL;
    list.hidden = true;
    draw();
    name.focus();
  };
  const drawList = () => {
    const words = query.value.trim();
    renderModels(found, all.map((m) => ({ ...m, current: m === now() })), words, (m) => pick(idOf(m)));
    // What a program that doesn't run now offers isn't known.
    if (!found.querySelector("button")) found.replaceChildren(...(words ? [row(`Use “${words}”`, () => pick(words))] : []));
    if (!words) found.prepend(row("Usual model", () => pick(USUAL)));
  };
  const load = async () => {
    const of = program;
    const rows = await invoke<Offered[]>("program_models", { program }).catch(() => []);
    if (of !== program) return;
    all = rows;
    draw();
    if (!list.hidden) drawList();
  };
  name.addEventListener("click", () => {
    list.hidden = !list.hidden;
    query.value = "";
    drawList();
    draw();
    if (!list.hidden) query.focus();
  });
  query.addEventListener("input", drawList);
  query.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault(); // it is in a form
      if (query.value.trim()) found.querySelector("button")?.click();
    } else if (e.key === "Escape") {
      e.stopPropagation(); // the chat would go away
      list.hidden = true;
      draw();
      name.focus();
    }
  });
  levels.addEventListener("change", () => { level = levels.value; });
  draw();
  void load();
  return {
    part, get: () => ({ model, level }),
    move(next) {
      if (next === program) return;
      program = next;
      [model, level] = next === first.program ? [first.model, first.level] : [USUAL, USUAL];
      [all, list.hidden] = [[], true];
      draw();
      void load();
    },
  };
}
