//! Heat and battery: when LoopX may keep the Mac awake, and when work nobody is
//! waiting for should not start.

use std::time::{Duration, Instant};

/// How long the Mac must stay cool before LoopX holds it awake again.
const COOL_FOR: Duration = Duration::from_secs(300);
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
        std::process::Command::new("/usr/bin/pmset")
            .args(args)
            .stdin(std::process::Stdio::null())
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
            words.next() == Some("lowpowermode") && words.next() == Some("1")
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

/// The Mac app passes its "Skip on low battery" switch as `LOOPX_SKIP_LOW_POWER`;
/// without it (launchd, a terminal) the skip is on.
pub fn skip_low_power_from_env() -> bool {
    std::env::var("LOOPX_SKIP_LOW_POWER").as_deref() != Ok("0")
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
}
