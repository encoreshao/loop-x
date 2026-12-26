//! The loop definitions and agent instructions the built-in runners read from
//! `<root>/loops/..` and `<root>/instructions/loopx/..`. A checkout has them on
//! disk; an installed binary (DMG) runs against `~/.loopx`, which has neither,
//! so the binary carries a copy and seeds it into the root before a run.

use std::path::Path;

const FILES: &[(&str, &str)] = &[
    (
        "instructions/loopx/gitlab-issue.md",
        include_str!("../../../instructions/loopx/gitlab-issue.md"),
    ),
    (
        "instructions/loopx/issue-planner.md",
        include_str!("../../../instructions/loopx/issue-planner.md"),
    ),
    (
        "instructions/loopx/issue-coder.md",
        include_str!("../../../instructions/loopx/issue-coder.md"),
    ),
    (
        "instructions/loopx/issue-planner-linked.md",
        include_str!("../../../instructions/loopx/issue-planner-linked.md"),
    ),
    (
        "instructions/loopx/issue-coder-linked.md",
        include_str!("../../../instructions/loopx/issue-coder-linked.md"),
    ),
    (
        "instructions/loopx/issue-tester.md",
        include_str!("../../../instructions/loopx/issue-tester.md"),
    ),
    (
        "instructions/loopx/mr-feedback-plan-linked.md",
        include_str!("../../../instructions/loopx/mr-feedback-plan-linked.md"),
    ),
    (
        "instructions/loopx/mr-feedback-plan.md",
        include_str!("../../../instructions/loopx/mr-feedback-plan.md"),
    ),
    (
        "instructions/loopx/mr-feedback-execute.md",
        include_str!("../../../instructions/loopx/mr-feedback-execute.md"),
    ),
    (
        "instructions/loopx/mr-feedback-validate.md",
        include_str!("../../../instructions/loopx/mr-feedback-validate.md"),
    ),
    (
        "instructions/loopx/orchestrate-planner.md",
        include_str!("../../../instructions/loopx/orchestrate-planner.md"),
    ),
    (
        "instructions/loopx/orchestrate-worker.md",
        include_str!("../../../instructions/loopx/orchestrate-worker.md"),
    ),
    (
        "instructions/loopx/orchestrate-integrator.md",
        include_str!("../../../instructions/loopx/orchestrate-integrator.md"),
    ),
    (
        "instructions/loopx/mr-fix.md",
        include_str!("../../../instructions/loopx/mr-fix.md"),
    ),
    (
        "instructions/loopx/release-mr.md",
        include_str!("../../../instructions/loopx/release-mr.md"),
    ),
    (
        "instructions/loopx/release-mr-refine.md",
        include_str!("../../../instructions/loopx/release-mr-refine.md"),
    ),
    (
        "instructions/loopx/inbox-triage.md",
        include_str!("../../../instructions/loopx/inbox-triage.md"),
    ),
    (
        "instructions/loopx/todo-reply.md",
        include_str!("../../../instructions/loopx/todo-reply.md"),
    ),
    (
        "instructions/loopx/setup-doctor.md",
        include_str!("../../../instructions/loopx/setup-doctor.md"),
    ),
    (
        "instructions/loopx/topic-monitor.md",
        include_str!("../../../instructions/loopx/topic-monitor.md"),
    ),
    (
        "loops/calendar-prep/loop.yaml",
        include_str!("../../../loops/calendar-prep/loop.yaml"),
    ),
    (
        "loops/calendar-prep/prompt.md",
        include_str!("../../../loops/calendar-prep/prompt.md"),
    ),
    (
        "loops/calendar-prep/notes-prompt.md",
        include_str!("../../../loops/calendar-prep/notes-prompt.md"),
    ),
    (
        "loops/custom/loop.yaml",
        include_str!("../../../loops/custom/loop.yaml"),
    ),
    (
        "loops/custom/prompt.md",
        include_str!("../../../loops/custom/prompt.md"),
    ),
    (
        "loops/daily-digest/loop.yaml",
        include_str!("../../../loops/daily-digest/loop.yaml"),
    ),
    (
        "loops/daily-digest/prompt.md",
        include_str!("../../../loops/daily-digest/prompt.md"),
    ),
    (
        "loops/gitlab-issue/loop.yaml",
        include_str!("../../../loops/gitlab-issue/loop.yaml"),
    ),
    (
        "loops/inbox-triage/loop.yaml",
        include_str!("../../../loops/inbox-triage/loop.yaml"),
    ),
    (
        "loops/linkedin-autopilot/loop.yaml",
        include_str!("../../../loops/linkedin-autopilot/loop.yaml"),
    ),
    (
        "loops/linkedin-autopilot/prompt.md",
        include_str!("../../../loops/linkedin-autopilot/prompt.md"),
    ),
    (
        "loops/mr-autofix/loop.yaml",
        include_str!("../../../loops/mr-autofix/loop.yaml"),
    ),
    (
        "loops/mr-review/loop.yaml",
        include_str!("../../../loops/mr-review/loop.yaml"),
    ),
    (
        "loops/mr-review/prompt.md",
        include_str!("../../../loops/mr-review/prompt.md"),
    ),
    (
        "loops/pipeline-doctor/loop.yaml",
        include_str!("../../../loops/pipeline-doctor/loop.yaml"),
    ),
    (
        "loops/pipeline-doctor/prompt.md",
        include_str!("../../../loops/pipeline-doctor/prompt.md"),
    ),
    (
        "loops/release-notes/loop.yaml",
        include_str!("../../../loops/release-notes/loop.yaml"),
    ),
    (
        "loops/release-notes/prompt.md",
        include_str!("../../../loops/release-notes/prompt.md"),
    ),
    (
        "loops/rss-watch/loop.yaml",
        include_str!("../../../loops/rss-watch/loop.yaml"),
    ),
    (
        "loops/rss-watch/prompt.md",
        include_str!("../../../loops/rss-watch/prompt.md"),
    ),
    (
        "loops/stale-sweeper/loop.yaml",
        include_str!("../../../loops/stale-sweeper/loop.yaml"),
    ),
    (
        "loops/topic-monitor/loop.yaml",
        include_str!("../../../loops/topic-monitor/loop.yaml"),
    ),
];

