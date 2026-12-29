//! `loopx issue`, `mr`, `gitlab` and `worktree`: typed arguments over the
//! handlers the old `issues`, `risk`, `gitlab <verb>`, `mr-fix` and
//! `worktree new` ran. Leaves turn their references back into the argv those
//! handlers take, so what they print is unchanged.

use super::loops::resolve;
use crate::{accounting_cmds, git_cmds, gitlab_cmd, issues_cmd, mr_fix_cmd};
use clap::{Args, Subcommand};
use loopx_core::cli_ref::{self, IssueRef, MrRef, ProjectRef};
use std::path::PathBuf;
use std::process::ExitCode;

const INSTANCE_HELP: &str = "Use this GitLab instance (from ~/.gitlab/config.json)";

#[derive(Args)]
pub struct IssueArgs {
    /// Use this GitLab instance (from ~/.gitlab/config.json)
    #[arg(long, global = true, value_name = "NAME", help = INSTANCE_HELP)]
    instance: Option<String>,
    #[command(subcommand)]
    cmd: IssueCmd,
}

#[derive(Subcommand)]
pub enum IssueCmd {
    /// List a project's issues (JSON)
    List {
        /// `<alias>` or `<instance>:<project_id>`
        #[arg(value_parser = cli_ref::parse_project)]
        project: ProjectRef,
        /// opened, closed or all (default: opened)
        #[arg(long, value_name = "STATE")]
        state: Option<String>,
        /// Only issues with this label (repeat for several)
        #[arg(long, value_name = "LABEL")]
        label: Vec<String>,
        /// Only issues assigned to this user
        #[arg(long, value_name = "USER")]
        assignee: Option<String>,
        /// Only issues opened by this user
        #[arg(long, value_name = "USER")]
        author: Option<String>,
    },
    /// Open issues assigned to a user, per project (JSON); no arguments = the configured user and projects
    Assigned {
        /// The GitLab username (default: `assignee_username` in projects.json)
        #[arg(long, value_name = "USER")]
        user: Option<String>,
        /// Project aliases (default: all of projects.json)
        projects: Vec<String>,
    },
    /// One issue with its comments (JSON), or its synced copy with `--cached`
    Get {
        /// `<project>#<iid>`, e.g. `web#42` or `gitlab:123#42`
        #[arg(value_parser = cli_ref::parse_issue)]
        issue: IssueRef,
        /// Read the synced local copy (no network call)
        #[arg(long)]
        cached: bool,
    },
    /// The synced issue's comments the loop has not seen yet (JSON)
    Comments {
        /// `<project>#<iid>`
        #[arg(value_parser = cli_ref::parse_issue)]
        issue: IssueRef,
        /// Leave out this user's comments
        #[arg(long, value_name = "USER")]
        exclude_author: Option<String>,
        /// Mark every comment as seen instead of listing them
        #[arg(long)]
        mark_seen: bool,
    },
    /// Save the images in the issue's description and comments (JSON of what was saved)
    Images {
        /// `<project>#<iid>`
        #[arg(value_parser = cli_ref::parse_issue)]
        issue: IssueRef,
    },
    /// Post a comment on an issue
    Comment {
        /// `<project>#<iid>`
        #[arg(value_parser = cli_ref::parse_issue)]
        issue: IssueRef,
        /// The comment
        #[arg(allow_hyphen_values = true)]
        text: String,
    },
    /// Issue statistics for a project (JSON)
    Stats {
        /// `<alias>` or `<instance>:<project_id>`
        #[arg(value_parser = cli_ref::parse_project)]
        project: ProjectRef,
        /// The last N days
        #[arg(long, value_name = "N")]
        days: Option<String>,
    },
    /// Score an issue's risk from its title and description (JSON)
    Risk {
        /// The issue title
        #[arg(long, allow_hyphen_values = true)]
        title: String,
        /// The issue description
        #[arg(long, allow_hyphen_values = true)]
        description: String,
    },
}

