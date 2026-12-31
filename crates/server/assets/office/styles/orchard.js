// Orchard: a slice of a ring. Full-height curved glass looks out at the back over rows of fruit
// trees and a round pond; the inner side is cut away towards the camera. Pale stone, light oak,
// white and grey, and two long shared tables that follow the curve. Places are given on the ring:
// `on(r, a)` is `r` metres from its centre at the angle `a`, facing the centre.

const V = new URL(import.meta.url).search.replace(/&?try=\d+/, "");
const [{ toWorld }, { terrazzo }] = await Promise.all([import("../floor.js" + V), import("../kit.js" + V)]);

const CZ = 40, OUT = 52, IN = 29.6, END = 0.5, H = 3.6, HALF = Math.PI / 2;
const on = (r, a, turn = 0) => [r * Math.sin(a), CZ - r * Math.cos(a), turn - a];
const pt = (r, a) => on(r, a).slice(0, 2);
/// `n` steps along the ring at `r` from `a0` to `a1`.
const arc = (r, a0, a1, n = Math.max(2, Math.ceil(Math.abs(a1 - a0) * 40))) => Array.from({ length: n + 1 }, (_, i) => pt(r, a0 + ((a1 - a0) * i) / n));
/// The piece of ring between two radii and two angles, as a polygon.
const sector = (r0, r1, a0, a1) => [...arc(r1, a0, a1), ...arc(r0, a1, a0)];

/// The meeting room: its glass front at `r`, from the end wall to `side`, with a gap for the door.
const ROOM = { r: 43.6, side: -0.235, door: [-0.3, -0.25] };
const TABLES = [{ r: 39.6, a: -0.2 }, { r: 39.6, a: 0.085 }], TABLE = { half: 3.75, deep: 1.6, step: 2.42 };
const EDIT = on(42.7, 0.33);

const alongArc = (r, a0, a1, step, radius) => {
  const n = Math.ceil(((a1 - a0) * r) / step);
  return arc(r, a0, a1, n).map(([x, z]) => [x, z, radius]);
};
const alongRadius = (a, r0, r1, step, radius) => {
  const n = Math.ceil((r1 - r0) / step);
  return Array.from({ length: n + 1 }, (_, i) => [...pt(r0 + ((r1 - r0) * i) / n, a), radius]);
};
/// A point `d` metres along a long table's curve, and `out` from its middle towards the centre, in
/// the table's own frame.
const curve = (r, d, out = 0) => [(r - out) * Math.sin(d / r), r - (r - out) * Math.cos(d / r)];

/// Three places on each side of table `t`; `who` as in `podDesks`, back row first.
const tableDesks = (t, who) =>
  [1, -1].flatMap((back, row) =>
    [-1, 0, 1].map((i, k) => {
      const d = who[row * 3 + k], a = t.a + (i * TABLE.step) / t.r;
      return { at: on(t.r + back * 1.45, a, back > 0 ? Math.PI : 0), bare: true, ...(d && { who: d[0], pair: d[1] }) };
    }),
  );

