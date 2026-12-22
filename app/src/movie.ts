// The little movie of the welcome window and of the app's web page: at night, a mouse runs over somebody's keyboard to
// deliver a message. It is drawn live, sharp at any size. Everything is in units of a picture 900 high; x grows to the
// right. The app's icon is the same mouse (branding/icon.svg).
type Pen = CanvasRenderingContext2D;

export type Movie = {
  play: () => void;
  pause: () => void;
  /** A jump for joy. */
  hop: () => void;
  /** The color of the seal on the message, and of the keys lighting up. */
  carry: (color: string) => void;
  /** Wind it this many seconds on, or back: the web page does with its scroll wheel. */
  skim: (seconds: number) => void;
};

/** How close the picture is, and where in it the mouse (`at`) and the keys it runs on (`keys`) are, 0 to 1. */
type View = { zoom: number; at: number; keys: number };

const HIGH = 900;
const DESK = 640;
const KEYS = 676;
const KEY = 80;
const STEP = 80; // what a foot covers while it is down; the keyboard goes by at exactly that speed
const PACE = 1.65; // strides a second
const HOP_S = 0.75;
const WIDE: View = { zoom: 1, at: 0.71, keys: KEYS / HIGH };
/** For a phone: everything smaller, at the bottom, so the words above it have room. */
const TALL: View = { zoom: 0.62, at: 0.52, keys: 0.85 };
const START_S = 7.3; // a good first picture, for whoever has motion off
const LABELS = ["esc", "A", "", "Y", "", "N", "tab", "", "?", "ctrl", "", "Z", "ok", "", "/", "fn", "E", ""];
const CAPS: Record<number, string> = { 0: "#a24e7c", 3: "#478a6c", 5: "#a24e7c", 9: "#4d63b4", 12: "#478a6c", 15: "#b87350" };

// ---- pens ----

function disc(c: Pen, color: string | CanvasGradient, x: number, y: number, w: number, h = w, turn = 0): void {
  c.fillStyle = color;
  c.beginPath();
  c.ellipse(x, y, w, h, turn, 0, Math.PI * 2);
  c.fill();
}

function slab(c: Pen, color: string | CanvasGradient, x: number, y: number, w: number, h: number, round = 0): void {
  c.fillStyle = color;
  c.beginPath();
  c.roundRect(x, y, w, h, round);
  c.fill();
}

/** A line, or with 6 numbers after the start, a bend. */
function stroke(c: Pen, color: string, width: number, x: number, y: number, ...to: number[]): void {
  c.strokeStyle = color;
  c.lineWidth = width;
  c.beginPath();
  c.moveTo(x, y);
  if (to.length === 6) c.bezierCurveTo(to[0], to[1], to[2], to[3], to[4], to[5]);
  else for (let i = 0; i < to.length; i += 2) c.lineTo(to[i], to[i + 1]);
  c.stroke();
}

function shape(c: Pen, color: string | CanvasGradient, ...points: number[]): void {
  c.fillStyle = color;
  c.beginPath();
  for (let i = 0; i < points.length; i += 2) c.lineTo(points[i], points[i + 1]);
  c.fill();
}

/** `color` is #rrggbb. */
function glow(c: Pen, color: string, x: number, y: number, r: number, strength: number): void {
  const light = c.createRadialGradient(x, y, 0, x, y, r);
  light.addColorStop(0, color + Math.round(strength * 255).toString(16).padStart(2, "0"));
  light.addColorStop(1, `${color}00`);
  slab(c, light, x - r, y - r, r * 2, r * 2);
}

function fade(c: Pen, top: number, bottom: number, ...colors: string[]): CanvasGradient {
  const g = c.createLinearGradient(0, top, 0, bottom);
  colors.forEach((color, i) => g.addColorStop(i / (colors.length - 1), color));
  return g;
}

// ---- the room ----

type Thing = { x: number; draw: (c: Pen, t: number) => void };

