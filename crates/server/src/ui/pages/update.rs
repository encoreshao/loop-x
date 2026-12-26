//! `/update`: which LoopX this is, whether a newer one exists and what changed; the JSON the page
//! polls while an upgrade runs, and the check behind "Check now".

use crate::ui::badge::default_badge;
use crate::ui::icons::icon;
use crate::ui::markdown::{markdown_inline, GitlabPrefixes};
use crate::ui::pyfmt::escape;
use crate::ui::release::{self, Install};
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use crate::ui::shell::{render_shell, ShellOpts};
use crate::ui::update::{self, IN_FLIGHT, TERMINAL};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};

/// Items of one group shown before "Show all".
const FIRST: usize = 5;

pub fn register(r: &mut Registry) {
    r.get("/update", page);
    r.get("/update/progress", progress);
    r.post("/update/check", check);
}

fn page(ctx: &UiCtx) -> UiResponse {
    UiResponse::html(render_shell(
        ctx,
        "Update · LoopX Engineering",
        "update",
        &default_badge(ctx),
        &body(ctx),
        ShellOpts::default(),
    ))
}

fn progress(ctx: &UiCtx) -> UiResponse {
    let (status, progress) = update::read_both(&ctx.state.update_dir);
    UiResponse::json(200, &json!({"progress": progress, "status": status}))
}

/// "Check now", or with `auto` the page's own check, which never runs `git fetch`.
fn check(ctx: &UiCtx) -> UiResponse {
    let state = ctx.state;
    let now = state.now();
    if let Some(url) = &state.about.release_url {
        release::check(url, &state.update_dir, now);
    }
    if ctx.form().first("auto").is_none() && state.repo_root.join(".git").exists() {
        update::check(&state.repo_root, &state.update_dir, state.update_fetch, now);
    }
    UiResponse::redirect(303, "/update?checked=1")
}

struct Headline {
    icon: &'static str,
    tone: &'static str,
    title: String,
    /// Lines under the title, as HTML.
    notes: Vec<String>,
}

fn body(ctx: &UiCtx) -> String {
    let state = ctx.state;
    let about = &state.about;
    let (status, progress) = update::read_both(&state.update_dir);
    let found = release::read(&state.update_dir);
    let run = update::text(&progress, "state");
    let running = IN_FLIGHT.contains(&run.as_str());
    // A git comparison was recorded, or there is a checkout to make one in.
    let checkout = state.repo_root.join(".git").exists() || !update::text(&status, "branch").is_empty();
    let install = release::install(&about.exe, checkout);
    let bundle = release::bundle(&about.exe);
    let latest = release::text(&found, "version");
    let available = install != Install::Checkout && release::newer(latest, &about.version);
    let behind = install == Install::Checkout && update::truthy(&status, "behind");

    let head = if running {
        Headline {
            icon: "system_update",
            tone: "is-new",
            title: ctx.t("Upgrading LoopX - this window will relaunch when it is done."),
            notes: Vec::new(),
        }
    } else if install == Install::Checkout {
        checkout_headline(ctx, &status)
    } else {
        release_headline(ctx, &found, available, bundle.changes > 0)
    };
    let flash = match run.as_str() {
        "done" if !behind => format!(
            "<p class='flash flash-success'>{}</p>",
            escape(&ctx.tf("Updated to {version}", &[("version", &update::text(&progress, "to"))]))
        ),
        "failed" | "refused" => {
            format!("<p class='flash flash-danger'>{}</p>", escape(&update::text(&progress, "error")))
        }
        _ => String::new(),
    };
    let checked = ctx.query().first("checked").is_some();
    let auto = !running && !checked && about.release_url.is_some() && release::stale(&found, state.now());

    let mut out = format!("{STYLE}<div class='upd'><h1>{}</h1>{flash}", escape(&ctx.t("Update")));
    out.push_str(&head_html(ctx, &head, running, available, install, auto));
    if update::truthy(&progress, "steps") || running || TERMINAL.contains(&run.as_str()) {
        out.push_str(&format!("<div class='card'>{}</div>", update::steps_html(ctx.lang, &progress)));
    }
    if behind {
        out.push_str(&commits_html(ctx, &status));
    }
    out.push_str(&facts_html(ctx, &found, &status, install, &bundle));
    if available {
        let title = ctx.tf("What's new in {version}", &[("version", latest)]);
        out.push_str(&notes_html(ctx, &title, release::text(&found, "notes")));
    }
    if bundle.changes > 0 || install == Install::Checkout {
        let title = ctx.t("In this build, not released yet");
        out.push_str(&notes_html(ctx, &title, &release::section(&about.changelog, "Unreleased")));
    }
    let title = if available {
        ctx.tf("In your version, {version}", &[("version", &about.version)])
    } else {
        ctx.tf("What's new in {version}", &[("version", &about.version)])
    };
    out.push_str(&notes_html(ctx, &title, &release::section(&about.changelog, &about.version)));
    out.push_str(&format!(
        "<a class='upd-all' href='{}' target='_blank' rel='noopener'>{}{}</a></div>",
        release::RELEASES_URL,
        escape(&ctx.t("All releases on GitHub")),
        icon("open_in_new")
    ));
    if running {
        out.push_str(&update::poll_script());
    }
    out.push_str(SCRIPT);
    out
}

