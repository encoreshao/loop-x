//! One project's configuration: the list of every project the issue automation knows,
//! the settings and Add project forms the Projects page shows, and what their POSTs do.
//!
//! A project lives in `projects.json` under `projects` while it is tracked and under
//! `untracked` while it is not: the automations read only the first, so turning Tracked
//! off keeps its settings. A GitLab project may also have an alias in
//! `~/.gitlab/config.json`.

use super::*;

const UNTRACKED: &str = "untracked";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui::pages) enum Tracking {
    /// The automation works in its checkout.
    Code,
    IssuesOnly,
    Off,
}

pub(in crate::ui::pages) struct ProjectInfo {
    pub alias: String,
    pub provider: Option<Provider>,
    /// The GitLab instance or connector account.
    pub place: String,
    pub repo: String,
    pub repo_url: Option<String>,
    pub tracking: Tracking,
    /// Its `projects.json` entry, tracked or not; `Null` when it has none.
    pub entry: Value,
    /// Its alias in `~/.gitlab/config.json`.
    pub gitlab: Option<Value>,
}

impl ProjectInfo {
    fn is_hosted(&self) -> bool {
        loopx_core::hosted::is_hosted(&self.entry)
    }
}

/// Every configured project's name, each once, without case mattering to the order.
pub(in crate::ui::pages) fn names(state: &crate::ui::state::UiState) -> Vec<String> {
    names_in(&read_json_or_empty(&gitlab_path(state)), &read_json_or_empty(&state.home_dir.join("projects.json")))
}

fn names_in(gitlab: &Value, config: &Value) -> Vec<String> {
    let all: std::collections::BTreeSet<String> = keys_of(gitlab, "projects")
        .into_iter()
        .chain(keys_of(config, "projects"))
        .chain(keys_of(config, UNTRACKED))
        .collect();
    let mut out: Vec<String> = all.into_iter().collect();
    out.sort_by_key(|a| a.to_lowercase());
    out
}

/// Every configured project, in the order of [`names`].
pub(in crate::ui::pages) fn all(ctx: &UiCtx) -> Vec<ProjectInfo> {
    let gitlab = read_json_or_empty(&gitlab_config_path(ctx));
    let config = read_json_or_empty(&projects_path(ctx));
    let accounts = connected_accounts(ctx);
    names_in(&gitlab, &config)
        .into_iter()
        .map(|alias| {
            let of = |v: &Value, section: &str| v.get(section).and_then(|p| p.get(&alias)).cloned();
            let tracked = of(&config, "projects");
            let tracking = match &tracked {
                None => Tracking::Off,
                Some(p) if is_issues_only(p) => Tracking::IssuesOnly,
                Some(_) => Tracking::Code,
            };
            let entry = tracked.or_else(|| of(&config, UNTRACKED)).unwrap_or(Value::Null);
            let gitlab = of(&gitlab, "projects");
            if loopx_core::hosted::is_hosted(&entry) {
                let place = text(&entry["code_host"], "account");
                let repo = text(&entry["code_host"], "repo");
                let account = accounts.iter().find(|a| a.id == place);
                ProjectInfo {
                    provider: account.map(|a| a.provider),
                    repo_url: account.and_then(|a| a.provider.repo_web_url(&a.api_url, &repo)),
                    alias,
                    place,
                    repo,
                    tracking,
                    entry,
                    gitlab,
                }
            } else {
                let from = gitlab.as_ref().unwrap_or(&entry);
                ProjectInfo {
                    provider: Some(Provider::Gitlab),
                    place: instance_of(gitlab.as_ref(), &entry),
                    repo: text(from, "project_id"),
                    repo_url: None,
                    alias,
                    tracking,
                    entry,
                    gitlab,
                }
            }
        })
        .collect()
}

/// The GitLab instance a project names, or "" when it uses the default one.
fn instance_of(alias: Option<&Value>, entry: &Value) -> String {
    let own = alias.map(|a| text(a, "instance")).unwrap_or_default();
    if own.is_empty() { text(entry, "instance") } else { own }
}

/// The config files that exist and are not JSON, by name.
pub(in crate::ui::pages) fn broken_files(ctx: &UiCtx) -> Vec<String> {
    [projects_path(ctx), gitlab_config_path(ctx)]
        .iter()
        .filter(|p| {
            std::fs::read_to_string(p)
                .is_ok_and(|t| !t.trim().is_empty() && serde_json::from_str::<Value>(&t).is_err())
        })
        .map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned())
        .collect()
}

