#!/usr/bin/env bash
# Checks the Office's styles. For each one: every colleague's seat and every stop is on the floor and
# clear of furniture (but for what it sits on), a route joins every pair of them through no wall or
# furniture, it draws within its budget, and the test hooks work. Then switching: by clicking a
# card, twice in a row, with a card open and the chat answering, every style three times without holding more
# memory, across a reload, under reduced motion, and to a style that fails to load.
#
# Usage: tests/office/styles_check.sh [out-dir] [port]
# Screenshots are kept in out-dir (default: a fresh temp dir, printed at the end).
set -euo pipefail

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="${1:-$(mktemp -d)}"
PORT="${2:-18446}"
mkdir -p "$OUT"

LOG="$OUT/sandbox.log"
"$REPO/tests/office/sandbox.sh" "$PORT" > "$LOG" 2>&1 &
SANDBOX_PID=$!
cleanup() {
  kill "$SANDBOX_PID" 2>/dev/null || true
  wait "$SANDBOX_PID" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

for _ in $(seq 1 600); do
  grep -q '^OFFICE_URL=' "$LOG" 2>/dev/null && break
  kill -0 "$SANDBOX_PID" 2>/dev/null || { cat "$LOG" >&2; echo "FAIL: sandbox exited" >&2; exit 1; }
  sleep 0.5
done
OFFICE_URL="$(grep '^OFFICE_URL=' "$LOG" | head -1 | cut -d= -f2-)"
[ -n "$OFFICE_URL" ] || { cat "$LOG" >&2; echo "FAIL: sandbox did not start" >&2; exit 1; }

cat > "$OUT/check.py" <<'PY'
import json, sys
sys.path.insert(0, sys.argv[1])
from cdp import Chrome

url, out, part = sys.argv[2:5]
STYLES = ["riverside", "orchard", "campus", "skyline", "greenhouse", "loft", "kyoto"]
AREAS = ["desks", "meeting", "kitchen", "studio", "lounge", "library"]
# What Riverside may cost to draw; the others may use 1.25 times what it measured with the new
# equipment (787,014 triangles, 626 calls).
TRIANGLES, CALLS = 983_767, 782
fails = []

def ok(label, cond, more=""):
    if not cond:
        fails.append(f"{label} {more}")
    print(("ok   " if cond else "FAIL ") + label, more if not cond else "")

PLAN = """(() => {
  const plan = window.__office.plan(), bad = [], places = [];
  const inside = (x, z) => {
    let odd = false;
    const p = plan.outline;
    for (let i = 0, j = p.length - 1; i < p.length; j = i++) {
      const [ax, az] = p[j], [bx, bz] = p[i], dx = bx - ax, dz = bz - az;
      const t = Math.max(0, Math.min(1, ((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz)));
      if (Math.hypot(x - ax - dx * t, z - az - dz * t) < 1e-3) return true;
      if (az > z !== bz > z && x < ax + ((z - az) / dz) * dx) odd = !odd;
    }
    return odd;
  };
  const hit = (x, z, own) => plan.obstacles.find((o) => !(o[3] && own.includes(o[3])) && Math.hypot(x - o[0], z - o[1]) < o[2] - 1e-6);
  const check = (n, x, z, on) => {
    if (!inside(x, z)) bad.push(n + " is off the floor");
    if (hit(x, z, [on])) bad.push(n + " stands in furniture");
  };
  plan.seats.forEach((s, i) => {
    if (!s) return bad.push("no seat " + i);
    const back = [s.x + Math.sin(s.turn), s.z + Math.cos(s.turn)], pair = plan.pairSpot(s);
    check("seat " + i, s.x, s.z);
    check("behind seat " + i, ...back);
    check("beside seat " + i, pair.x, pair.z);
    places.push(["seat" + i, back], ["pair" + i, [pair.x, pair.z]]);
  });
  for (const kind of ["coffee", "water", "fridge", "print", "read", "sofa", "phone", "whiteboard", "studio", "window", "collab", "lunch", "standup"]) {
    const list = plan.stops[kind] || [];
    if (list.length < (kind === "standup" ? 5 : 1)) bad.push("too few places for " + kind);
    list.forEach(([x, z, , , , , on], i) => {
      check(kind + i, x, z, on);
      places.push([kind + i, [x, z], on]);
    });
  }
  let routes = 0;
  for (const [a, from, off] of places) for (const [b, to, on] of places) {
    if (a === b) continue;
    routes++;
    const way = plan.route(from, to, on);
    if (!way) { bad.push(`no way from ${a} to ${b}`); continue; }
    let at = from;
    walk: for (const p of way) {
      const n = Math.max(1, Math.ceil(Math.hypot(p[0] - at[0], p[1] - at[1]) / 0.05));
      for (let i = 0; i <= n; i++) {
        const x = at[0] + ((p[0] - at[0]) * i) / n, z = at[1] + ((p[1] - at[1]) * i) / n;
        if (!inside(x, z) || hit(x, z, [off, on])) { bad.push(`${a} to ${b} goes through something at ${x.toFixed(1)},${z.toFixed(1)}`); break walk; }
      }
      at = p;
    }
  }
  // Everyone can walk over to everyone for a chat.
  for (const a of plan.seats) for (const b of plan.seats) {
    if (a === b) continue;
    const met = plan.meet([b.x + Math.sin(b.turn), b.z + Math.cos(b.turn)], [a.x, a.z]);
    if (!met) bad.push(`E${b.who + 1} cannot come to E${a.who + 1}`);
    else check(`E${b.who + 1} talking with E${a.who + 1}`, ...met.at);
  }
  return { routes, bad: bad.slice(0, 12), nowhere: plan.route(from0(), [900, 900]) };
  function from0() { return places[0][1]; }
})()"""

def ready(c, hash="", path="/office"):
    c.goto("about:blank")
    c.goto(f"{url}{path}#h=10&quiet{hash}")
    c.wait_for("window.__office && window.__office.ready && window.__office.syncs > 0")

def style(c):
    return c.evaluate("window.__office.style()")

def settled(c, want):
    c.wait_for(f"window.__office.style() === '{want}' && !document.getElementById('office').hasAttribute('aria-busy')", timeout=20)

def pick(c, want):
    c.evaluate("document.querySelector(\".office-bar [data-act='styles']\").click()")
    c.evaluate(f"document.querySelector(\".office-styles [data-style='{want}']\").click()")

LOOP = {"name": "one", "title": "One", "enabled": True, "state": "working", "reason": "", "last_run": None, "next_run": "", "history": [], "run_now_url": "",
        "toggle_url": "", "pending_approvals": 0, "needs_you": []}

def still(c):
    for s in part.split(","):
        ready(c, f"&style={s}")
        ok(f"{s}: shown", style(c) == s)
        r = c.evaluate(PLAN)
        ok(f"{s}: places and {r['routes']} routes", not r["bad"] and r["routes"] > 1500, r["bad"])
        ok(f"{s}: says when there is no way", r["nowhere"] is None)
        c.pump(0.5)
        cost = c.evaluate("window.__office.cost()")
        ok(f"{s}: cheap enough to draw", cost["triangles"] <= TRIANGLES and cost["calls"] <= CALLS, cost)
        c.screenshot(f"{out}/{s}.png")
        home = c.evaluate("window.__office.camera().position")
        for a in AREAS:
            c.evaluate(f"window.__office.area('{a}')")
            c.pump(0.3)
            c.screenshot(f"{out}/{s}-{a}.png")
        for board in ["tv", "board"]:
            c.evaluate(f"window.__office.focusBoard('{board}')")
            c.pump(0.3)
            c.screenshot(f"{out}/{s}-{board}.png")
        c.evaluate("window.__office.select('E1')")
        c.pump(0.3)
        c.screenshot(f"{out}/{s}-desk.png")
        c.evaluate("window.__office.reset()")
        c.pump(0.3)
        ok(f"{s}: reset", max(abs(a - b) for a, b in zip(home, c.evaluate("window.__office.camera().position"))) < 0.01)
    if "riverside" not in part:
        ok("no errors, still", not c.errors, c.errors)
        return
    # No fade under reduced motion, and a style from the address is not remembered.
    ok("the address does not change the saved style", c.evaluate("localStorage.getItem('loopx_office_style')") is None)
    pick(c, "orchard")
    ok("reduced motion: no fade", c.evaluate("getComputedStyle(document.querySelector('#office canvas')).opacity") == "1")
    settled(c, "orchard")
    # A saved style nobody knows is Riverside.
    c.evaluate("localStorage.setItem('loopx_office_style', 'atlantis')")
    ready(c)
    ok("an unknown saved style is Riverside", style(c) == "riverside")
    ok("no errors, still", not c.errors, c.errors)

def moving(c):
    ready(c)
    c.evaluate(f"window.__office.setLoops([{json.dumps(LOOP)}]); window.__office.chatBusy(true); window.__office.select('E1')")
    pick(c, "orchard")
    settled(c, "orchard")
    c.pump(0.4)
    d = {p["name"]: p for p in c.evaluate("window.__office.debug()")}
    ok("clicking a card switches", style(c) == "orchard")
    ok("the card that was open closes", not c.evaluate("window.__office.panelOpen()"))
    ok("work goes on after a switch", d["E1"]["state"] == "working" and d["E1"]["loops"] == ["one"], d["E1"])
    ok("the chat is still being answered", d["E5"]["chat"] and d["E5"]["state"] == "working", d["E5"])
    ok("everyone is at their desk", all(p["at"] == "desk" for p in d.values()))
    ok("the card is marked", c.evaluate("document.querySelector(\".office-styles [aria-pressed='true']\").dataset.style") == "orchard")
    ok("the picture is back", c.evaluate("getComputedStyle(document.querySelector('#office canvas')).opacity") != "0")
    c.evaluate("window.__office.chatBusy(false); window.__office.setLoops([" + json.dumps({**LOOP, "state": "idle"}) + "])")
    c.pump(4)
    # A run just asked for, and typing in the chat, both survive a switch.
    c.evaluate("window.__office.select('E1'); window.__office.runRequested('one')")
    c.evaluate("window.__office.setStyle('campus'); document.querySelector('#ai-panel textarea').focus()")
    settled(c, "campus")
    ok("typing in the chat goes on", c.evaluate("document.activeElement.matches('#ai-panel textarea')"))
    ok("a run just asked for goes on", c.evaluate("window.__office.debug()")[0]["state"] == "working")
    c.evaluate("document.activeElement.blur(); document.body.dispatchEvent(new KeyboardEvent('keydown', {key: 's', bubbles: true}))")
    ok("the S key opens the styles, ready for keys", c.evaluate("document.activeElement.dataset.style") == "campus")
    # The last of two quick choices wins.
    c.evaluate("window.__office.setStyle('riverside'); window.__office.setStyle('campus')")
    settled(c, "campus")
    c.pump(0.5)
    ok("the last of two quick choices wins", style(c) == "campus" and c.evaluate("localStorage.getItem('loopx_office_style')") == "campus")
    # Someone sent off on an errand gets there in a new building.
    c.evaluate("window.__office.visitNow('coffee')")
    try:
        c.wait_for("window.__office.debug().some((p) => p.at === 'coffee')", timeout=25)
        ok("campus: a colleague gets a coffee", True)
    except TimeoutError:
        ok("campus: a colleague gets a coffee", False)
    ready(c)
    ok("the choice survives a reload", style(c) == "campus")
    # Every style once, then all of them twice more: nothing piles up.
    held = []
    for i in range(3 * len(STYLES)):
        s = STYLES[i % len(STYLES)]
        c.evaluate(f"window.__office.setStyle('{s}')")
        settled(c, s)
        c.pump(0.25)
        if s == "campus":
            c.evaluate("window.gc && window.gc()")
            held.append(c.evaluate("window.__office.cost()"))
    ok("switching holds no more shapes or textures", max(h["geometries"] for h in held[1:]) <= held[0]["geometries"] + 2 and max(h["textures"] for h in held[1:]) <= held[0]["textures"] + 1, held)
    ok("no errors, in motion", not c.errors, c.errors)
    # A style that cannot be downloaded: the one on screen stays, with a notice, and works later.
    ready(c)
    c.call("Network.enable", session=c.session)
    c.call("Network.setCacheDisabled", {"cacheDisabled": True}, session=c.session)
    c.call("Network.setBlockedURLs", {"urls": ["*styles/orchard*"]}, session=c.session)
    pick(c, "orchard")
    c.wait_for("document.body.innerText.includes('This office style could not be shown')", timeout=15)
    c.screenshot(f"{out}/failed.png")
    ok("a style that fails leaves the old one", style(c) == STYLES[-1] and c.evaluate("getComputedStyle(document.querySelector('#office canvas')).opacity") == "1" and c.evaluate("localStorage.getItem('loopx_office_style')") == STYLES[-1])
    ok("the old one is still marked", c.evaluate("document.querySelector(\".office-styles [aria-pressed='true']\").dataset.style") == STYLES[-1])
    c.call("Network.setBlockedURLs", {"urls": []}, session=c.session)
    pick(c, "orchard")
    settled(c, "orchard")
    ok("and it can be tried again", style(c) == "orchard")
    c.pump(0.6)
    ok("which takes the notice away", "could not be shown" not in c.evaluate("document.body.innerText"))
    # The file the styles share failing: a retry asks for it again too.
    c.evaluate("localStorage.setItem('loopx_office_style', 'riverside')")
    c.call("Network.setBlockedURLs", {"urls": ["*styles/parts*"]}, session=c.session)
    ready(c)
    pick(c, "loft")
    c.wait_for("document.body.innerText.includes('This office style could not be shown')", timeout=15)
    c.call("Network.setBlockedURLs", {"urls": []}, session=c.session)
    pick(c, "loft")
    settled(c, "loft")
    ok("a shared file that failed is fetched again", style(c) == "loft")
    # The saved one failing at the start: Riverside, with the notice, and still able to switch.
    c.evaluate("localStorage.setItem('loopx_office_style', 'orchard')")
    c.call("Network.setBlockedURLs", {"urls": ["*styles/orchard*"]}, session=c.session)
    ready(c)
    c.wait_for("document.body.innerText.includes('This office style could not be shown')", timeout=15)
    ok("a saved style that fails is Riverside, not an empty page", style(c) == "riverside")
    c.call("Network.setBlockedURLs", {"urls": []}, session=c.session)
    pick(c, "orchard")
    settled(c, "orchard")
    c.evaluate("document.querySelector(\".office-bar [data-act='styles']\").click()")
    c.pump(0.5)
    c.screenshot(f"{out}/menu.png")

with Chrome(reduced_motion=part != "moving") as c:
    (moving if part == "moving" else still)(c)
if fails:
    print("FAILED:\n  " + "\n  ".join(fails))
    sys.exit(1)
PY
# The parts share nothing, so they run side by side.
FAILED=0
PARTS=(riverside,orchard campus,skyline,greenhouse loft,kyoto moving)
PIDS=()
for p in "${PARTS[@]}"; do
  python3 -I "$OUT/check.py" "$REPO/tests/office" "$OFFICE_URL" "$OUT" "$p" > "$OUT/$p.log" 2>&1 & PIDS+=($!)
done
for pid in "${PIDS[@]}"; do wait "$pid" || FAILED=1; done
for p in "${PARTS[@]}"; do cat "$OUT/$p.log"; done
echo "screenshots in $OUT"
[ "$FAILED" = 0 ] || { echo "FAIL"; exit 1; }
echo "PASS: every style's plan, looks and cost, and switching between them"
