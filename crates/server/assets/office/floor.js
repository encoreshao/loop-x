// The office floor plan: one open-plan room, cut away at the front. `ROOM` is its shell, `FLOOR`
// where people may stand, `OBSTACLES` the circles `[x, z, radius]` a walk goes round, `SEATS`
// where the five colleagues work, `STOPS` the places they go between tasks (by kind), and
// `planPath` routes a walk round the obstacles. Metres; the back wall is at z = ROOM.z0, the open
// front at z = ROOM.z1, and the camera looks in from +z.

export const ROOM = { x0: -20, x1: 20, z0: -12, z1: 12, h: 3.4 };
export const FLOOR = { x0: -19.6, x1: 19.6, z0: -11.6, z1: 11.6 };

/// The zones the world draws and the plan walks round.
export const MEETING = { x0: -20, x1: -9, z0: -12, z1: -4, door: [-11.2, -9.2], table: [-14.5, -8] };
export const KITCHEN = { counter: [-6.8, 2.6], machine: -5, sink: -2, fridge: [3.7, -11.2], table: [-1.5, -7.5], cooler: [5.2, -9] };
export const BOOTH = { x: 7.3, z0: -12, z1: -10 };
export const STUDIO = { set: 14, camera: [14, -7.4], softboxes: [[11.8, -9.4], [16.2, -9.4]], desk: [10.5, -4.3] };
export const PODS = [{ x: -11, z: 2 }, { x: -4, z: 2 }];
export const LOUNGE = { sofaX: -19.1, z: 9, table: [-17, 9], armchair: [-15.2, 10.6] };
export const LIBRARY = { shelfX: 19.4, z0: 4, z1: 11, armchairs: [[16.8, 6.8], [16.8, 9.6]] };
export const PRINTER = [19.3, 0];
export const COLLAB = [1.5, 8.6];
/// The big screen on its stand, behind the desk pods and facing the open front.
export const TV = { x: -6.4, z: -3.3, w: 3.7, h: 2.07 };
export const PLANTS = [[-19.2, 5.6], [-8, 7.5], [8.5, 7.5], [19.2, -3], [-7.7, -11.2], [-19.2, -2.6], [15, 11.2], [-5.5, 11.2]];

/// The places the control bar flies to, in its order: where the camera stands and looks.
export const AREAS = [
  { key: "desks", from: [-7.5, 9.5, 15], at: [-7.5, 0.8, 1.2] },
  { key: "meeting", from: [-14.3, 7.5, 2.5], at: [-14.5, 1, -8] },
  { key: "kitchen", from: [-1.2, 6, 1.5], at: [-1.2, 1, -9.4] },
  { key: "studio", from: [12.6, 6.5, 3.5], at: [13, 1, -7.4] },
  { key: "lounge", from: [-9.5, 6, 17], at: [-17, 0.6, 8.8] },
  { key: "library", from: [8.5, 5.5, 13.5], at: [17.6, 1, 7.6] },
];

/// Seat `i` of the pod desks: x offset from the pod centre and which row (north faces +z).
const podSeat = (pod, dx, north) => {
  const z = north ? pod.z - 1.45 : pod.z + 1.45;
  return { x: pod.x + dx, z, face: [pod.x + dx, pod.z], north };
};
/// Every desk in the pods (the colleagues take some, the rest are hot desks).
export const DESKS = PODS.flatMap((p) => [podSeat(p, -1, true), podSeat(p, 1, true), podSeat(p, -1, false), podSeat(p, 1, false)]);
/// Where E1-E5 work: Maya and Daniel side by side in the first pod, Sofia and Priya across the
/// second (nobody sits straight behind anyone from the default camera), Kenji at the studio's
/// edit desk.
export const SEATS = [DESKS[0], DESKS[1], DESKS[6], { x: STUDIO.desk[0], z: STUDIO.desk[1] + 1.1, face: [STUDIO.desk[0], STUDIO.desk[1] - 1.7], studio: true }, DESKS[5]];
/// Where someone stands to pair with the colleague at seat `i`: beside the chair, a little back.
export function pairSpot(seat) {
  const side = seat.x < PODS[0].x || (seat.x > PODS[1].x - 0.5 && seat.x < PODS[1].x) ? -1 : 1;
  const back = seat.north ? -0.3 : 0.3;
  return { x: seat.x + side * 0.95, z: seat.z + back, fx: seat.face[0], fz: seat.face[1] };
}

