#!/usr/bin/env bash
# Checks the Office colleagues: always exactly five personas (Maya, Daniel, Sofia and Kenji share
# the loops, Priya answers the chat), each seated at their own
# desk whatever the loop count, every loop dealt to exactly one of them, their state following
# their loops (working > waiting > failed > idle), a chat question putting Priya to work until it
# is answered (also with five Bots, whose routines stay their own), neighbours talking (and stopping when one gets work), the details card listing a
# colleague's loops, a hostile loop name staying canvas text. Their own routines: idle colleagues
# go on errands round the office (never leaving it or walking through a desk pod) and come back
# when work arrives, have lunch at the kitchen table at lunchtime, hold a stand-up in the meeting
# room, and a free engineer pairs with one whose loop is in review. The card sends a colleague on
# a break, calls them back and starts a conversation; nothing moves or talks under reduced
# motion. No console errors.
#
# Drives headless Chrome over the DevTools pipe (tests/office/cdp.py, standard
# library only): it reads `window.__office.debug()` and feeds states with
# `window.__office.setLoops()` rather than rewriting status files. `#quiet` stops the
# colleagues' own routines where a check needs them still.
#
# Usage: tests/office/agents_check.sh [out-dir] [port]
# Screenshots are kept in out-dir (default: a fresh temp dir, printed at the end).
set -euo pipefail

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="${1:-$(mktemp -d)}"
PORT="${2:-18432}"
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
import json, math, sys
sys.path.insert(0, sys.argv[1])
from cdp import Chrome

url, out = sys.argv[2], sys.argv[3]
fails = []
NAMES = ["E1", "E2", "E3", "E4", "E5"]
TITLES = ["Maya Chen", "Daniel Okafor", "Sofia Martins", "Kenji Watanabe", "Priya Nair"]
SEATS = {"E1": (-12.0, 0.55), "E2": (-10.0, 0.55), "E3": (-5.0, 3.45), "E4": (10.5, -3.2), "E5": (-3.0, 0.55)}
PODS = [(-11.0, 2.0), (-4.0, 2.0)]
ROOM = (-19.7, 19.7, -11.7, 11.7)

def loop(name, state, stage=None):
    d = {"name": name, "title": name, "enabled": state != "disabled", "state": state, "reason": "",
         "last_run": None, "next_run": "", "history": [], "run_now_url": "", "toggle_url": "",
         "pending_approvals": 1 if state == "waiting" else 0}
    if stage:
        d.update(stage=stage, stage_label=stage.title(), stage_scope="web #12")
    return d

IDLE = [loop("a-loop", "idle"), loop("b-loop", "idle"), loop("c-loop", "idle"), loop("d-loop", "idle")]

def give_work(c, who):
    """Puts `who` (a debug() entry) to work: a loop for E1-E4, the chat for E5."""
    if who["name"] == "E5":
        set_loops(c, IDLE)
        c.evaluate("window.__office.chatBusy(true, 'E5')")
    else:
        set_loops(c, [loop(l["name"], "working" if l["name"] in who["loops"] else "idle") for l in IDLE])

def release_work(c):
    c.evaluate("window.__office.chatBusy(false)")
    set_loops(c, IDLE)

def debug(c):
    return c.evaluate("window.__office.debug()")

def me(c, name):
    return next(a for a in debug(c) if a["name"] == name)

def set_loops(c, loops):
    c.evaluate(f"window.__office.setLoops({json.dumps(loops)})")

def load(c, hash_="h=10&quiet"):
    c.goto("about:blank")  # a hash-only change would not reload the page
    c.goto(f"{url}/office#{hash_}")
    c.wait_for("window.__office && window.__office.ready && window.__office.syncs >= 1", timeout=60)

def wait(c, expr, label, timeout=60, interval=0.5):
    try:
        c.wait_for(expr, timeout=timeout, interval=interval)
        return True
    except TimeoutError:
        fails.append(f"{label}: {debug(c)}")
        return False

def check_seated(d, label):
    if [a["name"] for a in d] != NAMES or [a["title"] for a in d] != TITLES:
        fails.append(f"{label}: people are {[(a['name'], a['title']) for a in d]}")
        return
    for a in d:
        x, z = SEATS[a["name"]]
        if math.hypot(a["x"] - x, a["z"] - z) > 0.05 or not a["seated"] or a["walking"]:
            fails.append(f"{label}: {a['name']} is not seated at their desk: {a}")