const VERSION_MARKER: &str = ".loopx-bundled-version";

/// The bundled text of `rel` (e.g. `loops/mr-autofix/loop.yaml`).
pub fn text(rel: &str) -> Option<&'static str> {
    FILES.iter().find(|(r, _)| *r == rel).map(|(_, t)| *t)
}

/// Write the bundled files under `root`. A git checkout (`.git` present) is
/// never touched, so development edits stay authoritative. Elsewhere, missing
/// files are created (existing ones are kept) and, after an upgrade (a marker from
/// another version or bundled text), the files are refreshed so the instructions match the binary. Best effort.
pub fn seed(root: &Path) {
    if root.join(".git").exists() {
        return;
    }
    let version = stamp();
    let marker = root.join(VERSION_MARKER);
    // No marker means files already there came from an install script or the user:
    // fill in what is missing, never overwrite. Only a marker from another version
    // marks the bundled copies as outdated.
    let recorded = std::fs::read_to_string(&marker).ok();
    let stale = recorded.as_deref().is_some_and(|v| v != version);
    for (rel, text) in FILES {
        let path = root.join(rel);
        if path.exists() && !stale {
            continue;
        }
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&path, text);
    }
    if recorded.as_deref() != Some(version.as_str()) {
        let _ = std::fs::write(&marker, version);
    }
}

