//! Server-rendered pages, ported from the Python dashboard (`bin/web/*.py`) and
//! checked against it byte for byte by `tests/golden_ui/`.
//!
//! Layout:
//!
//! * foundation: [`i18n`], [`csrf`], [`pyfmt`] (Python-exact `html.escape`,
//!   `json.dumps`, `quote`, `parse_qs`, `str.format`), [`template`] and [`consts`]
//!   (the extracted f-string templates and Python constants, see
//!   `tools/extract_ui_assets.py`), [`assets`];
//! * page chrome: [`shell`] (`render_shell`), [`nav`] (sidebar), [`hub`] (tabbed
//!   hubs), [`badge`], [`logos`], [`markdown`], [`update`], [`ai_cli`] (CLI names,
//!   logos and translated safety warnings);
//! * plumbing: [`routes`] (request/response types and the route registry),
//!   [`state`] (paths, CSRF token, kill switches), [`glue`] (the axum bridge);
//! * [`pages`]: one module per page group, each registering its own routes.
//!
//! See `tests/golden_ui/README.md` for how to port a page.

pub mod ai_cli;
pub mod assets;
pub mod badge;
pub mod bots_chat;
#[cfg(test)]
mod bots_tests;
pub mod components;
pub mod consts;
pub mod csrf;
pub mod gitlab;
pub mod glue;
pub mod hub;
pub mod i18n;
pub mod icons;
pub mod live_cache;
pub mod logos;
pub mod loop_areas;
pub mod markdown;
pub mod nav;
#[cfg(test)]
mod nav_tests;
pub mod office;
pub mod pages;
pub mod panes;
pub mod profile_jobs;
pub mod pyfmt;
pub mod release;
pub mod routes;
pub mod rows;
pub mod search;
#[cfg(test)]
mod secrets_tests;
pub mod shell;
pub mod sidebar_loops;
pub mod state;
pub mod tasks;
pub mod template;
pub mod update;
pub mod voice;

pub use routes::{Registry, UiCtx, UiRequest, UiResponse};
pub use state::UiState;
