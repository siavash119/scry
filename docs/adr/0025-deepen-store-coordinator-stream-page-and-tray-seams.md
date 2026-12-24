# ADR 0025: Deepen StoreCoordinator, StreamPageSpec, QuoteHoverPreview, and SystemTray Seams

- **Status:** Accepted
- **Date:** 2026-12-23
- **Related:** [ADR 0021](0021-deepen-plugin-authoring-seams.md), [ADR 0022](0022-deepen-tab-toast-standard-views-x-and-policy-seams.md), [ADR 0023](0023-extract-scry-plugin-sdk.md), [ADR 0024](0024-cross-platform-system-tray-zero-gtk.md)

---

## Context

After extracting `scry-plugin-sdk` ([ADR 0023](0023-extract-scry-plugin-sdk.md)) and introducing `StandardPluginView` (`StreamPageSpec<M>` / `ToolbarSpec<M>`) for newer plugins (`Reddit`, `RSS`, `HN`, `Forum`), an architecture audit surfaced six high-leverage duplication and boundary-drift hotspots across the 15-crate workspace:

1. **SQLite Store Coordination (`x`, `reddit`, `rss`, `hn`, `forum`):** Five plugins duplicated identical `Mutex<Option<Store>>`, `store_dir`, `RollingCachePolicy`, `archive_state` / `archive_delete_confirm`, and lazy-open/relocation/purge/archive-stats boilerplate.
2. **UnifiedFeed Card Duplication (`scry-iced` & `scry-egui`):** Both frontends carried ~800+ LOC of bespoke `UnifiedFeed` card + screenshot rendering logic duplicating `StandardPluginView`'s `UniversalCard` / `CardMediaGrid` / `CollapsedCardStub` plumbing.
3. **XPlugin Bespoke Chrome (`scry-plugin-x`):** X's container toolbars, trends cards, offscreen screenshots, and `QuoteHoverPreview` construction duplicated `StreamPageSpec` / `StandardScreenshotJob` across `iced_view/` and `egui_view/`, while its live rich-text `XPost` cards and `XComposerPanel` genuinely need bespoke interactive features.
4. **QuoteHoverPreview Derivation (`hn`, `forum`, `reddit`, `x`):** Plugins manually built `HashMap<String, QuoteHoverPreviewCard>` in parallel with their `StreamPageSpec`, risking drift between rendered `RichTextSpan::hover_preview_key`s and the hover map.
5. **SystemTray & Wayland Visibility State (`scry-iced` & `scry-egui`):** Both shells maintained parallel shadow booleans (`tray_session_override`, `tray_spawn_failed`, `tray_active`, `is_wayland`, `quitting`, `tray_hidden_os_window_rids`) and duplicated `--start-minimized`, close/minimize interception, and Wayland `CloseAndRecreate` vs `HideInPlace` vs `Unsupported` logic, while `crates/scry-iced/src/shell/mod.rs` had grown to 4,345 LOC.
6. **ChanPlugin Route Toolbars & Catalog View (`scry-plugin-chan`):** While Chan's Thread/Board/Gallery/QuickReply views have deep imageboard-specific layout and test contracts, its Route Toolbars (`Board`, `Catalog`, `Thread`, `Container`) and `Catalog` 2D grid (`gui/components/catalog_view.rs` + `egui_view/catalog_view.rs`, ~1,854 LOC) duplicated `ToolbarSpec<M>` and `StreamPageBody::Catalog` across both frontends.

---

## Decision

We execute a 6-commit deepening wave that widens core seams only where genuinely shared across plugins and frontends, while preserving bespoke views where domain complexity justifies them:

