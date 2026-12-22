// The window of the first start: the mouse, and a button for each agent.
import "./theme.css";
import "./welcome.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { LABEL, restartNote, type HookProvider, type HookStatus } from "./hook-setup";
import { movie } from "./movie";

const COMMANDS: Record<HookProvider, { status: string; setup: string }> = {
  claude: { status: "get_hook_status", setup: "setup_hook" },
  omp: { status: "get_omp_status", setup: "setup_omp" },
  codex: { status: "get_codex_hook_status", setup: "setup_codex_hook" },
};
const WORKING = "#89b4fa";
const CONNECTED = "#a6e3a1";

const mouse = movie(document.querySelector<HTMLCanvasElement>("#movie")!, { zoom: 2.05, at: 0.52, keys: 0.8 });
mouse.carry(WORKING);

function showAgent(provider: HookProvider): HTMLElement {
  const row = document.createElement("li");
  const label = document.createElement("span");
  label.textContent = LABEL[provider];
  const note = document.createElement("small");
  const button = document.createElement("button");
  button.type = "button";
  row.append(label, button, note);

  const reflect = (status: HookStatus) => {
    const isConnected = status === "connected";
    row.dataset.status = status;
    button.disabled = isConnected || status === "noHook";
    button.textContent = isConnected ? "Connected" : "Set up";
    if (status === "noHook") note.textContent = "mouse-alerts-hook.exe is missing next to the app. Installing Mouse Alerts again brings it back.";
  };
  invoke<HookStatus>(COMMANDS[provider].status).then(reflect, (e) => { note.textContent = String(e); });
  button.addEventListener("click", async () => {
    button.disabled = true;
    try {
      reflect(await invoke<HookStatus>(COMMANDS[provider].setup));
      note.textContent = restartNote(provider);
      mouse.carry(CONNECTED);
      mouse.hop();
    } catch (e) {
      button.disabled = false;
      note.textContent = String(e);
    }
  });
  return row;
}
document.querySelector("#agents")!.append(showAgent("claude"), showAgent("omp"), showAgent("codex"));

document.querySelector("#test")!.addEventListener("click", () => invoke("trigger_test"));
document.querySelector("#done")!.addEventListener("click", () => invoke("close_welcome"));

listen<{ theme: string }>("ma://settings", (e) => { document.documentElement.dataset.theme = e.payload.theme; });
invoke<{ theme: string; reduceMotion: boolean }>("get_settings").then(({ theme, reduceMotion }) => {
  document.documentElement.dataset.theme = theme || "default";
  const isStill = reduceMotion || matchMedia("(prefers-reduced-motion: reduce)").matches;
  const run = () => { if (isStill || document.hidden) mouse.pause(); else mouse.play(); };
  document.addEventListener("visibilitychange", run);
  run();
  return invoke("welcome_ready");
});
