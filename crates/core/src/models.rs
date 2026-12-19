//! The Claude model each kind of work runs on unless its loop names one.

/// Writing, fixing and reviewing code.
pub const CODE: &str = "opus";
/// Everything else: triage, digests, summaries, chat.
pub const GENERAL: &str = "sonnet";

/// `declared` unless it is empty or `"default"`, else `fallback`.
pub fn pick<'a>(declared: Option<&'a str>, fallback: &'a str) -> &'a str {
    declared
        .map(str::trim)
        .filter(|m| !m.is_empty() && *m != "default")
        .unwrap_or(fallback)
}

/// `--model <model>` for a `claude` argv.
pub fn args(model: &str) -> [String; 2] {
    ["--model".to_string(), model.to_string()]
}

/// A model name safe to hand a CLI: it cannot read as an option.
pub fn is_valid_name(model: &str) -> bool {
    model.len() <= 100
        && model.starts_with(|c: char| c.is_ascii_alphanumeric())
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-:/".contains(c))
}

/// The models the chat picker lists for `cli` as `(name, label)`, besides its
/// default and a custom name. Codex's come from the list it caches itself, so
/// they follow its releases; the others are aliases each CLI resolves.
pub fn chat_choices(cli: &str, home: &std::path::Path) -> Vec<(String, String)> {
    let fixed = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .map(|(n, l)| (n.to_string(), l.to_string()))
            .collect()
    };
    match cli {
        "claude" => fixed(&[("sonnet", "Sonnet"), ("opus", "Opus"), ("haiku", "Haiku")]),
        "gemini" => fixed(&[("pro", "Gemini Pro"), ("flash", "Gemini Flash")]),
        "codex" => codex_cached_models(&home.join(".codex/models_cache.json")),
        _ => Vec::new(),
    }
}

fn codex_cached_models(path: &std::path::Path) -> Vec<(String, String)> {
    let Some(cache) = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
    else {
        return Vec::new();
    };
    cache["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["visibility"] == "list")
        .filter_map(|m| {
            let slug = m["slug"].as_str().filter(|s| is_valid_name(s))?;
            let label = m["display_name"].as_str().unwrap_or(slug);
            Some((slug.to_string(), label.to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_name_that_could_read_as_an_option_or_shell_is_refused() {
        for ok in [
            "sonnet",
            "gpt-5.5",
            "claude-opus-4-5",
            "models/gemini-pro",
            "a:b_c",
        ] {
            assert!(is_valid_name(ok), "{ok}");
        }
        for bad in ["", "-x", "--model", "a b", "a;rm", "$(x)", &"a".repeat(101)] {
            assert!(!is_valid_name(bad), "{bad}");
        }
    }

    #[test]
    fn codex_lists_the_listed_models_from_its_own_cache() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir(home.path().join(".codex")).unwrap();
        std::fs::write(
            home.path().join(".codex/models_cache.json"),
            r#"{"models": [
                {"slug": "gpt-a", "display_name": "GPT A", "visibility": "list"},
                {"slug": "hidden", "display_name": "H", "visibility": "hide"},
                {"slug": "-bad", "visibility": "list"},
                {"slug": "gpt-b", "visibility": "list"}
            ]}"#,
        )
        .unwrap();
        assert_eq!(
            chat_choices("codex", home.path()),
            [
                ("gpt-a".into(), "GPT A".into()),
                ("gpt-b".into(), "gpt-b".into())
            ]
        );
        assert!(chat_choices("codex", &home.path().join("none")).is_empty());
        assert_eq!(chat_choices("claude", home.path())[0].0, "sonnet");
        assert!(chat_choices("kimi", home.path()).is_empty());
    }

    #[test]
    fn a_declared_model_wins_and_default_or_blank_falls_back() {
        assert_eq!(pick(Some("haiku"), CODE), "haiku");
        assert_eq!(pick(Some(" default "), CODE), CODE);
        assert_eq!(pick(Some(""), GENERAL), GENERAL);
        assert_eq!(pick(None, GENERAL), GENERAL);
    }
}
