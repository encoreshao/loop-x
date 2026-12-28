#!/usr/bin/env bash
# Checks the Office employees who are Bots: without Bots the loops are dealt out as ever and each
# card offers to make its colleague a Bot; a seated Bot's routine belongs to its employee, whose
# card shows the job, the latest message (as text, never markup) and Open chat; while the Bot
# replies the employee works with "Replying" on the screen, and stops when the reply ends, without
# a reload; with five Bots every automation still has exactly one owner. The seat control in a
# Bot's Settings is drawn too. In light and dark, and the replying part under reduced motion.
#
# The Bots are files in the sandbox and a reply is its lock, held here, so no AI CLI runs.
#
# Usage: tests/office/bots_check.sh [out-dir] [port]
# Screenshots are kept in out-dir (default: a fresh temp dir, printed at the end).
set -euo pipefail

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="${1:-$(mktemp -d)}"
PORT="${2:-18439}"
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
SANDBOX_HOME="$(grep '^SANDBOX_HOME=' "$LOG" | cut -d= -f2-)"
SANDBOX_ROOT="$(grep '^SANDBOX_ROOT=' "$LOG" | cut -d= -f2-)"
OFFICE_URL="$(grep '^OFFICE_URL=' "$LOG" | head -1 | cut -d= -f2-)"
[ -n "$OFFICE_URL" ] || { cat "$LOG" >&2; echo "FAIL: sandbox did not start" >&2; exit 1; }

python3 -I - "$REPO/tests/office" "$OFFICE_URL" "$OUT" "$SANDBOX_HOME" "$SANDBOX_ROOT" <<'PY'
import fcntl, json, pathlib, sys
sys.path.insert(0, sys.argv[1])
from cdp import Chrome

url, out = sys.argv[2], sys.argv[3]
home, root = pathlib.Path(sys.argv[4]), pathlib.Path(sys.argv[5])
fails = []
BUILT_IN = json.loads((home / "loops.json").read_text())
SEATS = ["E1", "E2", "E3", "E4", "E5"]
NAMES = {"E1": "Mia", "E2": "Rex Stone", "E3": "Ada", "E4": "Kai", "E5": "Zoe"}
JOB = "Watch the issues of the shop project and tell me which ones are stuck. <b>Be brief.</b>"
SAID = "**Three** issues are stuck. `#41` has waited six days for a review <img src=x onerror=alert(1)>"
SHOWN = "Three issues are stuck. #41 has waited six days for a review <img src=x onerror=alert(1)>"

def expect(label, got, want):
    if got != want:
        fails.append(f"{label}: {got!r}, expected {want!r}")

def bot_id(seat):
    return "bot-" + NAMES[seat].split()[0].lower()

def seat_bots(seats):
    """Gives each of `seats` a Bot with a message and a routine of its own."""
    loops, names = list(BUILT_IN), {}
    for old in (home / "bots").glob("*/bot.json"):
        old.unlink()
    for seat in seats:
        bot = bot_id(seat)
        (home / "bots" / bot).mkdir(parents=True, exist_ok=True)
        (home / "bots" / bot / "bot.json").write_text(json.dumps({
            "id": bot, "name": NAMES[seat], "job": JOB, "tools": ["web.search"], "budget_usd": 0.5,
            "office_id": seat, "color": "red", "created_at": "2026-01-14T01:00:00.000Z", "last_read_at": None}))
        said = root / "outputs" / "bots" / bot
        said.mkdir(parents=True, exist_ok=True)
        (said / "messages.json").write_text(json.dumps([
            {"id": "m1", "from": "loop", "text": SAID, "session": bot, "timestamp": "2026-01-14T08:00:00"},
            {"id": "m2", "from": "loop", "text": "", "session": bot, "timestamp": "2026-01-14T08:01:00",
             "tools": [{"name": "memory.save", "memory_id": "x"}]}]))
        name = f"custom-{seat.lower()}"
        # Late in the alphabet and early, so a plain deal would hand them to someone else.
        loops.append({"name": name, "label": f"Routine of {NAMES[seat]}", "entry_point": f"custom:{name}", "enabled": True,
                      "schedule": {"frequency": "daily", "hour": 8, "minute": 0}, "custom": {"bot": bot}})
        names[seat] = NAMES[seat]
    (home / "office_names.json").write_text(json.dumps(names))
    (home / "loops.json").write_text(json.dumps(loops))
    return loops

