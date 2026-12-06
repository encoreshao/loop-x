// The office's fixed world: the LoopX tower, whose floors 99 (lounge), 100 (studio) and 101
// (engineering) are cut away at the front so all three can be seen, its lobby on the street,
// the glass lift up the east side, the roof, and the street (the Huangpu riverfront is river.js). Each floor is the same
// room shell; the furniture, plants, art and the AI centre rack go on their floors. The desks,
// their chairs and screens are built by layout.js, the wings by annex.js. Every coordinate is in
// metres with the back wall at z = ROOM.Z0 and the windows looking north (towards -z); a floor's
// furniture is laid out at y = 0 inside its floor group, which sits at floorY(floor).

const V = new URL(import.meta.url).search;
const [art, shops, town, annex, river] = await Promise.all([import("./art.js" + V), import("./shops.js" + V), import("./town.js" + V), import("./annex.js" + V), import("./river.js" + V)]);
const { TOWER, LIFT, floorY } = annex;

export const ROOM = { W: 48, Z0: -10.5, Z1: 12.5 };
const D = ROOM.Z1 - ROOM.Z0, ZC = (ROOM.Z0 + ROOM.Z1) / 2;

/// The blue office carpet the round desk stands on (x0..x1, z0..z1).
export const CARPET = { x0: -14.5, x1: -1.5, z0: ZC - 11, z1: ZC + 11 };
/// The AI centre rack (against the back wall) and the point its beams start from.
export const AI_CENTRE = { x: 0, z: -9.1 };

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

/// The scene's lights: sky/ground fill, the sun (casts shadows), a warm lounge
/// lamp and six ceiling lights, two a floor, that come on at night.
export function buildLights(scene, THREE) {
  const hemi = new THREE.HemisphereLight(0xdfe8ff, 0x6b5a45, 0.8);
  scene.add(hemi);
  const sun = new THREE.DirectionalLight(0xfff1dd, 1.0);
  // Aimed at the LoopX floors, so their shadows are the sharp ones.
  const aim = floorY(100) + 3;
  sun.position.set(8, aim + 26, 16);
  sun.target.position.set(0, aim, 0);
  scene.add(sun.target);
  sun.castShadow = true;
  sun.shadow.mapSize.set(3072, 3072);
  Object.assign(sun.shadow.camera, { left: -32, right: 32, top: 26, bottom: -26, near: 1, far: 80 });
  scene.add(sun);
  const warm = new THREE.PointLight(0xffc27a, 40, 18);
  warm.position.set(9, floorY(99) + 4.5, 3);
  scene.add(warm);
  // Two ceiling lights a floor: over the round desk and the standing desks, the studio, the lounge.
  const tableLights = [[101, -8, 1], [101, 12, 4], [100, 8, 0], [100, -12, -2], [99, 10, 3], [99, -11, 0]].map(([f, x, z]) => {
    const l = new THREE.PointLight(0xffe2b0, 0, 18);
    l.position.set(x, floorY(f) + 5.5, z);
    scene.add(l);
    return l;
  });
  return { hemi, sun, warm, tableLights };
}