def expected_state(states):
    for s in ("working", "waiting", "failed"):
        if s in states:
            return s
    return "idle"

def in_pod(x, z):
    return any(abs(x - px) < 1.85 and abs(z - pz) < 0.75 for px, pz in PODS)

FIXTURE = {"issue-loop": "waiting", "busy-loop": "working", "broken-loop": "failed",
           "quiet-loop": "idle", "off-loop": "disabled"}

with Chrome() as c:
    try:
        load(c)
    except TimeoutError as e:
        print(f"FAIL\n  - page never became ready: {e}; console: {c.errors[:3]}")
        sys.exit(1)

    # 1. The sandbox's real /office/state: five people at their desks, every loop with exactly one of them.
    d = debug(c)
    check_seated(d, "fixture")
    dealt = sorted(n for a in d for n in a["loops"])
    if dealt != sorted(FIXTURE):
        fails.append(f"fixture: loops dealt {dealt}, expected {sorted(FIXTURE)}")
    for a in d:
        if a["state"] != expected_state([FIXTURE[n] for n in a["loops"]]):
            fails.append(f"fixture: {a['name']} is {a['state']} for {a['loops']}")
    c.pump(3)
    c.screenshot(f"{out}/fixture.png")

    # 2. Any loop count keeps five people; loops are dealt out evenly to the four who share them.
    set_loops(c, [])
    c.pump(0.5)
    d = debug(c)
    check_seated(d, "zero loops")
    if any(a["state"] != "idle" or a["loops"] for a in d):
        fails.append(f"zero loops: expected five idle people with no loops, got {d}")
    set_loops(c, [loop(f"loop-{i:02d}", "working" if i == 7 else "idle") for i in range(40)])
    d = debug(c)
    check_seated(d, "40 loops")
    if sorted(len(a["loops"]) for a in d) != [0, 10, 10, 10, 10]:
        fails.append(f"40 loops: loops dealt {sorted(len(a['loops']) for a in d)}, expected [0, 10, 10, 10, 10]")
    if [a["state"] for a in d].count("working") != 1:
        fails.append(f"40 loops: only the owner of the running loop should work: {d}")

    # 3. A chat question puts Priya to work; the answer ends it; a tool call adds nobody.
    set_loops(c, IDLE)
    wait(c, "window.__office.debug().every(a => a.state === 'idle')", "chat: not all idle", timeout=10, interval=0.25)
    c.evaluate("document.dispatchEvent(new CustomEvent('loopx:chat', {detail: {busy: true}}))")
    if [a["name"] for a in debug(c) if a["chat"]] != ["E5"] or me(c, "E5")["state"] != "working":
        fails.append(f"chat: expected only Priya (E5) answering: {debug(c)}")
    c.evaluate("document.dispatchEvent(new CustomEvent('loopx:tool', {detail: {name: 'gitlab.issue'}}))")
    if [a["state"] for a in debug(c)].count("working") != 1:
        fails.append("chat: a tool call must not put a second colleague to work")
    c.evaluate("document.dispatchEvent(new CustomEvent('loopx:chat', {detail: {busy: false}}))")
    wait(c, "window.__office.debug().every(a => a.state === 'idle')", "chat answered: never idle again", timeout=10, interval=0.25)

    # 3b. All five are Bots: each has their own routines, busy or not, the rest is dealt out as ever,
    # and Priya still answers the chat.
    bots = [{"id": f"bot-{n.lower()}", "office_id": n, "name": n, "job": "x", "replying": False, "last_message": None, "url": "/bots/x"} for n in NAMES]
    own = [{**loop(f"custom-{n.lower()}", "working" if n == "E2" else "idle"), "employee": n} for n in NAMES]
    c.evaluate(f"window.__office.setBots({json.dumps(bots)})")
    set_loops(c, [*own, {**loop("custom-extra", "idle"), "employee": "E2"}, *IDLE])
    want = {"E1": ["a-loop", "custom-e1"], "E2": ["b-loop", "custom-e2", "custom-extra"], "E3": ["c-loop", "custom-e3"],
            "E4": ["custom-e4", "d-loop"], "E5": ["custom-e5"]}
    got = {a["name"]: sorted(a["loops"]) for a in debug(c)}
    if got != want:
        fails.append(f"five Bots: loops dealt {got}, expected {want}")
    c.evaluate("window.__office.chatBusy(true)")
    answer = next(s for s in c.evaluate("window.__office.screens()") if s["name"] == "E5")
    if [a["name"] for a in debug(c) if a["chat"]] != ["E5"] or answer["title"] != "Answering your question":
        fails.append(f"five Bots: Priya should answer the chat: {answer}, {debug(c)}")
    c.evaluate("window.__office.chatBusy(false); window.__office.setBots([])")
    set_loops(c, IDLE)
    wait(c, "window.__office.debug().every(a => a.state === 'idle')", "five Bots: not idle afterwards", timeout=10, interval=0.25)

    # 4. Neighbours at their desks talk, and stop when one gets work.
    set_loops(c, IDLE)
    if not c.evaluate("window.__office.talkNow()"):
        fails.append("talk: two idle neighbours did not start talking")
    c.pump(1)
    talkers = [a for a in debug(c) if a["talking"]]
    if len(talkers) != 2 or not any(a["said"] for a in talkers):
        fails.append(f"talk: expected two talking and one speech bubble, got {talkers}")
    c.screenshot(f"{out}/talking.png")
    if talkers:
        give_work(c, talkers[0])
        c.pump(0.5)
        if any(a["talking"] for a in debug(c)):
            fails.append("talk: the conversation went on after a participant got work")
    release_work(c)

    # 5. The details card: the persona's name, role and a row per loop.
    set_loops(c, [loop("a-loop", "idle"), loop("b-loop", "failed"), loop("c-loop", "waiting"), loop("d-loop", "idle")])
    c.evaluate("window.__office.select('E1')")
    c.pump(0.5)
    card = c.evaluate("(() => { const p = document.querySelector('.office-panel'); return p && { name: p.querySelector('.office-panel-name').textContent,"
                      " role: p.querySelector('.office-panel-role').textContent, rows: [...p.querySelectorAll('.office-panel-loop')].map(r => r.dataset.loop) }; })()")
    if not card or card["name"] != "Maya Chen" or card["role"] != "Senior Software Engineer" or card["rows"] != me(c, "E1")["loops"]:
        fails.append(f"card: expected Maya Chen, Senior Software Engineer, with her loops, got {card}")
    c.evaluate("window.__office.select(null)")

    # 6. A hostile name is canvas text, not HTML.
    before = c.evaluate("document.querySelectorAll('b').length")
    set_loops(c, [loop('<b>"x"/é', "idle")])
    c.pump(1)
    if sum(len(a["loops"]) for a in debug(c)) != 1 or c.evaluate("document.querySelectorAll('b').length") != before:
        fails.append("hostile name: a <b> element appeared in the DOM or the loop was lost")
    if c.errors:
        fails.append("console errors: " + " | ".join(c.errors[:3]))

