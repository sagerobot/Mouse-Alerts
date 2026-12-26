// What can go at the bottom left of a bubble: emoji, and icons of our own for the jobs agents have.
import "./badges.css";

/** `shape` is drawn in white lines on a 24 px disc of the color `hue`. */
type Job = { name: string; emoji: string; hue: number; shape: string };

/** One of ours is kept as the emoji that is nearest to it, with an invisible character behind it for its place in this list. So
 *  wherever only text can go it still says something. That makes the order part of what is saved: only ever add at the end. */
export const JOBS: Job[] = [
  { name: "Lead", emoji: "🚩", hue: 42, shape: `<path d="M8 19V5.5M8 6h9l-2.3 3.3L17 12.5H8"/>` },
  { name: "Planner", emoji: "📋", hue: 210, shape: `<path d="M6 7.5l1.3 1.3L9.6 6.3M6 15.5l1.3 1.3 2.3-2.5M13 8h5M13 16h5"/>` },
  { name: "Builder", emoji: "🔨", hue: 24, shape: `<path d="M12.5 10.5L6.5 17.5"/><path d="M9.5 7.5l3-2.5 5.5 5.5-2 2z" class="solid"/>` },
  { name: "Fixer", emoji: "🔧", hue: 200, shape: `<path d="M17.8 8.2a4 4 0 0 1-5.3 4.8l-4.7 4.7a1.5 1.5 0 0 1-2.1-2.1l4.7-4.7a4 4 0 0 1 4.9-5.2l-2.2 2.4 2.2 2.2z" class="solid"/>` },
  { name: "Bugs", emoji: "🐞", hue: 0, shape: `<ellipse cx="12" cy="13" rx="3.6" ry="4.8" class="solid"/><path d="M8.5 11L5.5 9.5M8.3 14H5M9 17l-2.5 1.8M15.5 11l3-1.5M15.7 14H19M15 17l2.5 1.8M10 7.5L8.5 5.3M14 7.5l1.5-2.2"/>` },
  { name: "Reviewer", emoji: "🔎", hue: 265, shape: `<circle cx="10.5" cy="10.5" r="4.5"/><path d="M14 14l4.5 4.5"/>` },
  { name: "Tester", emoji: "🧪", hue: 160, shape: `<path d="M9.5 5h5M10.5 5v5L6.5 17.2c-.5 1 .1 1.8 1.2 1.8h8.6c1.1 0 1.7-.8 1.2-1.8L13.5 10V5"/><path d="M9 14.5h6l1.5 3h-9z" class="solid"/>` },
  { name: "Designer", emoji: "🎨", hue: 325, shape: `<path d="M12 5a7 7 0 1 0 0 14c1.7 0 1.8-1.3 1.2-2.2-.7-1.2.1-2.3 1.5-2.3H17c1.3 0 2-1 2-2.5C19 8 16 5 12 5z"/><path d="M8.7 11.5v.1M11.5 8.5v.1M15 9.5v.1" class="dots"/>` },
  { name: "Interface", emoji: "🪟", hue: 225, shape: `<rect x="5" y="6" width="14" height="12" rx="2"/><path d="M5 10h14M10 10v8"/>` },
  { name: "3D", emoji: "🧊", hue: 185, shape: `<path d="M12 5l6 3.5v7L12 19l-6-3.5v-7zM6 8.5l6 3.5 6-3.5M12 12v7"/>` },
  { name: "Animator", emoji: "🏃", hue: 285, shape: `<path d="M5 17c5 0 4-10 14-10"/><circle cx="6" cy="17" r="1.5" class="solid"/><circle cx="18" cy="7" r="1.5" class="solid"/>` },
  { name: "Video", emoji: "🎬", hue: 350, shape: `<path d="M9 6.5v11l9-5.5z" class="solid"/>` },
  { name: "Sound", emoji: "🔊", hue: 300, shape: `<path d="M5.5 10v4M8.7 7.5v9M12 5.5v13M15.3 8.5v7M18.5 10.5v3"/>` },
  { name: "Music", emoji: "🎵", hue: 270, shape: `<path d="M9.5 16.5V7l8-1.5V15"/><circle cx="7.7" cy="16.5" r="1.9" class="solid"/><circle cx="15.7" cy="15" r="1.9" class="solid"/>` },
  { name: "Writer", emoji: "🖊️", hue: 30, shape: `<path d="M6 18l.8-3.7L15 6.1a1.6 1.6 0 0 1 2.3 0l.6.6a1.6 1.6 0 0 1 0 2.3l-8.2 8.2z"/><path d="M13.5 7.7l2.8 2.8"/>` },
  { name: "Manual", emoji: "📖", hue: 110, shape: `<path d="M12 8c-1.5-1.3-3.7-1.7-6.5-1.5v10c2.8-.2 5 .2 6.5 1.5 1.5-1.3 3.7-1.7 6.5-1.5v-10C15.7 6.3 13.5 6.7 12 8zM12 8v10"/>` },
  { name: "Story", emoji: "📜", hue: 48, shape: `<path d="M8 5.5h9.5V17a2 2 0 0 1-2 2H7.5a2 2 0 0 1-2-2v-1.5H8zM11 9.5h3.5M11 13h3.5"/>` },
  { name: "Game", emoji: "🎮", hue: 245, shape: `<path d="M8.5 8h7a4 4 0 0 1 3.9 4.5l-.4 2.7a2 2 0 0 1-3.6.8L14.3 15H9.7l-1.1 1a2 2 0 0 1-3.6-.8l-.4-2.7A4 4 0 0 1 8.5 8z"/><path d="M7.8 11.5h2.6M9.1 10.2v2.6M15 11.5v.1" />` },
  { name: "World", emoji: "🏔️", hue: 135, shape: `<path d="M4.5 17.5l5-9 3.5 6 1.8-2.7 4.7 5.7z" class="solid"/><circle cx="16.5" cy="7.5" r="1.3" class="solid"/>` },
  { name: "Creatures", emoji: "🐾", hue: 18, shape: `<path d="M12 12c-2.2 0-4 2.2-4 4 0 1.3 1 2 2.2 1.7 1.2-.3 2.4-.3 3.6 0C15 18 16 17.3 16 16c0-1.8-1.8-4-4-4z" class="solid"/><path d="M6.7 11.5v.1M10 7.7v.1M14 7.7v.1M17.3 11.5v.1" class="dots"/>` },
  { name: "Characters", emoji: "🧍", hue: 340, shape: `<circle cx="12" cy="8.5" r="3" class="solid"/><path d="M6.5 18.5c.3-3.5 2.5-5 5.5-5s5.2 1.5 5.5 5z" class="solid"/>` },
  { name: "Plants", emoji: "🌿", hue: 120, shape: `<path d="M6 18C6 10 10 6 18.5 5.5 18.5 13 15 17 8.5 16" class="solid"/>` },
  { name: "Code", emoji: "👨‍💻", hue: 205, shape: `<path d="M9 7.5L4.8 12 9 16.5M15 7.5l4.2 4.5-4.2 4.5"/>` },
  { name: "Terminal", emoji: "📟", hue: 150, shape: `<path d="M6 7.5l4.5 4.5L6 16.5M13 17h5.5"/>` },
  { name: "Merging", emoji: "🔀", hue: 12, shape: `<path d="M8 8.5v7M8 13c0-2.5 7-1 7-4.5"/><circle cx="8" cy="6.5" r="1.8"/><circle cx="8" cy="17.5" r="1.8"/><circle cx="15.5" cy="6.5" r="1.8"/>` },
  { name: "Web", emoji: "🌐", hue: 215, shape: `<circle cx="12" cy="12" r="7"/><path d="M5 12h14M12 5c-4.5 4.5-4.5 9.5 0 14M12 5c4.5 4.5 4.5 9.5 0 14"/>` },
  { name: "Phone app", emoji: "📱", hue: 255, shape: `<rect x="7.5" y="4.5" width="9" height="15" rx="2"/><path d="M11 16.5h2"/>` },
  { name: "Server", emoji: "🗄️", hue: 195, shape: `<rect x="5" y="5.5" width="14" height="5.5" rx="1.5"/><rect x="5" y="13" width="14" height="5.5" rx="1.5"/><path d="M8 8.3v.1M8 15.8v.1"/>` },
  { name: "Database", emoji: "🛢️", hue: 175, shape: `<ellipse cx="12" cy="7" rx="6" ry="2.3"/><path d="M6 7v10c0 1.3 2.7 2.3 6 2.3s6-1 6-2.3V7M6 12c0 1.3 2.7 2.3 6 2.3s6-1 6-2.3"/>` },
  { name: "Numbers", emoji: "📊", hue: 140, shape: `<path d="M7 18v-5M12 18V6M17 18v-8.5" class="thick"/>` },
  { name: "Speed", emoji: "⏱️", hue: 8, shape: `<path d="M6 17a7.5 7.5 0 1 1 12 0M12 13.5L15.5 9"/>` },
  { name: "Safety", emoji: "🛡️", hue: 170, shape: `<path d="M12 4.8l6 2.2v4.5c0 3.7-2.5 6.2-6 7.7-3.5-1.5-6-4-6-7.7V7z"/><path d="M9.3 11.8l2 2 3.5-3.8"/>` },
  { name: "Release", emoji: "🚀", hue: 355, shape: `<path d="M12 4.5c3 2 4 5 3.5 9.5h-7C8 9.5 9 6.5 12 4.5z" class="solid"/><path d="M8.3 11.5L6 14.5V17l2.5-1.5M15.7 11.5l2.3 3V17l-2.5-1.5M12 16.5v3"/>` },
  { name: "Cleaning up", emoji: "🧹", hue: 90, shape: `<path d="M17.5 5L13 11"/><path d="M9.5 9.5l6 4.5c-1 2.5-3 4.5-5.5 5.5L5 15.5c2-1 3.7-3 4.5-6z" class="solid"/>` },
  { name: "Automation", emoji: "⚙️", hue: 230, shape: `<circle cx="12" cy="12" r="4"/><path d="M12 5v2.5M12 16.5V19M5 12h2.5M16.5 12H19M7 7l1.8 1.8M15.2 15.2L17 17M17 7l-1.8 1.8M8.8 15.2L7 17"/>` },
  { name: "Research", emoji: "💡", hue: 50, shape: `<path d="M9.5 15.5c0-1.5-2.5-2.5-2.5-5.5a5 5 0 0 1 10 0c0 3-2.5 4-2.5 5.5zM10 18.5h4"/>` },
  { name: "Ideas", emoji: "✨", hue: 280, shape: `<path d="M11 5.5l1.7 4.8L17.5 12l-4.8 1.7L11 18.5l-1.7-4.8L4.5 12l4.8-1.7z" class="solid"/><path d="M17.5 5v3M16 6.5h3"/>` },
  { name: "Support", emoji: "💬", hue: 190, shape: `<path d="M7 6h10a2 2 0 0 1 2 2v5.5a2 2 0 0 1-2 2h-5L8.5 19v-3.5H7a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2z" class="solid"/>` },
  { name: "Mail", emoji: "✉️", hue: 220, shape: `<rect x="5" y="7" width="14" height="10.5" rx="1.5"/><path d="M5.5 8l6.5 5 6.5-5"/>` },
  { name: "Shop", emoji: "🛒", hue: 28, shape: `<path d="M4.5 6h2.3l2 8.5h7.7l1.8-6H7.5"/><circle cx="9.8" cy="17.8" r="1.2" class="solid"/><circle cx="15.5" cy="17.8" r="1.2" class="solid"/>` },
  { name: "Money", emoji: "💰", hue: 130, shape: `<path d="M15.5 8.5c-.7-1-1.9-1.5-3.5-1.5-2 0-3.5.9-3.5 2.5 0 3.4 7.2 1.6 7.2 5 0 1.6-1.6 2.5-3.7 2.5-1.7 0-3-.6-3.7-1.7M12 5v14"/>` },
  { name: "Calendar", emoji: "📅", hue: 345, shape: `<rect x="5.5" y="6.5" width="13" height="12" rx="2"/><path d="M5.5 10.5h13M9 4.8v3M15 4.8v3"/>` },
  { name: "Languages", emoji: "🔤", hue: 240, shape: `<path d="M6 17.5L10.5 6.5h1L16 17.5M7.7 13.5h6.6"/><path d="M18 6v3M16.5 7.5h3"/>` },
  { name: "Helper", emoji: "🤖", hue: 235, shape: `<rect x="6" y="8.5" width="12" height="9.5" rx="2.5"/><path d="M12 8.5V5.5M9.7 12.5v.8M14.3 12.5v.8"/>` },
];

