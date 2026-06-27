# Handoff — feat/attention-visuals (2026-06-26)

Quick status note to resume on another machine. Delete once merged.

## Where things stand

**Branch:** `feat/attention-visuals` (branched from `main` @ `452590d`). All work committed; tree clean.
**No git remote** is configured on this repo — move it by syncing the folder, or add a remote
(`git remote add origin <url>` then `git push -u origin feat/attention-visuals`).

### Feature 1 — Standardized buttons + attention-grabbing box (BUILT on this branch)
Implemented test-first across 6 commits (`452590d..HEAD`), each task reviewed; opus whole-branch
review = "ready to merge". Automated verification green:
- `npm test` 15/15, `npx tsc --noEmit` exit 0, `npm run build` exit 0.

What it does (see spec `docs/superpowers/specs/2026-06-26-mouse-alerts-attention-visuals-design.md`,
plan `docs/superpowers/plans/2026-06-26-mouse-alerts-attention-visuals.md`):
1. **Buttons:** OK/`ma-btn-ask` now has a real neutral fill matching Deny + hover/active (fixes the
   fill-less contrast bug). New `--ma-neutral-bg/-fg` vars.
2. **Stage margin:** transparent 16px margin around the box so shadow/glow/overshoot aren't clipped
   (`layout.ts` `STAGE`/`windowSizeForBox`; `theme.css` body padding; `tauri.conf.json` box width 372).
3. **Entrance pop:** `@keyframes ma-pop` scale-overshoot; reduced-motion → plain fade.
4. **Rotating edge gradient:** `@property --ma-angle` + `.ma-box::before` conic-gradient border (calm
   blue normal; hotter+faster red for `.ma-danger`, replacing the old static outline); reduced-motion
   stops rotation. Glow via `--ma-glow`/`--ma-glow-danger`.

### ⚠️ OPEN: visuals need another pass (NOT merged for this reason)
User feedback after seeing it run: **"the visuals are different but not really what I want."**
Specifics not yet captured — gather them next session before iterating. The current direction is a
rotating conic-gradient border + scale pop-in; the button-contrast fix (part 1) is likely fine and
could be kept/merged independently of the border/animation rework. Do NOT merge as-is until the look
is signed off.

### Feature 2 — Pause video on terminal-bound alerts (DESIGNED, not built)
Spec only: `docs/superpowers/specs/2026-06-26-mouse-alerts-pause-video-design.md`. New `media` crate
(Windows SMTC) to pause the active video (not music) on waiting/question alerts, with a ▶ "keep
watching" button on the box. Sequenced AFTER feature 1 (its ▶ button reuses the standardized button
styles). No code yet.

## Resume checklist (on the laptop)
1. `git checkout feat/attention-visuals`
2. `cd app && npm install` (the branch added `@types/node`; node_modules won't sync).
3. Iterate on the look. Run it: stop any running `app.exe` (autostart daemon owns the pipe), then
   `cd app && npm run tauri dev`. The box is **suppressed while the project's VS Code window is
   focused** — focus another window to see alerts. Trigger via turn-end ("waiting" box) or a tool
   approval. Rebuild the installed daemon with `npm run tauri build` (never bare `cargo build`).
4. When the look is signed off: finish via the branch-completion flow (merge to `main`).

## Notes
- SDD progress ledger (gitignored, won't travel): `.superpowers/sdd/progress.md`. Key facts mirrored above.
- Post-review polish commit dropped a dead `--ma-deny-bg` var and fixed a stale `main.ts` comment.
- Known cosmetic limitation: the legacy `box-shadow` still clips slightly past the 16px stage (glow +
  overshoot fit fine) — strict improvement over before (was fully clipped).