pub(in crate::ui::pages) fn uses_worktree(p: &ProjectInfo) -> bool {
    use_worktree(&p.entry)
}

/// The source the Add project form opens on: GitLab, unless only another one is connected.
pub(in crate::ui::pages) fn default_source(ctx: &UiCtx) -> Provider {
    let accounts = connected_accounts(ctx);
    let gitlab = accounts.iter().any(|a| a.provider == Provider::Gitlab)
        || !keys_of(&read_json_or_empty(&gitlab_config_path(ctx)), "instances").is_empty();
    match accounts.first() {
        Some(a) if !gitlab => a.provider,
        _ => Provider::Gitlab,
    }
}

// ------------------------------------------------------------------ what a POST does

/// The section of `projects.json` that holds `alias`, if one does. A name in both is tracked.
fn section_of(config: &Value, alias: &str) -> Option<&'static str> {
    ["projects", UNTRACKED].into_iter().find(|s| has_key(config, s, alias))
}

fn is_gitlab_alias(ctx: &UiCtx, alias: &str) -> bool {
    has_key(&read_json_or_empty(&gitlab_config_path(ctx)), "projects", alias)
}

fn unknown(ctx: &UiCtx, alias: &str) -> (bool, String) {
    (false, name_msg(ctx, "Unknown project: {name}", alias))
}

/// Tracked off: the entry is kept aside, where no automation reads it.
pub(super) fn untrack_project(ctx: &UiCtx, alias: &str) -> (bool, String) {
    let path = projects_path(ctx);
    let mut config = read_json_or_empty(&path);
    let Some(entry) = obj_mut(&mut config, "projects").shift_remove(alias) else {
        return unknown(ctx, alias);
    };
    obj_mut(&mut config, UNTRACKED).insert(alias.to_string(), entry);
    tryw!(save(ctx, &config, &path));
    (true, name_msg(ctx, "Stopped tracking project {name}", alias))
}

/// Tracked on: back with the settings it had, or for its issues only when it has none.
pub(super) fn retrack_project(ctx: &UiCtx, alias: &str) -> (bool, String) {
    let path = projects_path(ctx);
    let mut config = read_json_or_empty(&path);
    match section_of(&config, alias) {
        Some(UNTRACKED) => {}
        // A second click, or an old tab: it is on already, with its settings.
        Some(_) => return (true, name_msg(ctx, "Tracking project {name}", alias)),
        None => return track_project(ctx, alias, "", "", true),
    }
    let mut entry = obj_mut(&mut config, UNTRACKED).shift_remove(alias).unwrap_or(Value::Null);
    // The GitLab alias may have changed meanwhile.
    let gitlab = read_json_or_empty(&gitlab_config_path(ctx));
    if let Some(now) = gitlab.get("projects").and_then(|p| p.get(alias)).filter(|_| !loopx_core::hosted::is_hosted(&entry)) {
        entry["project_id"] = json!(text(now, "project_id"));
        set_instance(&mut entry, &text(now, "instance"));
    }
    obj_mut(&mut config, "projects").insert(alias.to_string(), entry);
    tryw!(save(ctx, &config, &path));
    (true, name_msg(ctx, "Tracking project {name}", alias))
}

/// Delete: out of both config files. The repository, the checkout and the saved memory stay.
pub(super) fn delete_everywhere(ctx: &UiCtx, alias: &str) -> (bool, String) {
    let (path, gitlab_path) = (projects_path(ctx), gitlab_config_path(ctx));
    let (mut config, mut gitlab) = (read_json_or_empty(&path), read_json_or_empty(&gitlab_path));
    let listed = section_of(&config, alias).is_some();
    let aliased = has_key(&gitlab, "projects", alias);
    if !listed && !aliased {
        return unknown(ctx, alias);
    }
    // Both are checked first, so a broken file leaves the project whole.
    tryw!(writable(ctx, &path).and_then(|()| writable(ctx, &gitlab_path)));
    if listed {
        for section in ["projects", UNTRACKED] {
            obj_mut(&mut config, section).shift_remove(alias);
        }
        tryw!(save(ctx, &config, &path));
    }
    if aliased {
        obj_mut(&mut gitlab, "projects").shift_remove(alias);
        tryw!(save(ctx, &gitlab, &gitlab_path));
    }
    (true, name_msg(ctx, "Deleted project {name}", alias))
}

