// Lujiazui on the Huangpu. The office windows look north (-z) over the riverside promenade
// and the river, with its boats, to the Bund on the far bank. The Nanpu bridge crosses
// upstream (west) and the Yangpu bridge downstream (east). The Oriental Pearl Tower stands on
// the near bank, and Jin Mao, the World Financial Center and Shanghai Tower stand east of
// LoopX. All of it is scenery: no shadows, nothing to walk on.

/// The near (`z0`) and far (`z1`) banks, the bridges' x, and the TV tower's foot.
export const RIVER = { z0: -25, z1: -77, bridges: [-115, 115], pearl: { x: -58, z: -18.5 } };

export function buildRiver(scene, THREE, { M, bm, om, R, jitter, windowMat, street }) {
  const { z0, z1 } = RIVER, zc = (z0 + z1) / 2;
  const night = []; // [material, emissive intensity at full night]
  const glowing = (hex, glow, max, o = {}) => {
    const m = M(hex, { emissive: glow, emissiveIntensity: 0, ...o });
    night.push([m, max]);
    return m;
  };
  const Box = (w, h, d) => new THREE.BoxGeometry(w, h, d);
  const Cyl = (r1, r2, h, seg = 16) => new THREE.CylinderGeometry(r1, r2, h, seg);
  const Ball = (r) => new THREE.SphereGeometry(r, 20, 14);
  const flat = (mesh) => ((mesh.rotation.x = -Math.PI / 2), mesh);
  const UP = new THREE.Vector3(0, 1, 0);
  /// A round strut from point `a` to point `b`.
  function strut(a, b, r, mat) {
    const d = b.clone().sub(a), mid = a.clone().addScaledVector(d, 0.5);
    const m = om(Cyl(r, r * 1.2, d.length(), 10), mat, mid.x, mid.y, mid.z);
    m.quaternion.setFromUnitVectors(UP, d.normalize());
    return m;
  }

  // ---------- the water, the embankments, the promenades ----------
  const waterM = M(0x4f7686, { roughness: 0.15, metalness: 0.35 });
  flat(om(new THREE.PlaneGeometry(380, z0 - z1), waterM, 0, -0.26, zc));
  const glintM = new THREE.MeshBasicMaterial({ color: 0xffffff, transparent: true, opacity: 0.35, depthWrite: false });
  const glints = [];
  for (let i = 0; i < 70; i++) {
    const g = flat(om(new THREE.PlaneGeometry(1.5 + R() * 3, 0.12), glintM, (R() - 0.5) * 300, -0.24, z1 + 1 + R() * (z0 - z1 - 2)));
    glints.push({ g, v: 0.3 + R() * 0.5 });
  }
  const stone = M(0xb9b4aa, { roughness: 0.9 }), pave = M(0xcfcac0), rail = M(0x6f747c, { metalness: 0.5 });
  const posts = new THREE.InstancedMesh(Box(0.08, 1.1, 0.08), rail, 2 * 127);
  const at = new THREE.Object3D();
  let n = 0;
  for (const [z, s] of [[z0, 1], [z1, -1]]) {
    om(Box(380, 0.9, 0.8), stone, 0, 0, z + s * 0.4);
    om(Box(380, 0.07, 0.07), rail, 0, 1.0, z + s * 0.6);
    om(Box(380, 0.04, 4), pave, 0, -0.29, z + s * 2.8);
    for (let x = -189; x <= 189; x += 3) {
      at.position.set(x, 0.5, z + s * 0.6);
      at.updateMatrix();
      posts.setMatrixAt(n++, at.matrix);
    }
  }
  scene.add(posts);
  // Zhongshan Road behind the Bund promenade.
  om(Box(380, 0.04, 6), M(0x3b3f46), 0, -0.28, z1 - 8.5);

  // ---------- the Bund: a row of stone buildings, floodlit gold at night ----------
  const bund = (x, w, h, hex) => {
    const m = glowing(jitter(hex, 0.01, 0.05), 0xffb35a, 0.55, { roughness: 0.85 });
    const z = z1 - 17;
    om(Box(w, h, 9), m, x, h / 2 - 0.3, z);
    om(Box(w + 0.5, 0.5, 9.5), m, x, h - 0.3, z);
    om(Box(w + 0.2, 2.6, 9.2), M(0x8e8574), x, 1, z);
    for (let c = -w / 2 + 1; c <= w / 2 - 1; c += 1.6) om(Cyl(0.2, 0.2, h * 0.45, 8), m, x + c, h * 0.62, z + 4.7);
    return { m, top: h - 0.3, z };
  };
  for (let x = -78; x <= 78; ) {
    const w = 8 + R() * 5, cx = x + w / 2;
    if (cx < -30 || cx > 32) bund(cx, w, 10 + R() * 7, [0xd9cdb4, 0xcfc2a5, 0xe3dccb, 0xc9b99a][Math.floor(R() * 4)]);
    x += w + 0.6;
  }
  {
    // HSBC building and its dome.
    const h = bund(-22, 15, 13, 0xd6cbb2);
    om(Cyl(3.4, 3.4, 2), h.m, -22, h.top + 1, h.z);
    om(new THREE.SphereGeometry(3.4, 20, 10, 0, Math.PI * 2, 0, Math.PI / 2), M(0x8b8f86, { metalness: 0.3 }), -22, h.top + 2, h.z);
    // Custom House and its clock tower.
    const c = bund(-7, 12, 14, 0xdcd2bd);
    om(Box(4.4, 9, 4.4), c.m, -7, c.top + 4.5, c.z);
    for (const s of [1, -1]) {
      const face = om(new THREE.CircleGeometry(1.3, 24), bm(0xf4efe2), -7, c.top + 6.5, c.z + s * 2.22);
      if (s < 0) face.rotation.y = Math.PI;
    }
    om(new THREE.ConeGeometry(3, 3, 4), c.m, -7, c.top + 10.5, c.z).rotation.y = Math.PI / 4;
    om(Cyl(0.06, 0.06, 4, 6), rail, -7, c.top + 13.5, c.z);
    bund(5, 9, 11, 0xd2c7ae);
    // The Peace Hotel and its green copper pyramid.
    const p = bund(19, 13, 17, 0xc9b99a);
    om(Box(5.4, 3, 5.4), p.m, 19, p.top + 1.5, p.z);
    om(new THREE.ConeGeometry(3.8, 5.5, 4), M(0x3f8a74, { roughness: 0.6 }), 19, p.top + 5.75, p.z).rotation.y = Math.PI / 4;
    bund(29, 6, 12, 0xe0d6c2);
  }

  // ---------- the bridges: cable-stayed, an H-shaped pair of towers (Nanpu) and a diamond
  // pair (Yangpu), lit along both edges at night ----------
  const steel = M(0x9aa0a8, { metalness: 0.4, roughness: 0.5 }), deckM = M(0x6f747c);
  const lightM = bm(0xbfc4cc), cableM = new THREE.LineBasicMaterial({ color: 0xeef1f5 });
  const lamps = new THREE.InstancedMesh(new THREE.SphereGeometry(0.18, 6, 5), lightM, 2 * 2 * 27);
  let li = 0;
  // Each bridge carries a two-lane avenue: south across the street in front of the office to
  // the edge of town, north off the far ramp into Puxi.
  const Y = 7, TOP = Y + 0.4, GROUND = -0.3, end0 = z0 + 12, end1 = z1 - 12, RAMP = 18;
  const foot0 = end0 + RAMP, foot1 = end1 - RAMP, AVE_N = -150, AVE_S = 75;
  /// The road surface's height at `z` along a bridge's avenue.
  function roadY(z) {
    if (z <= foot1 || z >= foot0) return z > street.kerb && z < street.roadZ0 ? 0.11 : GROUND;
    if (z < end1) return GROUND + ((z - foot1) / RAMP) * (TOP - GROUND);
    if (z > end0) return GROUND + ((foot0 - z) / RAMP) * (TOP - GROUND);
    return TOP;
  }
  const roadM = M(0x3b3f46), dashM = bm(0xf2f2f2);
  function bridge(x, diamond) {
    const H = 30;
    om(Box(7, 0.8, end0 - end1), deckM, x, Y, (end0 + end1) / 2);
    const rise = TOP - GROUND, slope = Math.atan2(rise, RAMP), len = Math.hypot(rise, RAMP);
    const midY = (TOP + GROUND) / 2 - 0.4 * Math.cos(slope);
    om(Box(7, 0.8, len), deckM, x, midY, end0 + RAMP / 2 + 0.4 * Math.sin(slope)).rotation.x = slope;
    om(Box(7, 0.8, len), deckM, x, midY, end1 - RAMP / 2 - 0.4 * Math.sin(slope)).rotation.x = -slope;
    for (const z of [end0, end1]) om(Box(5, Y, 1.6), stone, x, Y / 2 - 0.3, z);
    for (const [a, b] of [[foot0, AVE_S], [AVE_N, foot1]]) {
      om(Box(7, 0.04, b - a), roadM, x, -0.27, (a + b) / 2);
      for (let z = a + 2; z < b - 2; z += 6) om(Box(0.14, 0.02, 2.6), dashM, x, -0.24, z);
    }
    om(Box(7, 0.04, street.roadZ0 - street.kerb + 0.1), roadM, x, 0.09, (street.kerb + street.roadZ0) / 2);
    const cables = [];
    for (const tz of [z0 - 11, z1 + 11]) {
      if (diamond) {
        const top = H * 0.72;
        for (const s of [-1, 1]) strut(new THREE.Vector3(x + s * 4.5, -0.3, tz), new THREE.Vector3(x, top, tz), 0.55, steel);
        om(Box(1, H - top, 1.2), steel, x, (H + top) / 2, tz);
      } else {
        for (const s of [-1, 1]) om(Box(1, H, 1.2), steel, x + s * 4, H / 2 - 0.3, tz);
        for (const y of [Y - 1, H - 6, H - 0.8]) om(Box(9, 0.9, 1), steel, x, y, tz);
      }
      // Each tower carries a fan of cables in two planes, to the deck either side of it.
      for (let k = 0; k < 9; k++) {
        const y = H - 1.5 - k * 1.6, reach = 3 + k * 2.7;
        for (const s of [-1, 1]) {
          for (const d of [-1, 1]) cables.push(diamond ? x : x + s * 3.4, y, tz, x + s * 3.2, Y + 0.4, tz + d * reach);
        }
      }
    }
    const g = new THREE.BufferGeometry();
    g.setAttribute("position", new THREE.Float32BufferAttribute(cables, 3));
    scene.add(new THREE.LineSegments(g, cableM));
    for (let i = 0; i <= 26; i++) {
      for (const s of [-1, 1]) {
        at.position.set(x + s * 3.5, Y + 0.7, end1 + ((end0 - end1) * i) / 26);
        at.updateMatrix();
        lamps.setMatrixAt(li++, at.matrix);
      }
    }
  }
  bridge(RIVER.bridges[0], false);
  bridge(RIVER.bridges[1], true);
  scene.add(lamps);

  // ---------- boats ----------
  // Barges stacked with containers, river cruisers with lit decks, ferries, tugs and speedboats,
  // each in its own lane (clear of the bridge towers) with a wake behind it.
  const boats = [];
  const cabinM = glowing(0xf2f2f2, 0xffd890, 0.9);
  const wakeM = new THREE.MeshBasicMaterial({ color: 0xffffff, transparent: true, opacity: 0.45, depthWrite: false });
  const wakeGeo = new THREE.ShapeGeometry(new THREE.Shape([new THREE.Vector2(0, -0.6), new THREE.Vector2(0, 0.6), new THREE.Vector2(-1, 2.2), new THREE.Vector2(-1, -2.2)]));
  const crates = [0xc0392b, 0x2e86c1, 0xf39c12, 0x27ae60, 0x8e44ad].map((c) => M(c, { roughness: 0.8 }));
  function boat(kind) {
    const g = new THREE.Group();
    const [len, w, hullHex, speed] = { barge: [16, 3.4, 0x2b2f36, 1.8], cruise: [14, 3.2, 0xf4f4f4, 2.6], ferry: [9, 3, 0x2f7d5b, 3], tug: [6, 2.4, 0xc0392b, 3.4], speed: [4, 1.6, 0xf4f4f4, 7] }[kind];
    const hull = M(hullHex, { roughness: 0.6 });
    om(Box(len, 1.1, w), hull, 0, 0.25, 0, g);
    // A pointed bow: a box turned on end at the front.
    om(Box(w / Math.SQRT2, 1.1, w / Math.SQRT2), hull, len / 2, 0.25, 0, g).rotation.y = Math.PI / 4;
    if (kind === "barge") {
      for (let i = 0; i < 4; i++) for (let j = 0; j < 2; j++) om(Box(2.6, 1.1, w * 0.42), crates[Math.floor(R() * 5)], -len / 2 + 4 + i * 2.8, 1.35, (j - 0.5) * w * 0.46, g);
      om(Box(2, 2.2, w * 0.8), cabinM, -len / 2 + 1.3, 1.9, 0, g);
    } else if (kind === "cruise") {
      om(Box(len * 0.8, 1.3, w * 0.86), cabinM, -0.4, 1.45, 0, g);
      om(Box(len * 0.6, 1.1, w * 0.8), cabinM, -0.8, 2.65, 0, g);
      om(Box(len * 0.62, 0.12, w * 0.84), M(0xc8a24a), -0.8, 3.26, 0, g);
    } else if (kind === "ferry") {
      om(Box(len * 0.7, 1.4, w * 0.9), cabinM, -0.3, 1.5, 0, g);
      om(Box(len * 0.25, 0.9, w * 0.6), cabinM, -0.3, 2.65, 0, g);
    } else if (kind === "tug") {
      om(Box(len * 0.4, 1.6, w * 0.8), cabinM, -0.4, 1.6, 0, g);
      om(Cyl(0.3, 0.3, 1.2, 8), M(0x222222), -1.2, 2.9, 0, g);
    } else {
      om(Box(len * 0.3, 0.5, w * 0.8), M(0x9fc3dd, { roughness: 0.1 }), 0.3, 1, 0, g);
    }
    const wake = flat(om(wakeGeo, wakeM, -len / 2, -0.13, 0, g));
    wake.scale.set(len * 0.5, 1 + w * 0.2, 1);
    return { g, v: speed * (0.8 + R() * 0.4) };
  }
  const lanes = [[z0 - 5, 1], [z0 - 17, 1], [zc + 2, 1], [zc - 3, -1], [z1 + 16, -1], [z1 + 5, -1]];
  ["barge", "cruise", "ferry", "speed", "tug", "barge", "cruise", "speed", "ferry", "barge"].forEach((kind, i) => {
    const [z, dir] = lanes[i % lanes.length], b = boat(kind);
    b.g.position.set(-160 + ((i * 97) % 320), -0.2, z);
    b.g.rotation.y = dir > 0 ? 0 : Math.PI;
    scene.add(b.g);
    boats.push({ ...b, dir });
  });

  // ---------- the Oriental Pearl Tower ----------
  {
    // Three columns from the plinth up into the upper sphere, three legs leaning in to the lower
    // one, small spheres between the two, then one shaft to the space module and the mast.
    const { x, z } = RIVER.pearl, pink = glowing(0xf07aa8, 0xff4fa0, 0.5, { metalness: 0.15, roughness: 0.25 });
    const pillar = M(0xeeebe6, { roughness: 0.45 });
    om(Cyl(8.5, 9, 1.2, 32), M(0xc9c3b8), x, 0.3, z);
    for (let i = 0; i < 3; i++) {
      const a = (i / 3) * Math.PI * 2 + Math.PI / 2, cx = x + Math.cos(a) * 1.9, cz = z + Math.sin(a) * 1.9;
      om(Cyl(0.85, 0.85, 36), pillar, cx, 18, cz);
      for (const y of [23.5, 27.5]) om(Ball(1.15), pink, cx, y, cz);
      strut(new THREE.Vector3(x + Math.cos(a) * 7, 0.9, z + Math.sin(a) * 7), new THREE.Vector3(cx, 10, cz), 0.6, pillar);
    }
    om(Ball(6), pink, x, 14, z);
    om(Ball(4.2), pink, x, 36, z);
    om(Cyl(0.9, 1.1, 10, 12), pillar, x, 44.5, z);
    om(Ball(1.7), pink, x, 50.5, z);
    om(Cyl(0.25, 0.6, 12, 8), pillar, x, 58, z);
    for (const y of [53.5, 56.5, 59.5]) om(Cyl(0.7, 0.7, 0.3, 12), pillar, x, y, z);
    om(Ball(0.3), bm(0xff2a1a), x, 64.2, z);
  }

  // ---------- Jin Mao, the World Financial Center, Shanghai Tower ----------
  {
    // Jin Mao: an octagonal pagoda, each tier a little narrower, under a crown and a spire.
    const m = windowMat(10, 6, 0xc9ced4);
    m.map.repeat.y = m.emissiveMap.repeat.y = 0.6;
    const x = 70, z = -4;
    let y = -0.3, r = 6;
    for (let i = 0; i < 13; i++) {
      const h = Math.max(1.8, 6 - i * 0.35), r1 = r * 0.93;
      om(Cyl(r1, r, h, 8), m, x, y + h / 2, z).rotation.y = Math.PI / 8;
      om(Cyl(r1 + 0.25, r1 + 0.25, 0.25, 8), steel, x, y + h, z).rotation.y = Math.PI / 8;
      y += h;
      r = r1;
    }
    for (let i = 0; i < 3; i++) om(Cyl(r * (0.8 - i * 0.2), r * (1 - i * 0.2), 1.6, 8), steel, x, y + 0.8 + i * 1.6, z).rotation.y = Math.PI / 8;
    om(Cyl(0.08, 0.35, 9, 6), steel, x, y + 9, z);
  }
  {
    // The World Financial Center: a tapering slab with the trapezoid opening at the top.
    const s = new THREE.Shape([new THREE.Vector2(-7, 0), new THREE.Vector2(7, 0), new THREE.Vector2(4.2, 60), new THREE.Vector2(-4.2, 60)]);
    s.holes.push(new THREE.Path([new THREE.Vector2(-2.4, 51), new THREE.Vector2(2.4, 51), new THREE.Vector2(3.2, 57.6), new THREE.Vector2(-3.2, 57.6)]));
    const geo = new THREE.ExtrudeGeometry(s, { depth: 9, bevelEnabled: false }).translate(0, 0, -4.5);
    const m = windowMat(4, 8, 0xc4d6e4);
    m.metalness = 0.3;
    m.roughness = 0.35;
    // Extruded UVs are in metres: one window tile every 12 m across and 20 m up.
    m.map.repeat.set(1 / 12, 1 / 20);
    m.emissiveMap.repeat.copy(m.map.repeat);
    om(geo, m, 89, -0.3, 7).rotation.y = -0.35;
  }
  {
    // Shanghai Tower: a rounded triangle that twists a third of a turn and narrows as it rises.
    const m = windowMat(24, 24, 0xd4e4ee);
    m.map.repeat.y = m.emissiveMap.repeat.y = 0.35;
    m.metalness = 0.3;
    m.roughness = 0.3;
    const x = 86, z = -15, N = 26, h = 3;
    for (let i = 0; i < N; i++) {
      const r0 = 9 - (i / N) * 4, r1 = 9 - ((i + 1) / N) * 4;
      om(Cyl(r1, r0, h, 3), m, x, i * h + h / 2 - 0.3, z).rotation.y = (i / N) * ((Math.PI * 2) / 3);
    }
    om(Cyl(4.6, 5, 3, 3), steel, x, N * h + 1.2, z).rotation.y = (Math.PI * 2) / 3;
  }

  // Cars over the bridges: each lane keeps its distance from the car ahead and waits at the
  // street in front of the office while a car on the street is near the crossing.
  const traffic = [];
  const crossing = (z) => z > street.roadZ0 - 1 && z < street.roadZ1 + 1;
  function place(c) {
    const y = roadY(c.z), ahead = roadY(c.z + c.dir * 0.5);
    c.g.position.set(c.x, y, c.z);
    c.g.rotation.set(0, c.dir < 0 ? Math.PI / 2 : -Math.PI / 2, Math.atan2(ahead - y, 0.5));
  }

  const mix = (a, b, t) => new THREE.Color(a).lerp(new THREE.Color(b), t);
  return {
    /// Puts `perLane` cars made by `makeCar(colour)` in each lane of both bridges; `streetCars`
    /// are the street's cars (`{g}`), which the bridge traffic gives way to.
    addTraffic(makeCar, streetCars, perLane = 3) {
      const colours = [0xd1453b, 0x3b6fd1, 0xf2f2f2, 0xe0b020, 0x2f2f33, 0x3bb273, 0x9aa0a8];
      for (const bx of RIVER.bridges) {
        for (const dir of [-1, 1]) {
          for (let i = 0; i < perLane; i++) {
            const g = makeCar(colours[Math.floor(R() * colours.length)]);
            scene.add(g);
            const c = { g, bx, dir, x: bx + (dir < 0 ? 1.6 : -1.6), z: AVE_N + ((i + R() * 0.6) * (AVE_S - AVE_N)) / perLane, v: 0, top: 6 + R() * 4, streetCars };
            place(c);
            traffic.push(c);
          }
        }
      }
    },
    /// Whether a bridge car is in the crossing at bridge `bx` (the street's cars wait for it).
    crossingBusy: (bx) => traffic.some((c) => c.bx === bx && crossing(c.z)),
    /// Recolours for `day` (0 night .. 1 day).
    setNight(day) {
      waterM.color.copy(mix(0x0e1a2c, 0x4f7686, day));
      glintM.color.copy(mix(0xffd28a, 0xffffff, day));
      glintM.opacity = 0.2 + (1 - day) * 0.25;
      lightM.color.copy(mix(0xfff3c4, 0xbfc4cc, day));
      cableM.color.copy(mix(0x9fd0ff, 0xeef1f5, day));
      for (const [m, max] of night) m.emissiveIntensity = (1 - day) * max;
    },
    tick(dt) {
      for (const b of boats) {
        b.g.position.x += b.v * b.dir * dt;
        if (b.g.position.x > 165) b.g.position.x = -165;
        if (b.g.position.x < -165) b.g.position.x = 165;
      }
      for (const c of traffic) {
        let gap = Infinity;
        for (const o of traffic) {
          if (o === c || o.bx !== c.bx || o.dir !== c.dir) continue;
          const d = (o.z - c.z) * c.dir;
          if (d > 0 && d < gap) gap = d;
        }
        let goal = c.top;
        if (gap < 5 + c.v * 0.9) goal = 0;
        const stopZ = c.dir < 0 ? street.roadZ1 + 2.2 : street.roadZ0 - 2.2, toStop = (stopZ - c.z) * c.dir;
        if (toStop > 0 && toStop < 3 && c.streetCars.some((s) => Math.abs(s.g.position.x - c.bx) < 7)) goal = 0;
        c.v += Math.max(-9 * dt, Math.min(3 * dt, goal - c.v));
        c.z += c.v * c.dir * dt;
        if (c.z < AVE_N) c.z = AVE_S;
        if (c.z > AVE_S) c.z = AVE_N;
        place(c);
      }
      for (const s of glints) {
        s.g.position.x += s.v * dt;
        if (s.g.position.x > 150) s.g.position.x = -150;
      }
    },
  };
}
