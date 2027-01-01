// Orchard: a slice of a great ring, whose roofed wings run on past both ends. Tall curved glass looks
// out at the back over rows of fruit trees, a pond and green hills; the inner side is cut away towards
// the camera. Pale stone, travertine, oak and wool, and three long shared tables that follow the curve. Places are given on the ring:
// `on(r, a)` is `r` metres from its centre at the angle `a`, facing the centre.

// A retry after a failed download asks for parts.js anew too: browsers remember a failed address.
const Q = new URL(import.meta.url).search, V = Q.replace(/&?try=\d+/, "");
const [{ toWorld }, { HALF, indoorTree, ledger, metreBox, near, planting, props, ribbon, slabs, step }] = await Promise.all([import("../floor.js" + V), import("./parts.js" + Q)]);

/// The ring: its centre, outer and inner radius, half the angle of the office and how far the wings
/// run, and the height of the glass.
const CZ = 40, OUT = 54, IN = 29.2, END = 0.57, WING = 1.25, H = 4.4;
const on = (r, a, turn = 0) => [r * Math.sin(a), CZ - r * Math.cos(a), turn - a];
const pt = (r, a) => on(r, a).slice(0, 2);
/// `n` steps along the ring at `r` from `a0` to `a1`.
const arc = (r, a0, a1, n = Math.max(2, Math.ceil(Math.abs(a1 - a0) * 40))) => Array.from({ length: n + 1 }, (_, i) => pt(r, a0 + ((a1 - a0) * i) / n));
/// The piece of ring between two radii and two angles, as a polygon.
const sector = (r0, r1, a0, a1) => [...arc(r1, a0, a1), ...arc(r0, a1, a0)];