/// The checkout and branch of a form: `None` for issues only, else both, checked, with the
/// folder's `~` expanded.
pub(super) fn checked_code(ctx: &UiCtx, config: &Value, folder: &str, branch: &str) -> Result<Option<(String, String)>, String> {
    let (folder, branch) = (folder.trim(), branch.trim());
    if folder.is_empty() && branch.is_empty() {
        return Ok(None);
    }
    if folder.is_empty() || branch.is_empty() {
        return Err(ctx.t("Give both a local checkout and a target branch for code changes, or leave both empty to track issues only"));
    }
    let folder = worktree::expand_home(folder, &ctx.state.user_home);
    worktree::check_checkout(&folder).map_err(|p| checkout_problem_message(ctx, p, &folder))?;
    let root = text(config, "worktree_root");
    if !root.is_empty() && Path::new(&worktree::expand_home(&root, &ctx.state.user_home)).starts_with(&folder) {
        return Err(root_problem_message(ctx, RootProblem::InsideCheckout(folder)));
    }
    Ok(Some((folder, branch.to_string())))
}

fn set_or_remove(entry: &mut Value, key: &str, value: &str) {
    if let Some(obj) = entry.as_object_mut() {
        if value.is_empty() {
            obj.shift_remove(key);
        } else {
            obj.insert(key.into(), json!(value));
        }
    }
}

/// The settings form: everything is checked before anything is written. It never turns
/// tracking on or off.
pub(super) fn save_settings(ctx: &UiCtx, alias: &str, f: &Form) -> (bool, String) {
    let (path, gitlab_path) = (projects_path(ctx), gitlab_config_path(ctx));
    tryw!(writable(ctx, &path).and_then(|()| writable(ctx, &gitlab_path)));
    let mut config = read_json_or_empty(&path);
    let section = section_of(&config, alias);
    if section.is_none() && !is_gitlab_alias(ctx, alias) {
        return unknown(ctx, alias);
    }
    let section = section.unwrap_or(UNTRACKED);
    let mut entry = config
        .get(section)
        .and_then(|s| s.get(alias))
        .cloned()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let get = |k: &str| f.first(k).unwrap_or("").trim().to_string();

    let (setup, instructions) = (get("setup_cmd"), get("custom_instructions"));
    if !setup.is_empty() {
        if let Err(why) = loopx_core::verify_commands::check_setup_command(&setup) {
            return (false, ctx.tf("Setup command not saved: {reason}", &[("reason", &why)]));
        }
    }
    let max = loopx_core::prompt::MAX_PROJECT_INSTRUCTIONS;
    if instructions.chars().count() > max {
        return (
            false,
            ctx.tf("Custom instructions are limited to {max} characters", &[("max", &max.to_string())]),
        );
    }
    let code = match checked_code(ctx, &config, &get("local_path"), &get("target_branch")) {
        Ok(code) => code,
        Err(why) => return (false, why),
    };
    if loopx_core::hosted::is_hosted(&entry) {
        let (account, repo) = (get("account"), get("repo"));
        if let Err(why) = check_repo(ctx, &account, &repo) {
            return (false, why);
        }
        entry["code_host"] = json!({"account": account, "repo": repo});
        set_or_remove(&mut entry, "assignee_username", &get("assignee_username"));
    } else {
        // The alias checks its own fields before it writes, and it writes first.
        let gitlab = read_json_or_empty(&gitlab_path);
        let on_default = instance_of(gitlab.get("projects").and_then(|p| p.get(alias)), &entry).is_empty();
        let (ok, message) = write_alias(ctx, alias, &get("project_id"), &get("instance"), &get("bundle"), on_default);
        if !ok {
            return (false, message);
        }
        entry["project_id"] = json!(get("project_id"));
        set_instance(&mut entry, &get("instance"));
    }
    match code {
        Some((folder, branch)) => {
            let keep = use_worktree(&entry);
            entry["local_path"] = json!(folder);
            entry["target_branch"] = json!(branch);
            entry["use_worktree"] = json!(keep);
        }
        None => {
            for key in ["local_path", "target_branch", "use_worktree"] {
                set_or_remove(&mut entry, key, "");
            }
        }
    }
    set_or_remove(&mut entry, "setup_cmd", &setup);
    set_or_remove(&mut entry, "custom_instructions", &instructions);
    obj_mut(&mut config, section).insert(alias.to_string(), entry);
    tryw!(save(ctx, &config, &path));
    (true, name_msg(ctx, "Updated project {name}", alias))
}