fn failed_line(ctx: &UiCtx, error: &str) -> String {
    format!(
        "<span class='upd-problem'>{}</span>",
        escape(&ctx.tf("The last check failed: {error}", &[("error", error)]))
    )
}

fn release_headline(ctx: &UiCtx, found: &Value, available: bool, local: bool) -> Headline {
    let error = release::text(found, "error");
    let known = !release::text(found, "version").is_empty();
    let failed: Vec<String> = (!error.is_empty()).then(|| failed_line(ctx, error)).into_iter().collect();
    if available {
        let title = ctx.tf("LoopX {version} is available", &[("version", release::text(found, "version"))]);
        Headline { icon: "system_update", tone: "is-new", title, notes: failed }
    } else if !error.is_empty() {
        Headline { icon: "error", tone: "is-failed", title: ctx.t("Could not check for updates"), notes: failed }
    } else if !known {
        Headline {
            icon: "history",
            tone: "",
            title: ctx.t("Not checked for updates yet"),
            notes: vec![escape(&ctx.t("Check now to compare this copy with the latest release."))],
        }
    } else {
        let notes = if local {
            vec![escape(&ctx.t("This is a local build with changes that are not in a release yet."))]
        } else {
            Vec::new()
        };
        Headline { icon: "check_circle", tone: "is-done", title: ctx.t("LoopX is up to date."), notes }
    }
}

fn checkout_headline(ctx: &UiCtx, status: &Value) -> Headline {
    let error = update::text(status, "error");
    let has_error = update::truthy(status, "error");
    let failed: Vec<String> = has_error.then(|| failed_line(ctx, &error)).into_iter().collect();
    if update::truthy(status, "behind") {
        let mut notes = failed;
        notes.extend(update::blocker(ctx.lang, status).map(|b| escape(&b)));
        let title = ctx.t("Update available");
        // Already escaped where it needs to be.
        notes.insert(0, update::summary(ctx.lang, status));
        Headline { icon: "system_update", tone: "is-new", title, notes }
    } else if has_error {
        Headline { icon: "error", tone: "is-failed", title: ctx.t("Could not check for updates"), notes: failed }
    } else if update::text(status, "checked_at").is_empty() {
        Headline {
            icon: "history",
            tone: "",
            title: ctx.t("Not checked for updates yet"),
            notes: vec![escape(&ctx.t("Check now to compare this checkout with origin."))],
        }
    } else {
        Headline { icon: "check_circle", tone: "is-done", title: ctx.t("LoopX is up to date."), notes: Vec::new() }
    }
}

