// The office people: an adult figure with a shaped torso, bending elbows and knees, hands with
// fingers and a face, in separate groups so the agents can pose them. The look comes from the
// persona (persona.js): skin, hair and its style (`short`, `bob`, `long`, `bun`), shirt, `top`
// (`polo`, `tee`, `print` (a tee with a picture), `crew` (a plain jumper), `hoodie`, else a buttoned
// shirt), `slim` shoulders, trousers, shoes, a watch, glasses and a
// headset. Props held in the hands (a mug, a book, a phone, a sheet of paper) start hidden.

const V = new URL(import.meta.url).search;
const { bake, createKit, loft, mergeParts } = await import("./kit.js" + V);

/// Real proportions read small from the overview, so people are drawn a little larger than life.
const SCALE = 1.1;

const step = (a, b, v) => {
  const t = Math.max(0, Math.min(1, (v - a) / (b - a)));
  return t * t * (3 - 2 * t);
};
/// The head's surface, pushed out by `grow(y, f)` (`f`: -1 at the face, 1 at the back). `jaw`
/// narrows it towards the chin.
function headShape(THREE, grow, jaw = true) {
  const g = new THREE.SphereGeometry(1, 32, 26), p = g.attributes.position;
  for (let i = 0; i < p.count; i++) {
    const x = p.getX(i), y = p.getY(i), z = p.getZ(i);
    const k = jaw && y < 0 ? 1 - 0.34 * Math.pow(-y, 1.6) : 1, o = grow(y * 0.118, z);
    p.setXYZ(i, x * k * (0.078 + o), y * (0.118 + o), z * (z < 0 ? 0.5 + k / 2 : k) * (0.096 + o));
  }
  g.computeVertexNormals();
  return g;
}
/// How low the hair comes (forehead, sides, nape) and how thick it is, per style.
const HAIRLINE = { short: [0.06, 0.018, -0.05], bun: [0.066, 0.012, -0.075], bob: [0.052, -0.1, -0.112], long: [0.06, -0.1, -0.115] };
const VOLUME = { short: 0.018, bun: 0.014, bob: 0.027, long: 0.021 };
function hairShape(THREE, style) {
  const [front, side, back] = HAIRLINE[style], vol = VOLUME[style], full = style === "bob" || style === "long";
  return headShape(THREE, (y, f) => {
    const low = f < 0 ? front + (side - front) * step(full ? -0.72 : -0.6, full ? -0.42 : -0.1, f) : side + (back - side) * step(0, 0.7, f);
    // Below the hairline the surface dips inside the head.
    return -0.01 + step(low - 0.006, low + 0.008, y) * (0.01 + vol + Math.max(0, y) * 0.09);
  }, !full);
}

const SHORT_SLEEVES = new Set(["polo", "tee", "print"]);

