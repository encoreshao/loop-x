//! `loopx run` (`loopx run topic-loop` included), `loopx scheduler` and the internal
//! `loopx _entry` (replace `run-loop-now.sh`, `bin/loop_scheduler.py` and the
//! per-loop runner scripts).

use chrono::Local;
use loopx_core::run_loop::{self, RunLoopOpts};
use loopx_core::{ledger, loop_scheduler, loops_config, power, quota, run_queue, scheduler_health};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

fn code(c: i32) -> ExitCode {
    ExitCode::from(c.clamp(0, 255) as u8)
}

/// `loopx run <loop_name> [extra_args...]`: one registered loop's run, now.
pub fn run(args: &[String]) -> ExitCode {
    let Some(name) = args.first() else {
        eprintln!("Usage: loopx run <loop_name> [extra_args...]");
        return ExitCode::from(2);
    };
    code(run_loop::run_loop_now(
        &RunLoopOpts::real(),
        name,
        &args[1..],
    ))
}

/// `loopx _entry <entry_point> <run_id> [extra...]`: the process `loopx run`
/// supervises; not meant to be typed by hand.
pub fn entry(args: &[String]) -> ExitCode {
    let Some((entry_point, rest)) = args.split_first() else {
        eprintln!("Usage: loopx _entry <entry_point> <run_id> [extra_args...]");
        return ExitCode::from(2);
    };
    code(run_loop::run_entry(entry_point, rest))
}