function nightWindow(c: Pen): void {
  slab(c, "#17122b", -190, -500, 380, 470, 10);
  slab(c, fade(c, -485, -45, "#1d2a63", "#4b4a9c", "#a06aa8"), -175, -485, 350, 440, 4);
  for (let i = 0; i < 22; i++) disc(c, "#ffffffb0", -160 + ((i * 97) % 320), -470 + ((i * 61) % 230), i % 4 ? 1.4 : 2.4);
  glow(c, "#ffd9a0", 90, -376, 170, 0.45);
  disc(c, "#ffdf9e", 90, -376, 58); // it is cheese, of course
  for (const [x, y, r] of [[68, -394, 12], [108, -355, 16], [114, -405, 8], [76, -346, 7]]) disc(c, "#e9b96f", x, y, r);
  for (let i = 0; i < 9; i++) {
    const h = 60 + ((i * 53) % 90);
    slab(c, "#2a2456", -175 + i * 39, -45 - h, 41, h);
    for (let k = 0; k < 3; k++) if ((i + k) % 3) slab(c, "#ffd59b", -167 + i * 39 + (k % 2) * 16, -33 - h + k * 18, 6, 8);
  }
  slab(c, "#17122b", -5, -485, 10, 440);
  slab(c, "#17122b", -175, -272, 350, 10);
  slab(c, "#2b2146", -206, -38, 412, 18, 4);
}

function shelf(c: Pen): void {
  slab(c, "#33264f", -200, -230, 400, 14, 3);
  const books = [[24, 104, "#5b4a92"], [32, 128, "#8a4a6e"], [20, 96, "#3d6b78"], [28, 118, "#a5674f"], [26, 88, "#4a5fa0"]] as const;
  let x = -180;
  for (const [w, h, color] of books) {
    slab(c, color, x, -230 - h, w, h, 3);
    slab(c, "#ffffff30", x + 5, -215 - h, w - 10, 5);
    x += w + 3;
  }
  slab(c, "#a5674f", 70, -286, 62, 56, 8);
  for (let i = 0; i < 7; i++) stroke(c, i % 2 ? "#4f8a68" : "#3d6b58", 9, 100, -284, 100 + (i - 3) * 22, -350, 100 + (i - 3) * 36, -330, 100 + (i - 3) * 40, -290 + (i % 3) * 58);
}

function poster(c: Pen): void {
  slab(c, "#f0c9a0", -90, -480, 180, 250, 4);
  slab(c, "#5a2f5e", -80, -470, 160, 230, 2);
  disc(c, "#f38ba8", 0, -368, 56);
  shape(c, "#ffd98f", -58, -326, 52, -386, 62, -326);
  slab(c, "#eeb765", -58, -326, 120, 30);
  for (const [px, py, r] of [[6, -344, 9], [36, -352, 7], [-22, -311, 6], [32, -309, 8]]) disc(c, "#c98a45", px, py, r);
  slab(c, "#f0c9a0", -52, -272, 104, 9, 2);
  slab(c, "#f0c9a080", -34, -256, 68, 5, 2);
}

const WALL: Thing[] = [{ x: 250, draw: nightWindow }, { x: 860, draw: shelf }, { x: 1330, draw: poster }, { x: 1800, draw: nightWindow }, { x: 2360, draw: poster }, { x: 2800, draw: shelf }];

// ---- the skyline: monitors ----

const INKS = ["#cba6f7", "#89b4fa", "#a6e3a1", "#fab387", "#f38ba8", "#94e2d5"];
const CODE = [[0, 90, 60], [1, 60, 130, 40], [1, 110, 50], [2, 70, 90, 70], [2, 140], [1, 40], [0, 30], [0, 100, 80], [1, 80, 60, 80], [1, 150, 40], [0, 30]];

/** An agent at work: lines write themselves. */
function code(c: Pen, t: number, w: number): void {
  let left = (t * 150) % 2600;
  CODE.forEach(([indent, ...words], row) => {
    let x = 26 + indent * 26;
    words.forEach((word, i) => {
      const long = Math.min(word, left);
      if (long > 0) slab(c, INKS[(row * 2 + i) % INKS.length], x, 26 + row * 23, Math.min(long, w - x - 20), 9, 4);
      left -= word;
      x += word + 12;
    });
  });
}

function chat(c: Pen, t: number, w: number): void {
  const said = [[0, 200, 48], [1, 150, 30], [0, 240, 66], [1, 110, 30]];
  let y = 24;
  said.slice(0, 1 + (Math.floor(t / 1.6) % 5)).forEach(([mine, long, high]) => {
    slab(c, mine ? "#4a7bd0" : "#3b3860", mine ? w - long - 22 : 22, y, long, high, 12);
    for (let i = 0; i < high / 18 - 1; i++) slab(c, "#ffffff66", (mine ? w - long - 22 : 22) + 14, y + 13 + i * 18, long * (i % 2 ? 0.5 : 0.8) - 10, 6, 3);
    y += high + 12;
  });
}

