//! Mac app panes: a list on the left, the open item beside it and, when the item has
//! them, its details on the right. The styles are under "Panes" in `_STYLE`; the script
//! moves through the list with the arrow keys, slides the details in where there is no
//! room for them, and keeps every pane's scroll position over a reload.
//!
//! `main` is `<div class='pane-item'>` (a `.pane-head` and a `.pane-scroll`), then maybe
//! `<aside class='pane-details' id='pane-details'>`. A `[data-pane-details]` button in it
//! shows and hides the details. Each scrolling part names itself with `data-pane-scroll`.

use super::pyfmt::escape;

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
    /// Something is open: where only one pane fits, it is the item.
    pub open: bool,
}

pub fn html(p: &Panes) -> String {
    format!(
        "<div class='panes-room'><div class='panes{open}' id='panes'>\
         <section class='pane-list' aria-label='{list_label}'><div class='pane-head'>{head}</div>\
         <div class='pane-scroll' id='{list_id}' data-pane-scroll='list'>{list}</div></section>\
         <section class='pane-main' id='{main_id}' aria-label='{main_label}'>{main}</section></div></div>{SCRIPT}",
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
