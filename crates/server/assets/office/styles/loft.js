// Loft: an old brick warehouse on a harbour. Tall gridded steel windows, timber posts and the
// stubs of its beams, worn boards, a steel-framed meeting room, leather, kilims and a neon line. In front
// the wall is cut away; behind, a stone quay, moored boats and the water.

// A retry after a failed download asks for parts.js anew too: browsers remember a failed address.
const Q = new URL(import.meta.url).search, V = Q.replace(/&?try=\d+/, "");
const [{ line, podDesks, toWorld }, { drawn, planks }, { HALF, brick, glazed, masonry, props, step }] = await Promise.all([import("../floor.js" + V), import("../kit.js" + V), import("./parts.js" + Q)]);

const X = 21.5, Z = 12.5, H = 4.8;
const ROOM = { x: 9.4, z: -4.4, door: [9.7, 11.4] };
const PODS = [[-10, 2], [-2, 2.2]], EDIT = [2.8, -4.4, 0];
const POSTS = [[-18.2, -5.2], [-7.2, -5.2], [6.8, -5.2], [-15.8, 5.4], [5, 5.4], [13.6, 5.4]];

/// A kilim: bands of diamonds.
const kilim = (THREE, colours) =>
  drawn(THREE, 512, 256, (x, w, h) => {
    x.fillStyle = colours[0];
    x.fillRect(0, 0, w, h);
    for (let b = 0; b < 8; b++) {
      x.fillStyle = colours[1 + (b % (colours.length - 1))];
      x.fillRect(b * 64, 0, 10, h);
      for (let i = 0; i < 4; i++) for (const [k, c] of [[30, 1], [18, 2], [8, 3]]) {
        x.fillStyle = colours[1 + ((b + c) % (colours.length - 1))];
        x.beginPath();
        x.moveTo(b * 64 + 37, i * 64 + 32 - k);
        x.lineTo(b * 64 + 37 + k * 0.8, i * 64 + 32);
        x.lineTo(b * 64 + 37, i * 64 + 32 + k);
        x.lineTo(b * 64 + 37 - k * 0.8, i * 64 + 32);
        x.fill();
      }
    }
    for (let y = 0; y < h; y += 2) {
      x.fillStyle = `rgba(0,0,0,${y % 4 ? 0.03 : 0.09})`;
      x.fillRect(0, y, w, 1);
    }
  });

