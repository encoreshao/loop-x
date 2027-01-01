// Kyoto: a long timber pavilion about an inner garden of raked sand. Posts and paper screens, tatami
// where people meet and sit, cedar boards elsewhere, a tiled eave along the back. Linen, indigo and
// persimmon. Outside, maples, bamboo, a pond with a red bridge, and blue hills in the haze.

// A retry after a failed download asks for parts.js anew too: browsers remember a failed address.
const Q = new URL(import.meta.url).search, V = Q.replace(/&?try=\d+/, "");
const [{ line, podDesks, toWorld }, { drawn }, { HALF, indoorTree, near, props, ribbon, step }] = await Promise.all([import("../floor.js" + V), import("../kit.js" + V), import("./parts.js" + Q)]);

const X = 24, Z = 13, H = 3.5;
/// The inner garden, the tatami meeting room and the sitting room.
const GARDEN = { x0: -5.4, x1: 5.4, z0: -4, z1: 3.4 }, ROOM = { x: -10.6, z: -5, door: [-15, -12.9] };
const PODS = [[-14, 1.4], [14, 3]], EDIT = [17.6, -4.6, 0];

/// Tatami mats in the traditional swirl, 3.6 metres to the tile.
const tatami = (THREE, R) =>
  drawn(THREE, 1024, 1024, (x, w) => {
    const u = w / 4, mats = [[0, 0, 2, 1], [2, 0, 1, 2], [3, 0, 1, 2], [0, 1, 1, 2], [1, 1, 1, 2], [2, 2, 2, 1], [0, 3, 2, 1], [2, 3, 2, 1]];
    for (const [a, b, c, d] of mats) {
      x.fillStyle = `hsl(${62 + R() * 6},${26 + R() * 5}%,${66 + R() * 4}%)`;
      x.fillRect(a * u, b * u, c * u, d * u);
      x.fillStyle = "rgba(90,95,40,.10)";
      if (c > d) for (let y = 0; y < d * u; y += 4) x.fillRect(a * u, b * u + y, c * u, 1.5);
      else for (let y = 0; y < c * u; y += 4) x.fillRect(a * u + y, b * u, 1.5, d * u);
      x.fillStyle = "#39452f";
      if (c > d) for (const y of [0, d * u - 9]) x.fillRect(a * u, b * u + y, c * u, 9);
      else for (const y of [0, c * u - 9]) x.fillRect(a * u + y, b * u, 9, d * u);
    }
  }, [1 / 3.6, 1 / 3.6]);
/// Long cedar boards with fine joints.
const cedar = (THREE, R) =>
  drawn(THREE, 1024, 1024, (x, w) => {
    for (let r = 0; r < 12; r++) {
      const h = w / 12;
      x.fillStyle = `hsl(${30 + R() * 5},${38 + R() * 7}%,${55 + R() * 7}%)`;
      x.fillRect(0, r * h, w, h);
      for (let i = 0; i < 12; i++) {
        x.fillStyle = `rgba(110,65,25,${0.05 + R() * 0.09})`;
        x.fillRect(0, r * h + R() * h, w, 1 + R() * 2);
      }
      x.fillStyle = "rgba(70,40,15,.4)";
      x.fillRect(0, r * h, w, 2);
      x.fillRect(R() * w, r * h, 2, h);
    }
  }, [1 / 3.4, 1 / 3.4]);
/// Sand raked in lines, and in rings about the stones (`[x, z, radius]` from the garden's corner).
const raked = (THREE, stones, W, D) =>
  drawn(THREE, 1024, 1024, (x, w) => {
    x.fillStyle = "#e9e4d6";
    x.fillRect(0, 0, w, w);
    x.lineWidth = 2.5;
    const sx = w / W, sy = w / D;
    x.strokeStyle = "rgba(130,120,98,.42)";
    for (let y = 0; y < D; y += 0.13) {
      x.beginPath();
      x.moveTo(0, y * sy);
      x.lineTo(w, y * sy);
      x.stroke();
    }
    for (const [px, pz, r] of stones) for (let k = 7; k >= 0; k--) {
      const q = r + 0.1 + k * 0.13;
      x.beginPath();
      x.ellipse(px * sx, pz * sy, q * sx, q * sy, 0, 0, 7);
      x.fillStyle = "#e9e4d6";
      x.fill();
      x.stroke();
    }
  });
const STONES = [[2, 2.1, 0.75], [3, 2.7, 0.4], [7.4, 1.6, 0.55], [8.6, 5.2, 0.8], [7.7, 5.7, 0.42], [4.9, 5.4, 0.35]];

