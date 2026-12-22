// Sub-page navigation for the settings panel. The panel root carries data-view
// ("home" or a page id); the matching .sp-view[data-page] gets .sp-active and CSS
// slides it in over home (home is the base layer and never gets .sp-active).
// Pure DOM — no Tauri imports — so it is unit-testable; settings.ts wires events.
export function navigateTo(panel: HTMLElement, page: string): void {
  if (!panel.querySelector(`.sp-view[data-page="${page}"]`)) return;
  panel.dataset.view = page;
  for (const row of panel.querySelectorAll<HTMLElement>("[data-nav]")) {
    if (row.dataset.nav === page) row.setAttribute("aria-current", "page");
    else row.removeAttribute("aria-current");
  }
  panel.querySelectorAll<HTMLElement>(".sp-view").forEach((v) => {
    v.classList.toggle("sp-active", v.dataset.page === page && page !== "home");
  });
}

export function goBack(panel: HTMLElement): void {
  navigateTo(panel, "home");
}
