//! Debug servers stop themselves, so none is left behind by a debugging session:
//! when their binary is rebuilt, or when nobody has used them for a while. Only a
//! debug build in a sandbox (`LOOP_ENGINEERING_HOME` set) does this.

use axum::body::Body;
use axum::response::Response;
use axum::Router;
use http_body_util::BodyExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// How long without a request before the server quits.
    pub idle: Duration,
    /// How often both limits are checked.
    pub check: Duration,
}

/// `None` for a release build or outside a sandbox: that server never quits by itself.
pub fn limits_from_env() -> Option<Limits> {
    limits(cfg!(debug_assertions), |name| {
        std::env::var(name).ok().filter(|v| !v.is_empty())
    })
}

fn limits(debug_build: bool, var: impl Fn(&str) -> Option<String>) -> Option<Limits> {
    if !debug_build {
        return None;
    }
    var("LOOP_ENGINEERING_HOME")?;
    let ms = |name, default| {
        var(name)
            .and_then(|v| v.parse().ok())
            .map_or(default, Duration::from_millis)
    };
    Some(Limits {
        idle: ms("LOOPX_DEBUG_IDLE_MS", Duration::from_secs(30 * 60)),
        check: ms("LOOPX_DEBUG_CHECK_MS", Duration::from_secs(30)),
    })
}

/// Requests in progress, and when the last one ended. An open page counts for as
/// long as its event stream is open.
pub struct Activity(Mutex<(usize, Instant)>);

impl Default for Activity {
    fn default() -> Self {
        Self(Mutex::new((0, Instant::now())))
    }
}

impl Activity {
    fn change(&self, f: impl FnOnce(usize) -> usize) {
        let mut a = self.0.lock().unwrap_or_else(|e| e.into_inner());
        *a = (f(a.0), Instant::now());
    }

    fn idle_for(&self) -> Duration {
        match *self.0.lock().unwrap_or_else(|e| e.into_inner()) {
            (0, since) => since.elapsed(),
            _ => Duration::ZERO,
        }
    }
}

struct Open(Arc<Activity>);

impl Open {
    fn new(activity: &Arc<Activity>) -> Self {
        activity.change(|n| n + 1);
        Self(activity.clone())
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.change(|n| n - 1);
    }
}

/// Counts every request of `app` until its response has been sent or its client is gone.
pub fn count(app: Router, activity: Arc<Activity>) -> Router {
    app.layer(axum::middleware::from_fn(
        move |req: axum::extract::Request, next: axum::middleware::Next| {
            let open = Open::new(&activity);
            async move {
                let (parts, body) = next.run(req).await.into_parts();
                let body = Body::new(body.map_frame(move |frame| {
                    let _ = &open;
                    frame
                }));
                Response::from_parts(parts, body)
            }
        },
    ))
}

/// Which file is at `path` now; `None` when it is gone.
fn stamp(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.ino(), meta.modified().ok()))
}

/// Waits until the server should quit, and says why. `running` tells whether an
/// automation runs, which counts as use.
pub async fn wait(
    limits: Limits,
    exe: PathBuf,
    activity: Arc<Activity>,
    running: impl Fn() -> bool,
) -> &'static str {
    let built = stamp(&exe);
    loop {
        tokio::time::sleep(limits.check).await;
        if stamp(&exe) != built {
            return "its binary was rebuilt";
        }
        if activity.idle_for() >= limits.idle {
            if !running() {
                return "no requests for a while";
            }
            activity.change(|n| n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_sandboxed_debug_build_has_limits() {
        let sandbox = |n: &str| (n == "LOOP_ENGINEERING_HOME").then(|| "/tmp/x".to_string());
        assert_eq!(limits(true, |_| None), None);
        assert_eq!(limits(false, sandbox), None);
        let l = limits(true, sandbox).unwrap();
        assert_eq!((l.idle.as_secs(), l.check.as_secs()), (1800, 30));
    }

    #[tokio::test]
    async fn a_running_automation_keeps_an_unused_server_up() {
        let limits = Limits {
            idle: Duration::from_millis(50),
            check: Duration::from_millis(10),
        };
        let exe = std::env::current_exe().unwrap();
        let runs = std::cell::Cell::new(3);
        let why = wait(limits, exe, Arc::default(), || {
            runs.set(runs.get() - 1);
            runs.get() > 0
        });
        let started = Instant::now();
        assert_eq!(why.await, "no requests for a while");
        assert!(started.elapsed() >= Duration::from_millis(150));
    }
}
