import "./theme.css";
import "./settings.css";
import { buildPanel } from "./settings-ui";
import { invoke } from "@tauri-apps/api/core";

invoke<string>("get_theme")
  .then((t) => { document.documentElement.dataset.theme = t || "default"; })
  .catch(() => { document.documentElement.dataset.theme = "default"; });

document.getElementById("panel-root")!.replaceChildren(buildPanel());