fn head_html(ctx: &UiCtx, head: &Headline, running: bool, available: bool, install: Install, auto: bool) -> String {
    let notes: String = head.notes.iter().map(|n| format!("<p>{n}</p>")).collect();
    let mut actions = String::new();
    if available {
        if install == Install::Homebrew {
            actions.push_str("<code class='upd-cmd'>brew upgrade loopx</code>");
        } else {
            // The Mac app's updater installs it; the script shows the button only where that exists.
            let app = install == Install::MacApp;
            if app {
                actions.push_str(&format!(
                    "<button type='button' class='btn btn-primary' data-upd-install hidden>{}</button>",
                    escape(&ctx.t("Install update"))
                ));
            }
            actions.push_str(&format!(
                "<a class='btn btn-primary' data-upd-download href='{}/latest' target='_blank' rel='noopener'>{}</a>",
                release::RELEASES_URL,
                escape(&ctx.t("Download"))
            ));
        }
    }
    if !running {
        actions.push_str(&format!(
            "<form method='post' action='/update/check' data-upd-check{}>{}<button type='submit' class='btn btn-neutral'>{}</button></form>",
            if auto { " data-auto" } else { "" },
            ctx.csrf_input(),
            escape(&ctx.t("Check now"))
        ));
    }
    format!(
        "<section class='card upd-head {}'><span class='upd-icon'>{}</span><div class='upd-title'><h2>{}</h2>{notes}<p class='upd-checking' role='status' data-upd-checking data-text='{}'></p></div><div class='upd-actions'>{actions}</div></section>",
        head.tone,
        icon(head.icon),
        escape(&head.title),
        escape(&ctx.t("Checking for updates…"))
    )
}

fn when(ctx: &UiCtx, then: DateTime<Utc>) -> String {
    let d = ctx.state.now() - then;
    if d < Duration::minutes(1) {
        ctx.t("just now")
    } else if d < Duration::hours(1) {
        ctx.tf("{n}m ago", &[("n", &d.num_minutes().to_string())])
    } else if d < Duration::days(1) {
        ctx.tf("{n}h ago", &[("n", &d.num_hours().to_string())])
    } else {
        ctx.tf("{n}d ago", &[("n", &d.num_days().to_string())])
    }
}

fn facts_html(ctx: &UiCtx, found: &Value, status: &Value, install: Install, bundle: &release::Bundle) -> String {
    let version = &ctx.state.about.version;
    let mut rows = vec![(
        ctx.t("Installed version"),
        match &bundle.build {
            Some(build) => ctx.tf("{version} (build {build})", &[("version", version), ("build", build)]),
            None => version.clone(),
        },
    )];
    if bundle.changes > 0 {
        rows.push((
            ctx.t("Local build"),
            ctx.tf(
                "{n} commits after {version}, at {commit}",
                &[
                    ("n", &bundle.changes.to_string()),
                    ("version", version),
                    ("commit", bundle.commit.as_deref().unwrap_or("?")),
                ],
            ),
        ));
    }
    rows.push((
        ctx.t("Latest release"),
        match (release::text(found, "version"), release::time(found, "published_at")) {
            ("", _) => ctx.t("Not checked yet"),
            (v, Some(day)) => format!("{v} · {}", day.format("%Y-%m-%d")),
            (v, None) => v.to_string(),
        },
    ));
    rows.push((
        ctx.t("Installed as"),
        match install {
            Install::MacApp => ctx.t("Mac app"),
            Install::Homebrew => "Homebrew".to_string(),
            Install::Checkout => ctx.t("Source checkout"),
            Install::Binary => ctx.t("Command line tool"),
        },
    ));
    if install == Install::Checkout {
        let (branch, current) = (update::text(status, "branch"), update::text(status, "current"));
        if !branch.is_empty() {
            rows.push((ctx.t("Branch"), format!("{branch} · {current}")));
        }
    }
    let source = if install == Install::Checkout { status } else { found };
    rows.push((
        ctx.t("Last checked"),
        release::time(source, "checked_at").map_or_else(|| ctx.t("Never"), |t| when(ctx, t)),
    ));
    let rows: String =
        rows.iter().map(|(k, v)| format!("<dt>{}</dt><dd>{}</dd>", escape(k), escape(v))).collect();
    format!("<section class='card'><dl class='upd-facts'>{rows}</dl></section>")
}

fn commits_html(ctx: &UiCtx, status: &Value) -> String {
    let items: String = status
        .get("commits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|c| {
            format!(
                "<li><code>{}</code> {}</li>",
                escape(&update::text(c, "sha")),
                escape(&update::text(c, "subject"))
            )
        })
        .collect();
    if items.is_empty() {
        return String::new();
    }
    format!("<section class='card upd-notes'><h2>{}</h2><ul>{items}</ul></section>", escape(&ctx.t("New commits")))
}

fn group_label(ctx: &UiCtx, name: &str) -> String {
    match name {
        "Added" => ctx.t("Added"),
        "Changed" => ctx.t("Changes"),
        "Fixed" => ctx.t("Fixes"),
        "Removed" => ctx.t("Removed"),
        "Security" => ctx.t("Security"),
        other => other.to_string(),
    }
}