/// The account exists and `repo` is a repository path there.
pub(super) fn check_repo(ctx: &UiCtx, account: &str, repo: &str) -> Result<(), String> {
    let Some(provider) = connected_accounts(ctx).into_iter().find(|a| a.id == account).map(|a| a.provider) else {
        return Err(ctx.tf("Unknown account: {name}", &[("name", account)]));
    };
    match provider {
        _ if repo_ok(provider, repo) => Ok(()),
        Provider::Github => Err(ctx.t("The repository must be owner/name")),
        Provider::Gitlab => Err(ctx.t("The repository must be namespace/project")),
    }
}

/// A new project takes the name: settings kept for an untracked one go.
pub(super) fn drop_parked(config: &mut Value, alias: &str) {
    if has_key(config, UNTRACKED, alias) {
        obj_mut(config, UNTRACKED).shift_remove(alias);
    }
}

// ------------------------------------------------------------------ the forms

fn tracked_switch(ctx: &UiCtx, p: &ProjectInfo, csrf: &str) -> String {
    let on = p.tracking != Tracking::Off;
    let alias = [("alias", p.alias.as_str())];
    let (action, class, label) = if on {
        ("delete", "is-on", ctx.tf("Stop tracking {alias}", &alias))
    } else {
        ("track", "is-off", ctx.tf("Track {alias}", &alias))
    };
    let label = pyfmt::escape(&label);
    format!(
        "<div class='prj-switch'><div><strong>{}</strong><p>{}</p></div><form method='post' action='/settings/loop-projects/{}/{action}'>{csrf}\
         <button type='submit' class='switch {class}' role='switch' aria-checked='{on}' aria-label='{label}' title='{label}'><span class='switch-thumb'></span></button></form></div>",
        esc_t(ctx, "Tracked"),
        esc_t(ctx, "Automations work on this project. Turning it off keeps its settings."),
        pyfmt::quote(&p.alias, ""),
    )
}

fn worktree_row(ctx: &UiCtx, p: &ProjectInfo, csrf: &str) -> String {
    let on = use_worktree(&p.entry);
    let (state, class) = if on { ("off", "is-on") } else { ("on", "is-off") };
    let label = esc_t(ctx, "Use worktree");
    format!(
        "<div class='prj-switch'><div><strong>{label}</strong><p>{}</p></div><form method='post' action='/settings/loop-projects/{}/worktree/{state}'>{csrf}\
         <button type='submit' class='switch {class}' role='switch' aria-checked='{on}' aria-label='{label}' title='{label}'><span class='switch-thumb'></span></button></form></div>",
        esc_t(ctx, "Each issue gets its own copy of the code, so your checkout is left alone."),
        pyfmt::quote(&p.alias, ""),
    )
}

/// Where the project lives: the fields that differ between GitLab and an account.
fn source_fields(ctx: &UiCtx, p: &ProjectInfo) -> String {
    if p.is_hosted() {
        let mut accounts: Vec<(String, String)> = connected_accounts(ctx)
            .into_iter()
            .filter(|a| p.provider.is_none_or(|own| own == a.provider))
            .map(|a| (a.id, a.label))
            .collect();
        // An account that is gone stays the chosen one, so a save never moves the
        // project to another account by itself.
        if !accounts.iter().any(|(id, _)| *id == p.place) {
            accounts.insert(0, (p.place.clone(), p.place.clone()));
        }
        let hint = p.provider.map_or("owner/name", repo_placeholder);
        return format!(
            "{}{}{}",
            proj_field(ctx, "Repository", 2, input_text("repo", &p.repo, hint, " required")),
            proj_field(ctx, "Account", 2, crate::ui::pages::loops_common::custom_select("account", &accounts, Some(&p.place), None)),
            proj_field(
                ctx,
                "Login",
                2,
                input_text("assignee_username", &text(&p.entry, "assignee_username"), &esc_t(ctx, "Login there (optional)"), "")
            ),
        );
    }
    let config = read_json_or_empty(&gitlab_config_path(ctx));
    let bundle = p.gitlab.as_ref().map(|g| text(g, "bundle")).unwrap_or_default();
    // What the project has stays the chosen one, so a save never moves it to another server.
    let mut instances = keys_of(&config, "instances");
    if !p.place.is_empty() && !instances.contains(&p.place) {
        instances.insert(0, p.place.clone());
    }
    let default = ctx.t("Default GitLab instance");
    let unset = p.place.is_empty().then_some(default.as_str());
    format!(
        "{}{}{}",
        proj_field(ctx, "Repository", 2, input_text("project_id", &p.repo, "namespace/project", " required")),
        proj_field(ctx, "Instance", 2, custom_select_plain("instance", &instances, Some(&p.place), unset)),
        proj_field(
            ctx,
            "Bundle",
            2,
            custom_select_plain("bundle", &keys_of(&config, "bundles"), Some(&bundle), Some(&ctx.t("(use instance default)")))
        ),
    )
}

