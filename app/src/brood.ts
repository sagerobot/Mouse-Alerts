// The helpers an agent has at work: small bubbles that belong to its own.
import { type Agent } from "./dock-ui";
import { avatar } from "./work";

const MOST = 4;
const ACROSS = 2;
/** The height of a row of them, as part of that of a bubble. */
const ROW = 28 / 54;

/** Those of `a`, the `i`th agent, to go after its bubble. `open` gets the name of one, or nothing for all. */
export function renderBrood(a: Agent, i: number, open: (session: string, helper: string) => void): HTMLElement[] {
  const names = a.helpers ?? [];
  if (!names.length) return [];
  const sprout = (label: string, face: HTMLElement, helper: string, className = "") => {
    const button = Object.assign(document.createElement("button"), { className: `sprout ${className}`, title: label });
    button.setAttribute("aria-label", label);
    button.append(face);
    button.addEventListener("click", () => open(a.session, helper));
    return button;
  };
  const number = (text: string) => Object.assign(document.createElement("span"), { className: "helper-face", textContent: text });
  const shown = names.slice(0, names.length > MOST ? MOST - 1 : MOST);
  const more = names.length - shown.length;
  const all = `${names.length} ${names.length === 1 ? "helper" : "helpers"} of ${a.project}`;
  const brood = Object.assign(document.createElement("div"), { className: "brood" });
  brood.dataset.session = a.session;
  brood.style.setProperty("--i", String(i));
  brood.append(...shown.map((n) => sprout(`${n}, a helper of ${a.project}`, avatar(n), n)),
    ...(more ? [sprout(all, number(`+${more}`), "", "more-of-them")] : []),
    sprout(all, number(String(names.length)), "", "all-of-them")); // in a corner there is only room for this one
  return [brood];
}

/** How many bubbles high they all are. */
export const height = (agents: Agent[]) =>
  agents.reduce((sum, a) => sum + 1 + Math.ceil(Math.min(MOST, a.helpers?.length ?? 0) / ACROSS) * ROW, 0);
