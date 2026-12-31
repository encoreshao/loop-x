// What lies outside an office: ground, water, plants, hills fading into the haze and a daytime sky.
// A style's `landscape` says which: its colours, its land, its water (a `river` along a course or
// round `ponds`), and what grows where (`plant`). Everything is drawn in code. Plants are instanced and nothing out here casts a real shadow:
// the ground is darkened under each tree instead, so the office keeps the whole shadow map.

const V = new URL(import.meta.url).search;
const [{ rng }, { outside }, { mergeParts, slab }] = await Promise.all([import("./world.js" + V), import("./floor.js" + V), import("./kit.js" + V)]);

const WATER_Y = -1.15, GROUND_Y = -0.27;
/// The plants: `blobs` of leaves on a trunk, `cards` leaves in all.
const LEAF_SHAPES = {
  oak: { blobs: [[0, 4.6, 0, 1.9], [1.4, 4, 0.5, 1.4], [-1.3, 4.1, -0.4, 1.5], [0.2, 3.7, 1.4, 1.3], [-0.2, 3.9, -1.4, 1.3], [0.3, 6, 0.1, 1.3]], trunk: [0.24, 3.6], cards: 330, size: 1.3, hue: [0x55795a, 0xa3bf8c] },
  birch: { blobs: [[0, 4, 0, 1.15], [0.35, 5.3, 0.2, 1.1], [-0.25, 6.5, -0.1, 0.9], [0.05, 7.4, 0, 0.6]], trunk: [0.13, 4.2], cards: 210, size: 0.95, hue: [0x6d9270, 0xb8cf9f], bark: 0xd9d4c8 },
  pine: { blobs: [[0, 1.9, 0, 1.75], [0, 3, 0, 1.45], [0, 4.1, 0, 1.15], [0, 5.2, 0, 0.8], [0, 6.2, 0, 0.45]], trunk: [0.2, 2], cards: 260, size: 1, hue: [0x446a5a, 0x86a98c], flat: 0.55 },
  shrub: { blobs: [[0, 0.45, 0, 0.6], [0.5, 0.35, 0.2, 0.45], [-0.45, 0.35, -0.1, 0.45]], cards: 90, size: 0.55, hue: [0x5f8560, 0xa6c08c] },
};

export const smooth = (a, b, v) => {
  const t = Math.max(0, Math.min(1, (v - a) / (b - a)));
  return t * t * (3 - 2 * t);
};
const mix = (a, b, t) => a + (b - a) * t;

/// Smooth noise in 0..1 over the plane.
export function noise(x, z) {
  const xi = Math.floor(x), zi = Math.floor(z);
  const at = (i, j) => {
    const s = Math.sin(i * 127.1 + j * 311.7) * 43758.5453;
    return s - Math.floor(s);
  };
  const u = smooth(0, 1, x - xi), v = smooth(0, 1, z - zi);
  return mix(mix(at(xi, zi), at(xi + 1, zi), u), mix(at(xi, zi + 1), at(xi + 1, zi + 1), u), v);
}

function canvasTexture(THREE, size, draw) {
  const c = document.createElement("canvas");
  c.width = c.height = size;
  draw(c.getContext("2d"), size);
  const t = new THREE.CanvasTexture(c);
  t.colorSpace = THREE.SRGBColorSpace;
  t.anisotropy = 4;
  return t;
}

const SKY = ["#5f9fdc", "#9fc9ec"];
/// The land round Riverside: gentle rolls, and hills from 85 m on.
const rolling = (x, z, far, away, water) => (noise(x / 17 + 9, z / 17) - 0.45) * 1.7 * smooth(3, 22, away) + smooth(85, 270, far) * (10 + 46 * noise(x / 95 + 4, z / 95 + 2) + 8 * noise(x / 30, z / 30)) * smooth(8, 70, water);