/// Builds the world into `scene`. `opts.strings` is the translated client string
/// table (for the shop signs); `opts.reducedMotion` leaves clouds, cars, birds,
/// walkers and the rack LEDs still.
export function buildWorld(scene, THREE, opts = {}) {
  const still = !!opts.reducedMotion;
  const strings = opts.strings || {};
  const R = rng(opts.seed || 7);
  const { W, Z0 } = ROOM;

  const M = (c, o = {}) => new THREE.MeshStandardMaterial({ color: c, roughness: 0.7, metalness: 0.05, ...o });
  let here = scene;
  const bm = (c) => new THREE.MeshBasicMaterial({ color: c });
  function box(w, h, d, mat, x = 0, y = 0, z = 0, parent = here) {
    const m = new THREE.Mesh(new THREE.BoxGeometry(w, h, d), mat);
    m.position.set(x, y, z);
    m.castShadow = true;
    m.receiveShadow = true;
    parent.add(m);
    return m;
  }
  function cyl(r1, r2, h, mat, x, y, z, parent = here, seg = 16) {
    const m = new THREE.Mesh(new THREE.CylinderGeometry(r1, r2, h, seg), mat);
    m.position.set(x, y, z);
    m.castShadow = true;
    m.receiveShadow = true;
    parent.add(m);
    return m;
  }
  // Outdoor meshes: no shadows, they are far away.
  function om(geo, mat, x, y, z, parent = scene) {
    const m = new THREE.Mesh(geo, mat);
    m.position.set(x, y, z);
    parent.add(m);
    return m;
  }
  const jitter = (hex, a = 0.03, l = 0.06) => {
    const c = new THREE.Color(hex);
    c.offsetHSL((R() - 0.5) * a * 2, 0, (R() - 0.5) * l * 2);
    return c;
  };
  function sprite(tex, w, h, x, y, z) {
    const s = new THREE.Sprite(new THREE.SpriteMaterial({ map: tex, transparent: true, depthWrite: false }));
    s.scale.set(w, h, 1);
    s.position.set(x, y, z);
    s.renderOrder = 10;
    scene.add(s);
    return s;
  }

  // ---------- the three floors ----------
  // `here` is where box/cyl/blob put things by default: the floor being furnished.
  const floors = {};
  for (const f of TOWER.floors) {
    const g = new THREE.Group();
    g.position.y = floorY(f);
    scene.add(g);
    floors[f] = g;
  }
  const wallMat = M(0xe9e6df), sideMat = M(0xe3e0d8), frame = M(0xf7f5f0, { roughness: 0.5 });
  const glass = new THREE.MeshStandardMaterial({ color: 0xcfe9ff, transparent: true, opacity: 0.14, roughness: 0.05, metalness: 0.1, depthWrite: false });
  const slabMat = M(0x9a7a56, { roughness: 0.55 }), fascia = M(0xdfe3e8, { roughness: 0.4, metalness: 0.2 });
  const WIN_W = 2.8, WIN_Y0 = 2.5, WIN_Y1 = 5.5, WINX = [-20.5, -16.5, -12, -8, -4, 6.5, 10, 13.5, 17.5, 21.5];
  /// One floor's shell into `here`: the slab, the back wall with real window openings (the outdoors
  /// shows through them), the side walls, a glass rail along the
  /// open front and the floor's number and department on the slab's front edge.
  function shell(label) {
    box(W, 0.6, D, slabMat, 0, -0.3, ZC);
    box(W + 0.6, 0.6, 0.08, fascia, 0, -0.3, ROOM.Z1 + 0.04).castShadow = false;
    let cur = -W / 2;
    WINX.forEach((wx) => {
      const a = wx - WIN_W / 2;
      box(a - cur, 7, 0.3, wallMat, (cur + a) / 2, 3.5, Z0 - 0.15);
      box(WIN_W, WIN_Y0, 0.3, wallMat, wx, WIN_Y0 / 2, Z0 - 0.15);
      box(WIN_W, 7 - WIN_Y1, 0.3, wallMat, wx, (WIN_Y1 + 7) / 2, Z0 - 0.15);
      const h = WIN_Y1 - WIN_Y0, cy = (WIN_Y0 + WIN_Y1) / 2, zf = Z0 + 0.02;
      box(WIN_W + 0.2, 0.12, 0.12, frame, wx, WIN_Y1, zf);
      box(WIN_W + 0.2, 0.12, 0.12, frame, wx, WIN_Y0, zf);
      box(0.12, h, 0.12, frame, wx - WIN_W / 2, cy, zf);
      box(0.12, h, 0.12, frame, wx + WIN_W / 2, cy, zf);
      box(0.07, h, 0.07, frame, wx, cy, zf);
      box(WIN_W, 0.07, 0.07, frame, wx, cy + 0.2, zf);
      const g = new THREE.Mesh(new THREE.PlaneGeometry(WIN_W, h), glass);
      g.position.set(wx, cy, Z0 - 0.15);
      here.add(g);
      box(WIN_W + 0.4, 0.07, 0.4, frame, wx, WIN_Y0 - 0.02, Z0 + 0.18); // sill
      cur = wx + WIN_W / 2;
    });
    box(W / 2 - cur, 7, 0.3, wallMat, (cur + W / 2) / 2, 3.5, Z0 - 0.15);
    for (const sx of [-1, 1]) box(0.3, 7, D, sideMat, sx * (W / 2 + 0.15), 3.5, ZC);
    box(W, 0.25, 0.1, M(0x6e5a42), 0, 0.12, Z0 + 0.05);
    const rail = new THREE.Mesh(new THREE.PlaneGeometry(W, 1.1), glass);
    rail.position.set(0, 0.55, ROOM.Z1 - 0.05);
    here.add(rail);
    box(W, 0.06, 0.08, frame, 0, 1.1, ROOM.Z1 - 0.05).castShadow = false;
    const plate = new THREE.Mesh(
      new THREE.PlaneGeometry(9, 0.56),
      new THREE.MeshBasicMaterial({ map: art.signTexture(THREE, label, { width: 1152, height: 72, background: "#1d2230", color: "#ffffff", size: 46 }), toneMapped: false })
    );
    plate.position.set(-W / 2 + 5, -0.3, ROOM.Z1 + 0.09);
    here.add(plate);
  }
  const department = { 99: strings.floor_99, 100: strings.floor_100, 101: strings.floor_101 };
  for (const f of TOWER.floors) {
    here = floors[f];
    shell(`${f}  ·  ${department[f] || ""}`);
  }
  // Engineering's carpet under the round desk, the lounge's round rug.
  here = floors[101];
  box(CARPET.x1 - CARPET.x0, 0.02, CARPET.z1 - CARPET.z0, M(0x39465c, { roughness: 1 }), (CARPET.x0 + CARPET.x1) / 2, 0.01, ZC).castShadow = false;
  here = floors[99];
  cyl(6.2, 6.2, 0.03, M(0x8c4a3c, { roughness: 1 }), 9.5, 0.02, 3, here, 48).castShadow = false;
  cyl(4.9, 4.9, 0.035, M(0xd9c7a0, { roughness: 1 }), 9.5, 0.025, 3, here, 48).castShadow = false;

  // ---------- indoor plants, several kinds ----------
  const leafM = (c) => M(c, { roughness: 0.8 });
  function blob(x, y, z, r, c, sx = 1, sy = 1, sz = 1, parent = here) {
    const m = new THREE.Mesh(new THREE.SphereGeometry(r, 12, 9), leafM(c));
    m.position.set(x, y, z);
    m.scale.set(sx, sy, sz);
    m.castShadow = true;
    parent.add(m);
    return m;
  }
  const pot = (x, z, s, c = 0xb5651d) => cyl(0.4 * s, 0.32 * s, 0.65 * s, M(c), x, 0.325 * s, z);
  function ficus(x, z, s = 1) {
    pot(x, z, s);
    for (let i = 0; i < 5; i++) blob(x + (R() - 0.5) * 0.5 * s, (1.1 + i * 0.2) * s, z + (R() - 0.5) * 0.5 * s, (0.45 + R() * 0.2) * s, [0x2f8f4e, 0x3d9f55, 0x2a7d45][i % 3]);
  }
  function palm(x, z, s = 1) {
    pot(x, z, s, 0x8a8f98);
    cyl(0.09 * s, 0.15 * s, 2.2 * s, M(0x7a5a3a), x, 1.7 * s, z);
    for (let i = 0; i < 9; i++) {
      const a = (i / 9) * Math.PI * 2;
      const l = blob(x + Math.cos(a) * 0.95 * s, 2.75 * s, z + Math.sin(a) * 0.95 * s, 1, i % 2 ? 0x2f9b52 : 0x44b266, 1.1 * s, 0.05 * s, 0.26 * s);
      l.rotation.order = "YZX";
      l.rotation.y = -a;
      l.rotation.z = -0.45;
    }
  }
  function snake(x, z, s = 1) {
    pot(x, z, s, 0x3a3f4a);
    for (let i = 0; i < 9; i++) {
      const h = (0.9 + R() * 0.8) * s;
      const l = box(0.17 * s, h, 0.05 * s, leafM(i % 3 ? 0x2c6e3f : 0x5c9a3a), x + (R() - 0.5) * 0.5 * s, 0.55 * s + h / 2, z + (R() - 0.5) * 0.4 * s);
      l.rotation.y = R() * Math.PI;
      l.rotation.z = (R() - 0.5) * 0.3;
    }
  }
  function fiddle(x, z, s = 1) {
    pot(x, z, s, 0xd9cfc0);
    cyl(0.05 * s, 0.08 * s, 2.2 * s, M(0x6b4a2b), x, 1.7 * s, z);
    for (let i = 0; i < 11; i++) {
      const a = i * 2.4, y = (1.2 + i * 0.17) * s;
      const l = blob(x + Math.cos(a) * 0.4 * s, y, z + Math.sin(a) * 0.4 * s, 0.5 * s, 0x2f7d3a, 0.9, 0.12, 0.65);
      l.rotation.y = -a;
      l.rotation.z = 0.4;
    }
  }
  function monstera(x, z, s = 1) {
    pot(x, z, s, 0x6a4a30);
    for (let i = 0; i < 10; i++) {
      const a = (i / 10) * Math.PI * 2, y = (0.9 + (i % 3) * 0.28) * s;
      const l = blob(x + Math.cos(a) * 0.6 * s, y, z + Math.sin(a) * 0.6 * s, 0.55 * s, [0x1f7a45, 0x2f9a55][i % 2], 1, 0.07, 0.8);
      l.rotation.order = "YZX";
      l.rotation.y = -a;
      l.rotation.z = 0.5;
    }
  }
  function flowering(x, z, s = 1) {
    pot(x, z, s, 0xc0c4cc);
    for (let i = 0; i < 4; i++) blob(x + (R() - 0.5) * 0.6 * s, (1 + i * 0.12) * s, z + (R() - 0.5) * 0.6 * s, 0.5 * s, 0x3f9a4a);
    for (let i = 0; i < 18; i++) {
      const a = R() * 6.28, r = R() * 0.7 * s;
      blob(x + Math.cos(a) * r, (1.2 + R() * 0.5) * s, z + Math.sin(a) * r, 0.09 * s, [0xf4a6c3, 0xffffff, 0xffd24a][i % 3]);
    }
  }
  here = floors[99];
  ficus(-1.2, 11.7, 0.9);
  ficus(14, 11.7);
  fiddle(14.3, -8.3, 1);
  flowering(14.3, 0, 0.9);
  palm(-22.5, 11.5, 1);
  monstera(-22.5, -9.5, 1);
  here = floors[100];
  monstera(-14, 11.7, 1);
  snake(2.4, 11.7, 0.9);
  ficus(22.5, 11.5);
  here = floors[101];
  palm(-14, -9.7, 1.1);
  snake(-2.8, -9.7, 1);
  palm(-15, 7.5, 0.8);
  ficus(14, 11.7);
  const steel = M(0x4a4f5a), dark = M(0x23262d);
  const screenTex = (draw, w = 512, h = 256) => {
    const c = document.createElement("canvas");
    c.width = w;
    c.height = h;
    draw(c.getContext("2d"), w, h);
    const t = new THREE.CanvasTexture(c);
    t.colorSpace = THREE.SRGBColorSpace;
    return t;
  };
  const glowPlane = (tex, w, h, x, y, z, rotY = 0) => {
    const p = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ map: tex, toneMapped: false }));
    p.position.set(x, y, z);
    p.rotation.y = rotY;
    here.add(p);
    return p;
  };

  // ---------- floor 101, engineering: standing desks and a whiteboard ----------
  for (const x of [10, 15]) {
    box(2.2, 0.06, 0.9, M(0xe8e4dc, { roughness: 0.45 }), x, 1.1, 6);
    box(0.1, 1.08, 0.1, steel, x - 0.9, 0.54, 6);
    box(0.1, 1.08, 0.1, steel, x + 0.9, 0.54, 6);
    box(1.0, 0.6, 0.05, dark, x, 1.65, 5.7);
    glowPlane(screenTex((g, w, h) => {
      g.fillStyle = "#0d1420";
      g.fillRect(0, 0, w, h);
      for (let i = 0; i < 14; i++) {
        g.fillStyle = ["#3ddc84", "#7aa2ff", "#ffd24a", "#c9d1d9"][i % 4];
        g.fillRect(24 + (i % 3) * 20, 16 + i * 16, 80 + ((i * 53) % 300), 8);
      }
    }), 0.92, 0.52, x, 1.65, 5.73).rotation.y = Math.PI;
  }
  box(2.6, 1.5, 0.06, M(0xf4f4f4), 12, 1.9, -4);
  box(2.7, 0.06, 0.12, steel, 12, 1.12, -4);
  for (const lx of [-1.2, 1.2]) box(0.06, 1.1, 0.06, steel, 12 + lx, 0.55, -4);
  [[11.2, 2.3, 0xffd24a], [11.8, 2.1, 0xff8dba], [12.6, 2.35, 0x7ac4ff], [13, 1.7, 0x9be27a]].forEach(([x, y, c]) => box(0.26, 0.26, 0.02, M(c), x, y, -3.95).castShadow = false);

  // ---------- floor 100, the studio: a green-screen set, the chat wall, a podcast corner ----------
  here = floors[100];
  box(10, 5.2, 0.1, M(0x2fbf4a, { roughness: 0.9 }), 8, 2.6, Z0 + 0.25);
  box(10, 0.02, 3.6, M(0x2fbf4a, { roughness: 0.9 }), 8, 0.012, Z0 + 2.1).castShadow = false;
  // Camera on a tripod facing the set, two softboxes and a ring light.
  for (const a of [0, 2.1, 4.2]) {
    const leg = box(0.04, 1.5, 0.04, steel, 8 + Math.sin(a) * 0.3, 0.72, -3.4 + Math.cos(a) * 0.3);
    leg.rotation.set(Math.cos(a) * 0.2, 0, -Math.sin(a) * 0.2);
  }
  box(0.4, 0.3, 0.6, dark, 8, 1.6, -3.4);
  cyl(0.11, 0.11, 0.3, M(0x111111, { metalness: 0.5, roughness: 0.2 }), 8, 1.6, -3.85).rotation.x = Math.PI / 2;
  const softbox = new THREE.MeshStandardMaterial({ color: 0xffffff, emissive: 0xfff4e0, emissiveIntensity: 0.8 });
  for (const x of [4, 12]) {
    cyl(0.03, 0.03, 2.2, steel, x, 1.1, -5);
    const b = box(1.0, 0.8, 0.5, softbox, x, 2.4, -5);
    b.rotation.y = x < 8 ? -0.6 : 0.6;
  }
  const ring = new THREE.Mesh(new THREE.TorusGeometry(0.4, 0.05, 8, 32), softbox);
  ring.position.set(8, 1.6, -3.2);
  here.add(ring);
  // The chat wall over the chat desk: speech bubbles on a big screen.
  box(4.4, 2.6, 0.1, dark, -6, 3.8, Z0 + 0.12);
  glowPlane(screenTex((g, w, h) => {
    g.fillStyle = "#10141c";
    g.fillRect(0, 0, w, h);
    const bubble = (x, y, bw, col) => {
      g.fillStyle = col;
      g.beginPath();
      g.roundRect(x, y, bw, 40, 18);
      g.fill();
    };
    [[30, 24, 220, "#3a8bff"], [250, 76, 230, "#e8ecf2"], [30, 128, 180, "#3a8bff"], [210, 180, 270, "#e8ecf2"]].forEach((b) => bubble(...b));
  }), 4.2, 2.4, -6, 3.8, Z0 + 0.18);
  // Podcast corner: a round table, two mics on arms, acoustic panels on the wall, and a sofa.
  cyl(0.9, 0.9, 0.06, M(0x5b3f2a), 19, 0.78, -4);
  cyl(0.08, 0.08, 0.78, steel, 19, 0.39, -4);
  for (const dx of [-0.45, 0.45]) {
    cyl(0.02, 0.02, 0.45, steel, 19 + dx, 1.03, -4);
    cyl(0.07, 0.07, 0.18, dark, 19 + dx, 1.32, -4);
  }
  const foam = [M(0x3a3f6a, { roughness: 1 }), M(0x6a3a4f, { roughness: 1 })];
  for (let i = 0; i < 6; i++) box(0.08, 0.9, 0.9, foam[i % 2], W / 2 - 0.05, 1.4 + (i % 2) * 0.95, -8.5 + Math.floor(i / 2) * 1.6);
  const sofa3 = M(0x5a4a8f, { roughness: 0.9 });
  box(1.0, 0.5, 3.4, sofa3, 20.6, 0.25, 8);
  box(0.25, 0.9, 3.4, sofa3, 21.2, 0.7, 8);
  box(1.6, 0.08, 1.0, M(0x4a3a2a), 18.6, 0.45, 8);

  // ---------- floor 99, the lounge: café tables in the west half, an aquarium on the back wall ----------
  here = floors[99];
  const tableTop = M(0xe8dcc8), stool = [M(0xd1604b), M(0x4b79c4), M(0xd1a84b)];
  [[-17, -4], [-11, -4], [-17, 4], [-11, 4], [-5, 4]].forEach(([x, z], i) => {
    cyl(0.75, 0.75, 0.05, tableTop, x, 0.76, z);
    cyl(0.06, 0.06, 0.76, steel, x, 0.38, z, here, 8);
    for (let k = 0; k < 3; k++) {
      const a = k * 2.1 + i;
      cyl(0.25, 0.25, 0.08, stool[(i + k) % 3], x + Math.cos(a) * 1.05, 0.48, z + Math.sin(a) * 1.05, here, 12);
      cyl(0.04, 0.04, 0.45, steel, x + Math.cos(a) * 1.05, 0.22, z + Math.sin(a) * 1.05, here, 6);
    }
  });
  box(5.2, 2.2, 0.9, dark, -2.4, 1.1 + 0.4, Z0 + 0.6);
  box(5.4, 0.4, 1.0, M(0x5b3f2a), -2.4, 0.2, Z0 + 0.6);
  const tank = glowPlane(screenTex((g, w, h) => {
    const grad = g.createLinearGradient(0, 0, 0, h);
    grad.addColorStop(0, "#5fc8ff");
    grad.addColorStop(1, "#0b4f7a");
    g.fillStyle = grad;
    g.fillRect(0, 0, w, h);
    g.fillStyle = "#2f8f4e";
    for (let i = 0; i < 9; i++) g.fillRect(20 + i * 55, h - 40 - (i % 3) * 30, 10, 60 + (i % 3) * 30);
    [["#ff8a3d", 90, 80], ["#ffd24a", 300, 120], ["#ff4d8d", 410, 60], ["#7aa2ff", 200, 170]].forEach(([c, x, y]) => {
      g.fillStyle = c;
      g.beginPath();
      g.ellipse(x, y, 22, 12, 0, 0, 7);
      g.moveTo(x + 18, y);
      g.lineTo(x + 36, y - 12);
      g.lineTo(x + 36, y + 12);
      g.fill();
    });
  }), 5.0, 2.0, -2.4, 1.5, Z0 + 1.06);
  tank.material.transparent = false;

  // ---------- floor 99, lounge furniture ----------
  // Coffee bar on the back wall.
  box(7, 1, 0.9, M(0x6a4a30), 9, 0.5, -9.8);
  box(7.2, 0.08, 1.0, M(0xe8e4dc), 9, 1.04, -9.8);
  box(0.7, 0.7, 0.6, M(0x2b2e36), 7.6, 1.43, -9.9); // machine
  box(0.5, 0.14, 0.4, M(0xb3261e), 7.6, 1.85, -9.9);
  cyl(0.2, 0.2, 0.45, M(0xcfd3da, { metalness: 0.6, roughness: 0.3 }), 9.4, 1.3, -9.8); // kettle
  for (let i = 0; i < 4; i++) cyl(0.09, 0.08, 0.17, M(0xffffff), 10.4 + i * 0.28, 1.18, -9.7);
  box(1.6, 2.4, 0.5, M(0x5b3f2a), 3.4, 1.2, -10.1); // bookshelf
  for (let i = 0; i < 8; i++) box(0.14, 0.45, 0.3, M([0xc44b4b, 0x4b79c4, 0xd1a84b, 0x4bc48a][i % 4]), 2.8 + i * 0.17, 1.95 - (i % 2) * 0.8, -9.95);
  cyl(0.35, 0.35, 1.1, M(0xdfe9f5, { roughness: 0.2 }), 13, 0.55, -9.6); // water cooler
  cyl(0.3, 0.3, 0.5, M(0x7fc4ff, { roughness: 0.1, transparent: true, opacity: 0.7 }), 13, 1.35, -9.6);
  // High round table.
  cyl(0.65, 0.65, 0.06, M(0xe8e4dc), 8, 1.1, -3);
  cyl(0.07, 0.07, 1.1, M(0x333333), 8, 0.55, -3);
  cyl(0.4, 0.4, 0.05, M(0x333333), 8, 0.03, -3);
  // Sofas, armchair, coffee table.
  const sofaMat = M(0x3f6f8f, { roughness: 0.9 }), sofa2 = M(0x8f5a3f, { roughness: 0.9 }), chairMat = M(0x6a8f3d, { roughness: 0.9 });
  box(1.0, 0.5, 3.4, sofaMat, 13.2, 0.25, 4.0);
  box(0.25, 0.9, 3.4, sofaMat, 13.85, 0.7, 4.0);
  box(1.0, 0.3, 0.25, sofaMat, 13.2, 0.65, 2.35);
  box(1.0, 0.3, 0.25, sofaMat, 13.2, 0.65, 5.65);
  box(3.4, 0.5, 1.0, sofa2, 10.8, 0.25, 7.9);
  box(3.4, 0.9, 0.25, sofa2, 10.8, 0.7, 8.55);
  box(0.25, 0.3, 1.0, sofa2, 9.1, 0.65, 7.9);
  box(0.25, 0.3, 1.0, sofa2, 12.5, 0.65, 7.9);
  box(1.0, 0.5, 1.0, chairMat, 8.2, 0.25, 4.0);
  box(0.25, 0.9, 1.0, chairMat, 7.75, 0.7, 4.0);
  const wood = M(0x4a3a2a);
  box(1.6, 0.08, 1.1, wood, 10.8, 0.45, 4.0);
  for (const [lx, lz] of [[10.2, 3.6], [11.4, 3.6], [10.2, 4.4], [11.4, 4.4]]) box(0.08, 0.4, 0.08, wood, lx, 0.2, lz);
  cyl(0.07, 0.07, 0.12, M(0xffffff), 10.5, 0.55, 4.1);
  cyl(0.07, 0.07, 0.12, M(0xffffff), 11.1, 0.55, 3.9);
  // Floor lamp; its shade glows brighter at night.
  cyl(0.03, 0.03, 2.4, M(0x333333), 14, 1.2, 0.8);
  const lampShade = cyl(0.45, 0.3, 0.5, M(0xfff0c8, { emissive: 0xffd88a, emissiveIntensity: 0.8 }), 14, 2.5, 0.8).material;

  // The wings: the meeting nook (100), the workstations (101), ping-pong, library and pantry (99).
  annex.buildAnnex(floors, THREE, { M, R });

  here = scene;
  // ---------- floor 101: the LoopX logo on the back wall, right of centre ----------
  {
    const p = new THREE.Mesh(
      new THREE.PlaneGeometry(7, 2.4),
      new THREE.MeshBasicMaterial({ map: art.logoTexture(THREE), transparent: true, depthWrite: false, toneMapped: false })
    );
    p.position.set(1.4, 4.2, Z0 + 0.11);
    floors[101].add(p);
  }

  // ---------- AI centre: three racks of blinking LEDs, no label ----------
  const aiLeds = [];
  const aiCore = new THREE.Group();
  aiCore.position.set(AI_CENTRE.x, 0, AI_CENTRE.z);
  floors[101].add(aiCore);
  const aiLight = new THREE.PointLight(0x5c8cff, 14, 10);
  aiLight.position.set(0, 2.8, 0.6);
  aiCore.add(aiLight);
  const aiTop = new THREE.Vector3(AI_CENTRE.x, floorY(101) + 2.6, AI_CENTRE.z + 0.5);
  {
    const body = M(0x1d2230, { roughness: 0.4, metalness: 0.5 });
    const door = new THREE.MeshStandardMaterial({ color: 0x0b0e16, roughness: 0.2, metalness: 0.6 });
    [-1.15, 0, 1.15].forEach((rx) => {
      box(1.0, 2.5, 0.9, body, rx, 1.25, 0, aiCore);
      box(0.9, 2.3, 0.02, door, rx, 1.25, 0.46, aiCore);
      for (let r = 0; r < 12; r++) {
        for (let c = 0; c < 3; c++) {
          const mat = new THREE.MeshStandardMaterial({ color: 0x111111, emissive: [0x3a8bff, 0x7a5cff, 0x3ddc84][(r + c) % 3], emissiveIntensity: 0.6 });
          box(0.2, 0.1, 0.02, mat, rx - 0.28 + c * 0.28, 0.3 + r * 0.18, 0.48, aiCore).castShadow = false;
          aiLeds.push({ mat, p: R() * 10, s: 1 + R() * 3 });
        }
      }
    });
  }

  // ---------- paintings in the studio, graffiti on the lobby's outer side walls ----------
  const frameColours = [0x2b2b2b, 0xf2f2f2, 0xb8914a, 0x6a4a30];
  for (const [kind, x, y, z, w, h, rotY] of art.paintingPlacements(Z0)) {
    const g = new THREE.Group();
    g.position.set(x, y, z);
    g.rotation.y = rotY;
    floors[100].add(g);
    box(w + 0.2, h + 0.2, 0.08, M(frameColours[Math.floor(R() * 4)], { roughness: 0.5 }), 0, 0, 0, g);
    const p = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ map: art.paintingTexture(THREE, kind, R), toneMapped: false }));
    p.position.z = 0.05;
    g.add(p);
  }
  for (const wall of art.GRAFFITI) {
    const tex = art.graffitiTexture(THREE, wall.words, wall.extras, R);
    const m = new THREE.Mesh(new THREE.PlaneGeometry(D, 7), new THREE.MeshBasicMaterial({ map: tex, transparent: true, depthWrite: false, toneMapped: false }));
    m.position.set(wall.x, 3.5, ZC);
    m.rotation.y = wall.rotY;
    scene.add(m);
  }

  // ---------- sky, sun, moon, stars (animated by daynight.js) ----------
  const skyCanvas = document.createElement("canvas");
  skyCanvas.width = 16;
  skyCanvas.height = 256;
  const skyTex = new THREE.CanvasTexture(skyCanvas);
  skyTex.colorSpace = THREE.SRGBColorSpace;
  om(new THREE.SphereGeometry(190, 32, 16), new THREE.MeshBasicMaterial({ map: skyTex, side: THREE.BackSide, depthWrite: false, fog: false }), 0, 0, 0);
  function haloTex(rgb) {
    const c = document.createElement("canvas");
    c.width = c.height = 128;
    const x = c.getContext("2d");
    const g = x.createRadialGradient(64, 64, 0, 64, 64, 64);
    g.addColorStop(0, "rgba(" + rgb + ",.9)");
    g.addColorStop(1, "rgba(" + rgb + ",0)");
    x.fillStyle = g;
    x.fillRect(0, 0, 128, 128);
    return new THREE.CanvasTexture(c);
  }
  function halo(rgb, size) {
    const s = new THREE.Sprite(new THREE.SpriteMaterial({ map: haloTex(rgb), transparent: true, depthWrite: false }));
    s.scale.set(size, size, 1);
    scene.add(s);
    return s;
  }
  const sunMesh = om(new THREE.SphereGeometry(7, 24, 16), bm(0xfff4b8), 0, 0, -150);
  const sunHalo = halo("255,244,184", 60);
  const moonMesh = om(new THREE.SphereGeometry(5, 24, 16), bm(0xe8ecff), 0, 0, -150);
  const moonHalo = halo("170,190,255", 40);
  const stars = (() => {
    const n = 700, pos = new Float32Array(n * 3);
    for (let i = 0; i < n; i++) {
      const th = R() * 6.283, ph = Math.acos(0.05 + R() * 0.95);
      pos[i * 3] = 170 * Math.sin(ph) * Math.cos(th);
      pos[i * 3 + 1] = 170 * Math.cos(ph);
      pos[i * 3 + 2] = 170 * Math.sin(ph) * Math.sin(th);
    }
    const g = new THREE.BufferGeometry();
    g.setAttribute("position", new THREE.BufferAttribute(pos, 3));
    const p = new THREE.Points(g, new THREE.PointsMaterial({ color: 0xffffff, size: 1.6, sizeAttenuation: false, transparent: true, opacity: 0, depthWrite: false }));
    scene.add(p);
    return p;
  })();

  // ---------- the ground outside ----------
  const grass = new THREE.Mesh(new THREE.PlaneGeometry(400, 400), M(0x75b455, { roughness: 1 }));
  grass.rotation.x = -Math.PI / 2;
  grass.position.y = -0.32;
  grass.receiveShadow = true;
  scene.add(grass);
  const pavement = M(0xcfcfd2);
  om(new THREE.BoxGeometry(300, 0.04, 2.6), pavement, 0, -0.3, -12.6); // sidewalk

  // Trees of six kinds.
  function tree(type, x, z, s) {
    const g = new THREE.Group();
    g.position.set(x, -0.3, z);
    g.scale.setScalar(s);
    scene.add(g);
    const th = type === "poplar" ? 3 : 2.4;
    om(new THREE.CylinderGeometry(0.16, 0.26, th, 8), M(type === "birch" ? 0xeeeae0 : 0x6b4a2b), 0, th / 2, 0, g);
    const F = (r, y, cx, cz, col, sx = 1, sy = 1, sz = 1) => {
      om(new THREE.SphereGeometry(r, 12, 9), M(jitter(col), { roughness: 0.9 }), cx, y, cz, g).scale.set(sx, sy, sz);
    };
    if (type === "round") {
      F(1.7, 3.8, 0, 0, 0x3f9a4a);
      F(1.3, 3.3, 1, 0.4, 0x4aa655);
      F(1.3, 3.4, -1, -0.3, 0x358c44);
    } else if (type === "pine") {
      [[1.8, 2.4, 3.0], [1.4, 2.2, 4.3], [1.0, 2.0, 5.5]].forEach(([r, h, y]) => om(new THREE.ConeGeometry(r, h, 10), M(jitter(0x1f6b3d), { roughness: 0.9 }), 0, y, 0, g));
    } else if (type === "birch") {
      F(1.1, 4.3, 0, 0, 0x8fcf5a, 1, 1.5, 1);
      F(0.8, 3.5, 0.6, 0.2, 0x9bd868);
    } else if (type === "cherry") {
      F(1.7, 3.8, 0, 0, 0xf4a6c3);
      F(1.3, 3.4, 1, 0.3, 0xffc2d6);
      F(1.2, 3.5, -1, -0.2, 0xf08fb2);
    } else if (type === "autumn") {
      F(1.7, 3.8, 0, 0, 0xe0732a);
      F(1.3, 3.3, 1, 0.4, 0xe8a830);
      F(1.3, 3.4, -1, -0.3, 0xc9402a);
    } else {
      F(0.9, 4.5, 0, 0, 0x2f7a45, 1, 2.4, 1);
    }
  }
  [["cherry", -12, -15, 1.1], ["pine", -8.5, -17, 1.2], ["round", -3.5, -15.5, 1], ["birch", 2, -16, 1.1], ["autumn", 6.5, -15, 1], ["poplar", 10, -17, 1.2],
    ["round", 14, -16, 1.1], ["pine", -18, -18, 1.3], ["birch", -22, -15, 1], ["cherry", 20, -17, 1], ["autumn", -30, -20, 1.2], ["round", 26, -20, 1.2]]
    .forEach((a) => tree(...a));
  {
    const types = ["round", "pine", "birch", "cherry", "autumn", "poplar"];
    const { x: px, z: pz } = river.RIVER.pearl;
    for (let i = 0; i < 30; i++) {
      const x = (R() - 0.5) * 140, z = -15 - R() * 6;
      if (Math.hypot(x - px, z - pz) > 8) tree(types[Math.floor(R() * 6)], x, z, 0.9 + R() * 0.6);
    }
  }
  // Flowerbed and hedge under the windows.
  for (let x = -23.5; x <= 23.5; x += 1.6) {
    if (R() > 0.2) om(new THREE.SphereGeometry(0.5 + R() * 0.3, 10, 8), M(jitter(0x3a8f4a), { roughness: 1 }), x, 0.1, -11.5);
    if (R() > 0.5) {
      for (let j = 0; j < 4; j++) {
        om(new THREE.SphereGeometry(0.09, 6, 6), bm([0xff6b6b, 0xffd24a, 0xffffff, 0xc77dff][Math.floor(R() * 4)]), x + (R() - 0.5) * 0.8, 0.45 + R() * 0.3, -11.2 + R() * 0.3);
      }
    }
  }
  // Benches and lamp posts on the sidewalk.
  const benchWood = M(0x7a5a3a);
  for (const bx of [-18, -6, 11, 20]) {
    box(2, 0.1, 0.6, benchWood, bx, 0.25, -13.7).castShadow = false;
    box(2, 0.5, 0.08, benchWood, bx, 0.6, -13.98).castShadow = false;
  }
  const lampM = bm(0xfff3c4);
  for (const x of [-1, 8, -14, 17, -23]) {
    om(new THREE.CylinderGeometry(0.05, 0.07, 3.4, 8), M(0x333333), x, 1.4, -13.3);
    om(new THREE.SphereGeometry(0.22, 10, 8), lampM, x, 3.2, -13.3);
  }
  // The coffee shop and the bookstore beside the office, and the street in front of all three.
  const shopGlow = shops.buildShops(scene, THREE, { art, strings, M }).glow;
  // Skyline: day windows in the colour map, night windows in the emissive map.
  function windowsTexture(lit) {
    const c = document.createElement("canvas");
    c.width = 64;
    c.height = 128;
    const x = c.getContext("2d");
    x.fillStyle = lit ? "#000" : "#cfd6df";
    x.fillRect(0, 0, 64, 128);
    for (let r = 0; r < 8; r++) {
      for (let q = 0; q < 4; q++) {
        if (lit) {
          if (R() > 0.4) {
            x.fillStyle = R() > 0.5 ? "#ffe39a" : "#ffd070";
            x.fillRect(q * 16 + 3, r * 16 + 3, 10, 10);
          }
        } else {
          x.fillStyle = R() > 0.8 ? "#ffe9a8" : "#5d7a99";
          x.fillRect(q * 16 + 3, r * 16 + 3, 10, 10);
        }
      }
    }
    const t = new THREE.CanvasTexture(c);
    t.wrapS = t.wrapT = THREE.RepeatWrapping;
    t.colorSpace = THREE.SRGBColorSpace;
    return t;
  }
  const buildingMats = [];
  const dayWindows = windowsTexture(false), nightWindows = windowsTexture(true);
  /// A wall of windows `w` by `h` metres: grey glass by day, lit window by window at night.
  function windowMat(w, h, color = jitter(0xdfe6ee, 0.02, 0.08)) {
    const t = dayWindows.clone(), te = nightWindows.clone();
    t.needsUpdate = te.needsUpdate = true;
    t.repeat.set(Math.max(1, Math.round(w / 4)), Math.max(1, Math.round(h / 8)));
    te.repeat.copy(t.repeat);
    const mat = new THREE.MeshStandardMaterial({ map: t, color, roughness: 0.8, emissive: 0xffffff, emissiveMap: te, emissiveIntensity: 0 });
    buildingMats.push(mat);
    return mat;
  }
  // Puxi behind the Bund, leaving room for the bridges' ramps.
  for (let x = -110; x <= 110; x += 11) {
    const w = 7 + R() * 6, h = 18 + R() * 60;
    if (river.RIVER.bridges.some((b) => Math.abs(x - b) < 9)) continue;
    om(new THREE.BoxGeometry(w, h, 9), windowMat(w, h), x + (R() - 0.5) * 3, h / 2 - 0.3, -108 - R() * 10);
  }
  // The Huangpu, the Bund across it, its bridges and Lujiazui's towers.
  const huangpu = river.buildRiver(scene, THREE, { M, bm, om, R, jitter, windowMat, street: shops.STREET });
  // ---------- the tower: the lobby, the floors below 99, the lift, the roof ----------
  const cloudM = new THREE.MeshBasicMaterial({ color: 0xffffff, transparent: true, opacity: 0.92 });
  const mistM = new THREE.SpriteMaterial({ map: haloTex("255,255,255"), transparent: true, depthWrite: false, opacity: 0.95 });
  const LOBBY_H = 5.5, roofY = floorY(101) + 7.6;
  {
    const { x: dx } = annex.LOBBY_DOOR, DOOR = 2.4;
    box(W, 0.3, D, M(0xd8d4cc, { roughness: 0.35 }), 0, -0.15, ZC);
    box(W, LOBBY_H, 0.3, wallMat, 0, LOBBY_H / 2, Z0 - 0.15);
    for (const sx of [-1, 1]) box(0.3, LOBBY_H, D, sideMat, sx * (W / 2 + 0.15), LOBBY_H / 2, ZC);
    // The glass front, a mullion every four metres, and the door gap.
    for (const [x0, x1] of [[-W / 2, dx - DOOR / 2], [dx + DOOR / 2, W / 2]]) {
      const pane = new THREE.Mesh(new THREE.PlaneGeometry(x1 - x0, LOBBY_H - 0.3), glass);
      pane.position.set((x0 + x1) / 2, (LOBBY_H - 0.3) / 2, ROOM.Z1);
      scene.add(pane);
    }
    for (let x = -W / 2; x <= W / 2; x += 4) box(0.12, LOBBY_H, 0.16, frame, x, LOBBY_H / 2, ROOM.Z1);
    box(W, 0.3, 0.2, frame, 0, LOBBY_H - 0.15, ROOM.Z1);
    for (const sx of [-1, 1]) box(0.14, LOBBY_H, 0.2, frame, dx + (sx * DOOR) / 2, LOBBY_H / 2, ROOM.Z1);
    box(2.2, 0.03, 1.4, M(0x5a3d2b), dx, 0.07, ROOM.Z1 + 0.8).castShadow = false;
    // Reception: a long desk, a sofa and two palms.
    box(6, 1.1, 1.2, M(0xf2f2f2, { roughness: 0.3 }), -4, 0.55, 2);
    box(6.2, 0.08, 1.4, M(0x8a6a48), -4, 1.14, 2);
    box(4, 0.5, 1, M(0x3f6f8f, { roughness: 0.9 }), -16, 0.25, 6);
    box(4, 0.9, 0.25, M(0x3f6f8f, { roughness: 0.9 }), -16, 0.7, 6.6);
    palm(-22, 10, 1.2);
    palm(10, 10, 1.2);
    // The LoopX name over the entrance.
    const logo = new THREE.Mesh(new THREE.PlaneGeometry(10, 3.4), new THREE.MeshBasicMaterial({ map: art.logoTexture(THREE), transparent: true, depthWrite: false, toneMapped: false }));
    logo.position.set(dx - 10, LOBBY_H + 2, ROOM.Z1 + 0.2);
    scene.add(logo);
  }
  // Floors 1 to 98, lit window by window at night; a band of cloud hides how many there are.
  {
    const h = floorY(99) - 0.6 - LOBBY_H;
    const t = dayWindows.clone(), te = nightWindows.clone();
    t.needsUpdate = te.needsUpdate = true;
    t.repeat.set(12, Math.round(h / 3));
    te.repeat.copy(t.repeat);
    const mat = new THREE.MeshStandardMaterial({ map: t, color: 0xdfe6ee, roughness: 0.5, metalness: 0.2, emissive: 0xffffff, emissiveMap: te, emissiveIntensity: 0 });
    buildingMats.push(mat);
    om(new THREE.BoxGeometry(W + 0.6, h, D + 0.3), mat, 0, LOBBY_H + h / 2, ZC + 0.15);
    for (let i = 0; i < 34; i++) {
      const a = (i / 34) * Math.PI * 2 + R() * 0.15, s = 16 + R() * 10;
      const puff = new THREE.Sprite(mistM);
      puff.scale.set(s, s * 0.45, 1);
      puff.position.set(2 + Math.cos(a) * (28 + R() * 5), 14 + R() * 7, ZC + Math.sin(a) * (15 + R() * 4));
      scene.add(puff);
    }
  }
  // The lift shaft inside the east wing, from the lobby up through the roof: glass on its north,
  // south and west sides, a door gap in the west side with a frame at each stop, steel posts at the
  // corners, the machine room on the roof.
  {
    const posts = M(0x8a929e, { metalness: 0.6, roughness: 0.3 }), h = roofY + 0.1;
    const { x0, x1, z0, z1 } = LIFT, DOOR = 1.7, DOOR_H = 2.7;
    for (const x of [x0, x1]) for (const z of [z0, z1]) om(new THREE.BoxGeometry(0.14, h, 0.14), posts, x, h / 2, z);
    for (const z of [z0, z1]) om(new THREE.PlaneGeometry(x1 - x0, h), glass, (x0 + x1) / 2, h / 2, z);
    const dz0 = LIFT.z - DOOR / 2, dz1 = LIFT.z + DOOR / 2;
    for (const [za, zb] of [[z0, dz0], [dz1, z1]]) {
      const g = om(new THREE.PlaneGeometry(zb - za, h), glass, x0, h / 2, (za + zb) / 2);
      g.rotation.y = Math.PI / 2;
    }
    const stops = [0, ...TOWER.floors.map(floorY)], tops = [...stops.slice(1).map((y) => y - 0.6), roofY - 0.6];
    stops.forEach((y, i) => {
      for (const z of [dz0, dz1]) om(new THREE.BoxGeometry(0.16, DOOR_H, 0.12), posts, x0, y + DOOR_H / 2, z);
      om(new THREE.BoxGeometry(0.16, 0.14, DOOR + 0.12), posts, x0, y + DOOR_H, LIFT.z);
      const above = om(new THREE.PlaneGeometry(DOOR, tops[i] - y - DOOR_H), glass, x0, (y + DOOR_H + tops[i]) / 2, LIFT.z);
      above.rotation.y = Math.PI / 2;
    });
    om(new THREE.BoxGeometry(x1 - x0 + 0.4, 2.4, z1 - z0 + 0.4), M(0xb8bcc4), LIFT.x, roofY + 1.2, LIFT.z);
  }
  const liftCar = new THREE.Group();
  {
    const steel = M(0xcfd3da, { metalness: 0.6, roughness: 0.3 }), pane = glass.clone();
    pane.opacity = 0.25;
    box(2.8, 0.14, 2.8, M(0x3b3f46), 0, -0.07, 0, liftCar);
    box(2.8, 0.14, 2.8, steel, 0, 2.9, 0, liftCar);
    for (const [x, z] of [[-1.35, -1.35], [-1.35, 1.35], [1.35, -1.35], [1.35, 1.35]]) box(0.1, 2.9, 0.1, steel, x, 1.45, z, liftCar);
    for (const [w, x, z, ry] of [[2.7, 1.35, 0, Math.PI / 2], [2.7, 0, -1.35, 0], [2.7, 0, 1.35, 0]]) {
      const g = new THREE.Mesh(new THREE.PlaneGeometry(w, 2.7), pane);
      g.position.set(x, 1.45, z);
      g.rotation.y = ry;
      liftCar.add(g);
    }
    box(1.2, 0.04, 1.2, new THREE.MeshBasicMaterial({ color: 0xfff4d6 }), 0, 2.82, 0, liftCar).castShadow = false;
    box(1.0, 0.06, 0.06, steel, 1.3, 1.0, 0, liftCar).rotation.y = Math.PI / 2;
    liftCar.position.set(LIFT.x, floorY(101), LIFT.z);
    scene.add(liftCar);
  }
  // The roof: a parapet, a helipad, air-conditioning units, an aerial with a beacon, and the
  // LoopX name standing at the front edge for the street to see.
  const beaconM = bm(0xff2a1a);
  {
    box(W + 0.6, 0.6, D + 0.3, M(0xbfc3c9), 0, roofY - 0.3, ZC + 0.15);
    const parapet = M(0xdfe3e8, { roughness: 0.4, metalness: 0.2 });
    box(W + 0.6, 1.0, 0.3, parapet, 0, roofY + 0.5, Z0 - 0.15);
    box(W + 0.6, 1.0, 0.3, parapet, 0, roofY + 0.5, ROOM.Z1 + 0.15);
    for (const sx of [-1, 1]) box(0.3, 1.0, D + 0.3, parapet, sx * (W / 2 + 0.15), roofY + 0.5, ZC);
    cyl(5.4, 5.4, 0.08, M(0x2b2e36), 10, roofY + 0.04, -2, scene, 40).castShadow = false;
    const ring = new THREE.Mesh(new THREE.TorusGeometry(4.6, 0.14, 6, 48), bm(0xffd24a));
    ring.rotation.x = -Math.PI / 2;
    ring.position.set(10, roofY + 0.1, -2);
    scene.add(ring);
    const white = bm(0xf2f2f2);
    for (const dx of [-1.1, 1.1]) box(0.45, 0.04, 3.4, white, 10 + dx, roofY + 0.1, -2).castShadow = false;
    box(1.8, 0.04, 0.45, white, 10, roofY + 0.1, -2).castShadow = false;
    for (const [x, z] of [[-6, -6], [-3, -6], [-6, -3]]) {
      box(2.2, 1.4, 2.2, M(0xa9aeb6, { metalness: 0.4 }), x, roofY + 0.7, z);
      cyl(0.8, 0.8, 0.1, M(0x2b2e36), x, roofY + 1.45, z, scene, 20);
    }
    cyl(0.12, 0.25, 14, M(0x8a929e, { metalness: 0.6 }), -18, roofY + 7, -6, scene, 8);
    for (const y of [4, 8, 11]) box(1.6, 0.08, 0.08, M(0x8a929e), -18, roofY + y, -6).castShadow = false;
    om(new THREE.SphereGeometry(0.35, 12, 9), beaconM, -18, roofY + 14.2, -6);
    const board = new THREE.Mesh(new THREE.PlaneGeometry(16, 5.4), new THREE.MeshBasicMaterial({ map: art.logoTexture(THREE), transparent: true, depthWrite: false, toneMapped: false }));
    board.position.set(-8, roofY + 4.4, ROOM.Z1 - 0.4);
    scene.add(board);
    for (const x of [-14, -2]) box(0.16, 2.2, 0.16, M(0x4a4f5a), x, roofY + 1.6, ROOM.Z1 - 0.5);
  }

  // Hills behind the city.
  [[-70, -135, 80, 0x6f9fa0], [10, -140, 100, 0x7aa6a8], [95, -130, 70, 0x6f9fa0], [-135, -125, 60, 0x78a389]].forEach(([x, z, r, c]) => {
    om(new THREE.SphereGeometry(1, 24, 12), M(c, { roughness: 1 }), x, -4, z).scale.set(r, r * 0.22, r * 0.5);
  });

  // ---------- moving things: clouds, cars, birds, walkers ----------
  const clouds = [], cars = [], birds = [], walkers = [];
  const carLightM = bm(0xcfd3da);
  for (let i = 0; i < 10; i++) {
    const g = new THREE.Group(), n = 4 + Math.floor(R() * 3);
    for (let j = 0; j < n; j++) om(new THREE.SphereGeometry(3 + R() * 3, 10, 8), cloudM, j * 4.2 - n * 2, R() * 2, R() * 3, g).scale.y = 0.55;
    g.position.set((R() - 0.5) * 260, 30 + R() * 18, -80 - R() * 70);
    scene.add(g);
    clouds.push(g);
  }
  // Night lighting for the cars: a soft cone of light, a pool on the road ahead and a glow
  // at each lamp, all additive so they brighten what is behind them. Faded in by setNight.
  const gradientTex = (draw) => {
    const cv = document.createElement("canvas");
    cv.width = cv.height = 128;
    const cx = cv.getContext("2d");
    draw(cx);
    const t = new THREE.CanvasTexture(cv);
    t.colorSpace = THREE.SRGBColorSpace;
    return t;
  };
  // Apex (top of the canvas) is bright and fades to nothing at the far end.
  const beamTex = gradientTex((cx) => {
    const g = cx.createLinearGradient(0, 0, 0, 128);
    g.addColorStop(0, "#fff"); g.addColorStop(0.35, "#777"); g.addColorStop(1, "#000");
    cx.fillStyle = g; cx.fillRect(0, 0, 128, 128);
  });
  // The lit patch on the road: brightest just in front of the bumper, fading in every direction.
  const poolTex = gradientTex((cx) => {
    const g = cx.createRadialGradient(20, 64, 2, 20, 64, 108);
    g.addColorStop(0, "#fff"); g.addColorStop(0.4, "#8a8a80"); g.addColorStop(1, "#000");
    cx.fillStyle = g; cx.fillRect(0, 0, 128, 128);
  });
  const glowTex = gradientTex((cx) => {
    const g = cx.createRadialGradient(64, 64, 0, 64, 64, 64);
    g.addColorStop(0, "#fff"); g.addColorStop(0.25, "#aaa"); g.addColorStop(1, "#000");
    cx.fillStyle = g; cx.fillRect(0, 0, 128, 128);
  });
  const glowMat = (map, color) => new THREE.MeshBasicMaterial({ map, color, transparent: true, blending: THREE.AdditiveBlending, depthWrite: false, side: THREE.DoubleSide, opacity: 0 });
  const beamM = glowMat(beamTex, 0xfff0c0), poolM = glowMat(poolTex, 0xffe9b0);
  const headGlowM = new THREE.SpriteMaterial({ map: glowTex, color: 0xfff2c0, transparent: true, blending: THREE.AdditiveBlending, depthWrite: false, opacity: 0 });
  const tailGlowM = new THREE.SpriteMaterial({ map: glowTex, color: 0xff2a1a, transparent: true, blending: THREE.AdditiveBlending, depthWrite: false, opacity: 0 });
  const tailLightM = bm(0x7a1812);
  const noPick = (o) => { o.raycast = () => {}; return o; };
  function carLamps(g) {
    // The car's front is +x. Two headlamps, each with a cone that widens over 9 units.
    for (const sz of [-0.4, 0.4]) {
      const len = 9;
      const cone = noPick(new THREE.Mesh(new THREE.ConeGeometry(1.5, len, 20, 1, true), beamM));
      cone.rotation.z = Math.PI / 2;
      cone.scale.x = 0.35;
      cone.position.set(1.3 + len / 2, 0.62, sz);
      cone.renderOrder = 2;
      g.add(cone);
      const glow = new THREE.Sprite(headGlowM);
      glow.scale.set(0.9, 0.9, 1);
      glow.position.set(1.36, 0.7, sz);
      glow.raycast = () => {};
      g.add(glow);
      const tail = new THREE.Sprite(tailGlowM);
      tail.scale.set(0.55, 0.55, 1);
      tail.position.set(-1.34, 0.7, sz);
      tail.raycast = () => {};
      g.add(tail);
      om(new THREE.BoxGeometry(0.06, 0.14, 0.22), tailLightM, -1.3, 0.7, sz, g);
    }
    const pool = noPick(new THREE.Mesh(new THREE.PlaneGeometry(9, 4.2), poolM));
    pool.rotation.x = -Math.PI / 2;
    pool.position.set(1.4 + 4.5 - 0.3, 0.03, 0);
    pool.renderOrder = 1;
    g.add(pool);
  }
  function car(col) {
    const g = new THREE.Group();
    carLamps(g);
    om(new THREE.BoxGeometry(2.6, 0.75, 1.2), M(col, { roughness: 0.4 }), 0, 0.65, 0, g);
    om(new THREE.BoxGeometry(1.4, 0.55, 1.05), M(0xbfd8ee, { roughness: 0.1 }), -0.1, 1.25, 0, g);
    for (const sx of [-0.85, 0.85]) for (const sz of [-0.6, 0.6]) om(new THREE.CylinderGeometry(0.3, 0.3, 0.2, 12), M(0x111111), sx, 0.3, sz, g).rotation.x = Math.PI / 2;
    for (const sz of [-0.4, 0.4]) om(new THREE.BoxGeometry(0.06, 0.14, 0.22), carLightM, 1.3, 0.7, sz, g);
    return g;
  }
  for (let i = 0; i < 8; i++) {
    const g = car([0xd1453b, 0x3b6fd1, 0xf2f2f2, 0xe0b020, 0x2f2f33, 0x3bb273][i % 6]), lane = i % 2;
    g.position.set((R() - 0.5) * 200, -0.3, lane ? shops.STREET.roadZ1 - 2 : shops.STREET.roadZ0 + 2);
    if (!lane) g.rotation.y = Math.PI;
    scene.add(g);
    // Each car drives, brakes to a halt for a while now and then, and sets off again at a new pace.
    cars.push({ g, dir: lane ? 1 : -1, v: 0, top: 3 + R() * 7, goal: 3 + R() * 7, timer: R() * 8, resting: R() < 0.2 });
  }
  huangpu.addTraffic(car, cars);
  const birdM = bm(0x333333), wingGeo = new THREE.BoxGeometry(0.5, 0.02, 0.18);
  function placeBird(b, t) {
    b.g.position.set(b.cx + Math.cos(b.a) * b.r, b.y + Math.sin(b.a * 3) * 0.8, b.cz + Math.sin(b.a) * b.r * 0.5);
    b.g.rotation.y = Math.atan2(-Math.sin(b.a) * b.r, Math.cos(b.a) * b.r * 0.5);
    const f = Math.sin(t * 10 + b.a * 5) * 0.7;
    b.wl.rotation.z = f;
    b.wr.rotation.z = -f;
  }
  for (let i = 0; i < 7; i++) {
    const g = new THREE.Group(), wl = new THREE.Group(), wr = new THREE.Group();
    om(wingGeo, birdM, 0.25, 0, 0, wr);
    om(wingGeo, birdM, -0.25, 0, 0, wl);
    g.add(wl, wr);
    om(new THREE.SphereGeometry(0.1, 6, 6), birdM, 0, 0, 0, g);
    scene.add(g);
    const b = { g, wl, wr, cx: (R() - 0.5) * 60, cz: -55 - R() * 25, r: 14 + R() * 14, y: 12 + R() * 12, sp: 0.15 + R() * 0.2, a: R() * 6.28 };
    placeBird(b, 0);
    birds.push(b);
  }
  function walker(col, x, dir) {
    const g = new THREE.Group();
    om(new THREE.CylinderGeometry(0.2, 0.2, 0.8, 8), M(col), 0, 1.2, 0, g);
    om(new THREE.SphereGeometry(0.18, 10, 8), M(0xe0b48f), 0, 1.8, 0, g);
    const lg = new THREE.BoxGeometry(0.12, 0.8, 0.12).translate(0, -0.4, 0), legM = M(0x2c3140);
    const l = om(lg, legM, -0.09, 0.8, 0, g), r = om(lg, legM, 0.09, 0.8, 0, g);
    g.position.set(x, -0.3, -12.6);
    g.rotation.y = dir > 0 ? Math.PI / 2 : -Math.PI / 2;
    scene.add(g);
    walkers.push({ g, l, r, dir, v: 0, top: 1 + R() * 0.8, timer: R() * 6, resting: false });
  }
  walker(0xd1604b, -10, 1);
  walker(0x4b79c4, 6, -1);
  walker(0x5bb58a, 18, 1);
  // The street in front of the row: staff and customers in the shops, pedestrians on the sidewalk.
  const streetFolk = town.buildTown(scene, THREE, { R, still });
  // Lamp posts along the kerb.
  for (const x of [-34, -17, 0, 17]) {
    om(new THREE.CylinderGeometry(0.05, 0.07, 3.4, 8), M(0x333333), x, 1.4, shops.STREET.roadZ0 - 0.5);
    om(new THREE.SphereGeometry(0.22, 10, 8), lampM, x, 3.2, shops.STREET.roadZ0 - 0.5);
  }

  let env = { day: 1, tw: 0 };
  const C = THREE.Color, mix = (a, b, t) => new C(a).lerp(new C(b), t), lerp = (a, b, t) => a + (b - a) * t;

  const handles = {
    clouds, cars, birds, walkers,
    folk: streetFolk.folk,
    /// The lift car, the height it is at and who has called it (agents.js drives it).
    lift: { car: liftCar, rider: null },
    lamps: { posts: lampM, shade: lampShade },
    carLights: carLightM,
    buildingMats,
    grass: grass.material,
    cloudMat: cloudM,
    aiTop,
    aiLight,
    sky: { canvas: skyCanvas, ctx: skyCanvas.getContext("2d"), tex: skyTex },
    sun: { mesh: sunMesh, halo: sunHalo },
    moon: { mesh: moonMesh, halo: moonHalo },
    stars,
    /// How busy the AI centre looks: its LEDs blink faster with more people working.
    aiRate: 1,
    /// Recolours the world for `env.day` (0 night .. 1 day) and `env.tw` (twilight glow).
    setNight(next) {
      env = next;
      const dayF = env.day, tw = env.tw || 0;
      lampShade.emissiveIntensity = lerp(1.8, 0.2, dayF);
      lampM.color.copy(mix(0xfff3a0, 0xbfc4cc, dayF));
      carLightM.color.copy(mix(0xfff8d0, 0xcfd3da, dayF));
      // Headlights switch on as it gets dark (and glow a little at dusk).
      const lit = Math.min(1, Math.max(0, (1 - dayF) * 1.15 + tw * 0.25));
      beamM.opacity = lit * 0.2;
      poolM.opacity = lit * 0.55;
      headGlowM.opacity = lit * 0.9;
      tailGlowM.opacity = lit * 0.8;
      tailLightM.color.copy(mix(0xff3b2a, 0x7a1812, dayF));
      shopGlow.set(1 - dayF);
      grass.material.color.copy(mix(0x24402a, 0x75b455, dayF)).lerp(new C(0x8a6a3c), tw * 0.12);
      cloudM.color.copy(mix(0x39425f, 0xffffff, dayF)).lerp(new C(0xffb08a), tw * 0.5);
      cloudM.opacity = lerp(0.7, 0.92, dayF);
      mistM.color.copy(cloudM.color);
      for (const m of buildingMats) m.emissiveIntensity = 1 - dayF;
      huangpu.setNight(dayF);
      for (const b of birds) b.g.visible = dayF > 0.35;
    },
    /// Advances the ambient motion by `dt` seconds (`t` = seconds since start).
    tick(dt, t) {
      for (const l of aiLeds) l.mat.emissiveIntensity = Math.sin((still ? 0 : t) * l.s * handles.aiRate + l.p) > 0.1 ? 1.4 : 0.12;
      beaconM.color.setHex(still || t % 1.6 < 0.25 ? 0xff2a1a : 0x3a0a06);
      if (still) return;
      for (const c of clouds) {
        c.position.x += dt * 0.8;
        if (c.position.x > 150) c.position.x = -150;
      }
      for (const c of cars) {
        if ((c.timer -= dt) <= 0) {
          c.resting = !c.resting && R() < 0.35;
          c.timer = c.resting ? 3 + R() * 9 : 4 + R() * 12;
          c.top = 2.5 + R() * 8.5;
        }
        // Never run into the car ahead in the same lane: slow to match it, stop when close.
        let gap = Infinity;
        for (const o of cars) {
          if (o === c || o.dir !== c.dir) continue;
          const d = (o.g.position.x - c.g.position.x) * c.dir;
          if (d > 0 && d < gap) gap = d;
        }
        let goal = c.resting ? 0 : c.top;
        if (gap < 4.5 + c.v * 0.9) goal = 0;
        // Give way to a bridge car crossing the street.
        for (const bx of river.RIVER.bridges) {
          const d = (bx - c.g.position.x) * c.dir;
          if (d > 3.5 && d < 9 && huangpu.crossingBusy(bx)) goal = 0;
        }
        c.v += Math.max(-9 * dt, Math.min(3 * dt, goal - c.v));
        c.g.position.x += c.v * c.dir * dt;
        if (c.g.position.x > 150) c.g.position.x = -150;
        if (c.g.position.x < -150) c.g.position.x = 150;
      }
      streetFolk.tick(dt, t);
      huangpu.tick(dt);
      for (const b of birds) {
        b.a += b.sp * dt;
        placeBird(b, t);
      }
      for (const w of walkers) {
        if ((w.timer -= dt) <= 0) {
          w.resting = !w.resting && R() < 0.4;
          w.timer = w.resting ? 2 + R() * 7 : 3 + R() * 9;
          w.top = 0.6 + R() * 1.4;
        }
        w.v += Math.max(-4 * dt, Math.min(2 * dt, (w.resting ? 0 : w.top) - w.v));
        w.g.position.x += w.v * w.dir * dt;
        if (w.g.position.x > 70) w.g.position.x = -70;
        if (w.g.position.x < -70) w.g.position.x = 70;
        const s = Math.sin(t * 6 * Math.abs(w.v)) * 0.6 * Math.min(1, w.v * 2);
        w.l.rotation.x = s;
        w.r.rotation.x = -s;
      }
    },
  };
  return { handles };
}