/// The Settings tab: the switches, one form with one Save, and Delete.
pub(in crate::ui::pages) fn settings_html(ctx: &UiCtx, p: &ProjectInfo) -> String {
    let csrf = ctx.csrf_input();
    let alias = pyfmt::quote(&p.alias, "");
    let hint = |s: &str| format!("<span class='proj-field-hint'>{}</span>", esc_t(ctx, s));
    let fields = [
        source_fields(ctx, p),
        proj_field(ctx, "Local checkout", 4, checkout_input(ctx, &text(&p.entry, "local_path"))),
        proj_field(
            ctx,
            "Target branch",
            2,
            input_text("target_branch", &text(&p.entry, "target_branch"), &esc_t(ctx, "target branch"), ""),
        ),
        format!(
            "<div class='proj-field prj-note'>{}</div>",
            hint("Leave the checkout and branch empty to work on issues only: the automation reads and replies, but never changes code.")
        ),
        proj_field(
            ctx,
            "Worktree setup command",
            6,
            format!(
                "{}{}",
                input_text("setup_cmd", &text(&p.entry, "setup_cmd"), "pnpm install --frozen-lockfile", ""),
                hint("Runs once in each new worktree. List gitignored files to copy in .worktreeinclude.")
            ),
        ),
        proj_field(
            ctx,
            "Custom instructions",
            6,
            format!(
                "<textarea name='custom_instructions' class='prj-text' aria-label='{}' rows='6' maxlength='{}' placeholder='{}'>{}</textarea>{}",
                esc_t(ctx, "Custom instructions"),
                loopx_core::prompt::MAX_PROJECT_INSTRUCTIONS,
                esc_t(ctx, "Conventions, style, areas to avoid or extra checks for this project"),
                pyfmt::escape(&text(&p.entry, "custom_instructions")),
                hint("Guidance only: they never override the automation's safety rules."),
            ),
        ),
    ]
    .concat();
    let worktree = if p.tracking == Tracking::Code { worktree_row(ctx, p, &csrf) } else { String::new() };
    let delete = if p.is_hosted() { "/settings/loop-projects/{}/remove" } else { "/settings/gitlab/projects/{}/delete" };
    let confirm = ctx.tf(
        "Delete project {alias} from LoopX? Its settings go. The repository, the folder and its saved memory stay.",
        &[("alias", &p.alias)],
    );
    format!(
        "<section class='card prj-switches'>{}{worktree}</section>\
         <section class='card'><form method='post' action='/settings/loop-projects/{alias}/settings' class='proj-form'>{csrf}\
         <div class='proj-fields'>{fields}</div><div class='proj-form-foot'><button type='submit' class='btn btn-primary prj-save'>{}</button></div></form></section>\
         <section class='card prj-delete'><div><strong>{}</strong><p>{}</p></div>{}</section>",
        tracked_switch(ctx, p, &csrf),
        esc_t(ctx, "Save"),
        esc_t(ctx, "Delete project"),
        esc_t(ctx, "Removes it from LoopX. The repository, the folder and its saved memory stay."),
        delete_form(ctx, &delete.replace("{}", &alias), &confirm, &csrf),
    )
}

/// The Add project form of one source, its name already filled in with `alias`.
pub(in crate::ui::pages) fn add_html(ctx: &UiCtx, source: Provider, alias: &str) -> String {
    let csrf = ctx.csrf_input();
    let accounts: Vec<ConnectedAccount> =
        connected_accounts(ctx).into_iter().filter(|a| a.provider == source).collect();
    if !accounts.is_empty() {
        return connected_add_form(ctx, &csrf, source, &accounts, alias);
    }
    if source == Provider::Gitlab {
        let config = read_json_or_empty(&gitlab_config_path(ctx));
        let instances = keys_of(&config, "instances");
        if !instances.is_empty() {
            return legacy_add_project_form(ctx, &csrf, &instances, &keys_of(&config, "bundles"), alias);
        }
    }
    format!(
        "<p class='subtitle'>{}</p><p><a class='btn btn-primary' href='/connectors'>{}</a></p>",
        pyfmt::escape(&ctx.tf("Add a {provider} account to track its projects here.", &[("provider", source.label())])),
        esc_t(ctx, "Connectors"),
    )
}
