// Skyline: a high floor of a city tower. Glass from floor to ceiling on three sides with both back
// corners cut off; in the middle a marble core carries the kitchen, with a walk along the windows
// behind it. Chevron walnut, marble, brass and dark green; the desks stand end-on to the view.
// Outside there is no ground, only the city far below.

// A retry after a failed download asks for parts.js anew too: browsers remember a failed address.
const Q = new URL(import.meta.url).search, V = Q.replace(/&?try=\d+/, "");
const [{ line, podDesks, toWorld }, { drawn }, { HALF, chevron, city, glazed, indoorTree, metreBox, props, slabs, slats }] = await Promise.all([import("../floor.js" + V), import("../kit.js" + V), import("./parts.js" + Q)]);

const X = 22.5, Z0 = -12.5, Z1 = 12, CUT = 5.5, H = 4, DOWN = -132;
const CORE = { x0: -7.8, x1: 5, z: -9 }, ROOM = { x: 9, z: -4, door: [9.3, 11.1] };
const PODS = [[-8.6, 1.4, HALF], [-0.4, 1.4, HALF], [7.8, 1.9, HALF]], EDIT = [-16.6, -3.6, 0];
const BRASS = 0xb98d4f, GREEN = 0x24513f;
/// The floor, its back corners cut off, `d` metres in from the glass.
const plan = (d) => [[-X + d, Z0 + CUT + d * 0.41], [-X + CUT + d * 0.41, Z0 + d], [X - CUT - d * 0.41, Z0 + d], [X - d, Z0 + CUT + d * 0.41], [X - d, Z1 - d], [-X + d, Z1 - d]];

