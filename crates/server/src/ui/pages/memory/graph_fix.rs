//! Correcting the project graph: the form in a link's inspector, the list of
//! corrections under the graph, and their two POST routes. The rules themselves are
//! `loopx_core::graph_corrections`. A form is only accepted about a link, a name or a
//! reference that is in the graph right now, so nothing else can be stored.

use super::*;
use loopx_core::graph_corrections::{self, Rule};

/// The edge attribute the form is filled from: what the link was read from.
pub(super) fn refs_attr(e: &Edge) -> String {
    escape(&serde_json::to_string(&e.refs).unwrap_or_else(|_| "[]".into()))
}

/// The form of the link inspector. `graph.js` fills in the link and adds one choice
/// per name or reference, worded by the `data-say-*` attributes.
pub(super) fn form(ctx: &UiCtx, m: &Model) -> String {
    let options: String = m
        .projects
        .iter()
        .map(|p| format!("<option value='{0}'>{0}</option>", escape(&p.alias)))
        .collect();
    let choice = |value: &str, label: String| {
        format!(
            "<label class='mg-fix-opt'><input type='radio' name='choice' value='{value}'><span>{}</span></label>",
            escape(&label)
        )
    };
    format!(
        "<details class='mg-fix'><summary>{}</summary>\
         <form method='post' action='/insights/memory/graph/correct' data-say-secret='{}' data-say-service='{}' data-say-reference='{}' data-say-all='{}'>{}\
         <input type='hidden' name='from' data-slot='f-from'><input type='hidden' name='to' data-slot='f-to'><input type='hidden' name='kind' data-slot='f-kind'>\
         <fieldset class='mg-fix-opts'><legend>{}</legend><div class='mg-fix-refs' data-slot='refs'></div>\
         <label class='mg-fix-project' data-slot='project' hidden><span>{}</span><select name='project' class='mg-fix-select'><option value=''>{}</option>{options}</select></label>{}{}</fieldset>\
         <p class='mg-fix-note'>{}</p><button type='submit' class='mem-btn mem-btn-primary'>{}</button></form></details>",
        escape(&ctx.t("Something wrong?")),
        escape(&ctx.t("“{name}” is not a secret they share")),
        escape(&ctx.t("“{name}” is not a service they share")),
        escape(&ctx.t("“{name}” is a different project")),
        escape(&ctx.t("Applies to every project")),
        ctx.csrf_input(),
        escape(&ctx.t("What is wrong?")),
        escape(&ctx.t("It means")),
        escape(&ctx.t("None of my projects")),
        choice("kind", ctx.t("They are linked, but not in this way")),
        choice("pair", ctx.t("These projects are not related")),
        escape(&ctx.t("LoopX remembers this, also when profiles are rebuilt. You can undo it below the graph.")),
        escape(&ctx.t("Fix link")),
    )
}

fn describe(ctx: &UiCtx, rule: &Rule) -> String {
    match rule {
        Rule::Unrelated { a, b } => ctx.tf("{a} and {b} are not related", &[("a", a), ("b", b)]),
        Rule::NotLinked { from, to, kind } => {
            let label = KINDS
                .iter()
                .find(|k| k.as_str() == kind)
                .map_or_else(|| kind.clone(), |k| edge_label(ctx, *k));
            ctx.tf("{from} and {to}: not “{kind}”", &[("from", from), ("to", to), ("kind", &label)])
        }
        Rule::NotShared { name, .. } => ctx.tf("“{name}” does not link projects", &[("name", name)]),
        Rule::Reference { from: None, reference, project: Some(p) } => {
            ctx.tf("“{name}” means {project}", &[("name", reference), ("project", p)])
        }
        Rule::Reference { from: None, reference, project: None } => {
            ctx.tf("“{name}” is none of your projects", &[("name", reference)])
        }
        Rule::Reference { from: Some(f), reference, project: Some(p) } => {
            ctx.tf("“{name}” in {from} means {project}", &[("name", reference), ("from", f), ("project", p)])
        }
        Rule::Reference { from: Some(f), reference, project: None } => {
            ctx.tf("“{name}” in {from} is none of your projects", &[("name", reference), ("from", f)])
        }
    }
}

