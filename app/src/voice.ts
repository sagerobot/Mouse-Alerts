// A microphone for a field, and a button that has a message read out. OMP does both: `voice.rs`.
import "./voice.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type Heard = { state?: "starting" | "recording" | "transcribing"; text?: string; level?: number };
type Tell = (text: string, failed?: boolean) => void;

const STROKE = `fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"`;
const MIC = `<svg viewBox="0 0 24 24" ${STROKE}><rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3"/></svg>`;
const SPEAKER = `<svg viewBox="0 0 24 24" ${STROKE}><path d="M11 5L6 9H3v6h3l5 4z"/><path d="M15 9a4 4 0 0 1 0 6M18 6.500a8 8 0 0 1 0 11"/></svg>`;
const STOP = `<svg viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="6" width="12" height="12" rx="2"/></svg>`;
/** Longer than it takes when everything is there. */
const SOON_MS = 700;
const SLOW_MS = 6000;
/** The wrong microphone gives nothing at all; the right one gives some noise, or a word by now. */
const SILENT_MS = 4000;

// ---- talking ----

/** The field that takes what is said, between what was in it already. */
type Listening = { field: HTMLTextAreaElement; button: HTMLElement; tell: Tell; before: string; after: string; wrote: string; timers: number[]; heard: boolean; silent: boolean; done: Promise<void> };
let listening: Listening | undefined;
let isHooked = false;

function write(to: Listening, said: string): void {
  // The user went on typing, or the field shows another chat: leave it alone.
  if (to.field.value !== to.wrote || !to.field.isConnected) return stop();
  const space = (left: string, right: string) => left && right && !/\s$/.test(left) && !/^\s/.test(right) ? " " : "";
  const start = to.before + space(to.before, said) + said;
  to.wrote = start + space(said, to.after) + to.after;
  to.field.value = to.wrote;
  to.field.setSelectionRange(start.length, start.length);
  to.field.dispatchEvent(new Event("input"));
}

function hear({ state, text, level }: Heard): void {
  if (!listening) return;
  const { button, tell, timers } = listening;
  if (level !== undefined) {
    listening.heard ||= level > 0;
    button.style.setProperty("--loud", String(Math.min(1, level * 5))); // talking is around 0.1
  }
  if (text !== undefined) return write(listening, text);
  if (!state) return;
  button.dataset.state = state;
  timers.forEach(clearTimeout);
  if (state !== "recording") return;
  tell("Listening… Enter sends it, Esc stops.");
  const mine = listening;
  timers.push(window.setTimeout(async () => {
    if (mine.heard || mine.wrote !== mine.before + mine.after) return;
    mine.silent = true;
    const problem = await silence();
    if (listening === mine && !mine.heard) tell(problem);
  }, SILENT_MS));
}

async function silence(): Promise<string> {
  const name = await invoke<string | null>("microphone").catch(() => null);
  return name ? `I hear nothing. Windows listens to "${name}". Wrong one? Choose another in Windows' sound settings.` : "I hear nothing. Is there a microphone in Windows' sound settings?";
}

/** No more; what was said until now still comes in. */
function stop(): void {
  invoke("dictate_stop");
}

/** Stop hearing the user, when the field goes away. */
export function stopListening(): void {
  if (listening) stop();
}

async function start(field: HTMLTextAreaElement, button: HTMLElement, tell: Tell): Promise<void> {
  if (!isHooked) await listen<Heard>("ma://dictation", ({ payload }) => hear(payload));
  isHooked = true;
  const { promise: done, resolve } = Promise.withResolvers<void>();
  const mine: Listening = {
    field, button, tell, done, heard: false, silent: false, wrote: field.value, before: field.value.slice(0, field.selectionStart), after: field.value.slice(field.selectionEnd),
    timers: [window.setTimeout(tell, SOON_MS, "Getting the microphone ready…"),
      window.setTimeout(tell, SLOW_MS, "Still getting ready. The first time it downloads about 800 MB, which can take minutes.")],
  };
  listening = mine;
  button.dataset.state = "starting";
  let problem = "";
  try {
    const said = await invoke<string>("dictate");
    if (said) write(mine, said);
    else if (mine.silent && !mine.heard) problem = await silence();
  } catch (error) {
    problem = String(error);
  }
  mine.timers.forEach(clearTimeout);
  delete button.dataset.state;
  button.style.removeProperty("--loud");
  listening = undefined;
  tell(problem, !!problem);
  resolve();
}

