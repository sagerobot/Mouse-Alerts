import { lexer, type Token, type Tokens } from "marked";
import { DIAGRAM, draw, known, svgUrl, wordsOf } from "./diagram";

/** An agent's message as Markdown tokens. */
export function parse(source: string): Token[] {
  return lexer(plainBlocks(source), { gfm: true, breaks: true });
}

/** A file or folder on this PC that a text begins with: `Place` in `places.rs`. */
export type Place = { path: string; length: number; isFolder: boolean };

export type MessageHandlers = {
  /** Open a web page. */
  openLink?: (url: string) => void;
  /** Find what a text begins with, if that is there. */
  findPlace?: (text: string) => Promise<Place | null>;
  /** Show it in Explorer. */
  showPlace?: (path: string) => void;
  /** Get a picture file from this PC as a URL to show. Rejects when it can't be shown. */
  loadPicture?: (path: string) => Promise<string>;
  /** Pop a picture out of the box, starting from the element it is shown in. */
  viewPicture?: (path: string, from: HTMLElement) => void;
  /** The message may have become taller. */
  resized?: () => void;
};

/**
 * Show an agent's Markdown in `target`. The page can approve commands, so nothing an agent writes is
 * ever parsed as HTML: every element is built here, and HTML in the text shows as the text it is.
 */
export function showMarkdown(target: HTMLElement, source: string, handlers: MessageHandlers = {}): void {
  loading.delete(target);
  pending = [];
  const tokens = parse(source);
  target.replaceChildren(...tokens.flatMap((t) => block(t, handlers)));
  if (pending.length) loading.set(target, Promise.all(pending));
}

const loading = new WeakMap<HTMLElement, Promise<unknown>>();
let pending: Promise<void>[] = [];

/** Resolves once the pictures in `target` are in place; undefined when it has none. */
export function picturesLoaded(target: HTMLElement): Promise<unknown> | undefined {
  return loading.get(target);
}

