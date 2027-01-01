// What several buildings share beyond the furniture: textures in metres, glazing, leafy planting,
// and things outdoors (paths, a city, merged props). Everything takes THREE or the pieces kit.

const V = new URL(import.meta.url).search.replace(/&?try=\d+/, "");
const { drawn, mergeParts } = await import("../kit.js" + V);

export const HALF = Math.PI / 2;
/// 0 below `a`, 1 above `b`, eased between.
export const step = (a, b, v) => {
  const t = Math.max(0, Math.min(1, (v - a) / (b - a)));
  return t * t * (3 - 2 * t);
};
/// `n` points of a circle, as a polygon.
export const disc = (x, z, r, n = 48) => Array.from({ length: n }, (_, i) => [x + Math.cos((i / n) * 6.28319) * r, z + Math.sin((i / n) * 6.28319) * r]);

// ---------- textures ----------

/// Stone slabs in a stretcher bond: `hsl` the stone, `n` rows to the tile, veined when `vein`.
export const slabs = (THREE, R, [h, s, l], n, repeat, vein = 0) =>
  drawn(THREE, 1024, 1024, (x, w) => {
    const t = w / n;
    for (let j = 0; j < n; j++) for (let i = -1; i < n; i++) {
      const px = (i + (j % 2) / 2) * t;
      x.fillStyle = `hsl(${h + R() * 4},${s}%,${l + (R() - 0.5) * 4}%)`;
      x.fillRect(px, j * t, t + 1, t + 1);
    }
    for (let i = 0; i < 9000; i++) {
      x.fillStyle = R() > 0.5 ? "rgba(255,255,255,.1)" : "rgba(60,50,40,.06)";
      x.fillRect(R() * w, R() * w, 1 + R() * 3, 1 + R() * 2);
    }
    for (let i = 0; i < vein; i++) {
      let px = R() * w, py = R() * w;
      const a = 0.5 + R() * 0.5;
      x.strokeStyle = `rgba(110,105,100,${0.08 + R() * 0.18})`;
      x.lineWidth = 1 + R() * 3;
      x.beginPath();
      x.moveTo(px, py);
      for (let k = 0; k < 9; k++) x.lineTo((px += Math.cos(a) * 46 + (R() - 0.5) * 40), (py += Math.sin(a) * 46 + (R() - 0.5) * 40));
      x.stroke();
    }
    x.fillStyle = "rgba(70,62,54,.22)";
    for (let j = 0; j < n; j++) {
      x.fillRect(0, j * t, w, 2);
      for (let i = 0; i < n; i++) x.fillRect((i + (j % 2) / 2) * t, j * t, 2, t);
    }
  }, repeat);

/// Wooden boards laid in chevrons.
export const chevron = (THREE, R, [h, s, l], repeat) =>
  drawn(THREE, 1024, 1024, (x, w) => {
    const cols = 8, cw = w / cols, bh = w / 16;
    for (let c = 0; c < cols; c++) for (let r = -3; r < 18; r++) {
      const up = c % 2 ? cw * 0.8 : 0, down = c % 2 ? 0 : cw * 0.8, seed = Math.sin(c * 91.7 + ((r + 16) % 16) * 37.3) * 43758.5;
      const v = seed - Math.floor(seed);
      x.fillStyle = `hsl(${h + v * 4},${s}%,${l + (v - 0.5) * 9}%)`;
      x.beginPath();
      x.moveTo(c * cw, r * bh + up);
      x.lineTo((c + 1) * cw, r * bh + down);
      x.lineTo((c + 1) * cw, (r + 1) * bh + down);
      x.lineTo(c * cw, (r + 1) * bh + up);
      x.fill();
      x.strokeStyle = "rgba(20,12,6,.35)";
      x.lineWidth = 1.5;
      x.stroke();
    }
    for (let i = 0; i < 2600; i++) {
      x.fillStyle = R() > 0.5 ? "rgba(255,230,200,.05)" : "rgba(0,0,0,.07)";
      x.fillRect(R() * w, R() * w, 14 + R() * 30, 1);
    }
  }, repeat);

