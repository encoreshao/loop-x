#!/usr/bin/env bash
# Checks the Office computers: a colleague's monitor shows the loop they are on (title, stage,
# scope, step), waiting and failed ones too, and an idle one goes back to the clock; the meeting
# room's board lists every running, waiting and failed loop with its owner; selecting a seated
# colleague brings the camera to their monitor, clicking the board brings it to the board. A
# hostile title stays canvas text and nothing logs an error, under reduced motion too.
#
# Usage: tests/office/screens_check.sh [out-dir] [port]
# Screenshots are kept in out-dir (default: a fresh temp dir, printed at the end).
set -euo pipefail

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="${1:-$(mktemp -d)}"
PORT="${2:-18436}"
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

def loop(name, state, **more):
    return {"name": name, "title": name, "enabled": state != "disabled", "state": state, "reason": "", "last_run": None,
            "next_run": "", "history": [], "run_now_url": "", "toggle_url": "", "pending_approvals": 0, **more}

BUSY = [
    loop("a-loop", "working", title="Fix issues", stage="coding", stage_label="Coding", stage_scope="web #12", step="writing tests"),
    loop("b-loop", "waiting", title="Review requests"),
    loop("c-loop", "failed", title='<b>"x"</b> digest'),
    loop("d-loop", "idle", title="Quiet one"),
    loop("e-loop", "disabled", title="Off one"),
]

def expect(label, got, want):
    if got != want:
        fails.append(f"{label}: {got!r}, expected {want!r}")

def check(c, label):
    c.goto("about:blank")
    c.goto(f"{url}/office#h=10&quiet")
    c.wait_for("window.__office && window.__office.ready && window.__office.syncs >= 1", timeout=60)
    c.evaluate(f"window.__office.setLoops({json.dumps(BUSY)})")
    c.pump(0.7)
    s = {x["name"]: x for x in c.evaluate("window.__office.screens()")}
    e1 = s["E1"]
    expect(f"{label}: Maya's task", [e1["state"], e1["title"], e1["stage"], e1["scope"], e1["step"]],
           ["working", "Fix issues", "Coding", "web #12", "writing tests"])
    expect(f"{label}: waiting and failed", [(s[n]["state"], s[n]["title"]) for n in ("E2", "E3")],
           [("waiting", "Review requests"), ("failed", '<b>"x"</b> digest')])
    expect(f"{label}: idle screens", [(s[n]["state"], s[n]["title"]) for n in ("E4", "E5")], [("idle", ""), ("idle", "")])
    expect(f"{label}: board", [(r["title"], r["state"], r["who"]) for r in c.evaluate("window.__office.board()")],
           [("Fix issues", "working", "Maya"), ("Review requests", "waiting", "Daniel"), ('<b>"x"</b> digest', "failed", "Sofia")])

    home = c.evaluate("window.__office.camera()")["position"]
    c.evaluate("window.__office.select('E1')")
    c.pump(1.5)
    cam = c.evaluate("window.__office.camera()")
    if cam["position"][2] > 0 or cam["distance"] > 3:
        fails.append(f"{label}: the camera is not behind Maya at her monitor: {cam}")
    c.screenshot(f"{out}/{label}-monitor.png")
    c.evaluate("window.__office.select(null); window.__office.focusBoard()")
    c.pump(1.5)
    c.screenshot(f"{out}/{label}-board.png")
    if c.evaluate("window.__office.camera()")["target"][2] > -11:
        fails.append(f"{label}: the camera did not go to the board")
    c.evaluate("document.body.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}))")
    c.pump(1.5)
    back = c.evaluate("window.__office.camera()")["position"]
    if max(abs(a - b) for a, b in zip(home, back)) > 0.05:
        fails.append(f"{label}: Escape did not bring the camera back: {home} -> {back}")

    c.evaluate("window.__office.setLoops([])")
    c.pump(0.7)
    if any(x["state"] != "idle" for x in c.evaluate("window.__office.screens()")) or c.evaluate("window.__office.board()"):
        fails.append(f"{label}: finished work is still on a screen")
    if c.errors:
        fails.append(f"{label}: console errors: " + " | ".join(c.errors[:3]))

for label, still in (("motion", False), ("still", True)):
    with Chrome(reduced_motion=still) as c:
        check(c, label)

if fails:
    print("FAIL")
    for f in fails:
        print("  - " + f)
    sys.exit(1)
print("PASS: monitors and the board show the live tasks, the camera goes to both and back")
PY
echo "screenshots in $OUT"