#[derive(Args)]
pub struct MrArgs {
    /// Use this GitLab instance (from ~/.gitlab/config.json)
    #[arg(long, global = true, value_name = "NAME", help = INSTANCE_HELP)]
    instance: Option<String>,
    #[command(subcommand)]
    cmd: MrCmd,
}

#[derive(Subcommand)]
pub enum MrCmd {
    /// List a project's merge requests (JSON)
    List {
        /// `<alias>` or `<instance>:<project_id>`
        #[arg(value_parser = cli_ref::parse_project)]
        project: ProjectRef,
        /// opened, merged, closed or all (default: opened)
        #[arg(long, value_name = "STATE")]
        state: Option<String>,
        /// Only merge requests assigned to this user
        #[arg(long, value_name = "USER")]
        assignee: Option<String>,
        /// Only merge requests opened by this user
        #[arg(long, value_name = "USER")]
        author: Option<String>,
    },
    /// One merge request with its changes (JSON)
    Get {
        /// `<project>!<iid>`, e.g. `web!7` or `gitlab:123!7`
        #[arg(value_parser = cli_ref::parse_mr)]
        mr: MrRef,
    },
    /// A merge request's unified diff
    Diff {
        /// `<project>!<iid>`
        #[arg(value_parser = cli_ref::parse_mr)]
        mr: MrRef,
    },
    /// Post a comment on a merge request
    Comment {
        /// `<project>!<iid>`
        #[arg(value_parser = cli_ref::parse_mr)]
        mr: MrRef,
        /// The comment
        #[arg(allow_hyphen_values = true)]
        text: String,
    },
    /// Open a merge request from a pushed branch, its description on stdin (JSON)
    Create {
        /// `<alias>` or `<instance>:<project_id>`
        #[arg(value_parser = cli_ref::parse_project)]
        project: ProjectRef,
        /// The branch to merge; it is removed when the merge request is merged
        #[arg(long, value_name = "BRANCH")]
        source: String,
        /// The branch to merge into
        #[arg(long, value_name = "BRANCH")]
        target: String,
        #[arg(long, allow_hyphen_values = true)]
        title: String,
    },
    /// Push a loop branch and open a merge request
    Open {
        repo_path: String,
        branch: String,
        target_branch: String,
        #[arg(allow_hyphen_values = true)]
        title: String,
    },
    /// Push new commits on a branch whose merge request already exists
    Push { repo_path: String, branch: String },
    /// Fix an open merge request's review feedback
    Fix {
        /// `<account:project!iid>`
        mr_ref: String,
        /// A CI failure file LoopX wrote in its jobs directory
        #[arg(long, value_name = "FILE")]
        ci_failure: Option<PathBuf>,
    },
}

#[derive(Args)]
pub struct GitlabArgs {
    /// Use this GitLab instance (from ~/.gitlab/config.json)
    #[arg(long, global = true, value_name = "NAME", help = INSTANCE_HELP)]
    instance: Option<String>,
    #[command(subcommand)]
    cmd: GitlabCmd,
}