/// `loopx scheduler`: the tick, run every minute. Queues every loop that is due
/// and not already queued or running, then makes sure a worker is draining the
/// queue; it never waits for a loop itself.
pub fn scheduler(args: &[String]) -> ExitCode {
    match args {
        [] => {}
        [cmd, rest @ ..] if cmd == "status" => return scheduler_status(rest),
        _ => {
            eprintln!("Usage: loopx scheduler [status [--json]]");
            return ExitCode::from(2);
        }
    }
    // One ticker at a time: the LoopX app and a launchd `loopx scheduler` may both
    // be on, and both would otherwise queue the same due loop.
    let Some(_poll) = loop_scheduler::try_lock_poll(&loop_scheduler::default_lock_path()) else {
        println!("loop_scheduler: another scheduler is already polling; skipping");
        return ExitCode::SUCCESS;
    };
    // Best-effort, idempotent: catches runs that predate loop.result events.
    ledger::run_startup_backfill(None, None);
    // Throttled to every few hours; never fails the tick.
    loopx_core::auth_health::register_sources(
        loopx_core::auth_health::config_sources(loopx_core::connectors_config::Paths::default())
            .with_selected_ai_cli(),
    );
    loopx_core::auth_health::run_if_due(None, None, None, None);
    let loops = match loops_config::list_loops(&loops_config::default_config_path(), None) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("loop_scheduler: could not load the loops registry: {e}");
            return ExitCode::SUCCESS;
        }
    };
    let queue = run_queue::RunQueue::new(run_queue::default_queue_path());
    // Only with no worker draining: one may have claimed an entry but not yet recorded its pid.
    if let Some(_worker) = loop_scheduler::try_lock_poll(&run_queue::default_worker_lock_path()) {
        let _ = queue.recover(
            &loop_scheduler::isoformat(Local::now().naive_local()),
            &|pid| loopx_core::run_control::process_alive(pid),
        );
    }
    loopx_core::run_control::settle_dead_runs(&loopx_core::config::home_dir());
    loopx_core::orchestrate::control::settle_dead(
        &loopx_core::orchestrate::control::runs_dir(),
        &loopx_core::run_control::process_alive,
    );
    // Near the AI subscription's usage limit: due loops stay due (and run once
    // it resets) instead of being queued now. Manual runs already queued still run.
    let cli = loopx_core::ai_cli_config::selected_cli();
    let pause = quota::active_pause(&quota::pause_path(), &cli, chrono::Utc::now());
    if let Some(p) = &pause {
        println!(
            "loop_scheduler: {cli} paused until {} ({}); nothing queued",
            p.until.with_timezone(&Local).format("%H:%M"),
            p.reason
        );
    }
    let home = loopx_core::config::home_dir();
    let passed = std::env::var("LOOPX_SKIP_LOW_POWER").ok();
    power::remember_skip_low_power(&home, passed.as_deref());
    let held = power::hold_reason(&power::current(), power::skip_low_power(&home));
    if let Some(why) = held {
        println!("loop_scheduler: {why}; nothing queued");
    }
    let queued = loop_scheduler::tick_enqueue(
        pause.is_some() || held.is_some(),
        || {
            loop_scheduler::enqueue_due_loops(
                &loops,
                &loop_scheduler::default_state_path(),
                &queue,
                Local::now().naive_local(),
            )
        },
        || {
            loop_scheduler::enqueue_event_loops(
                &loops,
                &loopx_core::runner_util::repo_root(),
                &loopx_core::events::default_events_dir(),
                &loopx_core::config::home_dir().join("event_triggers"),
                &queue,
                chrono::Utc::now(),
            )
        },
    );
    // Not held back by a usage pause: a person is waiting on these.
    let resumed = loopx_core::approval_park::tick(
        &loopx_core::approval_park::default_dir(),
        &loopx_core::approvals::default_dir(),
        &loopx_core::connectors_config::ConfigConnectors::real(),
        &queue,
        chrono::Utc::now(),
        &|m| eprintln!("loop_scheduler: {m}"),
    );
    let timed = fire_timers(&queue);
    let proposed = loopx_core::user_memory::refresh_if_due(
        &loopx_core::user_memory::Paths::live(),
        chrono::Utc::now(),
        &loopx_core::user_memory::sealed_distill,
        &|m| eprintln!("loop_scheduler: {m}"),
    );
    if !proposed.is_empty() {
        println!("loop_scheduler: proposed {} preference(s)", proposed.len());
    }
    let retired = loopx_core::learning::tidy_if_due(None, chrono::Utc::now());
    if !retired.is_empty() {
        println!("loop_scheduler: retired lessons {}", retired.join(", "));
    }
    let outbox = loopx_core::outbox::Outbox::real().tick(&loopx_core::connectors_config::live_send);
    if outbox != loopx_core::outbox::Tick::default() {
        println!(
            "loop_scheduler: outbox sent {}, retrying {}, failed {}",
            outbox.sent, outbox.retrying, outbox.failed
        );
    }
    let queued: Vec<String> = queued.into_iter().chain(resumed).chain(timed).collect();
    if !queued.is_empty() {
        println!("loop_scheduler: queued {}", queued.join(", "));
    }
    let heartbeat = scheduler_health::heartbeat_path(&loopx_core::config::home_dir());
    if let Err(e) = scheduler_health::record_tick(&heartbeat, Local::now().naive_local(), &queued) {
        eprintln!("loop_scheduler: could not record the tick: {e}");
    }
    // Held entries stay queued: no worker for them until the Mac is fit again.
    let waiting = queue.snapshot(0).queued;
    if waiting.iter().any(|e| held.is_none() || e.attended()) {
        start_worker_if_idle();
    }
    ExitCode::SUCCESS
}

/// Due timers: reminders go out through the outbox, wake-ups join the queue.
fn fire_timers(queue: &run_queue::RunQueue) -> Vec<String> {
    use loopx_core::outbox::{Outbox, Outgoing, Urgency};
    use loopx_core::timers::{self, Action};
    let remind = |t: &timers::Timer| {
        let urgent = matches!(t.action, Action::Remind { urgent: true });
        let msg = Outgoing {
            urgency: if urgent {
                Urgency::Urgent
            } else {
                Urgency::Routine
            },
            ..Outgoing::slack_text(&timers::reminder_text(t), None, None)
        };
        Outbox::real()
            .deliver(msg, &loopx_core::connectors_config::live_send)
            .handled()
    };
    let now = chrono::Utc::now();
    let stamp = loop_scheduler::isoformat(now.with_timezone(&Local).naive_local());
    let enqueue = |loop_name: &str, args: &[String]| {
        queue
            .enqueue_with_args(loop_name, args, run_queue::Reason::Timer, &stamp)
            .map(|_| ())
            .map_err(|e| e.to_string())
    };
    timers::tick(&timers::default_dir(), now, &remind, &enqueue, &|m| {
        eprintln!("loop_scheduler: {m}")
    })
}

