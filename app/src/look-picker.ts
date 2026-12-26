// What the user calls a chat and the color they give it. Both go with that one chat, also after a restart.
import "./look-picker.css";
import { invoke } from "@tauri-apps/api/core";
import type { Agent } from "./dock-ui";
import { HUES } from "./swell";

/** A field for the name and a row of colors for `agent`. What is picked is there at once. */
export function lookPicker(agent: Agent, failed: (error: string) => void): HTMLElement {
  // Without the icon of a lasting agent, which is picked apart from it.
  let look = { name: agent.crew?.name ?? agent.name ?? "", tint: agent.tint ?? null };
  const save = (change: Partial<typeof look>) => {
    look = { ...look, ...change };
    draw();
    invoke("set_chat_look", { session: agent.session, ...look }).catch((error) => failed(String(error)));
  };
  const field = Object.assign(document.createElement("input"), { type: "text", value: look.name, maxLength: 40, placeholder: agent.title || "Name for this chat" });
  field.setAttribute("aria-label", "Name of this chat");
  field.addEventListener("change", () => save({ name: field.value.trim() }));
  field.addEventListener("keydown", (e) => {
    if (e.key === "Enter") field.blur();
    if (e.key !== "Escape") e.stopPropagation();
  });
  const colors = Object.assign(document.createElement("div"), { className: "tints" });
  colors.setAttribute("role", "radiogroup");
  colors.setAttribute("aria-label", "Color of this chat");
  const color = (tint: number | null, label: string) => {
    const button = Object.assign(document.createElement("button"), { type: "button", title: label, className: tint === null ? "auto" : "", textContent: tint === null ? "Auto" : "" });
    button.setAttribute("role", "radio");
    button.setAttribute("aria-label", label);
    if (tint !== null) button.style.setProperty("--tint-hue", String(tint));
    button.addEventListener("click", () => save({ tint }));
    return { tint, button };
  };
  const all = [color(null, "Automatic"), ...NAMED.map(([tint, label]) => color(tint, label))];
  colors.append(...all.map((c) => c.button));
  function draw(): void {
    for (const { tint, button } of all) button.setAttribute("aria-checked", String(tint === look.tint));
  }
  draw();
  const picker = Object.assign(document.createElement("div"), { className: "look-picker" });
  picker.append(field, colors);
  return picker;
}

const LABELS: Record<number, string> = { 205: "Blue", 330: "Pink", 45: "Yellow", 155: "Green", 268: "Purple", 12: "Red", 85: "Lime", 182: "Teal" };
const NAMED = [...HUES].sort((a, b) => a - b).map((hue): [number, string] => [hue, LABELS[hue]]);