function meter(c: Pen, t: number, w: number): void {
  for (let i = 0; i < 4; i++) {
    const done = Math.min(1, ((t * 0.16) % 1.3) * (1.5 - i * 0.17));
    slab(c, "#ffffff1c", 34, 44 + i * 54, w - 68, 16, 8);
    slab(c, done === 1 ? "#a6e3a1" : "#89b4fa", 34, 44 + i * 54, Math.max(16, (w - 68) * done), 16, 8);
  }
}

function monitor(w: number, h: number, light: string, on: (c: Pen, t: number, w: number) => void): Thing["draw"] {
  return (c, t) => {
    glow(c, light, 0, -h / 2 - 70, w * 0.95, 0.34);
    slab(c, "#120f20", -22, -80, 44, 80);
    slab(c, "#120f20", -92, -12, 184, 14, 6);
    slab(c, "#0f0c1b", -w / 2 - 12, -h - 82, w + 24, h + 24, 14);
    slab(c, fade(c, -h - 70, -70, "#272346", "#1c1933"), -w / 2, -h - 70, w, h, 5);
    c.save();
    c.beginPath();
    c.rect(-w / 2, -h - 70, w, h);
    c.clip();
    c.translate(-w / 2, -h - 70);
    on(c, t, w);
    c.restore();
    glow(c, light, 0, 4, w * 0.5, 0.22); // on the desk
  };
}

function tower(c: Pen, t: number): void {
  slab(c, "#110e1e", -90, -390, 180, 390, 10);
  slab(c, "#1a1630", -74, -374, 148, 358, 6);
  for (let i = 0; i < 3; i++) {
    const [y, color] = [-314 + i * 112, INKS[i * 2]];
    glow(c, color, 0, y, 86, 0.45);
    c.strokeStyle = color;
    c.lineWidth = 5;
    c.beginPath();
    c.arc(0, y, 42, 0, Math.PI * 2);
    c.stroke();
    for (let k = 0; k < 5; k++) {
      const a = t * 5 + (k * Math.PI * 2) / 5;
      stroke(c, "#ffffff38", 9, Math.cos(a) * 9, y + Math.sin(a) * 9, Math.cos(a + 0.5) * 32, y + Math.sin(a + 0.5) * 32);
    }
  }
}

const SKYLINE: Thing[] = [
  { x: 230, draw: monitor(430, 280, "#89b4fa", code) }, { x: 760, draw: monitor(380, 250, "#cba6f7", chat) }, { x: 1120, draw: tower },
  { x: 1500, draw: monitor(460, 300, "#f38ba8", code) }, { x: 2040, draw: monitor(400, 262, "#94e2d5", meter) }, { x: 2560, draw: monitor(440, 290, "#fab387", chat) }, { x: 2930, draw: tower },
];

// ---- things on the desk ----

function mug(c: Pen, t: number): void {
  for (let i = 0; i < 3; i++) {
    const sway = Math.sin(t * 1.3 + i * 2) * 13;
    stroke(c, "#ffffff24", 11, -34 + i * 34, -186, -54 + i * 34 + sway, -226, -8 + i * 34 - sway, -256, -34 + i * 34 + sway, -306);
  }
  c.strokeStyle = "#5a6cb8";
  c.lineWidth = 19;
  c.beginPath();
  c.arc(74, -86, 37, -1.4, 1.4);
  c.stroke();
  slab(c, fade(c, -170, 0, "#6f84d6", "#434f94"), -78, -170, 156, 170, 20);
  slab(c, "#8fa3ee", -78, -170, 156, 12, 6);
  c.fillStyle = "#e8ecff";
  c.font = '700 54px "Cascadia Code", Consolas, monospace';
  c.textAlign = "center";
  c.fillText(">_", 0, -68);
}

function duck(c: Pen): void {
  disc(c, "#d9a441", -8, -50, 84, 50);
  shape(c, "#d9a441", -88, -62, -112, -108, -50, -82);
  disc(c, "#f0c05a", 40, -122, 46);
  disc(c, "#e6b34e", -20, -56, 44, 27, 0.2);
  shape(c, "#e07b4a", 80, -132, 116, -114, 78, -106);
  disc(c, "#1c1530", 56, -132, 6);
}

