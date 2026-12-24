import "./link-menu.css";

/** Right-clicking a link of this page offers to open it, in the browser or in Explorer, or to copy it. */
export function linkMenu(open: (url: string) => void, showPlace: (path: string) => void, tell: (text: string, failed?: boolean) => void): void {
  const menu = Object.assign(document.createElement("div"), { className: "link-menu", hidden: true });
  menu.setAttribute("role", "menu");
  const where = Object.assign(document.createElement("div"), { className: "link-where" });
  let to = "";
  let isPlace = false;
  const choice = (textContent: string, act: () => void) => {
    const button = Object.assign(document.createElement("button"), { type: "button", textContent });
    button.setAttribute("role", "menuitem");
    button.addEventListener("click", () => {
      menu.hidden = true;
      act();
    });
    return button;
  };
  const first = choice("", () => (isPlace ? showPlace : open)(to));
  const copy = choice("", () => {
    navigator.clipboard.writeText(to).then(() => tell(isPlace ? "Path copied" : "Link copied"), () => tell("Couldn't copy it", true));
  });
  menu.append(where, first, copy);
  document.body.append(menu);

  document.addEventListener("contextmenu", (e) => {
    const link = (e.target as Element).closest<HTMLElement>(".ma-md-link");
    if (!link) return;
    e.preventDefault();
    where.textContent = to = link.title; // where it really goes, whatever its words say
    const { place } = link.dataset;
    isPlace = !!place;
    first.textContent = place === "folder" ? "Open folder" : place ? "Show in folder" : "Open in browser";
    copy.textContent = isPlace ? "Copy path" : "Copy link";
    menu.hidden = false;
    const at = (mouse: number, size: number, room: number) => `${Math.max(4, Math.min(mouse, room - size - 4))}px`;
    menu.style.left = at(e.clientX, menu.offsetWidth, window.innerWidth);
    menu.style.top = at(e.clientY, menu.offsetHeight, window.innerHeight);
    first.focus();
  });
  const close = (e: Event) => { if (!menu.contains(e.target as Node)) menu.hidden = true; };
  document.addEventListener("pointerdown", close);
  document.addEventListener("wheel", close, { passive: true });
  window.addEventListener("blur", () => { menu.hidden = true; });
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape" || menu.hidden) return;
    menu.hidden = true;
    e.stopPropagation(); // the chat stays open
  }, true);
}