#[derive(Subcommand)]
pub enum GitlabCmd {
    /// The authenticated GitLab user (JSON)
    Whoami,
    /// Configured GitLab instances
    Instances,
    /// Configured project aliases
    Projects,
    /// Fetch into the local cache
    #[command(subcommand)]
    Sync(SyncCmd),
    /// The local cache: `<get-issue|get-users|get-group|get-project|annotate-issue|annotate-project> ...`
    Cache {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}

#[derive(Subcommand)]
pub enum SyncCmd {
    /// An issue and its comments (and the loop's open merge request's notes)
    Issue {
        /// `<project>#<iid>`
        #[arg(value_parser = cli_ref::parse_issue)]
        issue: IssueRef,
    },
    /// A project and its members (and its parent group)
    Project {
        /// `<alias>` or `<instance>:<project_id>`
        #[arg(value_parser = cli_ref::parse_project)]
        project: ProjectRef,
    },
    /// A group and its members
    Group { group_path: String },
}

#[derive(Subcommand)]
pub enum WorktreeCmd {
    /// Create (or reuse) an issue's worktree: `<repo_path> <default_branch> <issue_iid> <worktree_root> [--linked <home_alias>]`
    Add {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}

fn s(x: &str) -> String {
    x.to_string()
}

/// An `<instance>:<project_id>` reference names its instance: a different
/// `--instance` is refused (exit 2) rather than silently dropped.
fn check_instance(project: Option<&ProjectRef>, flag: Option<&str>) -> Result<(), ExitCode> {
    match (project, flag) {
        (
            Some(ProjectRef::Id {
                instance,
                project_id,
            }),
            Some(f),
        ) if f != instance => {
            eprintln!(
                "loopx: --instance={f} contradicts '{instance}:{project_id}': drop --instance or use {f}:{project_id}"
            );
            Err(ExitCode::from(2))
        }
        _ => Ok(()),
    }
}

impl IssueCmd {
    fn project(&self) -> Option<&ProjectRef> {
        match self {
            IssueCmd::List { project, .. } | IssueCmd::Stats { project, .. } => Some(project),
            IssueCmd::Get { issue, .. }
            | IssueCmd::Comments { issue, .. }
            | IssueCmd::Images { issue }
            | IssueCmd::Comment { issue, .. } => Some(&issue.project),
            IssueCmd::Assigned { .. } | IssueCmd::Risk { .. } => None,
        }
    }
}

impl MrCmd {
    fn project(&self) -> Option<&ProjectRef> {
        match self {
            MrCmd::List { project, .. } | MrCmd::Create { project, .. } => Some(project),
            MrCmd::Get { mr } | MrCmd::Diff { mr } | MrCmd::Comment { mr, .. } => Some(&mr.project),
            MrCmd::Open { .. } | MrCmd::Push { .. } | MrCmd::Fix { .. } => None,
        }
    }
}

impl GitlabCmd {
    fn project(&self) -> Option<&ProjectRef> {
        match self {
            GitlabCmd::Sync(SyncCmd::Issue { issue }) => Some(&issue.project),
            GitlabCmd::Sync(SyncCmd::Project { project }) => Some(project),
            _ => None,
        }
    }
}

/// The old argv head for a project: an `<instance>:<project_id>` reference
/// becomes `--instance=<instance>` plus the numeric id, an alias goes through
/// (the handler resolves it, GitHub and `code_host` aliases included).
fn project_head(project: &ProjectRef, instance: Option<&str>) -> (Vec<String>, String) {
    match project {
        ProjectRef::Alias(a) => (
            instance
                .map(|i| format!("--instance={i}"))
                .into_iter()
                .collect(),
            a.clone(),
        ),
        ProjectRef::Id {
            instance,
            project_id,
        } => (vec![format!("--instance={instance}")], project_id.clone()),
    }
}

/// `[--instance=..] <verb> <project> <rest...>`
fn gitlab_argv(
    project: &ProjectRef,
    instance: Option<&str>,
    verb: &str,
    rest: Vec<String>,
) -> Vec<String> {
    let (mut argv, p) = project_head(project, instance);
    argv.push(s(verb));
    argv.push(p);
    argv.extend(rest);
    argv
}

fn filters(argv: &mut Vec<String>, assignee: Option<String>, author: Option<String>) {
    argv.extend(assignee.map(|u| format!("--assignee={u}")));
    argv.extend(author.map(|u| format!("--author={u}")));
}

/// The old `gitlab` argv for the verbs that fetch from the host.
pub(super) fn issue_argv(cmd: IssueCmd, instance: Option<&str>) -> Option<Vec<String>> {
    Some(match cmd {
        IssueCmd::List {
            project,
            state,
            label,
            assignee,
            author,
        } => {
            // Labels come after the state in the old form.
            let mut rest = vec![];
            if state.is_some() || !label.is_empty() {
                rest.push(state.unwrap_or_else(|| s("opened")));
            }
            rest.extend(label);
            filters(&mut rest, assignee, author);
            gitlab_argv(&project, instance, "list-issues", rest)
        }
        IssueCmd::Get { issue, cached } => gitlab_argv(
            &issue.project,
            instance,
            if cached { "cached-issue" } else { "get-issue" },
            vec![issue.iid.to_string()],
        ),
        IssueCmd::Comment { issue, text } => gitlab_argv(
            &issue.project,
            instance,
            "post-issue-comment",
            vec![issue.iid.to_string(), text],
        ),
        IssueCmd::Stats { project, days } => gitlab_argv(
            &project,
            instance,
            "aggregate-issues",
            days.into_iter().collect(),
        ),
        _ => return None,
    })
}

pub fn run_issue(a: IssueArgs) -> ExitCode {
    if let Err(code) = check_instance(a.cmd.project(), a.instance.as_deref()) {
        return code;
    }
    let instance = a.instance;
    match a.cmd {
        IssueCmd::Assigned { user, projects } => match (user, projects.len()) {
            (Some(u), _) => {
                issues_cmd::list(&std::iter::once(u).chain(projects).collect::<Vec<_>>())
            }
            (None, 0) => issues_cmd::list(&[]),
            // The old command took the user first; naming projects alone is its usage error.
            (None, _) => issues_cmd::list(&projects[..1]),
        },
        IssueCmd::Comments {
            issue,
            exclude_author,
            mark_seen,
        } => {
            let r = match resolve_ref(&issue.project, instance.as_deref()) {
                Ok(r) => r,
                Err(code) => return code,
            };
            let iid = issue.iid.to_string();
            if mark_seen {
                return issues_cmd::comments(&[s("mark-seen"), r.instance, r.project_id, iid]);
            }
            let mut argv = vec![r.instance, r.project_id, iid];
            argv.extend(exclude_author);
            issues_cmd::comments(&argv)
        }
        IssueCmd::Images { issue } => match resolve_ref(&issue.project, instance.as_deref()) {
            Ok(r) => issues_cmd::images(&[r.instance, r.project_id, issue.iid.to_string()]),
            Err(code) => code,
        },
        IssueCmd::Risk { title, description } => accounting_cmds::risk(&[
            s("score"),
            s("--title"),
            title,
            s("--description"),
            description,
        ]),
        other => match issue_argv(other, instance.as_deref()) {
            Some(argv) => gitlab_cmd::run(&argv),
            None => ExitCode::from(2),
        },
    }
}

/// Resolve a reference for a leaf that keys on `<instance> <project_id>`. An
/// alias resolves to one instance, so a different `--instance` is a usage
/// error, as [`check_instance`] makes it for `<instance>:<project_id>`.
fn resolve_ref(project: &ProjectRef, flag: Option<&str>) -> Result<cli_ref::Resolved, ExitCode> {
    let r = resolve(project).map_err(|e| {
        eprintln!("{e}");
        ExitCode::from(1)
    })?;
    if let (ProjectRef::Alias(alias), Some(f)) = (project, flag) {
        if f != r.instance {
            eprintln!(
                "loopx: --instance={f} contradicts '{alias}', which is on instance '{}': drop --instance",
                r.instance
            );
            return Err(ExitCode::from(2));
        }
    }
    Ok(r)
}

pub(super) fn mr_argv(cmd: MrCmd, instance: Option<&str>) -> Option<Vec<String>> {
    Some(match cmd {
        MrCmd::List {
            project,
            state,
            assignee,
            author,
        } => {
            let mut rest: Vec<String> = state.into_iter().collect();
            filters(&mut rest, assignee, author);
            gitlab_argv(&project, instance, "list-mrs", rest)
        }
        MrCmd::Get { mr } => gitlab_argv(&mr.project, instance, "get-mr", vec![mr.iid.to_string()]),
        MrCmd::Diff { mr } => {
            gitlab_argv(&mr.project, instance, "get-diff", vec![mr.iid.to_string()])
        }
        MrCmd::Comment { mr, text } => gitlab_argv(
            &mr.project,
            instance,
            "post-mr-comment",
            vec![mr.iid.to_string(), text],
        ),
        _ => return None,
    })
}

pub fn run_mr(a: MrArgs) -> ExitCode {
    if let Err(code) = check_instance(a.cmd.project(), a.instance.as_deref()) {
        return code;
    }
    match a.cmd {
        MrCmd::Create {
            project,
            source,
            target,
            title,
        } => {
            use std::io::{IsTerminal, Read};
            let mut stdin = std::io::stdin();
            if stdin.is_terminal() {
                eprintln!("Give the description on standard input, e.g. `loopx mr create ... < description.md`");
                return ExitCode::from(2);
            }
            let mut description = String::new();
            if let Err(e) = stdin.read_to_string(&mut description) {
                eprintln!("could not read the description: {e}");
                return ExitCode::from(1);
            }
            let rest = vec![source, target, title, description];
            gitlab_cmd::run(&gitlab_argv(
                &project,
                a.instance.as_deref(),
                "create-mr",
                rest,
            ))
        }
        MrCmd::Open {
            repo_path,
            branch,
            target_branch,
            title,
        } => git_cmds::mr_open(&[repo_path, branch, target_branch, title]),
        MrCmd::Push { repo_path, branch } => git_cmds::mr_push(&[repo_path, branch]),
        MrCmd::Fix { mr_ref, ci_failure } => {
            let mut argv = vec![s("run"), mr_ref];
            if let Some(f) = ci_failure {
                argv.push(s("--ci-failure"));
                argv.push(f.to_string_lossy().into_owned());
            }
            mr_fix_cmd::run(&argv)
        }
        other => match mr_argv(other, a.instance.as_deref()) {
            Some(argv) => gitlab_cmd::run(&argv),
            None => ExitCode::from(2),
        },
    }
}

pub(super) fn gitlab_verb_argv(cmd: GitlabCmd, instance: Option<&str>) -> Vec<String> {
    let head: Vec<String> = instance
        .map(|i| format!("--instance={i}"))
        .into_iter()
        .collect();
    let with = |verb: &str, rest: Vec<String>| {
        head.iter()
            .cloned()
            .chain(std::iter::once(s(verb)))
            .chain(rest)
            .collect::<Vec<_>>()
    };
    match cmd {
        GitlabCmd::Whoami => with("whoami", vec![]),
        GitlabCmd::Instances => with("list-instances", vec![]),
        GitlabCmd::Projects => with("list-projects", vec![]),
        // The cache commands ignore the instance flag.
        GitlabCmd::Cache { args } => std::iter::once(s("cache")).chain(args).collect(),
        GitlabCmd::Sync(SyncCmd::Issue { issue }) => gitlab_argv(
            &issue.project,
            instance,
            "sync-issue",
            vec![issue.iid.to_string()],
        ),
        GitlabCmd::Sync(SyncCmd::Project { project }) => {
            gitlab_argv(&project, instance, "sync-project", vec![])
        }
        GitlabCmd::Sync(SyncCmd::Group { group_path }) => with("sync-group", vec![group_path]),
    }
}

pub fn run_gitlab(a: GitlabArgs) -> ExitCode {
    if let Err(code) = check_instance(a.cmd.project(), a.instance.as_deref()) {
        return code;
    }
    gitlab_cmd::run(&gitlab_verb_argv(a.cmd, a.instance.as_deref()))
}

pub fn run_worktree(c: WorktreeCmd) -> ExitCode {
    let WorktreeCmd::Add { args } = c;
    git_cmds::worktree_new(&args)
}

#[cfg(test)]
mod tests {
    use super::super::{command, Cli, Command};
    use super::*;
    use clap::FromArgMatches;

