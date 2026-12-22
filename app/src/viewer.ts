import "./viewer.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { pictureSize } from "./layout";

const img = document.createElement("img");
document.body.append(img);
let full = false;

/** Size the picture for the window. */
function arrange(): void {
  const natural = { width: img.naturalWidth / devicePixelRatio, height: img.naturalHeight / devicePixelRatio };
  const fitted = pictureSize(natural, { width: window.innerWidth, height: window.innerHeight });
  const canGrow = fitted.width < natural.width;
  img.style.width = `${full ? natural.width : fitted.width}px`;
  img.className = full ? "full" : canGrow ? "can-grow" : "";
  img.title = full ? "Click to fit the window" : canGrow ? "Click for full size" : "";
}

async function show(): Promise<void> {
  const url = URL.createObjectURL(new Blob([await invoke<ArrayBuffer>("viewer_picture")]));
  img.src = url;
  await img.decode().finally(() => URL.revokeObjectURL(url));
  full = false;
  await invoke("viewer_ready", { width: img.naturalWidth, height: img.naturalHeight });
  arrange();
}

img.addEventListener("click", (e) => {
  if (!img.className) return;
  const before = img.getBoundingClientRect();
  const [x, y] = [(e.clientX - before.left) / before.width, (e.clientY - before.top) / before.height];
  full = !full;
  arrange();
  // Keep what was clicked under the cursor.
  const after = img.getBoundingClientRect();
  window.scrollBy(after.left + x * after.width - e.clientX, after.top + y * after.height - e.clientY);
});
window.addEventListener("resize", arrange);
window.addEventListener("keydown", (e) => { if (e.key === "Escape") void getCurrentWindow().close(); });

listen("ma://picture", show).then(show);