const line = (x0, z0, x1, z1, step, r) => {
  const n = Math.max(1, Math.round(Math.hypot(x1 - x0, z1 - z0) / step)), out = [];
  for (let i = 0; i <= n; i++) out.push([x0 + ((x1 - x0) * i) / n, z0 + ((z1 - z0) * i) / n, r]);
  return out;
};
export const OBSTACLES = [
  // the meeting room's glass: the front (with the door) and the side, and its table
  ...line(-19.6, MEETING.z1, MEETING.door[0] - 0.4, MEETING.z1, 0.5, 0.2),
  ...line(MEETING.x1, -11.6, MEETING.x1, MEETING.z1, 0.5, 0.2),
  [-16, -8, 0.9], [-14.5, -8, 0.9], [-13, -8, 0.9],
  // the kitchen: counter, fridge, high table, water cooler; the phone booth's walls
  ...line(KITCHEN.counter[0], -11.25, KITCHEN.counter[1], -11.25, 1, 0.5),
  [...KITCHEN.fridge, 0.6], [-2.5, -7.5, 0.7], [-1.5, -7.5, 0.7], [-0.5, -7.5, 0.7], [...KITCHEN.cooler, 0.4],
  ...line(BOOTH.x - 0.8, -11.6, BOOTH.x - 0.8, BOOTH.z1, 0.5, 0.2), ...line(BOOTH.x + 0.8, -11.6, BOOTH.x + 0.8, BOOTH.z1, 0.5, 0.2),
  // the studio: camera, softboxes, backdrop roll, the edit desk
  [...STUDIO.camera, 0.5], ...STUDIO.softboxes.map(([x, z]) => [x, z, 0.5]), [12.5, -11.3, 0.5], [14, -11.3, 0.5], [15.5, -11.3, 0.5],
  [STUDIO.desk[0] - 0.7, STUDIO.desk[1], 0.6], [STUDIO.desk[0] + 0.7, STUDIO.desk[1], 0.6],
  // the big screen's stand
  ...line(TV.x - 1.6, TV.z, TV.x + 1.6, TV.z, 0.8, 0.35),
  // the two desk pods
  ...PODS.flatMap((p) => [[p.x - 1.3, p.z, 0.95], [p.x, p.z, 0.95], [p.x + 1.3, p.z, 0.95]]),
  // the lounge: sofa, coffee table, armchair
  [LOUNGE.sofaX, 8, 0.6], [LOUNGE.sofaX, 9, 0.6], [LOUNGE.sofaX, 10, 0.6], [...LOUNGE.table, 0.6], [...LOUNGE.armchair, 0.6],
  // the library: shelves and armchairs; the printer
  ...line(LIBRARY.shelfX, 4.5, LIBRARY.shelfX, 10.5, 1.5, 0.5), ...LIBRARY.armchairs.map(([x, z]) => [x, z, 0.6]),
  [...PRINTER, 0.6],
  // the collaboration table and its benches
  [COLLAB[0] - 1.4, COLLAB[1], 1.25], [COLLAB[0], COLLAB[1], 1.25], [COLLAB[0] + 1.4, COLLAB[1], 1.25],
  ...PLANTS.map(([x, z]) => [x, z, 0.5]),
];