1. **`StoreCoordinator<S>` in `scry-plugin-sdk`:** Centralize lazy SQLite store opening, data-dir relocation, rolling-cache retention, archive stats, and `ArchiveMutationState` across `x`, `reddit`, `rss`, `hn`, and `forum`.
2. **Automatic `QuoteHoverPreview` derivation in `scry-core`:** Add `StreamCardSpec::to_quote_hover_preview_card()` and `StreamPageBody::derive_hover_previews(...)` (walking `body_spans`, `quoted_card`, `pills_row`, and `footer_pills`), migrating `hn`, `forum`, `reddit`, and `x`.
3. **Deepen `StreamCardSpec<M>` & migrate `UnifiedFeed`:** Extend `StreamCardSpec<M>` with `border_tone`, `right_header_pills`, `sub_headers`, `on_toggle_select`, `on_collapse_stub`, `filtered_stub_reason`, `StreamMediaLayout::{PostBodyGrid, SideBySideThumbs}`, `StreamPollSpec`, `StreamInlineBannerSpec`, `pills_row`, `padding_override`, and `nested_path`. Project `UnifiedFeed` cards and screenshots through `scry-runtime/src/unified_feed_spec.rs` onto `StandardPluginView`'s standalone card renderer in both `scry-iced` and `scry-egui`.
4. **Promote `XPlugin` container toolbars, trends, screenshots, and hover previews:** Project X's container toolbars (`ToolbarSpec`), trends cards (`StreamCardSpec`), offscreen screenshots (`StandardScreenshotJob`), and hover previews via `scry-plugin-x/src/core/page_spec.rs`, keeping `XComposerPanel` and live interactive `XPost` cards bespoke.
5. **Centralize `SystemTray` / Wayland visibility in `ShellCore` & split `scry-iced/src/shell/`:** Move `TrayHideStrategy::{HideInPlace, CloseAndRecreate, Unsupported}`, `TrayVisibilityState`, idempotent hide/restore, `--start-minimized`, close/minimize interception, spawn-failure latching & rollback, canonical `SystemTraySnapshot`, and `ShellAction::SystemTrayEvent` into `crates/scry-runtime/src/shell_core/tray.rs`. Remove all shadow tray/quitting state from both `scry-iced` and `scry-egui`, and split `crates/scry-iced/src/shell/mod.rs` (4,345 → 2,700 LOC) into cohesive `effects.rs`, `tray.rs`, and `input.rs` submodules mirroring `crates/scry-egui/src/shell/`.
6. **Promote `ChanPlugin` Phase 1 (Route Toolbars + Catalog View):** Add `ToolbarItem::Title` and imageboard `CatalogTileSpec` parity fields (`placeholder_thumbnail`, `is_closed`, `title_accent`, shared `title + teaser` line budget, canonical `egui_catalog_tile_id` / `toolbar_filter_input_id`, and `was_middle_press_consumed` auto-scroll guard). Project Chan's `Board`, `Catalog`, `Thread`, and `Container` toolbars and `Catalog` page in `crates/scry-plugin-chan/src/core/page_spec.rs`, deleting both bespoke `catalog_view.rs` files (~2,500+ LOC collapsed) while keeping `Thread`, `Board`, `Gallery`, and `QuickReply` bespoke.

---

## Consequences

- **Positive:**
  - Deletes ~4,500+ LOC of duplicated frontend chrome, catalog grid, screenshot, store, and tray boilerplate across `scry-iced`, `scry-egui`, and all 6 web/imageboard plugins.
  - Eliminates cross-toolkit drift: bug fixes in `StandardPluginView` / `CatalogGrid` (e.g., `max_rows` title wrapping, `was_middle_press_consumed` auto-scroll guard, Wayland spawn-failure rollback) automatically benefit every plugin and both frontends.
  - Deterministic unit tests in `scry-core`, `scry-plugin-sdk`, and `scry-runtime` now cover `StoreCoordinator`, `QuoteHoverPreview` derivation, `UnifiedFeed`/`X`/`Chan` page specs, and the `SystemTray` / Wayland state machine without requiring a live GUI event loop.
- **Trade-offs / Boundaries Kept:**
  - `ChanPlugin`'s `Thread`, `Board`, `Gallery`, and `QuickReply` views and `XPlugin`'s `XComposerPanel` and live `XPost` cards remain bespoke rather than over-generalizing `StreamPageSpec` with one-off imageboard/composer mechanics.
  - Every `StreamCardSpec` / `CatalogTileSpec` / `ToolbarItem` extension is implemented symmetrically in both `scry-iced` and `scry-egui`.