function plant(c: Pen, t: number): void {
  for (let i = 0; i < 9; i++) {
    const lean = (i - 4) * 27 + Math.sin(t * 0.8 + i) * 4;
    stroke(c, ["#3d7a5e", "#4f9a74", "#2f604c"][i % 3], 22, 0, -100, lean * 0.3, -210, lean * 0.9, -260 + Math.abs(i - 4) * 14, lean * 1.6, -290 + Math.abs(i - 4) * 38);
  }
  shape(c, "#b56a50", -66, -112, 66, -112, 50, 0, -50, 0);
  slab(c, "#cf8062", -74, -126, 148, 26, 6);
}

function pencils(c: Pen): void {
  for (const [x, lean, color, h] of [[-26, -22, "#f0c05a", 246], [4, 5, "#f38ba8", 270], [30, 26, "#89b4fa", 236]] as const) {
    stroke(c, color, 15, x, -80, x + lean, -h);
    disc(c, "#f3dcc0", x + lean, -h - 6, 6);
  }
  slab(c, fade(c, -140, 0, "#7a5a9c", "#4c3868"), -58, -140, 116, 140, 12);
}

function stack(c: Pen): void {
  for (const [y, w, x, color] of [[0, 260, 0, "#4a5fa0"], [-40, 226, 12, "#8a4a6e"], [-80, 240, -8, "#3d7a78"]] as const) {
    slab(c, color, x - w / 2, y - 38, w, 37, 6);
    slab(c, "#efe4d8", x + w / 2 - 14, y - 33, 14, 27, 2);
    slab(c, "#ffffff40", x - w / 2 + 24, y - 23, 80, 7, 3);
  }
}

const THINGS: Thing[] = [{ x: 120, draw: mug }, { x: 560, draw: plant }, { x: 980, draw: duck }, { x: 1440, draw: pencils }, { x: 1880, draw: stack }, { x: 1880, draw: (c) => { c.translate(0, -118); c.scale(0.62, 0.62); duck(c); } }, { x: 2330, draw: mug }, { x: 2760, draw: plant }];

/** Things along the way, over and over; `from` is how far the picture is along them. */
function pass(c: Pen, things: Thing[], length: number, from: number, floor: number, wide: number, t: number): void {
  for (let start = -(from % length) - length; start < wide + length; start += length) {
    for (const { x, draw } of things) {
      if (start + x < -420 || start + x > wide + 420) continue;
      c.save();
      c.translate(start + x, floor);
      draw(c, t);
      c.restore();
    }
  }
}

// ---- the mouse ----

const mod = (a: number, b: number) => ((a % b) + b) % b;

/** Where a foot is, `at` 0 to 1 through its stride: on the ground for the first half. */
function foot(at: number): [x: number, y: number] {
  if (at < 0.5) return [STEP / 2 - STEP * 2 * at, 0];
  const swing = (at - 0.5) * 2;
  return [-STEP / 2 + STEP * swing * swing * (3 - 2 * swing), -Math.sin(swing * Math.PI) * 36];
}

const FUR = "#dcd6f2";
const FUR_FAR = "#a79fca";
const PINK = "#f5a9c0";

function leg(c: Pen, at: number, isFar: boolean, isUp: boolean): void {
  const [x, y] = isUp ? [isFar ? 40 : -34, isFar ? -34 : -22] : foot(at);
  stroke(c, isFar ? FUR_FAR : FUR, 19, isFar ? 8 : -4, -58, x * 0.4 + 22, -46 + y * 0.4, x + 10, -34 + y, x, -12 + y);
  disc(c, isFar ? "#c17f9b" : PINK, x + 10, y - 9, 25, 11, y / 90);
}

