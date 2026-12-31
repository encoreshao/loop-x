// The plan of an office building: where people may stand, walk, sit and stop. Pure geometry, no
// drawing. A style (styles/*.js) lists the `pieces` of furniture it uses and where each stands;
// `PLANS` gives every kind of piece its obstacles and stops in its own frame, so the plan always
// matches what pieces.js draws there. `planOf(style)` puts it together. Metres; +z is towards the
// camera.

const HALF = Math.PI / 2;
export const line = (x0, z0, x1, z1, step, r, name) => {
  const n = Math.max(1, Math.round(Math.hypot(x1 - x0, z1 - z0) / step)), out = [];
  for (let i = 0; i <= n; i++) out.push([x0 + ((x1 - x0) * i) / n, z0 + ((z1 - z0) * i) / n, r, name]);
  return out;
};

/// Each kind of piece in its own frame (its front is +z; wall pieces have the wall at z = 0).
/// `obstacles`: circles `[x, z, radius, name]` a walk goes round. `stops`: `[x, z, faceX, faceZ,
/// pose, back, on]` per kind of errand (`back`: how far behind it the seat is; `on`: the name of
/// the obstacle it sits on, the only one that may be entered). Poses: `brew` (at the machine),
/// `sip` (a mug), `read` (a book in both hands), `think`, `draw` (marker on the whiteboard),
/// `phone` (hand to ear), `print` (looking at a page), `stand`, `sit`, `sitread` and `laptop`
/// (seated), `eat` (seated, eating).
export const PLANS = {
  counter: {
    obstacles: [...line(-6.8, 0.75, 2.6, 0.75, 1, 0.5), [3.7, 0.8, 0.6]],
    stops: { coffee: [[-5, 1.6, -5, 0, "brew"], [-3.6, 1.6, -3.6, 0, "sip"]], fridge: [[3.7, 1.9, 3.7, 0, "stand"]] },
  },
  highTable: {
    obstacles: [[-1, 0, 0.7], [0, 0, 0.7], [1, 0, 0.7]],
    stops: { lunch: [[-1, 0.9, -1, 0, "eat"], [0, 0.9, 0, 0, "eat"], [1, 0.9, 1, 0, "eat"], [-1, -0.9, -1, 0, "eat"], [1, -0.9, 1, 0, "eat"]] },
  },
  cooler: { obstacles: [[0, 0, 0.4]], stops: { water: [[0, 0.9, 0, 0, "sip"], [-0.9, 0.6, 0, 0, "sip"]] } },
  booth: { obstacles: [...line(-0.8, 0.4, -0.8, 2, 0.5, 0.2), ...line(0.8, 0.4, 0.8, 2, 0.5, 0.2)], stops: { phone: [[0, 1, 0, 0, "phone"]] } },
  studio: {
    obstacles: [[0, 4.6, 0.5], [-2.2, 2.6, 0.5], [2.2, 2.6, 0.5], [-1.5, 0.7, 0.5], [0, 0.7, 0.5], [1.5, 0.7, 0.5]],
    stops: { studio: [[0, 5.9, 0, 1, "think"], [-1.6, 5.5, 0, 2, "stand"]] },
  },
  editDesk: { obstacles: [[-0.7, 0, 0.6], [0.7, 0, 0.6]] },
  pod: { obstacles: [[-1.3, 0, 0.95], [0, 0, 0.95], [1.3, 0, 0.95]] },
  tv: { obstacles: line(-1.6, 0, 1.6, 0, 0.8, 0.35) },
  board: {},
  whiteboard: { stops: { whiteboard: [[0.7, 1.1, 0.7, 0, "draw"], [-0.8, 1.1, -0.8, 0, "draw"]] } },
  meetingTable: {
    obstacles: [[-1.5, 0, 0.9], [0, 0, 0.9], [1.5, 0, 0.9]],
    // Round the table for the stand-up.
    stops: { standup: [[0, 1.7, 0, 0, "stand"], [-1.7, 1.6, -0.5, 0, "stand"], [1.7, 1.6, 0.5, 0, "stand"], [0, -1.7, 0, 0, "stand"], [-1.7, -1.6, -0.5, 0, "stand"], [1.7, -1.6, 0.5, 0, "stand"]] },
  },
  /// Along the wall at x = 0, facing +x.
  lounge: {
    obstacles: [[0.9, -1, 0.6, "sofa"], [0.9, 0, 0.6, "sofa"], [0.9, 1, 0.6, "sofa"], [3, 0, 0.6], [4.8, 1.6, 0.6, "armchair"]],
    stops: { sofa: [[1.5, -0.6, 3, -0.6, "sit", 0.4], [1.5, 0.8, 3, 0.8, "sit", 0.4], [4.8, 1.6, 3, 0, "sit", 0, "armchair"]] },
  },
  /// Shelves along the wall at x = 0, facing -x.
  library: {
    obstacles: [...line(-0.6, -3, -0.6, 3, 1.5, 0.5), [-3.2, -0.7, 0.6, "chair1"], [-3.2, 2.1, 0.6, "chair2"]],
    stops: { read: [[-1.5, -2.3, 0, -2.3, "read"], [-1.5, 0.7, 0, 0.7, "read"], [-3.2, -0.7, -1, -0.7, "sitread", 0, "chair1"], [-3.2, 2.1, -1, 2.1, "sitread", 0, "chair2"]] },
  },
  printer: { obstacles: [[0, 0, 0.6]], stops: { print: [[0, 1.1, 0, -0.7, "print"]] } },
  // Laptop work at the big table, on its benches.
  collab: {
    obstacles: [[-1.4, 0, 1.25, "table"], [0, 0, 1.25, "table"], [1.4, 0, 1.25, "table"]],
    stops: { collab: [[-1.2, 0.95, -1.2, 0, "laptop", 0, "table"], [1.2, -0.95, 1.2, 0, "laptop", 0, "table"]] },
  },
  plant: { obstacles: [[0, 0, 0.5]] },
};