const EMOJIS: [string, string][] = [
  ["Work", "🔧 🔨 🛠️ ⚙️ 🧰 🪛 🧪 🔬 🔭 🧬 🐛 🧹 🧱 🏗️ 📦 🚀 🛡️ 🔒 🔑 📌 📎 ✏️ 📝 📋 📊 📈 📚 📖 📅 ⏰ ⏳ 🗂️ 🗺️ 🧭 🎯 💡 🧠 🤖 💬 📣 🔔 📬 💼 💰 🛒 🏪"],
  ["Making things", "🎨 🖌️ 🖍️ ✂️ 📐 🧵 🎬 🎥 📷 🎵 🎸 🎹 🎧 🎤 🎭 🎮 🕹️ 🎲 🧩 ♟️ 🃏 🪄 📱 💻 🖥️ 🖱️ ⌨️ 💾 📡 🔋 🌐"],
  ["Nature", "🌍 🌙 ⭐ ☀️ ⚡ 🔥 💧 🌊 ❄️ ☁️ 🌈 🌱 🌿 🌳 🌲 🌵 🌸 🌻 🍄 🍁 🏔️ 🌋 🏝️ 🪨 💎 🪐 ☄️"],
  ["Animals", "🐱 🐶 🦊 🐻 🐼 🐨 🐯 🦁 🐮 🐷 🐸 🐵 🐰 🐹 🐭 🦉 🦅 🦆 🐧 🐔 🐝 🦋 🐞 🐢 🐍 🦎 🐙 🐠 🐬 🐳 🦈 🦄 🐉 🦖 🦕 🐺 🦔 🦇 🐾"],
  ["People and faces", "😀 😎 🤓 🥳 🤔 😴 🤠 🥷 🧙 🧚 🧑‍🚀 🧑‍🔬 🧑‍🎨 🧑‍🍳 🧑‍🏫 🧑‍🔧 🧑‍🌾 🕵️ 🦸 👑 👻 👽 👾 💀 🎃 ❤️ 🧡 💛 💚 💙 💜 👍 👋 💪 👀"],
  ["Places and food", "🏠 🏡 🏢 🏭 🏰 ⛺ 🛏️ 🚪 🚗 🚕 🚚 🚜 🚲 🚂 ✈️ 🚁 ⛵ ⚓ 🎪 🎡 🍕 🍔 🌮 🍜 🍣 🍎 🍋 🍓 🥕 🌽 🍞 🧀 🍪 🎂 🍩 ☕ 🍵 🍺"],
  ["Signs", "🏆 🥇 🎁 🎈 🎉 🚩 🏁 ✅ ❌ ❓ ❗ ➕ ♻️ 💯 🔴 🟠 🟡 🟢 🔵 🟣 ⚫ ⚪ 🟥 🟧 🟨 🟩 🟦 🟪 🔺 🔷 ♾️"],
];

