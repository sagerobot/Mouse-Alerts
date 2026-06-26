# Mouse Alerts — Standardized buttons + attention-grabbing box

**Date:** 2026-06-26
**Status:** Approved (design)

## Goal

Two related polish improvements to the alert box:

1. **Standardize button styling** so every button is a solid, legible, consistent
   pill. Today the **OK** button (on the "Claude is waiting" notification box and the
   question box) renders fill-less and low-contrast.
2. **Make the box grab attention** so the user notices it immediately, via an
   energetic entrance plus a continuous animated edge effect — no audio.

## Background

- Files involved: `app/src/theme.css` (all styling), `app/src/render.ts` (builds the
  box DOM), `app/src/main.ts` (sizes + shows the window).
- The UI is theme-ready via `--ma-*` CSS custom properties; all new colors must be
  expressed as `--ma-*` vars so the planned Themes and Peacock features can override them.

### Root cause of the button contrast issue

The OK button is built with `button("ask", "OK")`, giving it class `ma-btn ma-btn-ask`.
There is **no `.ma-btn-ask` rule** in `theme.css`, so it only receives the base `.ma-btn`
style, which sets text color but **no background**. It renders transparent (box background
shows through) and reads as broken/low-contrast. Approve/Deny look correct because they have
explicit `--ma-approve-bg` / `--ma-deny-bg` fills.

## Part 1 — Button standardization

Establish a small, consistent button system in `theme.css`:

- **Allow (affirmative):** accent fill, dark text. Unchanged behavior; this is the
  Approve button the user is happy with.
- **Deny + Ask/OK (neutral):** one shared neutral filled style — a slightly lifted gray
  (e.g. `#585b70`) with light text. The **OK** button matches Deny exactly, so
  "acknowledge / defer to terminal" reads as a real, solid button.
- **Hover / active feedback:** add `:hover` (subtle brightness lift) and `:active`
  (slight press / translateY) to all buttons. Currently there is none.
- New vars: `--ma-neutral-bg`, `--ma-neutral-fg` (used by both Deny and Ask). Keep
  existing `--ma-approve-bg` / `--ma-approve-fg`. `--ma-deny-bg` becomes an alias of
  `--ma-neutral-bg` (or is replaced by it).

No changes to `render.ts` button wiring are required — the existing `ma-btn-ask` class
simply gains a real rule. Decision semantics ("ask" defers to the terminal) are unchanged.

## Part 2 — Entrance "pop"

When a box appears, animate it in with energy:

- **Scale overshoot:** `0.85 → 1.04 → 1.0` with a short upward drift and fade.
- **Duration / easing:** ~250–350ms, snappy spring-like easing.

### Required layout change (stage margin)

Today the window is sized to the box exactly — `setSize(340, measuredHeight)` where
`measuredHeight = box.getBoundingClientRect().height`. Anything drawn outside the box
(drop shadow, outer glow, the overshoot frame of the entrance animation) is clipped by the
OS window edge.

Fix: introduce a transparent **stage margin** around the box inside a slightly larger
window.

- Add a fixed margin constant (e.g. `STAGE = 16px`) shared between CSS and `main.ts`.
- The box sits centered inside the stage; the stage/body is transparent.
- `main.ts` measures the box, then calls `setSize(340 + 2*STAGE, measuredHeight + 2*STAGE)`.
  The width passed to `setSize` and the measured height must both account for the margin so
  the glow, shadow, and overshoot are never clipped.
- This also lets the existing `box-shadow` render properly instead of being clipped.

The synchronous-measurement approach in `main.ts` (forcing layout via
`getBoundingClientRect`, no `requestAnimationFrame` — which does not fire on a cold WebView2
window) must be preserved.

## Part 3 — Rotating edge gradient (persistent, state-colored)

While the box is up, an **animated conic-gradient border** sweeps continuously around its
edge, with a soft matching outer glow.

- **Technique:** CSS `@property --ma-angle { syntax:'<angle>'; inherits:false;
  initial-value:0deg }` + a `::before` layer (`inset: -borderWidth`, `border-radius: inherit`,
  `z-index:-1`) painted with `conic-gradient(from var(--ma-angle), …)`, animated
  `@keyframes` driving `--ma-angle` to `360deg` on a linear loop (~4s). WebView2 is
  Chromium, so `@property` and animated conic gradients are well-supported.
- **Outer glow:** a soft blurred halo in the same state color (e.g. a second layer or a
  color-matched `box-shadow`), rendered within the new stage margin so it isn't clipped.
- **Normal boxes:** calm accent-blue/cyan gradient, gentle rotation speed.
- **Dangerous boxes:** hot red/orange gradient, **faster and brighter** rotation. This
  **replaces** the current static red outline (`.ma-box.ma-danger { outline: 2px solid … }`)
  — danger now reads instantly from across the room and the animation doubles as the danger
  cue. The briefly-disabled Approve button (1s hold) for dangerous actions is unchanged.
- **Colors as vars:** gradient stops and glow come from `--ma-*` vars (e.g.
  `--ma-glow`, `--ma-glow-danger`) so Themes/Peacock can override them.

### Accessibility

Under `prefers-reduced-motion: reduce`:

- No entrance overshoot — plain fade-in.
- No rotation — a **static** gradient border (still state-colored) instead of the sweeping
  animation.

## Out of scope

- Audio chimes (explicitly deferred; user finds them annoying unless very soft).
- Bubble dock, Peacock color-coding, full Themes picker — these remain on the roadmap and
  are only *prepared for* here via the `--ma-*` var contract.

## Success criteria

- The OK button is a solid, legible pill matching Deny; all buttons have hover/active states.
- A new box pops in with a visible scale overshoot and is not clipped at any animation frame.
- A normal box shows a calm rotating blue/cyan edge gradient; a dangerous box shows a
  faster, brighter red/orange one (no static outline).
- `prefers-reduced-motion` yields a static, non-overshooting fallback.
- All new colors are `--ma-*` vars.
- Existing behavior preserved: cold-window sizing, decision semantics, danger Approve hold.
