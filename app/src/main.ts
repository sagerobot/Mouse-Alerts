import "./theme.css";
import { renderBox, type Payload } from "./render";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";

const root = document.getElementById("app")!;

listen<Payload>("ma://show", (e) => {
  const box = renderBox(e.payload, (d) => invoke("submit_decision", { decision: d }));
  root.replaceChildren(box);
  // Wait one frame so layout settles, then size the window to the content and show it.
  requestAnimationFrame(async () => {
    const h = Math.ceil(box.getBoundingClientRect().height);
    await getCurrentWindow().setSize(new LogicalSize(340, h));
    await invoke("box_ready");
  });
});