export default {
  id: "kyoto",
  height: H,
  footprint: [[-X, -Z], [X, -Z], [X, Z], [-X, Z]],
  terrace: [[-X - 2, -Z - 2.2], [X + 2, -Z - 2.2], [X + 2, Z + 1.6], [-X - 2, Z + 1.6]],
  outline: [[-X + 0.4, -Z + 0.4], [X - 0.4, -Z + 0.4], [X - 0.4, Z - 0.4], [-X + 0.4, Z - 0.4]],
  look: {
    wall: 0xe9dfca, frame: 0x4a3527, oak: [30, 42, 60], walnut: [24, 38, 32], desk: [30, 44, 62], steel: 0x4a3527,
    cabinet: 0xc9a877, cabinetInside: 0x8f7350, machine: 0x2f3b52, pendant: 0xf3ecd9, stool: 0xb98d5c,
    booth: [0x5b4332, 0xcdbd9b], meetingChair: 0x2f3f5f, bench: 0x2f3f5f,
    sofa: 0xd8cdb5, cushions: [0xc7623b, 0x2f3f5f], armchair: 0xb9a684, reading: 0x6b7a5a, felt: 0xcdbd9b,
    chair: [0x2b2d30, 0x59554c], pots: [0x3b3f45, 0x8d9a86, 0xcbbd9f],
  },
  // Linen, indigo, moss and persimmon.
  clothes: {
    E1: { shirt: 0xc7623b, top: "crew", pants: 0x2b3247, shoes: 0xe8e2d4, strap: 0x2b2f36 },
    E2: { shirt: 0x2f3f5f, top: "crew", pants: 0xb9ab8e, shoes: 0x2b2d30, strap: 0xd8cdb5 },
    E3: { shirt: 0xe9e1cf, top: "shirt", pants: 0x2f3f5f, shoes: 0x2b2d30, strap: 0xc7623b },
    E4: { shirt: 0x6b7a5a, top: "tee", pants: 0x3a3a3c, shoes: 0xe8e2d4, strap: 0xd8cdb5 },
    E5: { shirt: 0xcfc3aa, top: "crew", pants: 0x4b4741, shoes: 0x2b2d30, strap: 0x2f3f5f },
  },
  lights: { sky: [0xf1f4fa, 1.25], ground: 0xcdb48e, key: [0xffeccb, 2.3], fill: [0xffe5c4, 0.65], shadow: { left: -30, right: 30, top: 21, bottom: -21 } },

  plans: {
    /// The garden is walked round, never through.
    garden: { obstacles: [-4.4, -2.9, -1.45, 0, 1.45, 2.9, 4.4].flatMap((x) => [-2.7, -1.3, 0, 1.3, 2.7].map((z) => [x, z, 1])) },
    /// A low table on the tatami, with floor chairs.
    lowTable: {
      obstacles: [[-1.5, 0, 0.9], [0, 0, 0.9], [1.5, 0, 0.9]],
      stops: { standup: [[0, 1.7, 0, 0, "stand"], [-1.7, 1.6, -0.5, 0, "stand"], [1.7, 1.6, 0.5, 0, "stand"], [0, -1.7, 0, 0, "stand"], [-1.7, -1.6, -0.5, 0, "stand"], [1.7, -1.6, 0.5, 0, "stand"]] },
    },
    lantern: { obstacles: [[0, 0, 0.35]] },
    bonsai: { obstacles: [[-0.5, 0, 0.45], [0.5, 0, 0.45]] },
    screen: { obstacles: [[-1, 0, 0.3], [-0.35, 0, 0.3], [0.35, 0, 0.3], [1, 0, 0.3]] },
  },
  pieces: [
    { kind: "garden", at: [0, (GARDEN.z0 + GARDEN.z1) / 2] },
    ...PODS.map((at) => ({ kind: "pod", at })),
    { kind: "counter", at: [1.3, -Z] },
    { kind: "highTable", at: [0.6, -7.7] },
    { kind: "cooler", at: [7.1, -12.2] },
    { kind: "booth", at: [9.9, -Z] },
    { kind: "studio", at: [16, -Z] },
    { kind: "editDesk", at: EDIT },
    { kind: "tv", at: [-8.1, -4.7, 0.12] },
    { kind: "lowTable", at: [-17, -9] },
    { kind: "board", at: [-17, -Z + 0.12] },
    { kind: "whiteboard", at: [-X + 0.12, -9, HALF] },
    { kind: "lounge", at: [-X, 8.8] },
    { kind: "library", at: [X, 8] },
    { kind: "printer", at: [X - 0.75, 1, -HALF] },
    { kind: "collab", at: [0.6, 8.6] },
    { kind: "screen", at: [-11.4, 9.6, 1.1] },
    { kind: "bonsai", at: [-7.6, 11.9] },
    { kind: "lantern", at: [-7.4, 4.4] },
    { kind: "lantern", at: [7.4, 4.4] },
    { kind: "lantern", at: [8.2, -5.6] },
    ...[[-22.9, 3.6, 2], [12.2, -11.6, 0], [22.9, -3.2, 0], [-6.9, -11.9, 2], [9.6, 11.2, 1]].map(([x, z, variant]) => ({ kind: "plant", at: [x, z], variant })),
  ],
  desks: [...podDesks(PODS[0], [[0, 1], [1, -1], [2, 1]]), ...podDesks(PODS[1], [null, null, [4, 1]]), { at: [...toWorld(EDIT, 0, 1.1), EDIT[2]], who: 3, pair: 1 }],
  obstacles: [...line(-X + 0.4, ROOM.z, ROOM.door[0] - 0.2, ROOM.z, 0.5, 0.2), ...line(ROOM.door[1] + 0.2, ROOM.z, ROOM.x, ROOM.z, 0.5, 0.2), ...line(ROOM.x, -Z, ROOM.x, ROOM.z, 0.5, 0.2)],
  // Looking over the garden.
  stops: { window: [[-6.5, 1, 0, 0, "sip"], [6.6, 0.4, 0, 0, "sip"]] },

  opening: { at: [0, 0, -0.9], dir: [0, 0.66, 0.75], half: 25, near: 9 },
  pan: { x0: -22, x1: 22, z0: -14, z1: 12 },
  areas: {
    desks: { from: [-13, 8, 12], at: [-13.4, 0.8, 1] },
    meeting: { from: [-16.6, 7.4, 2.2], at: [-17, 0.9, -9] },
    kitchen: { from: [0.8, 6.4, 1], at: [0.4, 1.1, -10] },
    studio: { from: [15.6, 6.6, 3.4], at: [16, 1, -8.4] },
    lounge: { from: [-13.4, 6, 17], at: [-21, 0.7, 8.4] },
    library: { from: [12.4, 5.6, 15.4], at: [21.6, 1, 7.8] },
  },

  build(p, THREE) {
    const { kit, R, strings, H, zone, slab, flat, lamp, sign, logo, wallClock, mats, mug } = p;
    const { M, add, box, cyl, ball, shape, tube, plane } = kit;
    const post = M(0xffffff, { map: mats.walnut.map, color: 0xc7a98b, roughness: 0.7 }), clay = M(0xe3d6ba, { roughness: 1, envMapIntensity: 0.1 });
    const paper = M(0xfbf7ea, { emissive: 0xfff0cf, emissiveIntensity: 0.22, roughness: 1, side: THREE.DoubleSide });
    const rect = (x0, z0, x1, z1) => [[x0, z0], [x1, z0], [x1, z1], [x0, z1]];

    // ---------- the floor: cedar boards, tatami in the two rooms ----------
    zone((g) => {
      const boards = M(0xffffff, { map: cedar(THREE, R), roughness: 0.5, envMapIntensity: 0.3 }), mat = M(0xffffff, { map: tatami(THREE, R), roughness: 1, envMapIntensity: 0.1 });
      flat(box(2 * X + 0.3, 0.3, 2 * Z + 0.3, M(0x7a5a3c), 0, -0.16, 0, g, 0));
      const { x0, x1, z0, z1 } = GARDEN;
      for (const r of [rect(-X - 0.1, -Z, x0, Z + 0.1), rect(x1, -Z, X + 0.1, Z + 0.1), rect(x0, -Z, x1, z0), rect(x0, z1, x1, Z + 0.1)]) flat(add(slab(r, 0, 0.02), boards, 0, 0, 0, g));
      flat(add(slab(rect(-X + 0.1, -Z + 0.1, ROOM.x - 0.1, ROOM.z - 0.1), 0.03, 0.03), mat, 0, 0, 0, g));
      flat(add(slab(rect(-X + 0.1, 5.4, -17.1, 12.6), 0.03, 0.03), mat, 0, 0, 0, g));
      flat(box(0.09, 0.05, 7.2, post, -17.05, 0.025, 9, g, 0));
      flat(box(6.9, 0.05, 0.09, post, -20.5, 0.025, 5.35, g, 0));
      // A veranda step along the front.
      flat(box(2 * X + 0.3, 0.1, 1.1, post, 0, -0.12, Z + 0.7, g, 0.01));
    });

    // ---------- the walls: posts and rails, clay panels and paper screens ----------
    /// A paper screen `w` x `h` in its frame, its foot boarded.
    const shoji = (g, x, w, h = 2.5) => {
      plane(w - 0.06, h - 0.55, paper, x, 0.55 + (h - 0.55) / 2, 0, 0, g);
      box(w - 0.06, 0.5, 0.03, post, x, 0.27, 0, g, 0);
      for (const s of [-1, 1]) box(0.05, h, 0.05, post, x + s * (w / 2 - 0.025), h / 2, 0, g, 0);
      for (const y of [0.04, 0.54, h - 0.03]) box(w, 0.05, 0.05, post, x, y, 0, g, 0);
      for (let i = 1; i < 4; i++) box(0.014, h - 0.58, 0.03, post, x - w / 2 + (w * i) / 4, 0.55 + (h - 0.55) / 2, 0, g, 0);
      for (let i = 1; i < 6; i++) box(w - 0.06, 0.014, 0.03, post, x, 0.55 + ((h - 0.55) * i) / 6, 0, g, 0);
    };
    /// A wall `len` long; `bays` says what each 2-metre bay is: `p` paper, `c` clay, `w` open to the view.
    const wall = (g, len, bays) => {
      const n = bays.length, w = len / n;
      for (let i = 0; i <= n; i++) box(0.17, H, 0.17, post, i * w, H / 2, 0, g, 0.01);
      box(len + 0.2, 0.2, 0.2, post, len / 2, H - 0.08, 0, g, 0.01);
      box(len, 0.1, 0.12, post, len / 2, 2.55, 0, g, 0);
      plane(len, H - 2.7, clay, len / 2, (H + 2.5) / 2, 0, 0, g);
      plane(len, H - 2.7, clay, len / 2, (H + 2.5) / 2, 0, Math.PI, g);
      [...bays].forEach((kind, i) => {
        const x = (i + 0.5) * w;
        if (kind === "p") for (const s of [-1, 1]) shoji(kit.group(0, 0, s * 0.03, 0, g), x + (s * w) / 4, w / 2);
        else if (kind === "c") {
          box(w - 0.15, 2.5, 0.1, clay, x, 1.25, 0, g, 0);
          box(w - 0.15, 0.06, 0.12, post, x, 0.06, 0, g, 0);
        } else {
          plane(w, 2.5, mats.glass, x, 1.25, 0, 0, g).renderOrder = 1;
          box(w, 0.06, 0.1, post, x, 0.05, 0, g, 0);
        }
      });
    };
    zone((g) => wall(g, 2 * X, "ccccccpcccccccwccccccwpw"), [-X, -Z]);
    zone((g) => wall(g, 2 * Z, "cccwpwppwppcc"), [-X, Z, HALF]);
    zone((g) => wall(g, 2 * Z, "wppwppwcccccc"), [X, -Z, -HALF]);
    // The tiled eave along the back: rounded tiles on a sloping bed.
    zone((g) => {
      const tile = M(0x4d5157, { roughness: 0.5, envMapIntensity: 0.6 }), roof = kit.group(0, H + 0.38, -Z - 0.75, 0, g), W = 2 * X + 2.6;
      roof.rotation.x = -0.36;
      flat(box(W, 0.1, 3, M(0x3d4045, { roughness: 0.8 }), 0, 0, 0, roof, 0));
      for (let x = -W / 2 + 0.15; x < W / 2; x += 0.34) flat(cyl(0.085, 0.085, 3.02, tile, x, 0.06, 0, roof, 8)).rotation.x = HALF;
      for (let i = 1; i < 7; i++) flat(box(W, 0.03, 0.05, tile, 0, 0.09, -1.5 + i * 0.43, roof, 0));
      flat(cyl(0.17, 0.17, W + 0.1, tile, 0, 0.1, 1.48, roof, 14)).rotation.z = HALF;
      for (const s of [-1, 1]) ball(0.24, tile, s * (W / 2 + 0.05), 0.12, 1.48, roof);
    });

    // ---------- the meeting room: paper screens on two sides, one slid open ----------
    zone((g) => {
      const front = kit.group(-X, 0, ROOM.z, 0, g), [d0, d1] = ROOM.door;
      const span = (a, b, n) => Array.from({ length: n }, (_, i) => shoji(front, a + X + ((b - a) * (i + 0.5)) / n, (b - a) / n, 2.5));
      span(-X + 0.1, d0, 6);
      span(d1, ROOM.x, 2);
      for (const x of [-X + 0.1, d0, d1, ROOM.x]) box(0.14, 2.75, 0.14, post, x + X, 1.375, 0, front, 0.01);
      box(ROOM.x + X + 0.1, 0.14, 0.16, post, (ROOM.x + X) / 2, 2.62, 0, front, 0.01);
      const side = kit.group(ROOM.x, 0, ROOM.z, HALF, g), len = Z + ROOM.z;
      for (let i = 0; i < 7; i++) shoji(side, (len * (i + 0.5)) / 7, len / 7, 2.5);
      box(len, 0.14, 0.16, post, len / 2, 2.62, 0, side, 0.01);
    });
    sign(strings.meeting_room, "#2f3f5f", 1.5, -11.9, 2.95, ROOM.z + 0.06, 0, "#f4ead2");

    // ---------- furniture only Kyoto has ----------
    const stone = M(0x8d8f8b, { roughness: 1, flatShading: true }), moss = M(0xffffff, { map: p.carpet("#6e8a4a", [2, 2]), roughness: 1, envMapIntensity: 0.1 });
    p.extend({
      garden(g) {
        const { x0, x1, z0, z1 } = GARDEN, w = x1 - x0, d = z1 - z0;
        const bed = plane(w, d, M(0xffffff, { map: raked(THREE, STONES, w, d), roughness: 1, envMapIntensity: 0.1 }), 0, 0.012, 0, 0, g);
        bed.rotation.x = -HALF;
        for (const s of [-1, 1]) {
          box(w + 0.5, 0.12, 0.25, M(0x6c6f6d, { roughness: 1 }), 0, 0.03, s * (d / 2 + 0.05), g, 0.02);
          box(0.25, 0.12, d + 0.3, M(0x6c6f6d, { roughness: 1 }), s * (w / 2 + 0.05), 0.03, 0, g, 0.02);
        }
        STONES.forEach(([x, z, r], i) => {
          const s = add(new THREE.IcosahedronGeometry(r, 1), stone, x - w / 2, r * 0.4, z - d / 2, g);
          s.scale.set(1, i % 2 ? 0.75 : 1.15, 0.8);
          s.rotation.y = i * 1.3;
          flat(add(new THREE.CylinderGeometry(r * 1.25, r * 1.35, 0.06, 24), moss, x - w / 2, 0.03, z - d / 2, g));
        });
        // The maple on its mound.
        const mound = add(new THREE.SphereGeometry(1.5, 28, 10, 0, 6.2832, 0, HALF), moss, 0.5, 0, -0.5, g);
        mound.scale.set(1.1, 0.26, 0.9);
        const tree = kit.group(0.5, 0.3, -0.5, 0, g);
        indoorTree(p, THREE, tree, { y: 0, bark: 0x5b4638, trunk: 0.085, leaf: [0.13, 0.15], dense: 260, greens: [0xc9452b, 0xe0713a, 0xa93324, 0xd9592f], blobs: [[-0.2, 3.1, 0, 0.9], [0.95, 2.6, 0.35, 0.75], [-1.05, 2.55, 0.25, 0.75], [0.15, 2.4, -0.9, 0.7], [0.1, 2.2, 0.95, 0.6]] });
        // A stone lantern and a bamboo spout over its basin.
        const l = kit.group(3.9, 0, -2.4, 0.3, g), grey = M(0xa4a59f, { roughness: 1 });
        cyl(0.3, 0.36, 0.16, grey, 0, 0.08, 0, l, 6);
        cyl(0.11, 0.13, 0.75, grey, 0, 0.5, 0, l, 12);
        cyl(0.3, 0.16, 0.14, grey, 0, 0.93, 0, l, 6);
        box(0.3, 0.3, 0.3, grey, 0, 1.14, 0, l, 0.02);
        flat(box(0.31, 0.17, 0.17, mats.warm, 0, 1.14, 0, l, 0));
        cyl(0.07, 0.46, 0.24, grey, 0, 1.4, 0, l, 6);
        ball(0.08, grey, 0, 1.56, 0, l);
        const b = kit.group(-4.2, 0, 2.4, 0.6, g);
        shape([[0, 0.3, 0.3], [0.3, 0.36, 0.34], [0.42, 0.34, 0.32], [0.421, 0.24, 0.22]], grey, 0, 0, 0, b, 22);
        flat(cyl(0.24, 0.24, 0.01, M(0x40636a, { roughness: 0.05, envMapIntensity: 1.2 }), 0, 0.428, 0, b, 22));
        cyl(0.035, 0.035, 1, M(0x8da05a), 0.5, 0.5, 0, b, 12);
        tube([[0.52, 0.95, 0], [0.02, 0.72, 0]], 0.03, M(0x9db066), b);
      },
      lowTable(g) {
        box(4.2, 0.07, 1.35, mats.walnut, 0, 0.4, 0, g, 0.02);
        for (const s of [-1, 1]) for (const z of [-0.45, 0.45]) box(0.13, 0.34, 0.13, mats.walnut, s * 1.8, 0.2, z, g, 0.015);
        const cloth = M(0x2f3f5f, { roughness: 1 }), rust = M(0xc7623b, { roughness: 1 });
        for (const x of [-1.5, 0, 1.5]) for (const s of [-1, 1]) {
          const c = kit.group(x, 0, s * 1.22, s > 0 ? 0 : Math.PI, g);
          p.cushion(c, 0.62, 0.1, 0.6, x ? cloth : rust, 0, 0.09, 0);
          box(0.5, 0.42, 0.03, mats.oak, 0, 0.3, 0.33, c, 0.012).rotation.x = 0.16;
          cyl(0.035, 0.03, 0.07, M(0x8d9a86, { roughness: 0.4 }), x - 0.2, 0.47, s * 0.42, g, 14);
          box(0.16, 0.01, 0.22, mats.paper, x + 0.1, 0.44, s * 0.45, g, 0);
        }
        // The teapot on its tray.
        box(0.5, 0.02, 0.32, mats.black, 0, 0.446, 0, g, 0.005);
        shape([[0, 0.07, 0.07], [0.05, 0.1, 0.1], [0.11, 0.08, 0.08], [0.13, 0.03, 0.03]], M(0x2b2d30, { roughness: 0.35 }), 0.08, 0.456, 0, g, 20);
        tube([[0.17, 0.5, 0], [0.24, 0.56, 0]], 0.014, M(0x2b2d30), g);
        tube([[0.0, 0.56, 0], [0.08, 0.68, 0], [0.16, 0.56, 0]], 0.008, mats.oak, g);
        // A wide paper lamp above.
        shape([[0, 0.3, 0.3], [0.02, 0.4, 0.4], [0.2, 0.4, 0.4], [0.22, 0.3, 0.3]], M(0xfbf5e4, { emissive: 0xffe3ad, emissiveIntensity: 0.55 }), 0, 2.5, 0, g, 40);
        flat(cyl(0.005, 0.005, H - 2.75, mats.black, 0, (H + 2.75) / 2, 0, g, 5));
      },
      // A standing paper lantern.
      lantern(g) {
        for (const x of [-1, 1]) for (const z of [-1, 1]) box(0.03, 0.95, 0.03, post, x * 0.17, 0.475, z * 0.17, g, 0);
        flat(box(0.32, 0.62, 0.32, M(0xfbf5e4, { emissive: 0xffdc9c, emissiveIntensity: 0.65 }), 0, 0.58, 0, g, 0));
        for (const y of [0.27, 0.58, 0.9]) box(0.36, 0.025, 0.36, post, 0, y, 0, g, 0);
      },
      // Bonsai on a low stand.
      bonsai(g) {
        box(1.7, 0.05, 0.5, mats.walnut, 0, 0.6, 0, g, 0.01);
        for (const s of [-1, 1]) box(0.05, 0.58, 0.42, mats.walnut, s * 0.75, 0.29, 0, g, 0.01);
        for (const [x, c, pot] of [[-0.45, [0x3f6e45, 0x55855a], 0x2f3f5f], [0.45, [0xc9452b, 0xe0713a], 0x8d9a86]]) {
          const b = kit.group(x, 0.625, 0, x * 2, g);
          box(0.42, 0.1, 0.28, M(pot, { roughness: 0.35 }), 0, 0.05, 0, b, 0.02);
          box(0.38, 0.01, 0.24, moss, 0, 0.103, 0, b, 0);
          indoorTree(p, THREE, b, { y: 0.1, bark: 0x5b4638, trunk: 0.025, leaf: [0.045, 0.05], dense: 520, greens: c, blobs: [[0.05, 0.56, 0, 0.16], [-0.18, 0.42, 0.04, 0.13], [0.2, 0.38, -0.03, 0.12]] });
        }
      },
      // A folding screen: cranes of gold leaf, kept to a few strokes.
      screen(g) {
        const leaf = drawn(THREE, 512, 256, (x, w, h) => {
          x.fillStyle = "#d9b65c";
          x.fillRect(0, 0, w, h);
          for (let i = 0; i < 40; i++) {
            x.fillStyle = `rgba(${R() > 0.5 ? "255,236,170" : "150,105,30"},.16)`;
            x.fillRect(Math.floor(R() * 12) * 43, Math.floor(R() * 6) * 43, 43, 43);
          }
          x.fillStyle = "#35597a";
          x.beginPath();
          x.moveTo(0, 210);
          x.bezierCurveTo(130, 170, 210, 240, 330, 200);
          x.bezierCurveTo(410, 176, 460, 214, 512, 190);
          x.lineTo(512, 256);
          x.lineTo(0, 256);
          x.fill();
          x.strokeStyle = "#3b2a1c";
          x.lineWidth = 7;
          x.beginPath();
          x.moveTo(500, 210);
          x.bezierCurveTo(430, 150, 400, 90, 300, 70);
          x.stroke();
          for (const [a, b, r] of [[300, 62, 34], [352, 86, 40], [402, 120, 36], [448, 150, 30]]) {
            x.fillStyle = "#3e6a45";
            x.beginPath();
            x.ellipse(a, b, r * 1.3, r * 0.55, 0, 0, 7);
            x.fill();
          }
        });
        const art = M(0xffffff, { map: leaf, roughness: 0.5, metalness: 0.15 });
        for (let i = 0; i < 4; i++) {
          const f = kit.group(-1.0 + i * 0.68, 0, 0, i % 2 ? 0.34 : -0.34, g), m = plane(0.66, 1.6, art, 0, 0.9, 0.018, 0, f), t = m.geometry.attributes.uv;
          for (let k = 0; k < t.count; k++) t.setX(k, (i + t.getX(k)) / 4);
          box(0.7, 1.7, 0.03, mats.black, 0, 0.9, 0, f, 0.005);
        }
      },
    });

    // ---------- paper lamps, a hanging scroll, signs, the name and the clock ----------
    zone((g) => {
      const glow = M(0xfbf5e4, { emissive: 0xffe3ad, emissiveIntensity: 0.55, roughness: 1 });
      for (const [px, pz] of PODS) for (const dx of [-1, 1]) {
        flat(cyl(0.005, 0.005, H - 2.75, mats.black, px + dx, (H + 2.75) / 2, pz, g, 5));
        flat(shape([[0, 0.12, 0.12], [0.06, 0.24, 0.24], [0.2, 0.31, 0.31], [0.34, 0.24, 0.24], [0.4, 0.12, 0.12]], glow, px + dx, 2.35, pz, g, 26));
        for (let i = 1; i < 6; i++) add(new THREE.TorusGeometry([0.2, 0.28, 0.312, 0.28, 0.2][i - 1], 0.004, 4, 30), post, px + dx, 2.35 + i * 0.066, pz, g).rotation.x = HALF;
      }
    });
    sign(strings.kitchen, "#2f3f5f", 1.3, -4.6, 2.95, -Z + 0.12, 0, "#f4ead2");
    sign(strings.studio, "#2f3f5f", 1.3, 16, 3.15, -Z + 0.12, 0, "#f4ead2");
    sign(strings.library, "#2f3f5f", 1.3, X - 0.12, 2.95, 8, -HALF, "#f4ead2");
    logo(X - 0.1, 1.9, 2.4, -HALF);
    return wallClock(-9, 2, -Z + 0.14);
  },

  landscape: {
    haze: 0xe8ebe8,
    sky: ["#7fb0d4", "#d5dfe2"],
    ground: [0x6f8f4e, 0x87a05a, 0xa9a56c, 0xd3c6a0],
    stone: 0xb9b5a8,
    flowers: [0xffffff, 0x9d86cf, 0xe59ab0, 0xf0d070],
    ponds: [[21, -38, 15]],
    // Blue-green hills fold behind each other into the haze.
    land: (x, z, far, away, water) => step(9, 40, away) * 1.6 * (0.5 + 0.5 * Math.sin(x / 13 + 2) * Math.cos(z / 16)) * step(2, 14, water) + step(70, 200, far) * step(20, -60, z) * (22 + 20 * Math.sin(x / 41) * Math.cos(z / 53 + 1) + 9 * Math.sin(x / 19 + z / 31)),
    shapes: {
      maple: { blobs: [[0, 3.4, 0, 1.5], [1.35, 2.9, 0.4, 1.1], [-1.3, 3, -0.3, 1.15], [0.2, 2.6, -1.3, 1], [-0.2, 2.7, 1.3, 1]], trunk: [0.16, 2.8], cards: 260, size: 0.9, hue: [0x9c2f22, 0xf08a4a], bark: 0x5b4638, flat: 0.7 },
      amber: { blobs: [[0, 3.6, 0, 1.45], [1.2, 3.1, 0.4, 1.05], [-1.15, 3.15, -0.3, 1.1], [0.1, 2.8, -1.1, 0.95]], trunk: [0.16, 2.9], cards: 230, size: 0.9, hue: [0xb87a25, 0xf3cf6b], bark: 0x5b4638, flat: 0.75 },
      cloudpine: { blobs: [[0.2, 4.6, 0, 1.15], [1.3, 3.5, 0.3, 1.05], [-1.3, 3.2, -0.2, 1.1], [0.3, 2.5, 1.2, 0.95], [-0.2, 3.9, -1, 0.95]], trunk: [0.19, 4], cards: 240, size: 0.75, hue: [0x2f5a41, 0x7f9f68], bark: 0x5f4a39, flat: 0.42 },
    },
    plant({ put, tree, scatter, R, noise }) {
      // Clear before the building, and between it and the bridge.
      const front = (x, z) => (z > 8 && Math.abs(x) < 34) || (z > -27 && z < -14 && x > 7 && x < 36), path = (x, z) => PATHS.some((l) => near(l, x, z) < 1.7), grove = (x, z) => x < -27 && x > -52 && z < 8 && z > -34;
      scatter(1100, 88, (x, z, water, away) => {
        if (away < 5.5 || water < 2.4 || front(x, z) || path(x, z) || grove(x, z) || noise(x / 13, z / 13 + 40) < 0.44) return;
        const k = noise(x / 17 + 9, z / 17 + 3);
        tree(x, z, water, () => [k > 0.6 ? "maple" : k > 0.47 ? "amber" : R() < 0.55 ? "cloudpine" : "maple", 0.8 + R() * 0.5], 4.8);
      });
      scatter(900, 60, (x, z, water, away) => {
        if (away > 2.6 && water > 0.8 && !path(x, z) && !grove(x, z) && noise(x / 6 + 20, z / 6) > 0.56) put("shrub", x, z, 0.5 + R() * 0.55, water);
      });
      scatter(3000, 54, (x, z, water, away) => {
        if (path(x, z) || water < 0.7) return;
        if (noise(x / 6, z / 6 + 11) > 0.56) put("tuft", x, z, 0.22 + R() * 0.25, water);
        if (away > 2.4 && noise(x / 5 + 50, z / 5) > 0.66) put("flower", x, z, 0.26 + R() * 0.2, water);
      });
      for (let i = 0; i < 120; i++) {
        const a = i * 2.4, off = 15.3 + R() * 0.7, x = 21 + Math.cos(a) * off, z = -38 + Math.sin(a) * off;
        if (Math.abs(z + 26) < 2) continue;
        if (i % 5 < 3) put("rock", x, z, 0.35 + R() * 0.7);
        else put("reed", x, z, 0.5 + R() * 0.5);
      }
      scatter(1900, 270, (x, z, water) => {
        if (Math.hypot(x, z) > 94 && water > 5 && noise(x / 34, z / 34 + 8) > 0.45) put("farPine", x, z, 0.9 + R() * 0.8, water);
      });
    },
    extras({ THREE, root, heightAt, R }) {
      const gravel = new THREE.MeshLambertMaterial({ color: 0xcfc6b2 });
      for (const course of PATHS) root.add(ribbon(THREE, course, 1, heightAt, gravel));
      bamboo(THREE, root, heightAt, R);
      const o = props(THREE), red = 0xbf3a2b;
      // The arched bridge, from bank to bank across the near side of the pond.
      const half = 10.6, deck = (i) => 0.12 + 1.9 * Math.cos((i / 24) * HALF), along = half / 24;
      o.at(21, (heightAt(21 - half, -26) + heightAt(21 + half, -26)) / 2, -26);
      for (let i = -24; i <= 24; i++) {
        o.box(along - 0.02, 0.08, 1.9, 0xa9774a, i * along, deck(i), 0);
        for (const z of [-0.95, 0.95]) {
          if (i < 24) for (const h of [0, 0.5, 0.85]) o.rod([i * along, deck(i) + h, z], [(i + 1) * along, deck(i + 1) + h, z], h ? 0.045 : 0.09, red);
          if (i % 4) continue;
          o.box(0.11, 1, 0.11, red, i * along, deck(i) + 0.45, z);
          o.cyl(0.03, 0.09, 0.13, 0x2b2d30, i * along, deck(i) + 1, z, 8);
          if (Math.abs(i) < 20) o.cyl(0.09, 0.09, 3, red, i * along, deck(i) - 1.5, z * 0.8, 8);
        }
      }
      // Stone lanterns by the path.
      for (const [x, z] of [[-9, -16.6], [11.4, -21.6], [31, -19], [-20, -20]]) {
        o.at(x, heightAt(x, z), z, x);
        o.cyl(0.34, 0.42, 0.2, 0xa4a59f, 0, 0.1, 0, 6);
        o.cyl(0.13, 0.16, 0.95, 0xa4a59f, 0, 0.65, 0, 10);
        o.cyl(0.36, 0.2, 0.16, 0xa4a59f, 0, 1.2, 0, 6);
        o.box(0.36, 0.36, 0.36, 0xa4a59f, 0, 1.46, 0);
        o.box(0.38, 0.2, 0.2, 0xffe2a0, 0, 1.46, 0);
        o.cyl(0.08, 0.56, 0.3, 0xa4a59f, 0, 1.78, 0, 6);
      }
      // A pagoda on the hill.
      o.at(-30, heightAt(-30, -92) - 0.5, -92, 0.3);
      for (let i = 0; i < 5; i++) {
        const w = 8 - i * 1.15, y = i * 4.1;
        o.box(w * 0.62, 3.2, w * 0.62, 0xe9dfca, 0, y + 1.6, 0);
        for (const sx of [-1, 1]) for (const sz of [-1, 1]) o.box(0.3, 3.2, 0.3, red, sx * w * 0.31, y + 1.6, sz * w * 0.31);
        o.put(new THREE.CylinderGeometry(w * 0.3, w * 0.86, 1.3, 4).rotateY(Math.PI / 4), 0x454a50, 0, y + 3.7, 0);
      }
      o.cyl(0.08, 0.16, 5, 0xb98d4f, 0, 23, 0, 8);
      o.at(0, 0, 0);
      o.done(root);
    },
  },
};