export default {
  id: "orchard",
  height: H,
  footprint: sector(IN, OUT, -END, END),
  terrace: sector(IN - 1.6, OUT + 3.4, -END - 0.06, END + 0.06),
  outline: sector(IN + 0.4, OUT - 0.4, -END + 0.009, END - 0.009),
  look: {
    wall: 0xf6f5f2, frame: 0xc9cdd2, oak: [35, 40, 74], walnut: [34, 34, 68], desk: [35, 42, 75], steel: 0xe4e6e9,
    cabinet: 0xf1f1ef, cabinetInside: 0xcfcfcc, machine: 0xd3d6da, pendant: 0xf6f6f4, stool: 0xdcc19a,
    booth: [0xeceae6, 0xb9bdc2], meetingChair: 0xd5d6d8, bench: 0xe2dfd8,
    sofa: 0xd9d4ca, cushions: [0xa3a5a8, 0x59606a], armchair: 0xc4bdb1, reading: 0x9aa0a7,
    chair: [0xe7e8ea, 0xf3f4f5], pots: [0xf4f3f0, 0xe2e0db, 0xd4d1ca],
  },
  // Plain clothes in black, white, grey and navy.
  clothes: {
    E1: { shirt: 0x1f2126, top: "crew", pants: 0x33363d, shoes: 0xf0f0ee, strap: 0xdcdee2 },
    E2: { shirt: 0xf2f2f0, top: "tee", pants: 0x27344c, shoes: 0xf0f0ee, strap: 0x3a3f48 },
    E3: { shirt: 0x969ba2, top: "crew", pants: 0x1f2126, shoes: 0xf0f0ee, strap: 0xdcdee2 },
    E4: { shirt: 0x22314d, top: "tee", pants: 0x5b6068, shoes: 0xf0f0ee, strap: 0xdcdee2 },
    E5: { shirt: 0xe9e9ea, top: "crew", pants: 0x22314d, shoes: 0x1f2126, strap: 0x3a3f48 },
  },
  lights: { sky: [0xf4f8ff, 1.55], ground: 0xdfe0dc, key: [0xfffaf2, 2.0], fill: [0xf2f5ff, 0.7], shadow: { left: -29, right: 29, top: 20, bottom: -20 } },

  plans: {
    longTable: { obstacles: [-3, -2, -1, 0, 1, 2, 3].map((d) => [...curve(TABLES[0].r, d), 0.95]) },
    roundTable: {
      obstacles: [[0, 0, 1.65]],
      stops: { standup: [0, 1, 2, 3, 4, 5].map((i) => [Math.sin(i * 1.047 + 0.52) * 2.15, Math.cos(i * 1.047 + 0.52) * 2.15, 0, 0, "stand"]) },
    },
    tree: { obstacles: [[0, 0, 1.25, "bench"]] },
  },
  pieces: [
    ...TABLES.map((t) => ({ kind: "longTable", at: on(t.r, t.a) })),
    { kind: "roundTable", at: on(46.9, -0.372) },
    { kind: "board", at: on(51.1, -0.372) },
    { kind: "whiteboard", at: on(47.6, -END + 0.001, HALF) },
    { kind: "tv", at: on(43.8, 0.125) },
    { kind: "counter", at: on(51.35, -0.035) },
    { kind: "highTable", at: on(46.9, -0.06) },
    { kind: "cooler", at: on(50.6, 0.105) },
    { kind: "booth", at: on(51.3, 0.165) },
    { kind: "studio", at: on(51.2, 0.33) },
    { kind: "editDesk", at: EDIT },
    { kind: "lounge", at: on(35.2, -END) },
    { kind: "library", at: on(38.2, END) },
    { kind: "printer", at: on(45.6, END - 0.7 / 45.6, -HALF) },
    { kind: "collab", at: on(33.2, 0.04) },
    { kind: "tree", at: on(35.4, -0.19) },
    ...[[41.8, -0.47, 0], [50.4, -0.2, 0], [31.4, 0.42, 2], [50.6, 0.45, 0], [36, 0.24, 2]].map(([r, a, variant]) => ({ kind: "plant", at: on(r, a), variant })),
  ],
  desks: [...tableDesks(TABLES[0], [[0, 1], null, [1, 1]]), ...tableDesks(TABLES[1], [null, [4, 1], null, [2, 1]]), { at: [...toWorld(EDIT, 0, 1.1), EDIT[2]], who: 3, pair: 1 }],
  obstacles: [...alongArc(ROOM.r, -END, ROOM.door[0] - 0.004, 0.5, 0.2), ...alongRadius(ROOM.side, ROOM.r, OUT, 0.5, 0.2)],
  stops: { window: [[...pt(51, 0.225), ...pt(56, 0.225), "sip"], [...pt(51, 0.255), ...pt(56, 0.255), "sip"]] },

  opening: { at: [0, 0, -0.4], dir: [0, 0.66, 0.75], half: 23.5, near: 6 },
  pan: { x0: -22, x1: 22, z0: -12, z1: 12 },
  areas: {
    desks: { from: [-1.5, 9.5, 15.5], at: [-1.5, 0.8, 1.4] },
    meeting: { from: [-13.2, 7.5, 5.5], at: [-16.7, 1, -4] },
    kitchen: { from: [-2.4, 6, 2.6], at: [-2.6, 1, -8.6] },
    studio: { from: [12.8, 6.5, 6], at: [16.2, 1, -5.6] },
    lounge: { from: [-5.5, 6, 18], at: [-13.5, 0.6, 9] },
    library: { from: [6.5, 5.5, 14.5], at: [16.4, 1, 6.6] },
  },

  build(p, THREE) {
    const { kit, R, strings, zone, slab, flat, lamp, sign, logo, wallClock, mats, mug } = p;
    const { M, add, box, cyl, shape, tube, plane } = kit;
    const white = M(0xf4f3f0, { roughness: 0.6 }), alu = M(0xd9dce0, { roughness: 0.35, metalness: 0.6 });
    /// A curved wall, rail or canopy: the ring between two radii, from `y0` to `y1`.
    const ring = (g, r0, r1, a0, a1, y0, y1, mat) => add(slab(sector(r0, r1, a0, a1), y1, y1 - y0), mat, 0, 0, 0, g);
    /// A sheet of curved glass.
    const sheet = (g, r, a0, a1, y0, y1, mat) => {
      const m = add(new THREE.CylinderGeometry(r, r, y1 - y0, Math.ceil((a1 - a0) * 60), 1, true, Math.PI - a1, a1 - a0), mat, 0, (y0 + y1) / 2, CZ, g);
      m.castShadow = false;
      m.renderOrder = 1;
      return m;
    };
    const glass = M(0xe4f1f8, { transparent: true, opacity: 0.13, roughness: 0.04, metalness: 0.1, depthWrite: false, envMapIntensity: 1, side: THREE.DoubleSide });

    // ---------- the floor: one sweep of pale terrazzo, cut like a slab ----------
    zone((g) => {
      const stone = terrazzo(THREE, R, "#d8d4cc", ["#cbc6bb", "#e8e5df", "#bdb9b0", "#d3c7b4", "#b9bcbe"], 7, 4200, [1 / 3.2, 1 / 3.2]);
      flat(ring(g, IN, OUT + 0.2, -END, END, -0.3, -0.004, M(0xd6d3cc)));
      flat(ring(g, IN, OUT + 0.2, -END, END, -0.02, 0, M(0xffffff, { map: stone, roughness: 0.32, envMapIntensity: 0.4 })));
    });
    // The one rug: undyed wool, round, in the lounge.
    zone((g) => {
      const wool = M(0xffffff, { map: p.carpet("#e4ddcf", [3, 3]), roughness: 1, envMapIntensity: 0.1 });
      flat(cyl(2.9, 2.9, 0.022, wool, 2.8, 0.012, 0.3, g, 64));
    }, on(35.2, -END));

    // ---------- the shell: curved glass, the end walls, a thin white canopy ----------
    const BAYS = 16;
    zone((g) => {
      for (let i = 0; i < BAYS; i++) sheet(g, OUT, -END + (2 * END * i) / BAYS, -END + (2 * END * (i + 1)) / BAYS, 0.05, H, glass);
      flat(ring(g, OUT - 0.06, OUT + 0.06, -END, END, 0, 0.06, alu));
      ring(g, OUT - 0.05, OUT + 0.05, -END, END, H - 0.05, H, alu);
      // Slim fins between the panes.
      for (let i = 1; i < BAYS; i++) box(0.035, H, 0.16, alu, 0, H / 2, 0, kit.group(...((q) => [q[0], 0, q[1], q[2]])(on(OUT, -END + (2 * END * i) / BAYS)), g), 0.006);
    });
    zone((g) => {
      flat(ring(g, OUT - 0.5, OUT + 2.6, -END - 0.04, END + 0.04, H + 0.02, H + 0.16, white));
      flat(ring(g, OUT + 2.6, OUT + 2.72, -END - 0.04, END + 0.04, H - 0.02, H + 0.2, alu));
    });
    for (const s of [-1, 1]) {
      const wall = [pt(IN + 1.4, s * END), pt(OUT, s * END), pt(OUT, s * (END + 0.0045)), pt(IN + 1.4, s * (END + 0.0045))];
      zone((g) => {
        add(slab(s < 0 ? wall : [...wall].reverse(), H, H), mats.plaster, 0, 0, 0, g);
      });
    }

    // ---------- the meeting room: curved glass with an open doorway, an oak wall for the screen ----------
    zone((g) => {
      const [d0, d1] = ROOM.door, front = [-END, d0];
      sheet(g, ROOM.r, ...front, 0.05, H, glass);
      sheet(g, ROOM.r, ...front, 1.3, 1.6, M(0xffffff, { transparent: true, opacity: 0.3, depthWrite: false, side: THREE.DoubleSide }));
      sheet(g, ROOM.r, d1, ROOM.side, 0.05, H, glass);
      for (const [a, b] of [front, [d1, ROOM.side]]) flat(ring(g, ROOM.r - 0.03, ROOM.r + 0.03, a, b, 0, 0.05, alu));
      ring(g, ROOM.r - 0.03, ROOM.r + 0.03, -END, ROOM.side, H - 0.05, H, alu);
      for (const a of [d0, d1, ROOM.side]) cyl(0.025, 0.025, H, alu, pt(ROOM.r, a)[0], H / 2, pt(ROOM.r, a)[1], g);
      const side = kit.group(...((q) => [q[0], 0, q[1], q[2] + HALF])(on(ROOM.r, ROOM.side)), g), len = OUT - ROOM.r;
      plane(len, H, glass, len / 2, H / 2, 0, 0, side).renderOrder = 1;
      for (const y of [0.025, H - 0.025]) box(len, 0.05, 0.05, alu, len / 2, y, 0, side, 0.006);
    });
    zone((g) => box(5.2, 2.95, 0.12, mats.oak, 0, 1.475, -0.07, g, 0.02), on(51.1, -0.372));
    sign(strings.meeting_room, "#8b9097", 1.4, ...((q) => [q[0], H - 0.3, q[1], q[2]])(on(ROOM.r - 0.06, -0.4)));

    // ---------- furniture only Orchard has ----------
    p.extend({
      // One curved oak top on slab legs, a slim screen along the middle.
      longTable(g) {
        const r = TABLES[0].r, half = TABLE.half, w = TABLE.deep / 2;
        const band = (o0, o1, h = half) => {
          const n = 24, at = (i) => -h + (2 * h * i) / n, row = (o) => Array.from({ length: n + 1 }, (_, i) => curve(r, at(i), o));
          return [...row(o0), ...row(o1).reverse()];
        };
        add(slab(band(-w, w), 0.773, 0.045), M(0xffffff, { map: woodInMetres, roughness: 0.45 }), 0, 0, 0, g);
        add(slab(band(-0.012, 0.012, half - 0.15), 1.1, 0.32), M(0xe9e8e4, { roughness: 1 }), 0, 0, 0, g);
        add(slab(band(-0.12, 0.12, half - 0.4), 0.66, 0.05), alu, 0, 0, 0, g);
        for (const d of [-half + 0.35, 0, half - 0.35]) {
          const [x, z] = curve(r, d), leg = kit.group(x, 0, z, -d / r, g);
          box(0.06, 0.72, TABLE.deep - 0.3, white, 0, 0.36, 0, leg, 0.02);
        }
      },
      roundTable(g) {
        shape([[0, 1.12, 1.12], [0.012, 1.15, 1.15], [0.04, 1.15, 1.15], [0.05, 1.12, 1.12]], mats.oak, 0, 0.725, 0, g, 64);
        shape([[0, 0.5, 0.5], [0.03, 0.46, 0.46], [0.12, 0.16, 0.16], [0.6, 0.12, 0.12], [0.73, 0.3, 0.3]], white, 0, 0, 0, g, 40);
        shape([[0, 0.12, 0.12], [0.02, 0.11, 0.11], [0.045, 0.05, 0.05]], mats.black, 0, 0.775, 0, g);
        const cloth = M(p.look.meetingChair, { roughness: 0.95 });
        for (let i = 0; i < 6; i++) {
          const c = kit.group(Math.sin(i * 1.047) * 1.3, 0, Math.cos(i * 1.047) * 1.3, i * 1.047, g);
          shape([[0, 0.22, 0.2], [0.03, 0.26, 0.25], [0.07, 0.25, 0.24], [0.085, 0.2, 0.19]], cloth, 0, 0.4, 0, c, 28, 3.2);
          shape([[0, 0.19, 0.02], [0.12, 0.24, 0.03, 0, -0.01], [0.34, 0.24, 0.028, 0, 0.02], [0.45, 0.18, 0.016, 0, 0.04]], cloth, 0, 0.5, 0.24, c, 28, 3);
          for (const sx of [-1, 1]) for (const sz of [-1, 1]) tube([[sx * 0.14, 0.41, sz * 0.13], [sx * 0.21, 0, sz * 0.21]], 0.013, mats.oak, c);
          if (i % 2) mug(g, Math.sin(i * 1.047 + 0.25) * 0.8, 0.775, Math.cos(i * 1.047 + 0.25) * 0.8);
        }
        lamp(g, 1.6, 0, 2.7, 0);
      },
      // A tree growing through the floor, with a round oak bench about its bed.
      tree(g) {
        shape([[0, 0.78, 0.78], [0.42, 0.78, 0.78], [0.43, 0.7, 0.7]], white, 0, 0, 0, g, 48);
        cyl(0.7, 0.7, 0.02, M(0x4a3a2c, { roughness: 1 }), 0, 0.43, 0, g, 40);
        const seat = new THREE.RingGeometry(0.8, 1.2, 56);
        for (const [y, up] of [[0.45, -1], [0.41, 1]]) add(seat.clone(), mats.oak, 0, y, 0, g).rotation.x = (up * Math.PI) / 2;
        add(new THREE.CylinderGeometry(1.2, 1.2, 0.04, 56, 1, true), mats.oak, 0, 0.43, 0, g);
        for (let i = 0; i < 8; i++) box(0.05, 0.41, 0.05, white, Math.cos(i * 0.785) * 1.05, 0.205, Math.sin(i * 0.785) * 1.05, g, 0.01);
        const bark = M(0x8d7a66, { roughness: 1 }), R2 = R;
        const limbs = [[0, 0, 0.055], [0.55, 0.35, 0.028], [-0.5, 0.4, 0.028], [0.1, -0.6, 0.028], [-0.25, -0.35, 0.022], [0.35, 0.6, 0.022]];
        for (const [x, z, r] of limbs) tube([[x * 0.05, 0.4, z * 0.05], [x * 0.1, 1.3, z * 0.1], [x * 0.55, 2.0, z * 0.55], [x, 2.6, z]], r, bark, g);
        const greens = [0x7f9b72, 0x93ad83, 0x6c8a63].map((c) => M(c, { roughness: 0.7, side: THREE.DoubleSide }));
        const leaf = new THREE.PlaneGeometry(0.075, 0.2);
        for (const [cx, cy, cz, r] of [[0, 2.85, 0, 0.75], [0.6, 2.55, 0.35, 0.55], [-0.55, 2.6, 0.4, 0.55], [0.1, 2.5, -0.65, 0.55], [-0.4, 2.4, -0.4, 0.45]]) {
          for (let i = 0; i < 230 * r; i++) {
            const a = R2() * 6.283, b = Math.acos(R2() * 2 - 1), d = r * (0.6 + R2() * 0.4);
            const m = add(leaf.clone(), greens[i % 3], cx + Math.sin(b) * Math.cos(a) * d, cy + Math.cos(b) * d * 0.8, cz + Math.sin(b) * Math.sin(a) * d, g);
            m.rotation.set(R2() * 3, R2() * 6.3, R2() * 3);
          }
        }
      },
    });
    const woodInMetres = (() => {
      const t = mats.oak.map.clone();
      t.repeat.set(0.35, 0.7);
      t.wrapS = t.wrapT = THREE.RepeatWrapping;
      t.needsUpdate = true;
      return t;
    })();

    // ---------- signs, the name and the clock ----------
    const upright = (q, y) => [q[0], y, q[1], q[2]];
    sign(strings.library, "#a89a83", 1.3, ...upright(on(38.2, END - 0.0012, -HALF), 2.85));
    logo(...upright(on(34, END - 0.0014, -HALF).with(0, on(43.4, END - 0.0012)[0]).with(1, on(43.4, END - 0.0012)[1]), 2.2));
    return wallClock(...upright(on(40.6, -END + 0.0012, HALF), 2.5));
  },

  landscape: {
    haze: 0xe9f0f3,
    sky: ["#7db4e4", "#b9d8ef"],
    ground: [0x7da267, 0x92b67a, 0xb0c794, 0xd9d2bd],
    stone: 0xe6e3dc,
    flowers: [0xffffff, 0xffffff, 0xf7e9a8, 0xf3d3dc],
    ponds: [[19, -36, 11.5]],
    // Low green hills, close by.
    land: (x, z, far, away, water) => smoothstep(9, 60, away) * (3.2 + 3.4 * Math.sin(x / 31 + 1) * Math.cos(z / 27)) * smoothstep(3, 26, water) + smoothstep(90, 280, far) * (14 + 16 * Math.sin(x / 70) * Math.cos(z / 83 + 1)),
    shapes: {
      apple: { blobs: [[0, 2.5, 0, 1.25], [0.75, 2.2, 0.3, 0.85], [-0.7, 2.25, -0.25, 0.9], [0.1, 2.1, -0.75, 0.8], [-0.1, 2.15, 0.75, 0.8]], trunk: [0.15, 1.9], cards: 190, size: 0.95, hue: [0x4f7f45, 0xa9cf7d], bark: 0x7a6853 },
      blossom: { blobs: [[0, 2.5, 0, 1.2], [0.7, 2.25, 0.3, 0.85], [-0.7, 2.3, -0.25, 0.85], [0.1, 2.15, -0.7, 0.8]], trunk: [0.14, 1.9], cards: 190, size: 0.85, hue: [0xd9b3b6, 0xfff3f2], bark: 0x7a6853 },
    },
    plant({ put, tree, scatter, toWater, R, noise }) {
      const clear = (x, z, away) => away > 6 && !(z > 8 && Math.abs(x) < 30 && z < 66);
      // Rows of fruit trees running round the ring's centre, every fifth row in blossom.
      for (let row = 0; row < 11; row++) {
        const r = 61 + row * 5.4;
        for (let a = -1.75; a < 1.75; a += 4.7 / r) {
          const [x, z] = pt(r, a), water = toWater(x, z);
          if (water < 2.5 || !clear(x, z, r - OUT) || z > 60) continue;
          tree(x, z, water, () => [row % 5 === 1 ? "blossom" : "apple", 0.85 + R() * 0.25], 2);
        }
      }
      scatter(3800, 56, (x, z, water, away) => {
        if (water > 0.6 && noise(x / 6, z / 6 + 11) > 0.55) put("tuft", x, z, 0.22 + R() * 0.22, water);
        if (away > 3 && water > 1 && noise(x / 7 + 50, z / 7) > 0.78) put("flower", x, z, 0.2 + R() * 0.14, water);
      });
      for (let i = 0; i < 46; i++) {
        const a = i * 2.4, at = (off) => [19 + Math.cos(a) * (11.5 + off), -36 + Math.sin(a) * (11.5 + off)];
        if (i % 3 === 0) put("rock", ...at(0.2 + R() * 0.8), 0.25 + R() * 0.4);
        else if (noise(i / 4, 3) > 0.45) for (let k = 0; k < 3; k++) put("reed", ...at(R() * 0.8 - 0.3), 0.5 + R() * 0.5);
      }
      scatter(1500, 270, (x, z, water) => {
        if (Math.hypot(x, z) > 118 && water > 5 && noise(x / 40, z / 40 + 8) > 0.5) put("farOak", x, z, 0.8 + R() * 0.6, water);
      });
    },
  },
};

function smoothstep(a, b, v) {
  const t = Math.max(0, Math.min(1, (v - a) / (b - a)));
  return t * t * (3 - 2 * t);
}
