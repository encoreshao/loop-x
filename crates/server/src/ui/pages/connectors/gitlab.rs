//! The GitLab instances and access bundles of `~/.gitlab/config.json` on Connectors: what
//! an instance's row offers, the bundles card, and the form of either
//! (`/connectors?view=add&gitlab=instance|bundle[&name=...]`). `issue_loop.rs` handles the
//! POSTs. A saved token is never sent to the page: an empty field keeps it.

use super::{form_row, h, icons, pyfmt, str_of, UiCtx};
use crate::ui::pages::issue_loop::{delete_form, read_gitlab_config, read_slack_config};
use crate::ui::rows;
use crate::ui::voice::secret_status;
use serde_json::{Map, Value};

/// `Account::managed_by` of an instance from the config file.
pub(super) const OWNER: &str = "gitlab-config";

/// The form that edits `name`, or adds one when it is empty. `kind` is `instance` or `bundle`.
pub(in crate::ui::pages) fn form_href(kind: &str, name: &str) -> String {
    let name = if name.is_empty() { String::new() } else { format!("&name={}", pyfmt::quote(name, "")) };
    format!("/connectors?view=add&gitlab={kind}{name}")
}

fn section(config: &Value, key: &str) -> Map<String, Value> {
    config.get(key).and_then(Value::as_object).cloned().unwrap_or_default()
}

fn link(ctx: &UiCtx, class: &str, href: &str, icon: &str, label: &str) -> String {
    format!("<a class='btn btn-neutral{class}' href='{}'>{} {}</a>", h(href), icons::icon(icon), h(&ctx.t(label)))
}

fn is_default(config: &Value, name: &str) -> bool {
    str_of(config.get("default")) == name
}

/// Where an instance comes from, and whether it is the default one.
pub(super) fn instance_badge(ctx: &UiCtx, name: &str) -> String {
    let default = if is_default(&read_gitlab_config(ctx), name) {
        format!(" · {}", h(&ctx.t("Default")))
    } else {
        String::new()
    };
    format!(" · {}{default}", h(&ctx.t("GitLab config file")))
}

/// Edit, Set default (unless it is) and Delete.
pub(super) fn instance_actions(ctx: &UiCtx, name: &str) -> String {
    let default = if is_default(&read_gitlab_config(ctx), name) {
        String::new()
    } else {
        format!(
            "<form method='post' action='/settings/gitlab/default' class='daemon-action-form'>{}\
<input type='hidden' name='instance' value=\"{}\"><button type='submit' class='btn btn-neutral'>{} {}</button></form>",
            ctx.csrf_input(),
            h(name),
            icons::icon("check"),
            h(&ctx.t("Set default"))
        )
    };
    let confirm = ctx.tf(
        "Delete GitLab instance {name}? Any project alias using it will need to be reassigned first.",
        &[("name", name)],
    );
    format!(
        "{}{default}{}",
        link(ctx, "", &form_href("instance", name), "edit", "Edit"),
        delete_form(ctx, &format!("/settings/gitlab/instances/{}/delete", pyfmt::quote(name, "")), &confirm, &ctx.csrf_input())
    )
}

pub(super) fn add_instance_link(ctx: &UiCtx) -> String {
    link(ctx, " connector-card-add", &form_href("instance", ""), "add", "Add instance")
}

/// The access bundles; empty until there is an instance they can belong to.
pub(super) fn bundles_card(ctx: &UiCtx) -> String {
    let config = read_gitlab_config(ctx);
    if section(&config, "instances").is_empty() {
        return String::new();
    }
    let webhooks = section(&read_slack_config(ctx), "bundle_webhooks");
    let list: String = section(&config, "bundles")
        .iter()
        .map(|(name, bundle)| {
            let webhook =
                if webhooks.contains_key(name) { format!(" · {}", h(&ctx.t("Slack webhook"))) } else { String::new() };
            let confirm = ctx.tf(
                "Delete access bundle {name}? Any project alias using it will need to be reassigned first.",
                &[("name", name)],
            );
            let delete = delete_form(
                ctx,
                &format!("/settings/access-bundles/{}/delete", pyfmt::quote(name, "")),
                &confirm,
                &ctx.csrf_input(),
            );
            rows::row(&rows::Row {
                title: name,
                about: &format!("<p>{}{webhook}</p>", h(&str_of(bundle.get("instance")))),
                actions: &format!("{}{}", link(ctx, "", &form_href("bundle", name), "edit", "Edit"), rows::menu(ctx, name, &delete)),
                ..Default::default()
            })
        })
        .collect();
    let count = section(&config, "bundles").len();
    let list = if list.is_empty() {
        format!("<div class='set-row'><p class='set-about'>{}</p></div>", h(&ctx.t("(no access bundles configured)")))
    } else {
        list
    };
    let group = rows::group(
        &ctx.t("GitLab access bundles"),
        count,
        &link(ctx, " connector-card-add", &form_href("bundle", ""), "add", "Add bundle"),
        &list,
    );
    let note = h(&ctx.t("A project-specific GitLab token (and optional Slack webhook) for projects whose default instance token doesn't have full access."));
    group.replacen("<div class='set-list'>", &format!("<p class='set-note'>{note}</p><div class='set-list'>"), 1)
}

