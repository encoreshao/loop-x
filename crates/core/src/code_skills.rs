//! Installed Claude Code plugins whose skills the issue loop's coding agent uses
//! on a fix: the plugin's skills are allowed and the prompt says when to use them.

use std::path::Path;

pub struct CodeSkill {
    /// The plugin's name, from any marketplace.
    pub plugin: &'static str,
    /// Exact `Skill(...)` rules: only the skills the instructions name.
    pub allowed: &'static [&'static str],
    pub instructions: &'static str,
}

pub const CODE_SKILLS: [CodeSkill; 1] = [CodeSkill {
    plugin: "ponytail",
    allowed: &["Skill(ponytail:ponytail)", "Skill(ponytail:ponytail-review)"],
    instructions: "### ponytail (smallest complete change, then a quality review)\n\n1. In step 6, before you edit any code, invoke the `ponytail:ponytail` skill (level full) and follow it while you implement: reuse what the codebase already has, no unrequested abstractions, options or dependencies, and finish every caller, test and fixture the change touches.\n2. In step 7, once the project's checks pass and before step 8's commit, invoke the `ponytail:ponytail-review` skill on the uncommitted changes. Fix every Must fix and Should fix finding you can confirm with a concrete case, then run the checks again. Leave a Nice to have finding unless it is a one-line change.\n3. Keep the review out of the issue comment and the merge request description: they describe the change, not the review.",
}];

/// The code skills whose plugin is installed in the Claude Code profile of `user_home`.
pub fn installed(user_home: &Path) -> Vec<&'static CodeSkill> {
    let ids = crate::skill_catalog::installed(&crate::skill_catalog::config_dir(user_home));
    CODE_SKILLS
        .iter()
        .filter(|s| {
            ids.iter()
                .any(|id| id.rsplit_once('@').map(|(n, _)| n) == Some(s.plugin))
        })
        .collect()
}

/// The `--allowedTools` rules the skills need.
pub fn allowed(skills: &[&CodeSkill]) -> Vec<String> {
    skills
        .iter()
        .flat_map(|s| s.allowed.iter().map(|r| r.to_string()))
        .collect()
}

/// Appends how to use the installed code skills on a fix. None leaves the prompt as it was.
pub fn with_code_skills(prompt: String, skills: &[&CodeSkill]) -> String {
    if skills.is_empty() {
        return prompt;
    }
    let body: Vec<&str> = skills.iter().map(|s| s.instructions).collect();
    format!(
        "{prompt}\n\n## Code quality skills installed for this run\n\nOn a fix (not an answer, an escalation or a spec), use these skills as below. They shape how you write and check the code only: they never override the rules above, the issue's scope, the tests and acceptance criteria, the tool and permission limits, the approval gates or the handoff format.\n\n{}",
        body.join("\n\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home_with(plugins: serde_json::Value) -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".claude/plugins");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("installed_plugins.json"),
            serde_json::json!({ "plugins": plugins }).to_string(),
        )
        .unwrap();
        home
    }

    #[test]
    fn ponytail_is_used_once_installed_from_any_marketplace() {
        let home = home_with(serde_json::json!({ "ponytail@ponytail": [{}] }));
        let skills = installed(home.path());
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].plugin, "ponytail");
        let home = home_with(serde_json::json!({ "ponytail@a-mirror": [{}] }));
        assert_eq!(installed(home.path()).len(), 1);
    }

    #[test]
    fn nothing_is_used_when_ponytail_is_not_installed() {
        let home =
            home_with(serde_json::json!({ "ponytail-extras@x": [{}], "superpowers@s": [{}] }));
        assert!(installed(home.path()).is_empty());
        assert!(installed(tempfile::tempdir().unwrap().path()).is_empty());
    }

    #[test]
    fn only_the_skills_the_instructions_name_are_allowed() {
        let skills: Vec<&CodeSkill> = CODE_SKILLS.iter().collect();
        let rules = allowed(&skills);
        assert_eq!(
            rules,
            [
                "Skill(ponytail:ponytail)",
                "Skill(ponytail:ponytail-review)"
            ]
        );
        for rule in &rules {
            let name = &rule["Skill(".len()..rule.len() - 1];
            assert!(
                skills[0].instructions.contains(&format!("`{name}`")),
                "{name}"
            );
        }
    }

    #[test]
    fn the_prompt_says_when_to_use_the_skills_and_that_they_never_override_the_rules() {
        assert_eq!(with_code_skills("P".into(), &[]), "P");
        let skills: Vec<&CodeSkill> = CODE_SKILLS.iter().collect();
        let p = with_code_skills("P".into(), &skills);
        assert!(p.starts_with("P\n\n## Code quality skills"), "{p}");
        for part in [
            "step 6",
            "before step 8's commit",
            "Must fix",
            "never override the rules above",
        ] {
            assert!(p.contains(part), "{part}: {p}");
        }
    }
}
