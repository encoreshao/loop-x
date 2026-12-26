//! Claude Code plugins (skills, agents, commands) the Skills page can find and
//! install. The catalog is the `marketplace.json` of every marketplace Claude
//! Code has added, plus a short recommended list whose marketplaces may not be
//! added yet. Reading it never runs anything; installing and uninstalling go
//! through `claude plugin`, one job at a time, only for a plugin the catalog or
//! the install record names, and never accept a marketplace-declared command.

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub struct Recommended {
    pub name: &'static str,
    pub marketplace: &'static str,
    /// The GitHub repository of the marketplace, added on first install.
    pub repo: &'static str,
    /// Shown until the marketplace is added and its own description is known.
    pub description: &'static str,
}

const OFFICIAL: &str = "claude-plugins-official";
const OFFICIAL_REPO: &str = "anthropics/claude-plugins-official";

pub const RECOMMENDED: [Recommended; 10] = [
    Recommended {
        name: "superpowers",
        marketplace: "superpowers-marketplace",
        repo: "obra/superpowers-marketplace",
        description: "Core skills library: TDD, debugging, collaboration patterns and proven techniques.",
    },
    Recommended {
        name: "feature-dev",
        marketplace: OFFICIAL,
        repo: OFFICIAL_REPO,
        description: "Feature development workflow with agents for codebase exploration, architecture and review.",
    },
    Recommended {
        name: "code-review",
        marketplace: OFFICIAL,
        repo: OFFICIAL_REPO,
        description: "Automated code review for pull requests using several specialized agents.",
    },
    Recommended {
        name: "pr-review-toolkit",
        marketplace: OFFICIAL,
        repo: OFFICIAL_REPO,
        description: "Pull request review agents for comments, tests, error handling and type design.",
    },
    Recommended {
        name: "security-guidance",
        marketplace: OFFICIAL,
        repo: OFFICIAL_REPO,
        description: "Security review for generated code: pattern-based warnings on edits.",
    },
    Recommended {
        name: "frontend-design",
        marketplace: OFFICIAL,
        repo: OFFICIAL_REPO,
        description: "Distinctive, production-grade frontend interfaces with high design quality.",
    },
    Recommended {
        name: "code-simplifier",
        marketplace: OFFICIAL,
        repo: OFFICIAL_REPO,
        description: "Simplifies and refines code for clarity and maintainability while keeping behavior.",
    },
    Recommended {
        name: "commit-commands",
        marketplace: OFFICIAL,
        repo: OFFICIAL_REPO,
        description: "Commands for git commit workflows: commit, push and pull request creation.",
    },
    Recommended {
        name: "ponytail",
        marketplace: "ponytail",
        repo: "DietrichGebert/ponytail",
        description: "Smallest complete change, then a quality review: the issue automation's coding agent uses it on every fix once installed.",
    },
    Recommended {
        name: "skill-creator",
        marketplace: OFFICIAL,
        repo: OFFICIAL_REPO,
        description: "Create new skills, improve existing ones and measure how they perform.",
    },
];

#[derive(Debug, Clone, PartialEq)]
pub struct Plugin {
    pub name: String,
    pub marketplace: String,
    pub description: String,
    pub category: Option<String>,
    pub recommended: bool,
    pub installed: bool,
    /// The marketplace is not added yet: installing adds it from `repo`.
    pub repo: Option<String>,
}

impl Plugin {
    pub fn id(&self) -> String {
        format!("{}@{}", self.name, self.marketplace)
    }
}

/// The Claude Code profile plugins go to (`CLAUDE_CONFIG_DIR` inside this home,
/// else `~/.claude`).
pub fn config_dir(user_home: &Path) -> PathBuf {
    config_dir_from(user_home, std::env::var_os("CLAUDE_CONFIG_DIR").as_deref())
}