/** A local picture. Web ones are only linked: fetching one would let an agent's text phone home. */
export function picture(source: string, words: string, on: MessageHandlers): Node {
  const label = `[picture: ${words || source}]`;
  if (/^https?:/i.test(source)) return link(source, [label], on);
  if (source.startsWith(DIAGRAM)) return diagram(wordsOf(source), on);
  if (/^data:image\//i.test(source)) return drawing(source, words, on);
  const place = make("span", [label], "ma-md-aside");
  if (on.loadPicture) pending.push(on.loadPicture(source).then(async (url) => {
    const img = document.createElement("img");
    img.alt = words;
    img.src = url;
    await img.decode().finally(() => URL.revokeObjectURL(url));
    const button = make("button", [img], "ma-md-picture");
    button.title = "See it bigger";
    button.addEventListener("click", () => on.viewPicture?.(source, img));
    place.replaceWith(button);
    on.resized?.();
  }).catch(() => {})); // its description stays
  return place;
}

/** A picture that came with the text itself. */
function drawing(url: string, words: string, on: MessageHandlers): HTMLElement {
  const img = Object.assign(document.createElement("img"), { src: url, alt: words });
  // One that doesn't say how big it is would be shown with no width at all.
  img.addEventListener("load", () => { if (!img.width) img.width = img.naturalWidth; on.resized?.(); });
  if (!on.viewPicture) return make("span", [img], "ma-md-picture ma-md-drawn");
  const button = make("button", [img], "ma-md-picture");
  button.title = "See it bigger";
  button.addEventListener("click", () => on.viewPicture?.(url, img));
  return button;
}

/** A Mermaid diagram; its words, if they don't make one. */
function diagram(words: string, on: MessageHandlers): Node {
  const before = known(words);
  if (before) return drawing(before, "diagram", on);
  const place = make("span", ["[drawing a diagram…]"], "ma-md-aside");
  pending.push(draw(words).then((url) => place.replaceWith(drawing(url, "diagram", on)), () => place.replaceWith(make("pre", [make("code", [words])])))
    .then(() => on.resized?.()));
  return place;
}

function link(url: string, words: (Node | string)[], on: MessageHandlers): Node {
  const button = make("button", words, "ma-md-link");
  button.title = url;
  button.addEventListener("click", () => on.openLink?.(url));
  return button;
}

/** `words` becomes a link once what they name is found; until then, and if it isn't there, they stay as they are. */
function place(words: string, on: MessageHandlers, name = words): Node | string {
  if (!on.findPlace) return words;
  const span = make("span", [words]);
  on.findPlace(name).then((found) => {
    if (!found) return void (name === words && ROOT.test(words) && span.replaceWith(words.slice(0, 3), ...withPlaces(words.slice(3), on)));
    const length = name === words ? found.length : words.length;
    const button = make("button", [words.slice(0, length)], "ma-md-link");
    button.title = found.path;
    button.dataset.place = found.isFolder ? "folder" : "file";
    button.addEventListener("click", () => on.showPlace?.(found.path));
    span.replaceWith(button, ...withPlaces(words.slice(length), on));
    on.resized?.(); // a link breaks the line differently
  }, console.error);
  return span;
}

const ROOT = /^[a-z]:[\\/]/i;
/** From a drive on, to the end of the line: only what is there can tell where a path with spaces ends. */
const PATHS = /(?<![\w\\/])[a-z]:[\\/][^\n<>"|?*`]*/i;

function withPlaces(text: string, on: MessageHandlers): (Node | string)[] {
  const found = on.findPlace && text.match(PATHS);
  if (!found) return text ? [text] : [];
  const end = found.index! + found[0].length;
  return [text.slice(0, found.index), place(found[0], on), ...withPlaces(text.slice(end), on)].filter((part) => part !== "");
}

const ADDRESS = /(?:\bhttps?:\/\/|(?<![\w./@-])(?:localhost|127\.0\.0\.1):\d+)[^\s<>"'`\\]*/gi;

/** `text` with the web addresses in it, and the places on this PC, as links: also where Markdown makes none, as in code. */
export function withLinks(text: string, on: MessageHandlers): (Node | string)[] {
  if (!on.openLink) return [text];
  const parts: (Node | string)[] = [];
  let end = 0;
  for (const { 0: found, index } of text.matchAll(ADDRESS)) {
    let address = found.replace(/[.,;:!?*]+$/, "");
    // The bracket around it isn't part of it, but one that opens in it is.
    while (/[)\]}]$/.test(address) && address.split(/[([{]/).length < address.split(/[)\]}]/).length) address = address.slice(0, -1).replace(/[.,;:!?*]+$/, "");
    if (/^https?:\/\/$/i.test(address)) continue;
    parts.push(text.slice(end, index), link(/^http/i.test(address) ? address : `http://${address}`, [address], on));
    end = index + address.length;
  }
  return [...parts, text.slice(end)].flatMap((part) => (typeof part === "string" ? withPlaces(part, on) : [part]));
}

/** Code within a line that has a slash can be a path from the folder of the chat. */
function code(text: string, on: MessageHandlers): (Node | string)[] {
  const parts = withLinks(text, on);
  return parts.length === 1 && parts[0] === text && /[\\/]/.test(text) ? [place(text, on)] : parts;
}

/** HTML shows as text, except for `<img>`: agents use it for screenshots. */
function html(text: string, on: MessageHandlers): Node[] {
  return text.split(/(<img\s[^>]*>)/i).filter((part) => part.trim()).map((part) => {
    const attribute = (name: string) => decode(part.match(new RegExp(`\\s${name}\\s*=\\s*(?:"([^"]*)"|'([^']*)')`, "i"))?.slice(1).find((v) => v !== undefined) ?? "");
    const source = /^<img\s/i.test(part) && attribute("src");
    return source ? picture(source, attribute("alt"), on) : document.createTextNode(part);
  });
}

