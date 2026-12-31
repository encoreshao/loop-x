// What every office building shares: the light, and putting a style's furniture in its place. The
// building itself comes from the style (styles/*.js), the furniture from pieces.js.

const V = new URL(import.meta.url).search;
const { createPieces, SCREEN } = await import("./pieces.js" + V);

export function rng(seed) {
  return () => {
    seed |= 0;
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/// Stops recomputing the matrices of everything under `root` (the root too, unless it is a
/// scene) except the subtrees in `movers`: for objects that never move after being built.
export function freezeStatic(root, movers = []) {
  const skip = new Set(movers);
  root.updateMatrixWorld(true);
  const walk = (o) => {
    for (const c of o.children) {
      if (skip.has(c)) continue;
      if (!c.isLight) c.matrixAutoUpdate = false;
      walk(c);
    }
  };
  if (!root.isScene) root.matrixAutoUpdate = false;
  walk(root);
}

/// Steady office light: a soft sky/floor fill, one key light that casts the shadows, a warm fill
/// from the front so faces read. Returns the bright room metal and glass reflect
/// (a render target, to be disposed as a whole). `opts`: `sky`,
/// `ground`, `key`, `fill` as `[colour, strength]`, and `shadow`, the area the key light covers.
export function buildLights(root, THREE, renderer, { sky = [0xf6f8ff, 1.35], ground = 0xd9c8b0, key: sun = [0xfff1de, 2.1], fill: front = [0xffe8cc, 0.6], shadow = {} } = {}) {
  root.add(new THREE.HemisphereLight(sky[0], ground, sky[1]));
  const key = new THREE.DirectionalLight(...sun);
  key.position.set(-10, 22, 14);
  key.target.position.set(0, 0, 0);
  root.add(key.target);
  key.castShadow = true;
  key.shadow.mapSize.set(4096, 4096);
  key.shadow.bias = -0.0002;
  key.shadow.normalBias = 0.02;
  Object.assign(key.shadow.camera, { left: -26, right: 26, top: 18, bottom: -18, near: 1, far: 70, ...shadow });
  root.add(key);
  const fill = new THREE.DirectionalLight(...front);
  fill.position.set(12, 8, 20);
  root.add(fill);

  const room = new THREE.Scene();
  const glow = (color, w, h, x, y, z) => {
    const m = new THREE.Mesh(new THREE.BoxGeometry(w, h, 0.1), new THREE.MeshBasicMaterial({ color: new THREE.Color(color).multiplyScalar(4) }));
    m.position.set(x, y, z);
    m.lookAt(0, 0, 0);
    room.add(m);
  };
  room.add(new THREE.Mesh(new THREE.BoxGeometry(12, 8, 12), new THREE.MeshBasicMaterial({ color: 0x8a8d92, side: THREE.BackSide })));
  glow(0xffffff, 5, 2, 0, 3.6, 0.1);
  glow(0xcfe4ff, 4, 3, -5.5, 1, 0);
  glow(0xfff0d8, 4, 2, 3, 1.5, 5.5);
  const pmrem = new THREE.PMREMGenerator(renderer);
  const reflections = pmrem.fromScene(room, 0.04);
  pmrem.dispose();
  room.traverse((o) => o.isMesh && (o.geometry.dispose(), o.material.dispose()));
  return reflections;
}

/// Builds `style`'s building into `root`: its shell, then every piece of furniture. `opts` holds
/// the translated sign texts (`strings`) and the materials of the meeting room's screen (`board`)
/// and the big one (`tv`). Returns `{hands, board, tv, setTime(hour)}`: the clock's hands (which
/// move) and the two screens' meshes.
export function buildWorld(root, THREE, style, { strings = {}, board, tv, seed = 7 }) {
  const p = createPieces(THREE, root, { R: rng(seed), strings, look: style.look, height: style.height });
  const { hands, setTime } = style.build(p, THREE);
  for (const piece of style.pieces) p.place(piece);
  const screen = (kind, w, h, material, y, z) => {
    const [x, at, turn = 0] = style.pieces.find((s) => s.kind === kind).at;
    return p.kit.plane(w, h, material, 0, y, z, 0, p.kit.group(x, 0, at, turn));
  };
  return { hands, setTime, board: screen("board", 3.4, 1.9, board, 2.08, 0.075), tv: screen("tv", SCREEN.w, SCREEN.h, tv, 1.05 + SCREEN.h / 2, 0.028) };
}