# 7. Errands: idle colleagues go about the office by themselves, stay inside it, never cross a
# desk pod, several at once, and hurry back when work arrives.
with Chrome() as c:
    load(c, "h=10")
    set_loops(c, IDLE)
    wait(c, "window.__office.debug().some(a => a.away && a.away !== 'standup')", "errands: nobody left their desk with no work", timeout=60)
    pts, kinds, most = [], set(), 0
    for _ in range(160):
        c.pump(0.5)
        d = debug(c)
        most = max(most, sum(1 for a in d if a["away"]))
        for a in d:
            if a["away"]:
                kinds.add(a["away"])
            if a["walking"]:
                pts.append((a["name"], a["x"], a["z"]))
    outside = [p for p in pts if not (ROOM[0] < p[1] < ROOM[1] and ROOM[2] < p[2] < ROOM[3])]
    if outside:
        fails.append(f"errands: someone left the office: {outside[:3]}")
    crossed = [p for p in pts if in_pod(p[1], p[2])]
    if crossed:
        fails.append(f"errands: someone walked through a desk pod: {crossed[:3]}")
    if most < 2:
        fails.append("errands: never more than one colleague away at a time")
    if len(kinds) < 2:
        fails.append(f"errands: only one kind of errand in 80 s: {kinds}")
    c.screenshot(f"{out}/errands.png")
    who = next((a for a in debug(c) if a["away"] and a["name"] in ("E1", "E2", "E3")), None)
    if who:
        give_work(c, who)
        wait(c, f"window.__office.debug().some(a => a.name === {json.dumps(who['name'])} && a.seated && !a.walking && a.at === 'desk')",
             f"errands: {who['name']} did not go back to the desk when given work", timeout=60)
    if c.errors:
        fails.append("errands console errors: " + " | ".join(c.errors[:3]))

