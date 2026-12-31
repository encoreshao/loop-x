//! Rows of a Settings list, as in the Mac's System Settings: what it is on the left, how it
//! is doing in words, one button and a menu with the rest. Connectors, Daemons and Skills
//! share them; the styles are under "Settings lists" in `_STYLE.txt`.

use crate::ui::icons;
use crate::ui::pyfmt::escape;
use crate::ui::routes::UiCtx;

/// One row. Every field but `title` and `attrs` is HTML.
#[derive(Default)]
pub struct Row<'a> {
    pub lead: &'a str,
    pub title: &'a str,
    pub about: &'a str,
    pub status: &'a str,
    pub actions: &'a str,
    /// Shown under the row, across its width.
    pub below: &'a str,
}

pub fn row(r: &Row) -> String {
    let some = |class: &str, html: &str| match html {
        "" => String::new(),
        _ => format!("<div class='{class}'>{html}</div>"),
    };
    format!(
        "<div class='set-row'>{}<div class='set-text'><strong>{}</strong>{}</div>{}{}{}</div>",
        some("set-lead", r.lead),
        escape(r.title),
        some("set-about", r.about),
        r.status,
        some("set-actions", r.actions),
        r.below,
    )
}

/// A group of rows under its heading. `extra` sits at the heading's right.
pub fn group(heading: &str, count: usize, extra: &str, rows: &str) -> String {
    format!(
        "<section class='set-group'><div class='set-head'><h2>{} <span>{count}</span></h2>{extra}</div><div class='set-list'>{rows}</div></section>",
        escape(heading)
    )
}

/// A dot and a word. `tone` is ok, bad, busy or none.
pub fn status(tone: &str, text: &str, title: &str) -> String {
    let title = if title.is_empty() {
        String::new()
    } else {
        format!(" title='{}'", escape(title))
    };
    format!(
        "<span class='set-status is-{tone}'{title}>{}</span>",
        escape(text)
    )
}

/// The actions a row does not show, behind a "…" button.
pub fn menu(ctx: &UiCtx, of: &str, items: &str) -> String {
    if items.is_empty() {
        return String::new();
    }
    format!(
        "<div class='set-more'><button type='button' class='set-tool' data-set-menu aria-expanded='false' aria-label='{}'>{}</button><div class='set-menu' hidden>{items}</div></div>",
        escape(&ctx.tf("More actions for {name}", &[("name", of)])),
        icons::icon("more_horiz"),
    )
}

/// Opens and closes the menus and the parts under a row, and filters a page's rows.
pub const SCRIPT: &str = "<script>(function(){\
function close(but){document.querySelectorAll('[data-set-menu][aria-expanded=\"true\"]').forEach(function(b){\
if(b!==but){b.setAttribute('aria-expanded','false');b.nextElementSibling.hidden=true;}});}\
function flip(b,el){var on=el.hidden;el.hidden=!on;b.setAttribute('aria-expanded',String(on));}\
document.addEventListener('click',function(ev){\
var m=ev.target.closest('[data-set-menu]'),o=ev.target.closest('[data-set-open]'),all=ev.target.closest('[data-set-all]');\
if(!ev.target.closest('.set-menu'))close(m);\
if(m)flip(m,m.nextElementSibling);\
if(o)flip(o,document.getElementById(o.getAttribute('aria-controls')));\
if(all){all.previousElementSibling.classList.remove('is-long');all.remove();}});\
document.addEventListener('keydown',function(ev){if(ev.key!=='Escape')return;\
var b=document.querySelector('[data-set-menu][aria-expanded=\"true\"]');if(b){close();b.focus();}});\
var f=document.querySelector('[data-set-filter]');\
if(f)f.addEventListener('input',function(){var q=f.value.trim().toLowerCase(),any=false;\
document.querySelectorAll('.set-group').forEach(function(g){var n=0;\
g.classList.toggle('is-filtered',!!q);\
g.querySelectorAll('.set-list > *').forEach(function(r){var hit=r.textContent.toLowerCase().indexOf(q)>=0;r.hidden=!hit;if(hit)n++;});\
g.hidden=!n&&!!q;any=any||n>0;});\
var none=document.querySelector('[data-set-none]');if(none)none.hidden=any||!q;});\
})();</script>";