/// Only a profile inside this home: a sandboxed or test home never reads the real one.
fn config_dir_from(user_home: &Path, env: Option<&std::ffi::OsStr>) -> PathBuf {
    env.map(PathBuf::from)
        .filter(|dir| dir.starts_with(user_home) && dir != user_home)
        .unwrap_or_else(|| user_home.join(".claude"))
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// Added marketplaces and the folder each was checked out to.
fn marketplaces(config: &Path) -> BTreeMap<String, PathBuf> {
    let plugins = config.join("plugins");
    let Some(Value::Object(known)) = read_json(&plugins.join("known_marketplaces.json")) else {
        return BTreeMap::new();
    };
    known
        .into_iter()
        .map(|(name, v)| {
            let dir = v
                .get("installLocation")
                .and_then(Value::as_str)
                .map(PathBuf::from)
                .unwrap_or_else(|| plugins.join("marketplaces").join(&name));
            (name, dir)
        })
        .collect()
}

/// `name@marketplace` of every installed plugin, with the folder it was installed to.
fn installed_records(config: &Path) -> BTreeMap<String, Option<PathBuf>> {
    read_json(&config.join("plugins/installed_plugins.json"))
        .and_then(|v| v.get("plugins")?.as_object().cloned())
        .map(|m| {
            m.into_iter()
                .filter_map(|(id, installs)| {
                    let first = installs.as_array()?.first()?.clone();
                    let path = first
                        .get("installPath")
                        .and_then(Value::as_str)
                        .map(PathBuf::from);
                    Some((id, path))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `name@marketplace` of every installed plugin.
pub fn installed(config: &Path) -> BTreeSet<String> {
    installed_records(config).into_keys().collect()
}

fn is_recommended(name: &str) -> bool {
    RECOMMENDED.iter().any(|r| r.name == name)
}

/// Every plugin of the added marketplaces, then installed plugins no added
/// marketplace lists, then the recommended ones whose marketplace is not added
/// and that are not installed under the same name from elsewhere.
pub fn catalog(config: &Path) -> Vec<Plugin> {
    let records = installed_records(config);
    let installed: BTreeSet<&String> = records.keys().collect();
    let added = marketplaces(config);
    let mut out = Vec::new();
    for (marketplace, dir) in &added {
        let Some(doc) = read_json(&dir.join(".claude-plugin/marketplace.json")) else {
            continue;
        };
        for p in doc
            .get("plugins")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(name) = p.get("name").and_then(Value::as_str) else {
                continue;
            };
            let text = |k: &str| p.get(k).and_then(Value::as_str).map(str::to_owned);
            out.push(Plugin {
                name: name.to_string(),
                marketplace: marketplace.clone(),
                description: text("description").unwrap_or_default(),
                category: text("category"),
                recommended: is_recommended(name),
                installed: installed.contains(&format!("{name}@{marketplace}")),
                repo: None,
            });
        }
    }
    for (id, path) in &records {
        if out.iter().any(|p| &p.id() == id) {
            continue;
        }
        let Some((name, marketplace)) = id.rsplit_once('@') else {
            continue;
        };
        let manifest = path
            .as_ref()
            .and_then(|dir| read_json(&dir.join(".claude-plugin/plugin.json")));
        let description = manifest
            .as_ref()
            .and_then(|m| m.get("description")?.as_str().map(str::to_owned))
            .unwrap_or_default();
        out.push(Plugin {
            name: name.to_string(),
            marketplace: marketplace.to_string(),
            description,
            category: None,
            recommended: is_recommended(name),
            installed: true,
            repo: None,
        });
    }
    for r in &RECOMMENDED {
        let elsewhere = out.iter().any(|p| p.name == r.name && p.installed);
        if !added.contains_key(r.marketplace) && !elsewhere {
            out.push(Plugin {
                name: r.name.into(),
                marketplace: r.marketplace.into(),
                description: r.description.into(),
                category: None,
                recommended: true,
                installed: false,
                repo: Some(r.repo.into()),
            });
        }
    }
    out
}

/// The recommended plugins in their listed order: the installed copy when one
/// of that name is installed from any marketplace, else the listed one.
pub fn recommended(catalog: &[Plugin]) -> Vec<&Plugin> {
    RECOMMENDED
        .iter()
        .filter_map(|r| {
            catalog
                .iter()
                .find(|p| p.name == r.name && p.installed)
                .or_else(|| {
                    catalog
                        .iter()
                        .find(|p| p.name == r.name && p.marketplace == r.marketplace)
                })
        })
        .collect()
}

/// Every installed plugin, by name.
pub fn installed_plugins(catalog: &[Plugin]) -> Vec<&Plugin> {
    let mut out: Vec<&Plugin> = catalog.iter().filter(|p| p.installed).collect();
    out.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.marketplace.cmp(&b.marketplace))
    });
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub path: PathBuf,
}

/// The `description` of a `SKILL.md` front matter, folded block scalars included.
fn skill_description(text: &str) -> String {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return String::new();
    }
    let front: Vec<&str> = lines.take_while(|l| l.trim() != "---").collect();
    let Some(i) = front.iter().position(|l| l.starts_with("description:")) else {
        return String::new();
    };
    let value = front[i]["description:".len()..].trim();
    let value = if value.is_empty() || value.starts_with('>') || value.starts_with('|') {
        front[i + 1..]
            .iter()
            .take_while(|l| l.starts_with([' ', '\t']) || l.trim().is_empty())
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        value.to_string()
    };
    value.trim_matches(['"', '\'']).to_string()
}

/// Skills installed by hand under the profile's `skills` folder, by name.
pub fn personal_skills(config: &Path) -> Vec<Skill> {
    let Ok(entries) = std::fs::read_dir(config.join("skills")) else {
        return Vec::new();
    };
    let mut out: Vec<Skill> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                return None;
            }
            let file = e.path().join("SKILL.md");
            let text = std::fs::read_to_string(&file).ok()?;
            Some(Skill {
                name,
                description: skill_description(&text),
                path: file,
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Plugins matching every word of `query` in their name, description,
/// category or marketplace; name matches first, recommended ones before
/// others, at most `limit`.
pub fn search<'a>(catalog: &'a [Plugin], query: &str, limit: usize) -> Vec<&'a Plugin> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u8, &Plugin)> = catalog
        .iter()
        .filter_map(|p| {
            let name = p.name.to_lowercase();
            let hay = format!(
                "{name} {} {} {}",
                p.description.to_lowercase(),
                p.category.as_deref().unwrap_or("").to_lowercase(),
                p.marketplace.to_lowercase()
            );
            if !words.iter().all(|w| hay.contains(w.as_str())) {
                return None;
            }
            let joined = words.join("-");
            let rank = if name == joined {
                0
            } else if words.iter().all(|w| name.contains(w.as_str())) {
                1
            } else {
                2
            };
            Some((rank * 2 + u8::from(!p.recommended), p))
        })
        .collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
    hits.into_iter().take(limit).map(|(_, p)| p).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Install,
    Uninstall,
    AddMarketplace,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Action::Install => "install",
            Action::Uninstall => "uninstall",
            Action::AddMarketplace => "add-marketplace",
        }
    }
}