/// Under the form of a new GitLab connector: the other kind of GitLab account.
pub(super) fn instance_hint(ctx: &UiCtx) -> String {
    format!(
        "<p class='section-subtitle'>{} <a href='{}'>{}</a></p>",
        h(&ctx.t("Access bundles and the GitLab skills use an instance from the GitLab config file instead.")),
        h(&form_href("instance", "")),
        h(&ctx.t("Add instance"))
    )
}

fn text_input(id: &str, name: &str, value: &str, placeholder: &str) -> String {
    format!(
        "<input type='text' id='{id}' name='{name}' value=\"{}\" placeholder=\"{}\" required>",
        h(value),
        h(placeholder)
    )
}

/// A password field; `saved` is the config's value, of which only the state is shown.
fn secret_row(ctx: &UiCtx, name: &str, label: &str, saved: Option<&str>, required: bool) -> String {
    let id = format!("gl-{name}");
    let hint = if saved.is_some_and(|s| !s.is_empty()) { ctx.t("Leave blank to keep the current one.") } else { String::new() };
    let need = if required { " required" } else { "" };
    let input = format!(
        "<input type='password' id='{id}' name='{name}' autocomplete='new-password' aria-describedby='{id}-help'{need}>"
    );
    let state = saved.map(|s| secret_status(ctx, s)).unwrap_or_default();
    let row = form_row(ctx, &id, &ctx.t(label), &input, required, &hint, false);
    // The state goes inside the field, after its help.
    row.strip_suffix("</div>").map_or(row.clone(), |open| format!("{open}<span>{state}</span></div>"))
}

/// `name` as a field of a new entry, or fixed for one that exists: projects refer to it.
fn name_row(ctx: &UiCtx, field: &str, name: &str, exists: bool, placeholder: &str) -> String {
    let input = text_input("gl-name", field, name, &ctx.t(placeholder));
    let input = if exists { input.replace(" required>", " readonly>") } else { input };
    form_row(ctx, "gl-name", &ctx.t("Name"), &input, true, "", false)
}

fn card(ctx: &UiCtx, title: &str, action: &str, rows: &str, extra: &str) -> String {
    format!(
        "<div class='card connector-form-card'><div class='section-header'><h2>{}</h2></div>\
<form method='post' action='{action}' class='connector-form' autocomplete='off'>{}\
<div class='connector-fields'>{rows}</div><div class='connector-actions'>\
<button type='submit' class='btn btn-primary'>{} {}</button>\
<a class='btn connector-cancel' href='/connectors'>{}</a></div></form>{extra}</div>",
        h(title),
        ctx.csrf_input(),
        icons::icon("save"),
        h(&ctx.t("Save")),
        h(&ctx.t("Cancel"))
    )
}

pub(super) fn instance_form(ctx: &UiCtx, name: &str) -> String {
    let instances = section(&read_gitlab_config(ctx), "instances");
    let saved = instances.get(name);
    let url = str_of(saved.and_then(|i| i.get("url")));
    let token = saved.map(|i| str_of(i.get("token")));
    let rows = [
        name_row(ctx, "alias", name, saved.is_some(), "instance name"),
        form_row(ctx, "gl-url", &ctx.t("URL"), &text_input("gl-url", "url", &url, "https://gitlab.example.com"), true, "", false),
        secret_row(ctx, "token", "GitLab access token", token.as_deref(), saved.is_none()),
    ]
    .concat();
    let title = if saved.is_some() { ctx.t("GitLab instance") } else { ctx.t("Add instance") };
    card(ctx, &title, "/settings/gitlab/instances", &rows, "")
}

pub(super) fn bundle_form(ctx: &UiCtx, name: &str) -> String {
    let config = read_gitlab_config(ctx);
    let bundles = section(&config, "bundles");
    let saved = bundles.get(name);
    let webhook = str_of(section(&read_slack_config(ctx), "bundle_webhooks").get(name));
    let current = saved.map_or_else(|| str_of(config.get("default")), |b| str_of(b.get("instance")));
    let options: String = section(&config, "instances")
        .keys()
        .map(|i| format!("<option value=\"{0}\"{1}>{0}</option>", h(i), if *i == current { " selected" } else { "" }))
        .collect();
    let token = saved.map(|b| str_of(b.get("token")));
    let has_webhook = saved.is_some() && !webhook.is_empty();
    let rows = [
        name_row(ctx, "name", name, saved.is_some(), "bundle name"),
        form_row(ctx, "gl-instance", &ctx.t("Instance"), &format!("<select id='gl-instance' name='instance'>{options}</select>"), true, "", false),
        secret_row(ctx, "token", "GitLab access token", token.as_deref(), saved.is_none()),
        secret_row(ctx, "webhook_url", "Slack webhook URL", saved.map(|_| webhook.as_str()), false),
    ]
    .concat();
    let clear = if has_webhook {
        let confirm = ctx.tf("Clear the Slack webhook override for bundle {name}?", &[("name", name)]);
        format!(
            "<form method='post' action='/settings/access-bundles/{}/clear-webhook' class='daemon-action-form gitlab-clear'>{}\
<button type='submit' class='btn btn-neutral' data-confirm=\"{}\">{}</button></form>",
            h(&pyfmt::quote(name, "")),
            ctx.csrf_input(),
            h(&confirm),
            h(&ctx.t("Clear Slack webhook"))
        )
    } else {
        String::new()
    };
    let title = if saved.is_some() { ctx.t("GitLab access bundle") } else { ctx.t("Add bundle") };
    card(ctx, &title, "/settings/access-bundles", &rows, &clear)
}
