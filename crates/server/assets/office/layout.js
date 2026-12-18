// The desks: two pods of four (two rows facing each other across a low divider) and the
// studio's edit desk. Five of them belong to the colleagues (floor.js `SEATS`); the rest are hot
// desks with their screens off. `buildLayout` is plain data; `furnish` draws the desks, chairs,
// screens and the clutter of a desk in use, and gives each colleague's seat its `screenMat`.

const V = new URL(import.meta.url).search;
const [{ rng }, plan] = await Promise.all([import("./world.js" + V), import("./floor.js" + V)]);
const { SEATS, DESKS, PODS, STUDIO } = plan;

export const SEAT_COUNT = SEATS.length;

/// Seat `i` for colleague `i`: at (x, 0, z), facing `face`.
export function buildLayout() {
  return { seats: SEATS.map((s) => ({ ...s, y: 0, screenMat: null, lit: false })) };
}

export function furnish(scene, THREE, layout, seed = 11) {
  const R = rng(seed);
  const group = new THREE.Group();
  scene.add(group);
  const M = (c, o = {}) => new THREE.MeshStandardMaterial({ color: c, roughness: 0.7, metalness: 0.05, ...o });
  function box(w, h, d, mat, x, y, z, parent = group) {
    const m = new THREE.Mesh(new THREE.BoxGeometry(w, h, d), mat);
    m.position.set(x, y, z);
    m.castShadow = true;
    m.receiveShadow = true;
    parent.add(m);
    return m;
  }
  function cyl(r1, r2, h, mat, x, y, z, parent = group, seg = 14) {
    const m = new THREE.Mesh(new THREE.CylinderGeometry(r1, r2, h, seg), mat);
    m.position.set(x, y, z);
    m.castShadow = true;
    m.receiveShadow = true;
    parent.add(m);
    return m;
  }
  const top = M(0xf2efe9, { roughness: 0.4 }), steel = M(0x3a3f48, { roughness: 0.5, metalness: 0.3 });
  const bezel = M(0x15171b), keys = M(0xd9dadd), chairMat = M(0x2f333b), mesh = M(0x4a505c, { roughness: 0.9 });
  const felt = M(0x7c8a9e, { roughness: 1 });

  // Pod frames: one long top per row, legs at the ends and a fabric divider between the rows.
  for (const p of PODS) {
    for (const s of [-1, 1]) {
      box(3.8, 0.05, 0.8, top, p.x, 0.75, p.z + s * 0.42);
      for (const dx of [-1.85, 1.85]) box(0.06, 0.73, 0.72, steel, p.x + dx, 0.365, p.z + s * 0.42);
    }
    box(3.8, 0.42, 0.05, felt, p.x, 0.98, p.z);
  }
  // The studio's edit desk.
  box(2.2, 0.05, 0.9, top, STUDIO.desk[0], 0.75, STUDIO.desk[1]);
  for (const dx of [-1.0, 1.0]) box(0.06, 0.73, 0.8, steel, STUDIO.desk[0] + dx, 0.365, STUDIO.desk[1]);

  const mine = new Set(layout.seats.map((s) => `${s.x.toFixed(2)},${s.z.toFixed(2)}`));
  const all = [...DESKS.map((d) => ({ ...d, y: 0 })), ...layout.seats.filter((s) => s.studio)];
  for (const desk of all) {
    const seat = layout.seats.find((s) => `${s.x.toFixed(2)},${s.z.toFixed(2)}` === `${desk.x.toFixed(2)},${desk.z.toFixed(2)}`);
    const taken = mine.has(`${desk.x.toFixed(2)},${desk.z.toFixed(2)}`);
    // Local frame: the person sits at the origin facing -z, the desk edge ~0.5 m ahead.
    const yaw = Math.atan2(-(desk.face[0] - desk.x), -(desk.face[1] - desk.z));
    const st = new THREE.Group();
    st.position.set(desk.x, 0, desk.z);
    st.rotation.y = yaw;
    group.add(st);
    const ahead = desk.studio ? -1.1 : -1.12;
    // A monitor on an arm (two at a colleague's desk), a keyboard and a mouse.
    const screens = taken ? [-0.33, 0.33] : [0];
    let screenMat = null;
    for (const sx of screens) {
      const ang = screens.length > 1 ? -Math.sign(sx) * 0.18 : 0;
      const g = new THREE.Group();
      g.position.set(sx, 1.18, ahead + 0.02);
      g.rotation.y = ang;
      st.add(g);
      box(0.66, 0.4, 0.03, bezel, 0, 0, 0, g);
      const mat = sx <= 0 || screens.length === 1 ? (screenMat = new THREE.MeshStandardMaterial({ color: 0x0f1218, emissive: 0x000000 })) : new THREE.MeshStandardMaterial({ color: 0x0f1218, emissive: taken ? 0x1d3a66 : 0x000000, emissiveIntensity: 0.35 });
      const s = new THREE.Mesh(new THREE.PlaneGeometry(0.62, 0.36), mat);
      s.position.z = 0.017;
      g.add(s);
      box(0.05, 0.38, 0.05, steel, 0, -0.24, -0.04, g);
    }
    box(0.25, 0.015, 0.2, steel, 0, 0.785, ahead + 0.02, st);
    box(0.46, 0.02, 0.15, keys, 0, 0.785, -0.78, st);
    box(0.06, 0.02, 0.1, keys, 0.36, 0.785, -0.78, st);
    if (taken) {
      // What a desk in use collects: a mug, a notebook, a plant or a lamp, a photo frame.
      if (R() > 0.3) cyl(0.045, 0.04, 0.1, M([0xffffff, 0xd64545, 0x2b6fd6][Math.floor(R() * 3)]), -0.6, 0.82, -0.7, st, 10);
      box(0.2, 0.015, 0.28, M([0x2b2f36, 0xe8a33d, 0x2a9d5a][Math.floor(R() * 3)]), 0.62, 0.78, -0.8, st).rotation.y = (R() - 0.5) * 0.5;
      if (R() > 0.5) {
        cyl(0.06, 0.05, 0.1, M(0xe7e3da), -0.8, 0.82, -0.95, st, 10);
        const leaf = new THREE.Mesh(new THREE.SphereGeometry(0.09, 10, 8), M(0x3d9f55, { roughness: 0.8 }));
        leaf.position.set(-0.8, 0.93, -0.95);
        st.add(leaf);
      } else {
        cyl(0.06, 0.07, 0.02, steel, -0.8, 0.785, -0.95, st, 10);
        const arm = cyl(0.012, 0.012, 0.42, steel, -0.8, 0.98, -0.95, st, 6);
        arm.rotation.x = 0.35;
        cyl(0.04, 0.08, 0.1, steel, -0.8, 1.17, -0.88, st, 12).rotation.x = 0.6;
      }
      box(0.12, 0.15, 0.015, M(0x8a6a4a), 0.85, 0.86, -1.0, st).rotation.x = -0.2;
    } else if (R() > 0.5) {
      box(0.32, 0.02, 0.22, M(0xbfc3c9), 0.1, 0.78, -0.75, st).rotation.y = 0.3;
    }
    // The office chair: seat, back, gas lift, five-star base. A hot desk's chair is pushed in.
    const chair = new THREE.Group();
    chair.position.z = taken ? 0 : -0.45;
    chair.rotation.y = taken ? 0 : (R() - 0.5) * 0.4;
    st.add(chair);
    box(0.56, 0.08, 0.54, chairMat, 0, 0.5, 0, chair);
    box(0.52, 0.62, 0.06, mesh, 0, 0.92, 0.3, chair).rotation.x = -0.1;
    cyl(0.03, 0.03, 0.4, steel, 0, 0.28, 0, chair, 8);
    for (let i = 0; i < 5; i++) {
      const a = (i / 5) * Math.PI * 2;
      const leg = box(0.32, 0.03, 0.05, steel, Math.cos(a) * 0.16, 0.07, Math.sin(a) * 0.16, chair);
      leg.rotation.y = -a;
      cyl(0.03, 0.03, 0.04, bezel, Math.cos(a) * 0.3, 0.03, Math.sin(a) * 0.3, chair, 8).castShadow = false;
    }
    if (seat) seat.screenMat = screenMat;
  }
  return group;
}