/// The corrections made so far, newest first, each with Undo. Nothing when there are
/// none; a line saying so when their file cannot be read.
pub(super) fn list(ctx: &UiCtx) -> String {
    let items = match graph_corrections::load(Some(&memory_root(ctx))) {
        Ok(all) if all.items.is_empty() => return String::new(),
        Ok(all) => all.items,
        Err(_) => {
            return format!(
                "<section class='card mg-fixes'><p class='mg-note' role='status'>{}{}</p></section>",
                icon("warning"),
                escape(&ctx.t("The saved corrections could not be read, so the graph is shown without them."))
            )
        }
    };
    let rows: String = items
        .iter()
        .rev()
        .map(|c| {
            let text = describe(ctx, &c.rule);
            format!(
                "<li><span class='mg-fixes-text'>{}</span><form method='post' action='/insights/memory/graph/undo'>{}{}\
                 <button type='submit' class='mem-btn' aria-label='{}'>{}</button></form></li>",
                escape(&text),
                ctx.csrf_input(),
                hidden("id", &c.id),
                escape(&ctx.tf("Undo: {what}", &[("what", &text)])),
                escape(&ctx.t("Undo"))
            )
        })
        .collect();
    format!(
        "<section class='card mg-fixes'><h2>{}</h2><p class='mem-muted'>{}</p><ul>{rows}</ul></section>",
        escape(&ctx.t("Corrections")),
        escape(&ctx.t("What you corrected in the graph. Agents that read the graph see it corrected too."))
    )
}

/// The rule a form asks for, when it is about something the graph shows now.
fn rule_of(ctx: &UiCtx, m: &Model) -> Result<Rule, Notice> {
    let form = ctx.form();
    let field = |k: &str| form.first(k).unwrap_or("");
    let edges = profile_graph::derive_edges_with(&parsed_profiles(m), digests(ctx, m), &aliases(m), hints(ctx, m));
    let e = edges
        .iter()
        .find(|e| e.from == field("from") && e.to == field("to") && e.kind.as_str() == field("kind"))
        .ok_or(Notice::GraphLinkGone)?;
    let name = match field("choice") {
        "pair" => return Ok(Rule::unrelated(&e.from, &e.to)),
        "kind" => return Ok(Rule::not_linked(&e.from, &e.to, e.kind)),
        other => other.strip_prefix("ref:").ok_or(Notice::BadInput)?,
    };
    let name = e.refs.iter().find(|r| *r == name).ok_or(Notice::GraphLinkGone)?;
    if !directed(e.kind) {
        return Ok(Rule::not_shared(e.kind, name));
    }
    let project = match field("project") {
        "" => None,
        raw => Some(m.projects.iter().find(|p| p.alias == raw).ok_or(Notice::BadInput)?.alias.as_str()),
    };
    // "It is a different project: the same one" corrects nothing.
    if project == Some(e.to.as_str()) {
        return Err(Notice::BadInput);
    }
    Ok(Rule::reference(&e.from, name, project))
}

pub(super) fn correct_route(ctx: &UiCtx) -> UiResponse {
    let m = model(ctx);
    let notice = match rule_of(ctx, &m) {
        Err(n) => n,
        Ok(rule) => match graph_corrections::add(rule, Utc::now(), Some(&memory_root(ctx))) {
            Ok(()) => Notice::GraphCorrected,
            Err(_) => Notice::GraphNotSaved,
        },
    };
    back(Back::Graph, notice)
}

pub(super) fn undo_route(ctx: &UiCtx) -> UiResponse {
    let form = ctx.form();
    let notice = match graph_corrections::remove(form.first("id").unwrap_or(""), Some(&memory_root(ctx))) {
        Ok(true) => Notice::GraphUndone,
        Ok(false) => Notice::BadInput,
        Err(_) => Notice::GraphNotSaved,
    };
    back(Back::Graph, notice)
}