/// `[x, z, faceX, faceZ, pose, back]` per kind of stop (`back`: how far behind it the seat is). Poses: `brew` (at the machine), `sip` (a mug),
/// `read` (a book in both hands), `think`, `draw` (marker on the whiteboard), `phone` (hand to
/// ear), `print` (looking at a page), `stand`, `sit`, `sitread` and `laptop` (seated), `eat` (seated,
/// eating).
export const STOPS = {
  coffee: [[-5, -10.4, -5, -12, "brew"], [-3.6, -10.4, -3.6, -12, "sip"]],
  water: [[5.2, -8.1, 5.2, -9, "sip"], [4.3, -8.4, 5.2, -9, "sip"]],
  fridge: [[3.7, -10.1, 3.7, -12, "stand"]],
  print: [[18.2, 0, 20, 0, "print"]],
  read: [[18.5, 5.2, 20, 5.2, "read"], [18.5, 8.2, 20, 8.2, "read"], [16.8, 6.8, 19, 6.8, "sitread"], [16.8, 9.6, 19, 9.6, "sitread"]],
  sofa: [[-18.5, 8.4, -17, 8.4, "sit", 0.4], [-18.5, 9.8, -17, 9.8, "sit", 0.4], [-15.2, 10.6, -17, 9, "sit"]],
  phone: [[BOOTH.x, -11, BOOTH.x, -12, "phone"], [-18.8, 2, -20, 2, "phone"]],
  whiteboard: [[-18.9, -8.7, -20, -8.7, "draw"], [-18.9, -7.2, -20, -7.2, "draw"]],
  studio: [[14, -6.1, 14, -11, "think"], [12.4, -6.5, 14, -10, "stand"]],
  window: [[-18.8, 4, -20, 4, "sip"], [-1, -10.4, -1, -12, "sip"]],
  // Laptop work at the collaboration table, on the benches.
  collab: [[0.3, 9.55, 0.3, 8.6, "laptop"], [2.7, 7.65, 2.7, 8.6, "laptop"]],
  lunch: [[-2.5, -6.6, -2.5, -7.5, "eat"], [-1.5, -6.6, -1.5, -7.5, "eat"], [-0.5, -6.6, -0.5, -7.5, "eat"], [-2.5, -8.4, -2.5, -7.5, "eat"], [-0.5, -8.4, -0.5, -7.5, "eat"]],
  // Round the meeting table for the stand-up.
  standup: [[-14.5, -6.3, -14.5, -8, "stand"], [-16.2, -6.4, -15, -8, "stand"], [-12.8, -6.4, -14, -8, "stand"], [-14.5, -9.7, -14.5, -8, "stand"], [-16.2, -9.6, -15, -8, "stand"], [-12.8, -9.6, -14, -8, "stand"]],
};

const CELL = 0.5, MARGIN = 0.25;
const COLS = Math.ceil((FLOOR.x1 - FLOOR.x0) / CELL) + 1, ROWS = Math.ceil((FLOOR.z1 - FLOOR.z0) / CELL) + 1;
const cellCentre = (c, r) => [FLOOR.x0 + c * CELL, FLOOR.z0 + r * CELL];
const blockedAt = (x, z, obstacles) => obstacles.some((o) => Math.hypot(x - o[0], z - o[1]) < o[2] + MARGIN);
/// Whether the straight walk between two points keeps clear of every obstacle.
function clear(a, b, obstacles) {
  const n = Math.max(1, Math.ceil(Math.hypot(b[0] - a[0], b[1] - a[1]) / 0.2));
  for (let i = 0; i <= n; i++) {
    const t = i / n;
    if (blockedAt(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, obstacles.filter((o) => Math.hypot(a[0] - o[0], a[1] - o[1]) >= o[2] || Math.hypot(b[0] - o[0], b[1] - o[1]) >= o[2]))) return false;
  }
  return true;
}

