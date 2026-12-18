// Canvas-drawn art for the office: the wall paintings, the LoopX logo and the sign plates.
// Every function takes THREE rather than importing it, and draws with the given seeded rng so
// the room looks the same on every load.

function canvasOf(w, h) {
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  return c;
}

function textureOf(THREE, canvas) {
  const t = new THREE.CanvasTexture(canvas);
  t.colorSpace = THREE.SRGBColorSpace;
  return t;
}

const PALETTES = [
  ["#ff6b6b", "#ffd24a", "#4bc0c8", "#2f3a8f"],
  ["#f4a6c3", "#7aa2ff", "#5ee0b5", "#ffc46b"],
  ["#e0732a", "#3f9a4a", "#f2e9d8", "#1f2a44"],
];

/// One of seven abstract paintings: 0 sunset hills, 1 shapes, 2 neural net,
/// 3 waves, 4 bubbles, 5 robot face, 6 grid blocks.
export function paintingTexture(THREE, kind, rng) {
  const w = 512, h = 384, c = canvasOf(w, h), x = c.getContext("2d");
  const pal = PALETTES[Math.floor(rng() * 3)];
  if (kind === 0) {
    const g = x.createLinearGradient(0, 0, 0, h);
    g.addColorStop(0, "#2b3a8f");
    g.addColorStop(0.55, "#ff8a5c");
    g.addColorStop(1, "#ffd98a");
    x.fillStyle = g;
    x.fillRect(0, 0, w, h);
    x.fillStyle = "#fff2b0";
    x.beginPath();
    x.arc(w * 0.65, h * 0.52, 60, 0, 7);
    x.fill();
    [["#3b2a5a", 0.62], ["#2a1f45", 0.75], ["#1a1432", 0.88]].forEach(([col, y], i) => {
      x.fillStyle = col;
      x.beginPath();
      x.moveTo(0, h);
      for (let px = 0; px <= w; px += 16) x.lineTo(px, h * y + Math.sin(px * 0.02 + i * 2) * 22);
      x.lineTo(w, h);
      x.fill();
    });
  } else if (kind === 1) {
    x.fillStyle = "#f2e9d8";
    x.fillRect(0, 0, w, h);
    for (let i = 0; i < 7; i++) {
      x.fillStyle = pal[i % 4];
      const a = rng() * w * 0.7, b = rng() * h * 0.6, s = 60 + rng() * 140;
      if (i % 3 === 0) {
        x.beginPath();
        x.arc(a + s / 2, b + s / 2, s / 2, 0, 7);
        x.fill();
      } else if (i % 3 === 1) {
        x.fillRect(a, b, s, s * 0.6);
      } else {
        x.beginPath();
        x.moveTo(a, b + s);
        x.lineTo(a + s, b + s);
        x.lineTo(a + s / 2, b);
        x.fill();
      }
    }
    x.strokeStyle = "#1f2a44";
    x.lineWidth = 6;
    x.beginPath();
    x.moveTo(0, h * 0.7);
    x.lineTo(w, h * 0.3);
    x.stroke();
  } else if (kind === 2) {
    x.fillStyle = "#0f1226";
    x.fillRect(0, 0, w, h);
    const layers = [3, 5, 5, 2];
    const pts = layers.map((n, li) => Array.from({ length: n }, (_, i) => [60 + li * (w - 120) / 3, h / 2 + (i - (n - 1) / 2) * 62]));
    x.lineWidth = 1.5;
    x.strokeStyle = "rgba(122,162,255,.4)";
    for (let l = 0; l < 3; l++) {
      for (const a of pts[l]) {
        for (const b of pts[l + 1]) {
          x.beginPath();
          x.moveTo(a[0], a[1]);
          x.lineTo(b[0], b[1]);
          x.stroke();
        }
      }
    }
    pts.flat().forEach((p, i) => {
      x.fillStyle = ["#7AA2FF", "#5EE0B5", "#FF8DB8", "#FFC46B"][i % 4];
      x.beginPath();
      x.arc(p[0], p[1], 13, 0, 7);
      x.fill();
    });
  } else if (kind === 3) {
    x.fillStyle = "#fbf3e4";
    x.fillRect(0, 0, w, h);
    for (let i = 0; i < 14; i++) {
      x.strokeStyle = ["#2f3a8f", "#4bc0c8", "#ff6b6b", "#ffd24a"][i % 4];
      x.lineWidth = 5;
      x.beginPath();
      for (let px = 0; px <= w; px += 8) {
        const y = 40 + i * 22 + Math.sin(px * 0.015 + i * 0.5) * 26;
        if (px) x.lineTo(px, y);
        else x.moveTo(px, y);
      }
      x.stroke();
    }
  } else if (kind === 4) {
    x.fillStyle = pal[3];
    x.fillRect(0, 0, w, h);
    x.globalAlpha = 0.55;
    for (let i = 0; i < 22; i++) {
      x.fillStyle = pal[i % 3];
      x.beginPath();
      x.arc(rng() * w, rng() * h, 30 + rng() * 80, 0, 7);
      x.fill();
    }
    x.globalAlpha = 1;
  } else if (kind === 5) {
    x.fillStyle = pal[1];
    x.fillRect(0, 0, w, h);
    x.fillStyle = "#e8ecf2";
    x.beginPath();
    x.roundRect(w * 0.28, h * 0.22, w * 0.44, h * 0.55, 40);
    x.fill();
    x.fillStyle = "#1f2a44";
    [0.4, 0.6].forEach((fx) => {
      x.beginPath();
      x.arc(w * fx, h * 0.45, 28, 0, 7);
      x.fill();
    });
    x.fillStyle = "#5ee0b5";
    [0.4, 0.6].forEach((fx) => {
      x.beginPath();
      x.arc(w * fx, h * 0.45, 12, 0, 7);
      x.fill();
    });
    x.fillRect(w * 0.4, h * 0.62, w * 0.2, 10);
    x.strokeStyle = "#1f2a44";
    x.lineWidth = 8;
    x.beginPath();
    x.moveTo(w / 2, h * 0.22);
    x.lineTo(w / 2, h * 0.1);
    x.stroke();
    x.fillStyle = "#ff6b6b";
    x.beginPath();
    x.arc(w / 2, h * 0.09, 14, 0, 7);
    x.fill();
  } else {
    x.fillStyle = "#f6f2e8";
    x.fillRect(0, 0, w, h);
    x.fillStyle = "#d1453b";
    x.fillRect(20, 20, w * 0.45, h * 0.5);
    x.fillStyle = "#2f5bd1";
    x.fillRect(w * 0.7, h * 0.55, w * 0.25, h * 0.35);
    x.fillStyle = "#ffd24a";
    x.fillRect(w * 0.55, 20, w * 0.15, h * 0.3);
    x.fillStyle = "#111";
    [[w * 0.5, 0, 10, h], [0, h * 0.6, w, 10], [w * 0.7, h * 0.35, w * 0.3, 10], [w * 0.7, h * 0.55, 10, h * 0.45]]
      .forEach((r) => x.fillRect(r[0], r[1], r[2], r[3]));
  }
  return textureOf(THREE, c);
}