/// Builds the landscape of `style` into `root` and returns `{tick(seconds), background, fog}`; the
/// tick moves the water. `style.footprint` is the building's outline, `style.terrace` the stone it
/// stands on. `style.landscape`: `haze`, `sky` (top and middle), `ground` (lush, meadow, dry, sand),
/// `land(x, z, far, away, water)` (height), `river` (course) or `ponds` (`[x, z, radius]`),
/// `plant({put, tree, scatter, banks, toWater, R, noise, smooth})`, `shapes` (more kinds of plant) and `extras({root, heightAt, R})`.
export function buildLandscape(root0, THREE, style) {
  const spec = style.landscape, HAZE = spec.haze ?? 0xe2ecf2, land0 = spec.land || rolling;
  const R = rng(23), root = new THREE.Group();
  root0.add(root);

  const course = spec.river ? new THREE.CatmullRomCurve3(spec.river.map(([x, z]) => new THREE.Vector3(x, 0, z)), false, "centripetal").getSpacedPoints(420) : [];
  const ponds = spec.ponds || [];
  const halfWidth = (i) => 4.6 + Math.sin(i * 0.11) * 0.7;
  /// Metres from the water's edge: negative in it.
  const toWater = (x, z) => {
    let best = 1e4;
    for (let i = 0; i < course.length; i++) best = Math.min(best, Math.hypot(course[i].x - x, course[i].z - z) - halfWidth(i));
    for (const [px, pz, r] of ponds) best = Math.min(best, Math.hypot(px - x, pz - z) - r);
    return best;
  };
  /// Metres outside the building's footprint.
  const toOffice = (x, z) => outside(style.footprint, x, z);
  const heightAt = (x, z, water = toWater(x, z)) => {
    const far = Math.hypot(x, z);
    return mix(-2.5, GROUND_Y + land0(x, z, far, toOffice(x, z), water), smooth(-2.6, 2.6 + Math.min(6, far / 40), water));
  };

  // ---------- where things grow ----------
  const matrix = new THREE.Matrix4(), turn = new THREE.Quaternion(), up = new THREE.Vector3(0, 1, 0), tint = new THREE.Color();
  const shapes = { ...LEAF_SHAPES, ...spec.shapes };
  const spots = { shrub: [], tuft: [], reed: [], flower: [], rock: [] };
  const put = (kind, x, z, s, water) => (spots[kind] ||= []).push({ x, z, s, tall: s * (0.9 + R() * 0.25), spin: R() * Math.PI * 2, y: heightAt(x, z, water) - 0.04 });
  /// Tries `n` random places within `reach`; `place(x, z, water, away)` decides what grows there.
  const scatter = (n, reach, place) => {
    for (let i = 0; i < n; i++) {
      const x = (R() * 2 - 1) * reach, z = (R() * 2 - 1) * reach;
      const away = toOffice(x, z);
      if (away > 1.8) place(x, z, toWater(x, z), away);
    }
  };
  const taken = [];
  /// A tree, unless one stands within `gap` metres; `pick()` gives its `[kind, size]`.
  const tree = (x, z, water, pick, gap = 3.4) => {
    if (taken.some((t) => Math.hypot(t.x - x, t.z - z) < gap)) return;
    taken.push({ x, z });
    const [kind, s] = pick();
    put(kind, x, z, s, water);
  };
  /// Calls `place(x, z, side)` along both banks of the river, every step within 85 m.
  const banks = (place) => {
    for (let i = 0; i < course.length; i++) {
      const p = course[i], n = course[Math.min(i + 1, course.length - 1)], b = course[Math.max(0, i - 1)];
      if (Math.hypot(p.x, p.z) > 85) continue;
      const len = Math.hypot(n.x - b.x, n.z - b.z), nx = -(n.z - b.z) / len, nz = (n.x - b.x) / len;
      for (const side of [-1, 1]) place((off) => [p.x + nx * side * (halfWidth(i) + off), p.z + nz * side * (halfWidth(i) + off)], i, side);
    }
  };
  spec.plant({ put, tree, scatter, banks, toWater, R, noise, smooth });

  // ---------- the ground ----------
  {
    const N = 230, spread = (i) => {
      const u = (i / N) * 2 - 1;
      return 62 * u + 318 * u ** 5;
    };
    const pos = [], col = [], uv = [], idx = [];
    const [lush, meadow, dry, sand] = (spec.ground || [0x86a67c, 0xa6bd97, 0xc2c9ab, 0xd2c29c]).map((c) => new THREE.Color(c)), bed = new THREE.Color(0x6d7a5e);
    const shade = [...taken.map((t) => ({ ...t, r: 2.6 })), ...spots.shrub.map((s) => ({ x: s.x, z: s.z, r: s.s * 0.9 }))];
    for (let j = 0; j <= N; j++) {
      for (let i = 0; i <= N; i++) {
        const x = spread(i), z = spread(j), water = toWater(x, z);
        pos.push(x, heightAt(x, z, water), z);
        uv.push(x / 5, z / 5);
        tint.copy(lush).lerp(meadow, smooth(0.25, 0.75, noise(x / 11, z / 11))).lerp(dry, smooth(0.55, 0.95, noise(x / 21 + 5, z / 21)) * 0.6);
        tint.lerp(sand, 1 - smooth(0.4, 1.9 + noise(x / 3, z / 3) * 1.4, water)).lerp(bed, 1 - smooth(-2.2, -0.2, water));
        let dark = 1;
        // The sun stands front left, so shade falls to the back right.
        if (Math.abs(x) < 86 && Math.abs(z) < 86) for (const s of shade) {
          const d = Math.hypot(x - s.x - s.r * 0.5, z - s.z + s.r * 0.7);
          if (d < s.r * 1.3) dark = Math.min(dark, mix(0.55, 1, smooth(s.r * 0.4, s.r * 1.3, d)));
        }
        tint.multiplyScalar(dark);
        col.push(tint.r, tint.g, tint.b);
        if (i < N && j < N) {
          const a = j * (N + 1) + i, c = a + N + 1;
          idx.push(a, c, a + 1, a + 1, c, c + 1);
        }
      }
    }
    const g = new THREE.BufferGeometry();
    g.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
    g.setAttribute("color", new THREE.Float32BufferAttribute(col, 3));
    g.setAttribute("uv", new THREE.Float32BufferAttribute(uv, 2));
    g.setIndex(idx);
    g.computeVertexNormals();
    const map = canvasTexture(THREE, 512, (x, w) => {
      x.fillStyle = "#e9e9e4";
      x.fillRect(0, 0, w, w);
      for (let i = 0; i < 9000; i++) {
        const a = R() * w, b = R() * w;
        x.strokeStyle = R() > 0.5 ? "rgba(255,255,240,.28)" : "rgba(70,90,50,.2)";
        x.beginPath();
        x.moveTo(a, b);
        x.lineTo(a + (R() - 0.5) * 5, b - 3 - R() * 6);
        x.stroke();
      }
    });
    map.wrapS = map.wrapT = THREE.RepeatWrapping;
    const ground = new THREE.Mesh(g, new THREE.MeshLambertMaterial({ map, vertexColors: true }));
    ground.receiveShadow = true;
    root.add(ground);
    // The stone the building stands on.
    const terrace = new THREE.Mesh(slab(THREE, style.terrace, -0.22, 0.5), new THREE.MeshLambertMaterial({ color: spec.stone ?? 0xd8d2c6 }));
    terrace.receiveShadow = true;
    root.add(terrace);
  }

  // ---------- the water: a ribbon along the river's course, `uv` = metres downstream and -1..1
  // across; a pond is a disc whose rim is an edge too ----------
  const time = { value: 0 };
  {
    const pos = [], uv = [], idx = [];
    for (const [px, pz, r] of ponds) {
      const base = pos.length / 3, rings = 10, spokes = 48;
      for (let i = 0; i <= rings; i++) {
        for (let j = 0; j <= spokes; j++) {
          const a = (j / spokes) * Math.PI * 2, d = ((r + 1.2) * i) / rings;
          pos.push(px + Math.cos(a) * d, WATER_Y, pz + Math.sin(a) * d);
          uv.push(Math.cos(a) * d + Math.sin(a) * d * 0.4, i / rings);
          if (i && j) idx.push(base + (i - 1) * (spokes + 1) + j - 1, base + (i - 1) * (spokes + 1) + j, base + i * (spokes + 1) + j - 1, base + (i - 1) * (spokes + 1) + j, base + i * (spokes + 1) + j, base + i * (spokes + 1) + j - 1);
        }
      }
    }
    let along = 0;
    course.forEach((p, i) => {
      const n = course[Math.min(i + 1, course.length - 1)], b = course[Math.max(0, i - 1)];
      const len = Math.hypot(n.x - b.x, n.z - b.z), w = halfWidth(i) + 1.6;
      if (i) along += Math.hypot(p.x - b.x, p.z - b.z);
      for (const s of [-1, 1]) {
        pos.push(p.x - ((n.z - b.z) / len) * w * s, WATER_Y, p.z + ((n.x - b.x) / len) * w * s);
        uv.push(along, s);
      }
      if (i) idx.push(i * 2 - 2, i * 2 - 1, i * 2, i * 2, i * 2 - 1, i * 2 + 1);
    });
    const g = new THREE.BufferGeometry();
    g.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
    g.setAttribute("uv", new THREE.Float32BufferAttribute(uv, 2));
    g.setIndex(idx);
    const water = new THREE.Mesh(g, new THREE.ShaderMaterial({
      transparent: true,
      depthWrite: false,
      side: THREE.DoubleSide,
      uniforms: { time, haze: { value: new THREE.Color().setHex(HAZE, THREE.LinearSRGBColorSpace) } },
      vertexShader: `varying vec2 vUv; varying vec3 vPos;
        void main() { vUv = uv; vPos = (modelMatrix * vec4(position, 1.)).xyz; gl_Position = projectionMatrix * viewMatrix * vec4(vPos, 1.); }`,
      fragmentShader: `uniform float time; uniform vec3 haze; varying vec2 vUv; varying vec3 vPos;
        float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
        float noise(vec2 p) {
          vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f);
          return mix(mix(hash(i), hash(i + vec2(1., 0.)), f.x), mix(hash(i + vec2(0., 1.)), hash(i + 1.), f.x), f.y);
        }
        float swell(vec2 p) { return noise(p * vec2(.55, 1.5) - vec2(time * .5, 0.)) + .5 * noise(p * vec2(1.5, 3.4) - vec2(time * .8, time * .12)); }
        void main() {
          ${ponds.length ? "vec2 p = vPos.xz * vec2(.8, .5);" : "vec2 p = vec2(vUv.x, vUv.y * 6.);"}
          float h = swell(p), e = .12, dist = length(cameraPosition - vPos);
          float calm = 1. / (1. + dist * .018);
          vec3 n = normalize(vec3((h - swell(p + vec2(e, 0.))) * 1.1 * calm, 1., (h - swell(p + vec2(0., e))) * 1.1 * calm));
          vec3 eye = normalize(cameraPosition - vPos), sun = normalize(vec3(-10., 22., 14.));
          float fresnel = .1 + .9 * pow(1. - max(dot(n, eye), 0.), 4.);
          float middle = 1. - smoothstep(.15, .95, abs(vUv.y));
          vec3 body = mix(vec3(.25, .42, .36), vec3(.05, .22, .28), middle);
          vec3 sky = mix(vec3(.72, .86, .94), vec3(.3, .55, .8), clamp(reflect(-eye, n).y, 0., 1.));
          vec3 color = mix(body, sky, clamp(fresnel + .06 + (h - .75) * .24, 0., 1.));
          color += vec3(1., .95, .82) * pow(max(dot(n, normalize(sun + eye)), 0.), 240.) * .7;
          gl_FragColor = vec4(color, mix(.62, .95, middle));
          #include <tonemapping_fragment>
          #include <colorspace_fragment>
          gl_FragColor.rgb = mix(gl_FragColor.rgb, haze, smoothstep(95., 400., dist));
        }`,
    }));
    root.add(water);
  }

  // ---------- plants ----------
  const leafMap = canvasTexture(THREE, 256, (x, w) => {
    for (let i = 0; i < 95; i++) {
      const a = R() * Math.PI * 2, d = Math.sqrt(R()) * w * 0.4, l = 60 + R() * 38;
      x.save();
      x.translate(w / 2 + Math.cos(a) * d, w / 2 + Math.sin(a) * d);
      x.rotate(R() * 7);
      x.fillStyle = `hsl(75,12%,${l}%)`;
      x.beginPath();
      x.ellipse(0, 0, 17, 8, 0, 0, 7);
      x.fill();
      x.restore();
    }
  });
  const bladeMap = canvasTexture(THREE, 128, (x, w) => {
    x.lineCap = "round";
    for (let i = 0; i < 26; i++) {
      const a = w * (0.25 + R() * 0.5), lean = (R() - 0.5) * w * 0.55, top = w * (0.04 + R() * 0.45);
      x.strokeStyle = `hsl(70,14%,${62 + R() * 34}%)`;
      x.lineWidth = 3 + R() * 2.5;
      x.beginPath();
      x.moveTo(a, w);
      x.quadraticCurveTo(a, w * 0.5, a + lean, top);
      x.stroke();
    }
  });
  const flowerMap = canvasTexture(THREE, 128, (x, w) => {
    for (let i = 0; i < 9; i++) {
      const a = w * (0.15 + R() * 0.7), top = w * (0.12 + R() * 0.5);
      x.strokeStyle = "#7d9a55";
      x.lineWidth = 3;
      x.beginPath();
      x.moveTo(w / 2 + (a - w / 2) * 0.4, w);
      x.lineTo(a, top);
      x.stroke();
      x.fillStyle = "#fff";
      x.beginPath();
      x.arc(a, top, 9, 0, 7);
      x.fill();
    }
  });
  /// Cut-out foliage lit by the crown's shape: a card's back is lit like its front.
  const foliage = (map, vertexColors) => {
    const m = new THREE.MeshLambertMaterial({ map, vertexColors, alphaTest: 0.35, side: THREE.DoubleSide });
    m.onBeforeCompile = (s) => {
      s.fragmentShader = s.fragmentShader
        .replace("#include <normal_fragment_begin>", "vec3 normal = normalize( vNormal ); vec3 nonPerturbedNormal = normal;")
        // Clear texels are black: undo their share of the blend, or every leaf gets a dark rim.
        .replace("#include <map_fragment>", "#include <map_fragment>\ndiffuseColor.rgb /= max( diffuseColor.a, 0.2 );");
    };
    return m;
  };
  const leafMat = foliage(leafMap, true), solidMat = new THREE.MeshLambertMaterial({ vertexColors: true });
  const plant = (geometry, material, list, colour) => {
    if (!list.length) return;
    const m = new THREE.InstancedMesh(geometry, material, list.length);
    list.forEach(({ x, y, z, s, tall, spin }, i) => {
      turn.setFromAxisAngle(up, spin);
      m.setMatrixAt(i, matrix.compose(new THREE.Vector3(x, y, z), turn, new THREE.Vector3(s, tall, s)));
      m.setColorAt(i, colour());
    });
    root.add(m);
  };
  const varied = () => tint.setRGB(0.88 + R() * 0.28, 0.9 + R() * 0.2, 0.82 + R() * 0.2);
  const paint = (g, colourAt) => {
    const p = g.attributes.position, out = new Float32Array(p.count * 3), v = new THREE.Vector3();
    for (let i = 0; i < p.count; i++) colourAt(v.fromBufferAttribute(p, i), i).toArray(out, i * 3);
    g.setAttribute("color", new THREE.BufferAttribute(out, 3));
    return g;
  };
  const move = (x, y, z, sx = 1, sy = sx, sz = sx) => new THREE.Matrix4().makeScale(sx, sy, sz).setPosition(x, y, z);

  /// A coarse ball shaded as a smooth one.
  const round = (r) => {
    const g = new THREE.IcosahedronGeometry(r, 0);
    g.setAttribute("normal", g.attributes.position.clone());
    g.normalizeNormals();
    return g;
  };
  /// A species: `solid` is its trunk and the dark inside of its crown, `leaves` the cards around.
  function species({ blobs, trunk, cards, size, hue, bark = 0x75604a, flat = 1 }) {
    const low = Math.min(...blobs.map((b) => b[1] - b[3])), high = Math.max(...blobs.map((b) => b[1] + b[3]));
    const deep = new THREE.Color(hue[0]), light = new THREE.Color(hue[1]), wood = new THREE.Color(bark), c = new THREE.Color();
    const stem = trunk ? [[new THREE.CylinderGeometry(trunk[0] * 0.6, trunk[0], trunk[1], 7), move(0, trunk[1] / 2, 0)]] : [];
    const stemVerts = trunk ? stem[0][0].attributes.position.count : 0;
    const core = (scale) => blobs.map(([x, y, z, r]) => [round(r * scale), move(x, y, z, 1, flat, 1)]);
    const body = (scale, lit) => paint(mergeParts(THREE, [...stem, ...core(scale)]), (p, i) => (i < stemVerts ? c.copy(wood) : c.copy(deep).lerp(light, lit * smooth(low, high, p.y))));
    const pos = [], nor = [], uv = [], col = [], idx = [];
    const weight = blobs.reduce((n, b) => n + b[3] ** 2, 0), out = new THREE.Vector3(), a = new THREE.Vector3(), b = new THREE.Vector3(), mid = new THREE.Vector3();
    for (const [bx, by, bz, r] of blobs) {
      for (let k = Math.round((cards * r * r) / weight); k > 0; k--) {
        out.set(R() - 0.5, R() - 0.5, R() - 0.5).normalize();
        mid.set(bx + out.x * r * 0.9, by + out.y * r * 0.9 * flat, bz + out.z * r * 0.9);
        a.set(R() - 0.5, R() - 0.5, R() - 0.5).cross(out).normalize();
        b.copy(out).cross(a).addScaledVector(out, (R() - 0.5) * 1.1).normalize();
        const half = (size * (0.75 + R() * 0.5)) / 2, base = pos.length / 3;
        c.copy(deep).lerp(light, 0.15 + 0.6 * smooth(low, high, mid.y) + R() * 0.25);
        for (const [u, v] of [[0, 0], [1, 0], [1, 1], [0, 1]]) {
          const p = mid.clone().addScaledVector(a, (u * 2 - 1) * half).addScaledVector(b, (v * 2 - 1) * half);
          pos.push(p.x, p.y, p.z);
          nor.push(out.x, out.y + 0.35, out.z);
          uv.push(u, v);
          col.push(c.r, c.g, c.b);
        }
        idx.push(base, base + 1, base + 2, base, base + 2, base + 3);
      }
    }
    const leaves = new THREE.BufferGeometry();
    for (const [name, data, n] of [["position", pos, 3], ["normal", nor, 3], ["uv", uv, 2], ["color", col, 3]]) leaves.setAttribute(name, new THREE.Float32BufferAttribute(data, n));
    leaves.setIndex(idx);
    return { solid: body(0.66, 0.3), far: body(1.2, 0.8), leaves };
  }
  for (const [kind, form] of Object.entries(shapes)) {
    const distant = { oak: "farOak", pine: "farPine" }[kind];
    if (!spots[kind] && !spots[distant]) continue;
    const { solid, far, leaves } = species(form);
    spots[kind] ||= [];
    plant(solid, solidMat, spots[kind], () => tint.set(0xffffff));
    plant(leaves, leafMat, spots[kind], varied);
    if (spots[distant]) plant(far, solidMat, spots[distant], varied);
    else far.dispose();
  }

  /// Two crossed cards standing on the ground, lit from above.
  const cross = () => {
    const g = mergeParts(THREE, [0, Math.PI / 2].map((a) => [new THREE.PlaneGeometry(1, 1), new THREE.Matrix4().makeRotationY(a).setPosition(0, 0.5, 0)]));
    const n = g.attributes.normal;
    for (let i = 0; i < n.count; i++) n.setXYZ(i, 0, 1, 0);
    return g;
  };
  const bladeMat = foliage(bladeMap, false), flowerMat = foliage(flowerMap, false);
  plant(cross(), bladeMat, spots.tuft.filter((_, i) => i % 3 === 0), () => tint.set(0xa9c096).multiplyScalar(0.85 + R() * 0.3));
  plant(cross(), bladeMat, spots.reed, () => tint.set(0x8fa868).multiplyScalar(0.75 + R() * 0.4));
  plant(cross(), flowerMat, spots.flower.filter((_, i) => i % 2 === 0), () => tint.set((spec.flowers || [0xffffff, 0xf6dd7c, 0xd9b8e8, 0xf3b9b0])[Math.floor(R() * 4)]));
  const stone = new THREE.IcosahedronGeometry(1, 1);
  stone.scale(1.2, 0.65, 0.9);
  plant(stone, new THREE.MeshLambertMaterial({ color: 0xb9b5ab, flatShading: true }), spots.rock, varied);

  spec.extras?.({ THREE, root, heightAt, R, GROUND_Y });

  // ---------- the sky ----------
  const sky = canvasTexture(THREE, 1024, (x, w) => {
    const g = x.createLinearGradient(0, 0, 0, w / 2), haze = "#" + HAZE.toString(16);
    const [top, middle] = spec.sky || SKY;
    g.addColorStop(0.3, top);
    g.addColorStop(0.78, middle);
    g.addColorStop(0.97, haze);
    x.fillStyle = haze;
    x.fillRect(0, 0, w, w);
    x.fillStyle = g;
    x.fillRect(0, 0, w, w / 2);
    for (let i = 0; i < 26; i++) {
      const cx = R() * w, cy = w * (0.3 + R() * 0.14), s = 9 + R() * 16;
      for (let k = 0; k < 22; k++) {
        const px = cx + (R() - 0.5) * s * 4, py = cy - R() * s * 0.4, r = s * (0.25 + R() * 0.4);
        for (const wrap of [-w, 0, w]) {
          const puff = x.createRadialGradient(px + wrap, py, 0, px + wrap, py, r);
          puff.addColorStop(0, "rgba(255,255,255,.3)");
          puff.addColorStop(1, "rgba(255,255,255,0)");
          x.fillStyle = puff;
          x.fillRect(px + wrap - r, py - r, r * 2, r * 2);
        }
      }
    }
  });
  root.add(new THREE.Mesh(new THREE.SphereGeometry(520, 32, 20), new THREE.MeshBasicMaterial({ map: sky, side: THREE.BackSide, fog: false, toneMapped: false, depthWrite: false })));

  return { tick: (seconds) => (time.value = seconds), background: new THREE.Color(HAZE), fog: new THREE.Fog(HAZE, 95, 400) };
}
