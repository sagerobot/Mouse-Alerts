/** All that an agent asked and the user hasn't answered, to answer in one go. */
import { REMIND, when, type Open } from "./chat-ui";

type Given = { pick: string; text: string };

export type OpenHandlers = {
  /** Resolves to false when it wasn't sent. */
  send: (given: { open: Open; answer: string }[]) => Promise<boolean>;
  /** The user doesn't want to answer it anymore. */
  drop: (open: Open) => void;
};

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]>, ...children: (Node | string)[]): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  Object.assign(e, props);
  e.append(...children);
  return e;
}

/** What was picked and typed stays when more questions come in, by when they were asked. */
export class OpenQuestions {
  private given = new Map<string, Given>();

  constructor(private readonly on: OpenHandlers) {}

  render(all: Open[], now = new Date()): HTMLElement {
    const send = el("button", { type: "button", className: "ma-btn ma-btn-allow" });
    const answered = () => all.flatMap((open) => {
      const { pick, text } = this.given.get(open.at) ?? { pick: "", text: "" };
      const answer = [pick, text.trim()].filter(Boolean).join("\n");
      return answer ? [{ open, answer }] : [];
    });
    const count = () => {
      const { length } = answered();
      send.disabled = !length;
      send.textContent = length < 2 ? "Send answer" : `Send ${length} answers`;
    };
    send.addEventListener("click", async () => {
      const given = answered();
      send.disabled = true;
      if (await this.on.send(given)) for (const { open } of given) this.given.delete(open.at);
      else count();
    });
    const list = el("ol", {}, ...all.map((open) => this.one(open, now, count)));
    count();
    return el("div", { className: "open-questions" }, list, el("div", { className: "open-send" }, el("span", {}, "What you leave out stays open."), send));
  }

  private one(open: Open, now: Date, changed: () => void): HTMLElement {
    const given = this.given.get(open.at) ?? { pick: "", text: "" };
    this.given.set(open.at, given);
    const pick = (label: string, value: string, className: string) => {
      const button = el("button", { type: "button", className }, label);
      button.value = value;
      button.addEventListener("click", () => {
        given.pick = given.pick === value ? "" : value;
        show();
        changed();
      });
      return button;
    };
    const remind = pick("I don't remember, remind me", REMIND, "ma-quick remind");
    remind.title = "It explains the question again, with what it suggests";
    const buttons = [...open.answers.map((answer) => pick(answer, answer, "ma-quick")), remind];
    const show = () => { for (const b of buttons) b.setAttribute("aria-pressed", String(b.value === given.pick)); };
    show();
    const field = el("textarea", { rows: 1, value: given.text, placeholder: open.answers.length ? "Add something, or answer in your own words" : "Your answer" });
    field.setAttribute("aria-label", `Answer to: ${open.question}`);
    field.addEventListener("input", () => {
      given.text = field.value;
      field.style.height = "auto";
      field.style.height = `${field.scrollHeight + 2}px`;
      changed();
    });
    const drop = el("button", { type: "button", className: "drop", title: "Not needed anymore: take it off this list" }, "×");
    drop.setAttribute("aria-label", "Take it off this list");
    drop.addEventListener("click", () => {
      this.given.delete(open.at);
      this.on.drop(open);
    });
    return el("li", {}, el("div", { className: "open-asked" }, el("b", {}, open.question), el("time", {}, when(open.at, now)), drop),
      el("div", { className: "open-picks" }, ...buttons), field);
  }
}

const KEY = "dropped ";
const MOST = 40;
const dropped = (session: string): string[] => JSON.parse(localStorage.getItem(KEY + session) ?? "[]");

/** Which questions of `session` the user took off the list, by when they were asked. */
export const isDropped = (session: string) => {
  const all = dropped(session);
  return (at: string) => all.includes(at);
};
export const drop = (session: string, at: string) => localStorage.setItem(KEY + session, JSON.stringify([...dropped(session), at].slice(-MOST)));
