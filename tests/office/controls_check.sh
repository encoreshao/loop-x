#!/usr/bin/env bash
# Checks the Office's control bar with real clicks and keys: zoom in and out (stopping at the
# limits), reset (camera, card, menus, passing notices and everyone's errands; failures and
# approvals stay), the six areas, stepping through what needs you (an item of nobody opens its
# row), and the help card, which opens by itself on the first visit only. Keys do nothing while
# someone types. In light motion and under reduced motion; nothing logs an error.
#
# Usage: tests/office/controls_check.sh [out-dir] [port]
# Screenshots are kept in out-dir (default: a fresh temp dir, printed at the end).
set -euo pipefail

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="${1:-$(mktemp -d)}"
PORT="${2:-18444}"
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

python3 -I - "$REPO/tests/office" "$OFFICE_URL" "$OUT" <<'PY'
import json, sys
sys.path.insert(0, sys.argv[1])
from cdp import Chrome

url, out = sys.argv[2], sys.argv[3]
fails = []

def loop(name, state, needs=()):
    return {"name": name, "title": name, "enabled": True, "state": state, "reason": "", "last_run": None,
            "next_run": "", "history": [], "run_now_url": "", "toggle_url": "", "pending_approvals": 0, "needs_you": list(needs)}

def item(n):
    return {"id": f"i{n}", "kind": "escalated", "title": f"Item {n}", "since": None, "href": f"/needs-you#i{n}"}

def ok(label, cond, more=""):
    if not cond:
        fails.append(f"{label} {more}")

