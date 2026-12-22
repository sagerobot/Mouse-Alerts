import { lexer, type Token, type Tokens } from "marked";

/** An agent's message as Markdown tokens. */
export function parse(source: string): Token[] {
  return lexer(plainBlocks(source), { gfm: true, breaks: true });
}

export type MessageHandlers = {
  /** Open a web page. */
  openLink?: (url: string) => void;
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
  if (/^data:image\//i.test(source)) {
    const drawn = Object.assign(document.createElement("img"), { src: source, alt: words });
    return make("span", [drawn], "ma-md-picture ma-md-drawn");
  }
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

function link(url: string, words: (Node | string)[], on: MessageHandlers): Node {
  const button = make("button", words, "ma-md-link");
  button.title = url;
  button.addEventListener("click", () => on.openLink?.(url));
  return button;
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

const DRAWINGS = ["mermaid", "svg"];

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
      return DRAWINGS.includes(t.lang) ? [make("p", ["[drawing, shown in the terminal]"], "ma-md-aside")]
        : [make("pre", [make("code", [t.text])])];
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
      case "codespan": return [make("code", [t.text])];
      case "br": return [make("br", [])];
      case "image": return [picture(plainPath(t.href), t.text, on)];
      case "html": return html(t.text, on);
      case "checkbox": return [];
      case "link": {
        const words = inline(t.tokens, on);
        return /^https?:\/\//i.test(t.href) ? [link(t.href, words, on)] : words;
      }
      case "text": return t.tokens ? inline(t.tokens, on) : [document.createTextNode(decode(t.text))];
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