/// `(x, z)` of a frame at `[px, pz, turn]`, in the building's own coordinates.
export const toWorld = ([px, pz, turn = 0], x, z) => {
  const c = Math.cos(turn), s = Math.sin(turn);
  return [px + x * c + z * s, pz - x * s + z * c];
};

/// Whether `(x, z)` is in the polygon, its edge included.
export function inside(poly, x, z) {
  let odd = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [ax, az] = poly[j], [bx, bz] = poly[i], dx = bx - ax, dz = bz - az;
    const t = Math.max(0, Math.min(1, ((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz || 1)));
    if (Math.hypot(x - ax - dx * t, z - az - dz * t) < 1e-6) return true;
    if (az > z !== bz > z && x < ax + ((z - az) / dz) * dx) odd = !odd;
  }
  return odd;
}
/// Metres from `(x, z)` to the polygon, 0 inside it.
export function outside(poly, x, z) {
  if (inside(poly, x, z)) return 0;
  let best = Infinity;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [ax, az] = poly[j], [bx, bz] = poly[i], dx = bx - ax, dz = bz - az;
    const t = Math.max(0, Math.min(1, ((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz || 1)));
    best = Math.min(best, Math.hypot(x - ax - dx * t, z - az - dz * t));
  }
  return best;
}
/// Whether the walk from `a` to `b` crosses an edge of the polygon (touching one is fine).
function crosses(poly, a, b) {
  const side = (p, q, r) => (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
  return poly.some((q, i) => {
    const p = poly[(i || poly.length) - 1];
    return side(a, b, p) * side(a, b, q) < -1e-9 && side(p, q, a) * side(p, q, b) < -1e-9;
  });
}
export function boundsOf(poly) {
  const xs = poly.map((p) => p[0]), zs = poly.map((p) => p[1]);
  return { x0: Math.min(...xs), x1: Math.max(...xs), z0: Math.min(...zs), z1: Math.max(...zs) };
}

const CELL = 0.5, MARGIN = 0.25;

/// Builds the plan of `style`: `{outline, obstacles, stops, seats, desks, pairSpot, meet,
/// route}`.
/// `style.outline` is where people may stand; `style.pieces` are `{kind, at: [x, z, turn]}`;
/// `style.plans` adds kinds only it has; `style.obstacles` and `style.stops` add what no piece brings (walls, windows to look out of);
/// `style.desks` are `{at: [x, z, turn], who, pair}`: a person there faces the frame's -z, `who`
/// is the colleague's index (none: a hot desk), and `pair` the side (1 right, -1 left) where
/// someone stands to work with them.
export function planOf(style) {
  const plans = { ...PLANS, ...style.plans };
  const obstacles = [...(style.obstacles || [])], stops = {};
  const stop = (kind, s) => (stops[kind] ||= []).push(s);
  for (const [kind, list] of Object.entries(style.stops || {})) for (const s of list) stop(kind, s);
  style.pieces.forEach(({ kind, at }, i) => {
    const plan = plans[kind], own = (name) => name && `${kind}${i}.${name}`;
    for (const [x, z, r, name] of plan.obstacles || []) obstacles.push([...toWorld(at, x, z), r, own(name)]);
    for (const [what, list] of Object.entries(plan.stops || {})) {
      for (const [x, z, fx, fz, pose, back = 0, on] of list) stop(what, [...toWorld(at, x, z), ...toWorld(at, fx, fz), pose, back, own(on)]);
    }
  });
  const desks = style.desks.map((d) => {
    const [x, z, turn = 0] = d.at;
    return { ...d, x, z, turn, face: toWorld(d.at, 0, -1.45) };
  });
  const seats = [0, 1, 2, 3, 4].map((i) => desks.find((d) => d.who === i));

  // ---------- walking ----------
  const { outline } = style, box = boundsOf(outline);
  const COLS = Math.ceil((box.x1 - box.x0) / CELL) + 1, ROWS = Math.ceil((box.z1 - box.z0) / CELL) + 1;
  const centre = (c, r) => [box.x0 + c * CELL, box.z0 + r * CELL];
  const blocked = (x, z, margin, but) => !inside(outline, x, z) || obstacles.some((o) => Math.hypot(x - o[0], z - o[1]) < o[2] + margin && !but.has(o));
  const open = new Uint8Array(COLS * ROWS), NONE = new Set();
  for (let r = 0; r < ROWS; r++) for (let c = 0; c < COLS; c++) open[r * COLS + c] = blocked(...centre(c, r), MARGIN, NONE) ? 0 : 1;
  /// Whether the straight walk between two points keeps `margin` clear of everything but `but`.
  function clear(a, b, margin, but) {
    if (crosses(outline, a, b)) return false;
    const n = Math.max(1, Math.ceil(Math.hypot(b[0] - a[0], b[1] - a[1]) / 0.1));
    for (let i = 0; i <= n; i++) if (blocked(a[0] + ((b[0] - a[0]) * i) / n, a[1] + ((b[1] - a[1]) * i) / n, margin, but)) return false;
    return true;
  }
  /// The free cell nearest `p` that can be reached from it in a straight line, or null.
  function cellBy(p, but) {
    const c0 = Math.max(0, Math.min(COLS - 1, Math.round((p[0] - box.x0) / CELL))), r0 = Math.max(0, Math.min(ROWS - 1, Math.round((p[1] - box.z0) / CELL)));
    for (let d = 0; d < 8; d++) {
      const ring = [];
      for (let r = Math.max(0, r0 - d); r <= Math.min(ROWS - 1, r0 + d); r++) {
        for (let c = Math.max(0, c0 - d); c <= Math.min(COLS - 1, c0 + d); c++) {
          if (Math.max(Math.abs(c - c0), Math.abs(r - r0)) !== d || !open[r * COLS + c]) continue;
          const at = centre(c, r);
          ring.push([Math.hypot(at[0] - p[0], at[1] - p[1]), r * COLS + c, at]);
        }
      }
      for (const [, id, at] of ring.sort((a, b) => a[0] - b[0])) if (clear(p, at, 0, but)) return id;
    }
    return null;
  }
  /// The points to walk through from `from` to `to` (`[x, z]`), `to` last: a straight line when
  /// nothing is in the way, else the shortest route round the obstacles on a half-metre grid,
  /// pulled taut; null when there is no way. `on` names the obstacle `to` sits on. Whoever stands
  /// in an obstacle may always leave it.
  function route(from, to, on) {
    const leaving = new Set(obstacles.filter((o) => Math.hypot(from[0] - o[0], from[1] - o[1]) < o[2]));
    const arriving = new Set(on ? obstacles.filter((o) => o[3] === on) : []);
    if (clear(from, to, MARGIN, new Set([...leaving, ...arriving]))) return [to];
    const start = cellBy(from, leaving), goal = cellBy(to, arriving);
    if (start === null || goal === null) return null;
    const gc = goal % COLS, gr = Math.floor(goal / COLS);
    const far = (k) => Math.hypot((k % COLS) - gc, Math.floor(k / COLS) - gr);
    const cost = new Map([[start, 0]]), came = new Map(), done = new Set(), heap = [];
    const push = (e) => {
      heap.push(e);
      for (let i = heap.length - 1; i > 0;) {
        const up = (i - 1) >> 1;
        if (heap[up][0] <= heap[i][0]) break;
        [heap[up], heap[i]] = [heap[i], heap[up]];
        i = up;
      }
    };
    const pop = () => {
      const top = heap[0], last = heap.pop();
      if (heap.length) {
        heap[0] = last;
        for (let i = 0; ;) {
          const l = 2 * i + 1, r = l + 1;
          let m = i;
          if (l < heap.length && heap[l][0] < heap[m][0]) m = l;
          if (r < heap.length && heap[r][0] < heap[m][0]) m = r;
          if (m === i) break;
          [heap[m], heap[i]] = [heap[i], heap[m]];
          i = m;
        }
      }
      return top;
    };
    push([far(start), start]);
    while (heap.length && !done.has(goal)) {
      const [, k] = pop();
      if (done.has(k)) continue;
      done.add(k);
      const c = k % COLS, r = Math.floor(k / COLS);
      const free = (x, y) => x >= 0 && y >= 0 && x < COLS && y < ROWS && open[y * COLS + x];
      for (let dc = -1; dc <= 1; dc++) {
        for (let dr = -1; dr <= 1; dr++) {
          if ((!dc && !dr) || !free(c + dc, r + dr)) continue;
          // No cutting a corner between two blocked cells.
          if (dc && dr && (!free(c + dc, r) || !free(c, r + dr))) continue;
          const next = (r + dr) * COLS + c + dc, g = cost.get(k) + (dc && dr ? 1.4142 : 1);
          if (g < (cost.get(next) ?? Infinity)) {
            cost.set(next, g);
            came.set(next, k);
            push([g + far(next), next]);
          }
        }
      }
    }
    if (!done.has(goal)) return null;
    const cells = [];
    for (let k = goal; k !== undefined; k = came.get(k)) cells.push(centre(k % COLS, Math.floor(k / COLS)));
    cells.reverse();
    // Pull taut: from each point, jump to the furthest later point still in clear sight.
    const pts = [from, ...cells, to], out = [];
    for (let at = 0; at < pts.length - 1;) {
      let next = at + 1;
      for (let i = pts.length - 1; i > at + 1; i--) {
        if (clear(pts[at], pts[i], MARGIN, NONE)) {
          next = i;
          break;
        }
      }
      out.push(pts[next]);
      at = next;
    }
    return out;
  }
  /// Where someone stands to pair with the colleague at `seat`: beside the chair, a little back.
  function pairSpot(seat) {
    const [x, z] = toWorld(seat.at, (seat.pair || 1) * 0.95, 0.3);
    return { x, z, fx: seat.face[0], fz: seat.face[1] };
  }
  /// Where someone coming from `from` stands to talk with whoever is at `who`: a step away on the
  /// side they come from, or as near to it as there is room. `{at, way}`, or null.
  function meet(from, who) {
    const towards = Math.atan2(from[1] - who[1], from[0] - who[0]);
    for (const reach of [1.3, 1.7, 2.1]) {
      for (let i = 0; i < 16; i++) {
        const a = towards + (i % 2 ? 1 : -1) * Math.ceil(i / 2) * (Math.PI / 8), at = [who[0] + Math.cos(a) * reach, who[1] + Math.sin(a) * reach];
        if (blocked(...at, MARGIN, NONE)) continue;
        const way = route(from, at);
        if (way) return { at, way };
      }
    }
    return null;
  }
  return { outline, obstacles, stops, seats, desks, pairSpot, meet, route };
}

/// The desks round a `pod` at `at`: two on each side, facing each other. `who` says who sits
/// where, in the order back left, back right, front left, front right, as `[index, pair side]`.
export function podDesks(at, who = []) {
  return [[-1, -1.45, 2 * HALF], [1, -1.45, 2 * HALF], [-1, 1.45, 0], [1, 1.45, 0]].map(([x, z, turn], i) => {
    const d = { at: [...toWorld(at, x, z), (at[2] || 0) + turn] };
    return who[i] ? { ...d, who: who[i][0], pair: who[i][1] } : d;
  });
}