function runner(c: Pen, t: number, seal: string, air: number): void {
  const stride = mod(t * PACE, 1);
  const isUp = air > 0;
  const bob = isUp ? 0 : Math.abs(Math.sin(stride * Math.PI * 2)) * -9;
  const wave = Math.sin(stride * Math.PI * 4);

  // its tail is a cable, plug and all
  const [ex, ey] = [-218, -118 + Math.sin(t * 5) * 20];
  stroke(c, "#c9809d", 10, -34, -62 + bob, -100, -8 + bob, -128, -150 + Math.sin(t * 5 + 1) * 18, ex, ey);
  c.save();
  c.translate(ex, ey);
  c.rotate(-0.25 + Math.cos(t * 5) * 0.16);
  slab(c, "#3c3560", -36, -16, 42, 32, 7);
  slab(c, "#cfd3ea", -62, -11, 27, 22, 2);
  slab(c, "#3c3560", -55, -6, 8, 5);
  slab(c, "#3c3560", -55, 2, 8, 5);
  c.restore();

  leg(c, mod(stride + 0.5, 1), true, isUp);
  c.save();
  c.translate(0, bob);
  c.rotate(isUp ? -0.08 : 0.09);
  stroke(c, FUR_FAR, 17, 24, -112, 48, -100, 60, -94, 84, -92); // the arm behind
  disc(c, fade(c, -150, -40, FUR, "#b9b0dc"), 0, -94, 48, 56);
  disc(c, "#f4f0ff", 17, -86, 28, 40);

  // head
  c.save();
  c.translate(22, -178);
  c.rotate(wave * 0.025);
  disc(c, FUR_FAR, 38, -54, 32, 34);
  disc(c, "#c17f9b", 40, -52, 20, 22);
  disc(c, fade(c, -60, 60, "#e9e4fa", "#cbc3e8"), 4, 0, 62, 57);
  disc(c, "#e4def6", 52, 14, 36, 27);
  disc(c, FUR, -30, -52 + wave * 2, 45, 47, -0.3);
  disc(c, PINK, -28, -49 + wave * 2, 30, 32, -0.3);
  disc(c, "#e8849f", 88, 6, 10, 9);
  disc(c, "#f5a9c070", 24, 24, 15, 10);
  if (mod(t, 3.7) < 0.12) stroke(c, "#231b3a", 5, 28, -10, 42, -10);
  else {
    disc(c, "#231b3a", 36, -10, 9, 13);
    disc(c, "#ffffff", 39, -15, 3.4, 4);
  }
  stroke(c, "#8d83b4", 4, 74, 26, 66, 34, 56, 36, 48, 30);
  for (const dy of [-5, 4, 13]) stroke(c, "#ffffff90", 2.4, 62, 14 + dy * 0.5, 40, 12 + dy, 22, 14 + dy * 1.6, 0, 12 + dy * 2.4 + wave * 2);
  c.restore();

  // scarf, in the wind
  for (const [dy, color] of [[8, "#d9825a"], [0, "#fab387"]] as const) stroke(c, color, 17, -30, -132 + dy, -70, -150 + dy + wave * 8, -96, -112 + dy - wave * 10, -140, -136 + dy + wave * 9);
  stroke(c, "#fab387", 22, -30, -134, -8, -120, 26, -120, 50, -132);

  // the message
  c.save();
  c.translate(112, -98 + wave * 2);
  c.rotate(-0.13 + wave * 0.02);
  glow(c, seal, 0, 0, 130, 0.4);
  slab(c, "#f8f5ff", -58, -39, 116, 78, 8);
  stroke(c, "#c5bce0", 4, -54, 35, -14, 0);
  stroke(c, "#c5bce0", 4, 54, 35, 14, 0);
  stroke(c, "#c5bce0", 4, -54, -34, 0, 12, 54, -34);
  disc(c, seal, 0, 9, 15);
  slab(c, "#1e1e2e", -2, 1, 4, 10, 2);
  disc(c, "#1e1e2e", 0, 15, 2.4);
  c.restore();
  stroke(c, FUR, 19, 6, -112, 24, -76, 40, -70, 66, -80);
  disc(c, PINK, 68, -81, 11);
  c.restore();
  leg(c, stride, false, isUp);
}

// ---- the picture ----

