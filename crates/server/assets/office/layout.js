// The desks: two pods of four (two rows facing each other across a low divider) and the
// studio's edit desk. Five of them belong to the colleagues (floor.js `SEATS`); the rest are hot
// desks whose screens show the time (`layout.ambient`). `buildLayout` is plain data; `furnish` draws the desks, chairs,
// computers and the clutter of a desk in use, and gives each colleague's seat its
// `display` and, on the second monitor, its `side`.

const V = new URL(import.meta.url).search;
const [{ rng }, plan, { bake, createKit, timber }, { createDisplay }] = await Promise.all([
  import("./world.js" + V),
  import("./floor.js" + V),
  import("./kit.js" + V),
  import("./screens.js" + V),
]);
const { SEATS, DESKS, PODS, STUDIO } = plan;

export const SEAT_COUNT = SEATS.length;

/// How far a seated colleague (and their chair) sits in towards the desk from their seat's spot.
export const TUCK = 0.16;
/// The main monitor in the seat's own frame (the person at the origin facing -z).
export const MONITOR = { x: -0.36, y: 1.17, z: -1.1, w: 0.7, h: 0.41, turn: 0.2 };

/// Seat `i` for colleague `i`: at (x, 0, z), facing `face`.
export function buildLayout() {
  return { ambient: null, seats: SEATS.map((s) => ({ ...s, y: 0, display: null })) };
}