const PATHS = [
  [[-70, 12], [-54, -2], [-40, -38], [-22, -24], [-6, -18.5], [5, -20.5], [10.8, -26]],
  [[-22, -24], [-26, -44], [-20, -62], [-28, -84]],
  [[5, -20.5], [14, -17.6], [27, -16.6], [34, -8], [44, 14], [60, 24]],
  [[31.2, -26], [35, -21], [34.5, -14], [34, -8]],
];

/// A grove of tall bamboo: jointed canes under sprays of narrow leaves.
function bamboo(THREE, root, heightAt, R) {
  const at = [];
  for (let i = 0; i < 260; i++) {
    const x = -50 + R() * 21, z = -32 + R() * 38;
    if (!PATHS.some((l) => near(l, x, z) < 1.5)) at.push([x, z, 0.8 + R() * 0.45, R() * 7]);
  }
  const cane = new THREE.CylinderGeometry(0.045, 0.07, 9, 6, 18), q = cane.attributes.position;
  for (let i = 0; i < q.count; i++) {
    const t = q.getY(i) / 9 + 0.5, k = 1 + 0.16 * (Math.round(t * 18) % 2);
    q.setXYZ(i, q.getX(i) * k + t * t * 0.9, t * 9, q.getZ(i) * k);
  }
  cane.computeVertexNormals();
  const pos = [], nor = [], idx = [];
  for (let i = 0; i < 74; i++) {
    const t = 0.42 + R() * 0.6, a = R() * 6.283, out = 0.25 + R() * 0.75, x = t * t * 0.9 + Math.cos(a) * out, z = Math.sin(a) * out, y = t * 9 + R() * 0.3, l = 0.5 + R() * 0.4, w = 0.1, c = Math.cos(a), s = Math.sin(a), b = pos.length / 3;
    pos.push(x - c * l * 0.3, y + 0.1, z - s * l * 0.3, x - s * w, y, z + c * w, x + s * w, y, z - c * w, x + c * l, y - l * 0.55, z + s * l);
    for (let k = 0; k < 4; k++) nor.push(c * 0.4, 0.9, s * 0.4);
    idx.push(b, b + 1, b + 2, b + 1, b + 3, b + 2);
  }
  const leaves = new THREE.BufferGeometry();
  leaves.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
  leaves.setAttribute("normal", new THREE.Float32BufferAttribute(nor, 3));
  leaves.setIndex(idx);
  const turn = new THREE.Quaternion(), up = new THREE.Vector3(0, 1, 0), tint = new THREE.Color();
  for (const [g, c] of [[cane, 0x8fa657], [leaves, 0x86a850]]) {
    const m = new THREE.InstancedMesh(g, new THREE.MeshLambertMaterial({ color: 0xffffff, side: THREE.DoubleSide }), at.length);
    at.forEach(([x, z, k, spin], i) => {
      m.setMatrixAt(i, new THREE.Matrix4().compose(new THREE.Vector3(x, heightAt(x, z) - 0.05, z), turn.setFromAxisAngle(up, spin), new THREE.Vector3(1, k, 1)));
      m.setColorAt(i, tint.set(c).multiplyScalar(0.82 + ((i * 7) % 9) * 0.04));
    });
    root.add(m);
  }
}
