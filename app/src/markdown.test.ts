import { describe, it, expect, vi } from "vitest";
import { picturesLoaded, showMarkdown } from "./markdown";

const draw = vi.hoisted(() => vi.fn());
vi.mock("./diagram", async (all) => ({ ...(await all<object>()), draw })); // the engine needs a real browser

function show(source: string, openLink?: (url: string) => void) {
  const el = document.createElement("div");
  showMarkdown(el, source, { openLink });
  return el;
}

describe("showMarkdown", () => {
  it("formats what agents write", () => {
    const el = show("## Done\n\nIt **works** in `a<b>.ts`,\nsee *this*.\n\n- **Pick one:** x\n  - nested\n- [x] tested\n\n3. three\n\n| a | b |\n|---|--:|\n| 1 | **2** |\n\n> quoted\n\n```js\nif (a < b) {\n  go();\n}\n```");
    expect(el.querySelector("h4")?.textContent).toBe("Done");
    expect(el.querySelector("p strong")?.textContent).toBe("works");
    expect(el.querySelector("p code")?.textContent).toBe("a<b>.ts");
    expect(el.querySelector("p br")).not.toBeNull();
    expect(el.querySelector("li strong")?.textContent).toBe("Pick one:");
    expect(el.querySelector("li ul li")?.textContent).toBe("nested");
    expect(el.querySelector(".ma-md-task")?.textContent?.replace(/\s+/g, " ").trim()).toBe("☑ tested");
    expect(el.querySelector("ol")?.getAttribute("start")).toBe("3");
    expect([...el.querySelectorAll("td")].map((c) => c.textContent)).toEqual(["1", "2"]);
    expect(el.querySelector("blockquote")?.textContent).toBe("quoted");
    expect(el.querySelector("pre")?.textContent).toBe("if (a < b) {\n  go();\n}");
    expect(el.textContent).not.toContain("**");
  });

  it("never turns an agent's HTML into elements", () => {
    const el = show("<img src=x onerror=alert(1)> and <b>bold</b>\n\n<script>alert(1)</script>\n\n&lt;i&gt; &amp;amp; ![p](https://e.com/x.png)");
    expect(el.querySelector("img, b, script, i, iframe")).toBeNull();
    expect(el.textContent).toContain("<img src=x onerror=alert(1)> and <b>bold</b>");
    expect(el.textContent).toContain("<script>alert(1)</script>");
    expect(el.textContent).toContain("<i> &amp; [picture: p]");
  });

  it("opens web links, and only those", () => {
    const open = vi.fn();
    const el = show("[site](https://e.com/a) [bad](javascript:alert(1)) [file](src/a.ts) https://f.com", open);
    const links = [...el.querySelectorAll<HTMLElement>(".ma-md-link")];
    links.forEach((l) => l.click());
    expect(open.mock.calls).toEqual([["https://e.com/a"], ["https://f.com"]]);
    expect(el.querySelector("a")).toBeNull();
    expect(el.textContent).toBe("site bad file https://f.com");
  });

  it("finds web addresses in code, and leaves out what is around them", () => {
    const open = vi.fn();
    const source = "Runs at `http://localhost:5173/`, or localhost:3000.\n\n```\nsee (https://e.com/a_(b)), \"http://127.0.0.1:80/x?y=1\"\n```\n\n[`https://real.com`](https://other.com) `my.localhost:1` `http://`";
    const el = show(source, open);
    el.querySelectorAll<HTMLElement>(".ma-md-link").forEach((l) => l.click());
    expect(open.mock.calls.flat()).toEqual(["http://localhost:5173/", "http://localhost:3000", "https://e.com/a_(b)", "http://127.0.0.1:80/x?y=1", "https://other.com"]);
    expect(el.querySelector(".ma-md-link .ma-md-link")).toBeNull();
    expect(el.querySelector("pre")?.textContent).toBe("see (https://e.com/a_(b)), \"http://127.0.0.1:80/x?y=1\"");
  });

  it("links the files and folders that are there", async () => {
    const all = ["C:\\Git Repos\\Game", "D:/x.txt", "src/a b", "docs/guide.md"];
    const findPlace = vi.fn(async (text: string) => {
      const path = all.find((p) => text.startsWith(p));
      return path ? { path, length: path.length, isFolder: true } : null;
    });
    const showPlace = vi.fn();
    const el = document.createElement("div");
    const source = "It is in C:\\Git Repos\\Game and D:/x.txt now, not C:/gone or D:/x.txt. See `src/a b`, `and/or`, `word`, [the *guide*](docs/guide.md#top), [lost](no/x.md).";
    showMarkdown(el, source, { openLink: vi.fn(), findPlace, showPlace });
    await vi.waitFor(() => expect(el.querySelectorAll(".ma-md-link")).toHaveLength(5));
    expect([...el.querySelectorAll(".ma-md-link")].map((l) => l.textContent)).toEqual(["C:\\Git Repos\\Game", "D:/x.txt", "D:/x.txt", "src/a b", "the guide"]);
    expect(el.textContent).toBe("It is in C:\\Git Repos\\Game and D:/x.txt now, not C:/gone or D:/x.txt. See src/a b, and/or, word, the guide, lost.");
    el.querySelectorAll<HTMLElement>(".ma-md-link").forEach((l) => l.click());
    expect(showPlace.mock.calls.flat()).toEqual(["C:\\Git Repos\\Game", "D:/x.txt", "D:/x.txt", "src/a b", "docs/guide.md"]);
    expect(findPlace.mock.calls.flat()).not.toContain("word");
  });

  it("drops OMP's block fences, but not inside code", () => {
    const el = show(":::note Watch out\nHot.\n:::\n\n```\n:::kept\n```");
    expect(el.querySelector("strong")?.textContent).toBe("Watch out");
    expect(el.querySelector("pre")?.textContent).toBe(":::kept");
    expect(el.querySelector("p")?.textContent).not.toContain(":::");
  });

  it("draws diagrams, and shows the words of one that can't be drawn", async () => {
    draw.mockImplementation(async (words: string) => { if (words === "bad") throw new Error("no"); return "data:image/svg+xml;base64,eA=="; });
    const el = document.createElement("div");
    const viewPicture = vi.fn();
    showMarkdown(el, "```mermaid\na-->b\n```\n\n```mermaid\nbad\n```\n\n```svg\n<svg onload=\"x()\"></svg>\n```", { viewPicture });
    await picturesLoaded(el);
    const [diagram, svg] = el.querySelectorAll("img");
    expect(diagram.getAttribute("src")).toBe("data:image/svg+xml;base64,eA==");
    diagram.closest("button")!.click();
    expect(viewPicture).toHaveBeenCalledWith("data:image/svg+xml;base64,eA==", diagram);
    expect(el.querySelector("pre")!.textContent).toBe("bad");
    expect(svg.getAttribute("src")).toMatch(/^data:image\/svg/); // only ever as a picture, which can't run anything
    expect(el.querySelector("svg")).toBeNull();
  });

  it("shows pictures from this PC, and only links the web's", async () => {
    HTMLImageElement.prototype.decode = async () => {};
    const el = document.createElement("div");
    const loadPicture = vi.fn(async (path: string) => {
      if (path.includes("missing")) throw new Error("no");
      return "blob:x";
    });
    const openLink = vi.fn();
    const viewPicture = vi.fn();
    showMarkdown(el, `Look:\n\n<img src="C:/a b/1.png" alt="the &quot;box&quot;" width="420">\n**Next**\n\n![two](shots/my%20shot.png) ![gone](missing.png)\n\n![web](https://e.com/t.png) <img src='http://e.com/u.png'>`, { loadPicture, openLink, viewPicture });
    await picturesLoaded(el);
    expect(loadPicture.mock.calls.map((c) => c[0])).toEqual(["C:/a b/1.png", "shots/my shot.png", "missing.png"]);
    const shown = [...el.querySelectorAll("img")];
    expect(shown.map((i) => i.alt)).toEqual(['the "box"', "two"]);
    expect(shown.every((i) => i.src.startsWith("blob:"))).toBe(true);
    shown[1].click();
    expect(viewPicture.mock.calls).toEqual([["shots/my shot.png", shown[1]]]);
    expect(el.querySelector("strong")?.textContent).toBe("Next");
    expect(el.textContent).toContain("[picture: gone]");
    expect(el.textContent).not.toContain("<img");
    el.querySelectorAll<HTMLElement>(".ma-md-link").forEach((l) => l.click());
    expect(openLink.mock.calls).toEqual([["https://e.com/t.png"], ["http://e.com/u.png"]]);
  });

  it("copes with unfinished Markdown", () => {
    for (const source of ["", "**", "```", "| a |", "- ", "[x](", "\n\n\n"]) expect(() => show(source)).not.toThrow();
  });
});
