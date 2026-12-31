// Campus: an L of two wings round a glass corner, open towards the camera. The back wing is blue
// (kitchen, desks, the huddle room, the studio), the front-left wing coral and yellow (library, big
// table, games); a tree, beanbags and a swing seat fill the corner. Polished concrete, bright
// patterned carpets, desks in clusters at angles. Outside, lawns with paths, bicycles, palms.

const V = new URL(import.meta.url).search.replace(/&?try=\d+/, "");
const [{ toWorld, line }, { terrazzo, drawn }] = await Promise.all([import("../floor.js" + V), import("../kit.js" + V)]);

const X0 = -23, X1 = 24, Z0 = -13, MID = 0, INNER = -8, Z1 = 14, CUT = 7, H = 3.4, TALL = 4.6, HALF = Math.PI / 2;
/// The L, its back-left corner cut off by the glass corner.
const L = (d) => [[X0 + d, Z0 + CUT + d * 0.41], [X0 + CUT + d * 0.41, Z0 + d], [X1 - d, Z0 + d], [X1 - d, MID - d], [INNER - d, MID - d], [INNER - d, Z1 - d], [X0 + d, Z1 - d]];
const HUDDLE = { x0: 6.6, x1: 14.6, z1: -6.2, door: [7, 8.8], mid: 10.4 };
const BLUE = 0x3f7de0, CORAL = 0xf0705a, YELLOW = 0xf6bd3b, GREEN = 0x45a567, TEAL = 0x2aa5a0;

/// A cluster: `n` desks round a point, their people facing it. Seats are 1.75 m out.
const around = (at, n, i, out, turn = 0) => {
  const a = turn + (i * 2 * Math.PI) / n;
  return [...toWorld(at, Math.sin(a) * out, Math.cos(a) * out), (at[2] || 0) + a];
};
const THREE_UP = [1.2, -3.7, 0.35], TWO_UP = [-13.4, 3.2, 0.5], EDIT = [18.4, -4.4, -0.15];
const REACH = 1.95;

/// A bright carpet: `kind` 0 stripes, 1 confetti, 2 triangles.
const pattern = (THREE, R, kind, colours) =>
  drawn(THREE, 1024, 1024, (x, w) => {
    x.fillStyle = colours[0];
    x.fillRect(0, 0, w, w);
    if (kind === 0) {
      const n = 16;
      for (let i = 0; i < n; i++) {
        x.fillStyle = colours[1 + Math.floor(R() * (colours.length - 1))];
        if (R() < 0.6) x.fillRect(0, (i * w) / n, w, (w / n) * (0.3 + R() * 0.7));
      }
    } else if (kind === 1) {
      for (let i = 0; i < 150; i++) {
        x.save();
        x.translate(30 + R() * (w - 60), 30 + R() * (w - 60));
        x.rotate(R() * 7);
        x.fillStyle = colours[1 + (i % (colours.length - 1))];
        if (i % 3) x.fillRect(-26, -7, 52, 14);
        else {
          x.beginPath();
          x.arc(0, 0, 15, 0, 7);
          x.fill();
        }
        x.restore();
      }
    } else {
      const s = w / 8;
      for (let r = 0; r < 8; r++) for (let c = 0; c < 8; c++) for (const up of [0, 1]) {
        if (R() < 0.35) continue;
        x.fillStyle = colours[1 + Math.floor(R() * (colours.length - 1))];
        x.beginPath();
        x.moveTo(c * s, (r + up) * s);
        x.lineTo((c + 1) * s, (r + up) * s);
        x.lineTo((c + up) * s, (r + 1 - up) * s);
        x.fill();
      }
    }
    // The weave.
    for (let i = 0; i < 26000; i++) {
      x.fillStyle = R() > 0.5 ? "rgba(255,255,255,.08)" : "rgba(0,0,0,.08)";
      x.fillRect(R() * w, R() * w, 3, 3);
    }
  });