/// Release notes as a card; nothing when there are none.
fn notes_html(ctx: &UiCtx, title: &str, notes: &str) -> String {
    let none = GitlabPrefixes::new();
    let list = |items: &[String]| -> String {
        let items: String = items.iter().map(|i| format!("<li>{}</li>", markdown_inline(&escape(i), &none))).collect();
        format!("<ul>{items}</ul>")
    };
    let groups: String = release::groups(notes)
        .iter()
        .map(|(name, items)| {
            let heading = if name.is_empty() {
                String::new()
            } else {
                format!("<h3>{} <span>{}</span></h3>", escape(&group_label(ctx, name)), items.len())
            };
            let (first, rest) = items.split_at(items.len().min(FIRST));
            let more = if rest.is_empty() {
                String::new()
            } else {
                format!(
                    "<details><summary>{}</summary>{}</details>",
                    escape(&ctx.tf("Show {n} more", &[("n", &rest.len().to_string())])),
                    list(rest)
                )
            };
            format!("{heading}{}{more}", list(first))
        })
        .collect();
    if groups.is_empty() {
        return String::new();
    }
    format!("<section class='card upd-notes'><h2>{}</h2>{groups}</section>", escape(title))
}

const STYLE: &str = "<style>
.upd{display:grid;grid-template-columns:minmax(0,1fr);gap:1rem}
/* An accent fixes the cards' lightness whatever the colour mode, so the tones follow the accent. */
[data-accent]:not([data-accent='dark']) .upd .card{--md-success:#1F6B35;--md-error:#8C2A24}
[data-accent='dark'] .upd .card{--md-success:#8CE6A1;--md-error:#FF8A84}
.upd>*{margin:0;min-width:0}
.upd .card{margin:0;padding:1.1rem 1.25rem}
.upd-head{display:flex;flex-wrap:wrap;align-items:center;gap:.75rem 1rem}
.upd-icon{flex:none;display:grid;color:var(--md-on-surface-variant)}
.upd-icon .icon{width:32px;height:32px}
.upd-head.is-done .upd-icon{color:var(--md-success)}
.upd-head.is-new .upd-icon{color:var(--md-primary)}
.upd-head.is-failed .upd-icon{color:var(--md-error)}
.upd-title{flex:1 1 260px;min-width:0}
.upd-title h2{margin:0;font-size:1.15rem;font-weight:600;overflow-wrap:anywhere}
.upd-title p{margin:.2rem 0 0;font-size:.9rem;color:var(--md-on-surface-variant);overflow-wrap:anywhere}
.upd-title .upd-checking:empty{display:none}
.upd-title .upd-problem{color:var(--md-error)}
.upd-actions{display:flex;flex-wrap:wrap;align-items:center;gap:.6rem}
.upd-actions form{margin:0}
.upd-actions .btn{height:36px;box-sizing:border-box}
.upd-actions .btn[hidden]{display:none}
.upd-cmd{padding:.45rem .7rem;border-radius:8px;background:var(--md-surface-container-high);font-size:.85rem}
.upd-facts{display:grid;grid-template-columns:minmax(9rem,max-content) minmax(0,1fr);gap:.55rem 1.25rem;margin:0;font-size:.92rem}
.upd-facts dt{color:var(--md-on-surface-variant)}
.upd-facts dd{margin:0;min-width:0;overflow-wrap:anywhere;font-variant-numeric:tabular-nums}
.upd-notes h2{margin:0;font-size:1.05rem;font-weight:600}
.upd-notes h3{margin:1rem 0 0;font-size:.9rem;font-weight:600}
.upd-notes h3 span{font-weight:400;color:var(--md-on-surface-variant);font-variant-numeric:tabular-nums}
.upd-notes ul{margin:.4rem 0 0;padding-left:1.15rem}
.upd-notes li{margin:.35rem 0;font-size:.92rem;line-height:1.5;overflow-wrap:anywhere}
.upd-notes summary{display:inline-flex;align-items:center;min-height:32px;font-size:.88rem;color:var(--md-primary);cursor:pointer}
.upd-notes details[open] summary{color:var(--md-on-surface-variant)}
.upd-all{display:inline-flex;align-items:center;gap:.35rem;justify-self:start;font-size:.9rem;color:var(--md-primary)}
.upd-all .icon{width:16px;height:16px}
@media (max-width:560px){.upd-facts{grid-template-columns:minmax(0,1fr);gap:.1rem}.upd-facts dd+dt{margin-top:.5rem}}
</style>";

/// "Install update" inside the Mac app, and the check the page starts by itself.
const SCRIPT: &str = "<script>(function(){\
var h=window.webkit&&window.webkit.messageHandlers&&window.webkit.messageHandlers.loopxUpdate;\
var install=document.querySelector('[data-upd-install]');\
if(h&&install){install.hidden=false;var d=document.querySelector('[data-upd-download]');if(d)d.hidden=true;\
install.addEventListener('click',function(){h.postMessage('install');});}\
var form=document.querySelector('[data-upd-check]');if(!form)return;\
var note=document.querySelector('[data-upd-checking]');var button=form.querySelector('button');\
function busy(on){note.textContent=on?note.dataset.text:'';button.disabled=on;}\
form.addEventListener('submit',function(){busy(true);});\
window.addEventListener('pageshow',function(e){if(e.persisted)busy(false);});\
if(!form.hasAttribute('data-auto'))return;\
busy(true);var data=new URLSearchParams(new FormData(form));data.set('auto','1');\
fetch('/update/check',{method:'POST',body:data}).then(function(r){if(!r.ok)throw r.status;\
if(location.pathname==='/update')location.replace('/update?checked=1');}).catch(function(){busy(false);});\
})();</script>";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::routes::UiRequest;
    use crate::ui::state::UiState;
    use axum::http::Method;

    fn state(dir: &std::path::Path) -> UiState {
        let now = "2026-01-15T09:30:00Z".parse().unwrap();
        UiState::explicit(dir, dir, dir, &dir.join("update"), "tok", Some(now))
    }

    fn get(st: &UiState, path: &str) -> String {
        let r = st.registry.dispatch(st, &UiRequest::get(path)).unwrap();
        assert_eq!(r.status, 200);
        r.body_text()
    }

    fn save(st: &UiState, name: &str, v: Value) {
        std::fs::create_dir_all(&st.update_dir).unwrap();
        std::fs::write(st.update_dir.join(name), v.to_string()).unwrap();
    }

    fn release(version: &str, error: Value) -> Value {
        json!({"tried_at": "2026-01-15T09:00:00+00:00", "checked_at": "2026-01-15T09:00:00+00:00", "version": version,
            "published_at": "2026-01-14T00:00:00Z", "notes": "### Added\n- New <b>thing</b>", "error": error})
    }

    #[test]
    fn without_a_check_the_page_never_says_up_to_date() {
        let d = tempfile::tempdir().unwrap();
        let mut st = state(d.path());
        let html = get(&st, "/update");
        assert!(html.contains("Not checked for updates yet") && !html.contains("LoopX is up to date."));
        assert!(html.contains("What&#x27;s new in 1.2.0") && html.contains("<strong>Example</strong> note with <code>code</code>"));
        assert!(!html.contains(" data-auto>"), "releases are off here");
        st.about.release_url = Some("http://127.0.0.1:1/".into());
        assert!(get(&st, "/update").contains(" data-auto>"));
        assert!(!get(&st, "/update?checked=1").contains(" data-auto>"), "one try, never a reload loop");
        assert_eq!(get(&st, "/update/progress"), r#"{"progress": {}, "status": {}}"#);
    }

    #[test]
    fn the_page_is_as_wide_as_every_other_page() {
        let page = STYLE.split(".upd{").nth(1).and_then(|rest| rest.split('}').next()).unwrap();
        assert!(!page.contains("max-width"), "the shell sets the page width: {page}");
    }

    #[test]
    fn a_checked_copy_is_up_to_date_available_or_failed() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        save(&st, "release.json", release("1.2.0", Value::Null));
        let html = get(&st, "/update");
        assert!(html.contains("LoopX is up to date.") && html.contains("1.2.0 · 2026-01-14") && html.contains("30m ago"));
        save(&st, "release.json", release("1.3.0", Value::Null));
        let html = get(&st, "/update");
        assert!(html.contains("LoopX 1.3.0 is available") && html.contains("New &lt;b&gt;thing&lt;/b&gt;"));
        assert!(html.contains("In your version, 1.2.0") && !html.contains("data-upd-install hidden"));
        save(&st, "release.json", release("1.2.0", json!("HTTP 403")));
        let html = get(&st, "/update");
        assert!(html.contains("Could not check for updates") && html.contains("The last check failed: HTTP 403"));
        assert!(!html.contains("LoopX is up to date."));
    }

    #[test]
    fn a_local_build_of_the_app_lists_its_unreleased_changes() {
        let d = tempfile::tempdir().unwrap();
        let mut st = state(d.path());
        let contents = d.path().join("LoopX.app/Contents");
        std::fs::create_dir_all(contents.join("Helpers")).unwrap();
        std::fs::write(
            contents.join("Info.plist"),
            "<key>CFBundleVersion</key><string>1.2.0.765</string><key>LoopXCommit</key><string>abc1234</string><key>LoopXChangesSinceRelease</key><string>17</string>",
        )
        .unwrap();
        st.about.exe = contents.join("Helpers/loopx");
        st.about.changelog = format!(
            "## [Unreleased]\n### Added\n{}## [1.2.0]\n### Fixed\n- Old\n",
            (1..=7).map(|n| format!("- Item {n}\n")).collect::<String>()
        );
        save(&st, "release.json", release("1.2.0", Value::Null));
        let html = get(&st, "/update");
        for want in [
            "1.2.0 (build 765)",
            "17 commits after 1.2.0, at abc1234",
            "Mac app",
            "In this build, not released yet",
            "Show 2 more",
        ] {
            assert!(html.contains(want), "{want}");
        }
        save(&st, "release.json", release("1.3.0", Value::Null));
        assert!(get(&st, "/update").contains("data-upd-install hidden"));
    }

    #[test]
    fn a_checkout_compares_with_origin() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        std::fs::create_dir(d.path().join(".git")).unwrap();
        assert!(get(&st, "/update").contains("compare this checkout with origin"));
        save(&st, "status.json", json!({"checked_at": "2026-01-15T09:00:00+00:00", "branch": "main", "current": "v1.2.0",
            "behind": 1, "clean": false, "commits": [{"sha": "abc", "subject": "Fix <it>"}]}));
        let html = get(&st, "/update");
        assert!(html.contains("1 new change(s) on main") && html.contains("Fix &lt;it&gt;") && html.contains("local changes"));
        save(&st, "status.json", json!({"checked_at": "2026-01-15T09:00:00+00:00", "branch": "x", "error": "no origin/x to compare against"}));
        assert!(get(&st, "/update").contains("The last check failed: no origin/x"));
    }

    #[test]
    fn an_upgrade_shows_its_steps_and_result() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        save(&st, "progress.json", json!({"state": "failed", "error": "boom"}));
        let html = get(&st, "/update");
        assert!(html.contains("flash flash-danger'>boom") && html.contains("update-steps"));
        save(&st, "progress.json", json!({"state": "running", "pid": std::process::id()}));
        let html = get(&st, "/update");
        assert!(html.contains("var terminal=[\"done\", \"failed\", \"refused\"];") && !html.contains("data-upd-check>"));
    }

    #[test]
    fn check_needs_the_csrf_token_and_records_the_release() {
        let d = tempfile::tempdir().unwrap();
        let mut st = state(d.path());
        let bad = st.registry.dispatch(&st, &UiRequest::new(Method::POST, "/update/check")).unwrap();
        assert_eq!(bad.status, 403);
        st.about.release_url = Some(release::serve_once("200 OK", json!({"tag_name": "v1.3.0"}).to_string()));
        let ok = st
            .registry
            .dispatch(&st, &UiRequest::new(Method::POST, "/update/check").with_body("csrf_token=tok"))
            .unwrap();
        assert_eq!((ok.status, ok.header("Location")), (303, Some("/update?checked=1")));
        assert!(get(&st, "/update").contains("LoopX 1.3.0 is available"));
        assert!(!st.update_dir.join("status.json").exists(), "not a checkout: git is not asked");
    }

    #[test]
    fn only_check_now_compares_a_checkout_with_git() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path());
        std::fs::create_dir(d.path().join(".git")).unwrap();
        let post = |body: &str| {
            st.registry.dispatch(&st, &UiRequest::new(Method::POST, "/update/check").with_body(body)).unwrap()
        };
        post("csrf_token=tok&auto=1");
        assert!(!st.update_dir.join("status.json").exists());
        post("csrf_token=tok");
        assert!(st.update_dir.join("status.json").exists());
    }
}
