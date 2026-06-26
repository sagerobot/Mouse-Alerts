import "./theme.css";
import { renderBox, type Payload } from "./render";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";

const root = document.getElementById("app")!;

listen<Payload>("ma://show", (e) => {
  root.replaceChildren(renderBox(e.payload, (d) => invoke("submit_decision", { decision: d })));
});