/// `owner/repo` from a GitHub repository name or URL; `None` for anything else.
pub fn github_repo(text: &str) -> Option<String> {
    let t = text.trim();
    let t = t
        .strip_prefix("https://")
        .or_else(|| t.strip_prefix("http://"))
        .unwrap_or(t);
    let t = t.strip_prefix("github.com/").unwrap_or(t);
    let t = t.trim_end_matches('/');
    let t = t.strip_suffix(".git").unwrap_or(t);
    let (owner, repo) = t.split_once('/')?;
    let part_ok = |p: &str| {
        !p.is_empty()
            && !p.starts_with(['.', '-'])
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (part_ok(owner) && part_ok(repo)).then(|| format!("{owner}/{repo}"))
}

/// The name of the marketplace added from the GitHub repository `repo`, if any.
pub fn added_marketplace(config: &Path, repo: &str) -> Option<String> {
    let Some(Value::Object(known)) = read_json(&config.join("plugins/known_marketplaces.json"))
    else {
        return None;
    };
    known.into_iter().find_map(|(name, v)| {
        v.pointer("/source/repo")
            .and_then(Value::as_str)
            .is_some_and(|r| r.eq_ignore_ascii_case(repo))
            .then_some(name)
    })
}

/// The `claude` arguments for `action` on the plugin `id` (`name@marketplace`),
/// refused unless the catalog lists it (install) or it is installed (uninstall).
/// For adding a marketplace, `id` is a GitHub repository not added yet.
pub fn job_args(action: Action, id: &str, config: &Path) -> Result<Vec<String>, String> {
    let catalog = catalog(config);
    let found = catalog.iter().find(|p| p.id() == id);
    match action {
        Action::Install => {
            let p = found.ok_or_else(|| format!("{id} is not in any added marketplace"))?;
            if p.installed {
                return Err(format!("{id} is already installed"));
            }
            Ok(match &p.repo {
                Some(repo) => vec![
                    "plugin".into(),
                    "install".into(),
                    p.name.clone(),
                    "--marketplace".into(),
                    repo.clone(),
                ],
                None => vec!["plugin".into(), "install".into(), id.to_string()],
            })
        }
        Action::Uninstall => {
            if !installed(config).contains(id) {
                return Err(format!("{id} is not installed"));
            }
            Ok(vec!["plugin".into(), "uninstall".into(), id.to_string()])
        }
        Action::AddMarketplace => {
            let repo = github_repo(id)
                .ok_or_else(|| format!("{id} is not a GitHub repository (owner/repo)"))?;
            if added_marketplace(config, &repo).is_some() {
                return Err(format!("{repo} is already added"));
            }
            Ok(vec![
                "plugin".into(),
                "marketplace".into(),
                "add".into(),
                repo,
            ])
        }
    }
}

/// Runs `program args` with `path_env`, appending its output to `log` and
/// recording `installing`, then `done` or `failed`, in `status`.
pub fn run_job(
    program: &str,
    args: &[String],
    path_env: &str,
    action: Action,
    id: &str,
    status: &Path,
    log: &Path,
) -> bool {
    let extra = |ok: Option<bool>| {
        let mut v = vec![
            ("action", Value::from(action.as_str())),
            ("plugin", Value::from(id)),
        ];
        if let Some(ok) = ok {
            v.push(("ok", Value::from(ok)));
        }
        v
    };
    if let Some(dir) = status.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = crate::status::write_status(status, "installing", &extra(None));
    let mut cmd = std::process::Command::new(program);
    cmd.args(args)
        .env("PATH", path_env)
        .stdin(std::process::Stdio::null());
    let out = crate::proc::run(&mut cmd, None, Some(std::time::Duration::from_secs(600)));
    let (ok, text) = match out {
        Ok(o) => (o.success(), format!("{}{}", o.stdout, o.stderr)),
        Err(e) => (false, format!("could not start {program}: {e}\n")),
    };
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
    {
        use std::io::Write;
        let _ = writeln!(f, "$ claude {}\n{}", args.join(" "), text.trim_end());
    }
    let _ =
        crate::status::write_status(status, if ok { "done" } else { "failed" }, &extra(Some(ok)));
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_configured_profile_counts_only_inside_this_home() {
        let home = Path::new("/Users/u");
        let dir = |env: &str| config_dir_from(home, Some(std::ffi::OsStr::new(env)));
        assert_eq!(dir("/Users/u/.claude-loopx"), home.join(".claude-loopx"));
        assert_eq!(dir("/Users/u/.claude"), home.join(".claude"));
        assert_eq!(dir("/Users/u"), home.join(".claude"));
        assert_eq!(dir("/Users/other/.claude"), home.join(".claude"));
        assert_eq!(config_dir_from(home, None), home.join(".claude"));
    }

    /// A profile with one added marketplace holding `plugins`, and `installed`.
    fn profile(plugins: Value, installed: &[&str]) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("plugins");
        let mk = p.join("marketplaces/demo");
        std::fs::create_dir_all(mk.join(".claude-plugin")).unwrap();
        std::fs::write(
            mk.join(".claude-plugin/marketplace.json"),
            json!({"name": "demo", "plugins": plugins}).to_string(),
        )
        .unwrap();
        std::fs::write(
            p.join("known_marketplaces.json"),
            json!({"demo": {"source": {"source": "github", "repo": "x/demo"}}}).to_string(),
        )
        .unwrap();
        let record: serde_json::Map<String, Value> = installed
            .iter()
            .map(|id| (id.to_string(), json!([{"scope": "user"}])))
            .collect();
        std::fs::write(
            p.join("installed_plugins.json"),
            json!({"version": 2, "plugins": record}).to_string(),
        )
        .unwrap();
        d
    }

    fn demo() -> tempfile::TempDir {
        profile(
            json!([
                {"name": "lint-helper", "description": "Runs linters", "category": "development"},
                {"name": "docs", "description": "Writes docs and lint notes"},
                {"name": "deploy", "description": "Ships it"},
                {"description": "no name"}
            ]),
            &["deploy@demo"],
        )
    }

    #[test]
    fn the_catalog_lists_added_marketplaces_and_recommended_ones_not_added() {
        let d = demo();
        let c = catalog(d.path());
        let demo: Vec<_> = c.iter().filter(|p| p.marketplace == "demo").collect();
        assert_eq!(demo.len(), 3);
        assert!(demo.iter().find(|p| p.name == "deploy").unwrap().installed);
        let sp = c.iter().find(|p| p.name == "superpowers").unwrap();
        assert!(sp.recommended && !sp.installed);
        assert_eq!(sp.repo.as_deref(), Some("obra/superpowers-marketplace"));
        assert_eq!(recommended(&c).len(), RECOMMENDED.len());
        assert_eq!(recommended(&c)[0].name, "superpowers");
        let pt = c.iter().find(|p| p.name == "ponytail").unwrap();
        assert!(pt.recommended && !pt.installed);
        assert_eq!(pt.id(), "ponytail@ponytail");
        assert_eq!(pt.repo.as_deref(), Some("DietrichGebert/ponytail"));
    }

    #[test]
    fn an_added_recommended_marketplace_uses_its_own_listing() {
        let d = profile(
            json!([{"name": "superpowers", "description": "From the catalog"}]),
            &[],
        );
        let known = d.path().join("plugins/known_marketplaces.json");
        std::fs::write(
            &known,
            json!({"superpowers-marketplace": {"installLocation":
                d.path().join("plugins/marketplaces/demo")}})
            .to_string(),
        )
        .unwrap();
        let c = catalog(d.path());
        let sp: Vec<_> = c.iter().filter(|p| p.name == "superpowers").collect();
        assert_eq!(sp.len(), 1);
        assert_eq!(sp[0].description, "From the catalog");
        assert!(sp[0].recommended && sp[0].repo.is_none());
    }

    #[test]
    fn a_recommended_plugin_installed_from_another_marketplace_counts_as_installed() {
        let d = profile(
            json!([{"name": "superpowers", "description": "Mirrored copy"}]),
            &["superpowers@demo", "code-review@elsewhere"],
        );
        let c = catalog(d.path());
        let rec = recommended(&c);
        let sp = rec.iter().find(|p| p.name == "superpowers").unwrap();
        assert!(sp.installed && sp.marketplace == "demo", "{sp:?}");
        let cr = rec.iter().find(|p| p.name == "code-review").unwrap();
        assert!(cr.installed && cr.marketplace == "elsewhere", "{cr:?}");
        assert_eq!(rec.len(), RECOMMENDED.len());
        assert!(!c.iter().any(|p| p.name == "superpowers" && !p.installed));
        assert_eq!(
            job_args(Action::Uninstall, "code-review@elsewhere", d.path()).unwrap(),
            ["plugin", "uninstall", "code-review@elsewhere"]
        );
    }

    #[test]
    fn installed_lists_every_installed_plugin_by_name() {
        let d = profile(
            json!([{"name": "deploy", "description": "Ships it"}]),
            &["zeta@gone", "deploy@demo"],
        );
        let c = catalog(d.path());
        let ids: Vec<_> = installed_plugins(&c).iter().map(|p| p.id()).collect();
        assert_eq!(ids, ["deploy@demo", "zeta@gone"]);
    }

    #[test]
    fn personal_skills_are_listed_with_their_description() {
        let d = tempfile::tempdir().unwrap();
        let skills = d.path().join("skills");
        for (name, body) in [
            (
                "b-skill",
                "---\nname: b-skill\ndescription: \"Does B\"\n---\nbody",
            ),
            ("a-skill", "---\ndescription: Does A\n---\n"),
            ("no-front", "just text"),
        ] {
            std::fs::create_dir_all(skills.join(name)).unwrap();
            std::fs::write(skills.join(name).join("SKILL.md"), body).unwrap();
        }
        std::fs::create_dir_all(skills.join("empty-dir")).unwrap();
        std::fs::create_dir_all(skills.join(".trash/old")).unwrap();
        std::fs::write(skills.join(".trash/old/SKILL.md"), "x").unwrap();
        let got: Vec<_> = personal_skills(d.path())
            .into_iter()
            .map(|s| (s.name, s.description))
            .collect();
        assert_eq!(
            got,
            [
                ("a-skill".to_string(), "Does A".to_string()),
                ("b-skill".to_string(), "Does B".to_string()),
                ("no-front".to_string(), String::new()),
            ]
        );
    }

    #[test]
    fn search_matches_every_word_and_puts_name_matches_first() {
        let d = demo();
        let c = catalog(d.path());
        let names = |q: &str| {
            search(&c, q, 50)
                .iter()
                .map(|p| p.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names("lint"), ["lint-helper", "docs"]);
        assert_eq!(names("LINT helper"), ["lint-helper"]);
        assert_eq!(names("development demo"), ["lint-helper"]);
        assert!(names("   ").is_empty());
        assert_eq!(names("superpowers")[0], "superpowers");
        assert_eq!(search(&c, "e", 2).len(), 2);
    }

    #[test]
    fn jobs_are_built_only_for_listed_or_installed_plugins() {
        let d = demo();
        let p = d.path();
        assert_eq!(
            job_args(Action::Install, "docs@demo", p).unwrap(),
            ["plugin", "install", "docs@demo"]
        );
        assert_eq!(
            job_args(Action::Install, "superpowers@superpowers-marketplace", p).unwrap(),
            [
                "plugin",
                "install",
                "superpowers",
                "--marketplace",
                "obra/superpowers-marketplace"
            ]
        );
        assert!(job_args(Action::Install, "evil@nowhere", p).is_err());
        assert!(job_args(Action::Install, "deploy@demo", p).is_err());
        assert_eq!(
            job_args(Action::Uninstall, "deploy@demo", p).unwrap(),
            ["plugin", "uninstall", "deploy@demo"]
        );
        assert!(job_args(Action::Uninstall, "docs@demo", p).is_err());
    }

    #[test]
    fn github_repos_are_read_from_names_and_urls_and_nothing_else() {
        for ok in [
            "encoreshao/inspire-video",
            " https://github.com/encoreshao/inspire-video ",
            "github.com/encoreshao/inspire-video.git",
            "https://github.com/encoreshao/inspire-video/",
        ] {
            assert_eq!(
                github_repo(ok).as_deref(),
                Some("encoreshao/inspire-video"),
                "{ok}"
            );
        }
        for bad in [
            "inspire-video",
            "a/b/c",
            "-x/repo",
            "owner/..",
            "owner/re po",
            "owner/repo;rm",
            "https://example.com/owner/repo",
            "lint helper",
        ] {
            assert_eq!(github_repo(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_marketplace_is_added_once_from_a_github_repo() {
        let d = demo();
        let p = d.path();
        assert_eq!(
            job_args(
                Action::AddMarketplace,
                "https://github.com/someone/tools",
                p
            )
            .unwrap(),
            ["plugin", "marketplace", "add", "someone/tools"]
        );
        assert!(job_args(Action::AddMarketplace, "not a repo", p).is_err());
        assert_eq!(added_marketplace(p, "X/Demo").as_deref(), Some("demo"));
        assert!(job_args(Action::AddMarketplace, "x/demo", p).is_err());
        assert_eq!(added_marketplace(p, "someone/tools"), None);
    }

    #[test]
    fn a_job_records_its_outcome_and_output() {
        let d = tempfile::tempdir().unwrap();
        let bin = d.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let ok = crate::agents::testutil::script(&bin, "fake-claude", "echo \"did $*\"");
        let status = d.path().join("out/status.json");
        let log = d.path().join("out/log.txt");
        let args = vec!["plugin".to_string(), "install".into(), "docs@demo".into()];
        let run = |program: &Path| {
            run_job(
                &program.display().to_string(),
                &args,
                "/usr/bin:/bin",
                Action::Install,
                "docs@demo",
                &status,
                &log,
            )
        };
        assert!(run(&ok));
        let s = crate::status::read_status(&status);
        assert_eq!(
            (s["state"].as_str(), s["plugin"].as_str()),
            (Some("done"), Some("docs@demo"))
        );
        assert!(std::fs::read_to_string(&log)
            .unwrap()
            .contains("did plugin install docs@demo"));
        let bad = crate::agents::testutil::script(&bin, "bad-claude", "echo nope >&2; exit 3");
        assert!(!run(&bad));
        assert_eq!(crate::status::read_status(&status)["state"], "failed");
        assert!(std::fs::read_to_string(&log).unwrap().contains("nope"));
    }
}
