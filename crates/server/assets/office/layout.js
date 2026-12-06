// Where the colleagues sit: the three who share the loops at one round desk on floor 101
// (engineering), its hollow centre holding a plant, the seats spaced evenly around it; the video
// and chat colleagues at their own desks in the studio on floor 100. `buildLayout` is plain data;
// `furnish` draws the desks, the plant, the chairs and a small screen in front of each seat.

const V = new URL(import.meta.url).search;
const [{ rng }, { floorY }] = await Promise.all([import("./world.js" + V), import("./annex.js" + V)]);

/// How many colleagues the office has, whatever the number of loops: three who share the
/// loops, one for the Creator's video jobs and one for the chat.
export const SEATS = 5;
/// How many of them sit at the round desk.
export const ROUND_SEATS = 3;
/// The desk's floor and centre, its outer and inner radius, and how far out the seats are.
export const DESK = { floor: 101, x: -8, z: 1, outer: 3.9, inner: 1.5, seat: 4.7 };
/// The video and chat desks in the studio: where the person sits, facing the back wall.
const STUDIO = { floor: 100, seats: [[8, 4.6], [-6, 4.6]] };

/// Seat `i` of `SEATS`: at (x, y, z) on `floor`, facing `face`. Round-desk seat 0 is at the far
/// side so it faces the default camera; the others follow at 120 degrees.
export function buildLayout() {
  const seats = [];
  const y = floorY(DESK.floor);
  for (let i = 0; i < ROUND_SEATS; i++) {
    const a = -Math.PI / 2 + (i * 2 * Math.PI) / ROUND_SEATS;
    seats.push({ floor: DESK.floor, round: true, x: DESK.x + Math.cos(a) * DESK.seat, y, z: DESK.z + Math.sin(a) * DESK.seat, angle: a, face: [DESK.x, DESK.z], screenMat: null, lit: false });
  }
  for (const [x, z] of STUDIO.seats) {
    seats.push({ floor: STUDIO.floor, round: false, x, y: floorY(STUDIO.floor), z, angle: 0, face: [x, z - 4], screenMat: null, lit: false });
  }
  return { key: "tower", desk: DESK, seats };
}