/** OMP's `:::note Title` blocks: keep the title, drop the fences. */
function plainBlocks(source: string): string {
  let code = "";
  return source.split("\n").map((line) => {
    const fence = line.match(/^\s*(`{3,}|~{3,})/)?.[1];
    if (fence && !code) code = fence;
    else if (fence?.startsWith(code)) code = "";
    if (code || fence) return line;
    if (/^\s*<img\s[^>]*>\s*$/i.test(line)) return `\n${line}\n`; // or Markdown right after it stays raw
    const title = line.match(/^\s*:{3,}\s*[\w-]*\s*(.*)$/)?.[1];
    return title === undefined ? line : title && `\n**${title}**\n`;
  }).join("\n");
}

/** Without this a picture of it stays empty; agents leave it out. */
const withSpace = (svg: string) => (/^\s*<svg\b[^>]*\sxmlns=/i.test(svg) ? svg : svg.replace(/<svg\b/i, '<svg xmlns="http://www.w3.org/2000/svg"'));

function make(tag: string, children: (Node | string)[], className = ""): HTMLElement {
  const e = document.createElement(tag);
  if (className) e.className = className;
  e.append(...children);
  return e;
}

function block(token: Token, on: MessageHandlers): Node[] {
  const t = token as Tokens.Generic;
  switch (t.type) {
    case "space": case "def": return [];
    case "heading": return [make(`h${Math.min(6, t.depth + 2)}`, inline(t.tokens, on))];
    case "paragraph": return [make("p", inline(t.tokens, on))];
    case "hr": return [make("hr", [])];
    case "blockquote": return [make("blockquote", (t.tokens ?? []).flatMap((x) => block(x, on)))];
    case "code":
      if (t.lang === "mermaid") return [make("div", [diagram(t.text, on)])];
      // As a picture it can't run anything, or load anything.
      if (t.lang === "svg" && /^\s*<svg\b[\s\S]*<\/svg>\s*$/i.test(t.text)) return [make("div", [drawing(svgUrl(withSpace(t.text)), "drawing", on)])];
      return [make("pre", [make("code", withLinks(t.text, on))])];
    case "list": {
      const list = make(t.ordered ? "ol" : "ul", (t as Tokens.List).items.map((item) =>
        make("li", [...(item.task ? [item.checked ? "☑ " : "☐ "] : []), ...item.tokens.flatMap((x) => block(x, on))],
          item.task ? "ma-md-task" : "")));
      if (t.ordered && t.start > 1) list.setAttribute("start", String(t.start));
      return [list];
    }
    case "table": {
      const { header, rows } = t as Tokens.Table;
      const row = (tag: string, cells: Tokens.TableCell[]) => make("tr", cells.map((c) => {
        const cell = make(tag, inline(c.tokens, on));
        if (c.align) cell.style.textAlign = c.align;
        return cell;
      }));
      const table = make("table", [make("thead", [row("th", header)]), make("tbody", rows.map((r) => row("td", r)))]);
      return [make("div", [table], "ma-md-table")];
    }
    case "checkbox": return [];
    default: return inline([token], on);
  }
}

function inline(tokens: Token[] | undefined, on: MessageHandlers): Node[] {
  return (tokens ?? []).flatMap((token): Node[] => {
    const t = token as Tokens.Generic;
    switch (t.type) {
      case "strong": case "em": case "del": return [make(t.type, inline(t.tokens, on))];
      case "codespan": return [make("code", code(t.text, on))];
      case "br": return [make("br", [])];
      case "image": return [picture(plainPath(t.href), t.text, on)];
      case "html": return html(t.text, on);
      case "checkbox": return [];
      case "link": {
        const words = inline(t.tokens, { ...on, openLink: undefined, findPlace: undefined }); // no link in a link
        if (/^https?:\/\//i.test(t.href)) return [link(t.href, words, on)];
        if (!on.findPlace) return words;
        const linked = place(words.map((w) => w.textContent).join(""), on, plainPath(t.href).replace(/#.*$/, ""));
        return [typeof linked === "string" ? document.createTextNode(linked) : linked];
      }
      case "text": return t.tokens ? inline(t.tokens, on) : withLinks(decode(t.text), on).map((part) => typeof part === "string" ? document.createTextNode(part) : part);
      default: return [document.createTextNode(t.text ?? t.raw)];
    }
  });
}

const decoder = document.createElement("textarea");
function decode(text: string): string {
  return text.replace(/&(?:#\w+|\w+);/g, (entity) => {
    decoder.innerHTML = entity;
    return decoder.value;
  });
}

/** Markdown writes a space in a path as %20. */
function plainPath(href: string): string {
  try {
    return decodeURI(href);
  } catch {
    return href;
  }
}
