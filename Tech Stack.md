Here's the tech stack for the Startup Loading Bar app:

## Core framework
- **Tauri v2** (2.11.3) — a Rust core + web frontend rendered through Windows 11's built-in **WebView2**. Chosen for its tiny footprint (~5–10 MB binary, low RAM), which matters because this is a startup-performance tool that mustn't itself be heavy. Electron was rejected for being too heavyweight.

## Backend (Rust)
- **Rust** for the native side — registry/process/scheduled-task access, config, the readiness monitor, the launch logic.
- **`winreg`** crate — Windows registry access (Run keys, StartupApproved flags).
- A tiny **`dwmapi.dll` FFI** (`DwmSetWindowAttribute`) for Win11 rounded corners on the frameless window — declared inline via `#[link]`, no `windows` crate dependency.
- **`serde` / `toml`** — config persistence (TOML with `#[serde(default)]` for back-compat).
- Crate edition **2021**.

## Frontend
- **Vanilla TypeScript** (no framework) + **Vite** as the bundler.
- **Multi-page**: `index.html` (the overlay/loading bar) and `control.html` (the Control Center).
- Styling is plain **CSS** with a custom-property theme contract (`--bar-*`/`--seg-*`/`--fill-*` for the bar, `--cc-*` for the Control Center chrome).

## Testing
- **Vitest** for the TypeScript side (with **happy-dom** as the DOM environment for component/DOM tests).
- **`cargo test`** for the Rust side.

## Platform
- **Windows-only** (Windows 11 targeted), x64. Builds produce an `.exe` plus MSI and NSIS installers via `tauri build`.

A guiding constraint throughout is **lightweight** — the app runs during the logon storm, so it avoids heavy runtime cost (e.g., the bar animations are pure CSS + a self-stopping `requestAnimationFrame` loop, deliberately no WebGL/particles on the real boot bar).