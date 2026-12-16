# ADR 0022: Deepen Floating `TabToast`, `StandardPluginView` Media/Hints/Screenshots, `XCore`, and Policy Seams

- **Status:** Accepted
- **Date:** 2026-12-15
- **Related ADRs:** [0004](0004-virtual-stream-and-universal-card.md), [0008](0008-origin-scoped-cookie-store-and-cloudflare-clearance.md), [0015](0015-promote-shared-stream-screenshot-cookie-and-runtime-seams.md), [0020](0020-deepen-http-toast-toolbar-hydration-and-card-seams.md), [0021](0021-deepen-plugin-authoring-seams.md)

## Context

Post-ADR-0021 hot-spot analysis across the 60 most recent commits surfaced six remaining architectural seams where duplication and cross-seam leakage slowed changes across plugins and frontends:

1. **`TabToast` layout shift & legacy toolbar status mirroring:** `scry-iced` pushed `TabToast` into `content_col` and `scry-egui` rendered it as `egui::Panel::bottom`, shifting the viewport whenever a `"Copied URL"` or media toast appeared. Simultaneously, `ViewRouter::notify_plugin_screenshot_status` still reverse-mirrored screenshot and `SavedMedia` notices into per-plugin top toolbars (`Chan`, `Reddit`, `Forum`, `HN`).
2. **`RedditPlugin` and `RssPlugin` remained off `StandardPluginView`:** Both plugins maintained ~4,852 LOC of duplicated Iced/Egui views solely because `StreamCardSpec<M>` lacked declarative `CardMediaGrid`, embedded quoted cards, dimmed read styling, and footer-pill `HintLabel` IDs.
3. **`HintMode` target collection & offscreen screenshot jobs were duplicated across 4 standard plugins:** Each plugin manually computed visible ranges and synthesized string IDs (`"{prefix}:span:{k}:{i}"`) that had to stay in implicit lockstep with `StandardPluginView`, and each wrapped its own `*ScreenshotJob` behind `Box<dyn Any>` downcasts.
4. **`XCore` (`8,906 LOC`) and `XIcedView` / `XEguiView` (`6,667 LOC`):** `XCore` packed tab sessions, media/lightbox orchestration, and a 4,488-LOC `PluginCore` impl into one file, while both frontends duplicated ~630 LOC of hand-built route toolbars instead of using `ToolbarSpec`.
5. **Cross-cutting `PluginCore` policy switchboards:** `AuthRecoveryBanner` dispatch, `PrivateTab`-scoped `AuthRecoveryResolved` handling, `ArchiveSettings`, and `CardLayoutSettings` persistence flags were repeated per plugin.
6. **`UnifiedFeed` card & screenshot projection:** `UnifiedFeed` lacked a direct `StreamCardSpec` / `StandardScreenshotJob` projection in `scry-runtime` to share `StandardPluginView`'s card and offscreen screenshot seam.

## Decision

Deepen all six seams in one coordinated wave:

1. **Floating Zero-Shift `TabToast` & Single Notification Seam:** Render `TabToast` exclusively as a bottom-center floating overlay pill (`stack!` in `scry-iced`, `egui::Area` at `CENTER_BOTTOM` in `scry-egui`) with zero layout shift. Add `TabToastIntent` to `PluginOutcome`, remove `PluginCore::on_screenshot_status_changed` / `notify_plugin_screenshot_status` reverse-mirroring, and delete top-toolbar `screenshot_status` pills across `Chan`, `Reddit`, `Forum`, and `HN`.
2. **Extend `StreamPageSpec` + `StandardPluginView` & Migrate `RedditPlugin` and `RssPlugin`:** Add `StreamMediaGridSpec<M>`, `StreamQuotedCardSpec<M>`, `dimmed`, and `StreamFooterPillSpec::hint_id` to `StreamCardSpec<M>` (with a `240px` `min_inner_width` floor for `Tight` captures), render them once in `StandardIcedView` / `StandardEguiView`, and replace `Reddit`'s and `RSS`'s dual views with `project_reddit_page_spec` and `project_rss_page_spec` (~2,506 net LOC deleted).
3. **Derive `HintMode` & `StandardScreenshotJob` from `StreamPageSpec`:** Add `stream_card_hint_id`, `stream_span_hint_id`, `stream_embed_hint_id`, `StreamPageSpec::collect_visible_hints` (walking catalog tiles, `Load More`, card click targets, root/nested body spans, embeds, and hinted footer pills), `StreamCardSpec::into_unit`, `StandardScreenshotJob`, and `standard_screenshot_renderer()` in both frontends; migrate `Forum`, `HN`, `Reddit`, and `RSS`.
4. **Decompose `XCore` & Unify X Toolbars via `XPageSpec` / `ToolbarSpec`:** Split `crates/scry-plugin-x/src/core/mod.rs` into `session.rs`, `media.rs`, `page_spec.rs`, and `plugin_impl.rs`, and project all X route toolbars once through `project_x_page_spec` + `build_x_toolbar_spec` (~630 LOC of duplicated Iced/Egui toolbars removed) while keeping X's composer, polls, quoted-post card, and trend picker plugin-owned.
5. **Extract Shared `PluginCore` Policy Coordinators (`scry-runtime::plugin_policies`):** Centralize `classify_auth_recovery_action`, `apply_auth_recovery_resolved` (enforcing `PrivateTab` isolation in one audited seam), `apply_plugin_card_layout_policy`, and `apply_plugin_archive_policy`.
6. **Add `UnifiedFeed` `StreamCardSpec` / `StandardScreenshotJob` Projection (`scry-runtime::unified_feed_spec`):** Expose `project_unified_feed_stream_card` and `project_unified_feed_screenshot_job` so `UnifiedFeed` shares the same toolkit-free card and screenshot seam as standard plugins.

## Consequences

- **Positive:** All four standard site plugins (`Forum`, `HN`, `Reddit`, `RSS`) now share one end-to-end `OriginHttpSession` → `FlatReplyTree` → `StreamNavigationController` → `StreamPageSpec` → `StandardPluginView` seam for rendering, `CardMediaGrid`, `HintMode`, and offscreen screenshots.
- **Positive:** Transient notifications (`TabToast`) never shift the UI or duplicate into top toolbars.
- **Positive:** `XCore` is decomposed into focused submodules and uses `ToolbarSpec` identically across both frontends without sacrificing X-specific widgets.