function keyboard(c: Pen, t: number, wide: number, at: number, seal: string, isUp: boolean): void {
  const from = t * PACE * STEP * 2;
  const stride = mod(t * PACE, 1);
  const feet = [stride, mod(stride + 0.5, 1)].filter((p) => !isUp && p < 0.5).map((p) => ({ x: at + foot(p)[0] + 8, down: Math.min(1, p / 0.07, (0.5 - p) / 0.07) }));
  slab(c, "#0d0a18", 0, KEYS + 4, wide, 92);
  c.save();
  c.beginPath();
  c.rect(0, 0, wide, KEYS + 66);
  c.clip();
  for (let i = Math.floor(from / KEY) - 1, x = i * KEY - from; x < wide; i++, x += KEY) slab(c, "#1a1630", x + 36, KEYS - 13, KEY - 12, 34, 8); // the row behind
  for (let i = Math.floor(from / KEY), x = i * KEY - from; x < wide; i++, x += KEY) {
    const n = mod(i, LABELS.length);
    const down = Math.max(0, ...feet.map((f) => (f.x >= x && f.x < x + KEY ? f.down : 0)));
    const behind = at + 20 - (x + KEY / 2);
    const lit = behind > 0 ? Math.exp(-behind / 210) : down;
    const y = KEYS + down * 10;
    if (lit > 0.03) glow(c, seal, x + KEY / 2, y + 40, 96, lit * 0.8);
    slab(c, CAPS[n] ?? "#3a3460", x + 3, y + 5, KEY - 6, 62 - down * 10, 9);
    slab(c, CAPS[n] ? "#ffffff2e" : "#5a5288", x + 7, y, KEY - 14, 13, 6);
    c.globalAlpha = lit;
    slab(c, seal, x + 7, y, KEY - 14, 13, 6);
    c.globalAlpha = 1;
    c.fillStyle = "#d9d3f2b8";
    c.fillText(LABELS[n], x + KEY / 2, y + 45);
  }
  c.restore();
  slab(c, fade(c, KEYS + 66, KEYS + 96, "#2a2445", "#171328"), 0, KEYS + 66, wide, 30);
  slab(c, `${seal}90`, 0, KEYS + 66, wide, 2);
}

export function movie(canvas: HTMLCanvasElement, view?: View): Movie {
  const c = canvas.getContext("2d", { alpha: false })!;
  let t = START_S;
  let last = 0;
  let frame = 0;
  let hopAt = -9;
  let seal = "#89b4fa";

  function draw(): void {
    if (!canvas.height) return;
    const { zoom, at: place, keys } = view ?? (canvas.width < canvas.height ? TALL : WIDE);
    const size = (canvas.height / HIGH) * zoom;
    const wide = canvas.width / size;
    const at = wide * place;
    const from = t * PACE * STEP * 2;
    const air = t - hopAt < HOP_S ? (t - hopAt) / HOP_S : 0;
    c.setTransform(1, 0, 0, 1, 0, 0);
    slab(c, "#0a0813", 0, 0, canvas.width, canvas.height);
    slab(c, "#1a1438", 0, 0, canvas.width, canvas.height / 2);
    c.setTransform(size, 0, 0, size, 0, canvas.height * keys - KEYS * size);
    c.lineCap = c.lineJoin = "round";
    slab(c, fade(c, 0, DESK, "#1a1438", "#35214f", "#5b3260"), 0, 0, wide, DESK);
    pass(c, WALL, 3100, from * 0.1, DESK - 60, wide, t);
    pass(c, SKYLINE, 3100, from * 0.3, DESK, wide, t);
    slab(c, fade(c, DESK - 6, HIGH, "#4a2d55", "#241733", "#0a0813"), 0, DESK - 6, wide, HIGH - DESK + 6);
    slab(c, "#8a5a7c", 0, DESK - 6, wide, 3);
    pass(c, THINGS, 3000, from * 0.62, DESK + 28, wide, t);
    c.font = '600 19px "Segoe UI", system-ui, sans-serif';
    c.textAlign = "center";
    keyboard(c, t, wide, at, seal, air > 0);
    disc(c, "#07051180", at, KEYS + 5, 62 - Math.sin(air * Math.PI) * 26, 7);
    c.save();
    c.translate(at, KEYS + 2 - Math.sin(air * Math.PI) * 130);
    runner(c, t, seal, air);
    c.restore();
  }

  function tick(now: number): void {
    frame = requestAnimationFrame(tick);
    if (now - last < 14) return; // 60 pictures a second are enough, also on a 240 Hz screen
    t += Math.min(0.05, (now - last) / 1000);
    last = now;
    draw();
  }

  new ResizeObserver(() => {
    const sharp = Math.min(devicePixelRatio, 2, 1440 / Math.max(1, canvas.clientHeight));
    canvas.width = Math.round(canvas.clientWidth * sharp);
    canvas.height = Math.round(canvas.clientHeight * sharp);
    draw();
  }).observe(canvas);

  return {
    play() {
      if (frame) return;
      last = performance.now();
      frame = requestAnimationFrame(tick);
    },
    pause() {
      cancelAnimationFrame(frame);
      frame = 0;
    },
    hop() { hopAt = t; },
    carry(color) { seal = color; },
    skim(seconds) {
      t += seconds;
      if (!frame) draw();
    },
  };
}
