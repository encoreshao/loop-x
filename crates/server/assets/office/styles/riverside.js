// Riverside, the default office: one open-plan room, cut away at the front like a doll's house.
// The glass meeting room sits back left, the kitchen along the back wall, the phone booth beside it
// and the video studio back right; the lounge is front left, the library corner and the printer
// front right, the big table in the middle at the front. Outside, a meadow with a river curving
// behind the building and down its right side.

const V = new URL(import.meta.url).search.replace(/&?try=\d+/, "");
const [{ line, podDesks }, { planks }] = await Promise.all([import("../floor.js" + V), import("../kit.js" + V)]);

const X = 20, Z = 12, H = 3.4, HALF = Math.PI / 2;
const MEETING = { x1: -9, z1: -4, door: [-11.2, -9.2] };
const POD_A = [-11, 2], POD_B = [-4, 2], EDIT = [10.5, -4.3];

/// Nothing tall stands between the opening view and the open front.
const inFront = (x, z) => z > Z - 2 && Math.abs(x) < 25 && z < 60;

export default {
  id: "riverside",
  height: H,
  footprint: [[-X, -Z], [X, -Z], [X, Z], [-X, Z]],
  terrace: [[-X - 1.3, -Z - 1.3], [X + 1.3, -Z - 1.3], [X + 1.3, Z + 1.3], [-X - 1.3, Z + 1.3]],
  outline: [[-19.6, -11.6], [19.6, -11.6], [19.6, 11.6], [-19.6, 11.6]],
  pieces: [
    { kind: "collab", at: [1.5, 8.6] },
    { kind: "meetingTable", at: [-14.5, -8] },
    { kind: "board", at: [-14.5, -Z] },
    { kind: "whiteboard", at: [-X, -8, HALF] },
    // The big screen, behind the desk pods and facing the open front.
    { kind: "tv", at: [-6.4, -3.3] },
    { kind: "counter", at: [0, -Z] },
    { kind: "highTable", at: [-1.5, -7.5] },
    { kind: "cooler", at: [5.2, -9] },
    { kind: "booth", at: [7.3, -Z] },
    { kind: "studio", at: [14, -Z] },
    { kind: "editDesk", at: EDIT },
    { kind: "pod", at: POD_A },
    { kind: "pod", at: POD_B },
    { kind: "lounge", at: [-X, 9] },
    { kind: "library", at: [X, 7.5] },
    { kind: "printer", at: [19.3, 0, -HALF] },
    ...[[-19.2, 5.6], [-8, 7.5], [8.5, 7.5], [19.2, -3], [-7.7, -11.2], [-19.2, -2.6], [15, 11.2], [-5.5, 11.2]].map((at, variant) => ({ kind: "plant", at, variant })),
  ],
  // Maya and Daniel side by side in the first pod, Sofia and Priya across the second (nobody sits
  // straight behind anyone in the opening view), Kenji at the studio's edit desk.
  desks: [...podDesks(POD_A, [[0, 1], [1, -1]]), ...podDesks(POD_B, [null, [4, 1], [2, 1]]), { at: [EDIT[0], EDIT[1] + 1.1], who: 3, pair: 1 }],
  // The meeting room's glass: the front (with the door) and the side.
  obstacles: [...line(-19.6, MEETING.z1, MEETING.door[0] - 0.4, MEETING.z1, 0.5, 0.2), ...line(MEETING.x1, -11.6, MEETING.x1, MEETING.z1, 0.5, 0.2)],
  stops: { phone: [[-18.8, 2, -20, 2, "phone"]], window: [[-18.8, 4, -20, 4, "sip"], [-1, -10.4, -1, -12, "sip"]] },

  /// The opening view looks down into the cut-away room with the whole floor in view: `dir` from
  /// `at`, `half` its width to fit, whose front edge is `near` metres nearer than `at`.
  opening: { at: [0, 0, -0.6], dir: [0, 0.66, 0.75], half: 21, near: 10 },
  /// Where the view's centre may go.
  pan: { x0: -18, x1: 18, z0: -12, z1: 10 },
  areas: {
    desks: { from: [-7.5, 9.5, 15], at: [-7.5, 0.8, 1.2] },
    meeting: { from: [-14.3, 7.5, 2.5], at: [-14.5, 1, -8] },
    kitchen: { from: [-1.2, 6, 1.5], at: [-1.2, 1, -9.4] },
    studio: { from: [12.6, 6.5, 3.5], at: [13, 1, -7.4] },
    lounge: { from: [-9.5, 6, 17], at: [-17, 0.6, 8.8] },
    library: { from: [8.5, 5.5, 13.5], at: [17.6, 1, 7.6] },
  },

  /// The test hooks' close views.
  corners: { left: { from: [-8, 12, 12], at: [-15, 0.5, -2] }, right: { from: [9, 11, 8], at: [7, 0.5, -7] }, in: { from: [-7.5, 9, 13.5], at: [-8.5, 1, 1.5] } },

  build({ kit, R, strings, H, zone, flat, rug, wall, pane, glassDoor, lamp, sign, painting, logo, wallClock, mats }, THREE) {
    const { M, box, plane } = kit, W = 2 * X, D = 2 * Z;
    zone((g) => {
      flat(box(W + 0.4, 0.3, D + 0.2, M(0xcfc8bc), 0, -0.155, 0, g, 0));
      const floor = plane(W + 0.4, D + 0.2, M(0xffffff, { map: planks(THREE, R, [W / 2.6, D / 2.6]), roughness: 0.45, envMapIntensity: 0.35 }), 0, 0, 0, 0, g);
      floor.rotation.x = -HALF;
      // A thin stone edge along the cut so the floor reads as a slab.
      flat(box(W + 0.4, 0.3, 0.06, M(0xbfb7a9), 0, -0.155, Z + 0.13, g, 0));
    });
    rug(16, 7.5, "#a9b6c2", 0x94a2af, -7.5, 2);
    rug(4.8, 4, "#d2bca0", 0xbba488, -16.6, 9.2);
    rug(10.6, 7.6, "#b3bbc4", 0x9ba5b0, -14.5, -8);
    rug(7, 5.6, "#bab5ad", 0xa29d95, 14, -8.8);
    rug(7.2, 3.6, "#d3c7b3", 0xbdae97, 1.5, 8.6);
    rug(4.4, 6.2, "#b2c1af", 0x9aab98, 16.9, 7.9);

    // The back wall with a band of windows over the kitchen and beside the meeting room's board;
    // the left wall's windows light the lounge.
    zone((g) => wall(g, W + 0.4, [[1.6, 3.4], [7.8, 9.2], [13.6, 22.6]]), [-X - 0.2, -Z]);
    zone((g) => wall(g, D, [[5, 11.5]]), [-X, Z, HALF]);
    zone((g) => wall(g, D, []), [X, -Z, -HALF]);

    // The meeting room's glass front, with its open door, and side.
    const [d0, d1] = MEETING.door;
    zone((g) => {
      pane(g, -X, MEETING.z1, d0 + X, 0, 4);
      pane(g, MEETING.x1, MEETING.z1, MEETING.z1 + Z, HALF, 4);
      box(d1 - d0, 0.06, 0.07, mats.frame, (d0 + d1) / 2, H - 0.03, MEETING.z1, g, 0.006);
      box(0.05, H, 0.07, mats.frame, d1, H / 2, MEETING.z1, g, 0.006);
      glassDoor(g, d0 + 0.05, MEETING.z1, d1 - d0 - 0.2, -HALF);
    });
    sign(strings.meeting_room, "#2b2f36", 1.4, (d0 + d1) / 2, H - 0.35, MEETING.z1 + 0.05);
    sign(strings.kitchen, "#5f6b5a", 1.3, -1.9, 3.2, -Z + 0.03);
    sign(strings.studio, "#b3261e", 1.3, 14, 3.22, -Z + 0.04);
    sign(strings.library, "#8a6a4a", 1.3, X - 0.03, 2.85, 7.5, -HALF);
    painting(0, -X + 0.03, 1.9, 9.2, 1.8, 1.2, HALF);
    painting(3, -X + 0.03, 1.9, -1.8, 1.4, 1.0, HALF);
    painting(1, X - 0.03, 1.9, -1.9, 1.4, 1.0, -HALF);
    painting(4, 4.9, 2.1, -Z + 0.03, 0.9, 1.1);
    logo(X - 0.03, 2.2, 2, -HALF);
    return wallClock(-7.6, 2.55, -Z + 0.03);
  },

  landscape: {
    river: [[-330, -150], [-190, -92], [-105, -58], [-55, -33], [-18, -26], [14, -29], [33, -23], [39, -6], [33, 11], [21, 25], [6, 38], [-6, 62], [-4, 110], [30, 200], [60, 330]],
    plant({ put, tree, scatter, banks, R, noise }) {
      scatter(1500, 82, (x, z, water, away) => {
        if (water < 2.2 || away < 4.5 || inFront(x, z) || noise(x / 13, z / 13 + 40) < 0.5) return;
        tree(x, z, water, () => [noise(x / 26 + 70, z / 26) > 0.62 ? "pine" : R() < 0.35 ? "birch" : "oak", 0.75 + R() * 0.5]);
      });
      scatter(900, 62, (x, z, water, away) => {
        if (water > 0.9 && noise(x / 7 + 20, z / 7) > 0.6) put("shrub", x, z, inFront(x, z) || away < 4 ? 0.55 + R() * 0.4 : 0.8 + R() * 0.9, water);
      });
      scatter(5200, 52, (x, z, water) => {
        if (water > 0.8 && noise(x / 5, z / 5 + 11) > 0.42) put("tuft", x, z, 0.35 + R() * 0.4, water);
        if (water > 1.2 && noise(x / 6 + 50, z / 6) > 0.7) put("flower", x + R(), z + R(), 0.3 + R() * 0.25, water);
      });
      banks((at, i, side) => {
        if (noise(i / 3, side * 9) > 0.58) for (let k = 0; k < 4; k++) put("reed", ...at(R() * 1.5 - 0.5).map((v) => v + (R() - 0.5) * 1.6), 0.5 + R() * 0.7);
        if (R() < 0.45) put("rock", ...at(R() * 1.4 - 0.5), 0.2 + R() * R() * 0.8);
      });
      scatter(2000, 270, (x, z, water) => {
        const far = Math.hypot(x, z);
        if (far > 84 && water > 5 && noise(x / 40, z / 40 + 8) > 0.42) put(noise(x / 60 + 30, z / 60) > 0.5 ? "farPine" : "farOak", x, z, 1 + R() * 0.8, water);
      });
    },
  },
};