def look(c, dark):
    still = "reduce" if c.still else "no-preference"
    c.call("Emulation.setEmulatedMedia", {"features": [{"name": "prefers-color-scheme", "value": "dark" if dark else "light"},
           {"name": "prefers-reduced-motion", "value": still}]}, session=c.session)

def load(c):
    c.goto("about:blank")
    c.goto(f"{url}/office#h=10&quiet")
    c.wait_for("window.__office && window.__office.ready && window.__office.syncs >= 1", timeout=60)

def debug(c):
    return {a["name"]: a for a in c.evaluate("window.__office.debug()")}

def screen(c, name):
    return next(s for s in c.evaluate("window.__office.screens()") if s["name"] == name)

def owners(c, label, loops):
    """Every enabled automation has exactly one owner; gives who owns what."""
    dealt = [(n, who) for who, a in debug(c).items() for n in a["loops"]]
    for l in loops:
        have = [who for n, who in dealt if n == l["name"]]
        if len(have) != 1:
            fails.append(f"{label}: {l['name']} (enabled: {l['enabled']}) has the owners {have}")
    return dict(dealt)

PERSONA = "[...document.querySelectorAll('.office-panel-role, .office-panel-bio')].filter(e => !e.hidden && e.textContent).length"
CARD = """(() => { const s = document.querySelector('#office .office-panel-bot'); return s && {
  heads: [...s.querySelectorAll('h3')].map(e => e.textContent), texts: [...s.querySelectorAll('p')].map(e => e.textContent),
  link: s.querySelector('a').textContent, href: s.querySelector('a').getAttribute('href'),
  color: (e => e && e.style.backgroundColor)(s.querySelector('.office-panel-boticon')),
  tags: [...s.querySelectorAll('*')].map(e => e.tagName).filter(t => !['H3', 'P', 'A'].includes(t))}; })()"""

def shots(c, name, who):
    c.evaluate(f"window.__office.select({json.dumps(who)})")
    for theme in ("light", "dark"):
        look(c, theme == "dark")
        c.pump(2)
        c.screenshot(f"{out}/{name}-{theme}.png")

def held(seat):
    f = open(home / "bots" / bot_id(seat) / "busy.lock", "a")
    fcntl.flock(f, fcntl.LOCK_EX)
    return f

