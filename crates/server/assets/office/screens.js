// What the office's displays show: each colleague's monitor (the loop they are on, or a clock when
// they are idle) and the meeting room's board of every loop that is running, waiting or failed.
// All of it is canvas text, so a loop name is never markup.

const SANS = "-apple-system,system-ui,sans-serif", MONO = "ui-monospace,Menlo,monospace";

/// A display of `w` x `h` pixels; `paint(key, draw)` redraws it only when `key` changed.
export function createDisplay(THREE, w, h) {
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  const tex = new THREE.CanvasTexture(c);
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.anisotropy = 8;
  let shown = null;
  return {
    material: new THREE.MeshBasicMaterial({ map: tex, toneMapped: false }),
    paint(key, draw) {
      if (key === shown) return;
      shown = key;
      draw(c.getContext("2d"), w, h);
      tex.needsUpdate = true;
    },
  };
}

/// `text` on one line at (left, y), cut with an ellipsis at `max` pixels; returns its width.
function line(x, text, left, y, max, font, color) {
  x.font = font;
  x.fillStyle = color;
  let s = text;
  if (x.measureText(s).width > max) {
    const chars = [...s];
    while (chars.length && x.measureText(chars.join("") + "…").width > max) chars.pop();
    s = chars.join("") + "…";
  }
  x.fillText(s, left, y);
  return x.measureText(s).width;
}

function pill(x, text, left, y, max, color) {
  x.font = `600 28px ${SANS}`;
  const w = Math.min(max, x.measureText(text).width + 36);
  x.fillStyle = color;
  x.beginPath();
  x.roundRect(left, y, w, 46, 23);
  x.fill();
  line(x, text, left + 18, y + 33, w - 34, `600 28px ${SANS}`, "#10131a");
  return w;
}

/// The loop a colleague is on: `task` is `{title, status, stage, scope, step, more, color}`; `beat`
/// (0-1) moves the activity bar of a running one, null leaves it empty.
export function drawTask(x, w, h, task, who, beat) {
  x.textAlign = "left";
  x.textBaseline = "alphabetic";
  x.fillStyle = "#10151e";
  x.fillRect(0, 0, w, h);
  x.fillStyle = "#1d2431";
  x.fillRect(0, 0, w, 48);
  ["#ff5f57", "#febc2e", "#28c840"].forEach((c, i) => {
    x.fillStyle = c;
    x.beginPath();
    x.arc(28 + i * 26, 24, 8, 0, 7);
    x.fill();
  });
  line(x, who, 118, 33, w - 140, `500 24px ${SANS}`, "#9aa6b8");

  x.fillStyle = task.color;
  x.beginPath();
  x.arc(48, 97, 11, 0, 7);
  x.fill();
  line(x, task.status + (task.more ? `  +${task.more}` : ""), 72, 107, w - 110, `600 30px ${SANS}`, task.color);
  line(x, task.title, 36, 176, w - 72, `700 52px ${SANS}`, "#ffffff");

  let left = 36;
  if (task.stage) left += pill(x, task.stage, left, 208, w * 0.6, task.color) + 18;
  if (task.scope) line(x, task.scope, left, 242, w - left - 36, `600 32px ${SANS}`, "#c9d4e6");
  if (task.step) line(x, "› " + task.step, 36, 320, w - 72, `500 32px ${MONO}`, "#8fd0ff");

  x.fillStyle = "#263043";
  x.beginPath();
  x.roundRect(36, h - 52, w - 72, 14, 7);
  x.fill();
  if (beat !== null) {
    const span = w - 72, bar = span * 0.28;
    x.fillStyle = task.color;
    x.beginPath();
    x.roundRect(36 + (span - bar) * (0.5 - 0.5 * Math.cos(beat * Math.PI * 2)), h - 52, bar, 14, 7);
    x.fill();
  }
}

