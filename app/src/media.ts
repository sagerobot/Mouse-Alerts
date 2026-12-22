import "./media.css";
import { invoke } from "@tauri-apps/api/core";

/** `Media` in the `foreground` crate. */
type Media = { app: string; title: string; artist: string; playing: boolean; site: string | null };

const LOGOS: Record<string, string> = {
  youtube: `<svg viewBox="0 0 24 24"><rect x="1" y="4.5" width="22" height="15" rx="4.5" fill="#f03"/><path d="M9.8 8.6v6.8l5.9-3.4z" fill="#fff"/></svg>`,
  spotify: `<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="11" fill="#1ed760"/><path d="M6.2 9c4-1.2 8.4-.8 11.8 1.2M6.8 12.3c3.3-.9 6.8-.5 9.6 1.1M7.3 15.4c2.7-.7 5.4-.4 7.7.9" fill="none" stroke="#0b0b0b" stroke-width="1.7" stroke-linecap="round"/></svg>`,
  twitch: `<svg viewBox="0 0 24 24"><path d="M5 2 2.5 6v13.5H7V22l3-2.5h3.5L21 13V2z" fill="#9146ff"/><path d="M11 7v5M16 7v5" stroke="#fff" stroke-width="2"/></svg>`,
  netflix: `<svg viewBox="0 0 24 24"><rect x="1" y="1" width="22" height="22" rx="5" fill="#0b0b0b"/><path d="M8.5 19V5l7 14V5" fill="none" stroke="#e50914" stroke-width="2.8"/></svg>`,
};
const NOTE = `<svg viewBox="0 0 24 24"><path d="M9 17.5V5l10-2v12.5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/><circle cx="6.5" cy="17.5" r="2.5" fill="currentColor"/><circle cx="16.5" cy="15.5" r="2.5" fill="currentColor"/></svg>`;
const PAUSE = `<svg viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="5" width="4" height="14" rx="1.2"/><rect x="14" y="5" width="4" height="14" rx="1.2"/></svg>`;
const PLAY = `<svg viewBox="0 0 24 24" fill="currentColor"><path d="M7.5 5.2v13.6a1 1 0 0 0 1.5.8l11-6.8a1 1 0 0 0 0-1.6l-11-6.8a1 1 0 0 0-1.5.8z"/></svg>`;
/** An app says a moment later that it paused. */
const SETTLE_MS = 700;

/** Keep `button` showing what plays; clicking it pauses that, or goes on. Call the result every second or so. */
export function mediaButton(button: HTMLButtonElement): () => Promise<void> {
  button.innerHTML = `<span class="logo"></span><span class="play"></span>`;
  const [logo, play] = button.children;
  let media: Media | null = null;
  let logoOf = "";
  let clicked = 0;

  function draw(): void {
    button.hidden = !media;
    if (!media) return;
    play.innerHTML = media.playing ? PAUSE : PLAY;
    button.classList.toggle("playing", media.playing);
    button.title = `${media.playing ? "Pause" : "Play"}: ${[media.title, media.artist].filter(Boolean).join(" · ")}`;
    button.setAttribute("aria-label", button.title);
  }

  /** The logo of the site, or else the icon of the program. */
  async function drawLogo({ app, site }: Media): Promise<void> {
    const key = site ?? app;
    if (key === logoOf) return;
    logoOf = key;
    logo.innerHTML = (site && LOGOS[site]) || NOTE;
    if (site) return;
    const pixels = await invoke<ArrayBuffer>("media_icon", { app }).catch(() => undefined);
    if (!pixels || key !== logoOf) return;
    const size = Math.sqrt(pixels.byteLength / 4);
    const icon = Object.assign(document.createElement("canvas"), { width: size, height: size });
    icon.getContext("2d")!.putImageData(new ImageData(new Uint8ClampedArray(pixels), size), 0, 0);
    logo.replaceChildren(icon);
  }

  button.addEventListener("mousedown", (e) => e.preventDefault()); // the message field keeps the keyboard
  button.addEventListener("click", () => {
    if (!media) return;
    invoke("play_or_pause", { player: media.app });
    media = { ...media, playing: !media.playing };
    clicked = Date.now();
    draw();
  });

  return async () => {
    const now = await invoke<Media | null>("now_playing").catch(() => null);
    if (Date.now() - clicked < SETTLE_MS) return;
    media = now;
    draw();
    if (now) await drawLogo(now);
  };
}
