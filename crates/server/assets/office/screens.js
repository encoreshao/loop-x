// What the office's displays show, all of it live: each colleague's monitor (the task they are on
// and how far it is, or the time when they are idle), their second one (their automations), the
// meeting room's board of every automation, and the big screen with the work going on and the day
// at a glance. All of it is canvas text, so a loop name is never markup.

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

const INK = "#1c2430", SOFT = "#66738a", LINE = "#e3e8f0", PAPER = "#f7f9fc";

function rounded(x, left, y, w, h, r, color) {
  x.fillStyle = color;
  x.beginPath();
  x.roundRect(left, y, w, h, r);
  x.fill();
}
function dot(x, cx, cy, r, color) {
  x.fillStyle = color;
  x.beginPath();
  x.arc(cx, cy, r, 0, 7);
  x.fill();
}
function sheet(x, w, h) {
  x.textAlign = "left";
  x.textBaseline = "alphabetic";
  x.fillStyle = PAPER;
  x.fillRect(0, 0, w, h);
}

/// How far some work is: a bar per step (`done`, `current`, `todo` or `stopped`). `beat` (0-1)
/// makes the current one breathe.
function stepsBar(x, steps, left, y, w, h, color, beat) {
  const gap = 8, each = (w - gap * (steps.length - 1)) / steps.length;
  steps.forEach((s, i) => {
    const at = left + i * (each + gap);
    rounded(x, at, y, each, h, h / 2, "#dfe5ee");
    if (s === "done") rounded(x, at, y, each, h, h / 2, color);
    if (s === "stopped") rounded(x, at, y, each, h, h / 2, "#e5484d");
    if (s === "current") rounded(x, at, y, each * (beat === null ? 0.5 : 0.35 + 0.4 * (0.5 - 0.5 * Math.cos(beat * Math.PI * 2))), h, h / 2, color);
  });
}
/// The bar of a run that does not say how far it is.
function movingBar(x, left, y, w, h, color, beat) {
  rounded(x, left, y, w, h, h / 2, "#dfe5ee");
  if (beat !== null) rounded(x, left + w * 0.72 * (0.5 - 0.5 * Math.cos(beat * Math.PI * 2)), y, w * 0.28, h, h / 2, color);
}

/// The task a colleague is on: `task` is `{title, status, stage, scope, step, elapsed, steps, now,
/// part, more, color, ink}`.
export function drawTask(x, w, h, task, who, beat) {
  sheet(x, w, h);
  rounded(x, 0, 0, w, 56, 0, "#ffffff");
  x.fillStyle = LINE;
  x.fillRect(0, 56, w, 2);
  ["#ff5f57", "#febc2e", "#28c840"].forEach((c, i) => dot(x, 28 + i * 26, 28, 8, c));
  line(x, who, 118, 37, w - 140, `500 24px ${SANS}`, SOFT);
  x.textAlign = "right";
  const spent = task.elapsed ? line(x, task.elapsed, w - 36, 112, 160, `600 30px ${SANS}`, SOFT) : 0;
  x.textAlign = "left";
  dot(x, 48, 102, 11, task.color);
  line(x, task.status + (task.more ? `  +${task.more}` : ""), 72, 112, w - 130 - spent, `600 30px ${SANS}`, task.ink);
  line(x, task.title, 36, 186, w - 72, `700 50px ${SANS}`, INK);
  const about = [task.scope, task.stage].filter(Boolean).join("  ·  ");
  if (about) line(x, about, 36, 238, w - 72, `500 30px ${SANS}`, SOFT);
  // The step has its own line above the bar; the log line only when it says more.
  const said = task.step === task.now ? "" : task.step;
  if (said) line(x, "› " + said, 36, 296, w - 72, `500 28px ${MONO}`, "#2563c9");
  if (task.steps && task.steps.length) {
    x.textAlign = "right";
    const part = line(x, task.part, w - 36, 352, 160, `600 26px ${SANS}`, SOFT);
    x.textAlign = "left";
    if (task.now) line(x, task.now, 36, 352, w - 100 - part, `600 26px ${SANS}`, INK);
    stepsBar(x, task.steps, 36, h - 48, w - 72, 16, task.color, beat);
  } else movingBar(x, 36, h - 48, w - 72, 14, task.color, beat);
}

/// An idle monitor: a quiet wallpaper with the time, and what runs next.
export function drawIdle(x, w, h, time, next = "") {
  const g = x.createLinearGradient(0, 0, w, h);
  g.addColorStop(0, "#5b8def");
  g.addColorStop(0.55, "#8f9df0");
  g.addColorStop(1, "#e2a9c8");
  x.fillStyle = g;
  x.fillRect(0, 0, w, h);
  for (const [cx, r, a] of [[0.2, 0.5, 0.12], [0.75, 0.62, 0.1], [0.5, 0.4, 0.1]]) dot(x, w * cx, h * 1.05, w * r, `rgba(255,255,255,${a})`);
  x.textAlign = "center";
  x.textBaseline = "alphabetic";
  x.fillStyle = "#ffffff";
  x.font = `300 128px ${SANS}`;
  x.fillText(time, w / 2, h / 2 + 24);
  if (next) line(x, next, w / 2, h / 2 + 96, w - 80, `500 32px ${SANS}`, "rgba(255,255,255,.95)");
}