    fn parse(args: &[&str]) -> Command {
        let argv = std::iter::once("loopx").chain(args.iter().copied());
        let m = command().get_matches_from(argv);
        Cli::from_arg_matches(&m).ok().unwrap().command
    }

    fn issue(args: &[&str]) -> Vec<String> {
        let Command::Issue(a) = parse(&[&["issue"], args].concat()) else {
            panic!()
        };
        issue_argv(a.cmd, a.instance.as_deref()).unwrap()
    }

    fn mr(args: &[&str]) -> Vec<String> {
        let Command::Mr(a) = parse(&[&["mr"], args].concat()) else {
            panic!()
        };
        mr_argv(a.cmd, a.instance.as_deref()).unwrap()
    }

    fn gitlab(args: &[&str]) -> Vec<String> {
        let Command::Gitlab(a) = parse(&[&["gitlab"], args].concat()) else {
            panic!()
        };
        gitlab_verb_argv(a.cmd, a.instance.as_deref())
    }

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn issue_leaves_become_the_old_gitlab_argv() {
        assert_eq!(issue(&["get", "web#4"]), v(&["get-issue", "web", "4"]));
        assert_eq!(
            issue(&["get", "web#4", "--cached", "--instance=x"]),
            v(&["--instance=x", "cached-issue", "web", "4"])
        );
        // An instance:project_id reference names its instance.
        assert_eq!(
            issue(&["get", "g:123#4"]),
            v(&["--instance=g", "get-issue", "123", "4"])
        );
        assert_eq!(
            issue(&["comment", "web#4", "-- dash"]),
            v(&["post-issue-comment", "web", "4", "-- dash"])
        );
        assert_eq!(
            issue(&["stats", "web", "--days", "14"]),
            v(&["aggregate-issues", "web", "14"])
        );
        assert_eq!(issue(&["stats", "web"]), v(&["aggregate-issues", "web"]));
    }