/// A person facing -z, feet at the origin.
export function buildPerson(THREE, look) {
  const group = new THREE.Group(), body = new THREE.Group();
  body.scale.setScalar(SCALE);
  group.add(body);
  const { M, add, box, cyl, ball, shape, tube, group: node } = createKit(THREE, body);
  const tint = (c, k) => new THREE.Color(c).multiplyScalar(k).getHex();
  const cloth = M(look.shirt, { roughness: 0.92, envMapIntensity: 0.25 }), skin = M(look.skin, { roughness: 0.55 });
  const trim = M(tint(look.shirt, 1.25), { roughness: 0.9 });
  const trousers = M(look.pants, { roughness: 0.95, envMapIntensity: 0.2 }), hair = M(look.hair, { roughness: 0.78, envMapIntensity: 0.4 });
  const dark = M(0x1b1d22, { roughness: 0.35 }), white = M(0xf6f6f4, { roughness: 0.4 });
  const at = (parent, x, y, z) => node(x, y, z, 0, parent);
  const s = look.slim ? 0.9 : 1;

  // ---------- torso ----------
  const trunk = at(body, 0, 0, 0);
  shape([[0.79, 0.1, 0.08], [0.83, 0.148 * s, 0.108], [0.9, 0.158, 0.114], [0.985, 0.146, 0.102]], trousers, 0, 0, 0, trunk);
  shape([[0.965, 0.151, 0.107], [0.995, 0.15, 0.106]], dark, 0, 0, 0, trunk);
  shape([
    [0.98, 0.152, 0.109], [1.06, 0.146 * s, 0.103], [1.16, 0.153 * s, 0.107], [1.27, 0.172 * s, look.slim ? 0.121 : 0.117, 0, look.slim ? -0.008 : 0],
    [1.36, 0.184 * s, 0.108], [1.415, 0.172 * s, 0.092], [1.45, 0.118 * s, 0.075], [1.478, 0.066, 0.062],
  ], cloth, 0, 0, 0, trunk, 28, 2.3);
  shape([[1.44, 0.056, 0.055], [1.5, 0.05, 0.052], [1.58, 0.052, 0.056]], skin, 0, 0, 0, trunk);
  if (look.top === "hoodie") {
    // The hood lying on the shoulders, its cords and the front pocket.
    shape([[1.4, 0.09, 0.05, 0, 0.075], [1.44, 0.118, 0.075, 0, 0.055], [1.485, 0.105, 0.075, 0, 0.042], [1.52, 0.075, 0.05, 0, 0.055]], cloth, 0, 0, 0, trunk);
    shape([[1.45, 0.084, 0.078], [1.482, 0.066, 0.066]], trim, 0, 0, 0, trunk);
    for (const side of [-1, 1]) tube([[side * 0.03, 1.455, -0.075], [side * 0.034, 1.4, -0.103], [side * 0.032, 1.33, -0.117]], 0.004, white, trunk);
    box(0.17, 0.09, 0.02, trim, 0, 1.06, -0.1, trunk, 0.01);
  } else if (look.top === "tee" || look.top === "print" || look.top === "crew") {
    if (look.top === "print") {
      // A round sun over a wave.
      const ink = M(look.print ?? 0xffffff, { roughness: 0.9 });
      cyl(0.04, 0.04, 0.006, ink, 0, 1.31, -0.119, trunk, 24).rotation.x = Math.PI / 2;
      for (const y of [1.25, 1.232]) box(0.11, 0.008, 0.006, ink, 0, y, -0.121, trunk, 0.003);
    }
    shape([[1.462, 0.074, 0.07], [1.482, 0.06, 0.059]], trim, 0, 0, 0, trunk);
  } else {
    for (const side of [-1, 1]) box(0.058, 0.012, 0.05, trim, side * 0.035, 1.468, -0.066, trunk, 0.005).rotation.set(0.75, side * 0.5, side * -0.25);
    for (let y = 1.4; y > (look.top === "polo" ? 1.32 : 1); y -= 0.075) ball(0.0055, white, 0, y, y > 1.38 ? -0.098 : y > 1.2 ? -0.121 : -0.108, trunk);
  }
  // A staff badge on its lanyard.
  if (look.badge !== false) {
    const strap = M(look.strap ?? 0x2f6fde, { roughness: 0.8 });
    for (const side of [-1, 1]) tube([[side * 0.06, 1.455, -0.062], [side * 0.045, 1.34, -0.124], [side * 0.012, 1.215, -0.126]], 0.0045, strap, trunk);
    box(0.058, 0.08, 0.005, white, 0, 1.17, -0.124, trunk, 0.004);
    box(0.058, 0.016, 0.006, strap, 0, 1.2, -0.1245, trunk, 0.002);
    box(0.024, 0.026, 0.006, skin, 0, 1.172, -0.1245, trunk, 0.003);
  }
  bake(THREE, trunk);

  // ---------- head ----------
  const head = at(body, 0, 1.635, 0);
  // A touch larger than life, so a face still reads from across the room.
  head.scale.setScalar(1.13);
  add(headShape(THREE, () => 0), skin, 0, 0, 0, head);
  add(hairShape(THREE, look.style), hair, 0, 0, 0, head);
  const iris = M(0x3a2416, { roughness: 0.2 }), lip = M(new THREE.Color(look.skin).multiply(new THREE.Color(0xc87a70)).getHex(), { roughness: 0.5 });
  const glint = M(0xffffff, { emissive: 0xffffff, emissiveIntensity: 0.8 });
  const blush = M(new THREE.Color(look.skin).lerp(new THREE.Color(0xd9776a), 0.13).getHex(), { roughness: 0.7 });
  for (const side of [-1, 1]) {
    ball(0.0165, white, side * 0.032, 0.011, -0.0745, head);
    ball(0.0105, iris, side * 0.0312, 0.0105, -0.0826, head);
    ball(0.0062, dark, side * 0.031, 0.0105, -0.0878, head);
    ball(0.0023, glint, side * 0.031 - 0.0025, 0.0145, -0.0934, head);
    // A little colour in the cheeks.
    const cheek = ball(1, blush, side * 0.0455, -0.026, -0.0705, head);
    cheek.scale.set(0.0145, 0.0095, 0.0045);
    cheek.rotation.y = side * -0.5;
    // The upper lid and the brow.
    tube([[side * 0.0155, 0.015, -0.0885], [side * 0.031, 0.0285, -0.0895], [side * 0.049, 0.0155, -0.0795]], 0.0026, dark, head);
    tube([[side * 0.016, 0.0445, -0.092], [side * 0.032, 0.0485, -0.0885], [side * 0.051, 0.0405, -0.0765]], 0.003, hair, head);
    const ear = ball(1, skin, side * 0.079, 0, 0.008, head);
    ear.scale.set(0.011, 0.028, 0.018);
    ear.rotation.y = side * 0.3;
  }
  shape([[-0.032, 0.007, 0.008, 0, -0.092], [-0.024, 0.0145, 0.0135, 0, -0.096], [-0.01, 0.009, 0.0125, 0, -0.094], [0.02, 0.0055, 0.007, 0, -0.09]], skin, 0, 0, 0, head, 14);
  // A small smile.
  tube([[-0.027, -0.0475, -0.08], [-0.011, -0.0565, -0.089], [0.011, -0.0565, -0.089], [0.027, -0.0475, -0.08]], 0.004, lip, head);
  if (look.style === "long") shape([[-0.29, 0.05, 0.016, 0, 0.088], [-0.24, 0.083, 0.032, 0, 0.082], [-0.12, 0.099, 0.05, 0, 0.066], [0, 0.092, 0.058, 0, 0.05], [0.05, 0.06, 0.04, 0, 0.045]], hair, 0, 0, 0, head);
  if (look.style === "bun") {
    ball(0.047, hair, 0, 0.075, 0.112, head);
    add(new THREE.TorusGeometry(0.03, 0.007, 8, 20), cloth, 0, 0.066, 0.083, head).rotation.x = -0.5;
  }
  if (look.glasses) {
    for (const side of [-1, 1]) {
      add(new THREE.TorusGeometry(0.0215, 0.0024, 8, 28), dark, side * 0.032, 0.01, -0.103, head);
      tube([[side * 0.053, 0.014, -0.1], [side * 0.082, 0.014, -0.05], [side * 0.086, 0.008, 0.012]], 0.0022, dark, head);
    }
    tube([[-0.011, 0.014, -0.104], [0, 0.018, -0.106], [0.011, 0.014, -0.104]], 0.0022, dark, head);
  }
  if (look.headset) {
    tube([[-0.098, 0, 0.01], [-0.085, 0.09, 0.01], [0, 0.146, 0.01], [0.085, 0.09, 0.01], [0.098, 0, 0.01]], 0.0065, dark, head);
    for (const side of [-1, 1]) cyl(0.031, 0.031, 0.022, dark, side * 0.096, -0.002, 0.01, head).rotation.z = Math.PI / 2;
    tube([[0.1, -0.015, -0.01], [0.088, -0.055, -0.065], [0.04, -0.066, -0.106]], 0.0032, dark, head);
    ball(0.0075, dark, 0.038, -0.066, -0.107, head);
  }
  bake(THREE, head);

  // ---------- arms ----------
  const placed = (x, y, z, rx = 0, rz = 0) => new THREE.Matrix4().makeRotationFromEuler(new THREE.Euler(rx, 0, rz)).setPosition(x, y, z);
  function handShape(side) {
    const finger = (len, r) => new THREE.CapsuleGeometry(r, len, 4, 8);
    const palm = loft(THREE, [[-0.342, 0.033, 0.014], [-0.31, 0.037, 0.0175], [-0.265, 0.028, 0.02], [-0.235, 0.023, 0.022]], 16);
    const fingers = [[-0.0255, 0.026], [-0.0087, 0.034], [0.0085, 0.031], [0.025, 0.021]].map(([x, len]) => [finger(len, 0.0103), placed(x, -0.35 - len / 2, -0.007, 0.42)]);
    return mergeParts(THREE, [[palm, placed(0, 0, 0)], ...fingers, [finger(0.03, 0.011), placed(-side * 0.04, -0.303, -0.01, 0.35, -side * 0.5)]]);
  }
  const arm = (side) => {
    const upper = at(body, side * 0.192 * s, 1.382, 0);
    shape([[-0.29, 0.038, 0.04], [-0.27, 0.043, 0.045], [-0.12, 0.05, 0.053], [-0.03, 0.056, 0.059], [0.01, 0.049, 0.054], [0.034, 0.034, 0.04], [0.046, 0.014, 0.018]], cloth, 0, 0, 0, upper);
    const fore = at(upper, 0, -0.275, 0);
    if (SHORT_SLEEVES.has(look.top)) {
      shape([[-0.25, 0.023, 0.024], [-0.16, 0.03, 0.031], [-0.05, 0.037, 0.038], [0.02, 0.034, 0.036]], skin, 0, 0, 0, fore);
      shape([[-0.02, 0.044, 0.046], [0.02, 0.04, 0.042]], cloth, 0, 0, 0, fore);
    } else {
      shape([[-0.225, 0.031, 0.032], [-0.2, 0.033, 0.034], [-0.05, 0.041, 0.043], [0.03, 0.038, 0.04]], cloth, 0, 0, 0, fore);
      shape([[-0.24, 0.032, 0.033], [-0.21, 0.034, 0.035]], trim, 0, 0, 0, fore);
    }
    add(handShape(side), skin, 0, 0, 0, fore).rotation.y = side * 0.3;
    return { upper, fore };
  };
  const l = arm(-1), r = arm(1);
  if (look.watch) shape([[-0.25, 0.03, 0.031], [-0.225, 0.031, 0.032]], dark, 0, 0, 0, l.fore);

  // ---------- legs ----------
  const shoe = M(look.shoes ?? 0x24262b, { roughness: 0.5 });
  const leg = (side) => {
    const hip = at(body, side * 0.082, 0.9, 0);
    shape([[-0.45, 0.05, 0.054], [-0.3, 0.063, 0.069], [-0.12, 0.076, 0.086], [0, 0.079, 0.094], [0.05, 0.06, 0.075]], trousers, 0, 0, 0, hip);
    const knee = at(hip, 0, -0.43, 0);
    shape([[-0.405, 0.05, 0.053], [-0.36, 0.046, 0.05], [-0.14, 0.05, 0.057], [0, 0.051, 0.055], [0.03, 0.042, 0.046]], trousers, 0, 0, 0, knee);
    shape([[-0.468, 0.046, 0.128, 0, -0.048], [-0.448, 0.049, 0.132, 0, -0.048]], white, 0, 0, 0, knee, 24, 2.6);
    shape([[-0.45, 0.046, 0.127, 0, -0.048], [-0.425, 0.045, 0.115, 0, -0.04], [-0.4, 0.04, 0.066, 0, -0.006], [-0.375, 0.037, 0.045]], shoe, 0, 0, 0, knee, 24, 2.4);
    bake(THREE, knee);
    return { hip, knee };
  };
  const legL = leg(-1), legR = leg(1);

  // ---------- what the right hand can hold ----------
  const prop = (x, y, z, build) => {
    const g = at(r.fore, x, y, z);
    build(g);
    bake(THREE, g);
    g.visible = false;
    return g;
  };
  const props = {
    // The agents keep it upright, so it turns about its own middle.
    mug: prop(-0.01, -0.345, -0.05, (g) => {
      cyl(0.037, 0.034, 0.09, white, 0, 0, 0, g);
      cyl(0.032, 0.032, 0.004, M(0x3b2314, { roughness: 0.2 }), 0, 0.044, 0, g);
      add(new THREE.TorusGeometry(0.022, 0.006, 8, 20), white, 0.044, 0, 0, g);
    }),
    book: prop(-0.13, -0.37, -0.045, (g) => {
      for (const side of [-1, 1]) {
        box(0.135, 0.2, 0.006, M(0xa8323a), side * 0.066, 0, 0.012, g, 0.002).rotation.y = side * 0.16;
        box(0.125, 0.19, 0.014, white, side * 0.063, 0, 0, g, 0.003).rotation.y = side * 0.16;
      }
    }),
    phone: prop(-0.015, -0.37, -0.026, (g) => {
      box(0.07, 0.145, 0.009, dark, 0, 0, 0, g, 0.004);
      box(0.063, 0.135, 0.002, M(0x5f8fe0, { emissive: 0x3f74d0, emissiveIntensity: 0.7 }), 0, 0, -0.005, g, 0);
    }),
    paper: prop(-0.12, -0.38, -0.03, (g) => {
      box(0.21, 0.297, 0.002, white, 0, 0, 0, g, 0);
      for (let i = 0; i < 7; i++) box(0.15 - (i % 3) * 0.03, 0.006, 0.001, M(0x8a93a3), -0.01, 0.11 - i * 0.03, -0.002, g, 0);
    }),
  };
  bake(THREE, l.upper, [l.fore]);
  bake(THREE, r.upper, [r.fore]);
  bake(THREE, l.fore);
  bake(THREE, r.fore, Object.values(props));
  return { group, body, head, lArm: l.upper, rArm: r.upper, lFore: l.fore, rFore: r.fore, legL, legR, props };
}
