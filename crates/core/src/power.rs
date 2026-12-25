//! Heat and battery: when LoopX may keep the Mac awake, and when work nobody is
//! waiting for should not start.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// How long the Mac must stay cool before LoopX holds it awake again.
const COOL_FOR: Duration = Duration::from_secs(300);
/// How often a held-awake Mac's heat is checked.
const CHECK_EVERY: Duration = Duration::from_secs(30);
const LOW_BATTERY_PERCENT: u8 = 20;

/// The Mac's heat and power state. Whatever cannot be read counts as normal.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Power {
    /// macOS reports serious heat or worse.
    pub hot: bool,
    pub on_battery: bool,
    pub percent: Option<u8>,
    pub low_power_mode: bool,
}

pub fn current() -> Power {
    if !cfg!(target_os = "macos") {
        return Power::default();
    }
    let read = |args: &[&str]| {
        Command::new("/usr/bin/pmset")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    };
    Power {
        hot: is_hot(),
        ..parse_pmset(&read(&["-g", "batt"]), &read(&["-g"]))
    }
}

/// Whether macOS reports heavy thermal pressure or worse, the level apps see as
/// `ProcessInfo.ThermalState.serious`. Needs no admin rights and starts no process.
#[cfg(target_os = "macos")]
pub fn is_hot() -> bool {
    extern "C" {
        fn notify_register_check(name: *const std::ffi::c_char, token: *mut i32) -> u32;
        fn notify_get_state(token: i32, state: *mut u64) -> u32;
        fn notify_cancel(token: i32) -> u32;
    }
    /// `kOSThermalPressureLevelHeavy` in `<libkern/OSThermalNotification.h>`.
    const HEAVY: u64 = 2;
    let (mut token, mut level) = (0i32, 0u64);
    // SAFETY: the name is a NUL-terminated literal, both out-pointers are live
    // locals, and the token is used only after a successful registration.
    unsafe {
        if notify_register_check(
            c"com.apple.system.thermalpressurelevel".as_ptr(),
            &mut token,
        ) != 0
        {
            return false;
        }
        let status = notify_get_state(token, &mut level);
        notify_cancel(token);
        status == 0 && level >= HEAVY
    }
}

#[cfg(not(target_os = "macos"))]
pub fn is_hot() -> bool {
    false
}

/// Reads `pmset -g batt` and `pmset -g`. Heat is not in either.
pub fn parse_pmset(batt: &str, settings: &str) -> Power {
    let percent = batt.split_once('%').and_then(|(before, _)| {
        let start = before
            .rfind(|c: char| !c.is_ascii_digit())
            .map_or(0, |i| i + 1);
        before[start..].parse().ok()
    });
    Power {
        hot: false,
        on_battery: batt.contains("'Battery Power'"),
        percent,
        low_power_mode: settings.lines().any(|l| {
            let mut words = l.split_whitespace();
            // Macs that also have a High Power Mode (2) print `powermode`.
            matches!(words.next(), Some("lowpowermode" | "powermode")) && words.next() == Some("1")
        }),
    }
}

/// Why work nobody is waiting for should not start now. `skip_low_power` is the
/// user's switch for the battery part; heat always counts.
pub fn hold_reason(p: &Power, skip_low_power: bool) -> Option<&'static str> {
    if p.hot {
        return Some("the Mac is too hot");
    }
    if !skip_low_power {
        return None;
    }
    if p.low_power_mode {
        return Some("Low Power Mode is on");
    }
    (p.on_battery && p.percent.is_some_and(|n| n < LOW_BATTERY_PERCENT))
        .then_some("the battery is below 20%")
}

/// The Mac app's "Skip on low battery" switch, as its scheduler tick last left it
/// in `home`; on until then.
pub fn skip_low_power(home: &Path) -> bool {
    !std::fs::read_to_string(home.join(SKIP_LOW_POWER)).is_ok_and(|v| v.trim() == "0")
}

const SKIP_LOW_POWER: &str = "skip_low_power";

/// Keeps what the app passed (`LOOPX_SKIP_LOW_POWER`) for the processes that do
/// not get it: a queue worker started from the dashboard, a launchd tick.
pub fn remember_skip_low_power(home: &Path, passed: Option<&str>) {
    let Some(value) = passed.filter(|v| matches!(*v, "0" | "1")) else {
        return;
    };
    if skip_low_power(home) != (value == "1") {
        if let Err(e) = std::fs::write(home.join(SKIP_LOW_POWER), value) {
            eprintln!("could not save the low-battery setting: {e}");
        }
    }
}

/// Lets go as soon as the Mac is hot, and allows a hold again only after it has
/// been cool for a while, so it does not flip back and forth. `Instant` stands
/// still while the Mac sleeps, so sleep alone never counts as cooling down.
#[derive(Debug)]
pub struct HeatGate {
    cool_for: Duration,
    was_hot: bool,
    cool_since: Option<Instant>,
}