export default {
  id: "campus",
  height: H,
  footprint: L(0),
  terrace: [[X0 - 1.4, Z0 + CUT - 0.6], [X0 + CUT - 0.6, Z0 - 1.4], [X1 + 1.4, Z0 - 1.4], [X1 + 1.4, MID + 1.4], [INNER + 1.4, MID + 1.4], [INNER + 1.4, Z1 + 1.4], [X0 - 1.4, Z1 + 1.4]],
  outline: L(0.4),
  look: {
    wall: 0xfaf8f3, frame: 0x3a3f47, oak: [36, 48, 70], walnut: [32, 40, 58], desk: [40, 26, 86], steel: 0xf2f2f0,
    cabinet: 0x3f7de0, cabinetInside: 0x2c5cab, machine: 0xf6bd3b, pendant: 0xf0705a, stool: 0xf6bd3b,
    booth: [0xe0533f, 0xf39a85], meetingChair: 0xf6bd3b, bench: 0x45a567,
    sofa: 0x45a567, cushions: [0xf6bd3b, 0xf0705a], armchair: 0xf0705a, reading: 0xf6bd3b,
    chair: [0x3f7de0, 0x5a636f], pots: [0xf6bd3b, 0xf0705a, 0x3f7de0],
  },
  // Hoodies, prints and bright tees.
  clothes: {
    E1: { shirt: 0xf6bd3b, top: "hoodie", pants: 0x3a4a68, shoes: 0xf4f4f2, strap: 0x45a567 },
    E2: { shirt: 0x2f9e8f, top: "print", print: 0xfff1c9, pants: 0x4a4f59, shoes: 0xf0705a, strap: 0xf6bd3b },
    E3: { shirt: 0xe8604c, top: "hoodie", pants: 0x2f3b55, shoes: 0xf4f4f2, strap: 0x3f7de0 },
    E4: { shirt: 0x3f7de0, top: "print", print: 0xffd76a, pants: 0x8a7a62, shoes: 0xf4f4f2, strap: 0xf0705a },
    E5: { shirt: 0x8d5bd0, top: "hoodie", pants: 0x3a4a68, shoes: 0xf6bd3b, strap: 0x45a567 },
  },
  lights: { sky: [0xf3f7ff, 1.3], ground: 0xe0cfae, key: [0xffedcf, 2.45], fill: [0xffe2bd, 0.65], shadow: { left: -29, right: 29, top: 20, bottom: -20 } },

  plans: {
    cluster3: { obstacles: [[0, 0, 0.85], ...[0, 1, 2].flatMap((i) => [-0.55, 0.55].map((s) => [...toWorld(around([0, 0], 3, i, 0.85), s, 0), 0.7]))] },
    cluster2: { obstacles: [[-0.55, 0, 0.95], [0.55, 0, 0.95]] },
    standDesk: { obstacles: [[-1.3, 0, 0.6], [0, 0, 0.6], [1.3, 0, 0.6]] },
    /// The glass corner's soft seats: two beanbags to sit in, one more, and the swing.
    beanbags: {
      obstacles: [[-1.3, 0, 0.55, "a"], [1.3, 0.1, 0.55, "b"], [0, -1.5, 0.55, "c"], [0, 0.35, 0.4]],
      stops: { sofa: [[-1.3, 0, 0, 0.4, "sit", -0.16, "a"], [1.3, 0.1, 0, 0.4, "sit", -0.16, "b"]] },
    },
    swing: { obstacles: [[0, 0, 0.75, "seat"], [-1.15, 0, 0.2], [1.15, 0, 0.2]], stops: { sofa: [[0, 0, 0, 2, "sit", 0, "seat"]] } },
    games: { obstacles: [[-0.55, 0, 0.75], [0.55, 0, 0.75]] },
    tree: { obstacles: [[0, 0, 1.15]] },
  },
  pieces: [
    { kind: "cluster3", at: THREE_UP },
    { kind: "cluster2", at: TWO_UP },
    { kind: "standDesk", at: [10.6, -3.1] },
    { kind: "counter", at: [-4.4, Z0] },
    { kind: "highTable", at: [-6.4, -8.4] },
    { kind: "cooler", at: [0.6, -12.3] },
    { kind: "booth", at: [3.6, Z0] },
    { kind: "meetingTable", at: [HUDDLE.mid, -9.7] },
    { kind: "board", at: [HUDDLE.mid, Z0] },
    { kind: "whiteboard", at: [HUDDLE.x1 - 0.1, -9.6, -HALF] },
    { kind: "studio", at: [18.6, Z0] },
    { kind: "editDesk", at: EDIT },
    { kind: "tv", at: [-9.6, -1.6, 0.2] },
    { kind: "tree", at: [-17.4, -8.2] },
    { kind: "beanbags", at: [-14.6, -3.4] },
    { kind: "swing", at: [-20.4, -2.2, 0.75] },
    { kind: "library", at: [X0, 9.3, Math.PI] },
    { kind: "collab", at: [-13.2, 8.2] },
    { kind: "games", at: [-12.2, 11.9, 0.15] },
    { kind: "printer", at: [X0 + 0.75, 3.4, HALF] },
    ...[[-10.6, -12.2, 0], [23.1, -1.2, 0], [-22.2, 1.2, 1], [-9, 1.2, 2], [5.6, -7.2, 2], [-9, 13, 1], [16, -1, 1]].map(([x, z, variant]) => ({ kind: "plant", at: [x, z], variant })),
  ],
  // Daniel, Priya and Maya round the three desks, Sofia at the pair, Kenji by the studio.
  desks: [
    { at: around(THREE_UP, 3, 0, REACH), who: 1, pair: 1 },
    { at: around(THREE_UP, 3, 1, REACH), who: 4, pair: 1 },
    { at: around(THREE_UP, 3, 2, REACH), who: 0, pair: -1 },
    { at: around(TWO_UP, 2, 0, 1.45), who: 2, pair: 1 },
    { at: around(TWO_UP, 2, 1, 1.45) },
    { at: [10.6 - 0.95, -3.1 + 1.02], raise: 0.3 },
    { at: [10.6 + 0.95, -3.1 + 1.02], raise: 0.3 },
    { at: [...toWorld(EDIT, 0, 1.1), EDIT[2]], who: 3, pair: 1 },
  ],
  // The huddle room: coloured side walls and a glass front with the door.
  obstacles: [...line(HUDDLE.x0, Z0, HUDDLE.x0, HUDDLE.z1, 0.5, 0.2), ...line(HUDDLE.x1, Z0, HUDDLE.x1, HUDDLE.z1, 0.5, 0.2), ...line(HUDDLE.door[1] + 0.15, HUDDLE.z1, HUDDLE.x1, HUDDLE.z1, 0.5, 0.2)],
  stops: { window: [[-19.4, -7.6, -22, -10.2, "sip"], [-21.6, 5.4, -23, 5.4, "sip"]] },

  opening: { at: [-1, 0, 0.6], dir: [0, 0.68, 0.73], half: 24, near: 11 },
  pan: { x0: -21, x1: 22, z0: -13, z1: 12 },
  areas: {
    desks: { from: [1.2, 8.5, 8.5], at: [1.2, 0.8, -3.8] },
    meeting: { from: [10.4, 7.6, 1.8], at: [10.4, 1, -9.4] },
    kitchen: { from: [-5.6, 6, 1.6], at: [-5.8, 1, -9.8] },
    studio: { from: [17.8, 6.5, 3.5], at: [18.4, 1, -8.2] },
    lounge: { from: [-13.8, 6.5, 6.5], at: [-17, 0.8, -4.4] },
    library: { from: [-11.5, 6, 18.5], at: [-19.6, 1, 9.2] },
  },

  build(p, THREE) {
    const { kit, R, strings, zone, slab, flat, wall, pane, glassDoor, lamp, sign, painting, logo, wallClock, mats, mug, book, cushion } = p;
    const { M, add, box, cyl, ball, shape, tube, plane } = kit;
    const paint = (c) => M(c, { roughness: 0.9, envMapIntensity: 0.2 });

    // ---------- the floor: polished concrete, bright carpets ----------
    zone((g) => {
      const concrete = terrazzo(THREE, R, "#c9c6c0", ["#c4c1bb", "#cecbc5", "#bfbcb6", "#d2cfc9"], 46, 900, [1 / 7, 1 / 7]);
      const out = L(-0.2);
      flat(add(slab(out, -0.004, 0.3), M(0xb7b3ab), 0, 0, 0, g));
      flat(add(slab(out, 0, 0.02), M(0xffffff, { map: concrete, roughness: 0.3, envMapIntensity: 0.45 }), 0, 0, 0, g));
    });
    /// A carpet cut to `poly`, its pattern `size` metres across.
    const carpet = (poly, kind, colours, size) =>
      zone((g) => {
        const map = pattern(THREE, R, kind, colours);
        map.wrapS = map.wrapT = THREE.RepeatWrapping;
        map.repeat.set(1 / size, 1 / size);
        flat(add(slab(poly, 0.022, 0.02), M(0xffffff, { map, roughness: 1, envMapIntensity: 0.1 }), 0, 0, 0, g));
      });
    const disc = (x, z, r, n = 48) => Array.from({ length: n }, (_, i) => [x + Math.cos((i / n) * 6.2832) * r, z + Math.sin((i / n) * 6.2832) * r]);
    carpet([[-3.6, -7.2], [5.6, -6.4], [6.4, -0.9], [-2.6, -0.5]], 2, ["#2f6fd2", "#3f7de0", "#5b95ee", "#2456ab", "#8db8f7"], 4);
    carpet([[HUDDLE.x0 + 0.15, Z0 + 0.1], [HUDDLE.x1 - 0.15, Z0 + 0.1], [HUDDLE.x1 - 0.15, HUDDLE.z1 - 0.1], [HUDDLE.x0 + 0.15, HUDDLE.z1 - 0.1]], 0, ["#2aa5a0", "#23918c", "#47bdb7", "#1f7f7b", "#f6bd3b"], 5);
    carpet(disc(-15.6, -4.2, 4.1), 1, ["#4aa96c", "#f6bd3b", "#ffffff", "#2f8a52", "#f0705a"], 4.5);
    carpet([[-22.2, 5.8], [-17.6, 5.4], [-17.2, 13.4], [-22.2, 13.4]], 1, ["#f6bd3b", "#ffffff", "#f0705a", "#e0a31f", "#3f7de0"], 4.5);
    carpet(disc(-13.4, 3.2, 3), 2, ["#e8604c", "#f0705a", "#f58d79", "#c94b39", "#fbb3a4"], 4);

    // ---------- the walls: a colour for each wing, and the tall glass corner ----------
    zone((g) => wall(g, X1 - X0 - CUT, [[7.2, 14], [28.6, 29.8], [32.2, 38.2]], paint(0xdfeafc)), [X0 + CUT, Z0]);
    zone((g) => wall(g, -Z0 + 0.1, [[4, 10.5]], paint(0xdfeafc)), [X1, Z0, -HALF]);
    zone((g) => wall(g, Z1 - Z0 - CUT, [[7.6, 11.4]], paint(0xfde3dc)), [X0, Z1, HALF]);
    // A bold band along the foot of each wing's wall.
    zone((g) => {
      const band = (w, x, z, ry, c) => box(w, 0.42, 0.03, paint(c), x, 0.33, z, ry ? kit.group(0, 0, 0, 0, g) : g, 0).rotation.set(0, ry, 0);
      band(X1 - X0 - CUT, (X0 + CUT + X1) / 2, Z0 + 0.03, 0, BLUE);
      band(-Z0, X1 - 0.03, Z0 / 2, HALF, BLUE);
      band(Z1 - Z0 - CUT, X0 + 0.03, (Z1 + Z0 + CUT) / 2, HALF, CORAL);
    });
    zone((g) => {
      const len = Math.hypot(CUT, CUT);
      const corner = kit.group(X0, 0, Z0 + CUT, Math.PI / 4, g);
      plane(len, TALL, mats.glass, len / 2, TALL / 2, 0, 0, corner).renderOrder = 1;
      for (let i = 0; i <= 6; i++) box(0.07, TALL, 0.12, M([BLUE, CORAL, YELLOW, GREEN][i % 4]), (len * i) / 6, TALL / 2, 0, corner, 0.01);
      for (const y of [0.04, 2.3, TALL - 0.04]) box(len, 0.07, 0.1, mats.white, len / 2, y, 0, corner, 0.01);
    });

    // ---------- the huddle room ----------
    zone((g) => {
      const deep = HUDDLE.z1 - Z0, mid = (Z0 + HUDDLE.z1) / 2, [d0, d1] = HUDDLE.door;
      box(0.14, 2.5, deep, paint(TEAL), HUDDLE.x0, 1.25, mid, g, 0.02);
      box(0.14, 2.5, deep, paint(TEAL), HUDDLE.x1, 1.25, mid, g, 0.02);
      pane(g, d1, HUDDLE.z1, HUDDLE.x1 - d1, 0, 3, 2.5);
      box(HUDDLE.x1 - HUDDLE.x0 + 0.14, 0.1, 0.14, M(YELLOW), HUDDLE.mid + 0.2, 2.52, HUDDLE.z1, g, 0.02);
    });
    sign(strings.meeting_room, "#1f7f7b", 1.5, 11.6, 2.2, HUDDLE.z1 + 0.06);

    // ---------- furniture only Campus has ----------
    const top = p.mats.deskTop, legs = mats.leg;
    /// A desk with rounded corners on splayed legs, `w` wide, its near edge towards +z.
    const wing = (g, w, d, high, edge) => {
      box(w, 0.034, d, top, 0, high - 0.017, 0, g, 0.015);
      box(w - 0.02, 0.012, d - 0.02, M(edge), 0, high - 0.04, 0, g, 0.004);
      for (const s of [-1, 1]) for (const z of [-1, 1]) tube([[s * (w / 2 - 0.22), high - 0.04, z * (d / 2 - 0.16)], [s * (w / 2 - 0.08), 0, z * (d / 2 - 0.05)]], 0.02, legs, g);
    };
    p.extend({
      cluster3(g) {
        for (let i = 0; i < 3; i++) {
          const [x, z, turn] = around([0, 0], 3, i, 0.98), d = kit.group(x, 0, z, turn, g);
          wing(d, 2.0, 0.82, 0.773, [YELLOW, CORAL, GREEN][i]);
          // A low felt screen behind the monitors.
          box(1.5, 0.34, 0.03, M([YELLOW, CORAL, GREEN][i], { roughness: 1 }), 0, 0.95, -0.42, d, 0.012);
        }
        cyl(0.62, 0.62, 0.034, top, 0, 0.756, 0, g, 6);
        cyl(0.07, 0.16, 0.74, legs, 0, 0.37, 0, g);
        for (let i = 0; i < 7; i++) ball(0.09, M(i % 2 ? 0x3f8f4c : 0x5aa862), Math.cos(i * 2.4) * 0.12, 0.92 + (i % 3) * 0.05, Math.sin(i * 2.4) * 0.12, g);
        cyl(0.13, 0.1, 0.13, M(YELLOW), 0, 0.84, 0, g);
      },
      cluster2(g) {
        for (const s of [0, 1]) wing(kit.group(0, 0, s ? -0.42 : 0.42, s * Math.PI, g), 2.1, 0.82, 0.773, s ? BLUE : YELLOW);
        box(1.9, 0.36, 0.035, M(CORAL, { roughness: 1 }), 0, 0.96, 0, g);
      },
      // Two standing places at a tall white table.
      standDesk(g) {
        wing(g, 3.7, 0.9, 1.073, GREEN);
        box(3.4, 0.04, 0.04, legs, 0, 0.3, -0.2, g, 0.01);
      },
      beanbags(g) {
        for (const [x, z, c, turn] of [[-1.3, 0, CORAL, -1.87], [1.3, 0.1, BLUE, 1.8], [0, -1.5, YELLOW, Math.PI]]) {
          const b = kit.group(x, 0, z, turn, g), m = M(c, { roughness: 0.95, envMapIntensity: 0.2 });
          shape([[0, 0.44, 0.42], [0.08, 0.53, 0.52], [0.22, 0.54, 0.53], [0.34, 0.46, 0.45, 0, 0.04], [0.42, 0.34, 0.34, 0, 0.12]], m, 0, 0, 0, b, 32, 2.2);
          shape([[0.2, 0.4, 0.2, 0, 0.32], [0.48, 0.36, 0.16, 0, 0.38], [0.72, 0.24, 0.11, 0, 0.44], [0.84, 0.08, 0.05, 0, 0.47]], m, 0, 0, 0, b, 28);
        }
        cyl(0.36, 0.36, 0.04, mats.white, 0, 0.38, 0.35, g, 36);
        cyl(0.14, 0.24, 0.36, M(YELLOW), 0, 0.18, 0.35, g);
        mug(g, 0.12, 0.4, 0.3, GREEN);
        book(g, 0.22, 0.16, CORAL, -0.1, 0.417, 0.42, 0.5);
      },
      // A bench hung by ropes from its own frame.
      swing(g) {
        const wood = mats.oak, rope = M(0xe9dcc0, { roughness: 1 });
        for (const s of [-1, 1]) {
          for (const z of [-0.55, 0.55]) tube([[s * 1.15, 2.45, 0], [s * 1.15, 0, z]], 0.045, M(YELLOW), g);
          tube([[s * 0.72, 2.45, 0], [s * 0.72, 0.42, 0.2]], 0.012, rope, g);
          tube([[s * 0.72, 2.45, 0], [s * 0.72, 0.42, -0.2]], 0.012, rope, g);
        }
        cyl(0.05, 0.05, 2.5, M(YELLOW), 0, 2.45, 0, g).rotation.z = HALF;
        box(1.5, 0.05, 0.52, wood, 0, 0.4, 0, g, 0.015);
        cushion(g, 1.4, 0.1, 0.48, M(CORAL, { roughness: 1 }), 0, 0.46, 0);
        const back = kit.group(0, 0.68, -0.26, 0, g);
        box(1.5, 0.4, 0.04, wood, 0, 0, 0, back, 0.015);
      },
      // Table football.
      games(g) {
        const wood = M(BLUE, { roughness: 0.5 });
        box(1.5, 0.05, 0.8, M(0x3f9f57), 0, 0.78, 0, g, 0);
        for (const s of [-1, 1]) {
          box(1.6, 0.26, 0.05, wood, 0, 0.84, s * 0.42, g, 0.01);
          box(0.05, 0.26, 0.86, wood, s * 0.79, 0.84, 0, g, 0.01);
          for (const z of [-1, 1]) box(0.09, 0.78, 0.09, mats.white, s * 0.7, 0.39, z * 0.34, g, 0.01);
        }
        for (let i = 0; i < 6; i++) {
          const x = -0.62 + i * 0.25, red = i % 2;
          cyl(0.009, 0.009, 1.3, mats.chrome, x, 0.9, red ? 0.12 : -0.12, g).rotation.x = HALF;
          cyl(0.018, 0.018, 0.13, mats.black, x, 0.9, red ? 0.82 : -0.82, g).rotation.x = HALF;
          for (let k = -1; k <= 1; k++) box(0.03, 0.11, 0.035, M(red ? CORAL : YELLOW), x, 0.875, k * 0.24, g, 0.006);
        }
        box(1.44, 0.003, 0.012, mats.white, 0, 0.807, 0, g, 0).rotation.y = HALF * 0;
      },
      // The indoor tree in a round bright planter with a seat about it.
      tree(g) {
        shape([[0, 0.95, 0.95], [0.4, 1.05, 1.05], [0.44, 1.05, 1.05], [0.45, 0.72, 0.72]], M(BLUE, { roughness: 0.6 }), 0, 0, 0, g, 48);
        cyl(0.72, 0.72, 0.02, M(0x4a3a2c, { roughness: 1 }), 0, 0.45, 0, g, 40);
        tube([[0, 0.4, 0], [0.06, 1.3, 0.03], [-0.03, 2.2, -0.02], [0.02, 3.0, 0]], 0.075, M(0x8a6a4a, { roughness: 1 }), g);
        const greens = [0x4d9a50, 0x67b060, 0x3a8446].map((c) => M(c, { roughness: 0.65, side: THREE.DoubleSide })), leaf = new THREE.PlaneGeometry(0.13, 0.26);
        for (const [cx, cy, cz, r] of [[0, 3.3, 0, 0.95], [0.7, 2.9, 0.3, 0.65], [-0.65, 2.95, 0.35, 0.65], [0.05, 2.8, -0.75, 0.65]]) {
          for (let i = 0; i < 200 * r; i++) {
            const a = R() * 6.283, b = Math.acos(R() * 2 - 1), d = r * (0.6 + R() * 0.4);
            add(leaf.clone(), greens[i % 3], cx + Math.sin(b) * Math.cos(a) * d, cy + Math.cos(b) * d * 0.8, cz + Math.sin(b) * Math.sin(a) * d, g).rotation.set(R() * 3, R() * 6.3, R() * 3);
          }
        }
      },
    });

    // ---------- lights, signs, pictures and the clock ----------
    zone((g) => {
      // Coloured globes over the desks.
      for (const [x, z, c] of [[-0.4, -4.8, YELLOW], [1.4, -3.2, CORAL], [2.8, -4.9, GREEN]]) {
        flat(cyl(0.005, 0.005, H - 2.6, mats.black, x, (H + 2.6) / 2, z, g, 5));
        flat(ball(0.17, M(c, { emissive: c, emissiveIntensity: 0.35, roughness: 0.4 }), x, 2.5, z, g));
      }
    });
    sign(strings.kitchen, "#2456ab", 1.3, -5.6, 3.2, Z0 + 0.04);
    sign(strings.studio, "#c94b39", 1.3, 18.6, 3.22, Z0 + 0.04);
    sign(strings.library, "#d08e12", 1.3, X0 + 0.04, 2.85, 9.3, HALF);
    painting(1, 2.2 - 0.2, 2.1, Z0 + 0.03, 0.9, 1.1);
    painting(4, X1 - 0.03, 1.9, -11.2, 1.3, 1.0, -HALF);
    logo(X0 + 0.04, 2.3, -3.9 + 1.2, HALF);
    return wallClock(-9.9, 2.6, Z0 + 0.04);
  },

  landscape: {
    haze: 0xeef0ea,
    sky: ["#4f9be6", "#9ccdf2"],
    ground: [0x7fb257, 0x93c167, 0xaecb82, 0xddcfa6],
    stone: 0xd9d3c7,
    flowers: [0xf0705a, 0xf6bd3b, 0xffffff, 0xb98be0],
    // Level lawns near the building; golden hills far off.
    land: (x, z, far, away) => step(16, 50, away) * 1.1 * Math.sin(x / 19) * Math.cos(z / 23) + step(100, 270, far) * (20 + 20 * Math.sin(x / 64 + 2) * Math.cos(z / 71)),
    plant({ put, tree, scatter, R, noise }) {
      const front = (x, z) => z > MID - 2 && Math.abs(x) < 34 && z < 66;
      const path = (x, z) => PATHS.some((line) => near(line, x, z) < 2.1);
      scatter(420, 74, (x, z, water, away) => {
        if (away < 7 || front(x, z) || path(x, z) || noise(x / 15, z / 15 + 40) < 0.42) return;
        tree(x, z, water, () => [R() < 0.5 ? "pine" : "oak", 0.75 + R() * 0.45], 6);
      });
      scatter(420, 60, (x, z, water, away) => {
        if (away > 2.2 && !path(x, z) && noise(x / 6 + 20, z / 6) > 0.62) put("shrub", x, z, 0.5 + R() * 0.5, water);
      });
      scatter(2600, 56, (x, z, water, away) => {
        if (path(x, z)) return;
        if (noise(x / 6, z / 6 + 11) > 0.62) put("tuft", x, z, 0.2 + R() * 0.2, water);
        if (away < 4.5 && noise(x / 4 + 50, z / 4) > 0.5) put("flower", x, z, 0.3 + R() * 0.2, water);
      });
      scatter(1500, 270, (x, z, water) => {
        if (Math.hypot(x, z) > 92 && noise(x / 40, z / 40 + 8) > 0.5) put(R() < 0.5 ? "farPine" : "farOak", x, z, 0.9 + R() * 0.7, water);
      });
    },
    extras({ THREE, root, heightAt, R }) {
      const paving = new THREE.MeshLambertMaterial({ color: 0xe3d9c6 });
      for (const course of PATHS) root.add(ribbon(THREE, course, 1.5, heightAt, paving));
      palms(THREE, root, heightAt, R);
      bicycles(THREE, root, heightAt);
    },
  },
};

