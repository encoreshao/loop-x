// The office's fixed world: one open-plan floor, cut away at the front like a doll's house, under
// steady indoor light. The glass meeting room with its board and whiteboard sits back left, the
// kitchen along the back wall, the phone booth beside it and the video studio back right; the
// lounge is front left, the library corner and the printer front right, the collaboration table in
// the middle at the front. The desk pods are drawn by layout.js. Every coordinate comes from
// floor.js. Each zone is baked on its own, so a zone still hides people behind it from the pointer.

const V = new URL(import.meta.url).search;
const [art, plan, { bake, carpet, createKit, planks, timber }] = await Promise.all([import("./art.js" + V), import("./floor.js" + V), import("./kit.js" + V)]);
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
/// shadows, a warm fill from the front so faces read, and a bright room for metal and glass to
/// reflect.
export function buildLights(scene, THREE, renderer) {
  scene.add(new THREE.HemisphereLight(0xf6f8ff, 0xd9c8b0, 1.35));
  const key = new THREE.DirectionalLight(0xfff1de, 2.1);
  key.position.set(-10, 22, 14);
  key.target.position.set(0, 0, 0);
  scene.add(key.target);
  key.castShadow = true;
  key.shadow.mapSize.set(4096, 4096);
  key.shadow.bias = -0.0002;
  key.shadow.normalBias = 0.02;
  Object.assign(key.shadow.camera, { left: -26, right: 26, top: 18, bottom: -18, near: 1, far: 70 });
  scene.add(key);
  const fill = new THREE.DirectionalLight(0xffe8cc, 0.6);
  fill.position.set(12, 8, 20);
  scene.add(fill);

  const room = new THREE.Scene();
  const glow = (color, w, h, x, y, z) => {
    const m = new THREE.Mesh(new THREE.BoxGeometry(w, h, 0.1), new THREE.MeshBasicMaterial({ color: new THREE.Color(color).multiplyScalar(4) }));
    m.position.set(x, y, z);
    m.lookAt(0, 0, 0);
    room.add(m);
  };
  room.add(new THREE.Mesh(new THREE.BoxGeometry(12, 8, 12), new THREE.MeshBasicMaterial({ color: 0x8a8d92, side: THREE.BackSide })));
  glow(0xffffff, 5, 2, 0, 3.6, 0.1);
  glow(0xcfe4ff, 4, 3, -5.5, 1, 0);
  glow(0xfff0d8, 4, 2, 3, 1.5, 5.5);
  const pmrem = new THREE.PMREMGenerator(renderer);
  scene.environment = pmrem.fromScene(room, 0.04).texture;
  pmrem.dispose();
}

