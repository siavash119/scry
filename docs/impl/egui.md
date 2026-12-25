# `eframe` / `egui` (`0.38`) Frontend Conventions (`crates/scry-egui`)

For portable UI layout, card geometry, theme tokens, and `VirtualStream` contracts, see [`docs/spec/03-virtual-stream-and-ui.md`](../spec/03-virtual-stream-and-ui.md) and [`docs/spec/07-settings-and-persistence.md`](../spec/07-settings-and-persistence.md).

---

## 1. Panels, Viewports & Headless Tests

- **`eframe::App::ui` & Panel Ordering:** Always place `egui::Panel::left`, `egui::Panel::top`, and `egui::Panel::bottom` **before** `egui::CentralPanel`.
- **Multi-Window & Auxiliary Windows:** Host secondary browser windows, `SettingsWindow`, and detached `DockablePanel`s via `ctx.show_viewport_immediate`.
- **Headless `ctx.run_ui` Tests:** Call `full_output.textures_delta.clear()` in headless test loops to avoid leaking synthetic texture deltas.
- **Wayland Close/Hide-to-Tray Limitation:** Because Wayland lacks unmap-without-close (`set_visible(false)` is a no-op) and `eframe` exits when its root viewport closes, `scry-egui` sets `TrayHideStrategy::Unsupported` whenever `scry_runtime::is_wayland_display()` is true so compositor kill bindings (`Super+Shift+q`) exit cleanly instead of trapping the window open (use `scry-iced` or `WINIT_UNIX_BACKEND=x11` for close/hide-to-tray on Wayland).
- **Wayland Occluded Auxiliary Window Close Limitation:** On Linux Wayland (`eframe 0.38.1`), closing a detached auxiliary window while the main window is occluded clears its contents and waits to destroy the OS window until the main window is refocused (upstream `emilk/egui#9296` / `#9297`; unaffected on X11/Windows/macOS and `scry-iced`).
- **UI Scale Parity:** Keep `ui_scale` synchronized with `ctx.set_pixels_per_point(...)` so `epaint` `Galley` hit-testing never drifts from rendered text.
- **Responsive Toolbars & Sidebar Badges (`scry_egui::toolbar`, `scry_egui::sidebar`):** Render view and unified-feed toolbars through `ui_responsive_toolbar` / `ui_responsive_toolbar_titled` / `ui_responsive_toolbar_titled_with_refresh` and the shared `ui_toolbar_pill`, `ui_toolbar_button`, `ui_toolbar_toggle_button`, `ui_toolbar_toggle_button_sized` (for Zero-Shift Control Sizing such as Reddit's `92px` `"≡ Flat"`/`"↳ Threaded"` toggle), `ui_primary_button`, `ui_toolbar_disabled_button` / `ui_toolbar_disabled_button_sized`, `ui_toolbar_refresh_button`, and `ui_toolbar_filter_input` helpers. All bordered toolbar, sidebar header, search bar, lightbox, and settings control buttons share canonical `TOOLBAR_BUTTON_PAD` (`8×4 px`), `toolbar_button_min_height(font_size)` (`(font_size + 12.0).max(24.0)`), and `expansion = 0.0` so text-only, icon-only, and icon+label siblings align cleanly. All shared toolbar controls (including `ui_archive_toolbar_controls`) call `record_toolbar_item_width` internally so right-aligned controls compute exact single-row slack without double-counting. Inside `scry-egui`, resolve `SidebarBadgeKind` colors via crate-internal `sidebar::sidebar_badge_style`.
- **Vector Iconography (`scry_egui::icons`):** Render UI icons from `scry_core::IconId` rasterized once per `(IconId, px)` via `egui_extras/svg` and cached as white GPU textures tinted by `AppPalette` (`IconButtonStyle`, `egui_icon`, `egui_icon_label`, `egui_ghost_icon_button`, `egui_toolbar_icon_button`, `egui_toolbar_icon_label_button`, `egui_toolbar_icon_toggle_button`) rather than raw Unicode emojis.

---

## 2. Immediate-Mode Virtualization & Rich Text

- **Vertical Streams (`VirtualStream`):** Wrap `egui_virtual_list::VirtualList` (configured with `.hide_on_resize(None)`) inside `EguiVirtualStreamState` + `MiddleClickAutoScroll`. Never render multi-item feeds via plain `ScrollArea::vertical()` loops.
- **Multi-Column Grids (`VirtualGrid`):** Mount catalogs and galleries through `show_virtual_uniform_grid_rows` backed by `scry_core::UniformGridLayout`.
- **Zero-Allocation Rich Text (`RichTextCache`) & `QuoteHoverPreview`:** Cache compiled `LayoutJob`s in `RichTextCache` keyed by `(TabId, item_key, revision, wrap_width)` and perform link hit-testing via `Galley` `CharIndex` rather than re-tokenizing per frame. Floating `QuoteHoverPreview` overlays render via `scry_egui::show_quote_hover_preview` (`Order::Tooltip`, `.interactable(false)` pass-through `egui::Area`) driven by `show_selectable_rich_text_with_hover` and pill `.hovered()` responses, suppressed automatically by `should_dismiss_quote_hover_this_frame`; visible target post cards synchronize their active key via `sync_quote_hover_target_key` (with typed per-tab slot-ID helpers) and paint a zero-layout-shift 2 px rounded highlight border via `paint_quote_hover_target_border`.
- **Shared Temp-Slot IDs:** Whenever `ctx.data` temp slots (`insert_temp`/`get_temp`/`remove_temp`) span multiple functions or files, define a single typed helper (`fn ..._slot_id(tab_id: TabId) -> egui::Id`) rather than repeating raw `Id::unique((...))` tuples (preventing silent `Option<TabId>` vs `TabId` hash mismatches).
- **Auto-Sized Floating `Area` Popups:** Clip tall content inside transient auto-sized `Area` popups by laying out `Galley`s directly against remaining bounds and painting with `painter().with_clip_rect(...)` — never wrap them in `ScrollArea`, whose cached `content_size` truncates taller cards on reactive repaints.

---

## 3. Media Loading, Mipmaps & Privacy

- **Zero-HTTP Loader Rule:** `egui_extras` **MUST NEVER** enable the `http` or `all_loaders` Cargo features (enforced by `tests/workspace_hygiene_and_arch_guards.rs`).
- **Custom `PrivateMediaBytesLoader`:** Map `MediaKey::Disk` to `file://` URIs and `MediaKey::Ephemeral` to `private://` URIs served from `MediaStore` in-memory `SharedPrivateBytes`.
- **Anti-Aliased Downscaling (`ImageScalingMode::TiledCpu`) & Mipmaps:** Because `egui-wgpu` `0.38.1` hardcodes `mip_level_count: 1` (ignoring `mipmap_mode`), `CardMedia`, `CardMediaGrid`, and `show_media_lightbox_with_scaling` honor `ImageScalingMode::TiledCpu` by rendering static expanded images and oversized (>2×) static thumbnails through `MediaStore::peek_or_enqueue_tiled_rgba_with_epoch` (`FilterType::Lanczos3`, bounded per-context `EguiTiledCpuTextureCache` purged on `forget_private_media_keys`). Pass `trilinear_mipmap_texture_options()` for `DirectGpu`, fallback, thumbnail, and streamed GIF (`render_streamed_gif_media`) textures so `egui-glow` OpenGL mipmaps apply wherever supported.
- **Private Texture Purge:** Call `forget_private_media_keys(ctx, &purged_keys)` (which clears `file://`/`private://` images, streamed GIFs, and `TiledCpu` tile textures) on `PrivateTab` close and `AllPrivateClosed`.

---

## 4. Font Scaling Routing

| Setting / Helper | Governs | Invariants |
|---|---|---|
| `ui_font_size` (`UiChromeFontSizes` via `scry_egui::ui_chrome_font_sizes(ui)`) | Toolbars, archive explorer headers, sidebar, settings chrome, modals (`QuickSwitcher`, `OpenTabsSearch`, `KeybindHelp`, `MediaLightbox`), overlays (`SearchBar`, `HintMode`, toast, count-prefix HUD), composers | Always access named fields (`body`, `control`, `small`, `title`) on `UiChromeFontSizes` and scale fixed modal row/input/button heights up to `24pt`. |
| `post_font_size` (`scry_core::post_font_scale`, `scry_core::scaled_font_pt`) | `UniversalCard`, `StandardEguiView`, `Catalog`, `Gallery`, Chan board/thread posts & reply pills, Notes scratchpad | Use `scry_core::scaled_font_pt(base, font_scale)` instead of ad-hoc `.clamp(...)` formulas. |

---

## 5. Headless `wgpu` Offscreen Screenshots (`render_egui_offscreen_with_options`)

- Available when `scry-egui` is built with the default `wgpu` feature (returns a clean capability diagnostic when built with `glow`-only or when no `wgpu` adapter is present).
- Constructs its offscreen `MediaStore` via `MediaStore::with_shared_private_bytes(...).without_progressive_async()` so local and private images decode synchronously into `ephemeral_capture_scope` without rendering `"Loading..."` placeholders or mutating live caches.
- Serialized globally via `HEADLESS_WGPU_LOCK` to prevent Mesa EGL multi-thread race conditions on Linux.
- Vertically tiles tall captures across the GPU's `max_texture_dimension_2d` limit and stitches them into a single PNG.
