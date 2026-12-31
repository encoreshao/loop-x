//! Mac app panes: a list on the left, the open item beside it and, when the item has
//! them, its details on the right. The styles are under "Panes" in `_STYLE`; the script
//! moves through the list with the arrow keys, slides the details in where there is no
//! room for them, and keeps every pane's scroll position over a reload. It also measures
//! the room (`data-fit`): a CSS container would trap the fixed sheets of the page in it.
//!
//! `main` is `<div class='pane-item'>` (a `.pane-head` and a `.pane-scroll`), then maybe
//! `<aside class='pane-details' id='pane-details'>`. A `[data-pane-details]` button in it
//! shows and hides the details. Each scrolling part names itself with `data-pane-scroll`.

use super::pyfmt::escape;
use super::{
    i18n::{self, Lang},
    icons,
};

/// The list `render_shell` puts beside a page.
#[derive(Debug, Clone, Default)]
pub struct PaneList {
    pub title: String,
    /// Markup under the title, which does not scroll with the rows.
    pub head: String,
    pub rows: String,
    /// The view this list belongs to, `(address, name)`: a link back to its pages.
    pub up: Option<(String, String)>,
    /// Short links only, so the column is slim.
    pub slim: bool,
    /// Nothing was asked for, so where only one pane fits it is the list.
    pub first: bool,
}

/// One row of a list with two lines: what it is and how it stands, then more about it.
pub struct Row<'a> {
    pub id: &'a str,
    pub href: &'a str,
    pub open: bool,
    /// Markup before the text: an icon or a mark.
    pub lead: &'a str,
    pub title: &'a str,
    /// Markup at the end of the first line.
    pub state: &'a str,
    pub about: &'a str,
}

pub fn row(r: &Row) -> String {
    format!(
        "<a class='pane-row{on}'{id} href='{href}'{current}>{lead}<span class='pane-row-text'>\
         <span class='pane-row-line'><span class='pane-row-title'>{title}</span>{state}</span>{about}</span></a>",
        on = if r.open { " is-open" } else { "" },
        id = if r.id.is_empty() { String::new() } else { format!(" id='{}'", escape(r.id)) },
        href = escape(r.href),
        current = if r.open { " aria-current='true'" } else { "" },
        lead = r.lead,
        title = escape(r.title),
        state = r.state,
        about = if r.about.is_empty() { String::new() } else { format!("<span class='pane-row-about'>{}</span>", escape(r.about)) },
    )
}

/// A heading between rows.
pub fn group(label: &str) -> String {
    format!("<h2 class='pane-group'>{}</h2>", escape(label))
}

/// `body`, a whole page, beside its list. An overview counts as open too, so where only
/// one pane fits it is the page, with a button for the list.
pub fn beside(lang: Lang, list: &PaneList, body: &str) -> String {
    let title = escape(&list.title);
    let main = format!(
        "<div class='pane-item'><div class='pane-bar'><button type='button' class='pane-tool' data-pane-list>{}{title}</button></div>\
         <div class='pane-scroll pane-page' data-pane-scroll='main'>{body}</div></div>",
        icons::icon("arrow_back"),
    );
    let up = list.up.as_ref().map_or_else(String::new, |(href, name)| {
        format!(
            "<a class='pane-up' href='{}'>{}{}</a>",
            escape(href),
            icons::icon("chevron_left"),
            escape(name)
        )
    });
    html(&Panes {
        slim: list.slim,
        list_label: &list.title,
        main_label: &i18n::t(lang, "Page", &[]),
        list_head: &format!("{up}<p class='pane-title'>{title}</p>{}", list.head),
        list_id: "pane-rows",
        list: &list.rows,
        main_id: "pane-main",
        main: &main,
        open: !list.first,
    })
}

pub struct Panes<'a> {
    /// What the list and the open item are, for screen readers.
    pub list_label: &'a str,
    pub main_label: &'a str,
    /// Markup: the title and filters above the list, which do not scroll with it.
    pub list_head: &'a str,
    pub list_id: &'a str,
    pub list: &'a str,
    pub main_id: &'a str,
    pub main: &'a str,
    pub slim: bool,
    /// Something is open: where only one pane fits, it is the item.
    pub open: bool,
}

pub fn html(p: &Panes) -> String {
    format!(
        "<div class='panes-room'><div class='panes{slim}{open}' id='panes'>\
         <section class='pane-list' aria-label='{list_label}'><div class='pane-head'>{head}</div>\
         <div class='pane-scroll' id='{list_id}' data-pane-scroll='list'>{list}</div></section>\
         <section class='pane-main' id='{main_id}' aria-label='{main_label}'>{main}</section></div></div>{SCRIPT}",
        slim = if p.slim { " is-slim" } else { "" },
        open = if p.open { " has-open" } else { "" },
        list_label = escape(p.list_label),
        main_label = escape(p.main_label),
        head = p.list_head,
        list_id = p.list_id,
        list = p.list,
        main_id = p.main_id,
        main = p.main,
    )
}

const SCRIPT: &str = include_str!("panes/script.html");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_beside_its_list_can_go_back_to_it() {
        let list = PaneList {
            title: "A<b>".into(),
            head: "<i>tabs</i>".into(),
            rows: "<a>row</a>".into(),
            up: Some(("/x?a=1&b".into(), "Up<".into())),
            ..Default::default()
        };
        let page = beside(Lang::En, &list, "<h1>Body</h1>");
        assert!(page.contains("has-open") && page.contains("data-pane-list"));
        assert!(page.contains("<p class='pane-title'>A&lt;b&gt;</p><i>tabs</i>"));
        assert!(
            page.contains("<a class='pane-up' href='/x?a=1&amp;b'>") && page.contains("Up&lt;</a>")
        );
        assert!(page.contains("data-pane-scroll='main'><h1>Body</h1></div>"));
        // A fixed sheet in the page must be placed on the window, not on the pane.
        let css = crate::ui::consts::ds("_STYLE");
        assert!(!css.contains("container: panes") && !css.contains("@container panes"));
    }

    #[test]
    fn labels_are_escaped_and_only_an_open_item_is_marked() {
        let page = |open| {
            html(&Panes {
                list_label: "l'<b>",
                main_label: "m'",
                list_head: "<h1>T</h1>",
                list_id: "a",
                list: "<i>row</i>",
                main_id: "b",
                main: "<p>item</p>",
                slim: false,
                open,
            })
        };
        let shut = page(false);
        assert!(
            !shut.contains("l'<b>") && shut.contains("aria-label='m&#x27;'"),
            "{shut}"
        );
        assert!(shut.contains("<div class='panes' id='panes'>") && shut.contains("<i>row</i>"));
        assert!(page(true).contains("<div class='panes has-open' id='panes'>"));
    }
}