/// The LoopX mark on a transparent background: the app icon tile and the "LoopX" name image
/// (ink lettering, for the light wall), both served under /brand/. Drawn on a 1400x480 canvas
/// (aspect 35:12); the images load asynchronously, so the texture fills in once both arrive.
export function logoTexture(THREE) {
  const c = canvasOf(1400, 480), x = c.getContext("2d");
  const tex = textureOf(THREE, c);
  const mark = new Image(), name = new Image();
  let loaded = 0;
  const draw = () => {
    if (++loaded < 2) return;
    x.drawImage(mark, 40, 40, 400, 400);
    const h = 300, w = Math.min(880, name.naturalWidth * h / name.naturalHeight);
    x.drawImage(name, 480, 90, w, h);
    tex.needsUpdate = true;
  };
  mark.onload = draw;
  name.onload = draw;
  mark.src = "/brand/mark.png";
  name.src = "/brand/name-light.png";
  return tex;
}

/// A rounded sign plate with one line of (already translated) text, shrunk to fit.
export function signTexture(THREE, text, { width, height, background, color, size }) {
  const c = canvasOf(width, height), x = c.getContext("2d");
  x.fillStyle = background;
  x.beginPath();
  x.roundRect(4, 4, width - 8, height - 8, height * 0.22);
  x.fill();
  let px = size;
  const font = (n) => "600 " + n + "px -apple-system,system-ui,sans-serif";
  x.font = font(px);
  while (px > 12 && x.measureText(text).width > width - 48) {
    px -= 2;
    x.font = font(px);
  }
  x.fillStyle = color;
  x.textAlign = "center";
  x.textBaseline = "middle";
  x.fillText(text, width / 2, height / 2 + 2);
  return textureOf(THREE, c);
}