/// `loopx scheduler status [--json]`: is the scheduler ticking, what is queued
/// and when each loop is next due. Exits 1 when it is not running correctly.
fn scheduler_status(args: &[String]) -> ExitCode {
    let json = match args {
        [] => false,
        [a] if a == "--json" => true,
        _ => {
            eprintln!("Usage: loopx scheduler status [--json]");
            return ExitCode::from(2);
        }
    };
    let report = scheduler_health::report(
        &loopx_core::config::home_dir(),
        Local::now().naive_local(),
        &loopx_core::run_control::process_alive,
    );
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
    } else {
        print!("{}", scheduler_health::render(&report));
    }
    if report["healthy"] == true {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// Starts a detached `loopx queue-worker` unless one already holds the worker
/// lock. Two ticks racing here is fine: the second worker finds the lock taken
/// and exits at once.
fn start_worker_if_idle() {
    use std::os::unix::process::CommandExt;
    let lock = run_queue::default_worker_lock_path();
    match loop_scheduler::try_lock_poll(&lock) {
        Some(guard) => drop(guard),
        None => return,
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut cmd = Command::new(exe);
    cmd.arg("queue-worker")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0);
    if let Err(e) = cmd.spawn() {
        eprintln!("loop_scheduler: could not start the queue worker: {e}");
    }
}

/// `loopx queue-worker`: drains the run queue, several loops at once, then exits.
/// Only one worker runs at a time (the worker lock).
pub fn queue_worker(_args: &[String]) -> ExitCode {
    let Some(_lock) = loop_scheduler::try_lock_poll(&run_queue::default_worker_lock_path()) else {
        return ExitCode::SUCCESS;
    };
    let queue = run_queue::RunQueue::new(run_queue::default_queue_path());
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "loopx".to_string());
    let now = || loop_scheduler::isoformat(Local::now().naive_local());
    // Different loops run side by side, up to the configured limit.
    let max_running = loopx_core::concurrency_config::current().loops;
    // Asked before every start, but `drain` looks for one ten times a second and
    // reading the battery runs `pmset`.
    let home = loopx_core::config::home_dir();
    let read = std::cell::Cell::new(None::<(Instant, bool)>);
    let hold = || match read.get() {
        Some((at, held)) if at.elapsed() < Duration::from_secs(5) => held,
        _ => {
            let held =
                power::hold_reason(&power::current(), power::skip_low_power(&home)).is_some();
            read.set(Some((Instant::now(), held)));
            held
        }
    };
    let ran = run_queue::drain(&queue, &now, max_running, &hold, &mut |entry| {
        spawn_run(&exe, entry)
    });
    if ran > 0 {
        println!("queue-worker: ran {ran} loop(s)");
    }
    ExitCode::SUCCESS
}

/// A child `loopx run <name>` in its own process group (so the dashboard's
/// Stop button can `killpg` it without hitting the worker). `LOOPX_RUN_REASON`
/// tells the run whether the scheduler started it (its precheck applies).
fn spawn_run(exe: &str, entry: &run_queue::Entry) -> std::io::Result<std::process::Child> {
    use std::os::unix::process::CommandExt;
    Command::new(exe)
        .args(["run", &entry.loop_name])
        .args(&entry.args)
        .env("LOOPX_RUN_REASON", &entry.reason)
        .process_group(0)
        .spawn()
}
