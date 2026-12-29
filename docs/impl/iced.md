# `iced` (`0.15-dev` `master`) Frontend Conventions (`crates/scry-iced`)

For portable UI layout, card geometry, theme tokens, and `VirtualStream` contracts, see [`docs/spec/03-virtual-stream-and-ui.md`](../spec/03-virtual-stream-and-ui.md) and [`docs/spec/07-settings-and-persistence.md`](../spec/07-settings-and-persistence.md).

---

## 1. Widget & Type-Erasure Conventions

- **Use `.boxed()`, NOT `.into()`:** Import `use iced::Widget;` and call `.boxed()` to convert widgets into `Element<'a, Message>`.
- **`text_input` Value Ownership:** Pass an owned `String` (`val.clone()`) when constructing `text_input` inside borrowed iterator/loop scopes.
- **`text_editor` Action Routing:** Route all `iced::widget::text_editor::Action` dispatches through `scry_iced::perform_text_editor_action(content, action)` rather than calling `content.perform(action)` directly so `cosmic_text` cursor affinity is normalized at EOL and word-wrap space boundaries before vertical motions (`Up`/`Down`/`PageUp`/`PageDown`).
- **Pure `view()`:** Never spawn network tasks or mutate persistent state inside `PluginView::view()`.
- **`Overlay::draw` Layering:** Every `impl ... iced::advanced::Overlay` MUST wrap its `draw` body in `renderer.with_layer(Rectangle::with_size(self.window), |renderer| ...)` (enforced by `iced_overlays_wrap_draw_in_with_layer` in `tests/workspace_hygiene_and_arch_guards.rs`); without `with_layer`, primitives paint on layer 0 behind `Scrollable`/clipped post containers and clip drop shadows.
- **Palette Resolution:** Resolve all colors exclusively from `AppPalette` via `SettingsController::{global_palette, content_palette, sidebar_palette}`.

---

## 2. Stream, Grid & Layout Caches

