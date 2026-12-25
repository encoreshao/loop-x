//! The search popup (⌘K or the topbar's search icon): every page, every view and
//! tab inside a page, and every enabled automation, rendered into the shell so
//! filtering needs no request. The behaviour is `assets/search/search.js`.

use super::hub::{self, Hub};
use super::i18n::{self, Lang};
use super::state::UiState;
use super::{assets, components, consts, icons, nav, pyfmt};
use serde_json::Value;

struct Entry {
    href: String,
    /// English, translated when rendered. English always matches too.
    label: String,
    /// The page a view belongs to; `None` for a page of its own.
    parent: Option<String>,
    icon: String,
    /// Listed before anything is typed.
    top: bool,
}

/// Pages that are no hub: `(path, label, icon)`.
const PAGES: &[(&str, &str, &str)] = &[
    ("/tasks", "Tasks", "task_alt"),
    ("/projects", "Projects", "folder"),
    ("/needs-you", "Needs you", "bell"),
    ("/office", "Office", components::ICON_OFFICE),
    ("/terminal", "Terminal", "terminal"),
    ("/update", "Update", "system_update"),
];

/// `/settings?tab=`: the tabs inside Settings → General.
const SETTINGS_TABS: &[(&str, &str)] = &[
    ("appearance", "Appearance"),
    ("notifications", "Notifications"),
    ("ai-cli", "AI CLI"),
    ("instructions", "Instructions"),
    ("voice", "Voice"),
];

const CREATOR_TABS: &[(&str, &str)] = &[
    ("discover", "Discover"),
    ("library", "Library"),
    ("showcase", "Showcase"),
    ("videos", "Videos"),
    ("jobs", "Jobs"),
];

fn push_tabs(out: &mut Vec<Entry>, path: &str, parent: &str, icon: &str, tabs: &[(&str, &str)]) {
    out.extend(tabs.iter().map(|(key, label)| Entry {
        href: format!("{path}?tab={key}"),
        label: (*label).to_string(),
        parent: Some(parent.to_string()),
        icon: icon.to_string(),
        top: false,
    }));
}

fn push_hub(out: &mut Vec<Entry>, page: &Hub, parent: Option<&str>) {
    out.push(Entry {
        href: page.path.clone(),
        label: page.label.clone(),
        parent: parent.map(str::to_string),
        icon: page.icon.clone(),
        top: true,
    });
    out.extend(page.views.iter().map(|view| Entry {
        href: format!("{}?view={}", page.path, view.key),
        label: view.label.clone(),
        parent: Some(page.label.clone()),
        icon: page.icon.clone(),
        top: false,
    }));
}

fn entries(state: &UiState) -> Vec<Entry> {
    let mut out = Vec::new();
    for page in hub::hubs() {
        push_hub(&mut out, &page, None);
        if page.key == "settings" {
            push_tabs(&mut out, &page.path, &page.label, &page.icon, SETTINGS_TABS);
        }
    }
    out.extend(PAGES.iter().map(|(path, label, icon)| Entry {
        href: (*path).to_string(),
        label: (*label).to_string(),
        parent: None,
        icon: icons::icon(icon),
        top: true,
    }));
    for (view, label) in [
        ("", "Memory"),
        ("?view=graph", "Graph"),
        ("?view=add", "Add project"),
    ] {
        out.push(Entry {
            href: format!("/projects{view}"),
            label: label.to_string(),
            parent: Some("Projects".to_string()),
            icon: icons::icon("folder"),
            top: false,
        });
    }
    let video = icons::icon("video");
    out.push(Entry {
        href: "/creator".to_string(),
        label: "Creator".to_string(),
        parent: None,
        icon: video.clone(),
        top: true,
    });
    push_tabs(&mut out, "/creator", "Creator", &video, CREATOR_TABS);
    out.push(Entry {
        href: "/loops".to_string(),
        label: "All automations".to_string(),
        parent: None,
        icon: consts::ds("_SECTION_ICON_LOOPS").to_string(),
        top: true,
    });
    for entry in nav::registered_loops(state) {
        let Some(name) = entry.get("name").and_then(Value::as_str) else {
            continue;
        };
        if !name.is_empty() && nav::loop_is_visible(state, &entry) {
            let page = super::pages::loops::page_of(name, &entry);
            push_hub(&mut out, &page, Some("Automation"));
        }
    }
    out
}

/// The names a page had before, still found by a search.
const OLD_NAMES: &[(&str, &str)] = &[("/", "dashboard"), ("/tasks", "work agents")];

