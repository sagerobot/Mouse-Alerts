import engine from "mermaid/dist/mermaid.min.js?url";

/** A drawing an agent describes in words (Mermaid), as `pictures` of a question carry it: this, and the words in base64. */
export const DIAGRAM = "data:text/x-mermaid;base64,";

/** Drawing one takes well under a second, after about one for the engine to load. */
const LONGEST_MS = 15_000;

const base64 = (text: string) => btoa(Array.from(new TextEncoder().encode(text), (byte) => String.fromCharCode(byte)).join(""));

export function wordsOf(source: string): string {
  return new TextDecoder().decode(Uint8Array.from(atob(source.slice(DIAGRAM.length)), (c) => c.charCodeAt(0)));
}

export const svgUrl = (svg: string) => `data:image/svg+xml;base64,${base64(svg)}`;

/** What is drawn already, by the words and whether for a dark page: messages are shown anew all the time. */
const drawn = new Map<string, Promise<string>>();
export const ready = new Map<string, string>();

function isDark(): boolean {
  const probe = document.body.appendChild(Object.assign(document.createElement("i"), { style: "display:none;color:var(--ma-bg-solid)" }));
  const [r = 0, g = 0, b = 0] = getComputedStyle(probe).color.match(/[\d.]+/g)?.map(Number) ?? [];
  probe.remove();
  return r * 0.3 + g * 0.6 + b * 0.1 < 128;
}

const keyOf = (words: string) => `${isDark() ? "dark" : "light"} ${words}`;

/** The picture of `words`, if it was drawn before. */
export const known = (words: string) => ready.get(keyOf(words));

/** Draw `words`. Resolves to the picture as a URL; rejects when they don't make one. */
export function draw(words: string): Promise<string> {
  const key = keyOf(words);
  let drawing = drawn.get(key);
  if (!drawing) {
    drawing = render(words, key.startsWith("dark")).then((svg) => {
      const url = svgUrl(sized(svg));
      ready.set(key, url);
      return url;
    });
    drawn.set(key, drawing);
  }
  return drawing;
}

type Drawn = { id: number; svg?: string; error?: string };
let frame: Promise<Window> | undefined;
let count = 0;

/**
 * Where the drawing is done. An agent wrote the words, and this page can approve commands, so it happens in a frame that is cut
 * off: a page of nobody, which can't reach this one, the app or the internet. Only the finished picture comes back.
 */
function studio(): Promise<Window> {
  if (frame) return frame;
  const { promise, resolve, reject } = Promise.withResolvers<Window>();
  const at = new URL(engine, location.href);
  const page = document.createElement("iframe");
  page.setAttribute("sandbox", "allow-scripts");
  page.setAttribute("aria-hidden", "true");
  page.tabIndex = -1;
  page.style.cssText = "position:fixed;left:-3000px;top:0;width:1400px;height:1000px;border:0;visibility:hidden";
  page.srcdoc = `<!doctype html><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline' ${at.origin}; style-src 'unsafe-inline'; img-src data:">
<body><script>if (window.chrome) delete chrome.webview; // the line to the app, which WebView2 puts in every frame</script>
<script src="${at.href}"></script><script>
addEventListener("message", async ({ data }) => {
  let answer;
  try {
    mermaid.initialize({ startOnLoad: false, securityLevel: "strict", theme: data.dark ? "dark" : "default", fontFamily: "Segoe UI, sans-serif", htmlLabels: false, flowchart: { htmlLabels: false } });
    answer = { svg: (await mermaid.render("drawing" + data.id, data.words)).svg };
  } catch (error) {
    answer = { error: String(error) };
  }
  parent.postMessage({ id: data.id, ...answer }, "*");
});
</script></body>`;
  page.addEventListener("load", () => resolve(page.contentWindow!), { once: true });
  window.setTimeout(() => reject(new Error("The drawing engine didn't start.")), LONGEST_MS);
  document.body.append(page);
  return (frame = promise);
}

async function render(words: string, dark: boolean): Promise<string> {
  const studioWindow = await studio();
  const id = ++count;
  const { promise, resolve, reject } = Promise.withResolvers<string>();
  const heard = ({ source, data }: MessageEvent<Drawn>) => {
    if (source !== studioWindow || data?.id !== id) return;
    if (typeof data.svg === "string") resolve(data.svg);
    else reject(new Error(data.error));
  };
  const late = window.setTimeout(() => reject(new Error("It took too long to draw.")), LONGEST_MS);
  addEventListener("message", heard);
  studioWindow.postMessage({ id, words, dark }, "*");
  return promise.finally(() => {
    removeEventListener("message", heard);
    clearTimeout(late);
  });
}

/** `svg` with its real size, which a picture needs. It is only read here, never put in the page. */
function sized(svg: string): string {
  const all = new DOMParser().parseFromString(svg, "image/svg+xml");
  const root = all.documentElement as unknown as SVGSVGElement;
  const [, , width, height] = (root.getAttribute("viewBox") ?? "").split(/[\s,]+/).map(Number);
  if (root.nodeName !== "svg" || !width || !height) throw new Error("That is no drawing.");
  root.setAttribute("width", String(Math.ceil(width)));
  root.setAttribute("height", String(Math.ceil(height)));
  root.style.removeProperty("max-width"); // its colors are in there too
  return new XMLSerializer().serializeToString(all);
}