    #[test]
    fn issue_list_puts_state_then_labels_then_filters() {
        assert_eq!(issue(&["list", "web"]), v(&["list-issues", "web"]));
        assert_eq!(
            issue(&[
                "list",
                "web",
                "--state",
                "closed",
                "--label",
                "a",
                "--label",
                "b",
                "--assignee=u",
                "--author",
                "w"
            ]),
            v(&[
                "list-issues",
                "web",
                "closed",
                "a",
                "b",
                "--assignee=u",
                "--author=w"
            ])
        );
        // Labels without a state keep the old default.
        assert_eq!(
            issue(&["list", "web", "--label", "a"]),
            v(&["list-issues", "web", "opened", "a"])
        );
    }

    #[test]
    fn mr_and_gitlab_leaves_become_the_old_argv() {
        assert_eq!(mr(&["get", "web!7"]), v(&["get-mr", "web", "7"]));
        assert_eq!(
            mr(&["diff", "g:9!7"]),
            v(&["--instance=g", "get-diff", "9", "7"])
        );
        assert_eq!(
            mr(&["list", "web", "--state", "merged", "--author=u"]),
            v(&["list-mrs", "web", "merged", "--author=u"])
        );
        assert_eq!(
            gitlab(&["sync", "issue", "web#4", "--instance=x"]),
            v(&["--instance=x", "sync-issue", "web", "4"])
        );
        assert_eq!(
            gitlab(&["sync", "project", "g:5"]),
            v(&["--instance=g", "sync-project", "5"])
        );
        assert_eq!(gitlab(&["sync", "group", "g/x"]), v(&["sync-group", "g/x"]));
        assert_eq!(
            gitlab(&["--instance=x", "whoami"]),
            v(&["--instance=x", "whoami"])
        );
        assert_eq!(
            gitlab(&["cache", "get-issue", "g", "1", "2"]),
            v(&["cache", "get-issue", "g", "1", "2"])
        );
    }
}
