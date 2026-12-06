// The street at the foot of the LoopX tower: a row of shops either side of its lobby, all with
// their fronts on the same street. The coffee shop and the bookstore (west of the tower) are the
// ones the colleagues visit; a ramen bar, a florist, a bakery, an arcade and a gelato shop make up
// the rest of the row. Each has its own shape (`shell`'s options): wide or narrow, the door in the
// middle or to one side or a serving hatch, glass walls and roof, a second storey under a pitched
// roof; all keep a glass front towards the viewer, so the people inside can be seen. `SHOPS` is plain data (where the door is, where
// visitors and staff stand); `buildShops` draws the row, a zebra crossing with traffic lights, a
// bus stop and a food truck into the scene.

/// Shop footprint: `Z0` is the back wall, `Z1` the glass front and door side (the office's front edge).
const Z0 = 5.5, Z1 = 12.5, WIDTH = 8, WALL = 3.4, DOOR_W = 1.7;
/// Where the shops' rows of storefronts end (towards the office) and the street's lane points.
export const STREET = { kerb: Z1 + 0.05, walkZ: 14.4, doorApproachZ: Z1 + 1.1, roadZ0: 17.2, roadZ1: 25.2 };

/// For each shop: its centre `cx`, the door point, the spots the colleagues stand at (`spots`) and
/// the ones ambient customers use (`guests`), each facing something (`face`), and where the staff
/// member stands behind the counter.
export const SHOPS = {
  coffee: {
    cx: -34,
    spots: [[-1.6, 7.9, -1.6, 6.8], [0, 7.9, 0, 6.8], [1.6, 7.9, 1.6, 6.8]],
    guests: [[-2.6, 7.9, -2.6, 6.8], [2.6, 7.9, 2.6, 6.8]],
    staff: [0.9, 5.95],
  },
  books: {
    cx: -44,
    spots: [[-2.3, 9, -3.6, 9], [2.3, 9, 3.6, 9], [0, 10.7, 0, 9.4]],
    guests: [[-2.3, 7.4, -3.6, 7.4], [2.3, 7.4, 3.6, 7.4]],
    staff: [0, 5.95],
  },
};
for (const s of Object.values(SHOPS)) {
  const at = ([x, z, fx, fz]) => ({ x: s.cx + x, z, face: [s.cx + fx, fz] });
  s.door = [s.cx, Z1];
  s.spots = s.spots.map(at);
  s.guests = s.guests.map(at);
  s.staff = { x: s.cx + s.staff[0], z: s.staff[1], face: [s.cx + s.staff[0], Z1] };
}
/// The sidewalk lane between the office's front edge and the doors.
export const PLAZA_Z = STREET.walkZ;
export const DOOR_APPROACH_Z = STREET.doorApproachZ;