function step(a, b, v) {
  const t = Math.max(0, Math.min(1, (v - a) / (b - a)));
  return t * t * (3 - 2 * t);
}

/// The paths' centre lines.
const PATHS = [
  [[-80, -30], [-46, -26], [-22, -19], [4, -20], [30, -21], [52, -30], [85, -52]],
  [[4, -20], [8, -34], [-2, -52], [6, -85]],
  [[30, -21], [31, -6], [27, 8], [10, 16], [2, 34], [6, 80]],
  [[-1, 1.45], [0.6, 6], [10, 16]],
];
/// Metres from `(x, z)` to a path's line.
function near(course, x, z) {
  let best = Infinity;
  for (let i = 1; i < course.length; i++) {
    const [ax, az] = course[i - 1], [bx, bz] = course[i], dx = bx - ax, dz = bz - az;
    const t = Math.max(0, Math.min(1, ((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz)));
    best = Math.min(best, Math.hypot(x - ax - dx * t, z - az - dz * t));
  }
  return best;
}
/// A paved strip along `course`, laid on the ground.
function ribbon(THREE, course, half, heightAt, material) {
  const pts = new THREE.CatmullRomCurve3(course.map(([x, z]) => new THREE.Vector3(x, 0, z))).getSpacedPoints(120);
  const pos = [], idx = [];
  pts.forEach((p, i) => {
    const a = pts[Math.max(0, i - 1)], b = pts[Math.min(pts.length - 1, i + 1)], len = Math.hypot(b.x - a.x, b.z - a.z);
    for (const s of [1, -1]) {
      const x = p.x + ((b.z - a.z) / len) * half * s, z = p.z - ((b.x - a.x) / len) * half * s;
      pos.push(x, heightAt(x, z) + 0.05, z);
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
/// Tall palms in loose rows: a ringed trunk under a crown of drooping fronds.
function palms(THREE, root, heightAt, R) {
  const at = [[-29, -9], [-30, 2], [-29, 12], [-14, -23.5], [-5, -24], [13, -24.5], [22, -25], [35, -14], [36, -2], [-38, -20], [44, -20], [-24, -27], [33, 13]];
  const trunk = new THREE.CylinderGeometry(0.13, 0.22, 7, 9, 10), t = trunk.attributes.position;
  for (let i = 0; i < t.count; i++) {
    const y = t.getY(i) / 7 + 0.5;
    t.setXYZ(i, t.getX(i) * (1 + 0.12 * (Math.round(y * 10) % 2)) + y * y * 0.5, y * 7, t.getZ(i));
  }
  trunk.computeVertexNormals();
  const pos = [], idx = [], N = 7;
  for (let f = 0; f < 17; f++) {
    const a = f * 2.4, rise = 0.95 - (f % 4) * 0.42, len = 2.5, c = Math.cos(a), s = Math.sin(a), base = pos.length / 3;
    for (let i = 0; i <= N; i++) {
      const u = i / N, out = u * len * 0.9, y = 7 + rise * u * 1.3 - u * u * 1.9, w = 0.34 * Math.sin(Math.PI * Math.min(1, u * 0.93 + 0.07));
      for (const e of [-1, 0, 1]) pos.push(0.5 + c * out - s * e * w, y - Math.abs(e) * w * 0.55, s * out + c * e * w);
      if (i) for (const e of [0, 1]) {
        const q = base + (i - 1) * 3 + e;
        idx.push(q, q + 3, q + 1, q + 1, q + 3, q + 4);
      }
    }
  }
  const crown = new THREE.BufferGeometry();
  crown.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
  crown.setIndex(idx);
  crown.computeVertexNormals();
  const place = (geometry, material) => {
    const m = new THREE.InstancedMesh(geometry, material, at.length), turn = new THREE.Quaternion(), up = new THREE.Vector3(0, 1, 0);
    at.forEach(([x, z], i) => {
      const k = 0.85 + ((i * 7) % 5) * 0.08;
      m.setMatrixAt(i, new THREE.Matrix4().compose(new THREE.Vector3(x, heightAt(x, z) - 0.05, z), turn.setFromAxisAngle(up, i * 1.7), new THREE.Vector3(k, k, k)));
    });
    root.add(m);
  };
  place(trunk, new THREE.MeshLambertMaterial({ color: 0xa98c69 }));
  place(crown, new THREE.MeshLambertMaterial({ color: 0x5f9a4c, side: THREE.DoubleSide }));
}
/// Bright bicycles in a rack in front of the back wing.
function bicycles(THREE, root, heightAt) {
  const colours = [0x3f7de0, 0xf0705a, 0xf6bd3b, 0x45a567, 0x3f7de0, 0xf6bd3b], steel = new THREE.MeshLambertMaterial({ color: 0xb9bec5 }), dark = new THREE.MeshLambertMaterial({ color: 0x2b2f36 });
  const rod = (a, b, r, m, g) => {
    const from = new THREE.Vector3(...a), to = new THREE.Vector3(...b), mesh = new THREE.Mesh(new THREE.CylinderGeometry(r, r, from.distanceTo(to), 6), m);
    mesh.position.copy(from).add(to).multiplyScalar(0.5);
    mesh.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), to.sub(from).normalize());
    g.add(mesh);
  };
  colours.forEach((c, i) => {
    const x = 13 + i * 1.05, z = 4.6, g = new THREE.Group(), paint = new THREE.MeshLambertMaterial({ color: c });
    g.position.set(x, heightAt(x, z) + 0.02, z);
    g.rotation.y = 0.35;
    for (const s of [-1, 1]) {
      const wheel = new THREE.Mesh(new THREE.TorusGeometry(0.33, 0.025, 6, 22), dark);
      wheel.position.set(0, 0.35, s * 0.52);
      wheel.rotation.y = Math.PI / 2;
      g.add(wheel);
      rod([-0.06, 0.35, s * 0.52], [0.06, 0.35, s * 0.52], 0.03, steel, g);
    }
    rod([0, 0.35, 0.52], [0, 0.36, 0.05], 0.018, paint, g);
    rod([0, 0.36, 0.05], [0, 0.82, 0.2], 0.02, paint, g);
    rod([0, 0.36, 0.05], [0, 0.78, -0.36], 0.024, paint, g);
    rod([0, 0.76, 0.18], [0, 0.8, -0.34], 0.02, paint, g);
    rod([0, 0.35, 0.52], [0, 0.76, 0.18], 0.014, paint, g);
    rod([0, 0.35, -0.52], [0, 0.95, -0.34], 0.018, paint, g);
    rod([-0.25, 0.97, -0.34], [0.25, 0.97, -0.34], 0.016, dark, g);
    const saddle = new THREE.Mesh(new THREE.BoxGeometry(0.13, 0.05, 0.26), dark);
    saddle.position.set(0, 0.86, 0.22);
    g.add(saddle);
    root.add(g);
    rod([x + 0.35, 0 - 0.25, z + 0.55], [x + 0.35, 0.45, z + 0.55], 0.025, steel, root);
  });
  rod([12.8, 0.45, 5.15], [19.2, 0.45, 5.15], 0.03, steel, root);
}