/// Brickwork, 2 metres to the tile.
export const brick = (THREE, R, [h, s, l]) =>
  drawn(THREE, 1024, 1024, (x, w) => {
    x.fillStyle = `hsl(${h + 8},${s * 0.35}%,${l + 18}%)`;
    x.fillRect(0, 0, w, w);
    const rows = 26, bh = w / rows, bw = w / 8;
    for (let r = 0; r < rows; r++) for (let i = -1; i < 8; i++) {
      const px = (i + (r % 2) / 2) * bw, seed = Math.sin(((i + 8) % 8) * 12.9 + r * 78.2) * 43758.5, v = seed - Math.floor(seed);
      x.fillStyle = `hsl(${h + (v - 0.5) * 8},${s + (v - 0.5) * 12}%,${l + (((v * 7) % 1) - 0.5) * 15}%)`;
      x.fillRect(px + 3, r * bh + 3, bw - 6, bh - 6);
    }
    for (let i = 0; i < 7000; i++) {
      x.fillStyle = R() > 0.5 ? "rgba(255,240,225,.07)" : "rgba(0,0,0,.1)";
      x.fillRect(R() * w, R() * w, 2 + R() * 3, 2);
    }
  }, [1, 1]);

/// Split stone laid in thin courses, about 2 metres to the tile.
export const ledger = (THREE, R, [h, s, l]) =>
  drawn(THREE, 512, 512, (x, w) => {
    for (let y = 0; y < w; ) {
      const t = 10 + R() * 18;
      for (let px = 0; px < w; ) {
        const len = 60 + R() * 130;
        x.fillStyle = `hsl(${h + R() * 6},${s + R() * 5}%,${l + (R() - 0.5) * 9}%)`;
        x.fillRect(px, y, len, t);
        x.fillStyle = "rgba(60,48,34,.22)";
        x.fillRect(px, y, 1.5, t);
        px += len;
      }
      x.fillStyle = "rgba(60,48,34,.3)";
      x.fillRect(0, y, w, 1.5);
      y += t;
    }
  }, [1, 1]);

/// A box whose texture is laid in metres, `size` metres to the tile, so walls of any length match.
export function metreBox(THREE, w, h, d, x = 0, y = 0, z = 0, size = 2) {
  const g = new THREE.BoxGeometry(w, h, d), p = g.attributes.position, n = g.attributes.normal, t = g.attributes.uv;
  for (let i = 0; i < p.count; i++) {
    const px = p.getX(i) + x, py = p.getY(i) + y, pz = p.getZ(i) + z;
    if (Math.abs(n.getY(i)) > 0.5) t.setXY(i, px / size, pz / size);
    else t.setXY(i, (Math.abs(n.getX(i)) > 0.5 ? pz : px) / size, py / size);
  }
  return g;
}

// ---------- building ----------

/// A glass wall from `a` to `b` (`[x, z]`): `bays` panes `h` high with slim posts, and a rail at
/// every height of `rails`.
export function glazed(p, g, a, b, { h, bays, mat, rails = [], post = [0.05, 0.14] }) {
  const { kit, mats } = p, dx = b[0] - a[0], dz = b[1] - a[1], len = Math.hypot(dx, dz), s = kit.group(a[0], 0, a[1], Math.atan2(-dz, dx), g);
  kit.plane(len, h, mats.glass, len / 2, h / 2, 0, 0, s).renderOrder = 1;
  for (let i = 0; i <= bays; i++) kit.box(post[0], h, post[1], mat, (len * i) / bays, h / 2, 0, s, 0);
  for (const y of [0.04, h - 0.04, ...rails]) kit.box(len, 0.07, 0.1, mat, len / 2, y, 0, s, 0);
  return s;
}