export default {
  id: "loft",
  height: H,
  footprint: [[-X, -Z], [X, -Z], [X, Z], [-X, Z]],
  terrace: [[-X - 1.2, -Z - 1.2], [X + 1.2, -Z - 1.2], [X + 1.2, Z + 1.2], [-X - 1.2, Z + 1.2]],
  outline: [[-X + 0.4, -Z + 0.4], [X - 0.4, -Z + 0.4], [X - 0.4, Z - 0.4], [-X + 0.4, Z - 0.4]],
  look: {
    wall: 0xe8e2d8, frame: 0x23262a, oak: [27, 42, 46], walnut: [23, 40, 30], desk: [28, 42, 50], steel: 0x2a2d31,
    cabinet: 0x34484a, cabinetInside: 0x243234, machine: 0xb9503a, pendant: 0x2f3a3c, stool: 0x8c5a34,
    booth: [0x34484a, 0x6f8584], meetingChair: 0x9c6238, bench: 0x8f5b36,
    sofa: 0x9a5c33, cushions: [0xd8a54a, 0x3d6b6a], armchair: 0x8a5230, reading: 0x7b4a2b, felt: 0x5f6b66,
    chair: [0x2b2e33, 0x4a4f56], pots: [0xb5653a, 0x3b4245, 0xc9c0ae],
  },
  // Denim, canvas and checked shirts' colours, boots.
  clothes: {
    E1: { shirt: 0xb5533a, top: "shirt", pants: 0x33466a, shoes: 0x6a4226, strap: 0x2b2f36 },
    E2: { shirt: 0x46688f, top: "shirt", pants: 0x8b7757, shoes: 0x6a4226, strap: 0x2b2f36 },
    E3: { shirt: 0xd8a54a, top: "crew", pants: 0x33466a, shoes: 0x6a4226, strap: 0x2b2f36 },
    E4: { shirt: 0x4f6248, top: "shirt", pants: 0x2c3038, shoes: 0x6a4226, strap: 0xd8a54a },
    E5: { shirt: 0x2e3a4a, top: "hoodie", pants: 0x4e6284, shoes: 0xf0eee8, strap: 0xd8a54a },
  },
  lights: { sky: [0xeef3fa, 1.2], ground: 0xc2a383, key: [0xffe8c8, 2.4], fill: [0xffdfba, 0.7], shadow: { left: -28, right: 28, top: 20, bottom: -20 } },

  plans: {
    pingpong: { obstacles: [[-0.8, 0, 0.9], [0, 0, 0.9], [0.8, 0, 0.9]] },
    bike: { obstacles: [[-0.5, 0.35, 0.4], [0.5, 0.35, 0.4]] },
    barrel: { obstacles: [[0, 0, 0.5]] },
  },
  pieces: [
    ...PODS.map((at) => ({ kind: "pod", at })),
    { kind: "counter", at: [-12.4, -Z] },
    { kind: "highTable", at: [-13.6, -8.2] },
    { kind: "cooler", at: [-6.6, -11.9] },
    { kind: "booth", at: [-4.2, -Z] },
    { kind: "studio", at: [2.8, -Z] },
    { kind: "editDesk", at: EDIT },
    { kind: "tv", at: [-10.6, -3.2, 0.06] },
    { kind: "meetingTable", at: [15.4, -8.4] },
    { kind: "board", at: [15.4, -Z] },
    { kind: "whiteboard", at: [X, -8.4, -HALF] },
    { kind: "printer", at: [X - 0.75, -2, -HALF] },
    { kind: "library", at: [X, 6.2] },
    { kind: "lounge", at: [-X, 8] },
    { kind: "collab", at: [-2.2, 9] },
    { kind: "pingpong", at: [8.6, 1.6, 0.05] },
    { kind: "bike", at: [-X + 0.1, 0.4, HALF] },
    { kind: "barrel", at: [-6.4, 6.4] },
    ...[[-20.4, -4.4, 0], [8.4, -11.6, 0], [7.6, 9.8, 2], [-20.6, 3.6, 1], [20.4, 1.2, 1], [-8.8, 11.2, 0]].map(([x, z, variant]) => ({ kind: "plant", at: [x, z], variant })),
  ],
  desks: [...podDesks(PODS[0], [[0, 1], [1, -1]]), ...podDesks(PODS[1], [null, [4, 1], [2, 1]]), { at: [...toWorld(EDIT, 0, 1.1), EDIT[2]], who: 3, pair: 1 }],
  obstacles: [...POSTS.map(([x, z]) => [x, z, 0.3]), ...line(ROOM.x, -Z, ROOM.x, ROOM.z, 0.5, 0.2), ...line(ROOM.door[1] + 0.2, ROOM.z, X, ROOM.z, 0.5, 0.2)],
  stops: { window: [[-19.9, -7, -30, -7, "sip"], [7.9, -9.6, 7.9, -20, "sip"]] },

  opening: { at: [0, 0, -0.9], dir: [0, 0.66, 0.75], half: 22.5, near: 9 },
  pan: { x0: -19, x1: 19, z0: -13, z1: 11 },
  areas: {
    desks: { from: [-6, 9.5, 16], at: [-6, 0.8, 1.6] },
    meeting: { from: [15, 7.4, 3], at: [15.4, 1, -8.4] },
    kitchen: { from: [-12.6, 5.8, -2.4], at: [-12.8, 1.1, -10.4] },
    studio: { from: [2, 6.6, 3.6], at: [2.6, 1, -7.8] },
    lounge: { from: [-10.8, 6, 16.4], at: [-18.4, 0.8, 7.4] },
    library: { from: [10, 5.8, 13.4], at: [19.2, 1, 6] },
  },

  build(p, THREE) {
    const { kit, R, strings, zone, flat, rug, sign, painting, logo, wallClock, mats } = p;
    const { M, add, box, cyl, ball, shape, tube, plane } = kit;
    const bricks = M(0xffffff, { map: brick(THREE, R, [14, 42, 42]), roughness: 0.95, envMapIntensity: 0.15 }), steel = M(0x23262a, { roughness: 0.45, metalness: 0.5 });
    const timber = M(0xffffff, { map: mats.oak.map, color: 0xa9a7a2, roughness: 0.85 }), tin = M(0x9aa1a6, { metalness: 0.65, roughness: 0.4, envMapIntensity: 0.8 });

    // ---------- the floor: wide worn boards ----------
    zone((g) => {
      flat(box(2 * X + 0.6, 0.4, 2 * Z + 0.3, M(0x8a5a47), 0, -0.205, 0.1, g, 0));
      const floor = plane(2 * X + 0.6, 2 * Z + 0.3, M(0xb89a80, { map: planks(THREE, R, [(2 * X) / 3.4, (2 * Z) / 3.4]), roughness: 0.6, envMapIntensity: 0.25 }), 0, 0, 0.1, 0, g);
      floor.rotation.x = -HALF;
    });
    /// A woven rug laid flat, `w` x `d`.
    const woven = (w, d, x, z, colours, turn = 0) => zone((g) => {
      const m = plane(w, d, M(0xffffff, { map: kilim(THREE, colours), roughness: 1, envMapIntensity: 0.1 }), 0, 0.016, 0, 0, g);
      m.rotation.x = -HALF;
      flat(box(w, 0.012, d, M(0x5c4434, { roughness: 1 }), 0, 0.006, 0, g, 0));
    }, [x, z, turn]);
    woven(5.6, 3.9, -18.1, 8.2, ["#8f3526", "#d8a54a", "#22444a", "#e5d6b8", "#c86a3c"]);
    woven(4.4, 6.4, 18.6, 6.4, ["#25484c", "#d9c398", "#a8452f", "#d8a54a", "#16303a"]);
    rug(13.6, 7.2, "#7d827f", 0x62676a, -6, 2.1);
    rug(10.6, 6.6, "#9a8f7d", 0x6e6558, 15.5, -8.4);

    // ---------- the brick shell: tall steel windows at the back and the sides ----------
    const tall = { y0: 1.25, y1: 4.1 }, low = { y0: 1.25, y1: 4.1 };
    zone((g) => masonry(p, THREE, g, 2 * X + 0.6, H, [[3.4, 7], [8.2, 11.8], [13.4, 16.2], [27.6, 31], [32.2, 34.4], [40, 42.4]], bricks, steel, tall), [-X - 0.3, -Z]);
    zone((g) => masonry(p, THREE, g, 2 * Z, H, [[14.2, 17.4], [18.8, 22.4]], bricks, steel, { ...low, offset: 1 }), [-X, Z, HALF]);
    zone((g) => masonry(p, THREE, g, 2 * Z, H, [], bricks, steel, low), [X, -Z, -HALF]);
    zone((g) => {
      // A capping course, and the cut ends of the side walls.
      box(2 * X + 0.9, 0.1, 0.42, M(0xb9aea0), 0, H + 0.05, -Z - 0.15, g, 0.01);
      for (const s of [-1, 1]) box(0.42, 0.1, 2 * Z + 0.1, M(0xb9aea0), s * (X + 0.15), H + 0.05, 0, g, 0.01);
    });

    // ---------- timber posts, the cut beams, and the duct under them ----------
    zone((g) => {
      for (const [x, z] of POSTS) {
        const back = z < 0, high = back ? 3.5 : 3;
        box(0.3, high, 0.3, timber, x, high / 2, z, g, 0.02);
        box(0.42, 0.16, 0.42, steel, x, 0.08, z, g, 0.01);
        if (!back) continue;
        box(2, 0.22, 0.26, timber, x, high + 0.1, z, g, 0.02);
        for (const s of [-1, 1]) tube([[x + s * 0.1, high - 0.75, z], [x + s * 0.72, high, z]], 0.06, timber, g);
      }
      for (let x = -19; x <= 19; x += 3.8) box(0.2, 0.3, 1.9, timber, x, H - 0.25, -Z + 0.9, g, 0.01);
      cyl(0.24, 0.24, 2 * X - 1, tin, 0, H - 0.75, -11.3, g, 20).rotation.z = HALF;
      for (let x = -20; x <= 20; x += 2.2) cyl(0.255, 0.255, 0.05, tin, x, H - 0.75, -11.3, g, 20).rotation.z = HALF;
      for (let x = -17; x <= 17; x += 6.8) cyl(0.14, 0.19, 0.2, tin, x, H - 1.05, -11.3, g, 16);
    });

    // ---------- the meeting room: a steel-framed glass box ----------
    zone((g) => {
      const o = { h: 3.2, mat: steel, post: [0.045, 0.06], rails: [0.8, 1.6, 2.4] }, [d0, d1] = ROOM.door;
      glazed(p, g, [ROOM.x, -Z], [ROOM.x, ROOM.z], { ...o, bays: 8 });
      glazed(p, g, [d1, ROOM.z], [X, ROOM.z], { ...o, bays: 10 });
      box(d1 - ROOM.x, 0.08, 0.08, steel, (d1 + ROOM.x) / 2, 3.16, ROOM.z, g, 0);
      box(0.05, 3.2, 0.06, steel, d0 - 0.08, 1.6, ROOM.z, g, 0);
    });
    sign(strings.meeting_room, "#23262a", 1.5, 13, 2.8, ROOM.z + 0.05);

    // ---------- furniture only the Loft has ----------
    p.extend({
      pingpong(g) {
        const top = M(0x1f6f63, { roughness: 0.45 });
        box(2.74, 0.03, 1.525, top, 0, 0.745, 0, g, 0.005);
        for (const z of [-0.752, 0, 0.752]) box(2.74, 0.004, z ? 0.02 : 0.008, mats.white, 0, 0.762, z, g, 0);
        for (const x of [-1.36, 1.36]) box(0.02, 0.004, 1.52, mats.white, x, 0.762, 0, g, 0);
        plane(1.7, 0.15, M(0xffffff, { transparent: true, opacity: 0.55, side: THREE.DoubleSide }), 0, 0.84, 0, HALF, g);
        box(0.02, 0.016, 1.72, mats.white, 0, 0.915, 0, g, 0);
        for (const s of [-1, 1]) {
          cyl(0.012, 0.012, 0.18, steel, 0, 0.83, s * 0.85, g);
          for (const z of [-0.55, 0.55]) box(0.06, 0.73, 0.06, steel, s * 1.05, 0.365, z, g, 0.01);
          box(0.05, 0.05, 1.1, steel, s * 1.05, 0.2, 0, g, 0);
        }
        for (const [x, z, c, turn] of [[-0.9, 0.3, 0xb5382c, 0.6], [0.85, -0.25, 0x23262a, 2.4]]) {
          const b = kit.group(x, 0.775, z, turn, g);
          cyl(0.085, 0.085, 0.014, M(c, { roughness: 0.8 }), 0, 0, 0, b, 24);
          box(0.03, 0.02, 0.11, mats.oak, 0, 0, 0.13, b, 0.006);
        }
        ball(0.02, M(0xf39a35), -0.6, 0.782, 0.1, g);
      },
      // A bicycle hung on the wall.
      bike(g) {
        const paint = M(0x2f7d6a, { roughness: 0.3 }), y = 1.75, z = 0.3;
        for (const x of [-0.52, 0.52]) {
          add(new THREE.TorusGeometry(0.33, 0.018, 8, 36), mats.black, x, y, z, g);
          for (let i = 0; i < 9; i++) tube([[x, y, z], [x + Math.cos(i * 0.698) * 0.32, y + Math.sin(i * 0.698) * 0.32, z]], 0.002, mats.chrome, g);
        }
        for (const [a, b] of [[[-0.52, y, z], [-0.05, y, z]], [[-0.05, y, z], [-0.2, y + 0.45, z]], [[-0.05, y, z], [0.36, y + 0.42, z]], [[-0.17, y + 0.4, z], [0.35, y + 0.46, z]], [[0.52, y, z], [0.34, y + 0.6, z]], [[-0.52, y, z], [-0.18, y + 0.4, z]]]) tube([a, b], 0.016, paint, g);
        box(0.24, 0.045, 0.12, M(0x8a5230), -0.22, y + 0.49, z, g, 0.02);
        tube([[0.34, y + 0.6, z - 0.22], [0.3, y + 0.62, z], [0.34, y + 0.6, z + 0.22]], 0.012, mats.black, g);
        for (const x of [-0.17, 0.3]) tube([[x, y + 0.43, 0.02], [x, y + 0.4, 0.2], [x, y + 0.46, 0.34]], 0.014, steel, g);
      },
      // An oak barrel with a record player on it.
      barrel(g) {
        shape([[0, 0.29, 0.29], [0.2, 0.35, 0.35], [0.43, 0.37, 0.37], [0.66, 0.35, 0.35], [0.86, 0.29, 0.29]], timber, 0, 0, 0, g, 28);
        for (const [y, r] of [[0.12, 0.332], [0.3, 0.366], [0.56, 0.366], [0.74, 0.332]]) cyl(r, r, 0.035, steel, 0, y, 0, g, 28);
        box(0.44, 0.09, 0.36, mats.walnut, 0, 0.91, 0, g, 0.01);
        cyl(0.15, 0.15, 0.012, mats.black, -0.04, 0.962, 0, g, 32);
        cyl(0.05, 0.05, 0.004, M(0xd8a54a), -0.04, 0.971, 0, g, 20);
        tube([[0.17, 0.97, -0.12], [0.16, 0.99, 0.02], [0.06, 0.975, 0.07]], 0.006, mats.chrome, g);
      },
    });

    // ---------- festoon bulbs, a neon line, signs, pictures and the clock ----------
    zone((g) => {
      // Festoon bulbs from post to post over the front.
      for (const [a, b] of [[-15.8, 5], [5, 13.6]]) {
        const sag = (t) => 2.9 - 2.4 * t * (1 - t) * (b > 6 ? 0.4 : 0.7), n = Math.round((b - a) / 1.1);
        flat(tube(Array.from({ length: 13 }, (_, i) => [a + ((b - a) * i) / 12, sag(i / 12), 5.4]), 0.008, mats.black, g));
        for (let i = 1; i < n; i++) flat(ball(0.05, mats.warm, a + ((b - a) * i) / n, sag(i / n) - 0.07, 5.4, g));
      }
      // The neon: a wave along the left wall, over the sofa.
      const neon = M(0xff7a59, { emissive: 0xff5a36, emissiveIntensity: 1.6 });
      flat(tube(Array.from({ length: 17 }, (_, i) => [-X + 0.07, 2.75 + Math.sin(i * 0.9) * 0.22, 6.3 + i * 0.2]), 0.022, neon, g));
    });
    sign(strings.kitchen, "#34484a", 1.3, -19.9, 2.9, -Z + 0.03);
    sign(strings.studio, "#b5382c", 1.3, 2.8, 3.3, -Z + 0.03);
    sign(strings.library, "#8a5230", 1.3, X - 0.03, 2.95, 6.2, -HALF);
    painting(1, X - 0.03, 1.9, 0.4, 1.3, 1.0, -HALF);
    painting(4, -X + 0.03, 2, 3.6, 1.2, 0.9, HALF);
    zone((g) => box(0.05, 1.15, 2.7, M(0xf1ece2, { roughness: 0.9 }), X - 0.04, 2.9, 10.7, g, 0.01));
    logo(X - 0.07, 2.9, 10.7, -HALF);
    return wallClock(-2.2, 3.4, -Z + 0.03);
  },

  landscape: {
    haze: 0xe4e9ea,
    sky: ["#6ea7d2", "#c6dbe6"],
    ground: [0x8f9a78, 0xa3a886, 0xb7ae92, 0xcabb9a],
    stone: 0xb7ada0,
    flowers: [0xffffff, 0xf0c95a, 0xe58a6a, 0xc9a7d8],
    // The harbour: one wide basin, its edge under the quay.
    ponds: [[0, -131, 104]],
    land: (x, z, far, away, water) => step(140, 300, far) * (12 + 20 * Math.sin(x / 60 + 2) * Math.cos(z / 75)) * step(8, 60, water),
    plant({ put, tree, scatter, R, noise }) {
      const paved = (x, z) => (z < -12 && z > -34) || (Math.abs(x) > 30 && Math.abs(x) < 62 && z < 22 && z > -34) || (z > 10 && Math.abs(x) < 32);
      scatter(500, 90, (x, z, water, away) => {
        if (water > 5 && away > 9 && !paved(x, z) && noise(x / 13, z / 13 + 4) > 0.55) tree(x, z, water, () => [R() < 0.5 ? "birch" : "oak", 0.8 + R() * 0.4], 5);
      });
      scatter(2600, 60, (x, z, water, away) => {
        if (water < 2 || away < 1.9 || (paved(x, z) && z < 9)) return;
        if (noise(x / 5, z / 5 + 11) > 0.55) put("tuft", x, z, 0.3 + R() * 0.35, water);
        else if (noise(x / 6 + 50, z / 6) > 0.68) put("flower", x, z, 0.3 + R() * 0.2, water);
      });
      scatter(1500, 270, (x, z, water) => {
        if (Math.hypot(x, z) > 100 && water > 8 && noise(x / 40, z / 40 + 8) > 0.5) put("farOak", x, z, 0.9 + R() * 0.7, water);
      });
    },
    extras({ THREE, root, R }) {
      const o = props(THREE);
      // ---------- the quay: setts, an edge of big stones, bollards, lamps and crates ----------
      o.box(150, 3, 20, 0xa49d92, 0, -1.69, -23.9);
      o.box(150, 0.16, 1, 0xc3bbad, 0, -0.16, -33.5);
      for (let x = -72; x < 73; x += 3) o.box(0.05, 0.02, 20, 0x8f887d, x, -0.18, -23.9);
      for (let z = -32; z < -15; z += 2.2) o.box(150, 0.02, 0.05, 0x8f887d, 0, -0.18, z);
      for (let x = -56; x < 60; x += 9) {
        o.cyl(0.2, 0.26, 0.55, 0x2d3236, x, 0.08, -33, 14);
        o.cyl(0.3, 0.3, 0.1, 0x2d3236, x, 0.38, -33, 14);
      }
      for (let x = -48; x < 52; x += 16) {
        o.cyl(0.06, 0.09, 4.4, 0x2d3236, x, 2, -30.6, 8);
        o.cyl(0.05, 0.28, 0.3, 0x2d3236, x, 4.3, -30.6, 10);
      }
      for (const [x, z, n] of [[-27, -18, 5], [18, -19, 4], [26, -27, 6]]) for (let i = 0; i < n; i++) o.box(1.5, 1.1, 1.1, [0xa47a4b, 0x8d6740, 0xb98d5a][i % 3], x + (i % 3) * 1.65, 0.38 + Math.floor(i / 3) * 1.1, z + R() * 0.3, R() * 0.2);
      for (const [x, z, c, turn] of [[-34, -25, 0xb5503a, 0.1], [-34, -21.6, 0x3a6c80, 0.1], [38, -22, 0xd1963f, -0.15]]) {
        o.box(6.1, 2.5, 2.4, c, x, 1.1, z, turn);
        o.box(6.14, 0.1, 2.44, 0x3a3e42, x, 2.38, z, turn);
      }
      // The lane in front: setts between kerbs, with trees in tubs.
      o.box(64, 0.3, 11, 0xa49d92, 0, -0.34, 20.4);
      for (let x = -31; x < 32; x += 1.6) o.box(0.04, 0.02, 11, 0x8f887d, x, -0.185, 20.4);
      for (let z = 16; z < 26; z += 1.6) o.box(64, 0.02, 0.04, 0x8f887d, 0, -0.185, z);
      for (const z of [14.8, 26]) o.box(64, 0.2, 0.35, 0xc3bbad, 0, -0.18, z);
      for (const x of [-18, -6, 6, 18]) {
        o.cyl(0.7, 0.55, 0.8, 0x3a3e42, x, 0.15, 16.2, 16);
        o.put(new THREE.IcosahedronGeometry(0.85, 1), 0x5f8a4c, x, 1.15, 16.2);
      }
      // ---------- neighbours: brick sheds with pitched roofs ----------
      const shed = (x, z, w, d, h, c, roof, turn) => {
        o.at(x, -0.25, z, turn);
        o.box(w, h, d, c, 0, h / 2, 0);
        const gable = new THREE.Shape([[-d / 2 - 0.4, 0], [d / 2 + 0.4, 0], [0, d * 0.36]].map(([a, b]) => new THREE.Vector2(a, b)));
        o.put(new THREE.ExtrudeGeometry(gable, { depth: w + 0.6, bevelEnabled: false }).translate(0, 0, -w / 2 - 0.3).rotateY(HALF), roof, 0, h, 0);
        for (let i = -w / 2 + 2; i < w / 2 - 1; i += 3) for (const s of [-1, 1]) {
          o.box(1.3, 2.1, 0.1, 0x5c7480, i, h * 0.34, s * d * 0.5);
          if (h > 7) o.box(1.3, 1.9, 0.1, 0x5c7480, i, h * 0.74, s * d * 0.5);
        }
        o.at(0, 0, 0);
      };
      shed(-43, -2, 26, 13, 8.5, 0x9a5642, 0x565b60, HALF);
      shed(44, -3, 28, 14, 7.5, 0xa86a4e, 0x6a5148, HALF);
      shed(-66, -20, 22, 12, 9.5, 0xb48a68, 0x565b60, 0);
      shed(68, -18, 24, 12, 8.5, 0x8d4d3c, 0x565b60, 0.1);
      // The far shore's rooftops.
      for (let i = 0; i < 46; i++) {
        const a = -2.6 + (i / 45) * 2.06, d = 113 + R() * 16;
        shed(Math.cos(a) * d, -131 + Math.sin(a) * d, 9 + R() * 9, 8 + R() * 3, 5 + R() * 9, [0xb87a5c, 0xd9cbb0, 0x9a5642, 0xc9a884, 0xe3ddcf][i % 5], i % 2 ? 0x8a4b3a : 0x565b60, -a - HALF);
      }
      // ---------- boats ----------
      const hull = (len, wide, high, c) => {
        const pts = [], n = 9, idx = [];
        for (let i = 0; i <= n; i++) {
          const t = i / n, w = (wide / 2) * Math.min(1, 1.15 * Math.sin(Math.PI * (0.13 + t * 0.87)) ** 0.6), lift = (t < 0.5 ? (0.5 - t) * 0.4 : (t - 0.5) * 0.2) * high, x = (t - 0.5) * -len;
          pts.push(x, high + lift, -w, x, 0, -w * 0.55, x, 0, w * 0.55, x, high + lift, w);
          if (i) for (let k = 0; k < 4; k++) {
            const a = (i - 1) * 4 + k, b = (i - 1) * 4 + ((k + 1) % 4);
            idx.push(a, a + 4, b, b, a + 4, b + 4);
          }
        }
        idx.push(0, 1, 2, 0, 2, 3, n * 4, n * 4 + 2, n * 4 + 1, n * 4, n * 4 + 3, n * 4 + 2);
        const g = new THREE.BufferGeometry();
        g.setAttribute("position", new THREE.Float32BufferAttribute(pts, 3));
        g.setIndex(idx);
        const flat = g.toNonIndexed();
        flat.computeVertexNormals();
        g.dispose();
        o.put(flat, c, 0, -0.35, 0);
      };
      const sail = (x, z, turn, c, k = 1, up = false) => {
        o.at(x, -1.15, z, turn);
        hull(8 * k, 2.5 * k, 1.1 * k, c);
        o.box(5.2 * k, 0.05, 1.5 * k, 0xc79a68, -0.3, 0.83 * k, 0);
        o.box(2.6 * k, 0.55 * k, 1.1 * k, 0xf4f3ef, 0.4 * k, 1.05 * k, 0);
        o.cyl(0.05 * k, 0.07 * k, 9 * k, 0xe3e0d8, -0.9 * k, 5 * k, 0, 8);
        o.rod([-0.9 * k, 1.9 * k, 0], [2.9 * k, 1.9 * k, 0], 0.05 * k, 0xe3e0d8);
        o.rod([-3.9 * k, 1 * k, 0], [-0.9 * k, 9.4 * k, 0], 0.012, 0x6d7478);
        o.rod([3.7 * k, 1 * k, 0], [-0.9 * k, 9.4 * k, 0], 0.012, 0x6d7478);
        const cloth = (a) => {
          const g = new THREE.BufferGeometry();
          g.setAttribute("position", new THREE.Float32BufferAttribute(a.flat().map((v) => v * k), 3));
          g.computeVertexNormals();
          o.put(g, 0xfbfaf5);
        };
        if (up) {
          cloth([[-0.8, 2.1, 0], [2.8, 2.1, 0.5], [-0.8, 9.2, 0]]);
          cloth([[-3.7, 1.4, 0], [-1.1, 1.8, 0.4], [-1, 8.6, 0]]);
        } else o.rod([-0.7 * k, 2.05 * k, 0], [2.8 * k, 2.05 * k, 0], 0.15 * k, 0x3a6c80);
        o.at(0, 0, 0);
      };
      sail(-21, -37.5, 0.08, 0x2c4f6b);
      sail(-6.5, -37.3, Math.PI - 0.05, 0xf1efe9, 1.15);
      sail(9, -37.6, 0.04, 0x8f3a2c);
      sail(23, -37.4, Math.PI + 0.06, 0x2f5f55, 0.9);
      sail(-34, -66, 0.9, 0xf1efe9, 1.3, true);
      sail(14, -82, 2.5, 0x2c4f6b, 1.4, true);
      sail(47, -98, 0.5, 0xf1efe9, 1.2, true);
      // A tug by the left of the quay.
      o.at(-42, -1.15, -40, 0.5);
      hull(11, 4, 1.7, 0xb5382c);
      o.box(3.4, 2, 2.4, 0xf4f3ef, -0.8, 2.2, 0);
      o.box(3.8, 0.18, 2.8, 0x2d3236, -0.8, 3.25, 0);
      o.cyl(0.4, 0.45, 1.8, 0xd1963f, 1.7, 2.6, 0, 14);
      o.at(0, 0, 0);
      // ---------- a dock crane and the lighthouse on its mole ----------
      o.at(52, -0.2, -29, 0.7);
      for (const sx of [-2, 2]) for (const sz of [-2, 2]) o.rod([sx, 0, sz], [sx * 0.5, 9, sz * 0.5], 0.22, 0xd1963f);
      o.box(3, 2.4, 3, 0x3a6c80, 0, 10, 0);
      o.rod([0, 10.6, 0], [-11, 19, 0], 0.28, 0xd1963f);
      o.rod([0, 12.4, 0], [-11, 19, 0], 0.1, 0xd1963f);
      o.rod([-11, 19, 0], [-11, 6, 0], 0.04, 0x2d3236);
      o.at(30, -1.3, -96, 0);
      o.cyl(5, 7, 2.4, 0x9a948a, 0, 0.6, 0, 20);
      for (let i = 0; i < 5; i++) o.cyl(1.75 - i * 0.16, 1.9 - i * 0.16, 2.6, i % 2 ? 0xc0402f : 0xf6f4ee, 0, 3 + i * 2.6, 0, 20);
      o.cyl(0.9, 0.9, 1.5, 0xffe9a8, 0, 15.2, 0, 14);
      o.put(new THREE.ConeGeometry(1.25, 1.1, 16), 0xc0402f, 0, 16.5, 0);
      o.at(0, 0, 0);
      o.done(root);
    },
  },
};
