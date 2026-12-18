//! The 0.24 `loopx` permission lists, copied verbatim from base 050a4add
//! (`issue_runner.rs`, `topic_runner.rs`, `mr_fix/agent.rs`, `setup_doctor.rs`).
//! Test-only: the probe test computes "before" from these. Never edit them.

// ---- issue_runner.rs ----

/// `loopx` subcommands the agent may run. `mr` (opening the MR) is withheld in
/// gate mode, where the loop itself opens it after verification.
pub const AGENT_SUBCOMMANDS: [&str; 14] = [
    "config",
    "events",
    "notify",
    "gitlab",
    "issues",
    "memory",
    "memory-store",
    "risk",
    "status",
    "messages",
    "worktree",
    "screenshot",
    "timer add",
    "timer list",
];
/// The helpers an offline (golden eval) run keeps.
pub const OFFLINE_SUBCOMMANDS: [&str; 5] =
    ["config", "events", "risk", "memory-store", "memory get"];
/// What an offline run must never reach: GitLab, Slack, the live dashboard.
pub const OFFLINE_DENIED_SUBCOMMANDS: [&str; 5] =
    ["gitlab", "issues", "notify", "status", "messages"];

pub fn tool_patterns(exe: &str, subs: &[&str]) -> Vec<String> {
    subs.iter()
        .flat_map(|s| [format!("Bash(loopx {s}*)"), format!("Bash({exe} {s}*)")])
        .collect()
}

/// The `loopx` part of 0.24 `issue_runner::allowed_tools`.
pub fn issue_allowed(exe: &str, gate: bool, offline: bool) -> Vec<String> {
    let mut t = vec![];
    if offline {
        t.extend(tool_patterns(exe, &OFFLINE_SUBCOMMANDS));
    } else {
        t.extend(tool_patterns(exe, &AGENT_SUBCOMMANDS));
        if !gate {
            t.extend(tool_patterns(exe, &["mr"]));
        }
    }
    t
}

/// The `loopx` part of 0.24 `issue_runner::disallowed_tools`.
pub fn issue_denied(exe: &str, gate: bool, offline: bool) -> Vec<String> {
    let mut parts = vec![];
    if gate {
        parts.push(format!(
            "Bash(loopx mr open*) Bash({exe} mr open*) Bash(loopx mr push*) Bash({exe} mr push*)"
        ));
    }
    if offline {
        parts.extend(tool_patterns(exe, &OFFLINE_DENIED_SUBCOMMANDS));
    }
    parts
}

// ---- topic_runner.rs ----

/// `loopx` subcommands the topic agent may run (its only helpers).
pub const AGENT_BASH: [&str; 4] = ["topic config", "topic seen", "topic report", "status"];

pub fn topic_allowed(exe: &str) -> Vec<String> {
    let mut t = vec![];
    for sub in AGENT_BASH {
        t.push(format!("Bash(loopx {sub}*)"));
        t.push(format!("Bash({exe} {sub}*)"));
    }
    t
}

// ---- mr_fix/agent.rs ----

/// loopx subcommands denied by name (the announce command is the only one
/// allowed; these are listed so a broad future allow cannot reopen them).
pub const LOOPX_DENIED: [&str; 14] = [
    "gitlab",
    "mr ",
    "mr-fix run",
    "mr-fix stop",
    "issues",
    "notify",
    "slack",
    "status",
    "serve",
    "chat-tool",
    "config",
    "secrets",
    "worktree",
    "events",
];

/// The `loopx` part of 0.24 `fix_argv`'s allow list; `draft` is the plan draft path.
pub fn mr_fix_allowed(exe: &str, draft: &str) -> Vec<String> {
    vec![
        format!("Bash(loopx mr-fix announce {draft})"),
        format!("Bash({exe} mr-fix announce {draft})"),
        "Bash(loopx screenshot *)".into(),
        format!("Bash({exe} screenshot *)"),
    ]
}

pub fn mr_fix_denied(exe: &str) -> Vec<String> {
    let mut denied = vec![];
    for sub in LOOPX_DENIED {
        denied.push(format!("Bash(loopx {sub}*)"));
        denied.push(format!("Bash({exe} {sub}*)"));
    }
    denied
}

// ---- setup_doctor.rs ----

pub fn doctor_allowed(exe: &str) -> Vec<String> {
    let mut t: Vec<String> = [
        "Bash(loopx memory-store setup*)",
        "Bash(loopx memory-store list*)",
        "Bash(loopx events emit*)",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    t.extend(
        ["memory-store setup", "memory-store list", "events emit"]
            .iter()
            .map(|s| format!("Bash({exe} {s}*)")),
    );
    t
}

pub fn doctor_denied(exe: &str) -> Vec<String> {
    let mut parts = vec![];
    for pat in ["loopx gitlab*", "loopx notify*", "loopx mr*"] {
        parts.push(format!("Bash({pat})"));
        if let Some(rest) = pat.strip_prefix("loopx ") {
            parts.push(format!("Bash({exe} {rest})"));
        }
    }
    parts
}