/// A wall `len` long in its own frame (the room towards +z) in the tiled material `mat`, with
/// gridded steel windows over the spans in `wins`, from `y0` to `y1`.
export function masonry(p, THREE, g, len, h, wins, mat, frame, { y0 = 1.1, y1 = 3.7, pane = 0.55, offset = 0 } = {}) {
  const { kit, mats } = p, wall = (a, b, lo, hi) => b > a && kit.add(metreBox(THREE, b - a, hi - lo, 0.3, (a + b) / 2 + offset, (lo + hi) / 2, 0), mat, (a + b) / 2, (lo + hi) / 2, -0.15, g);
  let cur = 0;
  for (const [a, b] of wins) {
    const w = b - a, mid = (a + b) / 2, cols = Math.max(2, Math.round(w / pane)), rows = Math.max(2, Math.round((y1 - y0) / pane));
    wall(cur, a, 0, h);
    wall(a, b, 0, y0);
    wall(a, b, y1, h);
    kit.plane(w, y1 - y0, mats.glass, mid, (y0 + y1) / 2, -0.14, 0, g).renderOrder = 1;
    for (let i = 0; i <= cols; i++) kit.box(i % 3 ? 0.025 : 0.05, y1 - y0, 0.05, frame, a + (w * i) / cols, (y0 + y1) / 2, -0.12, g, 0);
    for (let i = 0; i <= rows; i++) kit.box(w, 0.03, 0.05, frame, mid, y0 + ((y1 - y0) * i) / rows, -0.12, g, 0);
    kit.box(w + 0.3, 0.09, 0.4, mats.sill || frame, mid, y0 - 0.04, -0.06, g, 0.01);
    cur = b;
  }
  wall(cur, len, 0, h);
}

/// Upright slats along x from `a` to `b` at `z`.
export function slats(p, g, a, b, z, h, mat, pitch = 0.14, y = 0) {
  for (let x = a; x <= b; x += pitch) p.kit.box(0.05, h, 0.05, mat, x, y + h / 2, z, g, 0);
}

/// A leaf blade as geometry: `w` wide, `l` long from its base, bent down by `droop`.
function blade(THREE, w, l, droop, seg = 5) {
  const g = new THREE.PlaneGeometry(1, 1, 2, seg), q = g.attributes.position;
  for (let i = 0; i < q.count; i++) {
    const u = q.getX(i) * 2, t = q.getY(i) + 0.5, half = (w / 2) * Math.sin(Math.PI * Math.pow(t, 0.75)) + 0.002;
    q.setXYZ(i, u * half, t * l - droop * t * t * 0.45, droop * t * t - Math.abs(u) * half * 0.35);
  }
  g.computeVertexNormals();
  return g;
}
/// Lush planting `r` metres across at the group's origin, from the height `y`: big leaves in the
/// middle, ferns about them.
export function planting(p, THREE, g, r, y = 0, { tall = 1, greens = [0x2f7a45, 0x3f9150, 0x5aa55a, 0x276a3e], accent } = {}) {
  const { kit, R } = p, { M, add } = kit;
  const leaf = (w, l, droop, c, x, z, a, lean) => add(blade(THREE, w, l, droop), M(c, { roughness: 0.6, side: THREE.DoubleSide }), x, y, z, g).rotation.set(lean, a, 0, "YXZ");
  const n = Math.round(34 * r);
  for (let i = 0; i < n; i++) {
    const a = i * 2.4, d = Math.sqrt(i / n) * r * 0.8, x = Math.cos(a) * d, z = Math.sin(a) * d, mid = 1 - d / r, big = R() < 0.45;
    leaf(big ? 0.24 + R() * 0.14 : 0.09, (0.45 + R() * 0.45 + mid * 0.75) * tall, big ? 0.3 : 0.5, greens[i % greens.length], x, z, HALF - a + (R() - 0.5), 0.3 + (1 - mid) * 0.6 + R() * 0.25);
  }
  if (accent) for (let i = 0; i < r * 9; i++) {
    const a = R() * 7, d = R() * r * 0.75;
    kit.ball(0.05 + R() * 0.03, M(accent, { roughness: 0.7 }), Math.cos(a) * d, y + (0.45 + R() * 0.5) * tall, Math.sin(a) * d, g);
  }
}
/// An indoor tree at the group's origin: limbs from `y`, and a crown of leaves over `blobs`
/// (`[x, y, z, radius]`).
export function indoorTree(p, THREE, g, { y = 0.4, bark = 0x7f664c, trunk = 0.07, blobs, greens, leaf = [0.1, 0.22], dense = 210 }) {
  const { kit, R } = p, { M, add, tube } = kit, m = M(bark, { roughness: 1 });
  const mats = greens.map((c) => M(c, { roughness: 0.68, side: THREE.DoubleSide })), card = new THREE.PlaneGeometry(...leaf);
  blobs.forEach(([x, by, z, r], i) => {
    tube([[x * 0.05, y, z * 0.05], [x * 0.12, y + (by - y) * 0.45, z * 0.12], [x * 0.6, y + (by - y) * 0.75, z * 0.6], [x, by, z]], i ? trunk * 0.45 : trunk, m, g);
    for (let k = 0; k < dense * r; k++) {
      const a = R() * 6.283, b = Math.acos(R() * 2 - 1), d = r * (0.55 + R() * 0.45);
      add(card.clone(), mats[k % mats.length], x + Math.sin(b) * Math.cos(a) * d, by + Math.cos(b) * d * 0.75, z + Math.sin(b) * Math.sin(a) * d, g).rotation.set(R() * 3, R() * 6.3, R() * 3);
    }
  });
}