/// Draws the plaza and both shops into `scene`. `ctx`: {art (art.js), strings, M (material
/// factory), box (the world's box helper)}.
export function buildShops(scene, THREE, ctx) {
  const { art, strings, M } = ctx;
  const group = new THREE.Group();
  scene.add(group);
  const box = (w, h, d, mat, x, y, z, parent = group) => {
    const m = new THREE.Mesh(new THREE.BoxGeometry(w, h, d), mat);
    m.position.set(x, y, z);
    m.castShadow = true;
    m.receiveShadow = true;
    parent.add(m);
    return m;
  };
  const cyl = (r1, r2, h, mat, x, y, z, seg = 14) => {
    const m = new THREE.Mesh(new THREE.CylinderGeometry(r1, r2, h, seg), mat);
    m.position.set(x, y, z);
    m.castShadow = true;
    m.receiveShadow = true;
    group.add(m);
    return m;
  };

  // The street in front of the row: a wide sidewalk along every storefront, the kerb, then the
  // road with its lane markings (the cars and pedestrians that use it live in world.js).
  const paving = M(0xcfcfd2, { roughness: 0.9 });
  box(300, 0.06, STREET.roadZ0 - Z1 - 0.2, paving, 0, 0.0, (Z1 + STREET.roadZ0) / 2).castShadow = false;
  box(300, 0.1, 0.12, M(0xa9a9ae), 0, 0.05, STREET.roadZ0 - 0.1).castShadow = false;
  box(300, 0.04, STREET.roadZ1 - STREET.roadZ0, M(0x3b3f46), 0, -0.28, (STREET.roadZ0 + STREET.roadZ1) / 2).castShadow = false;
  const dash = M(0xe8e4d0);
  for (let x = -140; x <= 140; x += 6) box(2.6, 0.02, 0.14, dash, x, -0.25, (STREET.roadZ0 + STREET.roadZ1) / 2).castShadow = false;
  box(300, 0.04, 2.4, paving, 0, -0.3, STREET.roadZ1 + 1.2).castShadow = false;

  const glass = new THREE.MeshStandardMaterial({ color: 0xcfe9ff, transparent: true, opacity: 0.16, roughness: 0.05, metalness: 0.1, depthWrite: false });
  const frame = M(0xf7f5f0, { roughness: 0.5 });
  // Each shop keeps a warm light on at night: glowing ceiling panels plus one point light, both
  // driven by `glow.set(nightFactor)` (0 by day, 1 at night).
  const glow = { mats: [], lights: [], set(night) {
    for (const m of this.mats) m.emissiveIntensity = 0.1 + night * 1.7;
    for (const l of this.lights) l.intensity = night * 22;
  } };
  const sign = (text, color) => {
    const tex = art.signTexture(THREE, text, { width: 640, height: 160, background: color, color: "#ffffff", size: 78 });
    return new THREE.MeshBasicMaterial({ map: tex, transparent: true, toneMapped: false });
  };

  /// One shop's shell. `o`: {cx, w (width), wall (height), doorDx (door offset from the centre),
  /// hatch (a serving hatch instead of a door), glassy (glass side walls), upper (a second storey
  /// over the back half, with the sign on its front), roof ("pitched" over the upper storey or
  /// "glass" over the whole shop), lit (a point light at night: lights are costly, so only the two
  /// shops the colleagues visit), wallColor, floorColor, sign, signColor}. Returns the shop's wall height.
  function shell(o) {
    const { cx, w = WIDTH, wall: H = WALL, doorDx = 0 } = o;
    const wall = o.glassy ? glass : M(o.wallColor), left = cx - w / 2, right = cx + w / 2, dx = cx + doorDx;
    box(w, 0.12, Z1 - Z0, M(o.floorColor, { roughness: 0.6 }), cx, 0.04, (Z0 + Z1) / 2).castShadow = false;
    box(w, H, 0.25, o.glassy ? M(o.wallColor) : wall, cx, H / 2, Z0);
    for (const x of [left, right]) {
      if (o.glassy) {
        const pane = new THREE.Mesh(new THREE.PlaneGeometry(Z1 - Z0, H), glass);
        pane.rotation.y = Math.PI / 2;
        pane.position.set(x, H / 2, (Z0 + Z1) / 2);
        group.add(pane);
        for (let z = Z0; z <= Z1; z += 1.75) box(0.1, H, 0.1, frame, x, H / 2, z);
      } else box(0.25, H, Z1 - Z0, wall, x, H / 2, (Z0 + Z1) / 2);
    }
    // The front: glass either side of the door (or a solid counter under a hatch), and a frame.
    if (o.hatch) {
      box(w, 1.1, 0.25, M(o.wallColor), cx, 0.55, Z1);
      box(w, 0.08, 0.5, M(0xe8dcc8), cx, 1.12, Z1 + 0.1);
      box(w, H - 2.6, 0.25, M(o.wallColor), cx, (H + 2.6) / 2, Z1);
    } else {
      for (const [x0, x1] of [[left, dx - DOOR_W / 2], [dx + DOOR_W / 2, right]]) {
        if (x1 - x0 < 0.1) continue;
        const pane = new THREE.Mesh(new THREE.PlaneGeometry(x1 - x0, H - 0.4), glass);
        pane.position.set((x0 + x1) / 2, 0.4 + (H - 0.4) / 2, Z1);
        group.add(pane);
        box(x1 - x0, 0.4, 0.2, frame, (x0 + x1) / 2, 0.2, Z1);
      }
      box(DOOR_W, H - 2.4, 0.2, frame, dx, (H + 2.4) / 2, Z1);
      for (const x of [dx - DOOR_W / 2, dx + DOOR_W / 2]) box(0.1, H, 0.2, frame, x, H / 2, Z1);
      box(1.5, 0.03, 0.9, M(0x5a3d2b), dx, 0.07, Z1 + 0.55).castShadow = false;
    }
    box(w, 0.12, 0.2, frame, cx, H, Z1);
    for (const x of [left, right]) box(0.12, H, 0.2, frame, x, H / 2, Z1);
    // A second storey over the back half, windows in its front, and maybe a pitched roof on it.
    let signY = H + 0.75, signZ = Z0 + 0.1;
    if (o.upper) {
      const uz0 = Z0, uz1 = Z0 + 3.2, uh = 3;
      box(w, uh, uz1 - uz0, M(o.wallColor), cx, H + uh / 2, (uz0 + uz1) / 2);
      const win = M(0xbfd8ee, { roughness: 0.15, emissive: 0xffd88a, emissiveIntensity: 0.05 });
      glow.mats.push(win);
      for (let i = 0; i < Math.floor(w / 2.2); i++) box(1.1, 1.2, 0.05, win, left + 1.3 + i * 2.2, H + 1.7, uz1 + 0.01).castShadow = false;
      if (o.roof === "pitched") {
        const rise = 1.6, half = (uz1 - uz0) / 2 + 0.3, len = Math.hypot(rise, half), ang = Math.atan2(rise, half);
        for (const sz of [-1, 1]) {
          const r = box(w + 0.5, 0.14, len, M(o.roofColor || 0x8a3d2b), cx, H + uh + rise / 2, (uz0 + uz1) / 2 + (sz * half) / 2);
          r.rotation.x = sz * ang;
        }
      }
      // The sign hangs on the upper storey's front, below its windows.
      signY = H + 0.45;
      signZ = uz1 + 0.04;
    } else if (o.roof === "glass") {
      const rise = 1.2, half = (Z1 - Z0) / 2, len = Math.hypot(rise, half), ang = Math.atan2(rise, half);
      for (const sz of [-1, 1]) {
        const r = new THREE.Mesh(new THREE.PlaneGeometry(w, len), glass);
        r.rotation.x = -Math.PI / 2 + sz * ang;
        r.position.set(cx, H + rise / 2, (Z0 + Z1) / 2 + (sz * half) / 2);
        group.add(r);
      }
    }
    const sw = Math.min(5.6, w - 0.6);
    box(sw, o.upper ? 0.8 : 1.5, 0.12, M(0x2b2e36), cx, signY, signZ - 0.08);
    const board = new THREE.Mesh(new THREE.PlaneGeometry(sw - 0.2, o.upper ? 0.72 : 1.35), sign(o.sign || "", o.signColor));
    board.position.set(cx, signY, signZ);
    group.add(board);
    // Warm ceiling panels over the shop floor, and (when lit) a point light under them.
    const panelM = M(0xfff0d0, { emissive: 0xffc878, emissiveIntensity: 0.1 });
    glow.mats.push(panelM);
    for (const pz of [7.4, 10.4]) box(Math.min(2.6, w - 1), 0.08, 0.7, panelM, cx, H - 0.06, pz).castShadow = false;
    if (o.lit) {
      const light = new THREE.PointLight(0xffc27a, 0, 11, 1.6);
      light.position.set(cx, H - 0.5, 9);
      group.add(light);
      glow.lights.push(light);
    }
    return H;
  }
  /// Two planters either side of a door at `x`.
  function planters(x, gap = 1.5) {
    for (const sx of [-1, 1]) {
      cyl(0.28, 0.22, 0.5, M(0xb5651d), x + sx * gap, 0.25, Z1 + 0.5);
      const bush = new THREE.Mesh(new THREE.SphereGeometry(0.34, 10, 8), M(0x3d9f55, { roughness: 0.8 }));
      bush.position.set(x + sx * gap, 0.75, Z1 + 0.5);
      bush.castShadow = true;
      group.add(bush);
    }
  }
  /// A café table with an umbrella and two stools on the sidewalk at (x, z).
  function terrace(x, z, canopy) {
    cyl(0.4, 0.4, 0.04, M(0xe8dcc8), x, 0.75, z);
    cyl(0.04, 0.04, 2.3, M(0x4a4f5a), x, 1.15, z, 6);
    const top = new THREE.Mesh(new THREE.ConeGeometry(1.3, 0.5, 12), M(canopy));
    top.position.set(x, 2.45, z);
    top.castShadow = true;
    group.add(top);
    for (const dx of [-0.65, 0.65]) cyl(0.18, 0.18, 0.06, M(0x4a4f5a), x + dx, 0.45, z, 10);
  }

  // ---- the coffee shop: wide, a counter at the back, two tables inside, a terrace on the sidewalk ----
  {
    const cx = SHOPS.coffee.cx, cz = Z0 + 1.2, w = 9;
    shell({ cx, w, lit: true, wallColor: 0xd9b99b, floorColor: 0x7a5a3a, sign: strings.coffee_shop, signColor: "#6b3f23" });
    planters(cx);
    box(5.4, 1.0, 0.7, M(0x5b3a24), cx, 0.55, cz);
    box(5.6, 0.08, 0.9, M(0xe8dcc8), cx, 1.08, cz);
    box(0.7, 0.55, 0.45, M(0xb8bcc4, { metalness: 0.5, roughness: 0.4 }), cx - 1.6, 1.4, cz);
    box(0.35, 0.3, 0.3, M(0x2a2d34), cx + 0.6, 1.27, cz);
    for (const dx of [-0.2, 0.2, 1.4, 1.9]) cyl(0.07, 0.06, 0.12, M(0xffffff), cx + dx, 1.18, cz + 0.15, 10);
    for (const tx of [-3, 3]) {
      cyl(0.5, 0.5, 0.05, M(0xe8dcc8), cx + tx, 0.85, 10.6);
      cyl(0.06, 0.06, 0.85, M(0x4a4f5a), cx + tx, 0.43, 10.6, 8);
      cyl(0.2, 0.2, 0.05, M(0x4a4f5a), cx + tx, 0.5, 9.9);
      cyl(0.2, 0.2, 0.05, M(0x4a4f5a), cx + tx, 0.5, 11.3);
    }
    box(0.05, 1.0, 1.6, M(0x23262d), cx - w / 2 + 0.15, 2.0, 9.0);
    terrace(cx - 3.3, Z1 + 0.9, 0x6b3f23);
    terrace(cx + 3.3, Z1 + 0.9, 0xe8dcc8);
  }

  // ---- the bookstore: two storeys under a pitched roof; shelves along both side walls, a display table and a till ----
  {
    const cx = SHOPS.books.cx, w = 8;
    shell({ cx, w, lit: true, upper: true, roof: "pitched", roofColor: 0x2f4a6b, wallColor: 0xb9c9d9, floorColor: 0x8a6a48, sign: strings.bookstore, signColor: "#2f4a6b" });
    planters(cx);
    const palette = [0xc4574b, 0x4b79c4, 0xd1a84b, 0x4bc48a, 0x9a6ad1, 0xe8dcc8, 0x3d8f8f, 0xd17a4b];
    let i = 0;
    for (const sx of [-1, 1]) {
      const x = cx + sx * (w / 2 - 0.45);
      box(0.4, 2.3, 4.6, M(0x6b4a2b), x, 1.15, 8.6);
      for (let row = 0; row < 4; row++) {
        for (let k = 0; k < 11; k++) {
          const h = 0.32 + ((k * 7 + row * 3) % 5) * 0.03;
          box(0.3, h, 0.28, M(palette[(i++) % palette.length]), x - sx * 0.1, 0.35 + row * 0.55 + h / 2, 6.7 + k * 0.38, group).castShadow = false;
        }
      }
    }
    box(2.4, 0.8, 1.2, M(0x8a6a48), cx, 0.4, 8.4);
    for (let k = 0; k < 6; k++) box(0.5, 0.06, 0.38, M(palette[(k * 3) % palette.length]), cx - 0.8 + (k % 3) * 0.8, 0.84 + Math.floor(k / 3) * 0.07, 8.2 + (k % 2) * 0.35).rotation.y = k * 0.4;
    box(2.4, 1.0, 0.6, M(0x6b4a2b), cx, 0.55, Z0 + 1.2);
    box(2.5, 0.06, 0.7, M(0xe8dcc8), cx, 1.08, Z0 + 1.2);
    box(0.5, 0.35, 0.3, M(0x2a2d34), cx + 0.7, 1.27, Z0 + 1.2);
    box(0.9, 0.5, 0.9, M(0x9b3d3d), cx - 2.4, 0.3, 11.0);
    box(0.9, 0.8, 0.2, M(0x9b3d3d), cx - 2.4, 0.7, 11.4);
  }

  // ---- the rest of the row, each its own shape ----
  /// A striped awning across the front of a shop `w` wide whose walls are `h` high.
  const awning = (cx, w, h, colours) => {
    const n = Math.round(w);
    for (let i = 0; i < n; i++) {
      const s = box(w / n, 0.06, 1.5, M(colours[i % 2]), cx - w / 2 + w / n / 2 + (i * w) / n, h - 0.3, Z1 + 0.65);
      s.rotation.x = 0.3;
      s.castShadow = false;
    }
  };
  const glowM = (c, k = 0.6) => new THREE.MeshStandardMaterial({ color: c, emissive: c, emissiveIntensity: k });
  // Ramen bar: narrow and dark, the door to one side behind a noren curtain, a long counter with stools, red lanterns.
  {
    const cx = -53, w = 6, doorDx = -1.6;
    const h = shell({ cx, w, doorDx, wallColor: 0x3b2a26, floorColor: 0x5b3a24, sign: strings.ramen_shop, signColor: "#b3261e" });
    for (let i = 0; i < 4; i++) box(0.36, 0.9, 0.02, M(0x2a3a6b), cx + doorDx - 0.6 + i * 0.4, 2.05, Z1 + 0.12).castShadow = false;
    box(3.6, 1.0, 0.8, M(0x8a5a3a), cx + 1, 0.5, 8.0);
    box(3.8, 0.06, 1.0, M(0xe8dcc8), cx + 1, 1.03, 8.0);
    for (let i = 0; i < 3; i++) {
      cyl(0.25, 0.25, 0.08, M(0xb3261e), cx - 0.2 + i * 1.2, 0.72, 9.0);
      cyl(0.04, 0.04, 0.7, M(0x4a4f5a), cx - 0.2 + i * 1.2, 0.35, 9.0, 6);
      cyl(0.18, 0.12, 0.12, M(0xf2f2f2), cx - 0.2 + i * 1.2, 1.12, 7.9, 12);
    }
    const lantern = glowM(0xff4a2a, 0.8);
    glow.mats.push(lantern);
    for (const dx of [-2.6, 0.6, 2.4]) {
      const l = new THREE.Mesh(new THREE.SphereGeometry(0.28, 12, 9), lantern);
      l.scale.y = 1.3;
      l.position.set(cx + dx, h - 0.6, Z1 + 0.4);
      group.add(l);
    }
  }
  // Florist: a glasshouse with a glass roof, buckets of flowers inside and out.
  {
    const cx = -62, w = 7;
    shell({ cx, w, glassy: true, roof: "glass", wallColor: 0xf2e8ef, floorColor: 0xc9b8a0, sign: strings.florist, signColor: "#c44b8f" });
    const petals = [0xff6b9a, 0xffd24a, 0xffffff, 0xc77dff, 0xff8a3d];
    for (let i = 0; i < 10; i++) {
      const x = cx - 2.8 + (i % 5) * 1.4, z = i < 5 ? Z1 + 1.6 : 7.5 + (i % 2) * 1.6;
      cyl(0.3, 0.24, 0.5, M(0x6a7280, { metalness: 0.4 }), x, 0.25, z, 12);
      for (let k = 0; k < 6; k++) {
        const f = new THREE.Mesh(new THREE.SphereGeometry(0.13, 8, 6), M(petals[(i + k) % 5]));
        f.position.set(x + Math.cos(k) * 0.16, 0.65 + (k % 3) * 0.08, z + Math.sin(k) * 0.16);
        group.add(f);
      }
    }
    for (const x of [cx - 2.2, cx + 2.2]) {
      const fern = new THREE.Mesh(new THREE.SphereGeometry(0.6, 10, 8), M(0x3d9f55, { roughness: 0.9 }));
      fern.position.set(x, 1.6, Z0 + 0.8);
      group.add(fern);
      cyl(0.04, 0.04, 1.2, M(0x4a4f5a), x, 2.6, Z0 + 0.8, 6);
    }
  }
  // Bakery: two storeys with a red pitched roof, an awning, a glass display case of loaves.
  {
    const cx = 33, w = 8;
    const h = shell({ cx, w, upper: true, roof: "pitched", roofColor: 0x8a3d2b, wallColor: 0xf4e3c8, floorColor: 0x9a7a56, sign: strings.bakery, signColor: "#a0622d" });
    awning(cx, w, h, [0xa0622d, 0xf4e3c8]);
    planters(cx);
    box(5, 0.9, 0.9, M(0xe8dcc8), cx, 0.45, 9);
    const case_ = new THREE.Mesh(new THREE.BoxGeometry(5, 0.6, 0.9), glass);
    case_.position.set(cx, 1.2, 9);
    group.add(case_);
    for (let i = 0; i < 12; i++) {
      const loaf = new THREE.Mesh(new THREE.SphereGeometry(0.18, 10, 8), M([0xc88a4a, 0xa0622d, 0xe0b070][i % 3]));
      loaf.scale.set(1.6, 0.8, 1);
      loaf.position.set(cx - 2.1 + (i % 6) * 0.84, 1.0 + Math.floor(i / 6) * 0.25, 8.8 + (i % 2) * 0.3);
      group.add(loaf);
    }
  }
  // Arcade: wide and tall, the door at the right end, a neon frame round the front, a row of cabinets.
  {
    const cx = 45, w = 10, doorDx = 3.6;
    const h = shell({ cx, w, wall: 4.2, doorDx, wallColor: 0x1d1b2e, floorColor: 0x2a2540, sign: strings.arcade, signColor: "#7a5cff" });
    const neon = [glowM(0xff4dd2, 0.9), glowM(0x4bc0ff, 0.9)];
    glow.mats.push(...neon);
    box(w, 0.08, 0.08, neon[0], cx, h + 0.05, Z1 + 0.15).castShadow = false;
    for (const sx of [-1, 1]) box(0.08, h, 0.08, neon[1], cx + (sx * w) / 2, h / 2, Z1 + 0.15).castShadow = false;
    [0xff4d8d, 0x4bc0ff, 0x5ee0b5, 0xffd24a].forEach((c, i) => {
      const x = cx - 4 + i * 1.6;
      box(1.0, 2.0, 0.9, M(0x23262d), x, 1.0, 6.4);
      const screen = glowM(c, 0.7);
      glow.mats.push(screen);
      box(0.8, 0.6, 0.02, screen, x, 1.5, 6.86).castShadow = false;
      box(0.9, 0.08, 0.4, M(c), x, 1.02, 7.05);
    });
    box(1.6, 1.0, 1.0, M(0x3a3f6a), cx + 1.5, 0.5, 10);
  }
  // Gelato: a small kiosk served through a hatch, a giant cone on its roof, a table outside.
  {
    const cx = 54, w = 5;
    const h = shell({ cx, w, wall: 3, hatch: true, wallColor: 0x7fd1c4, floorColor: 0xd9cfc0, sign: strings.gelato, signColor: "#3d8f8f" });
    awning(cx, w, h, [0xffc2d6, 0xffffff]);
    box(4.4, 1.0, 0.9, M(0xf2f2f2, { roughness: 0.3 }), cx, 0.5, 10.6);
    for (let i = 0; i < 6; i++) box(0.5, 0.06, 0.4, M([0xffc2d6, 0xfff3b0, 0x8b5a3c, 0xb8f0c8][i % 4]), cx - 1.5 + i * 0.6, 1.03, 10.6).castShadow = false;
    const cone = new THREE.Mesh(new THREE.ConeGeometry(0.7, 1.8, 16), M(0xd9a05b));
    cone.rotation.x = Math.PI;
    cone.position.set(cx + 1.4, h + 1.0, 8.5);
    group.add(cone);
    const scoop = new THREE.Mesh(new THREE.SphereGeometry(0.8, 16, 12), M(0xffc2d6));
    scoop.position.set(cx + 1.4, h + 2.1, 8.5);
    group.add(scoop);
    terrace(cx - 1.2, Z1 + 1.0, 0x7fd1c4);
  }

  // ---- the street furniture: a zebra crossing to the lobby door, traffic lights, a bus stop, a food truck ----
  const zebra = M(0xf2f2f2);
  for (let i = 0; i < 6; i++) box(4, 0.02, 0.6, zebra, 18, -0.24, STREET.roadZ0 + 0.7 + i * 1.3).castShadow = false;
  for (const [z, ry] of [[STREET.roadZ0 - 0.4, 0], [STREET.roadZ1 + 0.4, Math.PI]]) {
    cyl(0.07, 0.07, 3.2, M(0x2b2e36), 15.6, 1.4, z, 8);
    const head = box(0.4, 1.0, 0.3, M(0x2b2e36), 15.6, 3.2, z);
    head.rotation.y = ry;
    [0xff3b2a, 0xffb020, 0x3ddc84].forEach((c, i) => {
      const lamp = new THREE.Mesh(new THREE.SphereGeometry(0.1, 8, 6), new THREE.MeshBasicMaterial({ color: i === 2 ? c : new THREE.Color(c).multiplyScalar(0.25) }));
      lamp.position.set(15.6, 3.5 - i * 0.3, z + (ry ? -0.17 : 0.17));
      group.add(lamp);
    });
  }
  {
    const z = STREET.roadZ1 + 1.6, x = -8;
    const pole = M(0x4a4f5a);
    for (const dx of [-1.6, 1.6]) box(0.08, 2.6, 0.08, pole, x + dx, 1.0, z + 0.5);
    box(3.6, 0.1, 1.4, pole, x, 2.3, z);
    const back = new THREE.Mesh(new THREE.PlaneGeometry(3.4, 1.9), glass);
    back.position.set(x, 1.15, z + 0.55);
    group.add(back);
    box(2.8, 0.08, 0.4, M(0x7a5a3a), x, 0.25, z + 0.25);
    const busSign = box(0.5, 0.5, 0.05, M(0x2b6fd1), x - 2.4, 2.4, z);
    busSign.castShadow = false;
    cyl(0.04, 0.04, 2.4, pole, x - 2.4, 0.9, z, 6);
  }
  {
    const x = 28, z = STREET.roadZ1 + 1.4;
    box(4.6, 2.2, 2.0, M(0xffd24a), x, 1.3, z);
    box(1.6, 1.6, 2.0, M(0xffd24a), x + 3, 1.0, z);
    box(1.2, 0.8, 0.02, M(0xbfd8ee, { roughness: 0.1 }), x + 3.2, 1.4, z - 1.01);
    box(3, 1.0, 0.04, M(0x2b2e36), x - 0.3, 1.5, z - 1.02);
    const flap = box(3.2, 0.06, 0.9, M(0xff6b4a), x - 0.3, 2.25, z - 1.4);
    flap.rotation.x = -0.35;
    for (const [dx, dz] of [[-1.5, 0.8], [1.5, 0.8], [-1.5, -0.8], [1.5, -0.8], [3.5, 0.8], [3.5, -0.8]]) {
      const wheel = cyl(0.35, 0.35, 0.25, M(0x111111), x + dx, 0.05, z + dz, 12);
      wheel.rotation.x = Math.PI / 2;
    }
  }
  return { group, glow };
}
