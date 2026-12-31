// The office's five colleagues (persona.js): Maya, Daniel, Sofia and Kenji (at the studio's edit
// desk) share the loops (sorted by name, dealt out in turn) and Priya answers the chat.
// While one of their loops runs they type at their screen, while one waits for you they raise a
// hand, while one failed they hold their head; their monitor shows that loop, and the meeting
// room's board all of them (screens.js).
//
// Any of the five can be a Bot (`setBots`): its routines are theirs alone, whatever else they have,
// and while it writes a reply they work at their desk with "Replying" on the screen.
//
// Between tasks they do what people in an office do, each on their own clock and to their own
// taste (`likes`): make a coffee, fill a glass at the water cooler, raid the fridge, print and
// fetch a page, read in the library, take a call in the phone booth, sketch on the whiteboard,
// sit on the lounge sofa, work on a laptop at the big table, watch a shoot in the studio, look
// out of the window. From 12:00 to
// 13:30 (the viewer's clock) they have lunch at the kitchen table. Now and then the free ones
// hold a stand-up round the meeting table, each saying where their loops are. When an engineer's
// loop reaches review (reviewing, security scan, verifying) a free engineer walks over and pairs
// with them until it moves on. Two free people close to each other chat (a speech bubble). Work
// calls anyone back to their desk at once.
//
// Name tags, glyph bubbles, speech and the stage pill are canvas sprites, so a loop name is
// always text, never markup.

const V = new URL(import.meta.url).search;
const [{ rng, freezeStatic }, { buildLayout, furnish, MONITOR, TUCK }, { buildPerson }, { PERSONAS }, { drawBoard, drawIdle, drawMine, drawTask, drawWork }] = await Promise.all([
  import("./world.js" + V),
  import("./layout.js" + V),
  import("./people.js" + V),
  import("./persona.js" + V),
  import("./screens.js" + V),
]);

export const NAMES = PERSONAS.map((p) => p.id);
// The first LOOP_STAFF share the loops that name no `employee`; the first ENGINEERS sit at the desk
// pods and pair on reviews.
const LOOP_STAFF = 4, ENGINEERS = 3, STUDIO = 3, CHAT = 4;

const COLORS = { working: 0x3ddc84, waiting: 0xffb020, idle: 0x7d8590, failed: 0xff5252 };
/// The same colours, dark enough for words on a light screen or tag.
const INKS = { working: "#17803d", waiting: "#9a5b00", idle: "#66738a", failed: "#c62f34" };
const css = (state) => "#" + COLORS[state].toString(16).padStart(6, "0");
/// How far an elbow bends with its hand raised `t` (0 hanging, 1.57 straight ahead).
const bend = (t) => (t < 0.2 ? 0.25 : t < 1.1 ? 0.25 + ((t - 0.2) / 0.9) * 1.05 : Math.min(1.9, 1.3 + (t - 1.1) * 0.67));
const GLYPHS = { working: "⌨️", waiting: "✋", failed: "⚠️" };
const ERRAND_GLYPH = { coffee: "☕", water: "💧", fridge: "🍎", print: "📄", read: "📖", sofa: "📱", phone: "📞", whiteboard: "🖊️", studio: "🎬", window: "☀️", collab: "💻", lunch: "🥗", standup: "🗣️", pair: "👀" };
/// A requested run (Run now) is shown as work this long while the loop's own state catches up.
const PENDING_RUN_S = 25;
/// A colleague who finished a chat answer keeps typing this long, so a quick one is still seen.
/// After Reset: how long everyone stays at their desk before their own routines go on.
const SETTLE_S = 45;
const MIN_DESK_S = 3.5;
/// A chat takes this long to start talking, how long one exchange lasts and how long each speaks.
const FIRST_TALK_S = 6, TALK_S = 9, TURN_S = 3;
/// The glyph bubble's height, beside a standing head.
const BUBBLE_Y = 1.9;
/// How fast arms, legs and head ease into the next pose (per second).
const POSE_EASE = 9;
/// The name tag's size: narrower than the two metres between neighbouring desks.
const LABEL = [1.95, 0.762], PILL = [2.5, 0.486];
const WALK_SPEED = 2.4, WALK_RANGE = [1.5, 2.9], HURRY_SPEED = 3.6;
/// How long each errand lasts, the gap before a colleague's first and later errands.
const STAY_S = {
  coffee: [10, 18], water: [8, 14], fridge: [5, 9], print: [6, 10], read: [18, 30], sofa: [15, 28], phone: [14, 26],
  whiteboard: [14, 24], studio: [10, 18], window: [8, 14], collab: [20, 35], lunch: [45, 75],
};
const FIRST_ERRAND_S = [8, 22], ERRAND_GAP_S = [16, 40];
/// Errands anyone may pick between tasks, before the persona's own likes are added.
const EVERYDAY = { coffee: 1, water: 1, fridge: 0.4, print: 0.6, read: 0.6, sofa: 0.6, phone: 0.5, window: 0.6, collab: 0.6 };
const LUNCH = [12, 13.5];
/// The stand-up: the first after this long, then every so often; turns and how long gathering may take.
const FIRST_STANDUP_S = [70, 110], STANDUP_GAP_S = [300, 480], STANDUP_TURN_S = 3.6, GATHER_S = 30;
/// The stages where an engineer gets someone to pair with.
const PAIR_STAGES = new Set(["reviewing", "security_scan", "verifying"]);
/// Errands during which someone can chat with whoever is near.
const SOCIAL = new Set(["coffee", "water", "fridge", "window", "lunch", "sofa", "studio", "collab"]);
/// Poses that sit down at the stop, and how much higher than a desk chair the seat is.
const SEATED = { sit: 0, sitread: 0, laptop: 0.03, eat: 0.28 };
/// How far the hips drop from standing to a desk chair.
const SIT_DROP = 0.44;
const TALK_LINES = ["talk_line_1", "talk_line_2", "talk_line_3", "talk_line_4"];
const HUMAN_TOPICS = ["human_1", "human_2", "human_3", "human_4", "human_5", "human_6", "human_7", "human_8"];
const GENERIC_TOPICS = ["topic_1", "topic_2", "topic_3", "topic_4", "topic_5"];

const lerp = (a, b, t) => a + (b - a) * t;
function angDiff(a, b) {
  let d = b - a;
  while (d > Math.PI) d -= 2 * Math.PI;
  while (d < -Math.PI) d += 2 * Math.PI;
  return d;
}
/// A stable phase in [0, 10) from the name, so poses do not depend on load time.
function phaseOf(name) {
  let h = 0;
  for (const ch of name) h = (Math.imul(h, 31) + ch.codePointAt(0)) | 0;
  return ((h >>> 0) % 1000) / 100;
}
const stopOf = ([x, z, fx, fz, pose, back = 0, on], kind) => ({ x, z, fx, fz, pose, back, on, kind });
const text = (v) => (typeof v === "string" ? v : "");