// ---------- outdoors ----------

/// Metres from `(x, z)` to the line through `course`.
export function near(course, x, z) {
  let best = Infinity;
  for (let i = 1; i < course.length; i++) {
    const [ax, az] = course[i - 1], [bx, bz] = course[i], dx = bx - ax, dz = bz - az;
    const t = Math.max(0, Math.min(1, ((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz)));
    best = Math.min(best, Math.hypot(x - ax - dx * t, z - az - dz * t));
  }
  return best;
}
/// A paved strip along `course`, laid on the ground.
export function ribbon(THREE, course, half, heightAt, material) {
  const pts = new THREE.CatmullRomCurve3(course.map(([x, z]) => new THREE.Vector3(x, 0, z))).getSpacedPoints(120);
  const pos = [], idx = [];
  pts.forEach((p, i) => {
    const a = pts[Math.max(0, i - 1)], b = pts[Math.min(pts.length - 1, i + 1)], len = Math.hypot(b.x - a.x, b.z - a.z);
    for (const s of [1, -1]) {
      const x = p.x + ((b.z - a.z) / len) * half * s, z = p.z - ((b.x - a.x) / len) * half * s;
      // The ground is drawn in coarse cells: take the highest nearby, so none of it pokes through.
      pos.push(x, Math.max(heightAt(x, z), heightAt(x + 1.5, z), heightAt(x - 1.5, z), heightAt(x, z + 1.5), heightAt(x, z - 1.5)) + 0.07, z);
    }
    if (i) idx.push(i * 2 - 2, i * 2, i * 2 - 1, i * 2, i * 2 + 1, i * 2 - 1);
  });
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
  g.setIndex(idx);
  g.computeVertexNormals();
  material.side = THREE.DoubleSide;
  const m = new THREE.Mesh(g, material);
  m.receiveShadow = true;
  return m;
}

/// Collects outdoor props and draws them as one mesh per colour: `put(geometry, colour, x, y, z,
/// turn)`, `box`, `cyl`, `rod` (between two points), then `done(root)`. A position may be moved
/// as a whole by `at(x, y, z, turn)`.
export function props(THREE) {
  const sets = new Map(), frame = new THREE.Matrix4(), up = new THREE.Vector3(0, 1, 0);
  const keep = (geometry, colour, m) => {
    if (!sets.has(colour)) sets.set(colour, []);
    sets.get(colour).push([geometry, frame.clone().multiply(m)]);
  };
  const place = (x, y, z, turn = 0) => new THREE.Matrix4().makeRotationY(turn).setPosition(x, y, z);
  const self = {
    at: (x, y, z, turn = 0) => void frame.copy(place(x, y, z, turn)),
    put: (geometry, colour, x = 0, y = 0, z = 0, turn = 0) => keep(geometry, colour, place(x, y, z, turn)),
    box: (w, h, d, colour, x, y, z, turn) => self.put(new THREE.BoxGeometry(w, h, d), colour, x, y, z, turn),
    cyl: (r1, r2, h, colour, x, y, z, seg = 12) => self.put(new THREE.CylinderGeometry(r1, r2, h, seg), colour, x, y, z),
    rod(a, b, r, colour) {
      const from = new THREE.Vector3(...a), to = new THREE.Vector3(...b), dir = to.clone().sub(from), len = dir.length();
      keep(new THREE.CylinderGeometry(r, r, len, 6), colour, new THREE.Matrix4().compose(from.add(to).multiplyScalar(0.5), new THREE.Quaternion().setFromUnitVectors(up, dir.normalize()), new THREE.Vector3(1, 1, 1)));
    },
    done(root) {
      for (const [colour, parts] of sets) {
        const m = new THREE.Mesh(mergeParts(THREE, parts), new THREE.MeshLambertMaterial({ color: colour, side: THREE.DoubleSide }));
        m.receiveShadow = true;
        root.add(m);
        for (const [g] of parts) g.dispose();
      }
    },
  };
  return self;
}

/// City blocks `pitch` metres apart out to `reach`. `plan(x, z)` gives each building's height (0:
/// none) above the ground at `y`; `streets` paints the roads too.
export function city(THREE, root, R, { y, reach, pitch = 46, street = 13, plan, streets = true, tones = [0xb9c2cb, 0xd8d2c6, 0x93a5b5, 0xc3a791, 0x7f8c99] }) {
  const facade = (kind) =>
    drawn(THREE, 256, 256, (x, w) => {
      x.fillStyle = "#ffffff";
      x.fillRect(0, 0, w, w);
      for (let r = 0; r < 4; r++) for (let c = 0; c < 4; c++) {
        const l = 34 + R() * 22, a = c * 64, b = r * 64;
        x.fillStyle = R() < 0.07 ? "#ffe3a6" : `hsl(208,${22 + R() * 14}%,${l}%)`;
        if (kind === 0) x.fillRect(a + 2, b + 5, 60, 50);
        else if (kind === 1) x.fillRect(a + 13, b + 11, 38, 42);
        else x.fillRect(a, b + 20, 64, 34);
      }
    }, [1, 1]);
  const maps = [facade(0), facade(1), facade(2)];
  const sides = tones.map(() => ({ pos: [], nor: [], uv: [], idx: [] })), roofs = { pos: [], nor: [], uv: [], idx: [] };
  const quad = (s, pts, n, u, v) => {
    const k = s.pos.length / 3;
    pts.forEach((q, i) => {
      s.pos.push(...q);
      s.nor.push(...n);
      s.uv.push(i === 1 || i === 2 ? u : 0, i > 1 ? v : 0);
    });
    s.idx.push(k, k + 1, k + 2, k, k + 2, k + 3);
  };
  const block = (s, x, z, w, d, lo, hi) => {
    const x0 = x - w / 2, x1 = x + w / 2, z0 = z - d / 2, z1 = z + d / 2, u = Math.round(w / 3.2) / 4, t = Math.round(d / 3.2) / 4, v = Math.round((hi - lo) / 3.6) / 4;
    quad(s, [[x0, lo, z1], [x1, lo, z1], [x1, hi, z1], [x0, hi, z1]], [0, 0, 1], u, v);
    quad(s, [[x1, lo, z0], [x0, lo, z0], [x0, hi, z0], [x1, hi, z0]], [0, 0, -1], u, v);
    quad(s, [[x1, lo, z1], [x1, lo, z0], [x1, hi, z0], [x1, hi, z1]], [1, 0, 0], t, v);
    quad(s, [[x0, lo, z0], [x0, lo, z1], [x0, hi, z1], [x0, hi, z0]], [-1, 0, 0], t, v);
    quad(roofs, [[x0, hi, z1], [x1, hi, z1], [x1, hi, z0], [x0, hi, z0]], [0, 1, 0], 1, 1);
  };
  const n = Math.ceil(reach / pitch), lot = pitch - street;
  for (let i = -n; i <= n; i++) for (let j = -n; j <= n; j++) {
    const bx = i * pitch, bz = j * pitch, split = R() < 0.45 ? 2 : 1;
    for (let a = 0; a < split; a++) for (let b = 0; b < split; b++) {
      const size = lot / split, x = bx + (a - (split - 1) / 2) * size, z = bz + (b - (split - 1) / 2) * size, h = plan(x, z);
      if (!h) continue;
      const s = sides[Math.floor(R() * tones.length)], w = size * (0.72 + R() * 0.2), d = size * (0.72 + R() * 0.2), top = y + h;
      const set = h > 45 && R() < 0.5 ? y + h * (0.6 + R() * 0.2) : top;
      block(s, x, z, w, d, y, set);
      if (set < top) block(s, x, z, w * 0.68, d * 0.68, set, top);
      // Plant rooms and a mast.
      const k = set < top ? 0.68 : 1;
      block(s, x + w * k * 0.12, z - d * k * 0.1, w * k * 0.35, d * k * 0.3, top, top + 3);
      if (h > 110 && R() < 0.5) block(s, x, z, 0.8, 0.8, top, top + 22);
    }
  }
  const mesh = (s, material) => {
    if (!s.idx.length) return;
    const g = new THREE.BufferGeometry();
    for (const [name, data, size] of [["position", s.pos, 3], ["normal", s.nor, 3], ["uv", s.uv, 2]]) g.setAttribute(name, new THREE.Float32BufferAttribute(data, size));
    g.setIndex(s.idx);
    root.add(new THREE.Mesh(g, material));
  };
  sides.forEach((s, i) => mesh(s, new THREE.MeshLambertMaterial({ color: tones[i], map: maps[i % 3] })));
  mesh(roofs, new THREE.MeshLambertMaterial({ color: 0xa9abaa }));
  if (!streets) return;
  const road = drawn(THREE, 512, 512, (x, w) => {
    const r = (street / pitch) * w;
    x.fillStyle = "#5c6066";
    x.fillRect(0, 0, w, w);
    x.fillStyle = "#b4b1aa";
    x.fillRect(r * 0.62, r * 0.62, w - r * 0.62, w - r * 0.62);
    x.fillStyle = "#c6c3bb";
    x.fillRect(r * 0.75, r * 0.75, w - r * 0.88, w - r * 0.88);
    x.fillStyle = "#e9dfae";
    for (let i = 0; i < w; i += 32) {
      x.fillRect(i, r * 0.3, 16, 3);
      x.fillRect(r * 0.3, i, 3, 16);
    }
    for (let i = 0; i < 16; i++) {
      x.fillStyle = "#56804a";
      for (const [a, b] of [[r + i * 27, r * 0.72], [r * 0.72, r + i * 27]]) {
        x.beginPath();
        x.arc(a, b, 7, 0, 7);
        x.fill();
      }
      x.fillStyle = ["#d9dde2", "#c9433a", "#2f3338", "#e3b341", "#3f74b8"][i % 5];
      if (R() < 0.8) x.fillRect(R() * w, r * (R() < 0.5 ? 0.12 : 0.42), 11, 5);
      if (R() < 0.8) x.fillRect(r * (R() < 0.5 ? 0.12 : 0.42), R() * w, 5, 11);
    }
  }, [(2 * n + 1), (2 * n + 1)]);
  const ground = new THREE.Mesh(new THREE.PlaneGeometry((2 * n + 1) * pitch, (2 * n + 1) * pitch), new THREE.MeshLambertMaterial({ map: road }));
  ground.rotation.x = -HALF;
  // A tile's corner is the crossing before a block, not the block's middle.
  ground.position.set(-street * 0.31, y + 0.1, street * -0.31);
  root.add(ground);
}
