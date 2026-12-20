//! Open a GitLab merge request by pushing with push options. Mirrors
//! `bin/scripts/open_merge_request.sh`.

/// The loop may only ever push its own issue branches and orchestration
/// integration branches.
pub fn check_branch(branch: &str) -> Result<(), String> {
    if crate::providers::branch::is_any_loop_branch(branch)
        || crate::providers::branch::is_orchestration_branch(branch)
    {
        Ok(())
    } else {
        Err(format!("Refusing to push non-loop branch: {branch}"))
    }
}

/// The full `git` argv that pushes `branch` and asks GitLab to open an MR.
pub fn push_command(
    repo_path: &str,
    branch: &str,
    target_branch: &str,
    title: &str,
) -> Vec<String> {
    [
        "git",
        "-C",
        repo_path,
        "push",
        "origin",
        branch,
        "-o",
        "merge_request.create",
        "-o",
        &format!("merge_request.target={target_branch}"),
        "-o",
        &format!("merge_request.title={title}"),
        "-o",
        "merge_request.remove_source_branch",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// The `git` argv that only pushes `branch` (GitHub and other hosts: the
/// loop opens the pull request through the API afterwards).
pub fn branch_push_command(repo_path: &str, branch: &str) -> Vec<String> {
    ["git", "-C", repo_path, "push", "-u", "origin", branch]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loop_issue_branches_pass() {
        for good in [
            "loop/issue-5",
            "feature#5-dark-mode",
            "bug#1303-dashboard-scrollbar",
            "loopx/orch-20261220-141503-a3f9",
        ] {
            assert!(check_branch(good).is_ok(), "{good}");
        }
        for bad in [
            "staging",
            "feature#",
            "feat#5",
            "bug#5-Has Space",
            "main",
            "loop/issues-1",
            "xloop/issue-1",
            "loop-issue-1",
            "loopx/orch-20261220-141503-a3f9-api",
            "loopx/orch-main",
            "loopx/orch-",
            "",
        ] {
            assert!(check_branch(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn push_command_matches_script_argv() {
        let argv = push_command("/r", "loop/issue-5", "main", "My title");
        assert_eq!(
            argv[..6],
            ["git", "-C", "/r", "push", "origin", "loop/issue-5"]
        );
        assert_eq!(argv[9], "merge_request.target=main");
        assert_eq!(argv[11], "merge_request.title=My title");
        assert_eq!(argv.last().unwrap(), "merge_request.remove_source_branch");
    }

    #[test]
    fn branch_push_has_no_gitlab_push_options() {
        assert_eq!(
            branch_push_command("/r", "loop/issue-5"),
            ["git", "-C", "/r", "push", "-u", "origin", "loop/issue-5"]
        );
    }
}
