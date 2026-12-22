/** A picture attached to a reply: where the app saved it, and a small copy to show. */
export type Picture = { path: string; thumb: string };

/** Both agents' models scale down anything larger, and refuse files over 5 MB. */
const MAX_SIDE = 2000;
const MAX_BYTES = 3_500_000;
const AS_IS = ["image/png", "image/jpeg", "image/webp", "image/gif"];

function draw(bitmap: ImageBitmap, side: number): HTMLCanvasElement {
  const scale = Math.min(1, side / Math.max(bitmap.width, bitmap.height));
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(bitmap.width * scale));
  canvas.height = Math.max(1, Math.round(bitmap.height * scale));
  canvas.getContext("2d")!.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
  return canvas;
}

function encode(canvas: HTMLCanvasElement, type: string): Promise<Blob> {
  return new Promise((done, fail) =>
    canvas.toBlob((b) => (b ? done(b) : fail(new Error("could not encode the picture"))), type, 0.9));
}

/** Read `file` as something an agent accepts. Rejects when it isn't a picture. */
export async function readPicture(file: Blob): Promise<{ bytes: Uint8Array; thumb: string }> {
  const bitmap = await createImageBitmap(file);
  try {
    let blob = file;
    if (!AS_IS.includes(file.type) || file.size > MAX_BYTES || Math.max(bitmap.width, bitmap.height) > MAX_SIDE) {
      const canvas = draw(bitmap, MAX_SIDE);
      blob = await encode(canvas, "image/png");
      if (blob.size > MAX_BYTES) blob = await encode(canvas, "image/jpeg");
    }
    return { bytes: new Uint8Array(await blob.arrayBuffer()), thumb: draw(bitmap, 160).toDataURL() };
  } finally {
    bitmap.close();
  }
}

const ICON = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="9" cy="10" r="1.8"/><path d="M21 16l-5-5L6 20"/></svg>';

/** Opens the window to choose pictures in. `closed` gets none if the user changed their mind. */
export function pictureButton(className: string, opened: () => void, closed: (files: File[]) => void): HTMLButtonElement {
  const chooser = Object.assign(document.createElement("input"), { type: "file", accept: "image/*", multiple: true });
  const done = () => {
    const files = [...(chooser.files ?? [])];
    chooser.value = "";
    closed(files);
  };
  chooser.addEventListener("change", done);
  chooser.addEventListener("cancel", done);
  const button = Object.assign(document.createElement("button"), { type: "button", className, title: "Attach a picture" });
  button.setAttribute("aria-label", "Attach a picture");
  button.innerHTML = ICON;
  button.addEventListener("click", () => {
    opened();
    chooser.click();
  });
  return button;
}