/** The invisible characters for that: `variation selectors`, of which emoji themselves use none. */
const FIRST = 0xe0100;
export const kept = (job: Job) => job.emoji + String.fromCodePoint(FIRST + JOBS.indexOf(job));
const jobOf = (text: string): Job | undefined => JOBS[(text.match(/[\u{E0100}-\u{E01EF}]$/u)?.[0].codePointAt(0) ?? -1) - FIRST];

/** What `text` stands for: one of ours as a drawing, or else as it is. */
export function drawBadge(text: string): Node {
  const job = jobOf(text);
  if (!job) return document.createTextNode(text);
  const drawing = Object.assign(document.createElement("span"), { className: "job-icon" });
  drawing.style.setProperty("--job", String(job.hue));
  drawing.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true">${job.shape}</svg>`;
  return drawing;
}

/** All of them to choose from, and a field for any other. `now` is marked. */
export function badgePicker(now: string | undefined, pick: (badge: string) => void): HTMLElement {
  const all: HTMLElement[] = [];
  const button = (badge: string, label: string) => {
    const b = Object.assign(document.createElement("button"), { type: "button", title: label });
    b.setAttribute("aria-label", label);
    b.setAttribute("aria-pressed", String(badge === now));
    b.append(drawBadge(badge));
    b.addEventListener("click", () => {
      for (const other of all) other.setAttribute("aria-pressed", String(other === b));
      pick(badge);
    });
    all.push(b);
    return b;
  };
  const group = (name: string, buttons: HTMLElement[]) => {
    const grid = Object.assign(document.createElement("div"), { className: "badges" });
    grid.append(...buttons);
    return [Object.assign(document.createElement("h4"), { textContent: name }), grid];
  };
  const own = Object.assign(document.createElement("input"), { type: "text", placeholder: "Any other emoji: Windows key and the dot, then Enter", maxLength: 12 });
  own.setAttribute("aria-label", "Any other emoji");
  own.addEventListener("keydown", (e) => {
    if (e.key !== "Enter") return;
    e.preventDefault(); // it can be in a form
    const badge = own.value.trim();
    if (!badge) return;
    for (const other of all) other.setAttribute("aria-pressed", "false");
    pick(badge);
  });
  const list = Object.assign(document.createElement("div"), { className: "badge-list" });
  list.append(...group("Jobs", JOBS.map((job) => button(kept(job), job.name))), ...EMOJIS.flatMap(([name, those]) => group(name, those.split(" ").map((e) => button(e, e)))));
  const picker = Object.assign(document.createElement("div"), { className: "badge-picker" });
  picker.append(list, own);
  return picker;
}
