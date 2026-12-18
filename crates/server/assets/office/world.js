// The office's fixed world: one open-plan floor, cut away at the front like a doll's house, under
// steady indoor light. The glass meeting room and its whiteboard sit back left, the kitchen
// (counter, coffee machine, fridge, high table, water cooler) back centre, a phone booth and the
// video studio back right; the lounge is front left, the library corner and the printer front
// right, the collaboration table in the middle at the front. The desk pods are drawn by layout.js.
// Every coordinate comes from floor.js.

const V = new URL(import.meta.url).search;
const [art, plan] = await Promise.all([import("./art.js" + V), import("./floor.js" + V)]);
const { ROOM, MEETING, KITCHEN, BOOTH, STUDIO, LOUNGE, LIBRARY, PRINTER, PLANTS, COLLAB } = plan;

export function rng(seed) {
  return () => {
    seed |= 0;
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/// Stops recomputing the matrices of everything under `root` (the root too, unless it is a
/// scene) except the subtrees in `movers`: for objects that never move after being built.
export function freezeStatic(root, movers = []) {
  const skip = new Set(movers);
  root.updateMatrixWorld(true);
  const walk = (o) => {
    for (const c of o.children) {
      if (skip.has(c)) continue;
      if (!c.isLight) c.matrixAutoUpdate = false;
      walk(c);
    }
  };
  if (!root.isScene) root.matrixAutoUpdate = false;
  walk(root);
}

/// Steady office light: a soft sky/floor fill, one key light through the windows that casts the
/// shadows, and a warm fill from the front so faces read.
export function buildLights(scene, THREE) {
  scene.add(new THREE.HemisphereLight(0xf4f6ff, 0xd6cbbb, 1.15));
  const key = new THREE.DirectionalLight(0xfff4e6, 1.25);
  key.position.set(-10, 22, 14);
  key.target.position.set(0, 0, 0);
  scene.add(key.target);
  key.castShadow = true;
  key.shadow.mapSize.set(2048, 2048);
  key.shadow.bias = -0.0004;
  Object.assign(key.shadow.camera, { left: -26, right: 26, top: 18, bottom: -18, near: 1, far: 70 });
  scene.add(key);
  const fill = new THREE.DirectionalLight(0xffe8cc, 0.35);
  fill.position.set(12, 8, 20);
  scene.add(fill);
}

/// Builds the room into `scene`. `opts.strings` holds the translated sign texts. Returns
/// `{handles}`: `hands` (the wall clock's hands, which move) and `setTime(hour)`.
export function buildWorld(scene, THREE, opts = {}) {
  const strings = opts.strings || {};
  const R = rng(opts.seed || 7);
  const { x0, x1, z0, z1, h: H } = ROOM;
  const W = x1 - x0, D = z1 - z0;

  const M = (c, o = {}) => new THREE.MeshStandardMaterial({ color: c, roughness: 0.7, metalness: 0.05, ...o });
  function box(w, h, d, mat, x = 0, y = 0, z = 0, parent = scene) {
    const m = new THREE.Mesh(new THREE.BoxGeometry(w, h, d), mat);
    m.position.set(x, y, z);
    m.castShadow = true;
    m.receiveShadow = true;
    parent.add(m);
    return m;
  }
  function cyl(r1, r2, h, mat, x, y, z, parent = scene, seg = 16) {
    const m = new THREE.Mesh(new THREE.CylinderGeometry(r1, r2, h, seg), mat);
    m.position.set(x, y, z);
    m.castShadow = true;
    m.receiveShadow = true;
    parent.add(m);
    return m;
  }
  function plane(w, h, mat, x, y, z, ry = 0) {
    const m = new THREE.Mesh(new THREE.PlaneGeometry(w, h), mat);
    m.position.set(x, y, z);
    m.rotation.y = ry;
    scene.add(m);
    return m;
  }
  const flat = (m) => ((m.castShadow = false), m);

  // ---------- the shell: floor, walls, windows ----------
  const wallMat = M(0xf1eee8), oak = M(0xc9a57a, { roughness: 0.55 }), skirting = M(0xd8d2c8);
  const glass = new THREE.MeshStandardMaterial({ color: 0xdff0ff, transparent: true, opacity: 0.18, roughness: 0.05, metalness: 0.1, depthWrite: false });
  const frame = M(0x2b2f36, { roughness: 0.4, metalness: 0.4 });
  box(W + 0.4, 0.3, D + 0.2, oak, 0, -0.15, 0).castShadow = false;
  // A thin dark edge along the cut so the floor reads as a slab.
  flat(box(W + 0.4, 0.3, 0.06, M(0x3a3530), 0, -0.15, z1 + 0.13));
  // Carpet under the desks and in the lounge; the meeting room's own carpet.
  flat(box(16, 0.02, 7.5, M(0x56627a, { roughness: 1 }), -7.5, 0.01, 2));
  flat(box(4.8, 0.02, 4, M(0xb98f6e, { roughness: 1 }), -16.6, 0.012, 9.2));
  flat(box(10.6, 0.02, 7.6, M(0x4a5468, { roughness: 1 }), -14.5, 0.011, -8));
  flat(box(7, 0.02, 5.6, M(0x30343c, { roughness: 1 }), 14, 0.011, -8.8));

  // The back wall with a band of windows over the kitchen and the meeting room; the left wall's
  // windows light the lounge. The view out is a calm sky over a park.
  const sky = (() => {
    const c = document.createElement("canvas");
    c.width = 1024;
    c.height = 256;
    const x = c.getContext("2d");
    const g = x.createLinearGradient(0, 0, 0, 256);
    g.addColorStop(0, "#a9cdf0");
    g.addColorStop(0.75, "#e6f1fb");
    x.fillStyle = g;
    x.fillRect(0, 0, 1024, 256);
    for (let i = 0; i < 46; i++) {
      x.fillStyle = ["#7fae7a", "#6c9d6a", "#8dbb84"][i % 3];
      x.beginPath();
      x.arc(i * 23 + R() * 10, 236 - R() * 30, 22 + R() * 18, 0, 7);
      x.fill();
    }
    x.fillStyle = "#6b8f63";
    x.fillRect(0, 236, 1024, 20);
    const t = new THREE.CanvasTexture(c);
    t.colorSpace = THREE.SRGBColorSpace;
    return t;
  })();
  const view = new THREE.MeshBasicMaterial({ map: sky, toneMapped: false });
  const WIN = { y0: 1.15, y1: 3.0 };
  /// A wall along x (the back wall) from `a` to `b`, with windows over the spans in `wins`.
  function backWall(a, b, wins) {
    let cur = a;
    for (const [w0, w1] of wins) {
      box(w0 - cur, H, 0.2, wallMat, (cur + w0) / 2, H / 2, z0 - 0.1);
      box(w1 - w0, WIN.y0, 0.2, wallMat, (w0 + w1) / 2, WIN.y0 / 2, z0 - 0.1);
      box(w1 - w0, H - WIN.y1, 0.2, wallMat, (w0 + w1) / 2, (WIN.y1 + H) / 2, z0 - 0.1);
      plane(w1 - w0, WIN.y1 - WIN.y0, view, (w0 + w1) / 2, (WIN.y0 + WIN.y1) / 2, z0 - 0.25);
      for (let x = w0; x <= w1 + 0.01; x += (w1 - w0) / Math.round((w1 - w0) / 1.6)) box(0.06, WIN.y1 - WIN.y0, 0.08, frame, x, (WIN.y0 + WIN.y1) / 2, z0 + 0.02);
      box(w1 - w0, 0.06, 0.08, frame, (w0 + w1) / 2, WIN.y0, z0 + 0.02);
      box(w1 - w0, 0.06, 0.08, frame, (w0 + w1) / 2, WIN.y1, z0 + 0.02);
      cur = w1;
    }
    box(b - cur, H, 0.2, wallMat, (cur + b) / 2, H / 2, z0 - 0.1);
  }
  backWall(x0 - 0.2, x1 + 0.2, [[-18.4, -11], [-6.6, 2.4]]);
  /// The left wall with windows over z spans `wins`; the right wall is solid.
  function leftWall(wins) {
    let cur = z0;
    const x = x0 - 0.1;
    for (const [w0, w1] of wins) {
      box(0.2, H, w0 - cur, wallMat, x, H / 2, (cur + w0) / 2);
      box(0.2, WIN.y0, w1 - w0, wallMat, x, WIN.y0 / 2, (w0 + w1) / 2);
      box(0.2, H - WIN.y1, w1 - w0, wallMat, x, (WIN.y1 + H) / 2, (w0 + w1) / 2);
      plane(w1 - w0, WIN.y1 - WIN.y0, view, x - 0.15, (WIN.y0 + WIN.y1) / 2, (w0 + w1) / 2, Math.PI / 2);
      for (let z = w0; z <= w1 + 0.01; z += (w1 - w0) / Math.round((w1 - w0) / 1.6)) box(0.08, WIN.y1 - WIN.y0, 0.06, frame, x0 + 0.02, (WIN.y0 + WIN.y1) / 2, z);
      box(0.08, 0.06, w1 - w0, frame, x0 + 0.02, WIN.y0, (w0 + w1) / 2);
      box(0.08, 0.06, w1 - w0, frame, x0 + 0.02, WIN.y1, (w0 + w1) / 2);
      cur = w1;
    }
    box(0.2, H, z1 - cur, wallMat, x, H / 2, (cur + z1) / 2);
  }
  leftWall([[0.5, 7]]);
  box(0.2, H, D, wallMat, x1 + 0.1, H / 2, 0);
  flat(box(W, 0.12, 0.03, skirting, 0, 0.06, z0 + 0.015));
  flat(box(0.03, 0.12, D, skirting, x0 + 0.015, 0.06, 0));
  flat(box(0.03, 0.12, D, skirting, x1 - 0.015, 0.06, 0));

  // ---------- the collaboration table at the front ----------
  {
    const [cx, cz] = COLLAB;
    flat(box(7.2, 0.02, 3.6, M(0xc8b9a2, { roughness: 1 }), cx, 0.012, cz));
    box(4.2, 0.06, 1.2, oak, cx, 0.76, cz);
    for (const dx of [-1.8, 1.8]) box(0.08, 0.73, 1.0, frame, cx + dx, 0.365, cz);
    const bench = M(0x4a505c);
    for (const s of [-1, 1]) {
      box(3.6, 0.08, 0.38, bench, cx, 0.46, cz + s * 0.95);
      for (const dx of [-1.6, 1.6]) box(0.06, 0.42, 0.3, frame, cx + dx, 0.22, cz + s * 0.95);
    }
    box(0.35, 0.02, 0.26, M(0xffffff), cx - 1.1, 0.8, cz + 0.1).rotation.y = 0.3;
    box(0.32, 0.22, 0.02, M(0x15171b), cx + 0.9, 0.9, cz - 0.15).rotation.x = -0.35;
    cyl(0.045, 0.04, 0.1, M(0xe8a33d), cx + 0.4, 0.84, cz + 0.25, scene, 10);
  }

  // ---------- the meeting room ----------
  {
    const [d0, d1] = MEETING.door;
    const gw = (a, b, z) => {
      plane(b - a, H, glass, (a + b) / 2, H / 2, z);
      box(b - a, 0.06, 0.08, frame, (a + b) / 2, H - 0.03, z);
      box(b - a, 0.06, 0.08, frame, (a + b) / 2, 0.03, z);
      // A frosted band at eye height, as office glass has.
      plane(b - a, 0.3, new THREE.MeshStandardMaterial({ color: 0xffffff, transparent: true, opacity: 0.35, depthWrite: false }), (a + b) / 2, 1.45, z + 0.01);
    };
    gw(x0, d0, MEETING.z1);
    box(0.06, H, 0.08, frame, d0, H / 2, MEETING.z1);
    box(0.06, H, 0.08, frame, d1, H / 2, MEETING.z1);
    const side = plane(MEETING.z1 - z0, H, glass, MEETING.x1, H / 2, (z0 + MEETING.z1) / 2, Math.PI / 2);
    side.renderOrder = 1;
    box(0.08, 0.06, MEETING.z1 - z0, frame, MEETING.x1, H - 0.03, (z0 + MEETING.z1) / 2);
    box(0.08, 0.06, MEETING.z1 - z0, frame, MEETING.x1, 0.03, (z0 + MEETING.z1) / 2);
    // The open glass door.
    const door = plane(d1 - d0 - 0.1, H - 0.4, glass, d0 + 0.2, (H - 0.4) / 2, MEETING.z1 + 0.85, Math.PI / 2);
    door.renderOrder = 1;
    // Table, six chairs, the screen on the back wall and the whiteboard on the left wall.
    const [tx, tz] = MEETING.table;
    box(4.4, 0.07, 1.7, M(0xe9e4da, { roughness: 0.35 }), tx, 0.76, tz);
    for (const dx of [-1.6, 1.6]) box(0.1, 0.72, 1.2, frame, tx + dx, 0.38, tz);
    const chair = M(0x3a3f4b);
    for (const dx of [-1.5, 0, 1.5]) {
      for (const s of [-1, 1]) {
        const g = new THREE.Group();
        g.position.set(tx + dx, 0, tz + s * 1.2);
        g.rotation.y = s > 0 ? 0 : Math.PI;
        scene.add(g);
        box(0.55, 0.08, 0.55, chair, 0, 0.48, 0, g);
        box(0.55, 0.55, 0.07, chair, 0, 0.8, 0.27, g);
        box(0.06, 0.44, 0.06, frame, 0, 0.22, 0, g);
      }
    }
    box(2.6, 1.5, 0.06, M(0x15171b), tx, 1.9, z0 + 0.05);
    const tv = plane(2.45, 1.36, new THREE.MeshStandardMaterial({ color: 0x1c2a44, emissive: 0x24406e, emissiveIntensity: 0.5 }), tx, 1.9, z0 + 0.085);
    tv.castShadow = false;
    box(0.06, 1.3, 2.8, M(0xffffff, { roughness: 0.25 }), x0 + 0.05, 1.65, -8);
    box(0.08, 0.06, 2.9, frame, x0 + 0.06, 0.98, -8);
    const scribbles = (() => {
      const c = document.createElement("canvas");
      c.width = 512;
      c.height = 256;
      const x = c.getContext("2d");
      x.fillStyle = "#fff";
      x.fillRect(0, 0, 512, 256);
      x.lineWidth = 5;
      x.lineCap = "round";
      x.strokeStyle = "#2b6fd6";
      x.strokeRect(40, 40, 120, 60);
      x.strokeRect(300, 40, 140, 60);
      x.beginPath();
      x.moveTo(160, 70);
      x.lineTo(300, 70);
      x.moveTo(370, 100);
      x.lineTo(370, 170);
      x.stroke();
      x.strokeStyle = "#d64545";
      x.strokeRect(300, 170, 140, 50);
      x.strokeStyle = "#2a9d5a";
      for (let i = 0; i < 4; i++) {
        x.beginPath();
        x.moveTo(50, 140 + i * 24);
        x.lineTo(80 + R() * 140, 140 + i * 24);
        x.stroke();
      }
      const t = new THREE.CanvasTexture(c);
      t.colorSpace = THREE.SRGBColorSpace;
      return t;
    })();
    plane(2.7, 1.2, new THREE.MeshStandardMaterial({ map: scribbles, roughness: 0.3 }), x0 + 0.085, 1.65, -8, Math.PI / 2);
    const sign = art.signTexture(THREE, strings.meeting_room || "", { width: 512, height: 96, background: "#2b2f36", color: "#ffffff", size: 44 });
    plane(1.4, 0.26, new THREE.MeshBasicMaterial({ map: sign, toneMapped: false, transparent: true }), (d0 + d1) / 2, H - 0.35, MEETING.z1 + 0.05);
  }

  // ---------- the kitchen ----------
  {
    const [c0, c1] = KITCHEN.counter;
    const front = M(0x5f6b5a), worktop = M(0xeeeae2, { roughness: 0.3 });
    box(c1 - c0, 0.86, 0.66, front, (c0 + c1) / 2, 0.43, z0 + 0.33);
    box(c1 - c0 + 0.04, 0.05, 0.7, worktop, (c0 + c1) / 2, 0.885, z0 + 0.35);
    for (let x = c0 + 0.6; x < c1; x += 0.6) flat(box(0.01, 0.8, 0.01, M(0x4c5648), x, 0.43, z0 + 0.665));
    // The coffee machine, a grinder and cups.
    const steel = M(0xb9bec6, { metalness: 0.6, roughness: 0.3 });
    box(0.5, 0.55, 0.42, M(0x22252b), KITCHEN.machine, 1.19, z0 + 0.3);
    box(0.42, 0.06, 0.3, steel, KITCHEN.machine, 0.94, z0 + 0.45);
    cyl(0.1, 0.12, 0.35, steel, KITCHEN.machine + 0.45, 1.08, z0 + 0.3);
    for (let i = 0; i < 4; i++) cyl(0.05, 0.04, 0.09, M(0xffffff), KITCHEN.machine - 0.7 + i * 0.13, 0.955, z0 + 0.42, scene, 10);
    // Sink and tap.
    flat(box(0.6, 0.02, 0.42, steel, KITCHEN.sink, 0.915, z0 + 0.35));
    cyl(0.02, 0.02, 0.32, steel, KITCHEN.sink, 1.07, z0 + 0.15, scene, 8);
    box(0.04, 0.03, 0.2, steel, KITCHEN.sink, 1.22, z0 + 0.24);
    // A fruit bowl and a kettle.
    cyl(0.22, 0.14, 0.1, M(0xe9e4da), 0.8, 0.96, z0 + 0.38, scene, 18);
    for (let i = 0; i < 5; i++) {
      const m = new THREE.Mesh(new THREE.SphereGeometry(0.07, 10, 8), M([0xe8a33d, 0xd64545, 0x9ac44b][i % 3]));
      m.position.set(0.8 + Math.cos(i * 1.3) * 0.1, 1.03, z0 + 0.38 + Math.sin(i * 1.3) * 0.08);
      scene.add(m);
    }
    cyl(0.1, 0.12, 0.24, M(0xd8dadf, { metalness: 0.5, roughness: 0.3 }), 1.6, 1.03, z0 + 0.3, scene, 16);
    // The fridge.
    const [fx, fz] = KITCHEN.fridge;
    box(0.9, 2.05, 0.72, M(0xe7e9ec, { metalness: 0.3, roughness: 0.35 }), fx, 1.025, fz);
    box(0.04, 0.6, 0.04, steel, fx - 0.35, 1.3, fz + 0.38);
    flat(box(0.88, 0.01, 0.01, M(0xb0b4ba), fx, 1.4, fz + 0.365));
    // The high table with stools and pendant lights above.
    const [tx, tz] = KITCHEN.table;
    box(3.2, 0.06, 1.0, oak, tx, 1.02, tz);
    for (const dx of [-1.3, 1.3]) box(0.08, 1.0, 0.8, frame, tx + dx, 0.5, tz);
    for (const [sx, sz] of [[-1, -0.9], [0, -0.9], [1, -0.9], [-1, 0.9], [1, 0.9]]) {
      cyl(0.2, 0.2, 0.05, M(0x8a6a4a), tx + sx, 0.72, tz + sz, scene, 16);
      cyl(0.03, 0.03, 0.7, frame, tx + sx, 0.36, tz + sz, scene, 8);
      cyl(0.18, 0.18, 0.02, frame, tx + sx, 0.25, tz + sz, scene, 16).castShadow = false;
    }
    // The water cooler.
    const [wx, wz] = KITCHEN.cooler;
    box(0.4, 1.0, 0.4, M(0xeceef1), wx, 0.5, wz);
    cyl(0.17, 0.17, 0.48, new THREE.MeshStandardMaterial({ color: 0x8ec5f5, transparent: true, opacity: 0.6, roughness: 0.1 }), wx, 1.25, wz, scene, 18);
    const sign = art.signTexture(THREE, strings.kitchen || "", { width: 512, height: 96, background: "#5f6b5a", color: "#ffffff", size: 44 });
    plane(1.3, 0.24, new THREE.MeshBasicMaterial({ map: sign, toneMapped: false, transparent: true }), -1.9, 3.15, z0 + 0.01);
  }

  // ---------- the phone booth ----------
  {
    const felt = M(0x3f6f77, { roughness: 1 });
    const bz = (BOOTH.z0 + BOOTH.z1) / 2, depth = BOOTH.z1 - BOOTH.z0;
    for (const sx of [-0.8, 0.8]) box(0.08, 2.3, depth, felt, BOOTH.x + sx, 1.15, bz);
    box(1.68, 0.08, depth, felt, BOOTH.x, 2.3, bz);
    box(0.9, 0.04, 0.4, oak, BOOTH.x, 1.05, BOOTH.z0 + 0.25);
    const g = plane(1.52, 2.2, glass, BOOTH.x, 1.12, BOOTH.z1);
    g.renderOrder = 1;
  }

  // ---------- the video studio ----------
  {
    const paper = M(0xe7e3da, { roughness: 1 });
    // The paper backdrop sweeps down the back wall and out along the floor.
    box(4.6, 2.9, 0.04, paper, STUDIO.set, 1.45, z0 + 0.25).castShadow = false;
    flat(box(4.6, 0.02, 2.6, paper, STUDIO.set, 0.02, z0 + 1.55));
    cyl(0.08, 0.08, 4.9, frame, STUDIO.set, 2.95, z0 + 0.25, scene, 10).rotation.z = Math.PI / 2;
    // A tripod and camera, two softboxes on stands.
    const [cx, cz] = STUDIO.camera;
    for (let i = 0; i < 3; i++) {
      const leg = cyl(0.02, 0.02, 1.4, frame, cx + Math.cos((i * 2 * Math.PI) / 3) * 0.25, 0.66, cz + Math.sin((i * 2 * Math.PI) / 3) * 0.25, scene, 6);
      leg.rotation.set(Math.sin((i * 2 * Math.PI) / 3) * 0.2, 0, -Math.cos((i * 2 * Math.PI) / 3) * 0.2);
    }
    box(0.34, 0.22, 0.2, M(0x1a1c20), cx, 1.45, cz);
    cyl(0.07, 0.08, 0.2, M(0x0e0f12), cx, 1.45, cz - 0.18, scene, 14).rotation.x = Math.PI / 2;
    for (const [sx, sz] of STUDIO.softboxes) {
      cyl(0.02, 0.02, 1.9, frame, sx, 0.95, sz, scene, 6);
      for (let i = 0; i < 3; i++) flat(cyl(0.015, 0.015, 0.5, frame, sx + Math.cos(i * 2.1) * 0.18, 0.2, sz + Math.sin(i * 2.1) * 0.18, scene, 4));
      const soft = box(0.7, 0.7, 0.4, M(0x1d1f24), sx, 2.05, sz);
      soft.lookAt(STUDIO.set, 1.4, z0 + 1);
      const face = new THREE.Mesh(new THREE.PlaneGeometry(0.64, 0.64), new THREE.MeshStandardMaterial({ color: 0xffffff, emissive: 0xfff3dc, emissiveIntensity: 0.9 }));
      face.position.z = 0.21;
      soft.add(face);
    }
    // An on-air light above the set and the studio sign.
    const sign = art.signTexture(THREE, strings.studio || "", { width: 512, height: 96, background: "#b3261e", color: "#ffffff", size: 44 });
    plane(1.3, 0.24, new THREE.MeshBasicMaterial({ map: sign, toneMapped: false, transparent: true }), STUDIO.set, 3.15, z0 + 0.3);
  }

  // ---------- the lounge ----------
  {
    const fabric = M(0x6d7f99, { roughness: 0.95 }), cushion = M(0xe0b36a, { roughness: 0.95 });
    const sx = LOUNGE.sofaX;
    box(0.95, 0.42, 3.2, fabric, sx, 0.31, LOUNGE.z);
    box(0.25, 0.55, 3.2, fabric, sx - 0.4, 0.78, LOUNGE.z);
    for (const dz of [-1.7, 1.7]) box(0.95, 0.55, 0.22, fabric, sx, 0.4, LOUNGE.z + dz);
    for (const dz of [-0.9, 0.9]) {
      const c = box(0.16, 0.42, 0.42, cushion, sx - 0.2, 0.75, LOUNGE.z + dz);
      c.rotation.z = -0.25;
    }
    const [tx, tz] = LOUNGE.table;
    cyl(0.55, 0.55, 0.05, oak, tx, 0.42, tz, scene, 24);
    cyl(0.04, 0.04, 0.4, frame, tx, 0.2, tz, scene, 8);
    box(0.3, 0.03, 0.22, M(0xd64545), tx - 0.15, 0.46, tz + 0.1).rotation.y = 0.4;
    box(0.28, 0.03, 0.2, M(0x2b6fd6), tx + 0.12, 0.48, tz - 0.1).rotation.y = -0.2;
    armchair(...LOUNGE.armchair, -Math.PI / 2 - 0.6, M(0xb4643c, { roughness: 0.95 }));
    // A floor lamp in the corner.
    cyl(0.18, 0.2, 0.04, frame, -19.3, 0.02, 11.3, scene, 16);
    cyl(0.02, 0.02, 1.7, frame, -19.3, 0.87, 11.3, scene, 6);
    cyl(0.16, 0.26, 0.32, M(0xf4ead8, { emissive: 0xffe2a8, emissiveIntensity: 0.4 }), -19.3, 1.85, 11.3, scene, 18);
  }
  /// An armchair at (x, z) facing `yaw` (0 faces -z).
  function armchair(x, z, yaw, mat) {
    const g = new THREE.Group();
    g.position.set(x, 0, z);
    g.rotation.y = yaw;
    scene.add(g);
    box(0.85, 0.38, 0.8, mat, 0, 0.3, 0, g);
    box(0.85, 0.55, 0.18, mat, 0, 0.72, 0.33, g);
    for (const s of [-1, 1]) box(0.16, 0.5, 0.8, mat, s * 0.42, 0.42, 0, g);
  }

  // ---------- the library corner and the printer ----------
  {
    const wood = M(0x8a6a4a), bookColours = [0xd64545, 0x2b6fd6, 0x2a9d5a, 0xe8a33d, 0x6d4aa8, 0x2b2f36, 0xe7e3da];
    const len = LIBRARY.z1 - LIBRARY.z0, cz = (LIBRARY.z0 + LIBRARY.z1) / 2, x = x1 - 0.22;
    box(0.4, 2.4, len, wood, x, 1.2, cz);
    for (let s = 0; s < 5; s++) {
      const y = 0.15 + s * 0.48;
      box(0.38, 0.03, len - 0.06, M(0x7a5c3e), x - 0.02, y, cz);
      for (let zc = LIBRARY.z0 + 0.1; zc < LIBRARY.z1 - 0.1;) {
        const w = 0.05 + R() * 0.05, h = 0.28 + R() * 0.14;
        if (R() > 0.12) {
          const b = box(0.26, h, w, M(bookColours[Math.floor(R() * bookColours.length)]), x - 0.1, y + 0.015 + h / 2, zc + w / 2);
          b.castShadow = false;
          if (R() < 0.08) b.rotation.x = 0.25;
        }
        zc += w + 0.008;
      }
    }
    const chair = M(0x3f6f77, { roughness: 0.95 });
    for (const [ax, az] of LIBRARY.armchairs) armchair(ax, az, -Math.PI / 2, chair);
    cyl(0.25, 0.25, 0.04, oak, 16.8, 0.55, 8.2, scene, 18);
    cyl(0.03, 0.03, 0.53, frame, 16.8, 0.27, 8.2, scene, 8);
    const sign = art.signTexture(THREE, strings.library || "", { width: 512, height: 96, background: "#8a6a4a", color: "#ffffff", size: 44 });
    plane(1.3, 0.24, new THREE.MeshBasicMaterial({ map: sign, toneMapped: false, transparent: true }), x1 - 0.02, 2.85, cz, -Math.PI / 2);
    // The printer on its cabinet, with a paper tray.
    const [px, pz] = PRINTER;
    box(0.7, 0.75, 0.9, M(0x4a4f5a), px, 0.375, pz);
    box(0.62, 0.42, 0.78, M(0xe8e9ec), px, 0.96, pz);
    flat(box(0.3, 0.02, 0.4, M(0xffffff), px - 0.3, 1.12, pz));
    flat(box(0.18, 0.12, 0.02, M(0x15171b), px - 0.31, 1.12, pz + 0.3));
  }

  // ---------- plants ----------
  const leaf = (c) => M(c, { roughness: 0.8 });
  function blob(x, y, z, r, c, sx = 1, sy = 1, sz = 1) {
    const m = new THREE.Mesh(new THREE.SphereGeometry(r, 12, 9), leaf(c));
    m.position.set(x, y, z);
    m.scale.set(sx, sy, sz);
    m.castShadow = true;
    scene.add(m);
    return m;
  }
  const pot = (x, z, s, c) => cyl(0.32 * s, 0.25 * s, 0.55 * s, M(c), x, 0.275 * s, z);
  function ficus(x, z, s = 1) {
    pot(x, z, s, 0xe7e3da);
    cyl(0.04 * s, 0.06 * s, 1.2 * s, M(0x6b4a2b), x, 1.0 * s, z, scene, 6);
    for (let i = 0; i < 6; i++) blob(x + (R() - 0.5) * 0.5 * s, (1.3 + i * 0.16) * s, z + (R() - 0.5) * 0.5 * s, (0.32 + R() * 0.12) * s, [0x2f8f4e, 0x3d9f55, 0x2a7d45][i % 3]);
  }
  function monstera(x, z, s = 1) {
    pot(x, z, s, 0x3a3f4a);
    for (let i = 0; i < 9; i++) {
      const a = (i / 9) * Math.PI * 2, y = (0.75 + (i % 3) * 0.22) * s;
      const l = blob(x + Math.cos(a) * 0.45 * s, y, z + Math.sin(a) * 0.45 * s, 0.42 * s, [0x1f7a45, 0x2f9a55][i % 2], 1, 0.07, 0.8);
      l.rotation.order = "YZX";
      l.rotation.y = -a;
      l.rotation.z = 0.5;
    }
  }
  function snake(x, z, s = 1) {
    pot(x, z, s, 0xc9a57a);
    for (let i = 0; i < 8; i++) {
      const h = (0.7 + R() * 0.6) * s;
      const l = box(0.13 * s, h, 0.04 * s, leaf(i % 3 ? 0x2c6e3f : 0x5c9a3a), x + (R() - 0.5) * 0.35 * s, 0.5 * s + h / 2, z + (R() - 0.5) * 0.3 * s);
      l.rotation.y = R() * Math.PI;
      l.rotation.z = (R() - 0.5) * 0.3;
    }
  }
  const kinds = [ficus, monstera, snake];
  PLANTS.forEach(([x, z], i) => kinds[i % kinds.length](x, z, 1));
  // Herbs on the kitchen counter.
  for (let i = 0; i < 3; i++) {
    cyl(0.08, 0.07, 0.12, M(0xb5651d), 2.0 + i * 0.22, 0.97, z0 + 0.2, scene, 10);
    blob(2.0 + i * 0.22, 1.1, z0 + 0.2, 0.1, 0x3d9f55);
  }

  // ---------- wall art, the logo and the clock ----------
  const painting = (kind, x, y, z, w, h, ry) => {
    const g = new THREE.Group();
    g.position.set(x, y, z);
    g.rotation.y = ry;
    scene.add(g);
    box(w + 0.1, h + 0.1, 0.04, frame, 0, 0, 0, g).castShadow = false;
    const p = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshStandardMaterial({ map: art.paintingTexture(THREE, kind, R), roughness: 0.8 }));
    p.position.z = 0.025;
    g.add(p);
  };
  painting(0, x0 + 0.04, 1.9, 9.2, 1.8, 1.2, Math.PI / 2);
  painting(3, x0 + 0.04, 1.9, -1.8, 1.4, 1.0, Math.PI / 2);
  painting(1, x1 - 0.04, 1.9, -1.2, 1.4, 1.0, -Math.PI / 2);
  painting(4, 4.2, 2.0, z0 + 0.04, 1.0, 1.2, 0);
  const logo = new THREE.Mesh(new THREE.PlaneGeometry(2.33, 0.8), new THREE.MeshBasicMaterial({ map: art.logoTexture(THREE), transparent: true, toneMapped: false }));
  logo.position.set(x1 - 0.03, 2.2, 3.6 - 1.6);
  logo.rotation.y = -Math.PI / 2;
  scene.add(logo);
  // A wall clock over the kitchen showing the viewer's local time.
  const clock = new THREE.Group();
  clock.position.set(-6.2, 2.75, z0 + 0.04);
  scene.add(clock);
  const face = new THREE.Mesh(new THREE.CylinderGeometry(0.32, 0.32, 0.04, 32), M(0xffffff, { roughness: 0.3 }));
  face.rotation.x = Math.PI / 2;
  clock.add(face);
  const rim = new THREE.Mesh(new THREE.TorusGeometry(0.32, 0.025, 8, 32), frame);
  rim.position.z = 0.02;
  clock.add(rim);
  const hand = (len, w) => {
    const pivot = new THREE.Group();
    pivot.position.z = 0.03;
    clock.add(pivot);
    const m = new THREE.Mesh(new THREE.BoxGeometry(w, len, 0.01), M(0x15171b));
    m.position.y = len / 2;
    pivot.add(m);
    return pivot;
  };
  const hourHand = hand(0.17, 0.035), minuteHand = hand(0.26, 0.022);
  function setTime(h) {
    const hh = ((h % 12) + 12) % 12, mm = (h % 1) * 60;
    hourHand.rotation.z = -(hh / 12) * Math.PI * 2;
    minuteHand.rotation.z = -(mm / 60) * Math.PI * 2;
  }

  return { handles: { hands: [hourHand, minuteHand], setTime } };
}