for still in (False, True):
    label = "still" if still else "motion"
    with Chrome(reduced_motion=still) as c:
        c.still = still
        # 1. No Bots: as ever, and every card offers to make its colleague one.
        loops = seat_bots([])
        load(c)
        got = owners(c, f"{label}, no Bots", loops)
        expect(f"{label}, no Bots: the deal", got, {n: SEATS[i % 4] for i, n in enumerate(sorted(l["name"] for l in loops))})
        for seat, first in zip(SEATS, ["Maya", "Daniel", "Sofia", "Kenji", "Priya"]):
            c.evaluate(f"window.__office.select('{seat}')")
            expect(f"{label}, no Bots: the card of {seat}", c.evaluate(CARD),
                   {"heads": [], "texts": [], "link": f"Make {first} a Bot", "href": f"/bots?new=1&seat={seat}", "color": None, "tags": []})
            expect(f"{label}, no Bots: role and bio of {seat}", c.evaluate(PERSONA), 2)
        if not still:
            shots(c, "none", "E1")

        # 2. One Bot, whose routine is its own. A reply starts and ends while the page is open.
        loops = seat_bots(["E3"])
        load(c)
        expect(f"{label}, one Bot: its routine", owners(c, f"{label}, one Bot", loops)["custom-e3"], "E3")
        c.evaluate("window.__office.select('E3')")
        card = {"heads": ["Job", "Latest message"], "texts": [JOB, SHOWN], "link": "Open chat", "href": "/bots/bot-ada", "color": "rgb(196, 49, 79)", "tags": ["SPAN", "svg", "use"]}
        expect(f"{label}, one Bot: its card", c.evaluate(CARD), card)
        expect(f"{label}, one Bot: no invented role or bio", c.evaluate(PERSONA), 0)
        # The pill over its head is about an automation that waits; during a reply it would not fit.
        pill = "(window.__office.stageOf('E3') || {}).visible"
        expect(f"{label}, one Bot: the pill", c.evaluate(pill), True)
        before = screen(c, "E3")
        c.evaluate("document.querySelector('.office-panel-bot a').focus()")
        reply = held("E3")
        try:
            c.wait_for("window.__office.screens().some(s => s.name === 'E3' && s.title === 'Replying')", timeout=12)
        except TimeoutError:
            fails.append(f"{label}: a reply never showed on the screen: {screen(c, 'E3')}")
        c.pump(0.5)
        expect(f"{label}, replying: the state", debug(c)["E3"]["state"], "working")
        expect(f"{label}, replying: the pill", c.evaluate(pill), False)
        note = "document.querySelector('.office-panel-note').textContent"
        expect(f"{label}, replying: the card's note", c.evaluate(note), "Replying")
        expect(f"{label}, replying: the focus stays on Open chat", c.evaluate("document.activeElement.getAttribute('href')"), "/bots/bot-ada")
        others = [s["name"] for s in c.evaluate("window.__office.screens()") if s["title"] == "Replying"]
        expect(f"{label}, replying: only its own screen", others, ["E3"])
        if not still:
            shots(c, "replying", "E3")
        reply.close()
        try:
            c.wait_for("!window.__office.screens().some(s => s.title === 'Replying')", timeout=12)
        except TimeoutError:
            fails.append(f"{label}: 'Replying' stayed after the reply ended")
        c.pump(0.5)
        expect(f"{label}, replied: the screen", screen(c, "E3"), before)
        expect(f"{label}, replied: the pill", c.evaluate(pill), True)

        # 3. Five Bots: each has its own routine, the rest is shared among the same people.
        loops = seat_bots(SEATS)
        load(c)
        got = owners(c, f"{label}, five Bots", loops)
        for seat in SEATS:
            expect(f"{label}, five Bots: the routine of {seat}", got.get(f"custom-{seat.lower()}"), seat)
        shared = sorted(l["name"] for l in BUILT_IN)
        expect(f"{label}, five Bots: the rest", {n: got.get(n) for n in shared}, {n: SEATS[i % 4] for i, n in enumerate(shared)})
        expect(f"{label}, five Bots: names", {n: a["title"] for n, a in debug(c).items()}, NAMES)
        if not still:
            shots(c, "five", "E5")
            seat_bots(["E1", "E4"])  # so that the control has seats to offer
            for theme in ("light", "dark"):
                look(c, theme == "dark")
                c.goto("about:blank")
                c.goto(f"{url}/bots/bot-mia?view=settings")
                c.wait_for("location.pathname === '/bots/bot-mia' && document.readyState === 'complete' && !!document.querySelector('.bot-seat')", timeout=30)
                c.evaluate("document.querySelector('.bot-seat .custom-select-trigger').scrollIntoView({block: 'center'})")
                c.pump(0.7)
                c.screenshot(f"{out}/seat-{theme}.png")
                c.evaluate("document.querySelector('.bot-seat .custom-select-trigger').click()")
                c.pump(0.5)
                c.screenshot(f"{out}/seat-open-{theme}.png")
        if c.errors:
            fails.append(f"{label}: console errors: " + " | ".join(c.errors[:3]))

# 4. With a Bot in the office the state is read every 5 s; a tick during a slow read is skipped,
# not run right after it.
seat_bots(["E3"])
with Chrome() as c:
    c.still = False
    c.call("Page.addScriptToEvaluateOnNewDocument", {"source": """
        window.EventSource = undefined;
        window.__reads = [];
        const real = window.fetch;
        window.fetch = async (url, init) => {
          if (!String(url).includes('/office/state')) return real(url, init);
          const read = {start: performance.now()};
          window.__reads.push(read);
          await new Promise((done) => setTimeout(done, 7000));
          const r = await real(url, init && {...init, signal: undefined});
          read.end = performance.now();
          return r;
        };"""}, session=c.session)
    load(c)
    c.wait_for("window.__reads.length >= 3", timeout=40)
    pause = c.evaluate("window.__reads[2].start - window.__reads[1].end")
    if pause < 1000:
        fails.append(f"a read of the state follows a slow one after {pause:.0f} ms")

if fails:
    print("FAIL")
    for f in fails:
        print("  - " + f)
    sys.exit(1)
print("PASS: Bots own their routines, every automation has one owner, the card shows the Bot, a reply shows while it runs")
PY
echo "screenshots in $OUT"
