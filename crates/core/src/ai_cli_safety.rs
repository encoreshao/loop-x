//! How much each AI CLI can be fenced in at each place loopx calls one.
//!
//! `claude` takes a per-tool allowlist, so every call site is `Restricted`.
//! The other CLIs have no equivalent, so they run `Unrestricted` and the
//! dashboard shows [`warning`] before the user picks one.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallSite {
    GitlabLoop,
    TopicMonitor,
    CalendarPrep,
    InboxTriage,
    Chat,
    /// LoopKit plugins (calendar prep, RSS watch, ...) and LinkedIn extraction.
    Plugin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restriction {
    Restricted,
    Unrestricted,
}

/// The CLI a call site really runs: chat and the sealed calls (inbox triage,
/// plugins) keep Claude Code when the selected CLI cannot take part in them.
fn runs_on(cli: &str, site: CallSite) -> &str {
    match site {
        CallSite::Chat => crate::chat::chat_cli(cli),
        CallSite::InboxTriage | CallSite::CalendarPrep | CallSite::Plugin => {
            crate::agents::sealed::sealed_cli(cli)
        }
        CallSite::GitlabLoop | CallSite::TopicMonitor => cli,
    }
}

pub fn restriction(cli: &str, site: CallSite) -> Restriction {
    if crate::agents::capabilities(runs_on(cli, site)).tool_allowlist {
        Restriction::Restricted
    } else {
        Restriction::Unrestricted
    }
}

/// English text for an unrestricted combination; the UI translates it.
pub fn warning(cli: &str, site: CallSite) -> Option<&'static str> {
    if restriction(cli, site) == Restriction::Restricted {
        return None;
    }
    Some(match runs_on(cli, site) {
        "codex" if site == CallSite::Chat => {
            "Codex gives the model a shell and records prompts, including email text, under ~/.codex/sessions. In chat, its sandbox also blocks actions that change loopx settings directly (enabling or disabling automations, saving projects): use the Settings pages or switch CLI for those."
        }
        "codex" => {
            "Codex gives the model a shell and records prompts, including email text, under ~/.codex/sessions."
        }
        "gemini" => {
            "Gemini CLI cannot be limited to a fixed set of tools here, so the model runs with its full tool access. In automations, LoopX runs it in a macOS sandbox: it can write only to its work folders and cannot read credential files such as SSH keys."
        }
        "kimi" => {
            "Kimi CLI cannot be limited to a fixed set of tools here, so the model runs with its full tool access. In automations, LoopX runs it in a macOS sandbox: it can write only to its work folders and cannot read credential files such as SSH keys."
        }
        "cursor" => {
            "Cursor Agent cannot be limited to a fixed set of tools here, so the model runs with its full tool access. In automations, LoopX runs it in a macOS sandbox: it can write only to its work folders and cannot read credential files such as SSH keys."
        }
        "grok" => {
            "Grok CLI cannot be limited to a fixed set of tools here, so the model runs with its full tool access. In automations, LoopX runs it in a macOS sandbox: it can write only to its work folders and cannot read credential files such as SSH keys."
        }
        "acp" => {
            "An ACP agent decides for itself which tool calls it asks about, so it cannot be limited to a fixed set of tools here. LoopX refuses the file changes it is asked about outside the run's folders. In automations, LoopX runs it in a macOS sandbox: it can write only to its work folders and cannot read credential files such as SSH keys. Chat, Inbox Triage and plugins stay on Claude Code."
        }
        _ => "This AI CLI cannot be limited to a fixed set of tools here.",
    })
}

/// Newer integrations that have had less real-world use.
pub fn experimental(cli: &str) -> bool {
    crate::agents::capabilities(cli).experimental
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITES: [CallSite; 6] = [
        CallSite::GitlabLoop,
        CallSite::TopicMonitor,
        CallSite::CalendarPrep,
        CallSite::InboxTriage,
        CallSite::Chat,
        CallSite::Plugin,
    ];

    #[test]
    fn claude_is_restricted_everywhere_and_needs_no_warning() {
        for site in SITES {
            assert_eq!(restriction("claude", site), Restriction::Restricted);
            assert_eq!(warning("claude", site), None);
        }
    }

    #[test]
    fn other_clis_are_unrestricted_and_warn() {
        for cli in ["codex", "gemini", "kimi", "cursor", "grok"] {
            for site in SITES {
                assert_eq!(restriction(cli, site), Restriction::Unrestricted);
                assert!(warning(cli, site).is_some(), "{cli}");
            }
        }
        assert_eq!(
            restriction("codex", CallSite::InboxTriage),
            Restriction::Unrestricted
        );
    }

    #[test]
    fn acp_warns_only_where_it_runs() {
        for site in [CallSite::GitlabLoop, CallSite::TopicMonitor] {
            assert_eq!(restriction("acp", site), Restriction::Unrestricted);
            assert!(warning("acp", site).unwrap().starts_with("An ACP agent"));
        }
        for site in [
            CallSite::Chat,
            CallSite::InboxTriage,
            CallSite::CalendarPrep,
            CallSite::Plugin,
        ] {
            assert_eq!(restriction("acp", site), Restriction::Restricted);
            assert_eq!(warning("acp", site), None);
        }
    }

    #[test]
    fn codex_warning_names_where_prompts_are_recorded() {
        assert!(warning("codex", CallSite::InboxTriage)
            .unwrap()
            .contains("~/.codex/sessions"));
    }

    #[test]
    fn codex_chat_warning_names_the_settings_actions_its_sandbox_blocks() {
        let chat = warning("codex", CallSite::Chat).unwrap();
        assert!(chat.contains("~/.codex/sessions"), "{chat}");
        assert!(
            chat.contains("enabling or disabling automations, saving projects"),
            "{chat}"
        );
        assert!(
            chat.contains("use the Settings pages or switch CLI"),
            "{chat}"
        );
        let inbox = warning("codex", CallSite::InboxTriage).unwrap();
        assert!(!inbox.contains("Settings pages"), "{inbox}");
    }

    #[test]
    fn only_the_newer_clis_are_experimental() {
        for (cli, want) in [
            ("claude", false),
            ("codex", false),
            ("gemini", true),
            ("kimi", true),
            ("cursor", true),
            ("grok", true),
            ("acp", true),
        ] {
            assert_eq!(experimental(cli), want, "{cli}");
        }
    }

    #[test]
    fn grok_warning_names_grok() {
        assert!(warning("grok", CallSite::GitlabLoop)
            .unwrap()
            .starts_with("Grok CLI"));
    }
}
