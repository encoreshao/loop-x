//! What each AI CLI supports, in one table. Callers ask a capability instead of
//! comparing CLI names; a capability is declared only where LoopX has a tested
//! code path for it.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    /// The variable that points the CLI at another account's config folder.
    pub config_dir_env: Option<&'static str>,
    /// The terminal command that continues a recorded session, before its id.
    pub resume: Option<&'static str>,
    /// LoopX can read the subscription's usage windows.
    pub usage_windows: bool,
    /// Honors `--allowedTools` / `--disallowedTools`.
    pub tool_allowlist: bool,
    /// A newer integration with less real-world use.
    pub experimental: bool,
}

const NONE: Capabilities = Capabilities {
    config_dir_env: None,
    resume: None,
    usage_windows: false,
    tool_allowlist: false,
    experimental: false,
};

pub fn capabilities(cli: &str) -> Capabilities {
    match cli {
        "claude" => Capabilities {
            config_dir_env: Some("CLAUDE_CONFIG_DIR"),
            resume: Some("claude --resume"),
            usage_windows: true,
            tool_allowlist: true,
            ..NONE
        },
        "codex" => Capabilities {
            config_dir_env: Some("CODEX_HOME"),
            resume: Some("codex resume"),
            usage_windows: true,
            ..NONE
        },
        "grok" => Capabilities {
            config_dir_env: Some("GROK_HOME"),
            experimental: true,
            ..NONE
        },
        "gemini" | "kimi" | "cursor" | "acp" => Capabilities {
            experimental: true,
            ..NONE
        },
        _ => NONE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_dir_env_per_cli() {
        assert_eq!(
            capabilities("claude").config_dir_env,
            Some("CLAUDE_CONFIG_DIR")
        );
        assert_eq!(capabilities("codex").config_dir_env, Some("CODEX_HOME"));
        assert_eq!(capabilities("grok").config_dir_env, Some("GROK_HOME"));
        assert_eq!(capabilities("gemini").config_dir_env, None);
    }

    #[test]
    fn only_claude_and_codex_resume_and_report_usage() {
        for cli in crate::agents::VALID_PROVIDERS {
            let c = capabilities(cli);
            let first_party = cli == "claude" || cli == "codex";
            assert_eq!(c.resume.is_some(), first_party, "{cli}");
            assert_eq!(c.usage_windows, first_party, "{cli}");
            assert_eq!(c.experimental, !first_party, "{cli}");
        }
    }

    #[test]
    fn only_claude_honors_a_tool_allowlist() {
        for cli in crate::agents::VALID_PROVIDERS {
            assert_eq!(capabilities(cli).tool_allowlist, cli == "claude", "{cli}");
        }
    }

    #[test]
    fn an_unknown_cli_declares_nothing() {
        assert_eq!(capabilities("someday"), NONE);
    }
}