/// `ctx`: {THREE, scene (what to build into), style and plan (floor.js `planOf`), strings (`#office-i18n`), board and tv (the meeting room's display and the big screen),
/// reducedMotion, ambient}. Under reduced motion
/// nobody leaves their desk or talks, and poses hold still. `ambient: false` (a test hook) keeps
/// the colleagues from starting errands, stand-ups and chats of their own.
export function createAgents(ctx) {
  const { THREE, scene } = ctx;
  const strings = ctx.strings || {};
  const still = !!ctx.reducedMotion;
  const ambient = ctx.ambient !== false;
  const R = rng(5);
  const { stops: STOPS, pairSpot, meet, route } = ctx.plan, clothes = ctx.style.clothes || {};
  const layout = buildLayout(ctx.plan);
  const furniture = furnish(scene, THREE, layout, ctx.style.look);
  freezeStatic(furniture);
  const people = [];
  let clock = 0, loops = [], work = [], chatter = null, talk = null, nextTalk = FIRST_TALK_S, hour = 10, standup = null;
  // How much larger the tags are drawn for a camera that is far away.
  let far = 1;
  const between = ([lo, hi]) => lo + R() * (hi - lo);
  let nextStandup = between(FIRST_STANDUP_S);

  // ---------- sprites ----------
  function sprite(w, h, cw, ch) {
    const c = document.createElement("canvas");
    c.width = cw;
    c.height = ch;
    const tex = new THREE.CanvasTexture(c);
    tex.colorSpace = THREE.SRGBColorSpace;
    // Depth-tested so tags and bubbles never show through walls or furniture.
    const s = new THREE.Sprite(new THREE.SpriteMaterial({ map: tex, transparent: true, depthWrite: false, depthTest: true, toneMapped: false }));
    s.scale.set(w, h, 1);
    s.renderOrder = 10;
    s.userData = { c, tex, w, h };
    return s;
  }
  /// The name tag grows a little (and turns fully opaque) while hovered or selected.
  function scaleLabel(a) {
    const k = far * (a.hi ? 1.18 : 1), p = far * PILL[1];
    a.label.scale.set(LABEL[0] * k, LABEL[1] * k, 1);
    a.label.position.y = 2.24 + (LABEL[1] * k) / 2;
    a.pill.scale.set(PILL[0] * far, p, 1);
    a.pill.position.y = 2.3 + LABEL[1] * k + p / 2;
  }
  const t = (key, vars = {}) => Object.entries(vars).reduce((s, [k, v]) => s.replaceAll(`{${k}}`, v), strings[key] || "");
  /// What the tag's second line and the card's note say `a` is doing.
  function doing(a) {
    if (a.chat) return t("answering");
    if (replying(a)) return t("replying");
    const e = a.errand;
    if (!e || a.state !== "idle") return null;
    if (e.phase === "back") return t("doing_back");
    if (e.kind === "pair") return t("doing_pair", { name: e.with.first });
    if (e.kind === "visit") return t("doing_visit", { name: e.with.first });
    return t("doing_" + e.kind);
  }
  function drawLabel(a) {
    const { c, tex } = a.label.userData, x = c.getContext("2d");
    x.textBaseline = "alphabetic";
    x.clearRect(0, 0, c.width, c.height);
    // At rest just the first name and a dot; what they are doing joins it when there is something to say.
    const more = doing(a) || (a.state === "idle" ? "" : t("state_" + a.state));
    const FONT = "-apple-system,system-ui,sans-serif", max = c.width - 24, h = more ? 176 : 112, top = c.height - 12 - h;
    x.font = `600 74px ${FONT}`;
    const nw = Math.min(x.measureText(a.first).width, max - 120);
    x.font = `500 50px ${FONT}`;
    const mw = more ? Math.min(x.measureText(more).width, max - 60) : 0;
    const w = Math.min(max, Math.max(nw + 106, mw + 64));
    x.shadowColor = "rgba(20,30,50,.28)";
    x.shadowBlur = 12;
    x.shadowOffsetY = 3;
    x.fillStyle = a.hi ? "#ffffff" : "rgba(255,255,255,.95)";
    x.beginPath();
    x.roundRect((c.width - w) / 2, top, w, h, 52);
    x.fill();
    x.shadowColor = "transparent";
    x.textAlign = "left";
    const left = c.width / 2 - (nw + 38) / 2;
    x.fillStyle = css(a.state);
    x.beginPath();
    x.arc(left + 13, top + 57, 13, 0, 7);
    x.fill();
    x.fillStyle = "#1b2330";
    x.font = `600 74px ${FONT}`;
    x.fillText(a.first, left + 38, top + 83, nw + 2);
    if (more) {
      x.textAlign = "center";
      x.fillStyle = INKS[a.state];
      x.font = `500 50px ${FONT}`;
      x.fillText(more, c.width / 2, top + 146, mw + 2);
    }
    tex.needsUpdate = true;
    a.labelKey = labelKey(a);
  }
  const labelKey = (a) => `${a.state}|${doing(a)}|${a.title}|${!!a.hi}`;
  function setGlyph(a, glyph) {
    if (a.glyph === glyph) return;
    a.glyph = glyph;
    const { c, tex } = a.bubble.userData, x = c.getContext("2d");
    x.clearRect(0, 0, c.width, c.height);
    if (glyph) {
      x.fillStyle = "rgba(255,255,255,.95)";
      x.beginPath();
      x.arc(64, 56, 48, 0, 7);
      x.fill();
      x.beginPath();
      x.moveTo(50, 98);
      x.lineTo(64, 122);
      x.lineTo(78, 98);
      x.fill();
      x.font = "56px serif";
      x.textAlign = "center";
      x.textBaseline = "middle";
      x.fillText(glyph, 64, 58);
    }
    tex.needsUpdate = true;
  }
  /// The stage pill above the name tag: the stage label and its scope, in the state's colour.
  function drawStage(a) {
    const key = a.stage ? `${a.stage.label}|${a.stage.scope}|${a.state}` : "";
    if (a.stageKey === key) return;
    a.stageKey = key;
    const { c, tex } = a.pill.userData, x = c.getContext("2d");
    x.clearRect(0, 0, c.width, c.height);
    if (a.stage) {
      const text = a.stage.scope ? `${a.stage.label} · ${a.stage.scope}` : a.stage.label;
      x.font = "600 58px -apple-system,system-ui,sans-serif";
      const w = Math.min(c.width - 8, x.measureText(text).width + 64);
      x.fillStyle = "#" + (COLORS[a.state] || COLORS.idle).toString(16).padStart(6, "0");
      x.beginPath();
      x.roundRect((c.width - w) / 2, 8, w, c.height - 16, (c.height - 16) / 2);
      x.fill();
      x.fillStyle = a.state === "waiting" || a.state === "working" ? "#14161c" : "#fff";
      x.textAlign = "center";
      x.textBaseline = "middle";
      x.fillText(text, c.width / 2, c.height / 2 + 2, w - 40);
    }
    tex.needsUpdate = true;
  }
  /// Wraps `text` into the speech bubble (or hides the bubble when it is empty).
  function setSpeech(a, text) {
    if (a.said === text) return;
    a.said = text;
    a.speech.visible = !!text;
    const { c, tex } = a.speech.userData, x = c.getContext("2d");
    x.clearRect(0, 0, c.width, c.height);
    if (!text) return;
    x.font = "500 38px -apple-system,system-ui,sans-serif";
    const lines = [], max = c.width - 70;
    let line = "";
    for (const word of text.split(/(?<=\s)|(?<=[　-鿿，。？！])/u)) {
      if (line && x.measureText(line + word).width > max) {
        lines.push(line.trimEnd());
        line = "";
      }
      line += word;
    }
    if (line) lines.push(line.trimEnd());
    const shown = lines.slice(0, 3), h = 40 + shown.length * 48;
    const top = c.height - 28 - h;
    x.fillStyle = "rgba(255,255,255,.96)";
    x.beginPath();
    x.roundRect(8, top, c.width - 16, h, 30);
    x.fill();
    x.beginPath();
    x.moveTo(c.width / 2 - 16, top + h - 2);
    x.lineTo(c.width / 2, c.height - 6);
    x.lineTo(c.width / 2 + 16, top + h - 2);
    x.fill();
    x.fillStyle = "#1b1d22";
    x.textAlign = "center";
    x.textBaseline = "middle";
    shown.forEach((l, i) => x.fillText(l, c.width / 2, top + 20 + 24 + i * 48));
    tex.needsUpdate = true;
  }

  // ---------- people ----------
  function create(persona, i) {
    const p = buildPerson(THREE, { ...persona.look, ...clothes[persona.id] });
    p.group.userData.agent = persona.id;
    scene.add(p.group);
    const label = sprite(...LABEL, 512, 200);
    label.position.set(0, 2.62, 0);
    p.group.add(label);
    const bubble = sprite(0.6, 0.6, 128, 128);
    bubble.position.set(0.5, BUBBLE_Y, 0);
    p.group.add(bubble);
    // Above the name tag (which grows to 1.18x when highlighted), never bobbing.
    const pill = sprite(...PILL, 720, 140);
    pill.position.set(0, 3.28, 0);
    pill.visible = false;
    p.group.add(pill);
    const speech = sprite(3.6, 1.7, 640, 300);
    speech.position.set(0, 4.2, 0);
    speech.visible = false;
    p.group.add(speech);
    const seat = layout.seats[i];
    const a = {
      name: persona.id, persona, title: persona.name, first: persona.first, idx: i, seat, state: null, loops: [], ...p, label, bubble, speech, pill,
      stage: null, stageKey: null, labelKey: null, said: null, glyph: null, chat: false, bot: null, pendingUntil: 0, pendingLoop: null, t0: phaseOf(persona.id), sit: 1, wantSit: true, tuck: TUCK,
      sitH: 0, errand: null, path: [], speed: 0, goal: WALK_SPEED, gait: 0, hold: 0, strollT: 3, nextErrand: between(FIRST_ERRAND_S), lunched: false,
      yaw: 0, yawT: 0, pose: { lx: 0.15, rx: 0.15, lz: 0, rz: 0, lb: 0.25, rb: 0.25, hx: 0, bx: 0 },
    };
    p.group.position.set(seat.x, 0, seat.z);
    a.faceYaw = Math.atan2(-(seat.face[0] - seat.x), -(seat.face[1] - seat.z));
    a.yaw = a.yawT = a.faceYaw;
    p.group.rotation.y = a.yaw;
    return a;
  }
  function setState(a, s) {
    a.state = s;
    drawLabel(a);
    showStage(a);
    showGlyph(a);
  }
  function showGlyph(a) {
    const e = a.errand;
    // The tag says the state in words; the bubble is for what they do between tasks.
    setGlyph(a, a.state === "idle" && e && e.phase === "in" ? ERRAND_GLYPH[e.kind] || null : null);
  }
  const replying = (a) => !!a.bot && a.bot.replying === true;
  /// The pill is about an automation, so not while the Bot replies.
  const pillShown = (a) => !!a.stage && !a.errand && !a.said && !replying(a);
  function showStage(a) {
    drawStage(a);
    a.pill.visible = pillShown(a);
  }
  /// What `a` is doing now, from their loops, a chat answer or a Bot's reply in progress, or a
  /// requested run.
  function stateOf(a) {
    if (a.chat || replying(a) || a.pendingUntil > clock || a.loops.some((l) => l.state === "working")) return "working";
    if (a.loops.some((l) => l.state === "waiting")) return "waiting";
    if (a.loops.some((l) => l.state === "failed")) return "failed";
    return "idle";
  }
  /// The stage to show: from a working loop first, then a waiting one, then any other.
  const RANK = { working: 0, waiting: 1, failed: 2 };
  function stageFor(a) {
    const withStage = a.loops.filter((l) => typeof l.stage === "string" && l.stage && typeof l.stage_label === "string");
    withStage.sort((x, y) => (RANK[x.state] ?? 3) - (RANK[y.state] ?? 3));
    const l = withStage[0];
    return l ? { key: l.stage, label: l.stage_label, scope: typeof l.stage_scope === "string" ? l.stage_scope : "", loop: l.name } : null;
  }
  const ownerOf = (loopName) => people.find((a) => a.loops.some((l) => l.name === loopName)) || null;
  const byId = (name) => people.find((p) => p.name === name) || null;
  const busy = (a) => a.state !== "idle" || a.chat || a.pendingUntil > clock;
  const atSeat = (a) => Math.hypot(a.group.position.x - a.seat.x, a.group.position.z - a.seat.z) < 0.05;
  /// Free for something new: idle, at their desk, not talking.
  const free = (a) => !busy(a) && !a.errand && !talking(a) && a.sit > 0.9;
  // A Bot has a real job, so its card leaves the persona's role and bio out.
  const view = (a) => ({
    name: a.name, title: a.title, first: a.first, role: a.bot ? "" : t(`persona_${a.name}_role`), bio: a.bot ? "" : t(`persona_${a.name}_bio`),
    state: a.state, answering: a.chat, loops: a.loops, stage: a.stage,
    free: !busy(a) && !a.errand, canTalk: !busy(a) && (!a.errand || a.errand.phase === "in"), away: a.errand ? a.errand.kind : null,
    note: doing(a), bot: a.bot,
  });

  // ---------- walking ----------
  /// The point a step back from `a`'s desk, clear of the chair.
  function leaveSeat(a) {
    const s = a.seat, dx = s.x - s.face[0], dz = s.z - s.face[1], d = Math.hypot(dx, dz);
    return [s.x + (dx / d) * 1.0, s.z + (dz / d) * 1.0];
  }
  /// The next walking pace: a hurry when work calls, else drawn from a range.
  function repace(a) {
    a.goal = busy(a) ? HURRY_SPEED : between(WALK_RANGE);
  }
  /// Sends `a` to `stop` for an errand of `kind`, from their desk or from wherever they are.
  function startErrand(a, kind, stop, opts = {}) {
    const p = a.group.position, from = atSeat(a) ? leaveSeat(a) : [p.x, p.z];
    const way = route(from, [stop.x, stop.z], stop.on);
    // Nowhere to walk: they stay where they are.
    if (!way) {
      a.nextErrand = between(ERRAND_GAP_S);
      return false;
    }
    a.errand = { kind, stop, phase: "out", stay: opts.stay ?? between(STAY_S[kind] || [10, 16]), user: !!opts.user, with: opts.with || null, look: 0 };
    a.path = [...(atSeat(a) ? [from] : []), ...way];
    a.wantSit = false;
    a.sitH = 0;
    a.hold = 0;
    repace(a);
    setState(a, a.state);
    return true;
  }
  /// Home by the shortest way round the furniture, in the way they got up.
  function backToDesk(a) {
    const e = a.errand, p = a.group.position, exit = leaveSeat(a);
    if (!e) return;
    e.phase = "back";
    const way = route([p.x, p.z], exit);
    // With no way home they are simply there again a moment later.
    if (!way) {
      p.set(a.seat.x, 0, a.seat.z);
      a.group.visible = false;
      a.gone = 0.25;
    }
    a.path = way ? [...way, [a.seat.x, a.seat.z]] : [];
    a.wantSit = false;
    repace(a);
    drawLabel(a);
    showGlyph(a);
  }
  function endErrand(a) {
    a.errand = null;
    a.sitH = 0;
    a.nextErrand = between(ERRAND_GAP_S);
    setState(a, a.state);
  }
  /// The stops of `kind` nobody else is at or heading for.
  function freeStops(kind, a) {
    const taken = new Set(people.filter((p) => p !== a && p.errand).map((p) => `${p.errand.stop.x},${p.errand.stop.z}`));
    return (STOPS[kind] || []).map((s) => stopOf(s, kind)).filter((s) => !taken.has(`${s.x},${s.z}`));
  }
  const inLunch = () => hour >= LUNCH[0] && hour < LUNCH[1];
  /// What `a` does next between tasks: lunch at lunchtime, else drawn from the everyday errands
  /// weighted by their own likes. Engineers may use the whiteboard, only Kenji watches the set.
  function pickErrand(a) {
    if (inLunch() && !a.lunched) {
      const s = freeStops("lunch", a);
      if (s.length) {
        a.lunched = true;
        return startErrand(a, "lunch", s[Math.floor(R() * s.length)]);
      }
    }
    const w = { ...EVERYDAY };
    for (const [k, v] of Object.entries(a.persona.likes)) w[k] = (w[k] || 0) + v;
    if (a.idx >= ENGINEERS) delete w.whiteboard;
    if (a.idx !== STUDIO) delete w.studio;
    const options = Object.entries(w).filter(([k]) => freeStops(k, a).length);
    let r = R() * options.reduce((s, [, v]) => s + v, 0);
    for (const [k, v] of options) {
      if ((r -= v) <= 0) {
        const s = freeStops(k, a);
        return startErrand(a, k, s[Math.floor(R() * s.length)]);
      }
    }
  }
  function stepErrands(dt) {
    if (still) return;
    if (hour < LUNCH[0]) for (const a of people) a.lunched = false;
    for (const a of people) {
      const e = a.errand;
      if (!e) {
        if (ambient && clock >= settledUntil && free(a) && (a.nextErrand -= dt) < 0) pickErrand(a);
        continue;
      }
      // Work (a loop, the chat) calls them back at once.
      if (e.phase !== "back" && busy(a)) {
        leaveStandup(a);
        backToDesk(a);
      }
      if (e.phase === "out" && !a.path.length) {
        const p = a.group.position;
        e.phase = "in";
        e.look = Math.atan2(-(e.stop.fx - p.x), -(e.stop.fz - p.z));
        if (e.stop.pose in SEATED) {
          a.wantSit = true;
          a.sitH = SEATED[e.stop.pose];
        }
        drawLabel(a);
        showGlyph(a);
      } else if (e.phase === "in") {
        if ((e.stay -= dt) <= 0) backToDesk(a);
      } else if (e.phase === "back" && !a.path.length) {
        a.wantSit = true;
        a.sitH = 0;
        if (a.sit > 0.95) endErrand(a);
      }
    }
  }

  // ---------- pairing on a review ----------
  let settledUntil = 0;
  function stepPairs() {
    if (still) return;
    for (const h of people) {
      const e = h.errand;
      if (e && e.kind === "pair" && e.phase !== "back") {
        const p = e.with;
        if (p.state !== "working" || !p.stage || !PAIR_STAGES.has(p.stage.key)) backToDesk(h);
      }
    }
    if (clock < settledUntil) return;
    for (const p of people.slice(0, ENGINEERS)) {
      if (p.state !== "working" || !p.stage || !PAIR_STAGES.has(p.stage.key)) continue;
      if (people.some((h) => h.errand && h.errand.kind === "pair" && h.errand.with === p)) continue;
      const helper = people.slice(0, ENGINEERS).find((h) => h !== p && free(h));
      if (!helper) continue;
      const s = pairSpot(p.seat);
      startErrand(helper, "pair", { ...s, pose: "lean", kind: "pair" }, { stay: Infinity, with: p });
    }
  }

  // ---------- the stand-up ----------
  /// The line `a` gives at the stand-up: where their first loop is, or their role's own update.
  function standupLine(a) {
    const l = a.loops.find((x) => x.state === "failed") || a.loops.find((x) => x.state === "waiting") || a.loops[0];
    if (!l) return t(a.idx === CHAT ? "standup_chat" : "standup_none");
    const title = typeof l.title === "string" && l.title ? l.title : l.name;
    const key = l.state === "failed" ? "standup_failed" : l.state === "waiting" ? "standup_waiting" : l.state === "disabled" ? "standup_disabled" : "standup_ok";
    return t(key, { loop: title });
  }
  function startStandup() {
    const members = people.filter((a) => !busy(a) && (!a.errand || (a.errand.kind !== "pair" && a.errand.kind !== "lunch")) && !talking(a));
    if (members.length < 3 || inLunch()) return false;
    const spots = STOPS.standup.map((s) => stopOf(s, "standup"));
    standup = { phase: "gather", members, t: 0, turn: 0, current: null, queue: [] };
    standup.members = members.filter((a, i) => startErrand(a, "standup", spots[i % spots.length], { stay: Infinity }));
    return true;
  }
  function leaveStandup(a) {
    if (!standup) return;
    const i = standup.members.indexOf(a);
    if (i < 0) return;
    standup.members.splice(i, 1);
    setSpeech(a, null);
    if (standup.current === a) standup.current = null;
  }
  function endStandup() {
    if (!standup) return;
    for (const a of standup.members) {
      setSpeech(a, null);
      if (a.errand && a.errand.kind === "standup") backToDesk(a);
    }
    standup = null;
    nextStandup = between(STANDUP_GAP_S);
  }
  function stepStandup(dt) {
    if (still) return;
    if (!standup) {
      if (ambient && clock >= settledUntil && (nextStandup -= dt) < 0 && !startStandup()) nextStandup = 20 + R() * 20;
      return;
    }
    const s = standup;
    if (s.members.length < 2) return endStandup();
    s.t += dt;
    if (s.phase === "gather") {
      if (s.members.every((a) => a.errand && a.errand.phase === "in") || s.t > GATHER_S) {
        s.phase = "talk";
        // Each member gives their update in turn, then the first one closes.
        s.queue = [...s.members.map((a) => [a, false]), [s.members[0], true]];
        s.turn = STANDUP_TURN_S;
      }
      return;
    }
    if ((s.turn += dt) < STANDUP_TURN_S) return;
    s.turn = 0;
    if (s.current) setSpeech(s.current, null);
    let next;
    while ((next = s.queue.shift()) && !s.members.includes(next[0]));
    if (!next) return endStandup();
    s.current = next[0];
    setSpeech(s.current, next[1] ? t("standup_end") : standupLine(s.current));
  }

  // ---------- talking ----------
  const titleOf = (l) => (typeof l.title === "string" && l.title ? l.title : l.name);
  /// Something to bring up: a real loop's state when there is one, else a general topic.
  function topicFor() {
    const pool = GENERIC_TOPICS.map((key) => ({ key }));
    for (const l of loops) {
      const key = l.state === "failed" ? "topic_failed" : l.state === "waiting" ? "topic_waiting" : l.state === "disabled" ? "topic_disabled" : "topic_ok";
      for (let i = 0; i < 3; i++) pool.push({ key, loop: titleOf(l) });
    }
    const p = pool[Math.floor(R() * pool.length)];
    return t(p.key, { loop: p.loop || "" });
  }
  const dist = (a, b) => Math.hypot(a.group.position.x - b.group.position.x, a.group.position.z - b.group.position.z);
  /// Free to chat where they stand: idle at their desk, or lingering on a sociable errand.
  const chatty = (a) => !busy(a) && !a.path.length && (a.errand ? a.errand.phase === "in" && SOCIAL.has(a.errand.kind) : a.sit > 0.9);
  function startTalk() {
    const ready = people.filter(chatty);
    const pairs = [];
    for (let i = 0; i < ready.length; i++) for (let j = i + 1; j < ready.length; j++) if (dist(ready[i], ready[j]) < 3.6) pairs.push([ready[i], ready[j]]);
    if (!pairs.length) return false;
    const [a, b] = pairs[Math.floor(R() * pairs.length)];
    talk = { a, b, t: 0, turn: 0, speaker: R() < 0.5 ? a : b };
    say(talk.speaker, talk.speaker === a ? b : a);
    return true;
  }
  function say(speaker, listener) {
    const text = talk && talk.topic ? t(TALK_LINES[talk.line++], { topic: talk.topic }) : topicFor();
    if (!text) return;
    setSpeech(speaker, text);
    setSpeech(listener, null);
  }
  function endTalk() {
    if (!talk) return;
    setSpeech(talk.a, null);
    setSpeech(talk.b, null);
    // Whoever came over goes home, and so does whoever was called out of a stand-up for it.
    const over = (x) => x.errand && x.errand.phase !== "back" && (x.errand.kind === "visit" || (x.errand.kind === "standup" && !standup?.members.includes(x)));
    for (const x of [talk.a, talk.b]) if (over(x)) backToDesk(x);
    talk = null;
    nextTalk = 8 + R() * 10;
  }
  const talking = (a) => !!talk && (talk.a === a || talk.b === a);
  function stepTalk(dt) {
    if (still) return;
    if (talk) {
      // Whoever gets work ends the conversation.
      if (busy(talk.a) || busy(talk.b)) return endTalk();
      talk.t += dt;
      talk.turn += dt;
      if (talk.t >= (talk.topic ? TURN_S * TALK_LINES.length : TALK_S)) return endTalk();
      if (talk.turn >= TURN_S) {
        talk.turn = 0;
        talk.speaker = talk.speaker === talk.a ? talk.b : talk.a;
        say(talk.speaker, talk.speaker === talk.a ? talk.b : talk.a);
      }
    } else if (ambient && !standup && (nextTalk -= dt) < 0 && !startTalk()) {
      nextTalk = 3 + R() * 4;
    }
  }

  // ---------- animation ----------
  /// The props `a` holds for what they are doing now.
  function propsFor(a) {
    const e = a.errand;
    if (!e || a.state !== "idle") return {};
    const settled = e.phase === "back" || (e.phase === "in" && e.stop.pose !== "brew");
    return {
      mug: (e.kind === "coffee" || e.kind === "water" || e.kind === "window") && settled,
      book: e.phase === "in" && (e.stop.pose === "read" || e.stop.pose === "sitread"),
      phone: (e.kind === "phone" || e.kind === "sofa") && e.phase === "in",
      paper: e.kind === "print" && e.phase !== "out",
    };
  }
  function update(a, dt, tt) {
    const k = still ? a.t0 : tt + a.t0;
    const talkingTo = talking(a) ? (talk.a === a ? talk.b : talk.a) : null;
    const s = standup && standup.phase === "talk" && standup.members.includes(a) ? standup : null;
    let walking = false;
    const p = a.group.position;
    if (a.gone > 0 && (a.gone -= dt) <= 0) a.group.visible = true;
    a.sit = still ? (a.wantSit ? 1 : 0) : lerp(a.sit, a.wantSit ? 1 : 0, Math.min(1, dt * 6));
    const moving = a.path.length > 0 && a.sit < 0.15;
    if (!moving) a.speed = 0;
    else if (!still) {
      // Pace: re-drawn every few seconds, with the odd pause on the way to an errand.
      if (busy(a)) a.hold = 0;
      if ((a.strollT -= dt) <= 0) {
        a.strollT = 2.5 + R() * 6;
        if (a.errand && a.errand.phase === "out" && !a.errand.user && R() < 0.12) a.hold = 0.6 + R() * 1.4;
        else repace(a);
      }
      if (a.hold > 0) a.hold -= dt;
      a.speed += Math.max(-5 * dt, Math.min(2.2 * dt, (a.hold > 0 ? 0 : a.goal) - a.speed));
    } else a.speed = a.goal;
    if (moving) {
      const [tx, tz] = a.path[0];
      const dx = tx - p.x, dz = tz - p.z, d = Math.hypot(dx, dz), step = a.speed * dt;
      if (d <= step) {
        p.x = tx;
        p.z = tz;
        a.path.shift();
      } else if (step > 0) {
        p.x += (dx / d) * step;
        p.z += (dz / d) * step;
        a.yawT = Math.atan2(-dx, -dz);
      }
      walking = a.speed > 0.15;
    } else if (talkingTo && (!a.errand || a.errand.phase === "in")) {
      const q = talkingTo.group.position;
      a.yawT = Math.atan2(-(q.x - p.x), -(q.z - p.z));
    } else if (s && s.current && s.current !== a) {
      const q = s.current.group.position;
      a.yawT = Math.atan2(-(q.x - p.x), -(q.z - p.z));
    } else if (a.errand && a.errand.phase === "in") {
      a.yawT = a.errand.look;
    } else if (!a.path.length && atSeat(a)) {
      a.yawT = a.faceYaw;
    }
    a.yaw = still ? a.yawT : a.yaw + angDiff(a.yaw, a.yawT) * Math.min(1, dt * 8);
    a.group.rotation.y = a.yaw;
    a.gait += dt * a.speed * 3.4;
    const sit = a.sit, reach = walking ? Math.min(0.62, 0.2 + a.speed * 0.15) : 0;
    const sw = Math.sin(a.gait) * reach, lift = Math.cos(a.gait) * reach;
    a.body.position.y = lerp(walking ? -0.03 + Math.abs(Math.cos(a.gait)) * 0.03 : 0, -SIT_DROP + a.sitH, sit);
    a.legL.hip.rotation.x = lerp(sw, 1.5, sit);
    a.legR.hip.rotation.x = lerp(-sw, 1.5, sit);
    // The knee folds back while its leg swings forward.
    a.legL.knee.rotation.x = lerp(-Math.max(0, lift) * 1.5, -1.5, sit);
    a.legR.knee.rotation.x = lerp(-Math.max(0, -lift) * 1.5, -1.5, sit);
    // In towards the desk, or back into a sofa.
    const tuck = a.errand ? (a.errand.phase === "in" ? -a.errand.stop.back || 0 : 0) : atSeat(a) ? TUCK : 0;
    a.tuck = still ? tuck : lerp(a.tuck, tuck, Math.min(1, dt * 6));
    a.body.position.z = -a.tuck;
    const atDesk = !a.errand && sit > 0.8;
    const there = a.errand && a.errand.phase === "in" && !walking ? a.errand.stop.pose : null;
    const held = propsFor(a);

    // `lb`/`rb` bend an elbow otherwise than its raise implies (see `bend`).
    let lx = 0.15, rx = 0.15, lz = 0, rz = 0, lb = null, rb = null, hx = 0, bx = 0, swL = 0, swR = 0;
    const sip = Math.sin(k * 0.9) > 0.7 ? 1 : 0;
    if (walking) {
      // The swing itself is not eased; only the pose it swings around is. Whatever is held stays up.
      swL = -sw * 0.8;
      if (held.mug || held.paper || held.book) rx = 1.0;
      else swR = sw * 0.8;
    } else if (a.state === "working" && atDesk) {
      lx = 1.08 + Math.sin(k * 13) * 0.04;
      rx = 1.08 + Math.cos(k * 11) * 0.04;
      hx = 0.08 + Math.sin(k * 0.7) * 0.04;
    } else if (a.state === "failed" && atDesk) {
      // A hand to the chin, reading what went wrong.
      lx = 1.05;
      rx = 2.05;
      rb = 2.15;
      rz = -0.12;
      hx = 0.16 + Math.sin(k * 0.8) * 0.04;
    } else if (a.state === "waiting") {
      lx = 0.9;
      rz = 2.85 + Math.sin(k * 6) * 0.18;
      rx = 0;
      rb = 0.3;
      hx = -0.1;
    } else if (talkingTo || (s && s.current === a)) {
      const speaking = (talk && talk.speaker === a) || (s && s.current === a);
      lx = held.mug ? 0.5 : 0.9;
      rx = held.mug ? lerp(1.1, 2.3, sip * 0.6) : speaking ? 1.0 + Math.sin(k * 4) * 0.5 : 0.9;
      lz = speaking && !held.mug ? -0.3 : 0;
      hx = speaking ? Math.sin(k * 5) * 0.08 : Math.sin(k * 2.4) * 0.12;
    } else if (there === "brew") {
      // Working the coffee machine: both hands at the counter, a glance down now and then.
      lx = 1.2 + Math.sin(k * 3) * 0.08;
      rx = 1.3;
      hx = 0.3;
    } else if (there === "sip") {
      lx = 0.5;
      rx = lerp(1.1, 2.3, sip);
      hx = sip * 0.15;
    } else if (there === "read" || there === "sitread") {
      lx = 1.2;
      rx = 1.2;
      hx = 0.4 + Math.sin(k * 0.8) * 0.05;
    } else if (there === "phone") {
      // Phone to the ear, the other hand gesturing, pacing the head.
      rx = 2.6;
      rz = 0.5;
      lx = 0.6 + Math.sin(k * 2.2) * 0.3;
      hx = Math.sin(k * 0.7) * 0.12;
    } else if (there === "draw") {
      lx = 0.2;
      rx = 1.95 + Math.sin(k * 5) * 0.15;
      rz = Math.sin(k * 2.5) * 0.2;
      rb = 0.9;
      hx = -0.08;
    } else if (there === "print") {
      lx = 1.0;
      rx = 1.0;
      hx = 0.35;
    } else if (there === "sit") {
      // On the sofa, scrolling a phone.
      lx = 0.9;
      rx = 1.0;
      hx = 0.35;
    } else if (there === "laptop") {
      lx = 1.15 + Math.sin(k * 11) * 0.06;
      rx = 1.15 + Math.cos(k * 9) * 0.06;
      hx = 0.25;
    } else if (there === "eat") {
      const bite = Math.sin(k * 1.4) > 0.6 ? 1 : 0;
      lx = 1.1;
      rx = lerp(1.2, 2.2, bite);
      hx = 0.2 - bite * 0.1;
    } else if (there === "lean") {
      // Pairing: hands behind the back, leaning in, now and then pointing at the screen.
      const point = Math.sin(k * 0.6) > 0.75 ? 1 : 0;
      lx = -0.35;
      rx = lerp(-0.35, 1.5, point);
      rb = lerp(0.25, 0.4, point);
      hx = 0.3;
    } else if (there === "think") {
      lx = 0.4;
      rx = 2.2;
      hx = 0.15 + Math.sin(k * 0.7) * 0.08;
    } else if (there) {
      lx = 0.15 + Math.sin(k * 0.6) * 0.05;
      hx = Math.sin(k * 0.9) * 0.1;
    } else if (atDesk) {
      // Idle at the desk: reading the screen, a hand on the mouse, the odd stretch.
      const stretch = Math.sin(k * 0.21) > 0.93 ? 1 : 0;
      lx = lerp(1.02, 2.95, stretch);
      rx = lerp(1.08, 2.95, stretch);
      lb = rb = lerp(1.25, 0.45, stretch);
      hx = lerp(0.05 + Math.sin(k * 0.5) * 0.05, -0.2, stretch);
    }
    // Ease into each pose so changing activity never snaps a limb.
    const ps = a.pose, e = still ? 1 : Math.min(1, dt * POSE_EASE);
    ps.lx = lerp(ps.lx, lx, e);
    ps.rx = lerp(ps.rx, rx, e);
    ps.lz = lerp(ps.lz, lz, e);
    ps.rz = lerp(ps.rz, rz, e);
    ps.hx = lerp(ps.hx, hx, e);
    ps.bx = lerp(ps.bx, bx, e);
    ps.lb = lerp(ps.lb, lb ?? bend(lx), e);
    ps.rb = lerp(ps.rb, rb ?? bend(rx), e);
    // The upper arm drops as the elbow folds, so the hand stays where the pose points.
    a.lArm.rotation.x = ps.lx - ps.lb * 0.55 + swL;
    a.rArm.rotation.x = ps.rx - ps.rb * 0.55 + swR;
    a.lArm.rotation.z = ps.lz;
    a.rArm.rotation.z = ps.rz;
    a.lFore.rotation.set(ps.lb, 0, ps.lb * 0.2);
    a.rFore.rotation.set(ps.rb, 0, -ps.rb * 0.2);
    // A mug stays upright but for the sip.
    a.props.mug.rotation.x = 0.7 * Math.max(0, ps.rx - 1.3) - a.rArm.rotation.x - ps.rb;
    a.head.rotation.x = ps.hx;
    a.body.position.x = ps.bx;
    a.bubble.position.y = BUBBLE_Y + Math.sin(k * 3) * 0.05;
    a.pill.visible = pillShown(a);
    for (const [name, m] of Object.entries(a.props)) m.visible = !!held[name];
    if (labelKey(a) !== a.labelKey) drawLabel(a);
  }

  // ---------- the displays ----------
  const showing = (l) => l.state in GLYPHS;
  /// How long ago `iso` was, e.g. `12m`; empty when it is not a time.
  const since = (iso) => {
    const m = Math.floor((Date.now() - Date.parse(iso)) / 60000);
    return !(m >= 0) ? "" : m < 60 ? `${m}m` : m < 1440 ? `${Math.floor(m / 60)}h` : `${Math.floor(m / 1440)}d`;
  };
  const taskFrom = (l) => ({
    state: l.state, title: text(l.title) || l.name, status: t("state_" + l.state), stage: text(l.stage_label), scope: text(l.stage_scope), step: text(l.step), color: css(l.state), ink: INKS[l.state],
    elapsed: "",
  });
  /// A task of `/office/state`'s `work`, as the screens draw it.
  function workFrom(w) {
    const steps = (Array.isArray(w.steps) ? w.steps : []).map((s) => text(s && s.state));
    const at = steps.findIndex((s) => s === "current" || s === "stopped"), state = w.state === "waiting" ? "waiting" : "working";
    return {
      title: text(w.title), scope: text(w.scope), elapsed: since(w.started_at), steps, now: at < 0 ? "" : text(w.steps[at].name),
      part: at < 0 ? "" : `${at + 1}/${steps.length}`, state, color: css(state), ink: INKS[state],
    };
  }
  /// What `a`'s monitor shows: the loop behind their state (with the task it is on, and how far
  /// that is), the question they are answering, the reply they write as a Bot, or null when idle.
  function taskOf(a) {
    if (a.state === "idle") return null;
    const l = a.chat || replying(a) ? null : a.loops.find((x) => x.state === a.state) || a.loops.find((x) => x.name === a.pendingLoop);
    let task = taskFrom(l ? { ...l, state: a.state } : { state: a.state, title: t(replying(a) && !a.chat ? "replying" : "answering") });
    const on = l && l.name === "issue-loop" && work.map(workFrom).find((w) => w.title && (task.scope === w.scope || task.scope.startsWith(w.scope + " +")));
    // `web #12 +3`: its other issues are counted there too.
    if (on) task = { ...task, title: on.title, elapsed: on.elapsed, steps: on.steps, now: on.now, part: on.part };
    return { ...task, more: a.loops.filter((x) => x !== l && showing(x)).length };
  }
  /// The board's rows: every running, waiting and failed loop, running ones first.
  function boardRows() {
    return people
      .flatMap((a) => a.loops.filter(showing).map((l) => ({ ...taskFrom(l), who: a.first })))
      .sort((x, y) => RANK[x.state] - RANK[y.state])
      .map((r) => ({ ...r, detail: [r.stage, r.scope, r.step].filter(Boolean).join(" · ") }));
  }
  /// The loops with nothing to report, the last to run first: when each ran and when it runs next.
  const quietRow = (l, who) => {
    const ago = since(l.last_run);
    return { title: text(l.title) || l.name, status: ago ? t("last_ran", { ago: t("ago_" + ago.slice(-1), { n: ago.slice(0, -1) }) }) : t("not_run"), detail: text(l.next_run), who, color: css("idle"), ink: INKS.idle, at: Date.parse(l.last_run) || 0 };
  };
  const quietRows = (of) => of.flatMap((a) => a.loops.filter((l) => l.state === "idle").map((l) => quietRow(l, a.first))).sort((x, y) => y.at - x.at);
  /// What the big screen lists: the tasks under way, and the running loops that are on none of them.
  function underWay() {
    const issues = people.find((a) => a.loops.some((l) => l.name === "issue-loop"));
    const tasks = work.map((w) => ({ ...workFrom(w), who: w.kind === "issue" && issues ? issues.first : "" }));
    const others = people.flatMap((a) =>
      a.loops.filter((l) => l.state === "working" && !(l.name === "issue-loop" && tasks.length)).map((l) => {
        const r = taskFrom(l);
        return { ...r, who: a.first, steps: [], now: [r.stage, r.scope, r.step].filter(Boolean).join(" · "), scope: "", part: "" };
      }),
    );
    return [...tasks, ...others].sort((x, y) => RANK[x.state] - RANK[y.state]);
  }
  function paintScreens(tt) {
    const time = `${Math.floor(hour) % 24}:${String(Math.floor((hour % 1) * 60 + 0.01)).padStart(2, "0")}`;
    const pulse = still ? null : (Math.floor(tt * 8) / 20) % 1;
    layout.ambient.paint(time, (x, w, h) => drawIdle(x, w, h, time));
    for (const a of people) {
      const task = taskOf(a), beat = task && task.state === "working" ? pulse : null;
      const soon = a.loops.find((l) => l.state === "idle" && text(l.next_run)), next = soon ? `${text(soon.title) || soon.name} · ${soon.next_run}` : "";
      a.seat.display.paint(JSON.stringify([task, a.title, beat, task ? "" : [time, next]]), (x, w, h) => (task ? drawTask(x, w, h, task, a.title, beat) : drawIdle(x, w, h, time, next)));
      const mine = [...a.loops.filter(showing).map(taskFrom).map((r) => ({ ...r, detail: r.step || r.stage })), ...quietRows([a])];
      a.seat.side.paint(JSON.stringify(mine), (x, w, h) => drawMine(x, w, h, mine, t("loops"), t("board_empty")));
    }
    const quiet = quietRows(people), rows = [...boardRows(), ...quiet];
    ctx.board.paint(JSON.stringify([rows, time]), (x, w, h) => drawBoard(x, w, h, rows, { heading: t("loops"), empty: t("board_empty"), time }));
    const all = people.flatMap((a) => a.loops), now = underWay(), count = (state) => all.filter((l) => l.state === state).length;
    const view = {
      now,
      counts: [
        { label: t("state_working"), n: Math.max(count("working"), now.filter((w) => w.state === "working").length), ink: INKS.working },
        { label: t("state_waiting"), n: Math.max(count("waiting"), now.filter((w) => w.state === "waiting").length), ink: INKS.waiting },
        { label: t("state_failed"), n: count("failed"), ink: INKS.failed },
      ],
      recent: [...boardRows(), ...quiet].map((r) => ({ ...r, detail: r.status })),
    };
    const beat = now.some((w) => w.state === "working") ? pulse : null;
    ctx.tv.paint(JSON.stringify([view, time, beat]), (x, w, h) => drawWork(x, w, h, view, { heading: t("under_way"), quiet: t("quiet"), time, beat }));
  }

  function refreshStates() {
    for (const a of people) {
      const st = stateOf(a);
      if (st !== a.state) setState(a, st);
    }
  }
  PERSONAS.forEach((p, i) => people.push(create(p, i)));
  refreshStates();

  return {
    /// Takes `/office/state`'s `loops`. One that names its `employee` (a Bot's routine) goes to
    /// them; the others are sorted by name and dealt out in turn to those who share them.
    sync(next) {
      const seen = new Set();
      loops = (Array.isArray(next) ? next : []).filter((l) => {
        if (!l || typeof l.name !== "string" || seen.has(l.name)) return false;
        seen.add(l.name);
        return true;
      });
      const byName = (x, y) => (x.name < y.name ? -1 : x.name > y.name ? 1 : 0);
      for (const a of people) a.loops = [];
      const shared = [];
      for (const l of [...loops].sort(byName)) (byId(l.employee)?.loops || shared).push(l);
      shared.forEach((l, i) => people[i % LOOP_STAFF].loops.push(l));
      for (const a of people) a.stage = stageFor(a);
      refreshStates();
      for (const a of people) showStage(a);
    },
    /// Takes `/office/state`'s `work`: the tasks under way and how far each is.
    setWork(next) {
      work = Array.isArray(next) ? next : [];
    },
    /// Takes `/office/state`'s `bots`: who of the colleagues is a Bot, and what it is doing.
    setBots(bots) {
      const seated = Array.isArray(bots) ? bots : [];
      for (const a of people) a.bot = seated.find((b) => b && b.office_id === a.name) || null;
      refreshStates();
    },
    /// Applies the user's names (`/office/state`'s `names`, by id); a missing one keeps the default.
    rename(names) {
      for (const a of people) {
        const n = names && typeof names[a.name] === "string" ? names[a.name].trim() : "";
        a.title = n || a.persona.name;
        a.first = n ? n.split(/\s+/)[0] : a.persona.first;
      }
    },
    /// Keeps the tags readable from `distance` metres away.
    seenFrom(distance) {
      const k = Math.max(1, Math.min(1.5, distance / 24));
      if (Math.abs(k - far) < 0.02) return;
      far = k;
      people.forEach(scaleLabel);
    },
    tick(dt, tt) {
      clock += dt;
      refreshStates();
      stepPairs();
      stepStandup(dt);
      stepErrands(dt);
      stepTalk(dt);
      for (const a of people) update(a, dt, tt);
      paintScreens(tt);
    },
    /// Where to look from (over the shoulder) and at to read the monitor of a colleague at their
    /// desk, as `{from, at}`; null while they are away.
    deskView(name) {
      const a = byId(name);
      if (!a || a.errand || !atSeat(a)) return null;
      const c = Math.cos(a.faceYaw), s = Math.sin(a.faceYaw);
      const place = (x, y, z) => [a.seat.x + x * c + z * s, y, a.seat.z - x * s + z * c];
      return { from: place(MONITOR.x - 0.95, 1.95, 0.75), at: place(MONITOR.x + 0.22, MONITOR.y, MONITOR.z + 0.1) };
    },
    /// Test hooks: what each monitor and the board show.
    screens() {
      return people.map((a) => ({ name: a.name, ...(taskOf(a) || { state: "idle", title: "" }) }));
    },
    board: boardRows,
    tv: underWay,
    /// The group holding the desks and chairs (hit-testing hides people behind it).
    furnitureGroup() {
      return furniture;
    },
    /// The colleague whose person contains `object3D` (e.g. a raycast hit), or null.
    agentAt(object3D) {
      for (let o = object3D; o; o = o.parent) if (o.userData && o.userData.agent) return byId(o.userData.agent);
      return null;
    },
    pickables() {
      return people.map((a) => a.group);
    },
    /// Highlights the name tags of exactly `names` (hover and selection).
    setHighlight(names) {
      const set = new Set(names);
      for (const a of people) {
        const hi = set.has(a.name);
        if (hi !== !!a.hi) {
          a.hi = hi;
          scaleLabel(a);
        }
      }
    },
    positionOf(name) {
      const a = byId(name);
      return a ? [a.group.position.x, a.group.position.y, a.group.position.z] : null;
    },
    employee(name) {
      const a = byId(name);
      return a ? view(a) : null;
    },
    employees() {
      return people.map(view);
    },
    /// A run was just started for the loop `loopName` (Run now, a chat command): its owner
    /// works now instead of waiting for the state feed to show the run.
    runRequested(loopName) {
      const a = ownerOf(loopName);
      if (!a || still) return;
      a.pendingUntil = clock + PENDING_RUN_S;
      a.pendingLoop = loopName;
    },
    /// What a new set of colleagues must know that the state feed does not say: runs just asked
    /// for, and how long everyone stays at their desk after a reset.
    handOver() {
      return { settle: settledUntil - clock, runs: people.filter((a) => a.pendingUntil > clock).map((a) => ({ name: a.name, left: a.pendingUntil - clock, loop: a.pendingLoop })) };
    },
    takeOver({ settle, runs }) {
      settledUntil = clock + settle;
      for (const { name, left, loop } of runs) Object.assign(byId(name), { pendingUntil: clock + left, pendingLoop: loop });
      refreshStates();
    },
    /// The chat started (`busy`) or finished answering. Priya takes it, wherever she is; `name`
    /// (tests) picks someone else.
    chatBusy(isBusy, name) {
      if (isBusy) {
        if (chatter) return;
        chatter = byId(name) || people[CHAT];
        chatter.chat = true;
      } else if (chatter) {
        chatter.chat = false;
        chatter.pendingUntil = Math.max(chatter.pendingUntil, clock + MIN_DESK_S);
        chatter.pendingLoop = null;
        chatter = null;
      }
      refreshStates();
    },
    /// A chat tool call is running: someone is on it even if the start event was missed.
    toolRequested() {
      if (!chatter) this.chatBusy(true);
    },
    /// The user sends `name` on a break (`coffee` or `read`), at any hour. False when they are
    /// busy, already away, or the scene is still (reduced motion).
    sendTo(name, kind) {
      const a = byId(name);
      if (still || !a || busy(a) || a.errand || !STOPS[kind]) return false;
      const s = freeStops(kind, a);
      if (!s.length) return false;
      if (talking(a)) endTalk();
      return startErrand(a, kind, s[0], { user: true });
    },
    /// The user calls `name` back to their desk.
    callBack(name) {
      const a = byId(name);
      if (!a || !a.errand || a.errand.phase === "back") return false;
      leaveStandup(a);
      backToDesk(a);
      return true;
    },
    /// The user has `name` talk with `otherName` about `topic` (free text, or a random everyday
    /// topic when empty). The other walks over if they are not already close. False when either is busy.
    chatWith(name, otherName, topic) {
      const a = byId(name), b = byId(otherName);
      const ok = (x) => x && !busy(x) && (!x.errand || x.errand.phase === "in");
      if (still || !ok(a) || !ok(b) || a === b) return false;
      const pa = a.group.position, pb = b.group.position, apart = dist(a, b) > 3.2;
      const spot = apart ? meet(atSeat(b) ? leaveSeat(b) : [pb.x, pb.z], [pa.x, pa.z]) : null;
      // Nothing changes when there is nowhere to meet.
      if (apart && !spot) return false;
      endTalk();
      leaveStandup(a);
      leaveStandup(b);
      const text = String(topic || "").trim().slice(0, 60) || strings[HUMAN_TOPICS[Math.floor(R() * HUMAN_TOPICS.length)]] || "";
      if (apart) {
        if (b.errand) b.errand = null;
        startErrand(b, "visit", { x: spot.at[0], z: spot.at[1], fx: pa.x, fz: pa.z, pose: "stand", kind: "visit" }, { stay: Infinity, with: a, user: true });
      }
      talk = { a, b, t: 0, turn: 0, speaker: a, topic: text, line: 0 };
      say(a, b);
      return true;
    },
    /// Ends every conversation, stand-up and errand: everyone walks back to their desk, and nobody
    /// sets off again for a while.
    everyoneHome() {
      endTalk();
      endStandup();
      settledUntil = clock + SETTLE_S;
      for (const a of people) if (a.errand && a.errand.phase !== "back") backToDesk(a);
    },
    stageOf(name) {
      const a = byId(name);
      return a && a.stage ? { ...a.stage, visible: a.pill.visible } : null;
    },
    /// Test hook: who is where and what they are doing.
    debug() {
      return people.map((a) => ({
        name: a.name,
        title: a.title,
        state: a.state,
        x: Math.round(a.group.position.x * 100) / 100,
        z: Math.round(a.group.position.z * 100) / 100,
        seated: a.sit > 0.5,
        walking: a.path.length > 0,
        at: a.errand ? (a.errand.phase === "in" ? a.errand.kind : "walking") : atSeat(a) ? "desk" : "walking",
        away: a.errand ? a.errand.kind : null,
        with: a.errand && a.errand.with ? a.errand.with.name : null,
        loops: a.loops.map((l) => l.name),
        chat: a.chat,
        bot: a.bot ? a.bot.id : null,
        talking: talking(a),
        standup: !!standup && standup.members.includes(a),
        said: a.said,
      }));
    },
    /// The viewer's hour of day (fractional): lunch is 12:00-13:30.
    setHour(h) {
      if (Number.isFinite(h)) hour = h;
    },
    /// Test hook: send the first free colleague on an errand of `kind` now.
    visitNow(kind) {
      if (still || !STOPS[kind]) return false;
      const a = people.find((x) => free(x) && freeStops(kind, x).length);
      if (!a) return false;
      return startErrand(a, kind, freeStops(kind, a)[0]);
    },
    /// Test hook: start a conversation between two free colleagues close to each other now.
    talkNow() {
      endTalk();
      return startTalk();
    },
    /// Test hook: call the stand-up now.
    standupNow() {
      if (still) return false;
      endStandup();
      return startStandup();
    },
    get overflow() {
      return 0;
    },
  };
}