/** A microphone for `field`. It writes there and never sends anything by itself. */
export function micButton(field: HTMLTextAreaElement, tell: Tell): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "mic";
  button.title = "Say it";
  button.setAttribute("aria-label", "Say your message");
  button.innerHTML = MIC;
  const isMine = () => listening?.field === field;
  button.addEventListener("mousedown", (e) => e.preventDefault()); // the field keeps the keyboard
  button.addEventListener("click", async () => {
    field.focus();
    if (isMine()) return stop();
    stopListening();
    await listening?.done;
    start(field, button, tell);
  });
  // Before what the field itself does with these keys.
  field.addEventListener("keydown", async (e) => {
    if (!isMine() || (e.key !== "Escape" && (e.key !== "Enter" || e.shiftKey))) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    const { done } = listening!;
    stop();
    if (e.key === "Escape") return;
    await done; // the last words belong to it
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  }, { capture: true });
  return button;
}

// ---- reading aloud ----

const FIRST_CHARS = 110;
const MOST_CHARS = 380;

/** A message as it is said: without code, tables and pictures, in bits that are quick to make. */
export function toSay(said: HTMLElement): string[] {
  const parts: string[] = [];
  const add = (text: string | null) => {
    const words = (text ?? "").replace(/\p{Extended_Pictographic}|\uFE0F|[✓✗○●→]/gu, " ").replace(/\s+/g, " ").trim();
    if (/[\p{L}\p{N}]/u.test(words)) parts.push(/[.!?:;,…]$/.test(words) ? words : `${words}.`);
  };
  const walk = (from: Element) => {
    if (from.matches("pre, table, .ma-md-table, .ma-md-picture, hr")) return;
    if (from.querySelector("p, li, pre, blockquote, table") || from.matches("ul, ol")) {
      let line = "";
      for (const child of from.childNodes) {
        if (child instanceof Element && child.matches("p, ul, ol, li, pre, blockquote, table, div, h1, h2, h3, h4, h5, h6")) {
          add(line);
          line = "";
          walk(child);
        } else line += child.textContent;
      }
      add(line);
    } else add(from.textContent);
  };
  walk(said);
  const bits: string[] = [];
  const sentences = parts.flatMap((part) => part.match(/.+?[.!?…]+(?=\s|$)|.+$/g) ?? []).map((s) => s.trim())
    .flatMap((s) => s.match(new RegExp(`.{1,${MOST_CHARS}}(?:\\s|$)|.{${MOST_CHARS}}`, "g")) ?? []);
  for (const sentence of sentences) {
    const last = bits.at(-1);
    if (last && last.length + sentence.length < (bits.length === 1 ? FIRST_CHARS : MOST_CHARS)) bits[bits.length - 1] = `${last} ${sentence}`;
    else bits.push(sentence);
  }
  return bits;
}

let hush: (() => void) | undefined;
let sound: AudioContext | undefined;

async function readOut(bits: string[], button: HTMLElement): Promise<void> {
  hush?.();
  let isOver = false;
  let source: AudioBufferSourceNode | undefined;
  const show = (state: "" | "starting" | "playing", failed = "") => {
    button.dataset.state = state;
    button.innerHTML = state ? STOP : SPEAKER;
    button.title = failed || (state ? "Stop reading" : "Read it out");
    button.classList.toggle("failed", !!failed);
  };
  const end = hush = () => {
    isOver = true;
    source?.stop();
    show("");
    if (hush === end) hush = undefined;
  };
  show("starting");
  sound ??= new AudioContext();
  const make = async (text: string) => sound!.decodeAudioData(await invoke<ArrayBuffer>("say", { text }));
  try {
    let next = make(bits[0]);
    for (let i = 0; i < bits.length && !isOver; i++) {
      const buffer = await next;
      if (isOver) return;
      if (bits[i + 1]) {
        next = make(bits[i + 1]);
        next.catch(() => {}); // it is told when its turn comes
      }
      source = sound.createBufferSource();
      source.buffer = buffer;
      source.connect(sound.destination);
      const { promise, resolve } = Promise.withResolvers<unknown>();
      source.onended = resolve;
      source.start();
      show("playing");
      await promise;
    }
    if (!isOver) end();
  } catch (error) {
    if (isOver) return;
    end();
    show("", `Couldn't read it out: ${error}`);
  }
}

/** A button that has `said` read out; clicking it again stops that. */
export function speakButton(said: HTMLElement): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "speak";
  button.title = "Read it out";
  button.setAttribute("aria-label", "Read this message out");
  button.innerHTML = SPEAKER;
  button.addEventListener("click", () => {
    if (button.dataset.state) return hush?.();
    const bits = toSay(said);
    if (bits.length) readOut(bits, button);
  });
  return button;
}
