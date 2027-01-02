# UI conventions

Moved out of `CLAUDE.md` to keep agent context small; the short rules there are binding, this has the reasons and details.

## UI changes use Apple App and Website styles

Every UI change (dashboard pages, `crates/server/assets/*`, the macOS app) must look
like Apple's apps and website: system font stack (`-apple-system`, `SF Pro`,
`ui-monospace` for code), hairline separators, 12-16px rounded corners, soft shadows,
translucent blurred material for sheets/sidebars/inspectors, one system-blue accent
with neutral grays, pill buttons and segmented controls, eased 200-350ms transitions
(`cubic-bezier(0.32, 0.72, 0, 1)`), full light/dark parity. Prefer a sheet or right-hand
inspector panel over a new tab or a browser popup. Keep the dashboard's `--md-*` tokens
as the color source, and keep functional motion (the loading spinner) under reduced
motion. The `impeccable` and `ui-ux-pro-max` skills carry the same rule.

## Never ship UI you have not rendered: forms, inputs and reused classes

A UI change is not done until you have looked at it rendered, in every state it can be in
(collapsed and expanded sections, tracked and untracked, empty and filled, light and dark).
`cargo test` and the golden snapshots only prove the markup did not change unexpectedly; they
cannot see a 270px-tall text box. Render it for real: build, run the sandbox from
"Development mode" with seeded config, fetch the page or its lazy fragment
(`/gitlab/live`), open the `<details>` you changed, and take a headless
Chrome screenshot (`--headless=new --screenshot=...`). Read the screenshot before saying done.

Layout-coupled classes must not be reused in a different layout. `.daemon-action-form` sizes
its inputs with `flex: 1 1 160px`, which is a *width* in a row and a *160px+ height* in a
column; the Projects cards once shipped with giant inputs for exactly this reason. For a new
layout, write that layout's own classes (`.proj-form`, `.proj-field`: explicit `height`,
`width: 100%`, `box-sizing`, border, radius, font) instead of overriding a row form's CSS, and
reset `flex` on every child if you must reuse one. Every input, select, textarea and button
has an explicit height and the dashboard's `--md-*` tokens.

Forms follow one rule: one form, one Save. Do not give a card two Save buttons or two controls
for the same setting (a switch and a checkbox for `use_worktree`); put the immediate-effect
toggle where it is used and keep the rest in a single labelled form.

## Adding an icon

Icons are an inline SVG sprite (`crates/server/assets/icons/sprite.svg`, Lucide, ISC
licence) rendered by `loopx_server::ui::icons::icon(name)`. Ids keep the old Material
glyph names, so `icon("settings")` is `<use href='#i-settings'/>`. To add one, append a
`<symbol id="i-NAME" viewBox="0 0 24 24">` to the sprite, add `NAME` to
`icons::NAMES`, and update the golden snapshots (`LOOPX_GOLDEN_BLESS=1 cargo test -p
loopx-server --test golden_ui -- --test-threads=1`). An unknown name renders the
fallback circle, and the golden test fails on any dangling `#i-…` reference.

## A loading spinner's motion is functional, not decorative

Purely decorative animations (`.pulse-dot`, the topbar progress sliver) are gated
behind `@media (prefers-reduced-motion: no-preference)`, and should stay that way. A
*loading* spinner is different: its motion is the only signal a page is still working,
so `.md-spinner`'s animation is deliberately **not** gated — under
`prefers-reduced-motion`, it would otherwise look permanently frozen rather than just
calmer. Don't move it back inside that media block.

## Flexbox: watch for the shrink-and-clip trap

A flex child with `flex-shrink: 0` forces *all* the shrinkage onto its sibling(s). If
that sibling also has `overflow: hidden`, it can be crushed to near-zero width and its
content effectively disappears — even though every `display`/visibility property on it
is technically correct. This bit the collapsed sidebar once (the brand icon vs. the
toggle button competing for a 64px rail); if a collapsed/narrow layout ever "loses" an
element that has `display` set correctly, check the flex-shrink math on its container
before touching `display` again.

## Panes: a list beside the open item

Every page but the Office uses `ui/panes.rs`: a 300px list (220px when it is only links), the open item, and optionally 280px
of details. The page meets the window edge: no outer gap, no centred column, hairlines between
panes, and each pane scrolls on its own. Inside a pane, content is headed sections with
hairlines, not cards.

What fits is the room between the sidebar and the chat panel, never the window: three panes
from 1100px, details slid in from 700px, one pane below that. The panes script measures it and
sets `data-fit` on `#panes`. Do not use a CSS container there: older WebKit places the fixed
sheets of a page inside it. The sidebar has the main views only.

- Home, Projects, Bots, Automations, Insights and Settings: `render_shell` adds the view's list (`nav::pane_list`) by
  itself. A page only writes its own content.
- A page with a list of its own (Runs) passes `ShellOpts::pane`, with rows from
  `panes::row` and a link back to its view (`up`). A page that covers the window sets `full`.
- A form is rows: label left, control and hint right ("Form rows" in `_STYLE`). Use
  `.stack-form`, `.proj-field` or `.connector-field` markup and the rows come by themselves;
  they stack in a narrow pane and in a sheet.
- A settings page that lists things (accounts, automations, skills) uses `ui/rows.rs`: a group with a
  count, one row each with its name, one line about it, its status as a dot and words, at most one
  main button, and the rest in a "…" menu or behind Edit.
- Tasks builds `panes::html` itself, for its details pane. A page that swaps its open item
  calls `loopxPanes.details()` afterwards and keeps the scroll position of each
  `[data-pane-scroll]`.
- A script that scrolls a page looks for `closest('[data-pane-scroll]')`, not `.main-scroll`.

## Theme: one map

The theme's colors reach a page through one rule, "The page in the theme's colors" in
`_STYLE`: it maps the plain `--md-*` tokens to the theme for the whole page and the topbar. Use the
plain tokens and a pane, button or selection follows the theme, light and dark. Never write a
rule per theme for a component. White text on a theme fill needs `--seg-thumb`; text on
`--md-primary` is `--md-on-primary`, which is dark in dark mode.

## Page sections: flat, with a hairline

`.card` is a section of a page: a hairline above, its heading and its content, no box. Stack
them without a gap or margin; the padding is the space. Only separate objects in a grid keep a
box (`.activity-loops > .card`). The first card on a page has no hairline; cards side by side
all need it, so add a new multi-column container to the rule under `.card:first-child`. A page, its text, lists, forms and long fields
fill the pane: never cap their width. Only a chat conversation and a centred empty state keep
a narrower column.