export default {
  id: "skyline",
  height: H,
  footprint: plan(0),
  terrace: plan(-0.35),
  outline: plan(0.45),
  look: {
    wall: 0xe9e6e0, frame: 0x24262a, oak: [24, 34, 36], walnut: [22, 36, 27], desk: [23, 36, 33], steel: 0x2b2d31,
    cabinet: 0x23292b, cabinetInside: 0x181c1e, machine: 0xb98d4f, pendant: 0xb98d4f, stool: 0x24513f,
    booth: [0x25282d, 0x4b535c], meetingChair: 0x8a5a3a, bench: 0x24513f,
    sofa: 0x24513f, cushions: [0xc39a5b, 0xe6ddcd], armchair: 0x9a6742, reading: 0x9a6742, felt: 0x54616a,
    chair: [0x1f2226, 0x3a3f46], pots: [0x26292d, 0xb98d4f, 0xe5e1d8],
  },
  // Shirts, dark knitwear and leather shoes.
  clothes: {
    E1: { shirt: 0x24513f, top: "crew", pants: 0x24272d, shoes: 0x3b2619, strap: 0xc39a5b },
    E2: { shirt: 0xf3f3f1, top: "shirt", pants: 0x2b3348, shoes: 0x3b2619, strap: 0x2b2f36 },
    E3: { shirt: 0x6d2733, top: "crew", pants: 0x24272d, shoes: 0x1c1d20, strap: 0xc39a5b },
    E4: { shirt: 0xa9c0da, top: "shirt", pants: 0x4b4f57, shoes: 0x3b2619, strap: 0x2b2f36 },
    E5: { shirt: 0x2a2d33, top: "crew", pants: 0x7c6a54, shoes: 0x1c1d20, strap: 0xc39a5b },
  },
  lights: { sky: [0xeaf1ff, 1.2], ground: 0xb79f86, key: [0xffe3bd, 2.5], fill: [0xffdcb4, 0.75], shadow: { left: -29, right: 29, top: 20, bottom: -20 } },

  plans: {
    piano: { obstacles: [[0, 0, 0.95], [-0.2, -0.9, 0.75], [0, 1.25, 0.4]] },
    olive: { obstacles: [[0, 0, 0.75]] },
  },
  pieces: [
    ...PODS.map((at) => ({ kind: "pod", at })),
    { kind: "counter", at: [0, CORE.z] },
    { kind: "highTable", at: [-3.4, -4.9] },
    { kind: "tv", at: [5, -3.9, -0.12] },
    { kind: "cooler", at: [7, -9.9] },
    { kind: "meetingTable", at: [14.2, -8] },
    { kind: "board", at: [13.4, Z0 + 0.55] },
    { kind: "whiteboard", at: [ROOM.x + 0.1, -8.4, HALF] },
    { kind: "booth", at: [X - 1.5, -3.7] },
    { kind: "studio", at: [-13.4, Z0 + 0.4] },
    { kind: "editDesk", at: EDIT },
    { kind: "lounge", at: [-X + 0.5, 7.4] },
    { kind: "library", at: [X - 0.05, 6.6] },
    { kind: "printer", at: [-X + 1.1, 0.6, HALF] },
    { kind: "collab", at: [-1.6, 8.6] },
    { kind: "piano", at: [8.8, 9, -0.5] },
    { kind: "olive", at: [-12.6, 5.6] },
    { kind: "olive", at: [13.4, 3.2] },
    ...[[-21.4, -5.6, 0], [-20.1, -7.7, 2], [7.9, -5.4, 1], [-12.9, 11, 2], [21.3, 1.9, 2]].map(([x, z, variant]) => ({ kind: "plant", at: [x, z], variant })),
  ],
  desks: [
    ...podDesks(PODS[0], [[0, 1], [2, 1], null, [1, -1]]),
    ...podDesks(PODS[1], [null, null, [4, 1]]),
    ...podDesks(PODS[2]).filter((_, i) => i === 0 || i === 3),
    { at: [...toWorld(EDIT, 0, 1.1), EDIT[2]], who: 3, pair: 1 },
  ],
  // The core, and the meeting room's glass.
  obstacles: [...line(CORE.x0 + 0.3, CORE.z - 0.3, CORE.x1 - 0.3, CORE.z - 0.3, 0.6, 0.45), ...line(ROOM.x, Z0, ROOM.x, ROOM.z, 0.5, 0.2), ...line(ROOM.door[1] + 0.2, ROOM.z, X, ROOM.z, 0.5, 0.2)],
  stops: { window: [[-21.3, -2.8, -30, -2.8, "sip"], [21.3, 0.1, 30, 0.1, "sip"], [-21.3, 3.3, -30, 3.3, "sip"]] },

  opening: { at: [0, 0, -1.6], dir: [0, 0.66, 0.75], half: 23.5, near: 6 },
  pan: { x0: -20, x1: 20, z0: -13, z1: 11 },
  areas: {
    desks: { from: [-2, 9.5, 15.5], at: [-2, 0.8, 1.6] },
    meeting: { from: [13.6, 7, 3.4], at: [14.4, 1, -8] },
    kitchen: { from: [-1.6, 5.6, 2.8], at: [-1.8, 1.1, -7.4] },
    studio: { from: [-13.8, 6, 4], at: [-14, 1, -8] },
    lounge: { from: [-11, 5.5, 16.5], at: [-19, 0.8, 6.4] },
    library: { from: [10.5, 5.6, 14.5], at: [20.2, 1, 6.2] },
  },

  build(p, THREE) {
    const { kit, R, strings, zone, slab, flat, rug, lamp, sign, logo, wallClock, mats } = p;
    const { M, add, box, cyl, ball, shape, tube } = kit;
    const marble = M(0xffffff, { map: slabs(THREE, R, [38, 9, 90], 2, [1, 1], 26), roughness: 0.18, envMapIntensity: 0.8 });
    const brass = M(BRASS, { metalness: 0.75, roughness: 0.3, envMapIntensity: 1 }), dark = M(0x24262a, { roughness: 0.4, metalness: 0.5 });

    // ---------- the floor: chevron walnut, marble before the kitchen ----------
    zone((g) => {
      const wood = chevron(THREE, R, [25, 32, 35], [1 / 4.4, 1 / 4.4]);
      flat(add(slab(plan(-0.3), -0.004, 0.5), dark, 0, 0, 0, g));
      flat(add(slab(plan(-0.1), 0, 0.02), M(0xffffff, { map: wood, roughness: 0.4, envMapIntensity: 0.4 }), 0, 0, 0, g));
      const stone = slabs(THREE, R, [38, 9, 84], 2, [1 / 3, 1 / 3], 26);
      flat(add(slab([[-8.6, -9.1], [5.8, -9.1], [5.8, -6.2], [-8.6, -6.2]], 0.012, 0.01), M(0xffffff, { map: stone, roughness: 0.2, envMapIntensity: 0.6 }), 0, 0, 0, g));
      for (const [x, z, w, d] of [[-1.4, -6.19, 14.4, 0.05]]) flat(box(w, 0.016, d, brass, x, 0.008, z, g, 0));
    });
    rug(23, 7.6, "#5b6468", 0x4a5256, -0.4, 1.5);
    rug(5.4, 4.6, "#8d7c62", 0xb98d4f, -18.9, 7.5);
    rug(10.4, 6, "#3f5a50", 0x33493f, 15, -8.1);
    rug(5, 6.6, "#6a5a4c", 0xb98d4f, 19.2, 6.8);
    rug(6.6, 3.6, "#77746c", 0x5f5c55, -1.6, 8.6);

    // ---------- the glass, and the marble core ----------
    const edge = plan(0), sides = [[5, 0, 7], [0, 1, 4], [1, 2, 13], [2, 3, 4], [3, 4, 7]];
    for (const [a, b, bays] of sides) zone((g) => glazed(p, g, edge[a], edge[b], { h: H, bays, mat: dark, rails: [0.9], post: [0.06, 0.2] }));
    zone((g) => {
      const w = CORE.x1 - CORE.x0, mid = (CORE.x0 + CORE.x1) / 2, z = CORE.z - 0.3;
      add(metreBox(THREE, w, H, 0.58, mid, H / 2, 0, 3.4), marble, mid, H / 2, z, g);
      box(w + 0.02, 0.05, 0.6, brass, mid, H - 0.3, z, g, 0);
      // A lit brass shelf of glasses and bottles over the counter.
      for (const y of [1.75, 2.3]) {
        box(4.4, 0.04, 0.24, brass, -2.4, y, CORE.z + 0.13, g, 0.005);
        flat(box(4.3, 0.012, 0.03, mats.warm, -2.4, y - 0.027, CORE.z + 0.03, g, 0));
        for (let i = 0; i < 22; i++) {
          const x = -4.45 + i * 0.195, c = [0x3c6b4f, 0x8a5a2b, 0xd9e4e8, 0x6d2733, 0xc9b27a][(i * 3 + Math.round(y)) % 5];
          if (i % 7 === 5) continue;
          shape([[0, 0.035, 0.035], [0.17, 0.038, 0.038], [0.22, 0.014, 0.014], [0.29, 0.013, 0.013]], M(c, { roughness: 0.1, transparent: true, opacity: 0.85, envMapIntensity: 1 }), x, y + 0.02, CORE.z + 0.14, g, 10);
        }
      }
    });

    // ---------- the meeting room: dark glass, walnut behind the screen ----------
    zone((g) => {
      const [d0, d1] = ROOM.door, o = { h: H, mat: dark, post: [0.05, 0.08] };
      glazed(p, g, [ROOM.x, Z0], [ROOM.x, ROOM.z], { ...o, bays: 5 });
      glazed(p, g, [d1, ROOM.z], [X, ROOM.z], { ...o, bays: 6 });
      box(d1 - ROOM.x, 0.08, 0.08, dark, (d1 + ROOM.x) / 2, H - 0.04, ROOM.z, g, 0);
      box(0.05, H, 0.08, dark, d0 - 0.05, H / 2, ROOM.z, g, 0);
      box(6, 3.4, 0.1, mats.walnut, 13.4, 1.7, Z0 + 0.45, g, 0.01);
      slats(p, g, 10.5, 16.35, Z0 + 0.52, 3.4, mats.walnut, 0.16);
      box(3, 1.6, 0.06, mats.walnut, ROOM.x + 0.06, 1.65, -8.4, g, 0.01).rotation.y = HALF;
    });
    sign(strings.meeting_room, "#24262a", 1.5, 12.6, H - 0.45, ROOM.z + 0.06, 0, "#e7cf9f");

    // ---------- the right wall behind the books and the booth: fluted walnut ----------
    zone((g) => {
      box(0.16, H, 9.4, mats.walnut, X + 0.02, H / 2, 6.9, g, 0);
      for (let z = 2.3; z < 11.6; z += 0.19) if (z < 2.9 || z > 10.3) cyl(0.07, 0.07, H, mats.walnut, X - 0.06, H / 2, z, g, 8);
    });

    // ---------- furniture only Skyline has ----------
    p.extend({
      // A grand piano, its lid up, and the stool.
      piano(g) {
        const gloss = M(0x121316, { roughness: 0.08, envMapIntensity: 1.3 }), body = [[-0.74, 0.55], [0.74, 0.55], [0.74, -0.1], [0.6, -0.55], [0.25, -0.85], [0.05, -1.3], [-0.3, -1.55], [-0.62, -1.45], [-0.74, -1.1]];
        add(slab(body, 0.98, 0.3), gloss, 0, 0, 0, g);
        add(slab(body.map(([x, z]) => [x * 0.93, z * 0.95 - 0.02]), 0.985, 0.01), M(0x8a6a35, { metalness: 0.5, roughness: 0.4 }), 0, 0, 0, g);
        const lid = kit.group(-0.74, 1.0, 0, 0, g);
        lid.rotation.z = 0.62;
        add(slab(body.filter(([, z]) => z < 0.5).map(([x, z]) => [x + 0.74, Math.min(z, 0.15)]), 0.02, 0.025), gloss, 0, 0, 0, lid);
        tube([[0.55, 0.98, -0.35], [0.42, 1.72, -0.35]], 0.012, brass, g);
        box(1.48, 0.1, 0.3, gloss, 0, 0.74, 0.66, g, 0.02);
        box(1.24, 0.02, 0.15, mats.white, 0, 0.8, 0.68, g, 0);
        for (let i = 0; i < 35; i++) if (![2, 6].includes(i % 7)) box(0.018, 0.02, 0.09, mats.black, -0.6 + i * 0.0353, 0.815, 0.65, g, 0);
        box(0.8, 0.26, 0.02, gloss, 0, 1.12, 0.36, g, 0.005).rotation.x = -0.25;
        for (const [x, z] of [[-0.62, 0.45], [0.62, 0.45], [-0.3, -1.25]]) cyl(0.055, 0.035, 0.68, gloss, x, 0.34, z, g);
        box(0.62, 0.09, 0.34, M(0x24513f, { roughness: 0.6 }), 0, 0.48, 1.25, g, 0.03);
        for (const sx of [-1, 1]) for (const sz of [-1, 1]) cyl(0.018, 0.014, 0.44, gloss, sx * 0.25, 0.22, 1.25 + sz * 0.12, g);
      },
      // An olive tree in a brass-banded tub.
      olive(g) {
        shape([[0, 0.5, 0.5], [0.05, 0.54, 0.54], [0.62, 0.6, 0.6], [0.64, 0.5, 0.5]], M(0x26292d, { roughness: 0.5 }), 0, 0, 0, g, 40);
        cyl(0.606, 0.6, 0.05, brass, 0, 0.5, 0, g, 40);
        cyl(0.5, 0.5, 0.02, M(0x3b2f26, { roughness: 1 }), 0, 0.65, 0, g, 32);
        indoorTree(p, THREE, g, { y: 0.6, bark: 0x6f6252, trunk: 0.05, leaf: [0.05, 0.17], dense: 230, greens: [0x7d9272, 0x5f7a5a, 0x94a587], blobs: [[0, 2.6, 0, 0.65], [0.5, 2.3, 0.25, 0.45], [-0.45, 2.35, 0.3, 0.45], [0.05, 2.25, -0.5, 0.45]] });
      },
    });

    // ---------- lights, signs, the name and the clock ----------
    zone((g) => {
      // Brass rings of light over the desks.
      for (const [x, z] of PODS) for (const [r, y] of [[1.15, 2.75], [0.7, 3.05]]) {
        const ring = flat(add(new THREE.TorusGeometry(r, 0.022, 8, 56), brass, x, y, z, g));
        ring.rotation.x = HALF;
        flat(add(new THREE.TorusGeometry(r, 0.014, 6, 56), mats.warm, x, y - 0.02, z, g)).rotation.x = HALF;
        for (let i = 0; i < 3; i++) flat(cyl(0.004, 0.004, H - y, mats.black, x + Math.cos(i * 2.1) * r, (H + y) / 2, z + Math.sin(i * 2.1) * r, g, 5));
      }
    });
    sign(strings.kitchen, "#24262a", 1.3, 2.6, 2.6, CORE.z + 0.03, 0, "#e7cf9f");
    sign(strings.library, "#24262a", 1.3, X - 0.14, 3.1, 6.6, -HALF, "#e7cf9f");
    logo(CORE.x0 + 1.5, 3.2, CORE.z + 0.03);
    return wallClock(3.9, 2.6, CORE.z + 0.03);
  },

  landscape: {
    haze: 0xdfe3e6,
    sky: ["#6d9fd0", "#f0d9bd"],
    ground: [0x6f7377, 0x7b7f82, 0x84868a, 0x8d8f92],
    stone: 0x3a3c40,
    land: () => DOWN,
    plant() {},
    extras({ THREE, root, R }) {
      const river = (x, z) => Math.abs(z + 150 + Math.sin(x / 70) * 30) < 34, park = (x, z) => x > 46 && x < 118 && z > -98 && z < -24;
      city(THREE, root, R, {
        y: DOWN, reach: 330,
        plan(x, z) {
          const far = Math.hypot(x, z);
          if (river(x, z) || park(x, z)) return 0;
          // Ours stands here; its neighbours stay below this floor, and clear of the camera.
          if (Math.abs(x) < 34 && Math.abs(z) < 30) return 0;
          const near = far < 95 || z > -10, centre = Math.max(0, 1 - Math.hypot(x + 60, z + 90) / 230);
          const h = 22 + R() * 45 + centre * (40 + R() * 90);
          return Math.min(h, near ? -DOWN - 22 - R() * 30 : -DOWN + 48);
        },
      });
      const o = props(THREE);
      // The tower under this floor, the park and the river.
      o.put(new THREE.PlaneGeometry(700, 72, 60, 1).rotateX(-HALF), 0x5d8ba8, 0, DOWN + 0.5, -150);
      o.box(74, 0.4, 76, 0x5f8f4d, 82, DOWN + 0.4, -61);
      for (let i = 0; i < 130; i++) o.put(new THREE.IcosahedronGeometry(2.6 + R() * 2, 0), i % 3 ? 0x4b7d40 : 0x6b9a52, 48 + R() * 68, DOWN + 3, -96 + R() * 70);
      for (const x of [-120, -28, 64, 156]) o.box(13, 2, 84, 0xb7b4ac, x - 4, DOWN + 3, -150);
      o.box(2 * X + 0.5, 0.35, 0.5, 0x2d2f33, 0, -0.5, Z1 + 0.3);
      o.done(root);
      // Its own floors below: glass between slim fins, some of them lit.
      const windows = drawn(THREE, 512, 512, (x, w) => {
        for (let r = 0; r < 4; r++) {
          const y = r * 128, sky = x.createLinearGradient(0, y, 0, y + 128);
          sky.addColorStop(0, "#7f9bb3");
          sky.addColorStop(1, "#3e5468");
          x.fillStyle = sky;
          x.fillRect(0, y, w, 128);
          for (let c = 0; c < 8; c++) if (R() < 0.22) {
            x.fillStyle = `rgba(255,222,160,${0.25 + R() * 0.35})`;
            x.fillRect(c * 64, y + 18, 64, 92);
          }
          x.fillStyle = "#c9ced2";
          x.fillRect(0, y, w, 14);
        }
        x.fillStyle = "#2c3237";
        for (let c = 0; c < 8; c++) x.fillRect(c * 64, 0, 5, w);
      }, [1, 1]);
      const shaft = new THREE.Mesh(metreBox(THREE, 2 * X - 1, -DOWN, Z1 - Z0 - 1.5, 0, 0, 0, 14), new THREE.MeshLambertMaterial({ map: windows }));
      shaft.position.set(0, DOWN / 2 - 0.7, (Z0 + Z1) / 2 + 0.6);
      root.add(shaft);
    },
  },
};