/// The crate version plus a digest of the bundled text, so a rebuild that
/// changes an instruction without bumping the version still refreshes it.
fn stamp() -> String {
    // FNV-1a: stable across builds and toolchains, unlike `DefaultHasher`.
    let mut h: u64 = 0xcbf29ce484222325;
    for (rel, text) in FILES {
        for b in rel.bytes().chain([0]).chain(text.bytes()).chain([0]) {
            h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
        }
    }
    format!("{}+{h:016x}", env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_loop_definition_and_instruction_in_the_repo_is_bundled() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for dir in ["loops", "instructions/loopx"] {
            for entry in walk(&repo.join(dir)) {
                let rel = entry.strip_prefix(&repo).unwrap().to_str().unwrap();
                assert!(FILES.iter().any(|(r, _)| *r == rel), "{rel} is not bundled");
            }
        }
    }

    #[test]
    fn bundled_issue_definition_audits_clean_with_mcp_servers() {
        let (_, text) = FILES
            .iter()
            .find(|(r, _)| *r == "loops/gitlab-issue/loop.yaml")
            .expect("bundled");
        let d = crate::loop_definition::LoopDefinition::from_yaml_str(text, "bundled").unwrap();
        assert_eq!(d.mcp_servers, vec!["playwright"]);
        let report = crate::loop_audit::audit_definition(&d);
        assert!(
            !report.has_fail(),
            "{}",
            crate::loop_audit::format_report(&report)
        );
        assert_eq!(
            report.check("mcp_servers").unwrap().status,
            crate::loop_audit::CheckStatus::Pass
        );
    }

    #[test]
    fn bundled_autofix_definition_audits_clean() {
        let (_, text) = FILES
            .iter()
            .find(|(r, _)| *r == "loops/mr-autofix/loop.yaml")
            .expect("bundled");
        let d = crate::loop_definition::LoopDefinition::from_yaml_str(text, "bundled").unwrap();
        assert_eq!(d.name, "mr-autofix-loop");
        assert_eq!(d.trigger.on.as_deref(), Some("pipeline_doctor.diagnosed"));
        assert_eq!(d.stop_conditions.max_iterations, 1);
        assert_eq!(d.stop_conditions.max_cost_usd, 10.0);
        let report = crate::loop_audit::audit_definition(&d);
        assert!(
            !report.has_fail(),
            "{}",
            crate::loop_audit::format_report(&report)
        );
        let sub = crate::event_triggers::subscription_of("mr-autofix-loop", &d).unwrap();
        let ev = |data: serde_json::Value| serde_json::json!({"event_type": "pipeline_doctor.diagnosed", "data": data});
        assert!(crate::event_triggers::matches(
            &sub,
            &ev(serde_json::json!({"mr_owned_by_loop": true, "category": "test_failure"}))
        ));
        for data in [
            serde_json::json!({"mr_owned_by_loop": false, "category": "lint"}),
            serde_json::json!({"mr_owned_by_loop": true, "category": "flaky"}),
            serde_json::json!({"mr_owned_by_loop": true, "category": "infra"}),
        ] {
            assert!(!crate::event_triggers::matches(&sub, &ev(data)));
        }
    }

    fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push(p);
            }
        }
        out
    }

    #[test]
    fn seeds_an_install_root_that_has_no_loops_or_instructions() {
        let root = tempfile::tempdir().unwrap();
        seed(root.path());
        for rel in [
            "loops/topic-monitor/loop.yaml",
            "instructions/loopx/topic-monitor.md",
        ] {
            assert!(root.path().join(rel).is_file(), "{rel} missing");
        }
        assert!(crate::loop_definition::LoopDefinition::from_yaml(
            &root.path().join("loops/topic-monitor/loop.yaml")
        )
        .is_ok());
    }

    #[test]
    fn refreshes_after_an_upgrade_but_not_within_a_version() {
        let root = tempfile::tempdir().unwrap();
        seed(root.path());
        let md = root.path().join("instructions/loopx/topic-monitor.md");
        std::fs::write(&md, "local edit").unwrap();
        seed(root.path());
        assert_eq!(std::fs::read_to_string(&md).unwrap(), "local edit");
        std::fs::write(root.path().join(VERSION_MARKER), "0.0.0").unwrap();
        seed(root.path());
        assert_ne!(std::fs::read_to_string(&md).unwrap(), "local edit");
    }

    #[test]
    fn refreshes_when_the_bundled_text_changed_under_the_same_version() {
        // A rebuild that changes an instruction file without bumping the
        // crate version must still replace the stale copy.
        let root = tempfile::tempdir().unwrap();
        seed(root.path());
        let md = root.path().join("instructions/loopx/gitlab-issue.md");
        std::fs::write(&md, "stale copy").unwrap();
        std::fs::write(root.path().join(VERSION_MARKER), env!("CARGO_PKG_VERSION")).unwrap();
        seed(root.path());
        assert_ne!(std::fs::read_to_string(&md).unwrap(), "stale copy");
    }

    #[test]
    fn a_root_without_a_marker_keeps_the_files_it_already_has() {
        let root = tempfile::tempdir().unwrap();
        let yaml = root.path().join("loops/gitlab-issue/loop.yaml");
        std::fs::create_dir_all(yaml.parent().unwrap()).unwrap();
        std::fs::write(&yaml, "local edit").unwrap();
        seed(root.path());
        assert_eq!(std::fs::read_to_string(&yaml).unwrap(), "local edit");
        assert!(root.path().join("loops/topic-monitor/loop.yaml").is_file());
    }

    #[test]
    fn never_touches_a_git_checkout() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join(".git")).unwrap();
        seed(root.path());
        assert!(!root.path().join("loops").exists());
    }
}
