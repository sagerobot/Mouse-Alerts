import "./theme.css";
import { renderBox, type Payload } from "./render";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import { windowSizeForBox } from "./layout";

const root = document.getElementById("app")!;

listen<Payload>("ma://show", async (e) => {
  const box = renderBox(e.payload, (d) => invoke("submit_decision", { decision: d }));
  root.replaceChildren(box);
  // Size the window to the content, then show it. We measure synchronously:
  // getBoundingClientRect forces a layout reflow, which works even when the window has
  // never been painted. (requestAnimationFrame does NOT fire on a cold/hidden WebView2
  // window, so depending on it left the very first box hidden forever — the window is
  // created at width 372 (box content 340 after the 16px stage padding) with system fonts,
  // so the reflow height is already accurate.)
  const { width, height } = windowSizeForBox(box.getBoundingClientRect().height);
  await getCurrentWindow().setSize(new LogicalSize(width, height));
  await invoke("box_ready");
}).then(() => {
  // Our listener is now registered, so the backend can hide the off-screen warm-up window.
  // The box window is shown off-screen at launch to initialize WebView2 — a window that
  // has never been shown does not run this JS, so the first box would otherwise be lost.
  invoke("warm_done");
});
