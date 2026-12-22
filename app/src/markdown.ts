import { lexer, type Token, type Tokens } from "marked";

/**
 * Show an agent's Markdown in `target`. The page can approve commands, so nothing an agent writes is
 * ever parsed as HTML: every element is built here, and HTML in the text shows as the text it is.
 */
export function showMarkdown(target: HTMLElement, source: string, openLink?: (url: string) => void): void {
  const tokens = lexer(plainBlocks(source), { gfm: true, breaks: true });
  target.replaceChildren(...tokens.flatMap((t) => block(t, openLink)));
}

/** OMP's `:::note Title` blocks: keep the title, drop the fences. */
function plainBlocks(source: string): string {
  let code = "";
  return source.split("\n").map((line) => {
    const fence = line.match(/^\s*(`{3,}|~{3,})/)?.[1];
    if (fence && !code) code = fence;
    else if (fence?.startsWith(code)) code = "";
    if (code || fence) return line;
    const title = line.match(/^\s*:{3,}\s*[\w-]*\s*(.*)$/)?.[1];
    return title === undefined ? line : title && `\n**${title}**\n`;
  }).join("\n");
}

const DRAWINGS = ["mermaid", "svg"];

type OpenLink = ((url: string) => void) | undefined;

function make(tag: string, children: (Node | string)[], className = ""): HTMLElement {
  const e = document.createElement(tag);
  if (className) e.className = className;
  e.append(...children);
  return e;
}

function block(token: Token, open: OpenLink): Node[] {
  const t = token as Tokens.Generic;
  switch (t.type) {
    case "space": case "def": return [];
    case "heading": return [make(`h${Math.min(6, t.depth + 2)}`, inline(t.tokens, open))];
    case "paragraph": return [make("p", inline(t.tokens, open))];
    case "hr": return [make("hr", [])];
    case "blockquote": return [make("blockquote", (t.tokens ?? []).flatMap((x) => block(x, open)))];
    case "code":
      return DRAWINGS.includes(t.lang) ? [make("p", ["[drawing, shown in the terminal]"], "ma-md-aside")]
        : [make("pre", [make("code", [t.text])])];
    case "list": {
      const list = make(t.ordered ? "ol" : "ul", (t as Tokens.List).items.map((item) =>
        make("li", [...(item.task ? [item.checked ? "☑ " : "☐ "] : []), ...item.tokens.flatMap((x) => block(x, open))],
          item.task ? "ma-md-task" : "")));
      if (t.ordered && t.start > 1) list.setAttribute("start", String(t.start));
      return [list];
    }
    case "table": {
      const { header, rows } = t as Tokens.Table;
      const row = (tag: string, cells: Tokens.TableCell[]) => make("tr", cells.map((c) => {
        const cell = make(tag, inline(c.tokens, open));
        if (c.align) cell.style.textAlign = c.align;
        return cell;
      }));
      const table = make("table", [make("thead", [row("th", header)]), make("tbody", rows.map((r) => row("td", r)))]);
      return [make("div", [table], "ma-md-table")];
    }
    case "checkbox": return [];
    default: return inline([token], open);
  }
}

function inline(tokens: Token[] | undefined, open: OpenLink): Node[] {
  return (tokens ?? []).flatMap((token): Node[] => {
    const t = token as Tokens.Generic;
    switch (t.type) {
      case "strong": case "em": case "del": return [make(t.type, inline(t.tokens, open))];
      case "codespan": return [make("code", [t.text])];
      case "br": return [make("br", [])];
      case "image": return [make("span", [`[picture: ${t.text || t.href}]`], "ma-md-aside")];
      case "checkbox": return [];
      case "link": {
        const words = inline(t.tokens, open);
        if (!open || !/^https?:\/\//i.test(t.href)) return words;
        const link = make("button", words, "ma-md-link");
        link.title = t.href;
        link.addEventListener("click", () => open(t.href));
        return [link];
      }
      case "text": return t.tokens ? inline(t.tokens, open) : [document.createTextNode(decode(t.text))];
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
