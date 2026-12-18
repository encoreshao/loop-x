// The office people: a blocky figure whose body, head, arms and legs are separate groups so the
// agents can pose them. The look comes from the persona (persona.js): skin, hair and its style
// (`short`, `bob`, `long`, `bun`), shirt, trousers, glasses and a headset. Props held in the hands
// (a mug, a book, a phone, a sheet of paper) start hidden.

// Geometries are shared by every person (per THREE instance).
const geometryCache = new WeakMap();
function geometries(THREE) {
  let g = geometryCache.get(THREE);
  if (!g) {
    g = {
      torso: new THREE.BoxGeometry(0.62, 0.8, 0.36),
      head: new THREE.SphereGeometry(0.28, 24, 18),
      cap: new THREE.SphereGeometry(0.3, 24, 18, 0, Math.PI * 2, 0, Math.PI * 0.55),
      back: new THREE.BoxGeometry(0.56, 0.62, 0.16),
      bob: new THREE.BoxGeometry(0.62, 0.36, 0.5),
      bun: new THREE.SphereGeometry(0.13, 14, 10),
      eye: new THREE.SphereGeometry(0.035, 8, 8),
      lens: new THREE.TorusGeometry(0.06, 0.012, 6, 16),
      bridge: new THREE.BoxGeometry(0.06, 0.012, 0.012),
      band: new THREE.TorusGeometry(0.31, 0.02, 6, 24, Math.PI),
      cup: new THREE.CylinderGeometry(0.07, 0.07, 0.05, 14),
      mic: new THREE.BoxGeometry(0.015, 0.015, 0.2),
      arm: new THREE.CylinderGeometry(0.09, 0.08, 0.8, 10),
      hand: new THREE.SphereGeometry(0.09, 10, 8),
      thigh: new THREE.CylinderGeometry(0.1, 0.09, 0.42, 10),
      shin: new THREE.CylinderGeometry(0.09, 0.08, 0.55, 10),
      shoe: new THREE.BoxGeometry(0.16, 0.08, 0.26),
      mug: new THREE.CylinderGeometry(0.07, 0.06, 0.14, 12),
      book: new THREE.BoxGeometry(0.3, 0.04, 0.22),
      phone: new THREE.BoxGeometry(0.08, 0.15, 0.015),
      paper: new THREE.BoxGeometry(0.22, 0.005, 0.3),
    };
    geometryCache.set(THREE, g);
  }
  return g;
}

/// A person facing -z, feet at the origin.
export function buildPerson(THREE, look) {
  const G = geometries(THREE);
  const M = (c) => new THREE.MeshStandardMaterial({ color: c, roughness: 0.7, metalness: 0.05 });
  const mesh = (geo, mat, x, y, z, parent) => {
    const m = new THREE.Mesh(geo, mat);
    m.position.set(x, y, z);
    m.castShadow = true;
    m.receiveShadow = true;
    parent.add(m);
    return m;
  };
  const group = new THREE.Group();
  const body = new THREE.Group();
  group.add(body);
  const shirtMat = M(look.shirt), skinMat = M(look.skin), pantsMat = M(look.pants), hairMat = M(look.hair);
  mesh(G.torso, shirtMat, 0, 1.4, 0, body);
  const head = new THREE.Group();
  head.position.set(0, 2.1, 0);
  body.add(head);
  mesh(G.head, skinMat, 0, 0, 0, head);
  mesh(G.cap, hairMat, 0, 0.04, 0.03, head);
  if (look.style === "long") mesh(G.back, hairMat, 0, -0.22, 0.17, head);
  if (look.style === "bob") mesh(G.bob, hairMat, 0, -0.06, 0.06, head);
  if (look.style === "bun") mesh(G.bun, hairMat, 0, 0.2, 0.24, head);
  const eyeMat = M(0x111111);
  for (const ex of [-0.1, 0.1]) mesh(G.eye, eyeMat, ex, 0.02, -0.26, head).castShadow = false;
  if (look.glasses) {
    const rim = M(0x1b1d22);
    for (const ex of [-0.1, 0.1]) mesh(G.lens, rim, ex, 0.02, -0.285, head).castShadow = false;
    mesh(G.bridge, rim, 0, 0.03, -0.29, head).castShadow = false;
  }
  if (look.headset) {
    const dark = M(0x22252b);
    const band = mesh(G.band, dark, 0, 0.02, 0, head);
    band.rotation.y = Math.PI / 2;
    for (const sx of [-1, 1]) {
      const c = mesh(G.cup, dark, sx * 0.29, -0.02, 0, head);
      c.rotation.z = Math.PI / 2;
    }
    const mic = mesh(G.mic, dark, 0.24, -0.12, -0.12, head);
    mic.rotation.y = 0.5;
  }
  const arm = (sx) => {
    const a = new THREE.Group();
    a.position.set(sx * 0.4, 1.7, 0);
    body.add(a);
    mesh(G.arm, shirtMat, 0, -0.4, 0, a);
    mesh(G.hand, skinMat, 0, -0.84, 0, a);
    return a;
  };
  const shoeMat = M(0x1a1a1a);
  const leg = (sx) => {
    const hip = new THREE.Group();
    hip.position.set(sx * 0.16, 1.0, 0);
    body.add(hip);
    mesh(G.thigh, pantsMat, 0, -0.21, 0, hip);
    const knee = new THREE.Group();
    knee.position.set(0, -0.42, 0);
    hip.add(knee);
    mesh(G.shin, pantsMat, 0, -0.275, 0, knee);
    mesh(G.shoe, shoeMat, 0, -0.58, -0.06, knee);
    return { hip, knee };
  };
  const lArm = arm(-1), rArm = arm(1);
  const prop = (geo, mat, parent, x, y, z) => {
    const m = mesh(geo, mat, x, y, z, parent);
    m.visible = false;
    return m;
  };
  const props = {
    mug: prop(G.mug, M(0xffffff), rArm, 0, -0.9, -0.08),
    book: prop(G.book, M(0xd64545), rArm, -0.15, -0.92, -0.1),
    phone: prop(G.phone, M(0x15171b), rArm, 0, -0.9, -0.08),
    paper: prop(G.paper, M(0xffffff), rArm, -0.12, -0.92, -0.12),
  };
  return { group, body, head, lArm, rArm, legL: leg(-1), legR: leg(1), props, shirtMat };
}
