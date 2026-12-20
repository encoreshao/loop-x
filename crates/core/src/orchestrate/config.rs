//! Orchestration limits (`<LOOP_ENGINEERING_HOME>/orchestrate.json`). A missing or
//! unreadable file, or a value out of range, falls back to its default.

use crate::config::home_dir;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// A plan with more subtasks than this waits for approval (0 = always ask).
    pub ask_above_workers: usize,
    /// A plan whose `subtasks × worker_budget_usd` is above this waits for approval.
    pub ask_above_budget_usd: f64,
    pub max_parallel_workers: usize,
    /// Per-agent cap: the planner, each worker, the integrator.
    pub worker_budget_usd: f64,
    pub max_subtasks: usize,
}

pub const DEFAULTS: Settings = Settings {
    ask_above_workers: 3,
    ask_above_budget_usd: 5.0,
    max_parallel_workers: 3,
    worker_budget_usd: 2.0,
    max_subtasks: 6,
};

pub fn default_config_path() -> PathBuf {
    home_dir().join("orchestrate.json")
}

const WORKERS: (&str, usize, usize) = ("ask_above_workers", 0, 10);
const BUDGET: (&str, f64, f64) = ("ask_above_budget_usd", 0.0, 100.0);
const PARALLEL: (&str, usize, usize) = ("max_parallel_workers", 1, 10);
const WORKER_BUDGET: (&str, f64, f64) = ("worker_budget_usd", 0.5, 20.0);
const SUBTASKS: (&str, usize, usize) = ("max_subtasks", 1, 10);

fn read_object(path: &Path) -> Map<String, Value> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| match v {
            Value::Object(m) => Some(m),
            _ => None,
        })
        .unwrap_or_default()
}

fn count(m: &Map<String, Value>, (key, lo, hi): (&str, usize, usize), default: usize) -> usize {
    m.get(key)
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .filter(|n| (lo..=hi).contains(n))
        .unwrap_or(default)
}

fn usd(m: &Map<String, Value>, (key, lo, hi): (&str, f64, f64), default: f64) -> f64 {
    m.get(key)
        .and_then(Value::as_f64)
        .filter(|n| (lo..=hi).contains(n))
        .unwrap_or(default)
}

pub fn load(path: &Path) -> Settings {
    let m = read_object(path);
    Settings {
        ask_above_workers: count(&m, WORKERS, DEFAULTS.ask_above_workers),
        ask_above_budget_usd: usd(&m, BUDGET, DEFAULTS.ask_above_budget_usd),
        max_parallel_workers: count(&m, PARALLEL, DEFAULTS.max_parallel_workers),
        worker_budget_usd: usd(&m, WORKER_BUDGET, DEFAULTS.worker_budget_usd),
        max_subtasks: count(&m, SUBTASKS, DEFAULTS.max_subtasks),
    }
}

/// [`load`] against [`default_config_path`] (resolved now).
pub fn current() -> Settings {
    load(&default_config_path())
}

/// Saves all five; `Err` names the first one out of range.
pub fn save(s: &Settings, path: &Path) -> Result<(), String> {
    for (key, lo, hi, n) in [
        (
            WORKERS.0,
            WORKERS.1 as f64,
            WORKERS.2 as f64,
            s.ask_above_workers as f64,
        ),
        (BUDGET.0, BUDGET.1, BUDGET.2, s.ask_above_budget_usd),
        (
            PARALLEL.0,
            PARALLEL.1 as f64,
            PARALLEL.2 as f64,
            s.max_parallel_workers as f64,
        ),
        (
            WORKER_BUDGET.0,
            WORKER_BUDGET.1,
            WORKER_BUDGET.2,
            s.worker_budget_usd,
        ),
        (
            SUBTASKS.0,
            SUBTASKS.1 as f64,
            SUBTASKS.2 as f64,
            s.max_subtasks as f64,
        ),
    ] {
        if !(lo..=hi).contains(&n) {
            return Err(format!("{key} must be between {lo} and {hi}, not {n}"));
        }
    }
    let mut m = read_object(path);
    m.insert(WORKERS.0.into(), json!(s.ask_above_workers));
    m.insert(BUDGET.0.into(), json!(s.ask_above_budget_usd));
    m.insert(PARALLEL.0.into(), json!(s.max_parallel_workers));
    m.insert(WORKER_BUDGET.0.into(), json!(s.worker_budget_usd));
    m.insert(SUBTASKS.0.into(), json!(s.max_subtasks));
    crate::file_lock::write_atomic(
        path,
        crate::pyjson::to_string_pretty(&Value::Object(m)).as_bytes(),
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_or_broken_file_gives_the_defaults() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("orchestrate.json");
        assert_eq!(load(&p), DEFAULTS);
        std::fs::write(&p, "{nope").unwrap();
        assert_eq!(load(&p), DEFAULTS);
        assert_eq!(DEFAULTS.ask_above_workers, 3);
        assert_eq!(DEFAULTS.ask_above_budget_usd, 5.0);
        assert_eq!(DEFAULTS.max_parallel_workers, 3);
        assert_eq!(DEFAULTS.worker_budget_usd, 2.0);
        assert_eq!(DEFAULTS.max_subtasks, 6);
    }

    #[test]
    fn saved_settings_load_back_and_other_keys_survive() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("orchestrate.json");
        std::fs::write(&p, r#"{"note": "kept"}"#).unwrap();
        let s = Settings {
            ask_above_workers: 0,
            ask_above_budget_usd: 12.5,
            max_parallel_workers: 5,
            worker_budget_usd: 0.5,
            max_subtasks: 10,
        };
        save(&s, &p).unwrap();
        assert_eq!(load(&p), s);
        let raw: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(raw["note"], "kept");
    }

    #[test]
    fn each_bad_value_falls_back_alone_and_is_refused_on_save() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("orchestrate.json");
        std::fs::write(
            &p,
            r#"{"ask_above_workers": 11, "ask_above_budget_usd": "5", "max_parallel_workers": 0,
                "worker_budget_usd": 0.1, "max_subtasks": 4}"#,
        )
        .unwrap();
        assert_eq!(
            load(&p),
            Settings {
                max_subtasks: 4,
                ..DEFAULTS
            }
        );
        let e = save(
            &Settings {
                worker_budget_usd: 25.0,
                ..DEFAULTS
            },
            &p,
        )
        .unwrap_err();
        assert!(
            e.contains("worker_budget_usd") && e.contains("0.5") && e.contains("20"),
            "{e}"
        );
        assert!(save(
            &Settings {
                max_parallel_workers: 11,
                ..DEFAULTS
            },
            &p
        )
        .is_err());
        assert!(save(
            &Settings {
                ask_above_budget_usd: f64::NAN,
                ..DEFAULTS
            },
            &p
        )
        .is_err());
    }
}