fn item_html(lang: Lang, n: usize, entry: &Entry) -> String {
    let t = |s: &str| i18n::t(lang, s, &[]);
    let label = t(&entry.label);
    let parent = entry.parent.as_deref().map(t).unwrap_or_default();
    let mut terms = format!("{label} {parent}");
    if lang != Lang::En {
        terms = format!(
            "{terms} {} {}",
            entry.label,
            entry.parent.as_deref().unwrap_or("")
        );
    }
    if let Some((_, old)) = OLD_NAMES.iter().find(|(href, _)| *href == entry.href) {
        terms = format!("{terms} {old}");
    }
    format!(
        "<a class='search-item' id='search-item-{n}' role='option' tabindex='-1' aria-selected='false' href='{}' data-terms='{}'{}{}>{}<span class='search-item-label'>{}</span><span class='search-item-parent'>{}</span></a>",
        pyfmt::escape(&entry.href),
        pyfmt::escape(&terms.to_lowercase()),
        if entry.top { " data-top" } else { "" },
        if entry.top { "" } else { " hidden" },
        entry.icon,
        pyfmt::escape(&label),
        pyfmt::escape(&parent),
    )
}

/// The topbar button that opens the popup.
pub fn trigger_html(lang: Lang) -> String {
    let label = pyfmt::escape(&i18n::t(lang, "Search", &[]));
    format!(
        "<button type='button' class='topbar-icon topbar-search' id='search-trigger' aria-haspopup='dialog' aria-controls='search-dialog' aria-keyshortcuts='Meta+K Control+K' aria-label='{label}' title='{label} (⌘K)'>{}</button>",
        icons::icon("search")
    )
}

/// The popup itself, closed, with its script.
pub fn dialog_html(state: &UiState, lang: Lang) -> String {
    let t = |s: &str| pyfmt::escape(&i18n::t(lang, s, &[]));
    let items: String = entries(state)
        .iter()
        .enumerate()
        .map(|(n, e)| item_html(lang, n, e))
        .collect();
    format!(
        "<dialog class='search-dialog' id='search-dialog' aria-label='{label}'>\
<div class='search-field'>{icon}<input type='text' id='search-input' class='search-input' role='combobox' aria-expanded='true' aria-controls='search-results' aria-autocomplete='list' aria-label='{label}' placeholder='{hint}' autocomplete='off' autocapitalize='off' spellcheck='false'>\
<button type='button' class='search-close' aria-label='{close}'>esc</button></div>\
<div class='search-results' id='search-results' role='listbox' aria-label='{label}'>{items}</div>\
<p class='search-empty' role='status' hidden>{empty}</p></dialog>\n<script>{js}</script>",
        label = t("Search"),
        icon = icons::icon("search"),
        hint = t("Search pages and automations…"),
        close = t("Close"),
        empty = t("No matching pages"),
        js = assets::text("search/search.js").expect("search.js"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(loops: &str) -> (tempfile::TempDir, UiState) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("loops.json"), loops).unwrap();
        let state = UiState::explicit(dir.path(), dir.path(), dir.path(), dir.path(), "tok", None);
        (dir, state)
    }

    #[test]
    fn it_lists_pages_views_tabs_and_enabled_automations_only() {
        let (_d, state) = state(
            r#"[{"name": "issue-loop", "enabled": true},
                {"name": "rss-watch-loop", "label": "RSS <Watch>", "enabled": true},
                {"name": "topic-loop", "enabled": false}]"#,
        );
        let html = dialog_html(&state, Lang::En);
        for href in [
            "/",
            "/insights?view=cost",
            "/settings?view=daemons",
            "/settings?tab=ai-cli",
            "/creator?tab=videos",
            "/tasks",
            "/loops",
            "/loops/issue-loop?view=worktrees",
            "/loops/rss-watch-loop",
        ] {
            assert!(html.contains(&format!("href='{href}'")), "{href}");
        }
        assert!(
            !html.contains("/loops/topic-loop"),
            "a disabled automation is not listed"
        );
        assert!(html.contains("RSS &lt;Watch&gt;"), "labels are escaped");
        assert!(!html.contains("#i-radio_button_unchecked"));
    }

    #[test]
    fn a_translated_list_still_matches_english_words() {
        let (_d, state) = state("[]");
        let html = dialog_html(&state, Lang::Fr);
        assert!(
            html.contains("data-terms='paramètres  settings '"),
            "{html}"
        );
    }

    #[test]
    fn every_label_has_a_translation() {
        let labels = PAGES
            .iter()
            .map(|p| p.1)
            .chain(SETTINGS_TABS.iter().chain(CREATOR_TABS).map(|t| t.1))
            .filter(|l| *l != "AI CLI");
        for label in labels {
            assert!(i18n::has_translation(Lang::Fr, label), "{label}");
        }
    }

    #[test]
    fn every_icon_exists() {
        for (_, label, icon) in PAGES {
            assert!(icons::is_known(icon), "{label}: {icon}");
        }
    }
}