# 8. Lunch: at 12:30 idle colleagues sit down at the kitchen table.
with Chrome() as c:
    load(c, "h=12.5")
    set_loops(c, IDLE)
    if wait(c, "window.__office.debug().some(a => a.at === 'lunch' && a.seated)", "lunch: nobody sat down to lunch at 12:30", timeout=60):
        a = next(a for a in debug(c) if a["at"] == "lunch" and a["seated"])
        if not (-3.2 < a["x"] < 0.2 and -9 < a["z"] < -6):
            fails.append(f"lunch: {a['name']} is not seated at the kitchen table: {a}")
        c.screenshot(f"{out}/lunch.png")

# 9. The stand-up: the free colleagues gather round the meeting table and each gives an update;
# a member who gets work leaves it.
with Chrome() as c:
    load(c, "h=10&quiet")
    set_loops(c, IDLE)
    if not c.evaluate("window.__office.standupNow()"):
        fails.append("standup: did not start with five free colleagues")
    elif wait(c, "window.__office.debug().filter(a => a.at === 'standup').length >= 3", "standup: nobody gathered", timeout=60):
        for a in debug(c):
            if a["at"] == "standup" and not (a["x"] < -9 and a["z"] < -4):
                fails.append(f"standup: {a['name']} is not in the meeting room: {a}")
        wait(c, "window.__office.debug().some(a => a.standup && a.said)", "standup: nobody spoke", timeout=15, interval=0.25)
        c.screenshot(f"{out}/standup.png")
        member = next(a for a in debug(c) if a["standup"] and a["name"] in ("E1", "E2", "E3"))
        give_work(c, member)
        c.pump(0.5)
        if me(c, member["name"])["standup"]:
            fails.append(f"standup: {member['name']} stayed in the stand-up after getting work")
        wait(c, "window.__office.debug().every(a => !a.standup)", "standup: never ended", timeout=60)

# 10. Pairing: an engineer whose loop is in review gets a free engineer standing beside them.
with Chrome() as c:
    load(c, "h=10&quiet")
    set_loops(c, [loop("a-loop", "working", "reviewing"), loop("b-loop", "idle"), loop("c-loop", "idle")])
    if wait(c, "window.__office.debug().some(a => a.at === 'pair' && a.with === 'E1')", "pair: nobody came to pair with Maya", timeout=30):
        h = next(a for a in debug(c) if a["at"] == "pair")
        if h["name"] not in ("E2", "E3") or math.hypot(h["x"] - SEATS["E1"][0], h["z"] - SEATS["E1"][1]) > 1.5:
            fails.append(f"pair: the helper should be an engineer beside Maya: {h}")
        c.screenshot(f"{out}/pairing.png")
        set_loops(c, [loop("a-loop", "working", "coding"), loop("b-loop", "idle"), loop("c-loop", "idle")])
        wait(c, f"window.__office.debug().some(a => a.name === {json.dumps(h['name'])} && a.at === 'desk' && a.seated)", "pair: the helper did not go back once review was over", timeout=40)