/// Draws the layout into a new group added to `scene` and gives each seat its `screenMat`.
/// Returns the group, so a later layout can replace it.
export function furnish(scene, THREE, layout, seed = 11) {
  const R = rng(seed);
  const group = new THREE.Group();
  scene.add(group);
  const M = (c, o = {}) => new THREE.MeshStandardMaterial({ color: c, roughness: 0.7, metalness: 0.05, ...o });
  const leafM = (c) => M(c, { roughness: 0.8 });
  function box(w, h, d, mat, x, y, z, parent = group) {
    const m = new THREE.Mesh(new THREE.BoxGeometry(w, h, d), mat);
    m.position.set(x, y, z);
    m.castShadow = true;
    m.receiveShadow = true;
    parent.add(m);
    return m;
  }
  function cyl(r1, r2, h, mat, x, y, z, parent = group, seg = 16) {
    const m = new THREE.Mesh(new THREE.CylinderGeometry(r1, r2, h, seg), mat);
    m.position.set(x, y, z);
    m.castShadow = true;
    m.receiveShadow = true;
    parent.add(m);
    return m;
  }
  const { x: cx, z: cz, outer, inner } = layout.desk;
  const roundSeats = layout.seats.filter((s) => s.round);
  const rd = new THREE.Group();
  rd.position.y = floorY(layout.desk.floor);
  group.add(rd);

  // The desk: a flat ring (a lathed rectangle), a leg between each pair of seats, a brace ring.
  const steel = M(0x4a4f5a);
  const ring = (r0, r1, y0, y1) =>
    new THREE.LatheGeometry([[r0, y0], [r1, y0], [r1, y1], [r0, y1], [r0, y0]].map(([x, y]) => new THREE.Vector2(x, y)), 64);
  const slab = new THREE.Mesh(ring(inner, outer, 0.76, 0.84), new THREE.MeshStandardMaterial({ color: 0xcfa66e, roughness: 0.4, side: THREE.DoubleSide }));
  slab.position.set(cx, 0, cz);
  slab.castShadow = true;
  slab.receiveShadow = true;
  rd.add(slab);
  for (let i = 0; i < roundSeats.length; i++) {
    const a = roundSeats[i].angle + Math.PI / roundSeats.length;
    const r = (outer + inner) / 2;
    box(0.1, 0.76, 0.1, steel, cx + Math.cos(a) * r, 0.38, cz + Math.sin(a) * r, rd);
  }
  const brace = new THREE.Mesh(ring(inner + 0.05, outer - 0.25, 0.33, 0.37), new THREE.MeshStandardMaterial({ color: 0x4a4f5a, roughness: 0.7, side: THREE.DoubleSide }));
  brace.position.set(cx, 0, cz);
  rd.add(brace);

  // The plant in the hollow centre: a planter on the floor and a leafy bush that rises above the desk,
  // scaled with the hole so a bigger desk keeps a plant that fills it.
  const plant = new THREE.Group();
  plant.position.set(cx, 0, cz);
  plant.scale.setScalar(inner / 1.1);
  rd.add(plant);
  cyl(0.55, 0.45, 0.6, M(0xb5651d), 0, 0.3, 0, plant, 20);
  cyl(0.5, 0.5, 0.04, M(0x3b2a1a), 0, 0.6, 0, plant, 20);
  cyl(0.06, 0.08, 0.9, M(0x6b4a2b), 0, 1.05, 0, plant, 8);
  const greens = [0x2f8f4e, 0x3d9f55, 0x4faa62, 0x2a7f46];
  for (let i = 0; i < 14; i++) {
    const a = R() * Math.PI * 2, rr = R() * 0.38, y = 1.35 + R() * 0.65;
    const m = new THREE.Mesh(new THREE.SphereGeometry(0.2 + R() * 0.12, 12, 9), leafM(greens[i % greens.length]));
    m.position.set(Math.cos(a) * rr, y, Math.sin(a) * rr);
    m.castShadow = true;
    plant.add(m);
  }

  // Each seat: a screen on the desk facing the person, a keyboard, and a chair whose back is outward.
  // A studio seat also gets its own desk top and a second screen.
  const bezel = M(0x15171b), keys = M(0x2a2d34), seatMat = M(0x30343d), legMat = M(0x888888), mugMat = M(0xffffff);
  const top = M(0xe8e4dc, { roughness: 0.45 });
  for (const seat of layout.seats) {
    // Local +z points away from what the seat faces, so the person (who faces -z) looks at it.
    const yaw = Math.atan2(-(seat.face[0] - seat.x), -(seat.face[1] - seat.z));
    const st = new THREE.Group();
    st.position.set(seat.x, seat.y, seat.z);
    st.rotation.y = yaw;
    group.add(st);
    if (!seat.round) {
      box(2.2, 0.06, 1.0, top, 0, 0.8, -1.15, st);
      for (const lx of [-1.0, 1.0]) box(0.06, 0.78, 0.9, steel, lx, 0.39, -1.15, st);
      box(0.7, 0.42, 0.04, bezel, 0.75, 1.25, -1.45, st).rotation.y = -0.35;
      const second = new THREE.Mesh(new THREE.PlaneGeometry(0.62, 0.34), new THREE.MeshStandardMaterial({ color: 0x0d1018, emissive: 0x1d3a66, emissiveIntensity: 0.4 }));
      second.position.set(0.74, 1.25, -1.42);
      second.rotation.y = -0.35;
      st.add(second);
    }
    box(1.0, 0.6, 0.05, bezel, 0, 1.3, -1.3, st);
    seat.screenMat = new THREE.MeshStandardMaterial({ color: 0x111111, emissive: 0x000000 });
    const screen = new THREE.Mesh(new THREE.PlaneGeometry(0.9, 0.5), seat.screenMat);
    screen.position.set(0, 1.3, -1.27);
    st.add(screen);
    box(0.1, 0.3, 0.1, steel, 0, 0.99, -1.3, st);
    box(0.55, 0.03, 0.2, keys, 0, 0.86, -0.95, st);
    if (R() > 0.4) cyl(0.07, 0.06, 0.14, mugMat, -0.75, 0.91, -1.1, st, 12);
    box(0.8, 0.1, 0.8, seatMat, 0, 0.5, 0, st);
    box(0.8, 0.8, 0.1, seatMat, 0, 1.0, 0.42, st);
    box(0.08, 0.45, 0.08, legMat, 0, 0.25, 0, st);
    box(0.7, 0.05, 0.05, legMat, 0, 0.05, 0, st);
    box(0.05, 0.05, 0.7, legMat, 0, 0.05, 0, st);
  }
  return group;
}