/// The points to walk through to get from `from` (`[x, z]`) to `to`, `to` last: a straight line
/// when nothing is in the way, else the shortest route round the obstacles on a half-metre grid,
/// pulled taut. Where either end stands inside an obstacle's margin the route starts or ends at
/// the nearest free cell.
export function planPath(from, to, obstacles) {
  if (clear(from, to, obstacles)) return [to];
  const id = (c, r) => r * COLS + c;
  const cellOf = (p) => [Math.max(0, Math.min(COLS - 1, Math.round((p[0] - FLOOR.x0) / CELL))), Math.max(0, Math.min(ROWS - 1, Math.round((p[1] - FLOOR.z0) / CELL)))];
  const free = (c, r) => !blockedAt(...cellCentre(c, r), obstacles);
  /// The free cell nearest `p`, searching outwards.
  const nearestFree = (p) => {
    const [c0, r0] = cellOf(p);
    for (let d = 0; d < Math.max(COLS, ROWS); d++) {
      let best = null;
      for (let r = r0 - d; r <= r0 + d; r++) {
        for (let c = c0 - d; c <= c0 + d; c++) {
          if (Math.max(Math.abs(c - c0), Math.abs(r - r0)) !== d || c < 0 || r < 0 || c >= COLS || r >= ROWS || !free(c, r)) continue;
          const [x, z] = cellCentre(c, r), dd = Math.hypot(x - p[0], z - p[1]);
          if (!best || dd < best.dd) best = { c, r, dd };
        }
      }
      if (best) return [best.c, best.r];
    }
    return [c0, r0];
  };
  const [sc, sr] = nearestFree(from), [gc, gr] = nearestFree(to);
  const h = (c, r) => Math.hypot(c - gc, r - gr);
  const g = new Map([[id(sc, sr), 0]]), came = new Map(), open = [[h(sc, sr), sc, sr]], done = new Set();
  const push = (e) => {
    open.push(e);
    for (let i = open.length - 1; i > 0;) {
      const up = (i - 1) >> 1;
      if (open[up][0] <= open[i][0]) break;
      [open[up], open[i]] = [open[i], open[up]];
      i = up;
    }
  };
  const pop = () => {
    const top = open[0], last = open.pop();
    if (open.length) {
      open[0] = last;
      for (let i = 0; ;) {
        const l = 2 * i + 1, r = l + 1;
        let m = i;
        if (l < open.length && open[l][0] < open[m][0]) m = l;
        if (r < open.length && open[r][0] < open[m][0]) m = r;
        if (m === i) break;
        [open[m], open[i]] = [open[i], open[m]];
        i = m;
      }
    }
    return top;
  };
  open.length = 0;
  push([h(sc, sr), sc, sr]);
  let found = false;
  while (open.length) {
    const [, c, r] = pop();
    const k = id(c, r);
    if (done.has(k)) continue;
    done.add(k);
    if (c === gc && r === gr) {
      found = true;
      break;
    }
    for (let dc = -1; dc <= 1; dc++) {
      for (let dr = -1; dr <= 1; dr++) {
        const nc = c + dc, nr = r + dr;
        if ((!dc && !dr) || nc < 0 || nr < 0 || nc >= COLS || nr >= ROWS || !free(nc, nr)) continue;
        // No cutting a corner between two blocked cells.
        if (dc && dr && (!free(c + dc, r) || !free(c, r + dr))) continue;
        const nk = id(nc, nr), cost = g.get(k) + (dc && dr ? 1.4142 : 1);
        if (cost < (g.has(nk) ? g.get(nk) : Infinity)) {
          g.set(nk, cost);
          came.set(nk, k);
          push([cost + h(nc, nr), nc, nr]);
        }
      }
    }
  }
  if (!found) return [to];
  const cells = [];
  for (let k = id(gc, gr); k !== undefined; k = came.get(k)) cells.push(cellCentre(k % COLS, Math.floor(k / COLS)));
  cells.reverse();
  // Pull taut: from each point, jump to the furthest later point still in clear sight.
  const pts = [from, ...cells, to], out = [];
  let at = 0;
  while (at < pts.length - 1) {
    let next = at + 1;
    for (let i = pts.length - 1; i > at + 1; i--) {
      if (clear(pts[at], pts[i], obstacles)) {
        next = i;
        break;
      }
    }
    out.push(pts[next]);
    at = next;
  }
  return out;
}