impl Default for HeatGate {
    fn default() -> Self {
        Self::with_cool_for(COOL_FOR)
    }
}

impl HeatGate {
    pub fn with_cool_for(cool_for: Duration) -> Self {
        Self {
            cool_for,
            was_hot: false,
            cool_since: None,
        }
    }

    pub fn may_hold(&mut self, hot: bool, now: Instant) -> bool {
        if hot {
            self.was_hot = true;
            self.cool_since = None;
        } else if self.was_hot {
            let since = *self.cool_since.get_or_insert(now);
            self.was_hot = now.duration_since(since) < self.cool_for;
        }
        !self.was_hot
    }
}

/// Keeps the Mac awake on AC power (lid closed included) while it lives, except
/// while the Mac is too hot. Dropping it ends the hold; so does this process
/// dying, through `caffeinate -w`.
pub struct AwakeGuard {
    stop: Option<Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl AwakeGuard {
    pub fn start(caffeinate: PathBuf, log: impl Fn(&str) + Send + 'static) -> Self {
        Self::start_with(caffeinate, CHECK_EVERY, is_hot, COOL_FOR, log)
    }

    pub fn start_with(
        caffeinate: PathBuf,
        every: Duration,
        hot: impl Fn() -> bool + Send + 'static,
        cool_for: Duration,
        log: impl Fn(&str) + Send + 'static,
    ) -> Self {
        let mut hold = Hold {
            caffeinate,
            child: None,
            gate: HeatGate::with_cool_for(cool_for),
            let_go: false,
        };
        // Held before the caller goes on, not whenever the thread first runs.
        hold.check(hot(), &log);
        let (stop, stopped) = channel::<()>();
        let thread = std::thread::spawn(move || {
            while stopped.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
                hold.check(hot(), &log);
            }
            hold.release();
        });
        Self {
            stop: Some(stop),
            thread: Some(thread),
        }
    }
}

impl Drop for AwakeGuard {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Hold {
    caffeinate: PathBuf,
    child: Option<Child>,
    gate: HeatGate,
    let_go: bool,
}

impl Hold {
    fn check(&mut self, hot: bool, log: &impl Fn(&str)) {
        if !self.gate.may_hold(hot, Instant::now()) {
            self.release();
            if !self.let_go {
                log("the Mac is too hot: letting it sleep");
            }
            self.let_go = true;
            return;
        }
        if std::mem::take(&mut self.let_go) {
            log("the Mac has cooled down: keeping it awake again");
        }
        let alive = matches!(self.child.as_mut().map(Child::try_wait), Some(Ok(None)));
        if !alive {
            self.child = Command::new(&self.caffeinate)
                .args(["-s", "-w", &std::process::id().to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok();
        }
    }

    fn release(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn heat_releases_at_once_and_holds_again_after_five_cool_minutes() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let mut g = HeatGate::default();
        assert!(g.may_hold(false, t0));
        assert!(!g.may_hold(true, at(10)));
        assert!(!g.may_hold(false, at(20)));
        assert!(!g.may_hold(false, at(319)));
        assert!(g.may_hold(false, at(320)));
    }

    #[test]
    fn a_new_spike_restarts_the_cool_down() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let mut g = HeatGate::default();
        assert!(!g.may_hold(true, t0));
        assert!(!g.may_hold(false, at(10)));
        assert!(!g.may_hold(true, at(200)));
        assert!(!g.may_hold(false, at(210)));
        assert!(!g.may_hold(false, at(320)));
        assert!(g.may_hold(false, at(510)));
    }

    #[test]
    fn scheduled_work_is_held_when_hot_or_low() {
        let ok = Power::default();
        let hot = Power { hot: true, ..ok };
        assert_eq!(hold_reason(&hot, true), Some("the Mac is too hot"));
        assert_eq!(hold_reason(&hot, false), Some("the Mac is too hot"));
        let saving = Power {
            low_power_mode: true,
            ..ok
        };
        assert_eq!(hold_reason(&saving, true), Some("Low Power Mode is on"));
        assert_eq!(hold_reason(&saving, false), None);
        let charge = |on_battery, percent| Power {
            on_battery,
            percent,
            ..ok
        };
        let low = charge(true, Some(19));
        assert_eq!(hold_reason(&low, true), Some("the battery is below 20%"));
        assert_eq!(hold_reason(&low, false), None);
        assert_eq!(hold_reason(&charge(true, Some(20)), true), None);
        assert_eq!(hold_reason(&charge(false, Some(3)), true), None);
        assert_eq!(hold_reason(&charge(true, None), true), None);
    }

    #[test]
    fn pmset_output_is_read() {
        let batt = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t19%; discharging; 1:02 remaining present: true\n";
        let p = parse_pmset(
            batt,
            "System-wide power settings:\n lowpowermode         1\n sleep 1\n",
        );
        assert_eq!(
            p,
            Power {
                hot: false,
                on_battery: true,
                percent: Some(19),
                low_power_mode: true
            }
        );
        let ac = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t100%; charged;\n";
        let p = parse_pmset(ac, " lowpowermode         0\n");
        assert!(!p.on_battery && !p.low_power_mode);
        assert_eq!(p.percent, Some(100));
        assert_eq!(parse_pmset("", ""), Power::default());
    }

    /// The OS binding itself: whatever machine runs this, a charge is a real percentage.
    #[test]
    fn the_current_reading_is_plausible() {
        assert!(current().percent.is_none_or(|n| n <= 100));
        assert_eq!(current().hot, is_hot());
    }

    use crate::run_control::process_alive;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    /// A `caffeinate` that records its pid and stays until killed.
    fn fake_caffeinate(dir: &Path) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let (exe, pids) = (dir.join("caffeinate"), dir.join("pids"));
        let script = format!(
            "#!/bin/sh\necho $$ >> '{}'\nexec sleep 60\n",
            pids.display()
        );
        std::fs::write(&exe, script).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        (exe, pids)
    }