/// A second monitor: the automations its owner looks after (`rows` as in `drawBoard`).
export function drawMine(x, w, h, rows, heading, empty) {
  sheet(x, w, h);
  line(x, heading, 32, 58, w - 64, `700 34px ${SANS}`, INK);
  if (!rows.length) line(x, empty, 32, 122, w - 64, `500 28px ${SANS}`, SOFT);
  rows.slice(0, 4).forEach((r, i) => {
    const y = 82 + i * 82;
    rounded(x, 24, y, w - 48, 72, 14, "#ffffff");
    dot(x, 54, y + 36, 9, r.color);
    line(x, r.title, 80, y + 32, w - 130, `600 27px ${SANS}`, INK);
    line(x, [r.status, r.detail].filter(Boolean).join(" · "), 80, y + 60, w - 130, `500 21px ${SANS}`, SOFT);
  });
}

const ROWS = 6;

/// The board: one row per automation in `rows` (`{title, status, detail, who, color, ink}`), or `empty`.
export function drawBoard(x, w, h, rows, { heading, empty, time }) {
  sheet(x, w, h);
  line(x, heading, 48, 84, w - 300, `700 50px ${SANS}`, INK);
  x.textAlign = "right";
  line(x, time, w - 48, 82, 200, `400 46px ${SANS}`, SOFT);
  if (!rows.length) {
    x.textAlign = "center";
    line(x, empty, w / 2, h / 2 + 40, w - 120, `500 44px ${SANS}`, SOFT);
    return;
  }
  const over = rows.length > ROWS ? rows.length - ROWS + 1 : 0;
  rows.slice(0, over ? ROWS - 1 : ROWS).forEach((r, i) => {
    const y = 122 + i * 94;
    rounded(x, 48, y, w - 96, 82, 16, "#ffffff");
    dot(x, 82, y + 41, 11, r.color);
    x.textAlign = "right";
    const who = line(x, r.who, w - 76, y + 51, 220, `500 28px ${SANS}`, SOFT);
    x.textAlign = "left";
    const max = w - 232 - who;
    line(x, r.title, 112, y + 38, max, `600 32px ${SANS}`, INK);
    const status = line(x, r.status, 112, y + 68, max, `600 23px ${SANS}`, r.ink);
    if (r.detail) line(x, r.detail, 128 + status, y + 68, max - status - 16, `500 23px ${SANS}`, SOFT);
  });
  x.textAlign = "left";
  if (over) line(x, `+${over}`, 82, 122 + (ROWS - 1) * 94 + 50, 200, `600 34px ${SANS}`, SOFT);
}

/// The big screen. `now`: the work going on (`{title, scope, who, elapsed, steps, now, part, color}`);
/// `counts`: `[{label, n, color}]`; `recent`: automations as in `drawBoard`, for when it is quiet.
export function drawWork(x, w, h, { now, counts, recent }, { heading, quiet, time, beat }) {
  sheet(x, w, h);
  line(x, heading, 48, 88, w - 300, `700 54px ${SANS}`, INK);
  x.textAlign = "right";
  line(x, time, w - 48, 86, 220, `400 50px ${SANS}`, SOFT);
  x.textAlign = "left";
  const each = (w - 96 - 20 * (counts.length - 1)) / counts.length;
  counts.forEach((c, i) => {
    const left = 48 + i * (each + 20);
    rounded(x, left, 122, each, 112, 20, "#ffffff");
    const n = line(x, String(c.n), left + 28, 200, 160, `700 60px ${SANS}`, c.n ? c.ink : "#9aa5b8");
    line(x, c.label, left + 46 + n, 194, each - n - 66, `500 30px ${SANS}`, SOFT);
  });
  if (!now.length) {
    line(x, quiet, 48, 306, w - 96, `600 34px ${SANS}`, INK);
    recent.slice(0, 4).forEach((r, i) => {
      const y = 334 + i * 90;
      rounded(x, 48, y, w - 96, 78, 16, "#ffffff");
      dot(x, 84, y + 39, 10, r.color);
      x.textAlign = "right";
      const said = line(x, r.detail || r.status, w - 80, y + 49, 460, `500 27px ${SANS}`, SOFT);
      x.textAlign = "left";
      line(x, r.title, 112, y + 50, w - 230 - said, `600 32px ${SANS}`, INK);
    });
    return;
  }
  now.slice(0, 3).forEach((t, i) => {
    const y = 262 + i * 146;
    rounded(x, 48, y, w - 96, 130, 20, "#ffffff");
    x.textAlign = "right";
    const right = line(x, [t.who, t.elapsed].filter(Boolean).join(" · "), w - 80, y + 48, 320, `500 27px ${SANS}`, SOFT);
    x.textAlign = "left";
    line(x, t.title, 80, y + 50, w - 190 - right, `600 36px ${SANS}`, INK);
    x.textAlign = "right";
    const part = t.part ? line(x, t.part, w - 80, y + 88, 160, `600 25px ${SANS}`, SOFT) : 0;
    x.textAlign = "left";
    line(x, [t.scope, t.now].filter(Boolean).join(" · "), 80, y + 88, w - 200 - part, `500 26px ${SANS}`, SOFT);
    if (t.steps.length) stepsBar(x, t.steps, 80, y + 104, w - 160, 12, t.color, beat);
    else movingBar(x, 80, y + 104, w - 160, 12, t.color, beat);
  });
}