/// An idle monitor: a quiet wallpaper with the time.
export function drawIdle(x, w, h, time) {
  const g = x.createLinearGradient(0, 0, w, h);
  g.addColorStop(0, "#1b3560");
  g.addColorStop(0.55, "#3b5f9c");
  g.addColorStop(1, "#7a6fa8");
  x.fillStyle = g;
  x.fillRect(0, 0, w, h);
  for (const [cx, r, a] of [[0.2, 0.5, 0.07], [0.75, 0.62, 0.06], [0.5, 0.4, 0.05]]) {
    x.fillStyle = `rgba(255,255,255,${a})`;
    x.beginPath();
    x.arc(w * cx, h * 1.05, w * r, 0, 7);
    x.fill();
  }
  x.textAlign = "center";
  x.textBaseline = "alphabetic";
  x.fillStyle = "rgba(255,255,255,.92)";
  x.font = `300 120px ${SANS}`;
  x.fillText(time, w / 2, h / 2 + 24);
}

/// A second monitor's picture: source code, with a chart beneath it.
export function drawCode(x, w, h, R) {
  x.fillStyle = "#12161f";
  x.fillRect(0, 0, w, h);
  x.fillStyle = "#1a202c";
  x.fillRect(0, 0, 110, h);
  for (let i = 0; i < 12; i++) {
    x.fillStyle = "#334058";
    x.fillRect(18 + (i % 3) * 8, 26 + i * 30, 46 + R() * 24, 9);
  }
  const ink = ["#7aa2ff", "#5ee0b5", "#ffc46b", "#c9d4e6", "#ff8db8"];
  let indent = 0;
  for (let y = 28; y < h * 0.62; y += 22) {
    let left = 136 + indent * 26;
    for (let n = 2 + Math.floor(R() * 4); n > 0; n--) {
      const len = 24 + R() * 80;
      if (left + len > w - 24) break;
      x.fillStyle = ink[Math.floor(R() * ink.length)];
      x.globalAlpha = 0.85;
      x.fillRect(left, y, len, 9);
      left += len + 12;
    }
    indent = Math.max(0, Math.min(4, indent + Math.floor(R() * 3) - 1));
  }
  x.globalAlpha = 1;
  x.fillStyle = "#0c0f16";
  x.fillRect(110, h * 0.66, w - 110, h * 0.34);
  for (let i = 0; i < 16; i++) {
    const bar = (0.2 + R() * 0.7) * h * 0.24;
    x.fillStyle = i % 4 === 3 ? "#5ee0b5" : "#3f64b8";
    x.fillRect(136 + i * ((w - 170) / 16), h - 16 - bar, 20, bar);
  }
}

const ROWS = 6;

/// The board: one row per loop in `rows` (`{title, status, detail, who, color}`), or `empty`.
export function drawBoard(x, w, h, rows, { heading, empty, time }) {
  x.textAlign = "left";
  x.textBaseline = "alphabetic";
  x.fillStyle = "#0e131c";
  x.fillRect(0, 0, w, h);
  line(x, heading, 48, 84, w - 300, `700 50px ${SANS}`, "#ffffff");
  x.textAlign = "right";
  line(x, time, w - 48, 82, 200, `400 46px ${SANS}`, "#9aa6b8");
  x.fillStyle = "#263043";
  x.fillRect(48, 112, w - 96, 2);
  if (!rows.length) {
    x.textAlign = "center";
    line(x, empty, w / 2, h / 2 + 40, w - 120, `500 44px ${SANS}`, "#9aa6b8");
    return;
  }
  const over = rows.length > ROWS ? rows.length - ROWS + 1 : 0;
  rows.slice(0, over ? ROWS - 1 : ROWS).forEach((r, i) => {
    const y = 132 + i * 92;
    x.fillStyle = "#171e2b";
    x.beginPath();
    x.roundRect(48, y, w - 96, 80, 14);
    x.fill();
    x.fillStyle = r.color;
    x.beginPath();
    x.roundRect(48, y, 10, 80, 5);
    x.fill();
    x.textAlign = "right";
    const who = line(x, r.who, w - 76, y + 50, 220, `500 28px ${SANS}`, "#c9d4e6");
    x.textAlign = "left";
    const max = w - 200 - who;
    line(x, r.title, 82, y + 37, max, `600 32px ${SANS}`, "#ffffff");
    const status = line(x, r.status, 82, y + 67, max, `600 23px ${SANS}`, r.color);
    if (r.detail) line(x, r.detail, 98 + status, y + 67, max - status - 16, `500 23px ${SANS}`, "#9aa6b8");
  });
  x.textAlign = "left";
  if (over) line(x, `+${over}`, 82, 132 + (ROWS - 1) * 92 + 50, 200, `600 34px ${SANS}`, "#9aa6b8");
}
