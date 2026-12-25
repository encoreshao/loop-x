//! `/nav/list?of=<view address>`: one view's list, which the collapsed sidebar shows
//! beside that view's icon (see the "nav-flyout" script in `shell.tpl`).

use crate::ui::nav;
use crate::ui::routes::{Registry, UiCtx, UiResponse};

pub fn register(r: &mut Registry) {
    r.get("/nav/list", list);
}

fn list(ctx: &UiCtx) -> UiResponse {
    match nav::list_html(ctx, ctx.query().first("of").unwrap_or_default()) {
        Some(html) => UiResponse::html(html),
        None => UiResponse::not_found(ctx.lang),
    }
}