def check(c, label, still):
    ev = c.evaluate
    cam = lambda: ev("window.__office.camera()")
    settle = lambda: c.pump(0.3 if still else 1.4)
    def click(sel):
        r = ev(f"(() => {{ const r = document.querySelector({json.dumps(sel)}).getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; }})()")
        for t in ("mousePressed", "mouseReleased"):
            c.call("Input.dispatchMouseEvent", {"type": t, "x": r[0], "y": r[1], "button": "left", "clickCount": 1}, session=c.session)
        c.pump(0.1)
    def key(k):
        for t in ("keyDown", "keyUp"):
            c.call("Input.dispatchKeyEvent", {"type": t, "key": k, **({"text": k} if t == "keyDown" and len(k) == 1 else {})}, session=c.session)
        c.pump(0.1)
    def near(a, b, tol=0.06):
        return all(abs(x - y) < tol for p in ("position", "target") for x, y in zip(a[p], b[p]))
    act = lambda a: f"#office .office-bar [data-act='{a}']"
    shown = lambda sel: ev(f"(() => {{ const e = document.querySelector({json.dumps(sel)}); return !!e && e.getClientRects().length > 0; }})()")
    HELP, AREAS = "#office .office-help", "#office .office-areas"

    c.goto(f"{url}/office#h=10")
    c.wait_for("window.__office && window.__office.ready && window.__office.syncs >= 1", timeout=60)
    ok(f"{label}: help opens on the first visit", shown(HELP))
    c.screenshot(f"{out}/{label}-first-visit.png")
    key("Escape")
    ok(f"{label}: Escape closes help", not shown(HELP))
    c.goto("about:blank")
    c.goto(f"{url}/office#h=10&quiet")
    c.wait_for("window.__office && window.__office.ready && window.__office.syncs >= 1", timeout=60)
    ok(f"{label}: help stays closed on the next visit", not shown(HELP))
    names = ev("[...document.querySelectorAll('#office .office-bar button')].filter((b) => !(b.getAttribute('aria-label') || b.textContent.trim())).length")
    ok(f"{label}: every button has a name", names == 0, names)

    home = cam()
    click(act("in")); settle()
    ok(f"{label}: zoom in", cam()["distance"] < home["distance"] * 0.9, cam())
    click(act("out")); settle()
    ok(f"{label}: zoom out returns", abs(cam()["distance"] - home["distance"]) < 0.3, cam())
    for _ in range(16):
        key("+")
    settle()
    close = cam()
    key("+"); settle()
    ok(f"{label}: stops at the nearest", close["distance"] >= 1.49 and near(close, cam()), cam())
    for _ in range(26):
        key("-")
    settle()
    far = cam()
    key("-"); settle()
    ok(f"{label}: stops at the furthest", far["distance"] <= 72.01 and near(far, cam()), cam())
    key("0"); settle()
    ok(f"{label}: 0 resets", near(home, cam()), cam())

    seen = []
    for i in range(6):
        click(act("areas"))
        ok(f"{label}: the areas open", shown(AREAS))
        if i == 0:
            c.screenshot(f"{out}/{label}-areas.png")
        click(f"{AREAS} button:nth-of-type({i + 1})"); settle()
        ok(f"{label}: choosing closes the menu", not shown(AREAS))
        at = cam()
        c.screenshot(f"{out}/{label}-area-{i + 1}.png")
        ok(f"{label}: area {i + 1} is a view of its own", not near(at, home, 1) and not any(near(at, s, 1) for s in seen))
        seen.append(at)
        key("0"); settle()
        key(str(i + 1)); settle()
        ok(f"{label}: key {i + 1}", near(at, cam()), cam())
    # From an area to a person and back: closing the card returns to the area.
    ev("window.__office.select('E1')"); settle()
    key("Escape"); settle()
    ok(f"{label}: back to the area", near(seen[5], cam()), cam())
    key("0"); settle()

    # A drag's leftover motion does not carry into a reset; `+` on the way to an area still gets
    # there, nearer; closing a card opened on the way returns to the area.
    for t, x in (("mousePressed", 500), *[("mouseMoved", 500 + i * 45) for i in range(1, 7)], ("mouseReleased", 770)):
        c.call("Input.dispatchMouseEvent", {"type": t, "x": x, "y": 600, "button": "left", "buttons": 1, "clickCount": 1}, session=c.session)
    ok(f"{label}: the drag moved the view", not near(home, cam(), 0.5))
    key("0"); settle()
    ok(f"{label}: reset after a drag", near(home, cam(), 0.01), cam())
    key("3"); key("+"); settle()
    at = cam()
    ok(f"{label}: zoom on the way", max(abs(a - b) for a, b in zip(at["target"], seen[2]["target"])) < 0.06 and at["distance"] < seen[2]["distance"] * 0.9, at)
    key("0"); settle()
    key("6"); ev("window.__office.select('E1')"); settle()
    key("Escape"); settle()
    ok(f"{label}: closing returns to the area it was heading for", near(seen[5], cam()), cam())
    key("0"); settle()

    # What needs you: two of the issue loop, one failed loop, one of nobody.
    loops = [loop("a-loop", "working", [item(1), item(2)]), loop("b-loop", "failed", [item(3)]), loop("c-loop", "idle")]
    needs = [{"loop": "a-loop", **item(1)}, {"loop": "a-loop", **item(2)}, {"loop": "b-loop", **item(3)}, {"loop": None, **item(4)}]
    ev("window.__office.setNeeds([])")
    ok(f"{label}: hidden when nothing waits", not shown(act("next")))
    ev(f"window.__office.setLoops({json.dumps(loops)}); window.__office.setNeeds({json.dumps(needs)})"); c.pump(0.4)
    ok(f"{label}: counts items", ev(f"document.querySelector(\"{act('next')}\").textContent.trim()") == "4")
    ok(f"{label}: the count is announced", "4" in ev(f"document.querySelector(\"{act('next')}\").getAttribute('aria-label')"))
    focus = "document.activeElement && document.activeElement.getAttribute('href')"
    for n, who in ((1, "E1"), (2, "E1"), (3, "E2")):
        click(act("next")); settle()
        ok(f"{label}: item {n}", ev("window.__office.selected()") == who and ev(focus) == f"/needs-you#i{n}", (ev("window.__office.selected()"), ev(focus)))
    c.screenshot(f"{out}/{label}-needs.png")
    # Dealt with the first: after the third comes what took its place in the list.
    ev(f"window.__office.setNeeds({json.dumps(needs[:2] + [dict(needs[2], id='i5')])})")
    click(act("next")); settle()
    ok(f"{label}: goes on where it was", ev("window.__office.selected()") == "E2", ev("window.__office.selected()"))
    # A key typed into a field is text.
    before = cam()
    ev("(() => { const i = document.querySelector('.office-panel-topic'); i && i.focus(); })()")
    typing = ev("document.activeElement.tagName") == "INPUT"
    if not typing:
        ev("document.querySelector('#ai-panel textarea').focus()")
    for k in "n0?1":
        key(k)
    settle()
    ok(f"{label}: typing moves nothing", near(before, cam()) and not shown(HELP), cam())

    # Reset closes and clears; what still needs an answer stays.
    ev("window.loopxToast('t1', {kind: 'done', key: 'c-loop', ttlMs: 60000})")
    more = [loop("a-loop", "waiting"), loop("b-loop", "working"), loop("c-loop", "working"), loop("d-loop", "idle")]
    ev(f"window.__office.setLoops({json.dumps(more)})"); c.pump(0.3)
    more[1]["state"] = "failed"; more[2]["state"] = "idle"
    ev(f"window.__office.setLoops({json.dumps(more)})"); c.pump(0.3)
    kinds = lambda: sorted(t["kind"] for t in ev("window.__office.toasts()"))
    ok(f"{label}: notices before", kinds() == ["done", "failed", "waiting"], kinds())
    if not still:
        ev("window.__office.visitNow('read'); window.__office.visitNow('coffee')"); c.pump(1.5)
        ok(f"{label}: someone is out", any(p["away"] for p in ev("window.__office.debug()")))
        who = next(p["name"] for p in ev("window.__office.debug()") if p["away"])
        ev(f"window.__office.select('{who}')"); c.pump(0.2)
    ev("document.activeElement.blur()")
    click(act("areas"))
    click(act("reset")); settle()
    ok(f"{label}: reset view", near(home, cam()), cam())
    ok(f"{label}: reset closes the card and the menu", not ev("window.__office.panelOpen()") and not shown(AREAS))
    ok(f"{label}: failures and approvals stay", kinds() == ["failed", "waiting"], kinds())
    if not still:
        c.wait_for("window.__office.debug().every((p) => p.at === 'desk')", timeout=40)
    # Reset in the middle of an ease, twice, still ends at the opening view.
    ev("window.__office.area('library')"); c.pump(0.15)
    click(act("reset")); click(act("reset")); settle()
    ok(f"{label}: reset mid-ease", near(home, cam()), cam())
    key("?")
    ok(f"{label}: ? opens help", shown(HELP))
    c.screenshot(f"{out}/{label}-help.png")
    click(act("help"))
    ok(f"{label}: its button closes help", not shown(HELP))
    ok(f"{label}: console errors", not c.errors, " | ".join(c.errors[:3]))
    # An item that belongs to nobody opens its row.
    ev(f"window.__office.setNeeds({json.dumps(needs[3:])})")
    key("n"); c.pump(0.8)
    ok(f"{label}: nobody's item opens its row", ev("location.pathname + location.hash") == "/needs-you#i4", ev("location.href"))

import threading
def run(label, still):
    try:
        with Chrome(reduced_motion=still) as c:
            check(c, label, still)
    except Exception as e:
        fails.append(f"{label}: {type(e).__name__}: {e}")
ts = [threading.Thread(target=run, args=a) for a in (("motion", False), ("still", True))]
[t.start() for t in ts]
[t.join() for t in ts]

if fails:
    print("FAIL")
    for f in fails:
        print("  - " + f)
    sys.exit(1)
print("PASS: zoom, reset, areas, needs you, help and the keys")
PY
echo "screenshots in $OUT"
