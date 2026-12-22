// Whether another window came in front of the chat because the user went there, or by itself: an agent that opens a page in
// the browser, say.

/** After a click on something in the chat that opens a window, or a key to switch windows, one that comes is no surprise. */
const OPENS_MS = 5000;
const SWITCH_MS = 1000;
/** A program that insists gets its way: this many times within so long. */
const MOST = 3;
const INSISTS_MS = 5000;

export class Stay {
  private opened = -Infinity;
  private switched = -Infinity;
  private taken: number[] = [];

  /** The user pressed something in the chat. */
  pressed(target: EventTarget | null, now: number): void {
    this.opened = target instanceof Element && target.closest("a, button") ? now : -Infinity;
  }

  key(key: string, now: number): void {
    if (key === "Alt" || key === "Meta") this.switched = now;
    else this.opened = -Infinity; // back to typing
  }

  /** Another window came in front. True if the chat should take its place back. */
  isTaken(byUser: boolean, now: number): boolean {
    if (byUser || now - this.opened < OPENS_MS || now - this.switched < SWITCH_MS) return false;
    this.taken = this.taken.filter((at) => now - at < INSISTS_MS);
    if (this.taken.length >= MOST) return false;
    this.taken.push(now);
    return true;
  }
}