# 11. The card sends a colleague on a break, calls them back and starts a conversation.
with Chrome() as c:
    load(c, "h=20&quiet")
    set_loops(c, IDLE)
    def press(label):
        return c.evaluate("(() => { const b = [...document.querySelectorAll('.office-panel-assign button')].find(x => x.textContent === %s); if (!b) return false; b.click(); return true; })()" % json.dumps(label))
    c.evaluate("window.__office.select('E1')")
    if not press("Coffee break"):
        fails.append("assign: the card has no Coffee break button")
    wait(c, "window.__office.debug().find(a => a.name === 'E1').at === 'coffee'", "assign: Maya did not go to the coffee machine", timeout=60)
    note = c.evaluate("(() => { const n = document.querySelector('.office-panel-note'); return n && !n.hidden ? n.textContent : ''; })()")
    if note != "Making a coffee":
        fails.append(f"assign: the card note is {note!r}, expected 'Making a coffee'")
    if not press("Call back to desk"):
        fails.append("assign: no Call back button while Maya is away")
    wait(c, "window.__office.debug().some(a => a.name === 'E1' && !a.away && a.seated && !a.walking)", "assign: Maya did not come back when called", timeout=60)
    c.evaluate("window.__office.select('E1')")
    c.evaluate("(() => { const i = document.querySelector('.office-panel-topic'); i.value = 'quantum gardening'; })()")
    if not press("Chat with Priya"):
        fails.append("assign: the card has no Chat with Priya button")
    wait(c, "window.__office.debug().some(a => a.talking && (a.said || '').includes('quantum gardening'))", "assign: nobody spoke about the typed topic", timeout=10, interval=0.25)
    if sorted(a["name"] for a in debug(c) if a["talking"]) != ["E1", "E5"]:
        fails.append(f"assign: the talkers are not Maya and Priya: {debug(c)}")
    if me(c, "E5")["away"] != "visit":
        fails.append(f"assign: Priya should walk over to Maya: {me(c, 'E5')}")
    c.screenshot(f"{out}/assigned-talk.png")
    set_loops(c, [loop("a-loop", "working"), loop("b-loop", "idle"), loop("c-loop", "idle")])
    owner = next(a["name"] for a in debug(c) if "a-loop" in a["loops"])
    c.evaluate(f"window.__office.select({json.dumps(owner)})")
    press("Read in the library")
    msg = c.evaluate("(() => { const m = document.querySelector('.office-panel-assign-msg'); return m && !m.hidden ? m.textContent : ''; })()")
    if "busy" not in msg or me(c, owner)["away"]:
        fails.append(f"assign: a busy colleague was sent out or no notice shown: {msg!r}")
    if c.errors:
        fails.append("assign console errors: " + " | ".join(c.errors[:3]))

# 12. Ctrl+V flips between the Office and the Dashboard, but not while typing.
with Chrome() as c:
    load(c)
    ctrl_v = "document.dispatchEvent(new KeyboardEvent('keydown', {key: 'v', ctrlKey: true, bubbles: true, cancelable: true}))"
    c.evaluate("(() => { const t = document.querySelector('#ai-panel textarea, #ai-panel input[name=text]'); t.addEventListener('keydown', e => e.stopPropagation(), false); })()")
    c.evaluate("document.querySelector('#ai-panel [name=text]').dispatchEvent(new KeyboardEvent('keydown', {key: 'v', ctrlKey: true, bubbles: true, cancelable: true}))")
    c.pump(1)
    if "/office" not in c.evaluate("location.pathname"):
        fails.append("ctrl+v: typing in the chat box left the Office")
    c.evaluate(ctrl_v)
    try:
        c.wait_for("location.search.includes('mode=dashboard')", timeout=15, interval=0.25)
    except TimeoutError:
        fails.append("ctrl+v: did not go from the Office to the Dashboard")
    else:
        c.wait_for("document.readyState === 'complete' && !!document.getElementById('ai-panel')", timeout=30)
        c.pump(1)
        c.evaluate(ctrl_v)
        try:
            c.wait_for("location.pathname === '/office'", timeout=15, interval=0.25)
        except TimeoutError:
            fails.append("ctrl+v: did not go from the Dashboard back to the Office")

# 13. Reduced motion: nobody leaves their desk or talks, a state change shows at once, no errors.
with Chrome(reduced_motion=True) as c:
    load(c, "h=12.5")
    check_seated(debug(c), "reduced motion")
    set_loops(c, IDLE)
    c.pump(6)
    if any(a["talking"] or a["away"] for a in debug(c)):
        fails.append(f"reduced motion: someone talked or left their desk: {debug(c)}")
    if c.evaluate("window.__office.visitNow('coffee')") or c.evaluate("window.__office.standupNow()"):
        fails.append("reduced motion: someone was sent on an errand or to a stand-up")
    c.evaluate("window.__office.chatBusy(true, 'E2')")
    c.pump(0.3)
    if me(c, "E2")["state"] != "working":
        fails.append("reduced motion: the chat did not put E2 to work")
    if c.errors:
        fails.append("reduced motion console errors: " + " | ".join(c.errors[:3]))

if fails:
    print("FAIL")
    for f in fails:
        print("  - " + f)
    sys.exit(1)
print("PASS: five personas at their desks, loops dealt out, states from loops, chat colleague, talking, card, hostile name, errands, lunch, stand-up, pairing, breaks from the card, reduced motion")
PY
echo "screenshots in $OUT"
