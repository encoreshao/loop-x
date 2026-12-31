// Entry module for the Office view: checks WebGL (falling back to the List view
// with a note), mounts the renderer in #office, builds the office floor, runs the render loop
// and seats the colleagues, dealing them the loops of `/office/state`. Test
// hooks in the URL hash: `h=<hour>` overrides the viewer's clock (lunch is 12:00-13:30), `sel=E1`
// opens a colleague, `style=<id>` picks a style for this page only, `left`/`right`/`in` pick a camera (e.g. `#left&h=12.5`), `quiet` stops the
// colleagues' own routines (errands, stand-ups, chats) so a check sees only what it drives. Hovering a person highlights their name tag; clicking
// one (or `select(name)`) opens the details panel and eases the camera to them,
// clicking empty space or pressing Escape releases it. `window.__office` exposes
// `debug()` (where everyone is), `setLoops(loops)` and `setBots(bots)` (draw these states instead),
// `overflow`, `syncs`, and the test hooks `select(name|null)`, `selected()`,
// `hover()`, `panelOpen()`, `stageOf(name)`, `screenOf(name)`, `focus()`, `camera()`, `screens()`
// `board()` and `tv()` (what the displays show), `setWork(work)`, `focusBoard("board"|"tv")`, `look([x,y,z], [x,y,z])`, `style()`, `setStyle(id)`, `plan()` and `dispose()`. The state
// stays live (live.js); `#stale=<ms>` and `#poll=<ms>` in the hash shorten its timers
// for tests.
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";

// Sibling modules get this module's ?v= cache-buster too.
const V = new URL(import.meta.url).search;
const root = document.getElementById("office");

function readStrings() {
  try {
    return JSON.parse(document.getElementById("office-i18n").textContent) || {};
  } catch {
    return {};
  }
}
const strings = readStrings();

function webglAvailable() {
  try {
    const gl = document.createElement("canvas").getContext("webgl2") || document.createElement("canvas").getContext("webgl");
    // Release the probe at once: browsers cap the number of live contexts.
    if (gl) gl.getExtension("WEBGL_lose_context")?.loseContext();
    return !!gl;
  } catch {
    return false;
  }
}

/// Hides the office and shows the server-rendered Dashboard link with a one-line note. The
/// `loop_mode` cookie is left alone, so a browser with WebGL still gets the office.
function showList(key = "no_webgl") {
  if (root) root.hidden = true;
  const list = document.getElementById("office-list");
  if (!list) return;
  if (!list.querySelector(".office-note")) {
    const note = document.createElement("p");
    note.className = "office-note";
    note.setAttribute("role", "status");
    note.textContent = strings[key] || "";
    list.prepend(note);
  }
  list.hidden = false;
}