- **Vertical Streams (`VirtualStream`):** Mount every multi-item vertical stream through `KeyedVirtualColumn` + `mount_virtual_stream_slice` (never unvirtualized `scrollable(column(...))`). First-party `PluginView`s (`ChanIcedView`, `XIcedView`, `RedditIcedView`, `RssIcedView`) read directly from their `PluginCore`'s authoritative `tab.stream: VirtualStream<SubKey>` with a per-tab `RwLockTabViewCache<Arc<RwLock<MeasuredLayoutCache>>>` and dispatch `ScrollIntent`s via `execute_scroll_intents_with_scroll_prefs`; `VirtualStreamController` is reserved for shell-owned surfaces (`UnifiedFeed`, `ArchiveExplorer`) and standalone examples that do not own a separate `PluginCore` tab stream.
- **Multi-Column Grids (`VirtualGrid`):** Mount catalogs and galleries through `scry_iced::view_virtual_grid` backed by `scry_core::UniformGridLayout` (never `row(...).wrap()`), passing `autoscroll_scope_key: tab_id` so middle-click auto-scroll cancels cleanly on tab switch.
- **Virtualized Chrome Lists & Board Index:** `iced` Sidebar (`>64` rows, disabled during drag/rename/context-menu), `QuickSwitcher` (`>24` rows), `OpenTabsSearch` (`>24` rows), and `Chan` Board Index / Multi-Board (`>4` threads) all slice via `scry_core::compute_virtual_stream_plan_with_params` (keeping the active/selected row mounted for keyboard scroll-into-view). `MediaLightbox`'s uniform-height thumbnail filmstrip (`>32` slides) slices in O(1) via `scry_iced::media_lightbox::filmstrip_visible_range` with top/bottom `Space` spacers preserving exact total scroll height.
- **Tab-Switch Scroll Restoration & `Tree::diff` State Isolation:** Because `iced`'s `Tree::diff` matches widgets by `Widget::tag()` and child index (ignoring `widget::Id`), switching between two tabs of the same view reuses `scrollable::State`, `KeyedVirtualColumnState`, and `ScrollableAutoScrollGuardState`:
  - `RuntimeRouter` and shell surfaces (`UnifiedFeed`, `ArchiveExplorer`, `FolderOverview`) MUST emit `ScrollOp::ScrollToY(y)` for **all** finite `y >= 0.0` (including `0.0`) on tab activation/restoration so the previous tab's scroll offset never bleeds into a top-of-stream tab.
  - `ScrollOp::ScrollToY` MUST always snap instantaneously with `scroll_animation(false)` (never smooth-animate from a stale tab's offset).
  - Key per-tab scrollers with `tab_id` (preventing cross-window scroll interference in `iced::daemon` multi-window mode) and wrap scrollables with `autoscroll_scrollable_keyed(tab_id, ...)` so active middle-click auto-scroll clears on keyboard tab switches.
  - `KeyedVirtualColumnState` tracks `Arc::as_ptr(&measured_cache)` and purges `cached_trees` / `laid_out_item_gens` whenever the active tab's cache changes so `PrivateTab` widget subtrees never linger across tab switches.
- **`MeasuredLayoutCache` Locking Discipline:** Never hold a `MeasuredLayoutCache` `RwLock` guard across child widget construction, `view()`, or `layout()`. Snapshot needed dimensions inside a short scoped read lock and drop the guard first.
- **Rich Text, Click Yielding & `QuoteHoverPreview`:** Use `scry_iced::rich_text::build_iced_rich_text_spans` + `wrap_snapped_rich_text` (which strips upstream `iced`'s unsnapped fractional-Y underline quads and renders physical-pixel-snapped underlines via `snap_underline_quad` + `Quad { snap: true }` for consistent thickness across font scales and scroll offsets) + `link_yielding_click_area` (and `UniversalCard`'s built-in `on_press` handler) so `ButtonPressed(Left)` remains uncaptured for native drag-to-select across selectable `rich_text` children while inner `@mention`/`#hashtag`/URL links yield cleanly ahead of outer card click handlers. Floating `QuoteHoverPreview` overlays use `QuoteHoverChannel` + `QuoteHoverPreviewOverlay` (`Widget::overlay` with a strictly non-interactive pass-through `Overlay`), fed by `render_rich_text_spans_with_hover`, `build_selectable_body_with_hover` (`BodyLineHighlighter::hover_preview_ranges`), and `quote_hover_trigger` on backlink pills, resolving cached thumbnails strictly via `MediaCache::peek_cached_handle`. Target post cards wrap their live non-screenshot elements in `quote_hover_target` (mounted unconditionally with the persistent `QuoteHoverChannel` so `Tree::diff` tags stay stable) to draw a zero-layout-shift 2 px rounded border whenever the hovered target card is visible; `QuoteHoverPreviewOverlay::diff` clears `channel.set_active_key(None)` on tab switch or when disabled.
- **Toolbar & Sidebar Badge Helpers:** Use `Toolbar::new(palette).ui_font_size(ui_font_size)` and `view_toolbar_spec_scaled(spec, palette, ui_font_size)` (backed by `scaled_toolbar_pt` / `scaled_toolbar_width` using `scry_core::ui_font_scale`) with canonical `[4, 8]` bordered button padding across toolbar, sidebar header, lightbox, search bar, and settings buttons so all view/plugin toolbars, archive explorer headers, container mode bars, and Zero-Shift fixed-width controls (`TOOLBAR_REFRESH_BUTTON_MIN_WIDTH = 104.0`, `ARCHIVE_BUTTON_WIDTH = 92.0`, `ARCHIVE_FULL_BUTTON_WIDTH = 112.0`) scale with **UI Chrome Font Size** (`ui_font_size`) without truncating labels or shifting siblings; use `sidebar_tab_row_y_bounds_scaled` / `Sidebar::hit_test_drop_target_scaled` so sidebar drag hit-testing tracks `ui_font_size`-scaled header heights, and resolve `SidebarBadgeKind` colors via crate-internal `sidebar::sidebar_badge_style`.
- **Vector Iconography (`scry_iced::icons`):** Render UI icons from `scry_core::IconId` via lazily cached `OnceLock<svg::Handle>` helpers (`icon`, `icon_label`, `ghost_icon_button`, `toolbar_icon_button`, `toolbar_icon_label_button`, `toolbar_icon_toggle_button`) tinted with `AppPalette` tokens rather than raw Unicode emojis.
- **Image Scaling & Anti-Aliasing (`ImageScalingMode`):** Because `iced_wgpu` allocates image textures with `mip_level_count: 1`, `ImageScalingMode::TiledCpu` (default) resamples expanded static images, `MediaLightbox` images, and oversized (>2×) static thumbnails off-thread via `MediaStore` (`FilterType::Lanczos3`) to physical viewport pixels and composites tiles in `AspectFittedImage::draw` with `FilterMethod::Linear` (preventing stair-stepping at fractional HiDPI / `ui_scale` or scroll offsets). Always propagate `image_scaling_mode` and effective `scale_factor` (`os_scale * ui_scale`) to `CardMedia`, `CardMediaGrid`, and `view_media_lightbox_with_modifiers`.

---

## 3. Font Scaling & Underline Routing

| Setting / Helper | Governs | Invariants |
|---|---|---|
| `ui_font_size` (`UiChromeContext`, `scaled_toolbar_pt`, `view_toolbar_spec_scaled`) | Toolbars, archive explorer headers, sidebar, settings chrome, modals (`QuickSwitcher`, `OpenTabsSearch`, `KeybindHelp`, `MediaLightbox`), overlays (`SearchBar`, `HintMode`, toast, count-prefix HUD) | Scale fixed row/input/button heights and Zero-Shift widths with `ui_font_size` so labels never clip up to `24pt`. Enforced in production via `iced_production_toolbars_use_scaled_helpers_guard`. |
| `post_font_size` (`scry_core::post_font_scale`, `scry_core::scaled_font_pt`) | `UniversalCard`, `StandardView`, `Catalog`, `Gallery`, Chan board/thread posts & reply pills, Notes scratchpad | Use `scry_core::scaled_font_pt(base, font_scale)` instead of ad-hoc `.clamp(...)` formulas. |
| Underlined `rich_text` (`wrap_snapped_rich_text`, `SelectableText`) | All underlined links, quotes, mentions, and hashtags | Never call raw `iced::widget::rich_text(` with `.underline(true)` outside `scry-iced/src/rich_text.rs` (enforced by `iced_underlined_rich_text_uses_snapped_wrapper_guard`). |

---

## 4. Offscreen CPU Screenshots (`vello-cpu`)

- Executed off the UI thread inside `ScreenshotWorkerPool` via `<iced::Renderer as iced::advanced::renderer::Headless>::new(settings, Some("vello-cpu"))` over pre-hydrated RGBA handles (`MediaStore::without_progressive_async()`).
- Cards rendered with `for_screenshot: true` suppress transient keyboard focus borders (`is_selected = false`) and hover/delete chrome while preserving inline-expanded media, expanded nested replies, collapsed filter stubs, and `(You)` badges.