    fn pids(file: &Path) -> Vec<i64> {
        std::fs::read_to_string(file)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.parse().ok())
            .collect()
    }

    fn wait_for(what: &str, ok: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while !ok() {
            assert!(Instant::now() < end, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    const EVERY: Duration = Duration::from_millis(20);
    const COOL: Duration = Duration::from_millis(100);

    #[test]
    fn the_guard_lets_go_when_hot_and_holds_again_when_cool() {
        let d = tempfile::tempdir().unwrap();
        let (exe, file) = fake_caffeinate(d.path());
        let hot = Arc::new(AtomicBool::new(false));
        let lines = Arc::new(Mutex::new(Vec::new()));
        let (h, l) = (hot.clone(), lines.clone());
        let _guard = AwakeGuard::start_with(
            exe,
            EVERY,
            move || h.load(Ordering::SeqCst),
            COOL,
            move |m| l.lock().unwrap().push(m.to_string()),
        );
        wait_for("the first hold", || pids(&file).len() == 1);
        let first = pids(&file)[0];
        assert!(process_alive(first));
        hot.store(true, Ordering::SeqCst);
        wait_for("the release", || !process_alive(first));
        hot.store(false, Ordering::SeqCst);
        wait_for("the second hold", || pids(&file).len() == 2);
        assert!(process_alive(pids(&file)[1]));
        assert_eq!(
            *lines.lock().unwrap(),
            [
                "the Mac is too hot: letting it sleep",
                "the Mac has cooled down: keeping it awake again"
            ]
        );
    }

    #[test]
    fn a_dead_or_missing_caffeinate_is_retried() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("caffeinate");
        let _guard = AwakeGuard::start_with(exe, EVERY, || false, COOL, |_| {});
        let (_, file) = fake_caffeinate(d.path());
        wait_for("a hold once it exists", || !pids(&file).is_empty());
        let first = pids(&file)[0];
        std::process::Command::new("kill")
            .arg(first.to_string())
            .status()
            .unwrap();
        wait_for("a new hold", || pids(&file).len() >= 2);
    }

    #[test]
    fn dropping_the_guard_ends_the_hold() {
        let d = tempfile::tempdir().unwrap();
        let (exe, file) = fake_caffeinate(d.path());
        let guard = AwakeGuard::start_with(exe, Duration::from_secs(30), || false, COOL, |_| {});
        wait_for("the hold", || !pids(&file).is_empty());
        let dropped = Instant::now();
        drop(guard);
        assert!(!process_alive(pids(&file)[0]));
        assert!(dropped.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn the_skip_switch_is_remembered_for_every_later_process() {
        let home = tempfile::tempdir().unwrap();
        let skip = || skip_low_power(home.path());
        assert!(skip(), "on until the user turns it off");
        remember_skip_low_power(home.path(), Some("0"));
        assert!(!skip());
        // A launchd tick knows nothing about the switch.
        remember_skip_low_power(home.path(), None);
        assert!(!skip());
        remember_skip_low_power(home.path(), Some("1"));
        assert!(skip());
    }

    #[test]
    fn low_power_mode_is_read_on_macs_with_a_high_power_mode() {
        let low = |s: &str| parse_pmset("", s).low_power_mode;
        assert!(low(" powermode            1\n"));
        assert!(!low(" powermode            0\n"));
        assert!(!low(" powermode            2\n"), "High Power Mode");
    }
}