/// `{camera, hour, select}` from the URL hash, e.g. `#left&h=23` or `#sel=E1`.
function hashHooks() {
  const parts = location.hash.replace(/^#/, "").split("&");
  const camera = ["left", "right", "in"].find((c) => parts.includes(c)) || null;
  const h = parts.map((p) => p.match(/^h=([\d.]+)$/)).find(Boolean);
  const num = (key) => {
    const m = parts.map((p) => p.match(new RegExp("^" + key + "=(\\d+)$"))).find(Boolean);
    return m ? Number(m[1]) : null;
  };
  // Floors keep a stray hash from hammering the server.
  const floor = (v, min) => (v === null ? null : Math.max(min, v));
  const sel = parts.map((p) => p.match(/^sel=(E[1-5])$/)).find(Boolean);
  const style = parts.map((p) => p.match(/^style=([a-z]+)$/)).find(Boolean);
  return { camera, style: style ? style[1] : null, quiet: parts.includes("quiet"), select: sel ? sel[1] : null, hour: h ? Number(h[1]) : null, staleMs: floor(num("stale"), 1000), pollMs: floor(num("poll"), 250), toastMs: floor(num("toast"), 500) };
}

/// An AbortSignal that fires after `ms` (older browsers lack `AbortSignal.timeout`).
function timeoutSignal(ms) {
  if (typeof AbortSignal !== "undefined" && AbortSignal.timeout) return AbortSignal.timeout(ms);
  const c = new AbortController();
  setTimeout(() => c.abort(), ms);
  return c.signal;
}

/// Frees everything under `root`: shapes, materials, textures, shadow maps.
function disposeTree(root) {
  root.traverse((o) => {
    if (o.geometry) o.geometry.dispose();
    // Lights and instanced plants hold memory of their own.
    if (o.isLight || o.isInstancedMesh) o.dispose();
    const mats = Array.isArray(o.material) ? o.material : o.material ? [o.material] : [];
    for (const m of mats) {
      for (const v of Object.values(m)) if (v && v.isTexture) v.dispose();
      m.dispose();
    }
  });
}

async function main() {
  if (!root) return;
  if (!webglAvailable()) {
    showList();
    return;
  }
  // The system's Reduce Motion setting freezes the office, unless the viewer chose to animate it anyway.
  const systemStill = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const forceMotion = (() => {
    try {
      return localStorage.getItem("loopx_office_motion") === "1";
    } catch {
      return false;
    }
  })();
  const reducedMotion = systemStill && !forceMotion;
  const [{ buildWorld, buildLights, freezeStatic }, { createAgents }, { createPanel }, { startLive }, { diffLoops }, { createToasts }, { createDisplay }, { buildLandscape }, { createBar }, { STYLES, savedStyle, keepStyle, loadStyle }, { planOf, boundsOf }] = await Promise.all([
    import("./world.js" + V),
    import("./agents.js" + V),
    import("./panel.js" + V),
    import("./live.js" + V),
    import("./notices.js" + V),
    import("./toasts.js" + V),
    import("./screens.js" + V),
    import("./landscape.js" + V),
    import("./bar.js" + V),
    import("./styles.js" + V),
    import("./floor.js" + V),
  ]);
  const hooks = hashHooks();
  // Riverside stands in for a saved style that cannot be loaded or built.
  const wantedStyle = STYLES.includes(hooks.style) ? hooks.style : savedStyle();
  let styleFailed = false;
  const elseRiverside = (e) => {
    if (styleFailed || wantedStyle === STYLES[0]) throw e;
    console.error(e);
    styleFailed = true;
    return loadStyle(STYLES[0]);
  };
  const firstStyle = await loadStyle(wantedStyle).catch(elseRiverside);

  let renderer;
  try {
    renderer = new THREE.WebGLRenderer({ antialias: true });
  } catch {
    showList();
    return;
  }
  const size = () => [Math.max(1, root.clientWidth), Math.max(1, root.clientHeight)];
  const [w0, h0] = size();
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  renderer.setSize(w0, h0);
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = THREE.PCFSoftShadowMap;
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  const canvas = renderer.domElement;
  canvas.setAttribute("role", "img");
  canvas.setAttribute("aria-label", strings.canvas_label || "");
  root.prepend(canvas);

  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(38, w0 / h0, 0.1, 1100);
  let stage = null;
  /// The style's opening view, `{from, at}`: the whole floor's width is in view, so a narrow window
  /// stands further off.
  function openingView(aspect) {
    const { at, dir, half, near } = stage.style.opening;
    const back = Math.max(37, Math.min(70, half / (Math.tan((19 * Math.PI) / 180) * aspect) + near));
    const look = new THREE.Vector3(...at);
    return { at: look, from: look.clone().addScaledVector(new THREE.Vector3(...dir).normalize(), back) };
  }
  const controls = new OrbitControls(camera, canvas);
  controls.enableDamping = true;
  controls.maxPolarAngle = Math.PI / 2.05;
  // Dragging the view slides it across the office (right-drag or two fingers turns it).
  controls.screenSpacePanning = true;
  controls.mouseButtons = { LEFT: THREE.MOUSE.PAN, MIDDLE: THREE.MOUSE.DOLLY, RIGHT: THREE.MOUSE.ROTATE };
  controls.touches = { ONE: THREE.TOUCH.PAN, TWO: THREE.TOUCH.DOLLY_ROTATE };
  controls.minDistance = 1.5;
  controls.maxDistance = 72;

  /// Builds a style: its building, scenery, light and people in one group, with nothing of it on
  /// screen yet. Throws, having freed what was built, when any of it fails.
  function buildStage(style) {
    const root = new THREE.Group(), board = createDisplay(THREE, 1280, 716), tv = createDisplay(THREE, 1280, 716);
    let environment = null;
    try {
      const plan = planOf(style);
      environment = buildLights(root, THREE, renderer, style.lights);
      const handles = buildWorld(root, THREE, style, { strings, board: board.material, tv: tv.material });
      const landscape = buildLandscape(root, THREE, style);
      // Nothing in the room moves but the clock's hands.
      freezeStatic(root, handles.hands);
      const world = [...root.children];
      const agents = createAgents({ THREE, scene: root, style, plan, strings, board, tv, reducedMotion, ambient: !hooks.quiet });
      return { style, plan, root, environment, handles, landscape, world, agents };
    } catch (e) {
      disposeTree(root);
      if (environment) environment.dispose();
      for (const { material } of [board, tv]) {
        material.map.dispose();
        material.dispose();
      }
      throw e;
    }
  }
  function showStage(next) {
    stage = next;
    ({ agents, handles, landscape } = next);
    scene.add(next.root);
    scene.environment = next.environment.texture;
    scene.background = next.landscape.background;
    scene.fog = next.landscape.fog;
    boardAt = handles.board.getWorldPosition(new THREE.Vector3());
    tvAt = handles.tv.getWorldPosition(new THREE.Vector3());
    indoor = null;
    office.overflow = agents.overflow;
  }
  function freeStage(old) {
    scene.remove(old.root);
    disposeTree(old.root);
    old.environment.dispose();
  }
  let agents, handles, landscape, boardAt, tvAt, indoor = null;
  const office = (window.__office = Object.assign(window.__office || {}, { overflow: 0, syncs: 0 }));
  try {
    showStage(buildStage(firstStyle));
  } catch (e) {
    showStage(buildStage(await elseRiverside(e)));
  }
  {
    // `left`: the meeting room and the lounge; `right`: the kitchen and the studio; `in`: the desks.
    const corners = stage.style.corners || {}, { areas } = stage.style;
    const close = { left: corners.left || areas.meeting, right: corners.right || areas.kitchen, in: corners.in || areas.desks }[hooks.camera];
    const first = close ? { from: new THREE.Vector3(...close.from), at: new THREE.Vector3(...close.at) } : openingView(camera.aspect);
    camera.position.copy(first.from);
    controls.target.copy(first.at);
    controls.update();
  }
  // Shown while the server cannot be reached: what is drawn is the last state we got.
  const staleNote = document.createElement("p");
  staleNote.className = "office-stale";
  staleNote.setAttribute("role", "status");
  staleNote.textContent = strings.stale || "";
  staleNote.hidden = true;
  root.append(staleNote);
  let frame = 0, onScreen = true, disposed = false, lastFrame = 0, boostUntil = 0, wanted = 2;
  const clock = new THREE.Clock();
  let latest = [], selected = null, hovered = null, focusAnim = null;
  const csrf = () => (document.getElementById("office-csrf") || {}).value || "";
  root.tabIndex = -1;
  // Everything that waits for the user, and the one the control bar went to last.
  let needs = [], lastNeed = null, needAt = 0, bar = null, zoomTo = null;
  const panel = createPanel(root, strings, csrf(), {
    refresh: () => refresh(),
    onRun: (name) => name && agents.runRequested(name),
    people: () => agents.employees(),
    assign: (who, kind, arg) =>
      kind === "coffee" || kind === "read" ? agents.sendTo(who, kind) : kind === "back" ? agents.callBack(who) : agents.chatWith(who, arg.with, arg.topic),
    onClose: () => release(),
    pinned: () => needs.find((n) => n.id === lastNeed) || null,
  });
  // Runs starting, moving on a step, finishing, failing or waiting: bottom left. A click
  // opens the colleague who owns the loop.
  const toasts = createToasts(root, strings, {
    ttlMs: hooks.toastMs || 12000,
    onOpen: (loop) => {
      const who = agents.employees().find((e) => e.loops.some((l) => l.name === loop));
      if (who) select(who.name);
    },
  });
  const styleNotice = () => toasts.push({ loop: "office-style", kind: "failed", text: strings.style_failed || "" });
  if (styleFailed) styleNotice();
  let baseline = null;
  function show(loops) {
    latest = Array.isArray(loops) ? loops : [];
    for (const n of diffLoops(baseline, latest, strings)) toasts.push(n);
    baseline = latest;
    agents.sync(latest);
    panel.update(agents.employees());
    if (selected && !panel.isOpen) release();
    office.overflow = agents.overflow;
    office.syncs += 1;
    if (hooks.select && office.syncs === 1) select(hooks.select);
    requestRender();
  }
  async function fetchState() {
    const r = await fetch("/office/state", {
      credentials: "same-origin",
      headers: { Accept: "application/json" },
      signal: timeoutSignal(10000),
    });
    if (!r.ok) throw new Error("HTTP " + r.status);
    const { loops, names, bots, work, needs } = await r.json();
    // A 200 that is not a state feed counts as a failure: keep what is drawn.
    if (!Array.isArray(loops)) throw new Error("bad state feed");
    return { loops, names, bots, work, needs };
  }
  // Unchanged states are not redrawn: no panel flicker, nothing moves.
  let lastJson = null, last = {};
  /// Tells the colleagues what the server last said, apart from the automations (`show`).
  function brief(state) {
    agents.rename(state.names);
    agents.setBots(state.bots);
    agents.setWork(state.work);
  }
  function onState(state) {
    if (disposed) return;
    const json = JSON.stringify(state);
    if (json === lastJson) return;
    lastJson = json;
    last = state;
    brief(state);
    watchBots(Array.isArray(state.bots) && state.bots.length > 0);
    setNeeds(state.needs);
    show(state.loops);
  }
  function setNeeds(next) {
    needs = (Array.isArray(next) ? next : []).filter((n) => n && typeof n.id === "string");
    if (bar) bar.setNeeds(needs.length);
  }
  // No snapshot event tells of a Bot's reply, so with a Bot in the office the state is read more
  // often while someone can see it. A tick during a slow fetch is skipped: it would only ask for
  // another one right after it.
  const BOT_POLL_MS = 5000;
  let botPoll = null;
  function watchBots(on) {
    if (on === (botPoll !== null)) return;
    clearInterval(botPoll);
    botPoll = on ? setInterval(() => canRun() && !live.busy && live.refresh(), BOT_POLL_MS) : null;
  }
  /// After a panel action: refetch now, even if the state looks unchanged.
  const refresh = () => live.refresh();
  const live = startLive({
    fetchState,
    onState,
    onStale: () => (staleNote.hidden = false),
    onFresh: () => (staleNote.hidden = true),
    pollMs: hooks.pollMs || 30000,
    staleMs: hooks.staleMs || 60000,
  });
  // The first state must not wait for the stream or the poll.
  live.refresh();
  // A test override sticks until the server's own state next changes.
  office.setLoops = show;
  office.setBots = (bots) => {
    last = { ...last, bots };
    agents.setBots(bots);
    panel.update(agents.employees());
    requestRender();
  };
  let chatting = null;
  office.runRequested = (name) => agents.runRequested(name);
  office.toasts = () => toasts.items();
  // A question in the chat puts a random colleague to work until the answer is done; a tool
  // call during it keeps someone on it.
  const onChat = (ev) => {
    chatting = ev.detail && ev.detail.busy ? {} : null;
    agents.chatBusy(!!chatting);
    panel.update(agents.employees());
  };
  const onTool = () => {
    chatting ||= {};
    agents.toolRequested();
  };
  document.addEventListener("loopx:chat", onChat);
  document.addEventListener("loopx:tool", onTool);
  office.chatBusy = (busy, name) => {
    chatting = busy ? { name } : null;
    agents.chatBusy(busy, name);
    panel.update(agents.employees());
  };
  office.toolRequested = () => agents.toolRequested();
  office.talkNow = () => agents.talkNow();
  office.visitNow = (kind) => agents.visitNow(kind);
  office.standupNow = () => agents.standupNow();
  office.debug = () => agents.debug();

  // ---------- selection, hover and the camera ----------
  const FOCUS_MS = 600, FOCUS_DIST = 11, CHEST = 1.3;
  const ray = new THREE.Raycaster();
  const ndc = new THREE.Vector2();
  const isShown = (o) => {
    for (; o; o = o.parent) if (!o.visible) return false;
    return true;
  };
  /// The person under the pointer, or null. Furniture in front hides people behind it.
  function pick(ev) {
    const r = canvas.getBoundingClientRect();
    ndc.set(((ev.clientX - r.left) / r.width) * 2 - 1, -((ev.clientY - r.top) / r.height) * 2 + 1);
    ray.setFromCamera(ndc, camera);
    const mine = ray.intersectObjects(agents.pickables(), true).find((h) => !h.object.isLine && isShown(h.object));
    if (!mine) return null;
    const a = agents.agentAt(mine.object);
    for (const h of ray.intersectObjects(occluders(), true)) {
      if (h.distance >= mine.distance - 0.05) break;
      const o = h.object;
      if (o.isLine || o.isPoints || o.isSprite || !isShown(o) || agents.agentAt(o)) continue;
      const m = Array.isArray(o.material) ? o.material[0] : o.material;
      if (m && m.transparent && m.opacity < 0.6) continue;
      return null;
    }
    return a ? a.name : null;
  }
  /// The screen the ray of the last `pick` meets: the big one, the meeting room's board, or null.
  const onBoard = () => (ray.intersectObject(handles.tv).length ? TVSET : ray.intersectObject(handles.board).length ? BOARD : null);
  function highlight() {
    agents.setHighlight([hovered, selected].filter(Boolean));
    requestRender();
  }
  // What can hide a person from the pointer: the room's furniture, not the floor or the walls.
  function occluders() {
    if (!indoor) {
      const { x0, x1, z0, z1 } = boundsOf(stage.plan.outline), box = new THREE.Box3(), size = new THREE.Vector3();
      const room = new THREE.Box3(new THREE.Vector3(x0 - 0.2, 0.05, z0 - 0.2), new THREE.Vector3(x1 + 0.2, stage.style.height, z1 + 0.4));
      indoor = stage.world.filter((o) => {
        if (o.isLight || o.isSprite || o.isPoints || o.isLine) return false;
        box.setFromObject(o);
        box.getSize(size);
        return box.intersectsBox(room) && Math.max(size.x, size.y, size.z) < 12;
      });
      indoor.push(agents.furnitureGroup());
    }
    return indoor;
  }
  const chestOf = (name) => {
    const p = agents.positionOf(name);
    return p && new THREE.Vector3(p[0], p[1] + CHEST, p[2]);
  };
  // `home`: where the camera was before a close look, unless the viewer has moved it since.
  let home = null;
  const BOARD = "board", TVSET = "tv", BACK = "back";
  // The place `travel` is heading for.
  const PLACE = "place";
  let place = null;
  /// The point `offset` from the middle of a screen, in the screen's own frame.
  const facing = (screen, offset) => screen.localToWorld(new THREE.Vector3(...offset));
  /// Where the camera looks for `name`, `{at, from}`: over the shoulder at the monitor of someone
  /// at their desk, else at the person from the current side (no `from`).
  function viewOf(name) {
    if (name === BACK) return home && { at: home.at, from: home.from.clone() };
    if (name === PLACE) return { at: place.at, from: place.from.clone() };
    if (name === BOARD) return { at: boardAt, from: facing(handles.board, [0, -0.2, 4.9]) };
    if (name === TVSET) return { at: tvAt, from: facing(handles.tv, [0, 0.5, 4.6]) };
    const desk = agents.deskView(name);
    if (desk) return { at: new THREE.Vector3(...desk.at), from: new THREE.Vector3(...desk.from) };
    const at = chestOf(name);
    return at && { at, from: null };
  }
  function startFocus(name) {
    const v = viewOf(name);
    if (!v) return;
    zoomTo = null;
    if (v.from && !home && name !== PLACE) {
      // On the way to a place, that place is what to come back to, not the point in between.
      const heading = focusAnim && focusAnim.name === PLACE && !focusAnim.done;
      home = heading ? { at: place.at, from: place.from.clone() } : { at: controls.target.clone(), from: camera.position.clone() };
    }
    let dir;
    if (v.from) dir = v.from.sub(v.at);
    else {
      dir = camera.position.clone().sub(controls.target);
      dir.y = Math.max(dir.y, dir.length() * 0.35);
      dir.setLength(FOCUS_DIST);
    }
    focusAnim = {
      name, close: !!v.from, t0: clock.elapsedTime, fromT: controls.target.clone(), fromP: camera.position.clone(),
      dir, last: v.at.clone(), done: false,
    };
    if (reducedMotion) stepFocus(1e9);
  }
  function focusBoard(which = BOARD) {
    release();
    startFocus(which);
    requestRender();
  }
  const onEscape = (e) => {
    if (e.key === "Escape" && focusAnim && (focusAnim.name === BOARD || focusAnim.name === TVSET)) release();
  };
  document.addEventListener("keydown", onEscape);
  /// One frame of the ease; afterwards the camera just keeps pace with a walking person.
  function stepFocus(now) {
    const f = focusAnim;
    if (!f) return;
    const v = viewOf(f.name);
    if (!v) {
      focusAnim = null;
      return;
    }
    // They left their desk or came back to it.
    if (!!v.from !== f.close) return startFocus(f.name);
    const to = v.at;
    if (f.done && f.name === BACK) focusAnim = home = null;
    else if (f.done && f.name === PLACE) focusAnim = null;
    else if (f.done) {
      const d = to.clone().sub(f.last);
      controls.target.add(d);
      camera.position.add(d);
    } else {
      const u = Math.min(1, ((now - f.t0) * 1000) / FOCUS_MS);
      const e = u < 0.5 ? 2 * u * u : 1 - Math.pow(-2 * u + 2, 2) / 2;
      controls.target.lerpVectors(f.fromT, to, e);
      camera.position.lerpVectors(f.fromP, to.clone().add(f.dir), e);
      f.done = u >= 1;
    }
    f.last.copy(to);
  }
  /// Forgets what is left of a drag, which would push the camera past where it is sent.
  function dropInertia() {
    const damping = controls.enableDamping, at = controls.target.clone(), from = camera.position.clone();
    controls.enableDamping = false;
    controls.update();
    controls.enableDamping = damping;
    controls.target.copy(at);
    camera.position.copy(from);
  }
  /// Leaves whatever is being looked at for `from`, looking at `at`: the new place to come back to.
  function travel(from, at) {
    release();
    dropInertia();
    home = null;
    place = { from, at };
    startFocus(PLACE);
    requestRender();
  }
  /// The control bar's zoom: `factor` times the distance, eased. Several clicks add up.
  function zoom(factor) {
    const now = camera.position.distanceTo(controls.target);
    const within = (d) => Math.max(controls.minDistance, Math.min(controls.maxDistance, d));
    requestRender();
    // On the way somewhere: still go there, only nearer or further.
    if (focusAnim && !focusAnim.done) {
      focusAnim.dir.setLength(within(focusAnim.dir.length() * factor));
      return;
    }
    home = null;
    zoomTo = within((zoomTo ?? now) * factor);
    if (reducedMotion) stepZoom(1e9);
    requestRender();
  }
  function stepZoom(dt) {
    if (zoomTo === null) return;
    const dir = camera.position.clone().sub(controls.target), d = dir.length();
    const next = d + (zoomTo - d) * Math.min(1, dt * 11), there = Math.abs(zoomTo - next) < zoomTo * 0.002;
    camera.position.copy(controls.target).add(dir.setLength(there ? zoomTo : next));
    if (there) zoomTo = null;
    boostUntil = performance.now() + 100;
  }
  /// Back to how the Office opens: the first view, no card, everyone at their desk. Failures and
  /// approvals stay on screen, and nothing the user chose changes.
  function reset() {
    const { from, at } = openingView(camera.aspect);
    travel(from, at);
    agents.everyoneHome();
    toasts.dismissPassing();
  }
  /// Goes to the next item that waits for the user: its colleague's card opens on it. One that
  /// belongs to nobody opens on the Needs you page.
  function nextNeed() {
    if (!needs.length) return;
    // When the last one has been dealt with, the item now in its place is the next.
    const was = needs.findIndex((x) => x.id === lastNeed);
    needAt = (was < 0 ? needAt : was + 1) % needs.length;
    const n = needs[needAt];
    const who = n.loop && agents.employees().find((e) => e.loops.some((l) => l.name === n.loop));
    lastNeed = n.id;
    if (!who) {
      if (typeof n.href === "string" && n.href.startsWith("/needs-you#")) location.href = n.href;
      return;
    }
    select(who.name);
    panel.focusNeeds(n.href);
  }
  const AREAS = ["desks", "meeting", "kitchen", "studio", "lounge", "library"];
  function goArea(i) {
    const area = stage.style.areas[AREAS[i]];
    if (area) travel(new THREE.Vector3(...area.from), new THREE.Vector3(...area.at));
  }

  // ---------- switching the style ----------
  const FADE_MS = 200, LOAD_MS = 20000;
  const wait = (ms) => new Promise((done) => setTimeout(done, ms));
  let switching = false, styleWanted = null;
  /// Shows the office `id`: fades out, builds it, swaps it in and fades back. Everyone is at their
  /// desk with their current state. When it cannot be built the office on screen stays, with a
  /// notice. A choice made during a switch is taken up after it.
  async function setStyle(id, keep = true) {
    if (!STYLES.includes(id) || disposed) return;
    styleWanted = { id, keep };
    if (switching) return;
    switching = true;
    root.setAttribute("aria-busy", "true");
    while (styleWanted && !disposed) {
      const { id, keep } = styleWanted;
      styleWanted = null;
      if (id !== stage.style.id) {
        try {
          const style = await Promise.race([loadStyle(id), wait(LOAD_MS).then(() => Promise.reject(new Error(`office style ${id}: timed out`)))]);
          if (disposed) break;
          if (!reducedMotion) {
            canvas.style.transition = `opacity ${FADE_MS}ms ease`;
            canvas.style.opacity = "0";
            await wait(FADE_MS + 20);
          }
          if (disposed) break;
          swap(buildStage(style));
        } catch (e) {
          console.error(e);
          if (disposed) break;
          styleNotice();
          if (bar) bar.setStyle(stage.style.id);
          canvas.style.opacity = "";
          continue;
        }
      }
      toasts.clear("office-style");
      if (keep) keepStyle(id);
      if (bar) bar.setStyle(id);
      canvas.style.opacity = "";
    }
    switching = false;
    root.removeAttribute("aria-busy");
  }
  function swap(next) {
    // Whoever types in the chat keeps the focus; from the card that closes it goes to the office.
    const held = document.activeElement;
    release(!held || held === document.body || !!held.closest(".office-panel"));
    dropInertia();
    const old = stage;
    hovered = focusAnim = home = place = zoomTo = null;
    const news = old.agents.handOver();
    showStage(next);
    freeStage(old);
    brief(last);
    agents.sync(latest);
    if (chatting) agents.chatBusy(true, chatting.name);
    agents.takeOver(news);
    apply();
    const { from, at } = openingView(camera.aspect);
    camera.position.copy(from);
    controls.target.copy(at);
    panel.update(agents.employees());
    requestRender();
  }
  office.style = () => stage.style.id;
  office.setStyle = setStyle;
  office.plan = () => stage.plan;
  bar = createBar(root, { zoom, reset, area: goArea, next: nextNeed, style: (id) => setStyle(id), autoHelp: !hooks.quiet });
  if (bar) {
    bar.setNeeds(needs.length);
    bar.setStyle(stage.style.id);
  }
  controls.addEventListener("start", () => {
    zoomTo = null;
    // Grabbing the camera ends the ease; it still follows the person afterwards.
    if (focusAnim && !focusAnim.done) focusAnim.done = true;
  });
  function select(name) {
    const who = name == null ? null : agents.employee(name);
    if (!who) {
      release();
      return;
    }
    if (bar) bar.close();
    selected = who.name;
    panel.open(who);
    // Someone waiting on you: their card opens on what they wait for.
    if (who.state === "waiting") panel.focusNeeds();
    highlight();
    startFocus(who.name);
  }
  // The chat changed something (a loop ran, was switched, an approval went through).
  document.addEventListener("loopx:changed", refresh);
  document.querySelector("[data-office-chat-toggle]")?.addEventListener("click", () => document.getElementById("ai-panel-trigger")?.click());
  /// Drops the selection: closes the panel, stops following, leaves a close look and, if `refocus`,
  /// returns focus to the canvas container.
  function release(refocus = true) {
    const had = selected !== null;
    selected = null;
    focusAnim = null;
    if (home) startFocus(BACK);
    requestRender();
    panel.close();
    highlight();
    if (had && refocus) root.focus({ preventScroll: true });
  }
  let down = null, lastMove = 0;
  canvas.addEventListener("wheel", () => (home = zoomTo = null), { passive: true });
  canvas.addEventListener("pointerdown", (e) => {
    down = e.button === 0 ? { x: e.clientX, y: e.clientY } : null;
  });
  canvas.addEventListener("pointerup", (e) => {
    const d = down;
    down = null;
    if (!d) return;
    if (Math.hypot(e.clientX - d.x, e.clientY - d.y) > 5) {
      home = null;
      return;
    }
    const name = pick(e);
    if (name) select(name);
    else if (onBoard()) focusBoard(onBoard());
    else release();
  });
  canvas.addEventListener("pointermove", (e) => {
    if (e.buttons) return;
    const now = performance.now();
    if (now - lastMove < 50) return;
    lastMove = now;
    const name = pick(e);
    canvas.style.cursor = name || onBoard() ? "pointer" : "";
    if (name !== hovered) {
      hovered = name;
      highlight();
    }
  });
  canvas.addEventListener("pointerleave", () => {
    if (hovered) {
      hovered = null;
      canvas.style.cursor = "";
      highlight();
    }
  });
  office.select = select;
  office.selected = () => selected;
  office.hover = () => hovered;
  office.panelOpen = () => panel.isOpen;
  office.stageOf = (name) => agents.stageOf(name);
  office.screenOf = (name) => {
    const p = agents.positionOf(name);
    if (!p) return null;
    const v = new THREE.Vector3(p[0], p[1] + 1.2, p[2]).project(camera);
    const r = canvas.getBoundingClientRect();
    return { x: r.left + ((v.x + 1) / 2) * r.width, y: r.top + ((1 - v.y) / 2) * r.height };
  };
  office.screens = () => agents.screens();
  office.board = () => agents.board();
  office.tv = () => agents.tv();
  office.setWork = (work) => {
    agents.setWork(work);
    requestRender();
  };
  office.focusBoard = focusBoard;
  office.reset = reset;
  office.zoom = zoom;
  office.area = (key) => goArea(AREAS.indexOf(key));
  office.nextNeed = nextNeed;
  office.setNeeds = setNeeds;
  office.look = (from, at) => {
    camera.position.set(...from);
    controls.target.set(...at);
    requestRender();
  };
  office.camera = () => ({ position: camera.position.toArray(), target: controls.target.toArray(), distance: camera.position.distanceTo(controls.target) });
  /// Test hook: what the last frame cost to draw, and what is held in graphics memory.
  office.cost = () => ({ triangles: renderer.info.render.triangles, calls: renderer.info.render.calls, ...renderer.info.memory });
  office.focus = () => {
    const p = selected && chestOf(selected);
    return p ? { target: controls.target.toArray(), person: p.toArray() } : null;
  };
  const apply = () => {
    const now = new Date();
    const hour = hooks.hour ?? now.getHours() + now.getMinutes() / 60;
    agents.setHour(hour);
    handles.setTime(hour);
    requestRender();
  };
  apply();
  const timer = setInterval(apply, 30000);
  if (systemStill) {
    const group = document.createElement("div");
    group.className = "office-tod office-motion";
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = strings.animate || "";
    b.title = strings.animate_hint || "";
    b.setAttribute("aria-pressed", String(forceMotion));
    b.addEventListener("click", () => {
      try {
        if (forceMotion) localStorage.removeItem("loopx_office_motion");
        else localStorage.setItem("loopx_office_motion", "1");
      } catch {}
      location.reload();
    });
    group.append(b);
    root.append(group);
  }

  const resize = () => {
    const [w, h] = size();
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
    renderer.setSize(w, h);
    requestRender();
  };
  const resizer = new ResizeObserver(resize);
  resizer.observe(root);

  // Render only while the document and the office are both visible, at most 30 times a
  // second (uncapped while the camera is being moved), and only on demand under reduced
  // motion. `office.frames` counts the frames drawn.
  const FRAME_MS = 28;
  office.frames = 0;
  controls.addEventListener("change", () => {
    boostUntil = performance.now() + 250;
    requestRender();
  });
  if (reducedMotion) controls.enableDamping = false;
  /// Keeps the view's centre inside the office (the camera moves with it).
  function keepInside() {
    const PAN_LIMIT = { yMin: 0, yMax: 4, ...stage.style.pan };
    const t = controls.target, clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
    const x = clamp(t.x, PAN_LIMIT.x0, PAN_LIMIT.x1), y = clamp(t.y, PAN_LIMIT.yMin, PAN_LIMIT.yMax), z = clamp(t.z, PAN_LIMIT.z0, PAN_LIMIT.z1);
    if (x === t.x && y === t.y && z === t.z) return;
    camera.position.x += x - t.x;
    camera.position.y += y - t.y;
    camera.position.z += z - t.z;
    t.set(x, y, z);
  }
  /// Moves the near plane out with the camera. Depth is only as fine as the near plane is far, so
  /// a fixed close one makes layers a few millimetres apart (a screen on its panel) flicker from
  /// across the room.
  function fitDepth() {
    const near = Math.max(0.1, camera.position.distanceTo(controls.target) * 0.05);
    if (Math.abs(near - camera.near) < camera.near * 0.02) return;
    camera.near = near;
    camera.updateProjectionMatrix();
  }
  function canRun() {
    return !disposed && onScreen && !document.hidden;
  }
  function schedule() {
    if (!frame && canRun()) frame = requestAnimationFrame(loop);
  }
  /// Under reduced motion nothing animates on its own: draw two frames (one to apply the
  /// change, one to settle) whenever something changes. Otherwise the loop is running anyway.
  function requestRender() {
    wanted = 2;
    schedule();
  }
  function loop(now) {
    frame = 0;
    if (!canRun()) return;
    if (!reducedMotion) {
      schedule();
      if (now - lastFrame < FRAME_MS && now > boostUntil) return;
    } else if (--wanted > 0) {
      schedule();
    }
    lastFrame = now;
    const dt = Math.min(clock.getDelta(), 0.1);
    agents.seenFrom(camera.position.distanceTo(controls.target));
    agents.tick(dt, clock.elapsedTime);
    if (!reducedMotion) landscape.tick(clock.elapsedTime);
    stepFocus(clock.elapsedTime);
    stepZoom(dt);
    controls.update();
    keepInside();
    fitDepth();
    renderer.render(scene, camera);
    office.frames += 1;
    if (!office.ready) office.ready = true;
  }
  function sync() {
    if (canRun()) {
      if (!frame) clock.getDelta();
      requestRender();
    } else if (frame) {
      cancelAnimationFrame(frame);
      frame = 0;
    }
  }
  const seen = new IntersectionObserver((entries) => {
    onScreen = entries.some((e) => e.isIntersecting);
    sync();
  });
  seen.observe(root);
  document.addEventListener("visibilitychange", sync);

  function dispose() {
    if (disposed) return;
    disposed = true;
    sync();
    clearInterval(timer);
    clearInterval(botPoll);
    live.stop();
    panel.close();
    if (bar) bar.dispose();
    toasts.dispose();
    seen.disconnect();
    resizer.disconnect();
    document.removeEventListener("visibilitychange", sync);
    document.removeEventListener("keydown", onEscape);
    document.removeEventListener("loopx:chat", onChat);
    document.removeEventListener("loopx:tool", onTool);
    controls.dispose();
    freeStage(stage);
    renderer.dispose();
  }
  canvas.addEventListener("webglcontextlost", (e) => {
    e.preventDefault();
    dispose();
    showList("context_lost");
  });
  office.dispose = dispose;
  addEventListener("pagehide", dispose);
  // Back/forward cache: the scene was disposed on pagehide, so rebuild it.
  addEventListener("pageshow", (e) => {
    if (e.persisted && disposed) location.reload();
  });
  sync();
}

main().catch((err) => {
  console.error(err);
  showList("load_failed");
});