export function furnish(scene, THREE, layout, seed = 11) {
  const R = rng(seed);
  const root = new THREE.Group();
  scene.add(root);
  const kit = createKit(THREE, root);
  const { M, box, cyl, ball, shape, tube, plane, add } = kit;
  const oak = M(0xffffff, { map: timber(THREE, R, [31, 42, 70]), roughness: 0.5 });
  const steel = M(0x3a3f48, { roughness: 0.4, metalness: 0.5 }), alu = M(0xc3c7cd, { roughness: 0.3, metalness: 0.7, envMapIntensity: 0.9 });
  const black = M(0x17191d, { roughness: 0.4 }), white = M(0xf3f3f1, { roughness: 0.45 }), keycap = M(0xfafafa, { roughness: 0.5 });
  const felt = M(0x74849b, { roughness: 1 }), seatCloth = M(0x343a45, { roughness: 0.95 }), mesh = M(0x4b5260, { roughness: 0.9 });
  const shell = M(0xe6e8ec, { roughness: 0.35, metalness: 0.15 });
  const pick = (list) => list[Math.floor(R() * list.length)];

  /// A steel-framed desk with a wooden top, `w` x `d`, centred on (x, z).
  function desk(g, w, d, x, z) {
    box(w, 0.032, d, oak, x, 0.757, z, g, 0.008);
    for (const s of [-1, 1]) {
      const lx = x + s * (w / 2 - 0.05);
      for (const dz of [-1, 1]) box(0.05, 0.74, 0.05, steel, lx, 0.37, z + dz * (d / 2 - 0.06), g, 0.006);
      box(0.05, 0.05, d - 0.12, steel, lx, 0.715, z, g, 0.006);
    }
    box(w - 0.15, 0.05, 0.04, steel, x, 0.715, z, g, 0.006);
  }

  const pods = kit.group();
  for (const p of PODS) {
    for (const s of [-1, 1]) desk(pods, 3.8, 0.78, p.x, p.z + s * 0.41);
    // The fabric divider in its frame, and the cable tray beneath.
    box(3.7, 0.36, 0.035, felt, p.x, 0.96, p.z, pods);
    box(3.76, 0.018, 0.05, alu, p.x, 1.145, p.z, pods, 0.005);
    box(3.2, 0.05, 0.2, steel, p.x, 0.64, p.z, pods);
    for (const dx of [-1.2, 1.2]) box(0.05, 0.2, 0.05, alu, p.x + dx, 0.84, p.z, pods);
  }
  desk(pods, 2.2, 0.9, ...STUDIO.desk);
  bake(THREE, pods);

  /// A flat monitor on its stand; `picture` is the screen's material.
  function monitor(parent, x, turn, picture) {
    const { y, z, w, h } = MONITOR;
    const g = kit.group(x, y, z, turn, parent);
    // A thin dark bezel in a light, softly rounded shell.
    box(w + 0.02, h + 0.02, 0.012, black, 0, 0, 0.002, g, 0.005);
    box(w + 0.028, h + 0.028, 0.02, shell, 0, 0, -0.01, g, 0.01);
    box(w * 0.3, h * 0.42, 0.03, alu, 0, -0.03, -0.024, g, 0.014);
    plane(w, h, picture, 0, 0, 0.0095, 0, g).receiveShadow = false;
    const foot = 0.773 - y;
    box(0.055, 0.32, 0.014, alu, 0, foot + 0.16, -0.05, g, 0.006).rotation.x = -0.08;
    box(0.24, 0.01, 0.17, alu, 0, foot + 0.005, -0.03, g, 0.005);
  }
  function keyboard(g) {
    box(0.43, 0.012, 0.125, alu, 0, 0.779, -0.74, g, 0.005);
    for (let r = 0; r < 4; r++) for (let c = 0; c < 14; c++) box(0.0235, 0.007, 0.018, keycap, -0.1885 + c * 0.029, 0.788, -0.788 + r * 0.024, g, 0);
    for (const [x, w] of [[-0.165, 0.075], [0, 0.18], [0.165, 0.075]]) box(w, 0.007, 0.018, keycap, x, 0.788, -0.692, g, 0);
  }
  const mouse = (g) => shape([[0, 0.027, 0.05], [0.012, 0.029, 0.052], [0.024, 0.02, 0.038], [0.03, 0.008, 0.018]], white, 0.31, 0.774, -0.73, g, 18);
  function mug(g, x, z, color) {
    const m = M(color, { roughness: 0.3 });
    cyl(0.038, 0.034, 0.092, m, x, 0.82, z, g);
    cyl(0.033, 0.033, 0.004, M(0x3b2314, { roughness: 0.2 }), x, 0.866, z, g);
    add(new THREE.TorusGeometry(0.024, 0.006, 6, 12), m, x + 0.042, 0.82, z, g);
  }
  function lamp(g, x, z) {
    cyl(0.065, 0.07, 0.014, black, x, 0.78, z, g);
    tube([[x, 0.78, z], [x, 1.0, z - 0.05], [x + 0.02, 1.16, z + 0.02]], 0.008, black, g);
    tube([[x + 0.02, 1.16, z + 0.02], [x + 0.05, 1.21, z + 0.1], [x + 0.07, 1.19, z + 0.17]], 0.008, black, g);
    cyl(0.025, 0.06, 0.06, black, x + 0.07, 1.165, z + 0.18, g);
    cyl(0.05, 0.05, 0.006, M(0xffffff, { emissive: 0xffe3b0, emissiveIntensity: 0.9 }), x + 0.07, 1.134, z + 0.18, g);
  }
  function plant(g, x, z) {
    cyl(0.055, 0.042, 0.09, white, x, 0.818, z, g);
    for (let i = 0; i < 9; i++) {
      const a = i * 2.4, leaf = ball(1, M(i % 2 ? 0x3f8f4c : 0x5aa862, { roughness: 0.6 }), x + Math.cos(a) * 0.045, 0.9 + (i % 3) * 0.025, z + Math.sin(a) * 0.045, g);
      leaf.scale.set(0.018, 0.05, 0.008);
      leaf.rotation.set(Math.sin(a) * 0.7, -a, -Math.cos(a) * 0.7);
    }
  }
  /// A drawer unit under the desk, on castors.
  function drawers(g, x, z) {
    box(0.4, 0.54, 0.5, white, x, 0.33, z, g, 0.012);
    for (const [h, y] of [[0.13, 0.52], [0.13, 0.38], [0.24, 0.185]]) {
      box(0.37, h, 0.012, white, x, y, z + 0.252, g, 0.005);
      box(0.12, 0.012, 0.016, alu, x, y + h / 2 - 0.028, z + 0.262, g, 0.004);
    }
    for (const [sx, sz] of [[-1, -1], [1, -1], [-1, 1], [1, 1]]) ball(0.026, black, x + sx * 0.15, 0.028, z + sz * 0.19, g);
  }
  /// The office chair: a waterfall seat, a curved mesh back with a lumbar bar, armrests, gas lift
  /// and a five-star base on castors.
  function chair(parent, z, turn) {
    const g = kit.group(0, 0, z, turn, parent);
    shape([[-0.045, 0.21, 0.2], [-0.02, 0.255, 0.245], [0.012, 0.26, 0.25], [0.034, 0.225, 0.215]], seatCloth, 0, 0.435, 0, g, 28, 3.4);
    shape([[0, 0.17, 0.018], [0.08, 0.215, 0.022, 0, -0.012], [0.25, 0.225, 0.02, 0, 0.004], [0.42, 0.21, 0.018, 0, 0.03], [0.53, 0.165, 0.016, 0, 0.052], [0.56, 0.1, 0.01, 0, 0.056]], mesh, 0, 0.56, 0.235, g, 28, 3).rotation.x = 0.06;
    box(0.36, 0.05, 0.03, black, 0, 0.72, 0.268, g);
    tube([[0, 0.4, 0.08], [0, 0.42, 0.24], [0, 0.56, 0.292], [0, 0.82, 0.29]], 0.02, black, g);
    for (const s of [-1, 1]) {
      tube([[s * 0.2, 0.4, 0.02], [s * 0.3, 0.42, 0.02], [s * 0.305, 0.52, 0.03], [s * 0.3, 0.635, 0.03]], 0.014, black, g);
      box(0.075, 0.028, 0.25, black, s * 0.298, 0.648, 0, g, 0.013);
    }
    cyl(0.055, 0.075, 0.04, black, 0, 0.38, 0, g);
    cyl(0.022, 0.022, 0.2, alu, 0, 0.27, 0, g);
    cyl(0.034, 0.04, 0.12, black, 0, 0.16, 0, g);
    for (let i = 0; i < 5; i++) {
      const a = (i / 5) * Math.PI * 2 + 0.3, c = Math.cos(a), s = Math.sin(a);
      tube([[c * 0.03, 0.12, s * 0.03], [c * 0.16, 0.1, s * 0.16], [c * 0.29, 0.07, s * 0.29]], 0.017, black, g);
      cyl(0.028, 0.028, 0.036, black, c * 0.29, 0.03, s * 0.29, g, 14).rotation.set(Math.PI / 2, 0, a);
    }
  }

  layout.ambient = createDisplay(THREE, 720, 420);
  const near = (a, b) => Math.hypot(a.x - b.x, a.z - b.z) < 0.01;
  for (const spot of [...DESKS, ...SEATS.filter((s) => s.studio)]) {
    const i = layout.seats.findIndex((s) => near(s, spot)), seat = layout.seats[i];
    // Local frame: the person sits at the origin facing -z, the desk edge ~0.63 m ahead.
    const st = kit.group(spot.x, 0, spot.z, Math.atan2(-(spot.face[0] - spot.x), -(spot.face[1] - spot.z)));
    keyboard(st);
    mouse(st);
    if (seat) {
      seat.display = createDisplay(THREE, 720, 420);
      monitor(st, MONITOR.x, MONITOR.turn, seat.display.material);
      monitor(st, -MONITOR.x, -MONITOR.turn, (seat.side = createDisplay(THREE, 720, 420)).material);
      box(0.8, 0.003, 0.32, M(0x2b3038, { roughness: 1 }), 0.05, 0.7745, -0.77, st, 0);
      mug(st, -0.42, -0.74, pick([0xf4f4f2, 0xc8553d, 0x2f6fae, 0xe0a83c]));
      box(0.15, 0.014, 0.21, M(pick([0x2b2f36, 0xc98a2b, 0x2f7d58]), { roughness: 0.8 }), 0.62, 0.781, -0.8, st, 0.004).rotation.y = (R() - 0.5) * 0.5;
      cyl(0.004, 0.004, 0.14, black, 0.63, 0.792, -0.8, st, 8).rotation.set(Math.PI / 2, 0, 0.5);
      if (i % 2) plant(st, -0.82, -1.1);
      else lamp(st, -0.84, -1.14);
      // A framed photo and a pad of sticky notes.
      const photo = kit.group(0.84, 0.84, -1.08, -0.35, st);
      photo.rotation.x = -0.18;
      box(0.13, 0.16, 0.012, oak, 0, 0, 0, photo, 0.004);
      plane(0.1, 0.13, M(pick([0x8fb7d9, 0xd9b48f, 0x9ccbb0])), 0, 0, 0.007, 0, photo);
      box(0.075, 0.012, 0.075, M(0xf5d654), 0.5, 0.78, -1.0, st, 0.002).rotation.y = 0.2;
    } else {
      monitor(st, 0, 0, layout.ambient.material);
      if (R() > 0.5) mug(st, -0.35, -0.85, 0xf4f4f2);
    }
    drawers(st, 0.68, -1.0);
    // A hot desk's chair is pushed in.
    chair(st, seat ? -TUCK - 0.02 : -0.45, seat ? 0 : (R() - 0.5) * 0.4);
    bake(THREE, st);
  }
  return root;
}
