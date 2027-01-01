// Greenhouse: three glass domes grown into each other, full of plants. The big dome in the middle has
// a round desk about a planter, the kitchen and a fish pool; the left one a round timber meeting room,
// the lounge and the books; the right one the studio and the big table. The domes are cut away
// towards the camera, so only their lattice at the back stands. Outside, a park in a city.

// A retry after a failed download asks for parts.js anew too: browsers remember a failed address.
const Q = new URL(import.meta.url).search, V = Q.replace(/&?try=\d+/, "");
const [{ toWorld }, { HALF, disc, indoorTree, near, planting, props, ribbon, slabs, slats, step }] = await Promise.all([import("../floor.js" + V), import("./parts.js" + Q)]);

/// The domes: centre and radius, and how high each rises at the back.
const DOMES = [[-18, 1, 10.6, 8.2], [0, -1, 13.6, 10.4], [18, 1, 10.6, 8.2]], H = 4;
/// The outline of the three circles together, `d` metres in.
const plan = (d) => {
  const [[lx, lz, lr], [cx, cz, cr], [rx, rz, rr]] = DOMES.map(([x, z, r]) => [x, z, r - d]);
  const inAny = (x, z, skip) => [[lx, lz, lr], [cx, cz, cr], [rx, rz, rr]].some(([a, b, r], i) => i !== skip && Math.hypot(x - a, z - b) < r);
  const arc = (x, z, r, from, skip) => Array.from({ length: 96 }, (_, i) => from + (i / 96) * 6.28319).map((a) => [x + Math.cos(a) * r, z + Math.sin(a) * r]).filter(([a, b]) => !inAny(a, b, skip));
  const middle = arc(cx, cz, cr, Math.PI, 1);
  return [...arc(lx, lz, lr, 0, 0), ...middle.filter(([, z]) => z < cz), ...arc(rx, rz, rr, -Math.PI, 2), ...middle.filter(([, z]) => z >= cz)];
};
const RING = [0, 1.2, 0.3], NEST = { x: -18.4, z: -3.6, r: 3.55 }, EDIT = [20.8, 0.5, -0.5], PAIR = [-5, 7.9, 0.3];
/// Place `i` of the five round the ring desk, `out` metres from its middle.
const petal = (i, out) => {
  const a = (i * 2 * Math.PI) / 5;
  return [...toWorld(RING, Math.sin(a) * out, Math.cos(a) * out), RING[2] + a];
};
/// The round meeting room's wall runs between these angles (0 is +x, clockwise from above).
const WALL = [1.15, 6.7];
const BEDS = [[-26.4, -3.4, 1], [-12.2, -6.4, 0.9], [-9.4, 5.6, 1.1], [9.3, 5.9, 1.1], [11.3, -7.2, 0.9], [25.9, 4.4, 1], [25.3, -4.4, 0.9], [-24.6, 7.6, 0.9], [9.1, -8.9, 0.8], [13.4, 8, 0.9]];

