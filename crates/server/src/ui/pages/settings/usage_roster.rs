//! Settings → AI CLI → "Usage by CLI": the subscription usage of every installed CLI
//! LoopX can read (Claude, Codex), tightest window first. Loaded when the AI CLI tab
//! is first shown, like the Claude account card, because the Claude reading uses
//! the Keychain token.

use super::claude_account::{meter_html, reset_text};
use crate::ui::pyfmt::escape as h;
use crate::ui::routes::{Registry, UiCtx, UiResponse};
use chrono::{DateTime, Utc};
use loopx_core::codex_usage::CodexReading;
use loopx_core::quota::Window;

pub const FRAGMENT_URL: &str = "/ai-cli/usage";

pub fn register(r: &mut Registry) {
    r.get(FRAGMENT_URL, fragment);
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Row {
    pub cli: &'static str,
    pub windows: Vec<Window>,
    pub observed_at: Option<DateTime<Utc>>,
    pub reason: Option<String>,
}

pub(crate) fn roster_rows(
    claude: Option<Result<Vec<Window>, String>>,
    codex: Option<Result<CodexReading, String>>,
) -> Vec<Row> {
    let row = |cli, r: Result<(Vec<Window>, Option<DateTime<Utc>>), String>| match r {
        Ok((windows, observed_at)) => Row { cli, windows, observed_at, reason: None },
        Err(e) => Row { cli, windows: Vec::new(), observed_at: None, reason: Some(e) },
    };
    let mut rows: Vec<Row> = [
        claude.map(|r| row("claude", r.map(|w| (w, None)))),
        codex.map(|r| row("codex", r.map(|c| (c.windows, c.observed_at)))),
    ]
    .into_iter()
    .flatten()
    .collect();
    let tightest = |r: &Row| r.windows.iter().map(|w| w.used_percent).fold(f64::NEG_INFINITY, f64::max);
    rows.sort_by(|a, b| tightest(b).total_cmp(&tightest(a)));
    rows
}

fn installed(ctx: &UiCtx, cli: &str) -> bool {
    let names = loopx_core::ai_cli_config::binary_candidates(cli);
    let flags = super::general::cli_available(ctx, names);
    super::general::cli_found(&flags, cli) == Some(true)
}

fn live_claude(ctx: &UiCtx) -> Result<Vec<Window>, String> {
    let config = loopx_core::ai_cli_config::load_config(&ctx.state.ai_cli_config_path());
    super::claude_account::shared_usage(&loopx_core::account_switch::primary(&config))
}

fn row_html(ctx: &UiCtx, row: &Row) -> String {
    let as_of = row
        .observed_at
        .map(|at| {
            format!(
                "<span class='usage-roster-asof'>{}</span>",
                h(&ctx.tf("as of {when}", &[("when", &reset_text(ctx.state.now(), at))]))
            )
        })
        .unwrap_or_default();
    let body = match &row.reason {
        Some(why) if why == loopx_core::codex_usage::NO_USAGE => format!(
            "<p class='usage-roster-reason'>{}</p>",
            h(&ctx.t("No Codex usage recorded yet"))
        ),
        Some(why) => format!("<p class='usage-roster-reason'>{}</p>", h(why)),
        None => format!(
            "<div class='usage-meters'>{}</div>",
            row.windows.iter().map(|w| meter_html(ctx, w)).collect::<String>()
        ),
    };
    format!(
        "<li class='usage-roster-row'><div class='usage-roster-head'><strong>{}</strong>{as_of}</div>{body}</li>",
        h(&crate::ui::ai_cli::display_name(row.cli))
    )
}

pub(crate) fn fragment_html(ctx: &UiCtx) -> String {
    // Reading Claude's usage takes its Keychain token: only while Claude is the CLI in use.
    let claude_selected =
        loopx_core::ai_cli_config::get_selected_cli(&ctx.state.ai_cli_config_path()) == "claude";
    let claude = (claude_selected && installed(ctx, "claude")).then(|| match &ctx.state.claude_snapshot {
        Some(snap) => snap.usage.clone(),
        None => live_claude(ctx),
    });
    let codex = installed(ctx, "codex").then(|| match &ctx.state.codex_usage {
        Some(r) => r.clone(),
        None => loopx_core::codex_usage::read_codex_usage(
            &loopx_core::codex_usage::default_codex_home(),
            Utc::now(),
        ),
    });
    let rows = roster_rows(claude, codex);
    if rows.is_empty() {
        return format!(
            "<p class='section-subtitle'>{}</p>",
            h(&ctx.t("No CLI whose usage LoopX can read is installed."))
        );
    }
    format!(
        "<ul class='usage-roster'>{}</ul>",
        rows.iter().map(|r| row_html(ctx, r)).collect::<String>()
    )
}

/// The card, empty but for a spinner; its script loads the fragment when the AI CLI
/// tab is first shown, and again on Refresh.
pub fn card(ctx: &UiCtx) -> String {
    let load_error = serde_json::to_string(&format!(
        "<p class='inline-error'>{}</p>",
        h(&ctx.t("Couldn't load this section."))
    ))
    .unwrap_or_default()
    .replace('<', "\\u003c");
    format!(
        "<section class='card' data-usage-roster>\
<div class='section-header'>{icon}<h2>{title}</h2></div>\
<p class='section-subtitle'>{subtitle}</p>\
<div data-usage-body data-lazy-src='{FRAGMENT_URL}'><div class='lazy-loading'><div class='md-spinner'></div>\
<p class='loading-text'>{loading}<span class='loading-dots'><span>.</span><span>.</span><span>.</span></span></p></div></div>\
<div class='claude-actions'><button type='button' class='btn btn-neutral' data-usage-refresh>{refresh}</button></div>\
<script>
(function() {{
  var card = document.querySelector('[data-usage-roster]');
  if (!card) return;
  var body = card.querySelector('[data-usage-body]');
  var button = card.querySelector('[data-usage-refresh]');
  var spinner = body.innerHTML;
  var busy = false;
  function load() {{
    if (busy) return;
    busy = true;
    button.disabled = true;
    body.innerHTML = spinner;
    fetch(body.getAttribute('data-lazy-src'))
      .then(function(r) {{ return r.text(); }})
      .then(function(html) {{ body.innerHTML = html; }})
      .catch(function() {{ body.innerHTML = {load_error}; }})
      .then(function() {{ busy = false; button.disabled = false; }});
  }}
  button.addEventListener('click', load);
  var panel = card.closest('[data-tab-panel]');
  if (!panel || !panel.hidden) {{ load(); return; }}
  document.addEventListener('click', function opened(ev) {{
    if (!ev.target.closest('[data-tab-target=\"ai-cli\"]')) return;
    document.removeEventListener('click', opened);
    load();
  }});
}})();
</script></section>",
        icon = crate::ui::consts::ds("_SECTION_ICON_AI_CLI"),
        title = h(&ctx.t("Usage by CLI")),
        subtitle = h(&ctx.t("How much of each installed AI CLI's subscription is used, tightest first. Codex's numbers are from its last session.")),
        loading = h(&ctx.t("Loading usage")),
        refresh = h(&ctx.t("Refresh")),
    )
}

fn fragment(ctx: &UiCtx) -> UiResponse {
    UiResponse::html(fragment_html(ctx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{UiRequest, UiState};
    use chrono::TimeZone;

    fn w(label: &'static str, used: f64) -> Window {
        Window {
            label,
            used_percent: used,
            resets_at: Some(Utc.with_ymd_and_hms(2026, 12, 5, 9, 0, 0).unwrap()),
        }
    }

    fn reading(used: f64) -> CodexReading {
        CodexReading {
            windows: vec![w("5-hour", 10.0), w("weekly", used)],
            observed_at: Some(Utc.with_ymd_and_hms(2026, 12, 4, 8, 30, 0).unwrap()),
        }
    }

    fn state(dir: &std::path::Path, installed: &[&str]) -> UiState {
        let mut st = UiState::explicit(
            dir,
            dir,
            dir,
            dir,
            "tok",
            Some(Utc.with_ymd_and_hms(2026, 12, 4, 12, 0, 0).unwrap()),
        );
        st.cli_pinned = Some(installed.iter().map(|s| s.to_string()).collect());
        st.claude_snapshot = Some(loopx_core::claude_status::Snapshot {
            account: Err("not checked".into()),
            usage: Ok(vec![w("5-hour", 40.0)]),
        });
        st.codex_usage = Some(Ok(reading(92.0)));
        st
    }

    fn render(st: &UiState) -> String {
        let req = UiRequest::get(FRAGMENT_URL);
        String::from_utf8(fragment(&UiCtx::new(st, &req)).body).unwrap()
    }

    #[test]
    fn roster_sorts_tightest_first() {
        let rows = roster_rows(Some(Ok(vec![w("5-hour", 40.0)])), Some(Ok(reading(92.0))));
        let clis: Vec<_> = rows.iter().map(|r| r.cli).collect();
        assert_eq!(clis, vec!["codex", "claude"]);
    }

    #[test]
    fn roster_shows_a_reason_without_numbers() {
        let rows = roster_rows(
            Some(Ok(vec![w("5-hour", 40.0)])),
            Some(Err("No Codex usage recorded yet".into())),
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].cli, "claude");
        assert_eq!(rows[1].cli, "codex");
        assert_eq!(rows[1].reason.as_deref(), Some("No Codex usage recorded yet"));
        assert!(rows[1].windows.is_empty());
    }

    #[test]
    fn roster_lists_only_installed_clis() {
        let d = tempfile::tempdir().unwrap();
        let html = render(&state(d.path(), &["claude"]));
        assert!(html.contains("Claude"), "{html}");
        assert!(!html.contains("Codex"), "{html}");
    }

    #[test]
    fn fragment_renders_meters_and_as_of() {
        let d = tempfile::tempdir().unwrap();
        let html = render(&state(d.path(), &["claude", "codex"]));
        assert_eq!(html.matches("role='progressbar'").count(), 3, "{html}");
        assert!(html.contains("as of"), "{html}");
        assert!(html.find("Codex").unwrap() < html.find("Claude").unwrap(), "{html}");
        assert!(html.contains("is-high"), "92% is over the warning line: {html}");
    }

    #[test]
    fn the_claude_row_shows_only_while_claude_is_selected() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path(), &["claude", "codex"]);
        std::fs::write(st.ai_cli_config_path(), r#"{"cli": "codex"}"#).unwrap();
        let html = render(&st);
        assert!(html.contains("Codex"), "{html}");
        assert!(!html.contains("Claude"), "{html}");
        std::fs::write(st.ai_cli_config_path(), r#"{"cli": "claude"}"#).unwrap();
        assert!(render(&st).contains("Claude"));
    }

    #[test]
    fn the_no_usage_reason_is_translated() {
        let d = tempfile::tempdir().unwrap();
        let mut st = state(d.path(), &["codex"]);
        st.codex_usage = Some(Err(loopx_core::codex_usage::NO_USAGE.into()));
        let req = UiRequest::get(FRAGMENT_URL).with_header("cookie", "loop_lang=fr");
        let html = String::from_utf8(fragment(&UiCtx::new(&st, &req)).body).unwrap();
        assert!(!html.contains("No Codex usage recorded yet"), "{html}");
    }

    #[test]
    fn fragment_without_any_readable_cli_says_so() {
        let d = tempfile::tempdir().unwrap();
        let html = render(&state(d.path(), &["gemini"]));
        assert!(html.contains("No CLI whose usage LoopX can read is installed"), "{html}");
    }

    #[test]
    fn the_card_is_a_spinner_that_loads_the_fragment() {
        let d = tempfile::tempdir().unwrap();
        let st = state(d.path(), &["claude"]);
        let html = card(&UiCtx::new(&st, &UiRequest::get("/settings?tab=ai-cli")));
        assert!(html.contains("data-usage-roster"), "{html}");
        assert!(html.contains("data-lazy-src='/ai-cli/usage'"), "{html}");
        assert!(html.contains("md-spinner"), "{html}");
        assert!(!html.contains("data-lazy-load"), "{html}");
    }
}