/// Builds the room into `scene`. `opts.strings` holds the translated sign texts, `opts.board` the
/// material of the meeting room's screen. Returns `{handles}`: `hands` (the wall clock's hands,
/// which move), `board` (the screen's mesh) and `setTime(hour)`.
export function buildWorld(scene, THREE, opts) {
  const strings = opts.strings || {};
  const R = rng(opts.seed || 7);
  const { x0, x1, z0, z1, h: H } = ROOM;
  const W = x1 - x0, D = z1 - z0;
  const kit = createKit(THREE, scene);
  const { M, add, box, cyl, ball, shape, tube, plane } = kit;
  const flat = (m) => ((m.castShadow = false), m);
  /// A zone's own group: `build(g)` fills it, then it is baked.
  const zone = (build) => {
    const g = kit.group();
    build(g);
    return bake(THREE, g);
  };

  const wall = M(0xf3f0ea, { roughness: 0.95, envMapIntensity: 0.2 }), skirting = M(0xffffff, { roughness: 0.6 });
  const oak = M(0xffffff, { map: timber(THREE, R, [31, 42, 66]), roughness: 0.5 }), walnut = M(0xffffff, { map: timber(THREE, R, [24, 36, 36]), roughness: 0.55 });
  const frame = M(0x2b2f36, { roughness: 0.4, metalness: 0.4 }), black = M(0x17191d, { roughness: 0.4 }), white = M(0xf5f5f3, { roughness: 0.4 });
  const steel = M(0xc6cad0, { metalness: 0.8, roughness: 0.28, envMapIntensity: 1 }), chrome = M(0xe6e9ed, { metalness: 0.95, roughness: 0.12, envMapIntensity: 1.1 });
  const glass = M(0xdff0ff, { transparent: true, opacity: 0.16, roughness: 0.05, metalness: 0.1, depthWrite: false, envMapIntensity: 0.9 });
  const warm = M(0xfffdf8, { emissive: 0xffe2b0, emissiveIntensity: 1 });
  const paper = M(0xfcfcfb, { roughness: 0.9 });
  const sign = (text, background, w, x, y, z, ry = 0) => {
    const map = art.signTexture(THREE, text || "", { width: 512, height: 96, background, color: "#ffffff", size: 44 });
    plane(w, w * 0.1875, new THREE.MeshBasicMaterial({ map, toneMapped: false, transparent: true }), x, y, z, ry);
  };

  // ---------- the shell: floor, walls, windows ----------
  zone((g) => {
    flat(box(W + 0.4, 0.3, D + 0.2, M(0x9a7550), 0, -0.155, 0, g, 0));
    const floor = plane(W + 0.4, D + 0.2, M(0xffffff, { map: planks(THREE, R, [W / 2.6, D / 2.6]), roughness: 0.45, envMapIntensity: 0.35 }), 0, 0, 0, 0, g);
    floor.rotation.x = -Math.PI / 2;
    // A thin dark edge along the cut so the floor reads as a slab.
    flat(box(W + 0.4, 0.3, 0.06, M(0x3a3530), 0, -0.155, z1 + 0.13, g, 0));
  });
  /// A rug with a stitched edge.
  const rug = (w, d, color, edge, x, z) =>
    zone((g) => {
      flat(box(w, 0.022, d, M(edge, { roughness: 1 }), x, 0.009, z, g, 0.008));
      const top = plane(w - 0.16, d - 0.16, M(0xffffff, { map: carpet(THREE, R, color, [w / 1.5, d / 1.5]), roughness: 1, envMapIntensity: 0.1 }), x, 0.0215, z, 0, g);
      top.rotation.x = -Math.PI / 2;
    });
  rug(16, 7.5, "#66738b", 0x4c566a, -7.5, 2);
  rug(4.8, 4, "#c39a78", 0x9c7455, -16.6, 9.2);
  rug(10.6, 7.6, "#586379", 0x434c5e, -14.5, -8);
  rug(7, 5.6, "#3b4049", 0x2a2e35, 14, -8.8);
  rug(7.2, 3.6, "#cfc1ab", 0xa99a82, ...COLLAB);
  rug(4.4, 6.2, "#7d8f86", 0x5f7068, 16.9, 7.9);

  // The back wall with a band of windows over the kitchen and beside the meeting room's board; the
  // left wall's windows light the lounge. The view out is a calm sky over a park.
  const view = (() => {
    const c = document.createElement("canvas");
    c.width = 1024;
    c.height = 256;
    const x = c.getContext("2d");
    const g = x.createLinearGradient(0, 0, 0, 256);
    g.addColorStop(0, "#8fbdec");
    g.addColorStop(0.75, "#e4f0fb");
    x.fillStyle = g;
    x.fillRect(0, 0, 1024, 256);
    x.fillStyle = "rgba(255,255,255,.55)";
    for (let i = 0; i < 26; i++) {
      x.beginPath();
      x.ellipse((i % 5) * 220 + 40 + R() * 110, 50 + (i % 3) * 26 + R() * 14, 34 + R() * 34, 9 + R() * 8, 0, 0, 7);
      x.fill();
    }
    x.fillStyle = "#b9cadb";
    for (let i = 0; i < 40; i++) {
      const h = 24 + R() * 62;
      x.fillRect(i * 27, 210 - h, 16 + R() * 12, h + 20);
    }
    for (let i = 0; i < 160; i++) {
      x.fillStyle = ["#6f9f69", "#5f8f5c", "#83b179", "#547f54"][i % 4];
      x.beginPath();
      x.arc(R() * 1024, 236 - R() * 26, 7 + R() * 14, 0, 7);
      x.fill();
    }
    x.fillStyle = "#6b9660";
    x.fillRect(0, 238, 1024, 18);
    const t = new THREE.CanvasTexture(c);
    t.colorSpace = THREE.SRGBColorSpace;
    return new THREE.MeshBasicMaterial({ map: t, toneMapped: false });
  })();
  const WIN = { y0: 1.15, y1: 3.0 }, midY = (WIN.y0 + WIN.y1) / 2, winH = WIN.y1 - WIN.y0;
  /// A wall `len` long in its own frame (along x from 0, the room towards +z), with windows over
  /// the spans in `wins`.
  function wallWith(g, len, wins) {
    let cur = 0;
    for (const [a, b] of wins) {
      const w = b - a, mid = (a + b) / 2, panes = Math.max(1, Math.round(w / 1.6));
      box(a - cur, H, 0.2, wall, (cur + a) / 2, H / 2, -0.1, g, 0);
      box(w, WIN.y0, 0.2, wall, mid, WIN.y0 / 2, -0.1, g, 0);
      box(w, H - WIN.y1, 0.2, wall, mid, (WIN.y1 + H) / 2, -0.1, g, 0);
      // A narrow window shows only its share of the view.
      const out = plane(w, winH, view, mid, midY, -0.18, 0, g), uv = out.geometry.attributes.uv;
      for (let i = 0; i < uv.count; i++) uv.setX(i, uv.getX(i) * Math.min(1, w / 7.4));
      plane(w, winH, glass, mid, midY, -0.06, 0, g);
      for (let i = 0; i <= panes; i++) box(0.05, winH, 0.09, frame, a + (w * i) / panes, midY, -0.04, g, 0.006);
      for (const y of [WIN.y0, WIN.y1]) box(w + 0.05, 0.05, 0.09, frame, mid, y, -0.04, g, 0.006);
      box(w + 0.2, 0.035, 0.2, skirting, mid, WIN.y0 - 0.04, 0.06, g, 0.008);
      // A roller blind, a hand's breadth down.
      cyl(0.035, 0.035, w - 0.05, white, mid, WIN.y1 - 0.02, 0.05, g).rotation.z = Math.PI / 2;
      box(w - 0.08, 0.22, 0.006, M(0xe9e5dc, { roughness: 1 }), mid, WIN.y1 - 0.14, 0.05, g, 0);
      cur = b;
    }
    box(len - cur, H, 0.2, wall, (cur + len) / 2, H / 2, -0.1, g, 0);
    flat(box(len, 0.12, 0.025, skirting, len / 2, 0.06, 0.012, g, 0.006));
  }
  const back = kit.group(x0 - 0.2, 0, z0), left = kit.group(x0, 0, z1, Math.PI / 2), right = kit.group(x1, 0, z0, -Math.PI / 2);
  wallWith(back, W + 0.4, [[1.6, 3.4], [7.8, 9.2], [13.6, 22.6]]);
  wallWith(left, D, [[5, 11.5]]);
  wallWith(right, D, []);
  for (const g of [back, left, right]) bake(THREE, g);

  /// A slim linear light hung at height `y`, its glow facing down.
  const lamp = (g, w, x, y, z) => {
    box(w, 0.05, 0.09, black, x, y, z, g, 0.01);
    flat(box(w - 0.06, 0.012, 0.06, warm, x, y - 0.028, z, g, 0));
    for (const s of [-1, 1]) flat(cyl(0.004, 0.004, H - y, black, x + s * (w / 2 - 0.2), (H + y) / 2, z, g, 5));
  };
  const book = (g, w, d, color, x, y, z, turn) => {
    const b = kit.group(x, y, z, turn, g);
    box(w, 0.006, d, M(color), 0, 0.014, 0, b, 0.002);
    box(w, 0.006, d, M(color), 0, -0.014, 0, b, 0.002);
    box(w - 0.01, 0.022, d - 0.012, paper, 0.003, 0, 0, b, 0);
  };
  const mug = (g, x, y, z, color = 0xf5f5f3) => {
    const m = M(color, { roughness: 0.3 });
    cyl(0.038, 0.034, 0.09, m, x, y + 0.045, z, g);
    add(new THREE.TorusGeometry(0.023, 0.006, 6, 12), m, x + 0.042, y + 0.045, z, g);
  };
  const laptop = (g, x, y, z, turn) => {
    const l = kit.group(x, y, z, turn, g);
    box(0.34, 0.014, 0.24, steel, 0, 0.007, 0, l, 0.006);
    box(0.28, 0.002, 0.1, black, 0, 0.0145, -0.03, l, 0);
    box(0.1, 0.002, 0.06, M(0xaeb3ba), 0, 0.0145, 0.07, l, 0);
    const lid = kit.group(0, 0.014, -0.115, 0, l);
    lid.rotation.x = -0.3;
    box(0.34, 0.225, 0.009, steel, 0, 0.112, 0, lid, 0.004);
    plane(0.315, 0.2, M(0x9fc0ee, { emissive: 0x4d78b8, emissiveIntensity: 0.6 }), 0, 0.112, 0.0055, 0, lid);
  };

  // ---------- the collaboration table at the front ----------
  zone((g) => {
    const [cx, cz] = COLLAB;
    box(4.2, 0.05, 1.2, oak, cx, 0.755, cz, g, 0.015);
    for (const s of [-1, 1]) {
      tube([[cx + s * 1.75, 0.73, cz], [cx + s * 1.8, 0.4, cz - 0.24], [cx + s * 1.85, 0, cz - 0.5]], 0.028, frame, g);
      tube([[cx + s * 1.75, 0.73, cz], [cx + s * 1.8, 0.4, cz + 0.24], [cx + s * 1.85, 0, cz + 0.5]], 0.028, frame, g);
      box(3.6, 0.05, 0.36, oak, cx, 0.435, cz + s * 0.95, g, 0.012);
      box(3.5, 0.045, 0.34, M(0x5b6474, { roughness: 1 }), cx, 0.475, cz + s * 0.95, g, 0.02);
      for (const dx of [-1.55, 1.55]) for (const dz of [-0.13, 0.13]) box(0.035, 0.42, 0.035, frame, cx + dx, 0.21, cz + s * 0.95 + dz, g, 0.006);
    }
    laptop(g, cx - 1.2, 0.78, cz + 0.26, 0);
    laptop(g, cx + 1.2, 0.78, cz - 0.26, Math.PI);
    mug(g, cx + 0.3, 0.78, cz + 0.28, 0xe0a83c);
    mug(g, cx - 0.55, 0.78, cz - 0.2);
    for (let i = 0; i < 3; i++) box(0.21, 0.002, 0.297, paper, cx + 0.1 + i * 0.06, 0.782 + i * 0.002, cz - 0.08, g, 0).rotation.y = 0.2 + i * 0.25;
    lamp(g, 2.6, cx, 2.3, cz);
  });

  // ---------- the meeting room ----------
  const [d0, d1] = MEETING.door;
  zone((g) => {
    const depth = MEETING.z1 - z0;
    const frost = M(0xffffff, { transparent: true, opacity: 0.32, depthWrite: false });
    /// A glass wall `len` long from (x, z), with a frosted band at eye height.
    const pane = (x, z, len, turn, posts) => {
      const p = kit.group(x, 0, z, turn, g);
      plane(len, H, glass, len / 2, H / 2, 0, 0, p).renderOrder = 1;
      plane(len, 0.3, frost, len / 2, 1.45, 0.01, 0, p).renderOrder = 1;
      for (const y of [0.03, H - 0.03]) box(len, 0.06, 0.07, frame, len / 2, y, 0, p, 0.006);
      for (let i = 0; i <= posts; i++) box(0.045, H, 0.07, frame, (len * i) / posts, H / 2, 0, p, 0.006);
    };
    pane(x0, MEETING.z1, d0 - x0, 0, 4);
    pane(MEETING.x1, MEETING.z1, depth, Math.PI / 2, 4);
    box(d1 - d0, 0.06, 0.07, frame, (d0 + d1) / 2, H - 0.03, MEETING.z1, g, 0.006);
    box(0.05, H, 0.07, frame, d1, H / 2, MEETING.z1, g, 0.006);
    // The open glass door with its bar handle.
    const wide = d1 - d0 - 0.2, door = kit.group(d0 + 0.05, 0, MEETING.z1, -Math.PI / 2, g);
    plane(wide, H - 0.4, glass, wide / 2, (H - 0.4) / 2, 0, 0, door).renderOrder = 1;
    for (const x of [0, wide]) box(0.045, H - 0.4, 0.04, frame, x, (H - 0.4) / 2, 0, door, 0.006);
    for (const s of [-1, 1]) cyl(0.012, 0.012, 0.6, steel, wide - 0.16, 1.1, s * 0.05, door, 10);

    const [tx, tz] = MEETING.table;
    shape([[0, 2.18, 0.8], [0.012, 2.2, 0.82], [0.045, 2.2, 0.82], [0.055, 2.18, 0.8]], M(0x6b4a33, { roughness: 0.4 }), tx, 0.725, tz, g, 60, 4);
    for (const s of [-1, 1]) {
      box(0.12, 0.7, 0.5, black, tx + s * 1.25, 0.37, tz, g, 0.03);
      box(0.4, 0.03, 0.9, black, tx + s * 1.25, 0.03, tz, g, 0.012);
    }
    // The conference phone, notepads and water glasses.
    shape([[0, 0.12, 0.12], [0.02, 0.11, 0.11], [0.045, 0.05, 0.05]], black, tx, 0.78, tz, g);
    const water = M(0xe4f3ff, { transparent: true, opacity: 0.45, roughness: 0.05, envMapIntensity: 1 });
    const cloth = M(0x3d4554, { roughness: 0.95 });
    for (const dx of [-1.5, 0, 1.5]) {
      for (const s of [-1, 1]) {
        box(0.16, 0.012, 0.22, paper, tx + dx, 0.786, tz + s * 0.5, g, 0.003);
        cyl(0.004, 0.004, 0.14, black, tx + dx + 0.12, 0.785, tz + s * 0.5, g, 6).rotation.x = Math.PI / 2;
        cyl(0.032, 0.027, 0.11, water, tx + dx - 0.18, 0.835, tz + s * 0.42, g, 16);
        const c = kit.group(tx + dx, 0, tz + s * 1.2, s > 0 ? 0 : Math.PI, g);
        shape([[0, 0.22, 0.2], [0.03, 0.26, 0.25], [0.07, 0.25, 0.24], [0.085, 0.2, 0.19]], cloth, 0, 0.4, 0, c, 28, 3.2);
        shape([[0, 0.19, 0.02], [0.12, 0.24, 0.03, 0, -0.01], [0.34, 0.24, 0.028, 0, 0.02], [0.45, 0.18, 0.016, 0, 0.04]], cloth, 0, 0.53, 0.24, c, 28, 3);
        for (const lx of [-0.23, 0.23]) {
          tube([[lx, 0, -0.24], [lx, 0.38, -0.2], [lx, 0.41, 0.1], [lx * 0.9, 0.6, 0.25]], 0.011, chrome, c);
          tube([[lx, 0.4, 0.05], [lx, 0.2, 0.17], [lx, 0, 0.26]], 0.011, chrome, c);
        }
      }
    }
    // The board's surround and a soundbar under it.
    box(3.52, 2.0, 0.06, black, tx, 2.08, z0 + 0.04, g, 0.015);
    box(1.6, 0.07, 0.09, black, tx, 1.0, z0 + 0.06, g, 0.02);
    // The whiteboard: an aluminium frame, a pen tray with markers and an eraser.
    box(0.03, 1.36, 2.88, steel, x0 + 0.03, 1.65, -8, g, 0.008);
    box(0.09, 0.02, 1.6, steel, x0 + 0.08, 0.98, -8, g, 0.006);
    [0xd64545, 0x2b6fd6, 0x2a9d5a, 0x17191d].forEach((c, i) => (cyl(0.009, 0.009, 0.13, M(c), x0 + 0.09, 1.0, -8.5 + i * 0.17, g, 10).rotation.x = Math.PI / 2));
    box(0.045, 0.035, 0.13, M(0x3a4a66), x0 + 0.09, 1.008, -7.6, g, 0.008);
    lamp(g, 3.2, tx, 2.75, tz);
  });
  const board = plane(3.4, 1.9, opts.board, MEETING.table[0], 2.08, z0 + 0.075);
  const scribbles = (() => {
    const c = document.createElement("canvas");
    c.width = 1024;
    c.height = 512;
    const x = c.getContext("2d");
    x.scale(2, 2);
    x.fillStyle = "#fdfdfd";
    x.fillRect(0, 0, 512, 256);
    x.lineWidth = 3;
    x.lineCap = x.lineJoin = "round";
    x.strokeStyle = "#2b6fd6";
    for (const a of [40, 200, 360]) {
      x.beginPath();
      x.roundRect(a, 40, 110, 56, 8);
      x.stroke();
    }
    x.beginPath();
    for (const a of [150, 310]) {
      x.moveTo(a + 4, 68);
      x.lineTo(a + 44, 68);
      x.moveTo(a + 36, 61);
      x.lineTo(a + 45, 68);
      x.lineTo(a + 36, 75);
    }
    x.stroke();
    x.strokeStyle = "#d64545";
    x.beginPath();
    x.moveTo(415, 98);
    x.bezierCurveTo(415, 150, 95, 150, 95, 102);
    x.moveTo(88, 112);
    x.lineTo(95, 101);
    x.lineTo(103, 111);
    x.stroke();
    x.strokeStyle = "#3a3f4a";
    x.lineWidth = 2;
    const scrawl = (from, y, len) => {
      x.beginPath();
      x.moveTo(from, y);
      for (let i = 4; i < len; i += 4) x.lineTo(from + i, y + (R() - 0.5) * 7);
      x.stroke();
    };
    for (const a of [56, 216, 376]) {
      scrawl(a, 62, 60);
      scrawl(a, 77, 40 + R() * 36);
    }
    for (let i = 0; i < 4; i++) {
      x.strokeRect(48, 164 + i * 21, 11, 11);
      scrawl(70, 170 + i * 21, 80 + R() * 110);
    }
    ["#f7e07a", "#f3b0c3", "#a9d8f0"].forEach((color, i) => {
      x.fillStyle = color;
      x.fillRect(330 + i * 52, 164 + (i % 2) * 22, 42, 42);
    });
    const t = new THREE.CanvasTexture(c);
    t.colorSpace = THREE.SRGBColorSpace;
    t.anisotropy = 8;
    return t;
  })();
  plane(2.8, 1.28, M(0xffffff, { map: scribbles, roughness: 0.18, envMapIntensity: 0.6 }), x0 + 0.05, 1.65, -8, Math.PI / 2);
  sign(strings.meeting_room, "#2b2f36", 1.4, (d0 + d1) / 2, H - 0.35, MEETING.z1 + 0.05);

  // ---------- the kitchen ----------
  zone((g) => {
    const [c0, c1] = KITCHEN.counter, mid = (c0 + c1) / 2;
    const door = M(0x66745f, { roughness: 0.6 }), stone = M(0xf1eee7, { roughness: 0.2, envMapIntensity: 0.7 });
    box(c1 - c0 - 0.02, 0.76, 0.58, M(0x4c5648), mid, 0.48, z0 + 0.3, g, 0);
    box(c1 - c0 - 0.06, 0.1, 0.5, black, mid, 0.05, z0 + 0.28, g, 0);
    const units = Math.round((c1 - c0) / 0.62), uw = (c1 - c0) / units;
    for (let i = 0; i < units; i++) {
      const x = c0 + (i + 0.5) * uw;
      for (const [h, y] of i % 4 === 1 ? [[0.22, 0.73], [0.22, 0.49], [0.24, 0.24]] : [[0.72, 0.48]]) {
        box(uw - 0.012, h, 0.022, door, x, y, z0 + 0.6, g, 0.006);
        box(0.16, 0.012, 0.022, steel, x, y + h / 2 - 0.045, z0 + 0.622, g, 0.005);
      }
    }
    box(c1 - c0 + 0.04, 0.04, 0.68, stone, mid, 0.885, z0 + 0.34, g, 0.01);
    // A tiled splashback up to the window sill.
    for (let x = c0; x < c1 - 0.01; x += 0.2) for (const y of [0.955, 1.053]) box(0.194, 0.092, 0.012, white, x + 0.1, y, z0 + 0.012, g, 0.003);

    // The espresso machine: body, two groups with portafilters, steam wands, gauge, drip tray and
    // cups warming on top; the grinder beside it.
    const m = kit.group(KITCHEN.machine, 0.905, z0 + 0.33, 0, g);
    box(0.62, 0.1, 0.44, steel, 0, 0.07, 0, m, 0.012);
    box(0.62, 0.3, 0.2, M(0xa3312b, { roughness: 0.25, envMapIntensity: 0.8 }), 0, 0.26, -0.11, m, 0.02);
    box(0.64, 0.1, 0.42, steel, 0, 0.42, 0, m, 0.02);
    for (let i = 0; i < 9; i++) box(0.04, 0.006, 0.17, black, -0.24 + i * 0.06, 0.123, 0.12, m, 0);
    for (const s of [-1, 1]) {
      cyl(0.036, 0.036, 0.05, chrome, s * 0.14, 0.35, 0.1, m);
      cyl(0.033, 0.026, 0.03, black, s * 0.14, 0.31, 0.1, m);
      tube([[s * 0.14, 0.312, 0.12], [s * 0.14, 0.305, 0.2], [s * 0.14, 0.295, 0.27]], 0.012, black, m);
      tube([[s * 0.28, 0.37, 0.12], [s * 0.3, 0.28, 0.17], [s * 0.29, 0.17, 0.15]], 0.006, chrome, m);
      for (let i = 0; i < 3; i++) mug(m, s * (0.08 + i * 0.09), 0.47, i % 2 ? 0.06 : -0.06);
    }
    mug(m, 0.14, 0.127, 0.1);
    cyl(0.032, 0.032, 0.012, white, 0, 0.42, 0.212, m).rotation.x = Math.PI / 2;
    const gx = KITCHEN.machine + 0.52;
    box(0.17, 0.27, 0.24, black, gx, 1.045, z0 + 0.3, g, 0.02);
    cyl(0.085, 0.05, 0.17, M(0x6b4a33, { transparent: true, opacity: 0.8, roughness: 0.1 }), gx, 1.265, z0 + 0.3, g);
    cyl(0.088, 0.088, 0.016, black, gx, 1.357, z0 + 0.3, g);
    // A row of clean cups on a tray.
    box(0.62, 0.012, 0.2, oak, KITCHEN.machine - 0.82, 0.911, z0 + 0.4, g, 0.005);
    for (let i = 0; i < 5; i++) mug(g, KITCHEN.machine - 1.06 + i * 0.115, 0.917, z0 + 0.4);

    // The sink: a steel bowl, a tall bent tap, soap and plates in a drying rack.
    const sx = KITCHEN.sink;
    box(0.62, 0.008, 0.44, steel, sx, 0.907, z0 + 0.36, g, 0.003);
    box(0.54, 0.004, 0.36, M(0x6d737b, { metalness: 0.7, roughness: 0.35 }), sx, 0.912, z0 + 0.36, g, 0);
    cyl(0.026, 0.026, 0.004, black, sx, 0.915, z0 + 0.36, g);
    tube([[sx, 0.9, z0 + 0.1], [sx, 1.16, z0 + 0.1], [sx, 1.27, z0 + 0.17], [sx, 1.25, z0 + 0.27], [sx, 1.17, z0 + 0.29]], 0.014, chrome, g);
    tube([[sx + 0.02, 0.96, z0 + 0.1], [sx + 0.09, 0.98, z0 + 0.12]], 0.008, chrome, g);
    cyl(0.028, 0.03, 0.13, M(0x9cc7b0, { transparent: true, opacity: 0.85, roughness: 0.2 }), sx + 0.42, 0.97, z0 + 0.14, g);
    tube([[sx + 0.42, 1.03, z0 + 0.14], [sx + 0.42, 1.075, z0 + 0.14], [sx + 0.42, 1.075, z0 + 0.18]], 0.006, chrome, g);
    box(0.34, 0.012, 0.3, steel, sx - 0.54, 0.915, z0 + 0.34, g, 0.004);
    for (let i = 0; i < 4; i++) cyl(0.11, 0.09, 0.012, white, sx - 0.62 + i * 0.055, 1.02, z0 + 0.34, g, 28).rotation.z = Math.PI / 2 - 0.12;

    // A fruit bowl, a kettle and a toaster.
    shape([[0, 0.09, 0.09], [0.02, 0.12, 0.12], [0.09, 0.2, 0.2], [0.1, 0.2, 0.2]], M(0xb98a58), 0.8, 0.905, z0 + 0.38, g, 30);
    for (const [dx, dz, c] of [[0, 0, 0xd64545], [0.09, 0.03, 0xe8a33d], [-0.08, 0.05, 0x9ac44b], [0.01, -0.09, 0xe8a33d], [-0.07, -0.05, 0xd64545]]) ball(0.052, M(c, { roughness: 0.45 }), 0.8 + dx, 1.02, z0 + 0.38 + dz, g);
    shape([[0, 0.085, 0.085], [0.02, 0.09, 0.09], [0.16, 0.07, 0.07], [0.19, 0.045, 0.045], [0.21, 0.012, 0.012]], steel, 1.4, 0.905, z0 + 0.3, g);
    tube([[1.32, 1.07, z0 + 0.3], [1.25, 1.07, z0 + 0.3], [1.26, 0.95, z0 + 0.3], [1.32, 0.93, z0 + 0.3]], 0.011, black, g);
    tube([[1.46, 1.0, z0 + 0.3], [1.52, 1.07, z0 + 0.3]], 0.014, steel, g);
    box(0.28, 0.18, 0.17, M(0xe8dfcf, { roughness: 0.3 }), -0.1, 0.997, z0 + 0.3, g, 0.03);
    for (const dz of [-0.035, 0.035]) box(0.2, 0.004, 0.028, black, -0.1, 1.087, z0 + 0.3 + dz, g, 0);
    box(0.02, 0.03, 0.03, black, 0.05, 1.03, z0 + 0.3, g, 0.005);

    // The fridge: two doors and a freezer drawer, bar handles, a water dispenser and notes under
    // magnets.
    const [fx, fz] = KITCHEN.fridge, shell = M(0xd3d7dc, { metalness: 0.6, roughness: 0.33, envMapIntensity: 0.8 });
    box(0.92, 1.98, 0.66, M(0x8d9299, { metalness: 0.4 }), fx, 1.03, fz - 0.03, g, 0.01);
    for (const s of [-1, 1]) {
      box(0.452, 1.2, 0.05, shell, fx + s * 0.231, 1.42, fz + 0.33, g, 0.014);
      cyl(0.011, 0.011, 0.72, chrome, fx + s * 0.045, 1.4, fz + 0.39, g, 12);
      for (const y of [1.08, 1.72]) box(0.014, 0.014, 0.04, chrome, fx + s * 0.045, y, fz + 0.37, g, 0);
    }
    box(0.914, 0.7, 0.05, shell, fx, 0.45, fz + 0.33, g, 0.014);
    cyl(0.011, 0.011, 0.6, chrome, fx, 0.72, fz + 0.39, g, 12).rotation.z = Math.PI / 2;
    box(0.17, 0.3, 0.012, black, fx - 0.24, 1.42, fz + 0.355, g, 0.006);
    box(0.1, 0.05, 0.006, M(0x6fb0e8, { emissive: 0x2f6fb0, emissiveIntensity: 0.7 }), fx - 0.24, 1.52, fz + 0.363, g, 0);
    for (const [dx, y, c] of [[0.18, 1.66, 0xf7e07a], [0.31, 1.56, 0xffffff], [0.2, 1.48, 0xf3b0c3]]) {
      box(0.09, 0.11, 0.003, M(c), fx + dx, y, fz + 0.358, g, 0).rotation.z = (R() - 0.5) * 0.25;
      ball(0.01, M(0xd64545), fx + dx, y + 0.04, fz + 0.362, g);
    }

    // The high table with wooden stools and pendant lamps above.
    const [tx, tz] = KITCHEN.table;
    box(3.2, 0.05, 1.0, oak, tx, 1.025, tz, g, 0.014);
    for (const dx of [-1.35, 1.35]) {
      for (const dz of [-0.38, 0.38]) box(0.05, 1.0, 0.05, frame, tx + dx, 0.5, tz + dz, g, 0.006);
      box(0.05, 0.05, 0.76, frame, tx + dx, 0.2, tz, g, 0.006);
    }
    box(2.7, 0.04, 0.04, frame, tx, 0.2, tz, g, 0.006);
    for (const ox of [-1, 0, 1]) {
      for (const oz of [-0.9, 0.9]) {
        const x = tx + ox, z = tz + oz;
        shape([[0, 0.17, 0.17], [0.02, 0.185, 0.185], [0.05, 0.18, 0.18], [0.065, 0.13, 0.13]], M(0x9a6b43, { roughness: 0.6 }), x, 0.68, z, g);
        for (let i = 0; i < 4; i++) {
          const a = (i + 0.5) * (Math.PI / 2), c = Math.cos(a), s = Math.sin(a);
          tube([[x + c * 0.11, 0.68, z + s * 0.11], [x + c * 0.22, 0, z + s * 0.22]], 0.011, frame, g);
        }
        add(new THREE.TorusGeometry(0.175, 0.009, 8, 28), frame, x, 0.25, z, g).rotation.x = Math.PI / 2;
      }
      flat(cyl(0.004, 0.004, 0.9, black, tx + ox, 2.95, tz, g, 5));
      shape([[0, 0.15, 0.15], [0.05, 0.14, 0.14], [0.13, 0.05, 0.05], [0.17, 0.025, 0.025]], M(0xc98a2b, { roughness: 0.35, metalness: 0.4 }), tx + ox, 2.36, tz, g);
      flat(ball(0.05, warm, tx + ox, 2.36, tz, g));
    }
    mug(g, tx + 0.7, 1.05, tz - 0.1, 0x2f6fae);
    book(g, 0.24, 0.17, 0xc9563c, tx + 0.05, 1.067, tz + 0.05, 0.3);

    // The water dispenser: cabinet, alcove with a cold and a hot tap over a drip tray, status
    // lights, the bottle upside down in its collar, and a tube of paper cups.
    const [wx, wz] = KITCHEN.cooler;
    box(0.36, 0.6, 0.36, white, wx, 0.31, wz, g, 0.025);
    box(0.36, 0.38, 0.12, white, wx, 0.8, wz - 0.12, g, 0.02);
    for (const s of [-1, 1]) box(0.03, 0.38, 0.3, white, wx + s * 0.165, 0.8, wz, g, 0.01);
    box(0.36, 0.14, 0.36, white, wx, 1.04, wz, g, 0.025);
    box(0.29, 0.34, 0.01, M(0x3b4048), wx, 0.79, wz - 0.055, g, 0);
    box(0.28, 0.018, 0.17, M(0x565c66), wx, 0.622, wz + 0.05, g, 0.006);
    for (let i = 0; i < 6; i++) box(0.25, 0.005, 0.008, steel, wx, 0.633, wz - 0.01 + i * 0.026, g, 0);
    for (const [s, c] of [[-1, 0x2f7fd6], [1, 0xd64545]]) {
      cyl(0.014, 0.014, 0.06, white, wx + s * 0.065, 0.93, wz + 0.03, g, 12);
      box(0.034, 0.02, 0.06, M(c), wx + s * 0.065, 0.965, wz + 0.05, g, 0.006);
      flat(ball(0.008, M(c, { emissive: c, emissiveIntensity: 0.8 }), wx + s * 0.065, 1.05, wz + 0.18, g));
    }
    box(0.31, 0.44, 0.01, M(0xe2e5e9), wx, 0.33, wz + 0.182, g, 0.006);
    const bottle = M(0x7db9ee, { transparent: true, opacity: 0.5, roughness: 0.06, envMapIntensity: 1 });
    shape([
      [0, 0.03, 0.03], [0.04, 0.035, 0.035], [0.08, 0.12, 0.12], [0.1, 0.135, 0.135], [0.17, 0.138, 0.138], [0.185, 0.13, 0.13], [0.2, 0.138, 0.138],
      [0.29, 0.138, 0.138], [0.305, 0.13, 0.13], [0.32, 0.138, 0.138], [0.4, 0.135, 0.135], [0.43, 0.11, 0.11],
    ], bottle, wx, 1.09, wz, g, 30);
    cyl(0.075, 0.1, 0.03, M(0x3b7fc4), wx, 1.12, wz, g);
    cyl(0.034, 0.034, 0.34, M(0xe9edf1, { transparent: true, opacity: 0.6 }), wx + 0.22, 0.95, wz + 0.05, g, 16);
    cyl(0.03, 0.022, 0.07, white, wx + 0.22, 0.75, wz + 0.05, g, 16);

    // Herbs on the counter.
    for (let i = 0; i < 3; i++) {
      const x = 2.0 + i * 0.22, z = z0 + 0.2;
      cyl(0.065, 0.05, 0.1, M(0xb5653a, { roughness: 0.9 }), x, 0.955, z, g);
      for (let j = 0; j < 14; j++) {
        const a = j * 2.4, r = 0.02 + (j % 4) * 0.014;
        ball(0.02, M(j % 2 ? 0x4f9e4d : 0x3d8a45), x + Math.cos(a) * r, 1.02 + (j % 5) * 0.022, z + Math.sin(a) * r, g).scale.y = 0.6;
      }
    }
  });
  sign(strings.kitchen, "#5f6b5a", 1.3, -1.9, 3.2, z0 + 0.03);

  // ---------- the phone booth ----------
  zone((g) => {
    const shell = M(0x2f4d55, { roughness: 0.6 }), felt = M(0x4c7f88, { roughness: 1 });
    const bz = (BOOTH.z0 + BOOTH.z1) / 2, depth = BOOTH.z1 - BOOTH.z0;
    // Quilted acoustic panels line the shell.
    for (const s of [-1, 1]) {
      box(0.09, 2.3, depth, shell, BOOTH.x + s * 0.8, 1.15, bz, g, 0.03);
      for (let y = 0.35; y < 2.1; y += 0.44) for (const dz of [-0.62, 0, 0.62]) box(0.03, 0.42, 0.6, felt, BOOTH.x + s * 0.745, y, bz + dz, g, 0.015);
    }
    for (let y = 0.35; y < 2.1; y += 0.44) for (const dx of [-0.48, 0, 0.48]) box(0.46, 0.42, 0.03, felt, BOOTH.x + dx, y, BOOTH.z0 + 0.06, g, 0.015);
    box(1.6, 2.3, 0.05, shell, BOOTH.x, 1.15, BOOTH.z0 + 0.025, g, 0.01);
    box(1.72, 0.1, depth + 0.04, shell, BOOTH.x, 2.34, bz, g, 0.03);
    box(1.6, 0.03, depth, shell, BOOTH.x, 0.015, bz, g, 0.01);
    box(1.1, 0.035, 0.4, oak, BOOTH.x, 1.05, BOOTH.z0 + 0.28, g, 0.01);
    flat(box(0.7, 0.02, 0.1, warm, BOOTH.x, 2.28, bz, g, 0.005));
    // The desk phone.
    box(0.2, 0.04, 0.18, black, BOOTH.x + 0.3, 1.087, BOOTH.z0 + 0.28, g, 0.012);
    box(0.045, 0.035, 0.2, black, BOOTH.x + 0.24, 1.125, BOOTH.z0 + 0.28, g, 0.015);
    box(0.09, 0.004, 0.05, M(0x8fc0a9), BOOTH.x + 0.33, 1.109, BOOTH.z0 + 0.24, g, 0);
    // The glass front, its other half open.
    plane(0.76, 2.2, glass, BOOTH.x - 0.38, 1.15, BOOTH.z1, 0, g).renderOrder = 1;
    for (const x of [-0.76, 0]) box(0.035, 2.24, 0.04, frame, BOOTH.x + x, 1.16, BOOTH.z1, g, 0.006);
  });

  // ---------- the video studio ----------
  zone((g) => {
    // The paper backdrop hangs from its roll and sweeps out along the floor.
    const sweep = new THREE.PlaneGeometry(4.6, 1, 1, 24), p = sweep.attributes.position;
    for (let i = 0; i < p.count; i++) {
      const t = 0.5 - p.getY(i), a = Math.max(0, Math.min(1, (t - 0.45) / 0.2)) * (Math.PI / 2), out = Math.max(0, (t - 0.65) / 0.35);
      p.setY(i, t < 0.45 ? 2.95 - (t / 0.45) * 2.12 : 0.83 - Math.sin(a) * 0.8);
      p.setZ(i, 0.25 + (1 - Math.cos(a)) * 0.8 + out * 1.7);
    }
    sweep.computeVertexNormals();
    flat(add(sweep, M(0xeae6dd, { roughness: 1, envMapIntensity: 0.1, side: THREE.DoubleSide }), STUDIO.set, 0, z0, g));
    cyl(0.07, 0.07, 4.9, white, STUDIO.set, 2.97, z0 + 0.22, g).rotation.z = Math.PI / 2;
    for (const s of [-1, 1]) {
      cyl(0.02, 0.02, 3.0, black, STUDIO.set + s * 2.45, 1.5, z0 + 0.22, g, 10);
      for (const a of [-0.35, 0.35]) box(0.04, 0.025, 0.7, black, STUDIO.set + s * 2.45 + a * 0.4, 0.035, z0 + 0.36, g, 0).rotation.y = a;
    }
    // What is being filmed: a bottle on a stool.
    const pz = z0 + 1.35;
    cyl(0.2, 0.2, 0.035, oak, STUDIO.set, 0.62, pz, g, 28);
    for (let i = 0; i < 3; i++) {
      const c = Math.cos(i * 2.1), s = Math.sin(i * 2.1);
      tube([[STUDIO.set + c * 0.12, 0.61, pz + s * 0.12], [STUDIO.set + c * 0.21, 0.03, pz + s * 0.21]], 0.014, walnut, g);
    }
    shape([[0, 0.05, 0.05], [0.12, 0.055, 0.055], [0.16, 0.02, 0.02], [0.21, 0.018, 0.018]], M(0x2f6fae, { roughness: 0.15, envMapIntensity: 0.9 }), STUDIO.set, 0.64, pz, g);

    // A tripod with a cinema camera: body, lens, viewfinder screen, pan bar and top handle.
    const [cx, cz] = STUDIO.camera;
    for (let i = 0; i < 3; i++) {
      const a = (i * 2 * Math.PI) / 3 + 0.5, c = Math.cos(a), s = Math.sin(a);
      tube([[cx + c * 0.05, 1.28, cz + s * 0.05], [cx + c * 0.26, 0.64, cz + s * 0.26]], 0.02, black, g);
      tube([[cx + c * 0.26, 0.64, cz + s * 0.26], [cx + c * 0.46, 0.01, cz + s * 0.46]], 0.013, steel, g);
    }
    cyl(0.055, 0.07, 0.1, black, cx, 1.31, cz, g);
    tube([[cx + 0.03, 1.33, cz + 0.05], [cx + 0.12, 1.24, cz + 0.42]], 0.011, black, g);
    box(0.17, 0.17, 0.27, black, cx, 1.46, cz, g, 0.015);
    cyl(0.055, 0.06, 0.14, black, cx, 1.46, cz - 0.2, g).rotation.x = Math.PI / 2;
    cyl(0.062, 0.062, 0.02, steel, cx, 1.46, cz - 0.17, g).rotation.x = Math.PI / 2;
    cyl(0.048, 0.048, 0.004, M(0x1c2b4a, { roughness: 0.05, envMapIntensity: 1.4 }), cx, 1.46, cz - 0.272, g).rotation.x = Math.PI / 2;
    tube([[cx, 1.54, cz - 0.1], [cx, 1.61, cz - 0.08], [cx, 1.61, cz + 0.08], [cx, 1.54, cz + 0.1]], 0.012, black, g);
    box(0.2, 0.125, 0.018, black, cx - 0.2, 1.55, cz + 0.06, g, 0.005);
    plane(0.18, 0.105, M(0xb9cbe2, { emissive: 0x6f8fb8, emissiveIntensity: 0.5 }), cx - 0.2, 1.55, cz + 0.071, 0, g);
    flat(ball(0.009, M(0xff3b30, { emissive: 0xff3b30, emissiveIntensity: 1 }), cx + 0.06, 1.555, cz + 0.12, g));

    for (const [sx, sz] of STUDIO.softboxes) {
      cyl(0.016, 0.02, 1.9, black, sx, 0.97, sz, g, 10);
      for (let i = 0; i < 3; i++) tube([[sx, 0.35, sz], [sx + Math.cos(i * 2.1) * 0.36, 0.035, sz + Math.sin(i * 2.1) * 0.36]], 0.011, black, g);
      // A pyramid of black cloth with a glowing diffuser.
      const soft = kit.group(sx, 2.05, sz, 0, g);
      soft.lookAt(STUDIO.set, 1.1, z0 + 1.2);
      add(new THREE.CylinderGeometry(0.52, 0.12, 0.4, 4), M(0x1d1f24, { roughness: 0.9, flatShading: true }), 0, 0, 0, soft).rotation.set(Math.PI / 2, Math.PI / 4, 0);
      flat(box(0.7, 0.7, 0.02, M(0xffffff, { emissive: 0xfff6e4, emissiveIntensity: 0.95 }), 0, 0, 0.205, soft, 0));
    }
    // An equipment case by the wall.
    box(0.8, 0.42, 0.46, M(0x2f343c, { roughness: 0.5 }), 18.6, 0.23, -10.9, g, 0.03);
    for (const y of [0.05, 0.41]) box(0.82, 0.03, 0.48, steel, 18.6, y, -10.9, g, 0.01);
    for (const dx of [-0.22, 0.22]) box(0.06, 0.08, 0.02, steel, 18.6 + dx, 0.32, -10.66, g, 0.005);
  });
  sign(strings.studio, "#b3261e", 1.3, STUDIO.set, 3.22, z0 + 0.04);

  // ---------- the lounge ----------
  /// A cushion `w` x `h` x `d`: a soft block bulging in the middle.
  const cushion = (g, w, h, d, mat, x, y, z) => shape([[-h / 2, w * 0.42, d * 0.42], [-h * 0.3, w * 0.49, d * 0.49], [0, w / 2, d / 2], [h * 0.3, w * 0.49, d * 0.49], [h / 2, w * 0.42, d * 0.42]], mat, x, y, z, g, 32, 5);
  /// An armchair at (x, z) facing `yaw` (0 faces -z).
  function armchair(parent, x, z, yaw, mat) {
    const g = kit.group(x, 0, z, yaw, parent);
    box(0.82, 0.16, 0.76, mat, 0, 0.24, 0.02, g, 0.05);
    cushion(g, 0.6, 0.16, 0.62, mat, 0, 0.375, -0.05);
    cushion(g, 0.66, 0.16, 0.6, mat, 0, 0.68, 0.3).rotation.x = Math.PI / 2 + 0.2;
    for (const s of [-1, 1]) {
      box(0.13, 0.36, 0.74, mat, s * 0.36, 0.44, 0.02, g, 0.055);
      for (const dz of [-0.28, 0.3]) cyl(0.022, 0.014, 0.17, walnut, s * 0.33, 0.085, dz, g, 10);
    }
  }
  zone((g) => {
    const fabric = M(0x70839e, { roughness: 1, envMapIntensity: 0.15 }), accent = M(0xe0b36a, { roughness: 1 }), rust = M(0xb8653f, { roughness: 0.95 });
    const sx = LOUNGE.sofaX, lz = LOUNGE.z;
    box(0.92, 0.18, 3.3, fabric, sx, 0.23, lz, g, 0.05);
    box(0.22, 0.62, 3.3, fabric, sx - 0.36, 0.5, lz, g, 0.07);
    for (const s of [-1, 1]) {
      box(0.92, 0.46, 0.22, fabric, sx, 0.4, lz + s * 1.58, g, 0.07);
      for (const dx of [-0.36, 0.36]) cyl(0.024, 0.016, 0.15, walnut, sx + dx, 0.075, lz + s * 1.5, g, 10);
    }
    for (const dz of [-0.98, 0, 0.98]) {
      cushion(g, 0.68, 0.17, 0.96, fabric, sx + 0.1, 0.385, lz + dz);
      cushion(g, 0.44, 0.18, 0.94, fabric, sx - 0.2, 0.66, lz + dz).rotation.z = Math.PI / 2 - 0.18;
    }
    for (const [dz, m, turn] of [[-1.2, accent, 0.3], [1.25, rust, -0.25]]) cushion(g, 0.4, 0.14, 0.4, m, sx - 0.02, 0.66, lz + dz).rotation.set(turn, 0, Math.PI / 2 - 0.35);
    const [tx, tz] = LOUNGE.table;
    cyl(0.55, 0.53, 0.035, walnut, tx, 0.4, tz, g, 40);
    for (let i = 0; i < 3; i++) {
      const a = i * 2.094 + 0.4;
      tube([[tx + Math.cos(a) * 0.3, 0.39, tz + Math.sin(a) * 0.3], [tx + Math.cos(a) * 0.42, 0, tz + Math.sin(a) * 0.42]], 0.018, walnut, g);
    }
    book(g, 0.3, 0.22, 0xc9563c, tx - 0.12, 0.435, tz + 0.12, 0.4);
    book(g, 0.26, 0.19, 0x2f6fae, tx - 0.11, 0.47, tz + 0.12, 0.1);
    mug(g, tx + 0.24, 0.418, tz - 0.08);
    armchair(g, ...LOUNGE.armchair, -Math.PI / 2 - 0.6, rust);
    // An arc floor lamp in the corner.
    cyl(0.17, 0.18, 0.03, black, -19.4, 0.03, 11.4, g, 28);
    tube([[-19.4, 0.03, 11.4], [-19.42, 1.3, 11.4], [-19.2, 1.92, 11.3], [-18.8, 1.95, 11.1]], 0.014, black, g);
    shape([[0, 0.2, 0.2], [0.03, 0.2, 0.2], [0.2, 0.13, 0.13], [0.21, 0.05, 0.05]], M(0xf6ecd9, { emissive: 0xffdf9e, emissiveIntensity: 0.5 }), -18.8, 1.72, 11.1, g);
  });

  // ---------- the library corner ----------
  const cz = (LIBRARY.z0 + LIBRARY.z1) / 2;
  zone((g) => {
    const len = LIBRARY.z1 - LIBRARY.z0, x = x1 - 0.2, bays = 5, bay = len / bays;
    const colours = [0xb23b3b, 0x2f5f9e, 0x2f7d58, 0xd99a3a, 0x5d4590, 0x2b2f36, 0xe7e1d3, 0x8c4a2f, 0x3f7f8c];
    box(0.02, 2.4, len, walnut, x1 - 0.02, 1.2, cz, g, 0);
    box(0.4, 0.09, len, walnut, x, 0.045, cz, g, 0.005);
    box(0.42, 0.04, len + 0.04, walnut, x, 2.4, cz, g, 0.008);
    for (let b = 0; b <= bays; b++) box(0.38, 2.36, 0.035, walnut, x, 1.2, LIBRARY.z0 + b * bay, g, 0.005);
    for (let s = 0; s < 5; s++) {
      const y = 0.11 + s * 0.46;
      box(0.37, 0.028, len, walnut, x, y, cz, g, 0.004);
      for (let b = 0; b < bays; b++) {
        const from = LIBRARY.z0 + b * bay + 0.03, to = from + bay - 0.07, full = 0.55 + R() * 0.4;
        let z = from;
        while (z < from + (to - from) * full) {
          const w = 0.022 + R() * 0.035, h = 0.24 + R() * 0.13, d = 0.19 + R() * 0.06;
          flat(box(d, h, w, M(colours[Math.floor(R() * colours.length)], { roughness: 0.75 }), x1 - 0.06 - d / 2, y + 0.014 + h / 2, z + w / 2, g, 0));
          if (R() > 0.55) flat(box(0.002, 0.012, w, M(0xe8cf8e), x1 - 0.061 - d, y + h * 0.78, z + w / 2, g, 0));
          z += w + 0.002;
        }
        // What fills the rest of a shelf: a vase, a box, a globe or a stack of books.
        const free = to - z, mid = z + free / 2, kind = (s * 3 + b) % 4;
        if (free < 0.34) continue;
        if (kind === 0) shape([[0, 0.05, 0.05], [0.08, 0.08, 0.08], [0.16, 0.035, 0.035], [0.2, 0.045, 0.045]], M(0xd9cbb4, { roughness: 0.4 }), x - 0.05, y + 0.014, mid, g);
        else if (kind === 1) box(0.24, 0.17, 0.26, M(0xb79a72, { roughness: 1 }), x - 0.02, y + 0.1, mid, g);
        else if (kind === 2) {
          ball(0.09, M(0x4f8fc0, { roughness: 0.3 }), x - 0.04, y + 0.145, mid, g);
          cyl(0.05, 0.06, 0.025, black, x - 0.04, y + 0.027, mid, g);
        } else for (let i = 0; i < 3; i++) book(g, 0.2, 0.27, colours[(i + b) % 9], x - 0.03, y + 0.032 + i * 0.036, mid, (i - 1) * 0.12);
      }
    }
    const teal = M(0x457a83, { roughness: 0.95 });
    for (const [ax, az] of LIBRARY.armchairs) armchair(g, ax, az, -Math.PI / 2, teal);
    cyl(0.25, 0.25, 0.028, walnut, 16.8, 0.55, 8.2, g, 30);
    cyl(0.018, 0.018, 0.53, black, 16.8, 0.28, 8.2, g, 10);
    cyl(0.16, 0.17, 0.02, black, 16.8, 0.03, 8.2, g, 28);
    book(g, 0.17, 0.24, 0x2f7d58, 16.75, 0.584, 8.16, 0.5);
    mug(g, 16.9, 0.564, 8.32);
  });
  sign(strings.library, "#8a6a4a", 1.3, x1 - 0.03, 2.85, cz, -Math.PI / 2);

  // ---------- the printer: a floor-standing office copier facing the room ----------
  zone((g) => {
    // Its own frame: the front is +z.
    const p = kit.group(PRINTER[0], 0, PRINTER[1], -Math.PI / 2, g);
    const body = M(0xe9eaec, { roughness: 0.5 }), grey = M(0x4b515c, { roughness: 0.5 });
    box(0.72, 0.56, 0.58, body, 0, 0.33, 0, p, 0.015);
    for (const y of [0.14, 0.28, 0.42, 0.55]) {
      box(0.68, 0.118, 0.02, body, 0, y, 0.292, p, 0.008);
      box(0.2, 0.028, 0.012, grey, 0, y + 0.028, 0.302, p, 0.006);
      box(0.05, 0.03, 0.004, paper, 0.27, y, 0.303, p, 0);
    }
    box(0.72, 0.03, 0.58, grey, 0, 0.045, 0, p, 0.006);
    for (const sx of [-1, 1]) for (const sz of [-1, 1]) ball(0.03, black, sx * 0.3, 0.03, sz * 0.22, p);
    // The output bay with printed pages, under the scanner and its document feeder.
    box(0.72, 0.2, 0.2, body, 0, 0.71, -0.19, p, 0.01);
    box(0.16, 0.2, 0.58, body, 0.28, 0.71, 0, p, 0.01);
    box(0.54, 0.012, 0.42, grey, -0.08, 0.622, 0.09, p, 0.004);
    for (let i = 0; i < 6; i++) box(0.297, 0.002, 0.21, paper, -0.1 + (R() - 0.5) * 0.02, 0.631 + i * 0.0025, 0.13 + (R() - 0.5) * 0.02, p, 0);
    for (let i = 0; i < 5; i++) box(0.2 - (i % 2) * 0.05, 0.001, 0.008, M(0x8a93a3), -0.1, 0.6465, 0.07 + i * 0.026, p, 0);
    box(0.74, 0.11, 0.6, body, 0, 0.865, 0, p, 0.015);
    box(0.7, 0.012, 0.52, grey, 0, 0.926, -0.02, p, 0.004);
    box(0.7, 0.1, 0.5, body, 0, 0.982, -0.03, p, 0.025);
    box(0.34, 0.012, 0.3, grey, -0.12, 1.085, -0.06, p, 0.005).rotation.z = 0.22;
    box(0.297, 0.006, 0.21, paper, -0.12, 1.096, -0.06, p, 0).rotation.z = 0.22;
    // The tilted control panel: touch screen, keypad and start button.
    const c = kit.group(0.2, 0.955, 0.36, 0, p);
    c.rotation.x = 0.55;
    box(0.3, 0.05, 0.12, body, 0, -0.03, -0.03, c, 0.01);
    box(0.36, 0.024, 0.16, grey, 0, 0, 0, c, 0.008);
    flat(box(0.17, 0.004, 0.11, M(0x9cc4f0, { emissive: 0x4f8ed8, emissiveIntensity: 0.8 }), -0.07, 0.013, 0, c, 0));
    for (let i = 0; i < 12; i++) box(0.014, 0.006, 0.014, white, 0.05 + (i % 3) * 0.02, 0.014, -0.04 + Math.floor(i / 3) * 0.02, c, 0.002);
    flat(cyl(0.013, 0.013, 0.008, M(0x3ddc84, { emissive: 0x2fbf6e, emissiveIntensity: 0.9 }), 0.14, 0.014, 0.03, c, 16));
    // Reams of paper and the recycling bin beside it.
    for (let i = 0; i < 3; i++) box(0.22, 0.055, 0.31, i % 2 ? M(0x3f74b8) : paper, -0.62, 0.03 + i * 0.056, -0.08, p, 0.004).rotation.y = (i - 1) * 0.08;
    shape([[0, 0.13, 0.11], [0.02, 0.135, 0.115], [0.42, 0.165, 0.14], [0.43, 0.15, 0.125]], M(0x3f7fb8, { roughness: 0.6 }), 0.62, 0.005, -0.05, p, 28, 4);
  });

  // ---------- plants ----------
  /// A leaf: a blade `w` wide and `l` long from its base, bent down by `droop` and folded along
  /// its rib.
  function blade(w, l, droop) {
    const g = new THREE.PlaneGeometry(1, 1, 4, 8), p = g.attributes.position;
    for (let i = 0; i < p.count; i++) {
      const u = p.getX(i) * 2, t = p.getY(i) + 0.5, half = (w / 2) * Math.sin(Math.PI * Math.pow(t, 0.75)) + 0.002;
      p.setXYZ(i, u * half, t * l - droop * t * t * 0.4, droop * t * t - Math.abs(u) * half * 0.35);
    }
    g.computeVertexNormals();
    return g;
  }
  /// A blade at (x, y, z), turned to `a` and tipped out by `lean`.
  const sprout = (g, geo, color, x, y, z, a, lean) => add(geo, M(color, { roughness: 0.55, side: THREE.DoubleSide }), x, y, z, g).rotation.set(lean, a, 0, "YXZ");
  function pot(g, x, z, c) {
    shape([[0, 0.2, 0.2], [0.02, 0.215, 0.215], [0.4, 0.28, 0.28], [0.44, 0.285, 0.285], [0.445, 0.25, 0.25]], M(c, { roughness: 0.6 }), x, 0, z, g, 30);
    cyl(0.25, 0.25, 0.01, M(0x3b2a1e, { roughness: 1 }), x, 0.445, z, g, 24);
  }
  const kinds = [
    // A fiddle-leaf fig: a trunk under a crown of broad leaves.
    (g, x, z) => {
      pot(g, x, z, 0xe9e5dc);
      tube([[x, 0.44, z], [x + 0.03, 0.9, z - 0.02], [x - 0.02, 1.35, z + 0.02], [x + 0.02, 1.8, z]], 0.024, M(0x7a5a3c, { roughness: 1 }), g);
      for (let i = 0; i < 46; i++) {
        const a = i * 2.4, r = (0.03 + (i % 5) * 0.055) * (1.15 - i / 60);
        sprout(g, blade(0.19 + R() * 0.05, 0.3 + R() * 0.08, 0.1), [0x3a8a48, 0x2f7a40, 0x4a9a52][i % 3], x + Math.sin(a) * r, 0.95 + i / 46, z + Math.cos(a) * r, a, 0.75 + R() * 0.45);
      }
    },
    // A monstera: arching stems, each with one large leaf.
    (g, x, z) => {
      pot(g, x, z, 0x3d434e);
      for (let i = 0; i < 15; i++) {
        const a = i * 2.4, out = 0.18 + (i % 3) * 0.14, y = 0.72 + (i % 5) * 0.13, s = Math.sin(a), c = Math.cos(a);
        tube([[x + s * 0.04, 0.44, z + c * 0.04], [x + s * out * 0.5, y * 0.85, z + c * out * 0.5], [x + s * out, y, z + c * out]], 0.008, M(0x4f8a4a), g);
        sprout(g, blade(0.34, 0.42, 0.16), [0x2b7f47, 0x35905a, 0x246e3d][i % 3], x + s * out, y, z + c * out, a, 1.05 + R() * 0.3);
      }
    },
    // A snake plant: upright blades.
    (g, x, z) => {
      pot(g, x, z, 0xc79a6b);
      for (let i = 0; i < 16; i++) {
        const a = i * 2.4, r = 0.03 + (i % 4) * 0.045;
        sprout(g, blade(0.085, 0.6 + R() * 0.5, 0.05), i % 3 ? 0x3c7a4a : 0x86a84e, x + Math.sin(a) * r, 0.43, z + Math.cos(a) * r, a, 0.06 + r);
      }
    },
  ];
  PLANTS.forEach(([x, z], i) => zone((g) => kinds[i % kinds.length](g, x, z)));

  // ---------- wall art, the logo and the clock ----------
  const painting = (kind, x, y, z, w, h, ry) => {
    const g = kit.group(x, y, z, ry);
    flat(box(w + 0.14, h + 0.14, 0.035, oak, 0, 0, 0, g, 0.008));
    plane(w + 0.08, h + 0.08, paper, 0, 0, 0.0185, 0, g);
    plane(w - 0.08, h - 0.08, M(0xffffff, { map: art.paintingTexture(THREE, kind, R), roughness: 0.8 }), 0, 0, 0.022, 0, g);
  };
  painting(0, x0 + 0.03, 1.9, 9.2, 1.8, 1.2, Math.PI / 2);
  painting(3, x0 + 0.03, 1.9, -1.8, 1.4, 1.0, Math.PI / 2);
  painting(1, x1 - 0.03, 1.9, -1.9, 1.4, 1.0, -Math.PI / 2);
  painting(4, 4.9, 2.1, z0 + 0.03, 0.9, 1.1, 0);
  plane(2.33, 0.8, new THREE.MeshBasicMaterial({ map: art.logoTexture(THREE), transparent: true, toneMapped: false }), x1 - 0.03, 2.2, 2, -Math.PI / 2);
  // A wall clock by the kitchen showing the viewer's local time.
  const clock = kit.group(-7.6, 2.55, z0 + 0.03);
  cyl(0.32, 0.32, 0.035, white, 0, 0, 0, clock, 48).rotation.x = Math.PI / 2;
  add(new THREE.TorusGeometry(0.32, 0.022, 12, 48), frame, 0, 0, 0.015, clock);
  for (let i = 0; i < 12; i++) {
    const a = (i / 12) * Math.PI * 2;
    box(i % 3 ? 0.008 : 0.016, i % 3 ? 0.03 : 0.05, 0.004, black, Math.sin(a) * 0.26, Math.cos(a) * 0.26, 0.019, clock, 0).rotation.z = -a;
  }
  bake(THREE, clock);
  const hand = (len, w) => {
    const pivot = kit.group(0, 0, 0.026, 0, clock);
    flat(box(w, len, 0.006, black, 0, len / 2 - 0.02, 0, pivot, 0));
    return pivot;
  };
  const hourHand = hand(0.17, 0.022), minuteHand = hand(0.25, 0.014);
  function setTime(h) {
    const hh = ((h % 12) + 12) % 12, mm = (h % 1) * 60;
    hourHand.rotation.z = -(hh / 12) * Math.PI * 2;
    minuteHand.rotation.z = -(mm / 60) * Math.PI * 2;
  }

  return { handles: { hands: [hourHand, minuteHand], board, setTime } };
}