export default {
  id: "greenhouse",
  height: H,
  footprint: plan(0),
  terrace: plan(-1.5),
  outline: plan(0.5),
  look: {
    wall: 0xf7f6f1, frame: 0xf1f2ef, oak: [32, 46, 62], walnut: [28, 40, 45], desk: [34, 48, 68], steel: 0xf1f2ef,
    cabinet: 0x8ba384, cabinetInside: 0x66795f, machine: 0xe9e6dc, pendant: 0xc9a66b, stool: 0xc99c66,
    booth: [0x56775b, 0x8fae8d], meetingChair: 0x6f9070, bench: 0x8fae8d,
    sofa: 0x7c9a78, cushions: [0xe8ddc2, 0xd98b5f], armchair: 0xd9b98a, reading: 0xd9b98a, felt: 0x8fae8d,
    chair: [0x5f7f62, 0xdfe3dc], pots: [0xd08a5e, 0xf1efe6, 0x8ba384],
  },
  // Linen and cotton in leaf, clay and sand.
  clothes: {
    E1: { shirt: 0xe9dfc7, top: "shirt", pants: 0x6b7f5c, shoes: 0xc49a6a, strap: 0x4f7a55 },
    E2: { shirt: 0x5f8f63, top: "tee", pants: 0xcbb891, shoes: 0xf1efe6, strap: 0xe8ddc2 },
    E3: { shirt: 0xd98b5f, top: "crew", pants: 0xe3d8c0, shoes: 0xc49a6a, strap: 0x4f7a55 },
    E4: { shirt: 0xa9c29d, top: "shirt", pants: 0x5d5547, shoes: 0xc49a6a, strap: 0xe8ddc2 },
    E5: { shirt: 0xf1ead8, top: "print", print: 0x4f8a55, pants: 0x4f6b52, shoes: 0xf1efe6, strap: 0xd98b5f },
  },
  lights: { sky: [0xf2faf2, 1.35], ground: 0xc8cfa9, key: [0xfff2d6, 2.3], fill: [0xf5f2da, 0.65], shadow: { left: -32, right: 32, top: 22, bottom: -20 } },

  plans: {
    ringDesk: { obstacles: [[0, 0, 2.35]] },
    roundTable: {
      obstacles: [[0, 0, 1.55]],
      stops: { standup: [0, 1, 2, 3, 4, 5].map((i) => [Math.sin(i * 1.047 + 0.52) * 2.05, Math.cos(i * 1.047 + 0.52) * 2.05, 0, 0, "stand"]) },
    },
    pairDesk: { obstacles: [[-0.55, 0, 0.95], [0.55, 0, 0.95]] },
    pool: { obstacles: [[0, 0, 1.85]] },
    bed: { obstacles: [[0, 0, 1]] },
    tree: { obstacles: [[0, 0, 1.15]] },
  },
  pieces: [
    { kind: "ringDesk", at: RING },
    { kind: "pairDesk", at: PAIR },
    { kind: "counter", at: [1.3, -12.5] },
    { kind: "highTable", at: [1.6, -7.9] },
    { kind: "tv", at: [7.2, -3.9, -0.5] },
    { kind: "cooler", at: [7.1, -9.9] },
    { kind: "booth", at: [-8.8, -9.5, 0.75] },
    { kind: "pool", at: [3.8, 9] },
    { kind: "tree", at: [-8.5, -2.6] },
    { kind: "tree", at: [10.8, 1.6] },
    { kind: "roundTable", at: [NEST.x, NEST.z] },
    { kind: "board", at: [NEST.x, NEST.z - NEST.r + 0.12] },
    { kind: "whiteboard", at: [NEST.x - NEST.r + 0.14, NEST.z, HALF] },
    { kind: "library", at: [-25.4, 3.3, Math.PI] },
    { kind: "lounge", at: [-18.6, 6.9] },
    { kind: "studio", at: [17.4, -8] },
    { kind: "editDesk", at: EDIT },
    { kind: "collab", at: [18, 6.9] },
    { kind: "printer", at: [14, -2.9, 0.4] },
    ...BEDS.map(([x, z, size], i) => ({ kind: "bed", at: [x, z, i], size })),
    ...[[-13.2, 0.6, 0], [26.6, 0.4, 1], [5.6, 4.9, 2], [-3.3, -4.6, 1]].map(([x, z, variant]) => ({ kind: "plant", at: [x, z], variant })),
  ],
  // Sofia, Daniel, Maya and Priya round the planter, Kenji by the studio.
  desks: [
    { at: petal(0, 2.95), who: 2, pair: 1 },
    { at: petal(1, 2.95) },
    { at: petal(2, 2.95), who: 1, pair: 1 },
    { at: petal(3, 2.95), who: 0, pair: -1 },
    { at: petal(4, 2.95), who: 4, pair: 1 },
    { at: [...toWorld(PAIR, 0, 1.45), PAIR[2]] },
    { at: [...toWorld(PAIR, 0, -1.45), PAIR[2] + Math.PI] },
    { at: [...toWorld(EDIT, 0, 1.1), EDIT[2]], who: 3, pair: 1 },
  ],
  obstacles: Array.from({ length: 41 }, (_, i) => WALL[0] + ((WALL[1] - WALL[0]) * i) / 40).map((a) => [NEST.x + Math.cos(a) * NEST.r, NEST.z + Math.sin(a) * NEST.r, 0.2]),
  stops: { window: [[11.2, -4.6, 20, -14, "sip"], [-12.9, 4, -12, 20, "sip"]] },

  opening: { at: [0, 0, -0.6], dir: [0, 0.66, 0.75], half: 26, near: 9 },
  pan: { x0: -25, x1: 25, z0: -13, z1: 11 },
  areas: {
    desks: { from: [0, 9.5, 13.5], at: [0, 0.8, 0.6] },
    meeting: { from: [-16.6, 8, 5.6], at: [-18.2, 0.9, -3.8] },
    kitchen: { from: [0.4, 6.4, 0.6], at: [0.2, 1.1, -9.8] },
    studio: { from: [17.4, 6.8, 5], at: [18, 1, -4.4] },
    lounge: { from: [-12.6, 6, 15.6], at: [-17, 0.7, 6.6] },
    library: { from: [-15.6, 6, 11.6], at: [-23.6, 1, 3.2] },
  },

  build(p, THREE) {
    const { kit, R, strings, zone, slab, flat, lamp, sign, logo, wallClock, mats, mug } = p;
    const { M, add, box, cyl, ball, shape, tube } = kit;
    const white = M(0xf3f4f1, { roughness: 0.5 }), deckMap = mats.oak.map.clone();
    deckMap.wrapS = deckMap.wrapT = THREE.RepeatWrapping;
    deckMap.repeat.set(0.4, 0.8);
    deckMap.needsUpdate = true;
    const deck = M(0xffffff, { map: deckMap, roughness: 0.65 });

    // ---------- the floor: warm stone, round timber decks, moss under the plants ----------
    zone((g) => {
      const stone = slabs(THREE, R, [40, 20, 75], 5, [1 / 5, 1 / 5]);
      flat(add(slab(plan(-0.25), -0.004, 0.4), M(0xd8d2c2), 0, 0, 0, g));
      flat(add(slab(plan(-0.1), 0, 0.02), M(0xffffff, { map: stone, roughness: 0.5, envMapIntensity: 0.3 }), 0, 0, 0, g));
      for (const [x, z, r] of [[RING[0], RING[1], 4.5], [NEST.x, NEST.z, NEST.r], [-17, 7, 3.2], [18, 6.9, 3.1]]) {
        flat(add(slab(disc(x, z, r, 72), 0.02, 0.02), deck, 0, 0, 0, g));
        // The joints between the deck's boards.
        for (let o = -r + 0.3; o < r; o += 0.3) flat(box(2 * Math.sqrt(r * r - o * o), 0.004, 0.012, M(0x8b6a45), x, 0.021, z + o, g, 0));
      }
      const moss = M(0xffffff, { map: p.carpet("#6f9a55", [1, 1]), roughness: 1, envMapIntensity: 0.1 });
      for (const [x, z, s] of BEDS) flat(add(slab(disc(x, z, s * 1.25, 28), 0.014, 0.012), moss, 0, 0, 0, g));
    });

    // ---------- the domes' lattice, standing at the back ----------
    for (const [x, z, r, high] of DOMES) zone((g) => {
      const ico = new THREE.IcosahedronGeometry(1, 3), q = ico.attributes.position, seen = new Set(), v = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3()];
      const up = (a) => a.y > -0.02 && a.y < 0.86 && a.z < -0.2 - a.y * 0.15;
      const at = (a) => {
        const y = Math.max(0, a.y), flatR = Math.hypot(a.x, a.z) || 1, k = a.y < 0.1 ? 1 / flatR : 1;
        return [a.x * k * r, y < 0.1 ? 0 : y * high, a.z * k * r];
      };
      // A joint inside a neighbouring dome is open: that is the way through.
      const open = ([a, , b]) => DOMES.some(([ox, oz, or]) => (ox !== x || oz !== z) && Math.hypot(a + x - ox, b + z - oz) < or - 0.6);
      const panes = [], idx = [];
      for (let i = 0; i < q.count; i += 3) {
        v.forEach((w, k) => w.fromBufferAttribute(q, i + k));
        if (!v.every(up)) continue;
        const pts = v.map(at);
        if (pts.some(open)) continue;
        for (const pt of pts) idx.push(panes.push(...pt) / 3 - 1);
        for (let k = 0; k < 3; k++) {
          const a = pts[k], b = pts[(k + 1) % 3], key = [a, b].map((e) => e.map((n) => n.toFixed(1)).join()).sort().join("|");
          if (seen.has(key)) continue;
          seen.add(key);
          const from = new THREE.Vector3(...a), dir = new THREE.Vector3(...b).sub(from), rod = flat(add(new THREE.CylinderGeometry(0.05, 0.05, dir.length(), 6, 1, true), white, 0, 0, 0, g));
          rod.position.copy(from).addScaledVector(dir, 0.5);
          rod.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), dir.normalize());
        }
      }
      ico.dispose();
      const glass = new THREE.BufferGeometry();
      glass.setAttribute("position", new THREE.Float32BufferAttribute(panes, 3));
      glass.setAttribute("uv", new THREE.Float32BufferAttribute(new Float32Array((panes.length / 3) * 2), 2));
      glass.setIndex(idx);
      glass.computeVertexNormals();
      const m = flat(add(glass, M(0xe2f2ee, { transparent: true, opacity: 0.1, roughness: 0.05, metalness: 0.1, depthWrite: false, side: THREE.DoubleSide, envMapIntensity: 0.9 }), 0, 0, 0, g));
      m.renderOrder = 1;
    }, [x, z]);
    // A low white curb round the whole floor.
    zone((g) => {
      const outer = plan(-0.12);
      for (let i = 0; i < outer.length; i++) {
        const j = (i + 1) % outer.length, [a, b] = [outer[i], outer[j]], len = Math.hypot(b[0] - a[0], b[1] - a[1]);
        if (len > 2) continue;
        flat(box(len + 0.05, 0.22, 0.2, white, (a[0] + b[0]) / 2, 0.11, (a[1] + b[1]) / 2, g, 0)).rotation.y = Math.atan2(a[1] - b[1], b[0] - a[0]);
      }
    });

    // ---------- the round meeting room: upright timber slats, low towards the camera ----------
    zone((g) => {
      const n = 96;
      for (let i = 0; i <= n; i++) {
        const a = WALL[0] + ((WALL[1] - WALL[0]) * i) / n, back = Math.sin(a);
        // The screen and the whiteboard hang on panels of their own.
        if (back < -0.82 || Math.cos(a) < -0.9) continue;
        const h = back < -0.1 ? 3 : back < 0.25 ? 3 - (back + 0.1) * 5 : 1.25;
        box(0.05, h, 0.13, mats.oak, NEST.x + Math.cos(a) * NEST.r, h / 2, NEST.z + Math.sin(a) * NEST.r, g, 0).rotation.y = -a + HALF;
      }
      box(4.1, 2.9, 0.06, mats.oak, NEST.x, 1.5, NEST.z - NEST.r + 0.09, g, 0.01);
      box(0.06, 1.7, 3.1, mats.oak, NEST.x - NEST.r + 0.1, 1.65, NEST.z, g, 0.01);
    });
    sign(strings.meeting_room, "#56775b", 1.4, NEST.x + 1.2, 1.02, NEST.z + NEST.r + 0.02, 0.35);

    // ---------- furniture only the Greenhouse has ----------
    const soil = M(0x46372a, { roughness: 1 });
    p.extend({
      // Five desks in a ring round a planter.
      ringDesk(g) {
        const inner = 1.28, outer = 2.55;
        for (let i = 0; i < 5; i++) {
          const a = (i * 2 * Math.PI) / 5, h = Math.PI / 5 - 0.012, s = kit.group(0, 0, 0, a, g), arc = (r, from, to) => Array.from({ length: 9 }, (_, k) => from + ((to - from) * k) / 8).map((t) => [Math.sin(t) * r, Math.cos(t) * r]);
          add(slab([...arc(outer, -h, h), ...arc(inner, h, -h)], 0.773, 0.036), M(0xffffff, { map: deckMap, roughness: 0.45 }), 0, 0, 0, s);
          // A screen of moss-green felt between neighbours.
          const f = kit.group(0, 0, 0, Math.PI / 5, s);
          box(0.03, 0.34, 1.1, M([0x6f9070, 0xd98b5f, 0x8fae8d, 0xe0c27e, 0x56775b][i], { roughness: 1 }), 0, 0.95, 1.86, f, 0.01);
          for (const r of [1.5, 2.3]) cyl(0.025, 0.035, 0.74, white, 0, 0.37, r, f);
        }
        shape([[0, 0.92, 0.92], [0.1, 1.0, 1.0], [0.84, 1.12, 1.12], [0.9, 1.12, 1.12], [0.91, 0.98, 0.98]], white, 0, 0, 0, g, 48);
        cyl(0.98, 0.98, 0.02, soil, 0, 0.92, 0, g, 40);
        planting(p, THREE, g, 0.9, 0.88, { tall: 0.8, accent: 0xe8705a });
      },
      pairDesk(g) {
        for (const s of [0, 1]) {
          const d = kit.group(0, 0, s ? -0.42 : 0.42, s * Math.PI, g);
          box(2.1, 0.036, 0.82, mats.deskTop, 0, 0.755, 0, d, 0.015);
          for (const x of [-0.92, 0.92]) for (const z of [-0.3, 0.3]) cyl(0.025, 0.035, 0.74, white, x, 0.37, z, d);
        }
        // A trough of ferns down the middle.
        box(1.9, 0.14, 0.16, white, 0, 0.84, 0, g, 0.02);
        for (let i = 0; i < 6; i++) planting(p, THREE, kit.group(-0.8 + i * 0.32, 0, 0, i, g), 0.14, 0.9, { tall: 0.35 });
      },
      roundTable(g) {
        shape([[0, 1.02, 1.02], [0.012, 1.05, 1.05], [0.04, 1.05, 1.05], [0.05, 1.02, 1.02]], mats.oak, 0, 0.725, 0, g, 64);
        shape([[0, 0.45, 0.45], [0.03, 0.42, 0.42], [0.12, 0.15, 0.15], [0.6, 0.12, 0.12], [0.73, 0.3, 0.3]], white, 0, 0, 0, g, 40);
        const cloth = M(p.look.meetingChair, { roughness: 0.95 });
        for (let i = 0; i < 6; i++) {
          const a = i * 1.047, c = kit.group(Math.sin(a) * 1.25, 0, Math.cos(a) * 1.25, a, g);
          shape([[0, 0.2, 0.2], [0.05, 0.24, 0.24], [0.3, 0.25, 0.25], [0.42, 0.23, 0.23], [0.45, 0.19, 0.19]], cloth, 0, 0, 0, c, 28);
          if (i % 2) mug(g, Math.sin(a + 0.25) * 0.75, 0.775, Math.cos(a + 0.25) * 0.75);
        }
        box(0.24, 0.1, 0.24, M(0xd08a5e, { roughness: 0.8 }), 0, 0.825, 0, g, 0.03);
        planting(p, THREE, g, 0.18, 0.87, { tall: 0.35 });
        lamp(g, 1.5, 0, 2.7, 0);
      },
      // The fish pool: a stone rim, dark water, lilies and koi.
      pool(g) {
        add(new THREE.TorusGeometry(1.6, 0.16, 10, 64), M(0xcfc8b8, { roughness: 0.9 }), 0, 0.11, 0, g).rotation.x = HALF;
        flat(cyl(1.55, 1.55, 0.05, M(0x2f5f5c, { roughness: 0.06, envMapIntensity: 1.3 }), 0, 0.15, 0, g, 56));
        for (const [x, z, s] of [[0.7, 0.5, 0.2], [0.95, 0.15, 0.15], [-0.2, -0.85, 0.19], [-1.1, 0.5, 0.17], [0.35, 0.85, 0.14]]) flat(cyl(s, s, 0.008, M(0x5c9a54, { roughness: 0.5 }), x, 0.183, z, g, 18));
        ball(0.06, M(0xf3c4d2), 0.7, 0.22, 0.5, g);
        for (const [x, z, a, c] of [[0.1, 0.2, 0.5, 0xf08a3c], [-0.5, -0.3, 2.2, 0xf6f1e6], [0.5, -0.5, 3.9, 0xe8603c], [-1.1, 0.1, 1.1, 0xf08a3c]]) {
          const f = kit.group(x, 0.178, z, a, g), m = M(c, { roughness: 0.4 });
          flat(ball(0.1, m, 0, 0, 0, f)).scale.set(1.5, 0.08, 0.5);
          flat(ball(0.05, m, -0.18, 0, 0, f)).scale.set(1.1, 0.08, 1);
        }
      },
      bed(g, { size }) {
        const pale = M(0xe4dfd1, { roughness: 0.85 }), r = size * 0.95;
        shape([[0, r * 0.92, r * 0.92], [0.06, r, r], [0.42, r * 0.97, r * 0.97], [0.45, r * 0.85, r * 0.85]], pale, 0, 0, 0, g, 36);
        cyl(r * 0.86, r * 0.86, 0.02, soil, 0, 0.46, 0, g, 30);
        planting(p, THREE, g, r, 0.43, { tall: 1.35, accent: R() < 0.5 ? [0xe8705a, 0xf0c255, 0xe79ac0][Math.floor(R() * 3)] : undefined });
      },
      tree(g) {
        shape([[0, 0.9, 0.9], [0.08, 1, 1], [0.44, 0.97, 0.97], [0.46, 0.8, 0.8]], M(0xd08a5e, { roughness: 0.85 }), 0, 0, 0, g, 44);
        cyl(0.82, 0.82, 0.02, soil, 0, 0.47, 0, g, 36);
        planting(p, THREE, g, 0.75, 0.44, { tall: 0.55 });
        indoorTree(p, THREE, g, { y: 0.44, trunk: 0.08, leaf: [0.14, 0.3], dense: 150, greens: [0x3f8848, 0x5ea257, 0x2f7340], blobs: [[0, 3.7, 0, 1.05], [0.85, 3.2, 0.3, 0.75], [-0.8, 3.3, 0.35, 0.75], [0.05, 3.1, -0.9, 0.75]] });
      },
    });

    // ---------- hanging baskets, lights, signs and the clock ----------
    zone((g) => {
      for (const [x, y, z] of [[-6.6, 4.6, -8.6], [-2.8, 5.2, -9.6], [5.6, 4.9, -9.2], [10.2, 4.2, -6.6], [-22.6, 4.2, -5.4], [-13.9, 4, -6.3], [14.2, 4.1, -6.2], [22.8, 4.1, -5.8]]) {
        const b = kit.group(x, y, z, x, g);
        shape([[0, 0.08, 0.08], [0.1, 0.2, 0.2], [0.2, 0.24, 0.24], [0.21, 0.2, 0.2]], M(0xc9a66b, { roughness: 1 }), 0, 0, 0, b, 20);
        planting(p, THREE, b, 0.34, 0.16, { tall: 0.5 });
        for (let i = 0; i < 12; i++) {
          const a = i * 0.524, c = Math.cos(a), s = Math.sin(a), drop = 0.5 + R() * 0.9;
          flat(tube([[c * 0.2, 0.2, s * 0.2], [c * 0.34, 0.1, s * 0.34], [c * 0.38, -drop, s * 0.38]], 0.02, M(i % 2 ? 0x4f9150 : 0x6fab5c, { roughness: 0.8 }), b));
        }
        flat(cyl(0.006, 0.006, 1.6, white, 0, 1, 0, b, 5));
      }
      // Woven shades over the big table and the sofa.
      for (const [x, z] of [[17, 6.9], [19, 6.9]]) {
        flat(cyl(0.005, 0.005, 1.5, white, x, 3.3, z, g, 5));
        shape([[0, 0.34, 0.34], [0.05, 0.36, 0.36], [0.26, 0.24, 0.24], [0.34, 0.07, 0.07]], M(0xd9b578, { roughness: 1, side: THREE.DoubleSide }), x, 2.3, z, g, 28);
        flat(ball(0.08, mats.warm, x, 2.38, z, g));
      }
      // A timber wall behind the kitchen and a post for its clock and name.
      box(11.6, 2.5, 0.1, mats.oak, 0, 1.25, -12.62, g, 0.01);
      slats(p, g, -5.7, 5.8, -12.55, 2.5, mats.oak, 0.22);
    });
    sign(strings.kitchen, "#56775b", 1.3, -1.6, 2.1, -12.5);
    sign(strings.library, "#56775b", 1.3, -25.45, 2.75, 3.3, HALF);
    logo(3.2, 1.95, -12.5);
    return wallClock(0.9, 1.9, -12.5);
  },

  landscape: {
    haze: 0xe5eeec,
    sky: ["#64a8dd", "#b2d7ec"],
    ground: [0x6ea052, 0x86b661, 0xa4c27a, 0xd9cfa9],
    stone: 0xdcd5c5,
    flowers: [0xffffff, 0xf0c255, 0xe8705a, 0xb793dc],
    ponds: [[-34, -42, 11]],
    land: (x, z, far, away) => step(12, 46, away) * 1.3 * Math.sin(x / 17 + 1) * Math.cos(z / 21) + step(140, 300, far) * 20,
    shapes: {
      cherry: { blobs: [[0, 3.1, 0, 1.5], [1, 2.7, 0.4, 1.05], [-0.95, 2.75, -0.3, 1.1], [0.1, 2.5, -1, 1]], trunk: [0.17, 2.3], cards: 220, size: 0.95, hue: [0xd48fa2, 0xffe9ec], bark: 0x6e5b4c },
    },
    plant({ put, tree, scatter, R, noise }) {
      const front = (x, z) => z > 3 && Math.abs(x) < 36, path = (x, z) => PATHS.some((line) => near(line, x, z) < 2);
      scatter(1100, 84, (x, z, water, away) => {
        if (away < 6 || water < 2.5 || front(x, z) || path(x, z) || noise(x / 14, z / 14 + 40) < 0.47) return;
        tree(x, z, water, () => [noise(x / 20 + 9, z / 20) > 0.66 ? "cherry" : R() < 0.3 ? "birch" : "oak", 0.8 + R() * 0.5], 4.6);
      });
      scatter(700, 58, (x, z, water, away) => {
        if (away > 2.4 && water > 1 && !path(x, z) && noise(x / 6 + 20, z / 6) > 0.6) put("shrub", x, z, 0.55 + R() * 0.55, water);
      });
      scatter(4200, 56, (x, z, water, away) => {
        if (path(x, z) || water < 0.8) return;
        if (noise(x / 6, z / 6 + 11) > 0.55) put("tuft", x, z, 0.25 + R() * 0.25, water);
        if (away > 1.9 && noise(x / 5 + 50, z / 5) > 0.6) put("flower", x, z, 0.3 + R() * 0.22, water);
      });
      for (let i = 0; i < 40; i++) {
        const a = i * 2.4, at = (off) => [-34 + Math.cos(a) * (11 + off), -42 + Math.sin(a) * (11 + off)];
        if (i % 3 === 0) put("rock", ...at(0.3 + R() * 0.7), 0.3 + R() * 0.4);
        else for (let k = 0; k < 3; k++) put("reed", ...at(R() * 0.8 - 0.3), 0.5 + R() * 0.5);
      }
    },
    extras({ THREE, root, heightAt, R }) {
      const gravel = new THREE.MeshLambertMaterial({ color: 0xe0d3b6 });
      for (const course of PATHS) root.add(ribbon(THREE, course, 1.3, heightAt, gravel));
      const o = props(THREE);
      for (const [x, z, turn] of [[-10, -19.4, 0.1], [14, -19.2, -0.1], [36, -11, -1.2], [-38, -9, 1.2]]) {
        o.at(x, heightAt(x, z), z, turn);
        o.box(1.8, 0.07, 0.5, 0xa87f52, 0, 0.45, 0);
        o.box(1.8, 0.4, 0.06, 0xa87f52, 0, 0.75, -0.24);
        for (const s of [-0.7, 0.7]) o.box(0.07, 0.45, 0.45, 0x3a3f42, s, 0.22, 0);
      }
      o.at(0, 0, 0);
      // The city beyond the park's trees.
      for (let i = 0; i < 90; i++) {
        const a = -2.95 + (i / 89) * 2.76, d = 118 + R() * 95, w = 12 + R() * 14, h = 16 + R() * 30 + 34 * Math.max(0, Math.sin(a * 3 + 1)) * R();
        const c = [0xc9d2d8, 0xe0dccf, 0xb3c2cc, 0xd6c3ab, 0xa9b6bd][i % 5];
        o.box(w, h, 12 + R() * 8, c, Math.cos(a) * d, h / 2 - 1, Math.sin(a) * d, -a);
        o.at(Math.cos(a) * d, -1, Math.sin(a) * d, -a - HALF);
        for (let y = 4; y < h - 2; y += 4) o.box(8 + R() * 2, 1.7, 21, 0x7f97a8, 0, y, 0);
        o.at(0, 0, 0);
      }
      o.done(root);
    },
  },
};

/// The park's paths: round the domes, and off between the trees.
const PATHS = [
  [[-62, 14], [-40, 2], [-34, -12], [-20, -17], [0, -19], [20, -17], [34, -12], [40, 2], [62, 14]],
  [[0, -19], [4, -32], [-4, -48], [2, -70], [-2, -95]],
  [[-34, -12], [-48, -24], [-58, -44], [-80, -60]],
  [[34, -12], [46, -26], [50, -48], [72, -70]],
];