/// The meeting room: its glass front at `r`, from the end wall to `side`, with a gap for the door.
const ROOM = { r: 44.8, side: -0.25, door: [-0.32, -0.268] };
const TABLES = [{ r: 39.6, a: -0.27 }, { r: 39.6, a: 0 }, { r: 39.6, a: 0.27 }], TABLE = { half: 3.75, deep: 1.6, step: 2.42 };
const EDIT = on(44.4, 0.41);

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
  footprint: sector(IN, OUT, -WING, WING),
  terrace: sector(IN - 0.9, OUT + 3.6, -WING, WING),
  outline: sector(IN + 0.4, OUT - 0.4, -END + 0.009, END - 0.009),
  look: {
    wall: 0xf6f5f2, frame: 0xc9cdd2, oak: [32, 46, 66], walnut: [29, 38, 52], desk: [32, 46, 68], steel: 0xe4e6e9,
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
  lights: { sky: [0xf4f8ff, 1.25], ground: 0xd9d2c4, key: [0xfff3df, 2.35], fill: [0xf2f5ff, 0.7], shadow: { left: -34, right: 34, top: 24, bottom: -23 } },

  plans: {
    longTable: { obstacles: [-3, -2, -1, 0, 1, 2, 3].map((d) => [...curve(TABLES[0].r, d), 0.95]) },
    roundTable: {
      obstacles: [[0, 0, 1.65]],
      stops: { standup: [0, 1, 2, 3, 4, 5].map((i) => [Math.sin(i * 1.047 + 0.52) * 2.15, Math.cos(i * 1.047 + 0.52) * 2.15, 0, 0, "stand"]) },
    },
    tree: { obstacles: [[0, 0, 1.25, "bench"]] },
    garden: { obstacles: [-1.6, -0.8, 0, 0.8, 1.6].map((x) => [x, 0, 0.55]) },
  },
  pieces: [
    ...TABLES.map((t) => ({ kind: "longTable", at: on(t.r, t.a) })),
    { kind: "roundTable", at: on(48.6, -0.41) },
    { kind: "board", at: on(53.1, -0.41) },
    { kind: "whiteboard", at: on(49.2, -END + 0.006, HALF) },
    { kind: "tv", at: on(45.2, 0.15) },
    { kind: "counter", at: on(53.3, -0.045) },
    { kind: "highTable", at: on(48.6, -0.07) },
    { kind: "cooler", at: on(52.6, 0.1) },
    { kind: "booth", at: on(53.3, 0.17) },
    { kind: "studio", at: on(53.2, 0.38) },
    { kind: "editDesk", at: EDIT },
    { kind: "lounge", at: on(35, -END + 0.008) },
    { kind: "library", at: on(38.4, END - 0.006) },
    { kind: "printer", at: on(47, END - 0.9 / 47, -HALF) },
    { kind: "collab", at: on(33.2, 0) },
    { kind: "tree", at: on(34.6, -0.2) },
    { kind: "tree", at: on(34.6, 0.22) },
    { kind: "garden", at: on(44.3, -0.075) },
    ...[[43.2, -0.53, 0], [52.3, -0.2, 0], [31.2, 0.5, 2], [52.4, 0.54, 0], [31.4, -0.34, 2], [52.2, 0.235, 1]].map(([r, a, variant]) => ({ kind: "plant", at: on(r, a), variant })),
  ],
  desks: [
    ...tableDesks(TABLES[0], [[0, 1], null, [1, 1]]),
    ...tableDesks(TABLES[1], [null, [4, 1], null, [2, 1]]),
    ...tableDesks(TABLES[2], []).filter((_, i) => i % 2 === 0),
    { at: [...toWorld(EDIT, 0, 1.1), EDIT[2]], who: 3, pair: 1 },
  ],
  obstacles: [...alongArc(ROOM.r, -END, ROOM.door[0] - 0.004, 0.5, 0.2), ...alongRadius(ROOM.side, ROOM.r, OUT, 0.5, 0.2)],
  stops: { window: [[...pt(53, 0.265), ...pt(58, 0.265), "sip"], [...pt(53, 0.29), ...pt(58, 0.29), "sip"]] },

  opening: { at: [0, 0, 0.4], dir: [0, 0.64, 0.77], half: 25.5, near: 6 },
  pan: { x0: -27, x1: 27, z0: -14, z1: 14 },
  areas: {
    desks: { from: [-1.5, 11, 18.5], at: [-1.5, 0.8, 1] },
    meeting: { from: [-15, 8, 5.5], at: [-19, 1, -4.6] },
    kitchen: { from: [-3.2, 6.6, 1], at: [-3.4, 1, -10.4] },
    studio: { from: [15.5, 7, 5.5], at: [19, 1, -6.4] },
    lounge: { from: [-7.5, 6.4, 20], at: [-16, 0.6, 10.5] },
    library: { from: [9, 6, 17], at: [18.6, 1, 7.6] },
  },

  build(p, THREE) {
    const { kit, R, strings, zone, slab, flat, lamp, sign, logo, wallClock, mats, mug, painting } = p;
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

    // ---------- the floor: one sweep of honed limestone, and wool under each group ----------
    zone((g) => {
      const stone = slabs(THREE, R, [36, 17, 79], 4, [1 / 6, 1 / 6], 10);
      flat(ring(g, IN, OUT + 0.2, -END, END, -0.3, -0.004, M(0xcfc7b9)));
      flat(ring(g, IN, OUT + 0.2, -END, END, -0.02, 0, M(0xffffff, { map: stone, roughness: 0.36, envMapIntensity: 0.4 })));
      for (const t of TABLES) flat(ring(g, t.r - 2.9, t.r + 2.9, t.a - 0.115, t.a + 0.115, 0, 0.018, M(0xffffff, { map: p.carpet("#b9b3a8", [1, 1]), roughness: 1, envMapIntensity: 0.1 })));
      flat(ring(g, ROOM.r + 0.5, OUT - 1, -END + 0.03, ROOM.side - 0.03, 0, 0.018, M(0xffffff, { map: p.carpet("#8f9a93", [1, 1]), roughness: 1, envMapIntensity: 0.1 })));
    });
    for (const [q, r, x, z, c] of [[on(35, -END), 3.1, 2.9, 0.4, "#d8cdb6"], [on(38.4, END), 2.7, -3, 0.7, "#a9b39f"]]) zone((g) => flat(cyl(r, r, 0.022, M(0xffffff, { map: p.carpet(c, [3, 3]), roughness: 1, envMapIntensity: 0.1 }), x, 0.012, z, g, 64)), q);

    // ---------- the shell: curved glass between oak fins, the white eaves ----------
    const BAYS = 20, oakFin = M(0xffffff, { map: mats.oak.map, roughness: 0.6 });
    zone((g) => {
      for (let i = 0; i < BAYS; i++) sheet(g, OUT, -END + (2 * END * i) / BAYS, -END + (2 * END * (i + 1)) / BAYS, 0.05, H, glass);
      flat(ring(g, OUT - 0.06, OUT + 0.06, -END, END, 0, 0.06, alu));
      ring(g, OUT - 0.05, OUT + 0.05, -END, END, H - 0.05, H, alu);
      for (let i = 1; i < BAYS; i++) box(0.09, H, 0.3, oakFin, 0, H / 2, 0, kit.group(...((q) => [q[0], 0, q[1], q[2]])(on(OUT - 0.1, -END + (2 * END * i) / BAYS)), g), 0.01);
    });
    zone((g) => {
      flat(ring(g, OUT - 0.4, OUT + 3, -END, END, H + 0.02, H + 0.2, white));
      flat(ring(g, OUT + 3, OUT + 3.14, -END, END, H - 0.04, H + 0.26, alu));
      // A second white blade, half way up the glass outside.
      flat(ring(g, OUT + 0.15, OUT + 1.3, -END, END, 2.9, 2.97, white));
    });

    // ---------- the end walls: travertine, with an oak wall where the lounge and the books are ----------
    const travertine = M(0xffffff, { map: ledger(THREE, R, [35, 30, 76]), roughness: 0.85, envMapIntensity: 0.2 });
    for (const s of [-1, 1]) {
      zone((g) => {
        const q = on(IN + 1, s * (END + 0.0045)), w = kit.group(q[0], 0, q[1], q[2] + HALF, g), len = OUT - IN - 1;
        const part = (a, b, h, mat, thick, off) => add(metreBox(THREE, b - a, h, thick, (a + b) / 2, h / 2, 0), mat, (a + b) / 2, h / 2, off, w);
        part(0, len, H, travertine, 0.3, 0);
        const face = s * -0.19;
        // Oak battens over dark felt, and a shadow gap at the floor.
        const [a, b] = s < 0 ? [1.3, 8.6] : [3.2, 13];
        box(b - a, H - 0.5, 0.03, M(0x3b3630, { roughness: 1 }), (a + b) / 2, (H - 0.5) / 2 + 0.25, face, w, 0);
        for (let x = a + 0.05; x < b; x += 0.16) box(0.06, H - 0.5, 0.05, mats.oak, x, (H - 0.5) / 2 + 0.25, face - s * 0.035, w, 0);
        box(len, 0.1, 0.03, alu, len / 2, 0.05, face, w, 0);
      });
      // The ring runs on: a closed wing with its own glass, eaves and a roof of solar panels.
      zone((g) => {
        const [a0, a1] = s < 0 ? [-WING, -END - 0.006] : [END + 0.006, WING], roof = H + 0.2;
        const dark = M(0x9fb4c2, { roughness: 0.15, metalness: 0.3, envMapIntensity: 1 });
        for (const r of [IN + 0.4, OUT]) flat(ring(g, r - 0.05, r + 0.05, a0, a1, 0, H, dark));
        for (const [r0, r1, y0, y1, m] of [[IN - 1.6, OUT + 3, roof - 0.18, roof, white], [OUT + 3, OUT + 3.14, roof - 0.24, roof + 0.06, alu], [IN - 1.74, IN - 1.6, roof - 0.24, roof + 0.06, alu], [OUT + 0.15, OUT + 1.3, 2.9, 2.97, white]]) flat(ring(g, r0, r1, a0, a1, y0, y1, m));
        const solar = M(0x33475e, { roughness: 0.25, metalness: 0.35, envMapIntensity: 0.9 });
        for (let r = IN + 2.2; r < OUT - 2; r += 3.4) for (let a = Math.min(Math.abs(a0), Math.abs(a1)) + 0.03; a < WING; a += 0.085) flat(ring(g, r, r + 2.9, s < 0 ? -a - 0.077 : a, s < 0 ? -a : a + 0.077, roof + 0.05, roof + 0.1, solar));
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
    zone((g) => box(5.6, 3.3, 0.14, mats.walnut, 0, 1.65, -0.08, g, 0.02), on(53.1, -0.41));
    sign(strings.meeting_room, "#8b9097", 1.4, ...((q) => [q[0], H - 0.3, q[1], q[2]])(on(ROOM.r - 0.06, -0.43)));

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
        indoorTree(p, THREE, g, {
          y: 0.4, bark: 0x8d7a66, trunk: 0.06, dense: 230, leaf: [0.075, 0.2], greens: [0x6f9460, 0x86a873, 0x5b8153],
          blobs: [[0, 3.0, 0, 0.85], [0.7, 2.6, 0.4, 0.6], [-0.65, 2.65, 0.45, 0.6], [0.1, 2.55, -0.75, 0.6], [-0.45, 2.45, -0.45, 0.5]],
        });
      },
      // A long low trough of ferns between the kitchen and the desks.
      garden(g) {
        box(4.2, 0.5, 0.8, white, 0, 0.25, 0, g, 0.03);
        box(4.05, 0.03, 0.66, M(0x4a3a2c, { roughness: 1 }), 0, 0.5, 0, g, 0);
        for (let x = -1.6; x <= 1.7; x += 0.8) planting(p, THREE, kit.group(x, 0, 0, x * 5, g), 0.42, 0.5, { tall: 0.6 });
      },
    });
    const woodInMetres = (() => {
      const t = mats.oak.map.clone();
      t.repeat.set(0.35, 0.7);
      t.wrapS = t.wrapT = THREE.RepeatWrapping;
      t.needsUpdate = true;
      return t;
    })();

    // ---------- signs, the name, a picture and the clock ----------
    const upright = (q, y) => [q[0], y, q[1], q[2]];
    sign(strings.library, "#8a7553", 1.4, ...upright(on(38.4, END - 0.0088, -HALF), 3.2));
    logo(...upright(on(44.6, END - 0.002, -HALF), 2.5));
    painting(3, ...upright(on(40.8, -END + 0.002, HALF), 2.1).slice(0, 3), 1.8, 1.25, on(40.8, -END + 0.002, HALF)[2]);
    return wallClock(...upright(on(43, -END + 0.0022, HALF), 2.7));
  },

  landscape: {
    haze: 0xe6eef0,
    sky: ["#5fa3de", "#a9d0ec"],
    ground: [0x6f9c55, 0x8ab465, 0xb9bd74, 0xd9cba4],
    stone: 0xd8cfbf,
    flowers: [0xffffff, 0xf6d86b, 0xb69ae0, 0xf0a9b8],
    ponds: [[26, -45, 15]],
    // A hollow about the pond, then green hills in folds.
    land: (x, z, far, away, water) => step(8, 60, away) * (3 + 4 * Math.sin(x / 31 + 1) * Math.cos(z / 27)) * step(3, 26, water) + step(70, 210, far) * (17 + 22 * Math.sin(x / 58 + 0.6) * Math.cos(z / 66 + 1) + 7 * Math.sin(x / 23 + z / 37)),
    shapes: {
      apple: { blobs: [[0, 2.6, 0, 1.3], [0.85, 2.2, 0.3, 0.9], [-0.8, 2.3, -0.25, 0.95], [0.1, 2.1, -0.85, 0.85], [-0.1, 2.15, 0.85, 0.85]], trunk: [0.15, 1.9], cards: 190, size: 0.95, hue: [0x3f6e37, 0x9cc46e], bark: 0x6e5b47 },
      fruit: { blobs: [[0.1, 2.5, 0, 1.2], [0.75, 2.3, -0.3, 0.9], [-0.75, 2.2, 0.2, 0.9], [-0.1, 2.15, -0.75, 0.8]], trunk: [0.14, 1.9], cards: 190, size: 0.9, hue: [0x58803a, 0xd0c763], bark: 0x6e5b47 },
      blossom: { blobs: [[0, 2.6, 0, 1.25], [0.75, 2.3, 0.3, 0.9], [-0.75, 2.35, -0.25, 0.9], [0.1, 2.2, -0.75, 0.85]], trunk: [0.14, 1.9], cards: 200, size: 0.85, hue: [0xd79aa6, 0xfff0ef], bark: 0x6e5b47 },
    },
    plant({ put, tree, scatter, toWater, R, noise }) {
      const front = (x, z) => z > 2 && Math.hypot(x, z - CZ) < IN + 1;
      const path = (x, z) => PATHS.some((line) => near(line, x, z) < 2.2);
      // Rows of fruit trees round the ring, in drifts of apple, pear and blossom, with clearings.
      for (let row = 0; row < 9; row++) {
        const r = 65.5 + row * 5.6;
        for (let a = -1.5; a < 1.5; a += 5 / r) {
          const [x, z] = pt(r, a), water = toWater(x, z), drift = noise(x / 15 + 3, z / 15 + 7);
          if (water < 4 || path(x, z) || noise(x / 19 + 60, z / 19) < 0.3) continue;
          tree(x + R() * 0.7, z + R() * 0.7, water, () => [drift > 0.62 ? "blossom" : drift > 0.36 ? "apple" : "fruit", 0.85 + R() * 0.35], 2);
        }
      }
      // Tall trees in groves behind and beside them.
      scatter(900, 105, (x, z, water, away) => {
        if (away < 11 || front(x, z) || water < 4 || path(x, z) || Math.hypot(x, z - CZ) < 112 && noise(x / 15, z / 15 + 40) < 0.72) return;
        if (z > 8 && Math.abs(x) < 50) return;
        tree(x, z, water, () => [R() < 0.35 ? "birch" : R() < 0.4 ? "pine" : "oak", 0.9 + R() * 0.5], 5);
      });
      // A hedge of low shrubs and lavender along the glass.
      for (let a = -END; a < END; a += 0.02) {
        const [x, z] = pt(OUT + 5.2 + R() * 0.8, a);
        if (!path(x, z)) put(R() < 0.45 ? "shrub" : "flower", x, z, 0.4 + R() * 0.3, 20);
      }
      scatter(5200, 62, (x, z, water, away) => {
        if (path(x, z)) return;
        if (water > 0.6 && noise(x / 6, z / 6 + 11) > 0.5) put("tuft", x, z, 0.26 + R() * 0.3, water);
        if (away > 2 && water > 1 && noise(x / 8 + 50, z / 8) > 0.62) put("flower", x, z, 0.26 + R() * 0.2, water);
      });
      for (let i = 0; i < 64; i++) {
        const a = i * 2.4, at = (off) => [26 + Math.cos(a) * (15 + off), -45 + Math.sin(a) * (15 + off)];
        if (i % 3 === 0) put("rock", ...at(0.2 + R() * 0.8), 0.3 + R() * 0.5);
        else if (noise(i / 4, 3) > 0.45) for (let k = 0; k < 4; k++) put("reed", ...at(R() * 0.8 - 0.3), 0.6 + R() * 0.6);
      }
      scatter(2200, 270, (x, z, water) => {
        if (Math.hypot(x, z) > 112 && water > 5 && noise(x / 36, z / 36 + 8) > 0.46) put(noise(x / 50, z / 50 + 3) > 0.5 ? "farOak" : "farPine", x, z, 0.9 + R() * 0.8, water);
      });
    },
    extras({ THREE, root, heightAt }) {
      const gravel = new THREE.MeshLambertMaterial({ color: 0xe2d6bd });
      for (const course of PATHS) root.add(ribbon(THREE, course, 1.3, heightAt, gravel));
      // A jetty on the pond and benches on the ring path.
      const o = props(THREE);
      for (let i = 0; i < 9; i++) o.box(2, 0.08, 0.55, 0xb08f66, 14.5 + i * 0.42, -0.75, -36.6 - i * 0.42, 0.79);
      for (let i = 0; i < 9; i += 4) for (const s of [-1, 1]) o.cyl(0.07, 0.07, 1.6, 0x7d6547, 14.5 + i * 0.42 + s * 0.65, -1.2, -36.6 - i * 0.42 + s * 0.65);
      for (const a of [-0.4, -0.12, 0.16, 0.44]) {
        const [x, z] = pt(60, a);
        o.at(x, heightAt(x, z), z, -a);
        o.box(1.8, 0.07, 0.5, 0xb08f66, 0, 0.45, 0);
        o.box(1.8, 0.4, 0.06, 0xb08f66, 0, 0.75, -0.24);
        for (const s of [-0.7, 0.7]) o.box(0.07, 0.45, 0.45, 0xe9e7e2, s, 0.22, 0);
      }
      o.done(root);
    },
  },
};

/// The gravel paths: round the ring, and out through the trees.
const PATHS = [arc(62, -1.35, 1.35, 40), [pt(62, -0.35), pt(70, -0.4), pt(84, -0.33), pt(100, -0.45), pt(130, -0.4)], [pt(62, 0.12), pt(72, 0.06), pt(86, 0.1), pt(104, 0.02), pt(135, 0.06)]];
