// The modelling kit the office is built with: shared materials, soft-edged boxes, lofted shapes
// (rings of ellipses skinned into one smooth surface), bent tubes and drawn textures. `bake`
// merges everything still under a group into one mesh per material, so detail stays cheap to draw.

/// `[y, rx, rz, x, z]` rings (bottom to top) skinned into a closed smooth surface. `pow` above 2
/// squares the outline off.
export function loft(THREE, rings, seg = 20, pow = 2) {
  const rows = rings[0][0] <= rings[rings.length - 1][0] ? rings : [...rings].reverse();
  const pos = [], idx = [], e = 2 / pow;
  for (const [y, rx, rz, cx = 0, cz = 0] of rows) {
    for (let j = 0; j < seg; j++) {
      const a = (j / seg) * Math.PI * 2, c = Math.cos(a), s = Math.sin(a);
      pos.push(cx + Math.sign(c) * Math.abs(c) ** e * rx, y, cz + Math.sign(s) * Math.abs(s) ** e * rz);
    }
  }
  const last = rows.length - 1, bottom = pos.length / 3, top = bottom + 1;
  for (const r of [rows[0], rows[last]]) pos.push(r[3] || 0, r[0], r[4] || 0);
  for (let i = 0; i < last; i++) {
    for (let j = 0; j < seg; j++) {
      const n = (j + 1) % seg, a = i * seg + j, b = i * seg + n, c = a + seg, d = b + seg;
      idx.push(a, c, d, a, d, b);
    }
  }
  for (let j = 0; j < seg; j++) {
    const n = (j + 1) % seg;
    idx.push(bottom, j, n, top, last * seg + n, last * seg + j);
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
  g.setAttribute("uv", new THREE.Float32BufferAttribute(new Float32Array((pos.length / 3) * 2), 2));
  g.setIndex(idx);
  g.computeVertexNormals();
  return g;
}

/// A box whose edges are rounded by `r`.
export function softBox(THREE, w, h, d, r) {
  const seg = 3, half = 0.5 / seg;
  const g = new THREE.BoxGeometry(1, 1, 1, seg, seg, seg);
  const p = g.attributes.position, n = g.attributes.normal, v = new THREE.Vector3(), m = new THREE.Vector3();
  const R = Math.min(r, w / 2, h / 2, d / 2);
  for (let i = 0; i < p.count; i++) {
    v.fromBufferAttribute(p, i);
    m.set(v.x - Math.sign(v.x) * half, v.y - Math.sign(v.y) * half, v.z - Math.sign(v.z) * half).normalize();
    p.setXYZ(i, Math.sign(v.x) * (w / 2 - R) + m.x * R, Math.sign(v.y) * (h / 2 - R) + m.y * R, Math.sign(v.z) * (d / 2 - R) + m.z * R);
    n.setXYZ(i, m.x, m.y, m.z);
  }
  return g;
}

/// Merges `[geometry, matrix]` parts into one geometry.
export function mergeParts(THREE, parts) {
  let count = 0, faces = 0;
  for (const [g] of parts) {
    count += g.attributes.position.count;
    faces += g.index ? g.index.count : g.attributes.position.count;
  }
  const pos = new Float32Array(count * 3), nor = new Float32Array(count * 3), uv = new Float32Array(count * 2);
  const idx = new Uint32Array(faces), v = new THREE.Vector3(), nm = new THREE.Matrix3();
  let at = 0, f = 0;
  for (const [g, m] of parts) {
    const p = g.attributes.position, n = g.attributes.normal, t = g.attributes.uv;
    nm.getNormalMatrix(m);
    for (let i = 0; i < p.count; i++) {
      v.fromBufferAttribute(p, i).applyMatrix4(m).toArray(pos, (at + i) * 3);
      v.fromBufferAttribute(n, i).applyMatrix3(nm).normalize().toArray(nor, (at + i) * 3);
      if (t) {
        uv[(at + i) * 2] = t.getX(i);
        uv[(at + i) * 2 + 1] = t.getY(i);
      }
    }
    const c = g.index ? g.index.count : p.count;
    for (let i = 0; i < c; i++) idx[f++] = at + (g.index ? g.index.getX(i) : i);
    at += p.count;
  }
  const out = new THREE.BufferGeometry();
  out.setAttribute("position", new THREE.BufferAttribute(pos, 3));
  out.setAttribute("normal", new THREE.BufferAttribute(nor, 3));
  out.setAttribute("uv", new THREE.BufferAttribute(uv, 2));
  out.setIndex(new THREE.BufferAttribute(idx, 1));
  return out;
}

/// Merges the meshes under `group` (except the subtrees in `keep`) into one per material.
export function bake(THREE, group, keep = []) {
  const skip = new Set(keep), sets = new Map(), old = [];
  group.updateWorldMatrix(true, true);
  const inv = group.matrixWorld.clone().invert();
  const walk = (o) => {
    for (const c of o.children) {
      if (skip.has(c)) continue;
      if (c.isMesh) {
        const key = `${c.material.uuid}|${c.castShadow}|${c.renderOrder}`;
        if (!sets.has(key)) sets.set(key, { like: c, parts: [] });
        sets.get(key).parts.push([c.geometry, inv.clone().multiply(c.matrixWorld)]);
        old.push(c);
      }
      walk(c);
    }
  };
  walk(group);
  for (const { like, parts } of sets.values()) {
    const m = new THREE.Mesh(mergeParts(THREE, parts), like.material);
    m.castShadow = like.castShadow;
    m.receiveShadow = like.receiveShadow;
    m.renderOrder = like.renderOrder;
    group.add(m);
  }
  for (const m of old) {
    m.geometry.dispose();
    m.removeFromParent();
  }
  return group;
}

/// A flat plate: the polygon `poly` (`[x, z]` points) from height `y` down by `thick`. Its texture
/// coordinates are metres.
export function slab(THREE, poly, y, thick) {
  const g = new THREE.ExtrudeGeometry(new THREE.Shape(poly.map(([x, z]) => new THREE.Vector2(x, -z))), { depth: thick, bevelEnabled: false });
  g.rotateX(-Math.PI / 2);
  g.translate(0, y - thick, 0);
  return g;
}

/// Builders that add to `root` unless given a parent: `M` (one material per look), `box`, `cyl`,
/// `ball`, `shape` (a loft), `tube` (through points), `plane` and `group`.
export function createKit(THREE, root) {
  const mats = new Map();
  const M = (color, o = {}) => {
    const make = () => new THREE.MeshStandardMaterial({ color, roughness: 0.7, metalness: 0.02, envMapIntensity: 0.45, ...o });
    if (o.map) return make();
    const key = color + JSON.stringify(o);
    if (!mats.has(key)) mats.set(key, make());
    return mats.get(key);
  };
  function add(geo, mat, x = 0, y = 0, z = 0, parent = root) {
    const m = new THREE.Mesh(geo, mat);
    m.position.set(x, y, z);
    m.castShadow = true;
    m.receiveShadow = true;
    parent.add(m);
    return m;
  }
  return {
    M,
    add,
    /// `r` is the edge radius; one too small to see gives a plain box.
    box: (w, h, d, mat, x, y, z, parent, r = 0.012) => add(r > 0.006 ? softBox(THREE, w, h, d, r) : new THREE.BoxGeometry(w, h, d), mat, x, y, z, parent),
    cyl: (r1, r2, h, mat, x, y, z, parent, seg = Math.max(r1, r2) < 0.025 ? 10 : 26) => add(new THREE.CylinderGeometry(r1, r2, h, seg), mat, x, y, z, parent),
    ball: (r, mat, x, y, z, parent) => add(new THREE.SphereGeometry(r, ...(r < 0.03 ? [10, 7] : [16, 12])), mat, x, y, z, parent),
    shape: (rings, mat, x, y, z, parent, seg = 24, pow = 2) => add(loft(THREE, rings, seg, pow), mat, x, y, z, parent),
    tube(points, r, mat, parent) {
      const curve = new THREE.CatmullRomCurve3(points.map((p) => new THREE.Vector3(...p)));
      return add(new THREE.TubeGeometry(curve, points.length * 4, r, 6), mat, 0, 0, 0, parent);
    },
    plane(w, h, mat, x, y, z, ry = 0, parent = root) {
      const m = add(new THREE.PlaneGeometry(w, h), mat, x, y, z, parent);
      m.rotation.y = ry;
      m.castShadow = false;
      return m;
    },
    group(x = 0, y = 0, z = 0, ry = 0, parent = root) {
      const g = new THREE.Group();
      g.position.set(x, y, z);
      g.rotation.y = ry;
      parent.add(g);
      return g;
    },
  };
}

/// A texture painted by `draw(context, w, h)`; `repeat` tiles it.
export function drawn(THREE, w, h, draw, repeat) {
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  draw(c.getContext("2d"), w, h);
  const t = new THREE.CanvasTexture(c);
  t.colorSpace = THREE.SRGBColorSpace;
  t.anisotropy = 8;
  if (repeat) {
    t.wrapS = t.wrapT = THREE.RepeatWrapping;
    t.repeat.set(...repeat);
  }
  return t;
}

function grain(x, x0, y0, w, h, R, lines, strength = 1) {
  x.save();
  x.beginPath();
  x.rect(x0, y0, w, h);
  x.clip();
  for (let i = 0; i < lines; i++) {
    const y = y0 + R() * h, bend = (R() - 0.5) * 8;
    x.strokeStyle = `rgba(${R() > 0.5 ? "70,38,14" : "255,226,184"},${(0.05 + R() * 0.1) * strength})`;
    x.lineWidth = 0.6 + R() * 1.6;
    x.beginPath();
    x.moveTo(x0, y);
    x.bezierCurveTo(x0 + w * 0.3, y + bend, x0 + w * 0.7, y - bend, x0 + w, y);
    x.stroke();
  }
  x.restore();
}

/// Pale oak boards laid in staggered rows.
export const planks = (THREE, R, repeat) =>
  drawn(THREE, 1024, 1024, (x, w) => {
    const rows = 8, rh = w / rows;
    for (let r = 0; r < rows; r++) {
      const cut = R() * w;
      for (const [a, len] of [[cut - w, w * 0.55], [cut - w * 0.45, w * 0.45], [cut, w * 0.55], [cut + w * 0.55, w * 0.45]]) {
        x.fillStyle = `hsl(${33 + R() * 4},${20 + R() * 6}%,${72 + R() * 4}%)`;
        x.fillRect(a, r * rh, len, rh);
        grain(x, a, r * rh, len, rh, R, 16, 0.45);
        x.fillStyle = "rgba(90,70,48,.2)";
        x.fillRect(a, r * rh, 2, rh);
      }
      x.fillStyle = "rgba(90,70,48,.2)";
      x.fillRect(0, r * rh, w, 2);
    }
  }, repeat);

/// One piece of wood in `hsl` (`[h, s, l]`), for table tops and shelves.
export const timber = (THREE, R, [h, s, l]) =>
  drawn(THREE, 512, 256, (x, w, hh) => {
    x.fillStyle = `hsl(${h},${s}%,${l}%)`;
    x.fillRect(0, 0, w, hh);
    grain(x, 0, 0, w, hh, R, 70);
  });

/// Terrazzo or polished concrete: chips of the `chips` colours in a `base` ground. `size` is a
/// chip's largest radius in pixels of 1024.
export const terrazzo = (THREE, R, base, chips, size, count, repeat) =>
  drawn(THREE, 1024, 1024, (x, w) => {
    x.fillStyle = base;
    x.fillRect(0, 0, w, w);
    for (let i = 0; i < count; i++) {
      const r = size * (0.25 + R() * 0.75), cx = R() * w, cy = R() * w, a = R() * 7;
      x.fillStyle = chips[Math.floor(R() * chips.length)];
      for (const dx of [-w, 0, w]) for (const dy of [-w, 0, w]) {
        if (cx + dx < -size || cx + dx > w + size || cy + dy < -size || cy + dy > w + size) continue;
        x.beginPath();
        for (let k = 0; k < 5; k++) x.lineTo(cx + dx + Math.cos(a + k * 1.26) * r * (k % 2 ? 0.7 : 1), cy + dy + Math.sin(a + k * 1.26) * r);
        x.fill();
      }
    }
  }, repeat);

/// Woven carpet: a fine speckle over `color`.
export const carpet = (THREE, R, color, repeat) =>
  drawn(THREE, 256, 256, (x, w, h) => {
    x.fillStyle = color;
    x.fillRect(0, 0, w, h);
    for (let i = 0; i < 9000; i++) {
      x.fillStyle = R() > 0.5 ? "rgba(255,255,255,.07)" : "rgba(0,0,0,.1)";
      x.fillRect(R() * w, R() * h, 2, 2);
    }
  }, repeat);
