# UI & View Specifications (Framework-Agnostic)

This document defines the complete visual layout, component hierarchy, theme tokens, view behaviors, and interactive workflows of `rschan`. It is written so the entire GUI can be implemented or ported to **any GUI framework** while preserving 100% functional and visual parity.

---

## 1. Theme & Color System (`AppPalette`, `ThemePreset`, `PluginThemeOverride`)

All UI components derive their colors dynamically from an active `AppPalette` struct containing **19 semantic color tokens**. Built-in `ThemePreset` palettes in `bough-core` include `Dark`, `Light`, `Yotsuba`, `YotsubaB`, `Tomorrow`, `Photon`, `CatppuccinMocha`, `LightsOut`, and `Custom`. Each plugin can also have an optional `PluginThemeOverride` (`theme_preset` + `custom_colors`) in `ShellSettings`: when a window's active tab belongs to a plugin with an override, `BrowserShell` re-themes that window's content area (and sidebar too unless `ShellSettings::keep_sidebar_global_theme` is enabled). No view may hardcode colors.

| Token Name | Dark Preset (`"dark"`) | Light Preset (`"light"`) | Semantic Usage |
| :--- | :--- | :--- | :--- |
| `bg_base` | `#101216` | `#f5f6fa` | Root window & main content canvas background |
| `bg_surface` | `#171922` | `#ffffff` | Sidebar, top toolbars, and modal surface background |
| `bg_card` | `#1f222e` | `#eef0f6` | Even-indexed post cards, catalog cards, standard toolbar buttons |
| `bg_card_alt` | `#1a1c27` | `#e4e7f0` | Odd-indexed post cards |
| `bg_card_hover` | `#272a39` | `#dce0eb` | Hovered buttons, cards, and interactive rows |
| `bg_input` | `#13141c` | `#e6e9f2` | Text inputs, pill badges, disabled buttons, even nested replies |
| `bg_input_alt` | `#171923` | `#dce0eb` | Odd-indexed nested replies |
| `border_color` | `#2b2f40` | `#c8cede` | Standard card, button, and toolbar dividers (1px) |
| `border_subtle` | `#212534` | `#d8ddeb` | Unfocused text inputs, disabled button borders, nested reply borders |
| `accent` | `#4c72d6` | `#2f56b8` | Active tab indicator, focused card border, active toggle buttons, quote links |
| `accent_hover` | `#5d83e7` | `#244496` | Hovered active toggle buttons and primary actions |
| `accent_green` | `#5ea832` | `#388218` | Greentext (`>quote`), author tripcodes, unread post badges (`+N`) |
| `accent_orange` | `#df7b28` | `#c96618` | Warning badges, sticky indicators |
| `danger` | `#cf4343` | `#c23232` | 404 dead badges, delete actions, regex error indicators |
| `danger_hover` | `#e05353` | `#a82525` | Hovered destructive buttons |
| `text_primary` | `#f0f2f5` | `#1a1c24` | Body text, titles, active button labels |
| `text_secondary` | `#9aa1b5` | `#555b6e` | Subtitles, pill labels, inactive toggle button text, metadata |
| `text_muted` | `#676d82` | `#80879c` | Timestamps, placeholders, disabled text, unfocused post numbers |
| `match_highlight` | `#eaa526` | `#f0b030` | Search match borders, `MATCH` badges, duplicate tab blink border |

---

## 2. Root Application Shell Layout (`bough_iced::BrowserShell` & `PluginView<C>`)

Each primary or secondary browser window (`1280x840` default, persisted dimensions in `ShellSettings`, dynamic title `"{display_name} - {active_tab_title}"`) is organized as a layered stack hosting `ViewPlugin<C, V>` `(PluginCore, PluginView)` pairs:

1. **Base Layer (Horizontal Row):**
   - **Left Sidebar (Conditional on `sidebar_visible`):** Fixed width `shell_settings.sidebar_width` (default `250px`, clamped `[140px, 700px]`, styled with global palette when `keep_sidebar_global_theme` is true or active tab's resolved palette otherwise).
   - **Resizable Divider (Conditional on `sidebar_visible`):** `5px` wide full-height interactive bar (`border_color` normally, `accent` while dragging). Dragging resizes the sidebar; double-clicking resets width to `250px`.
   - **Main Content Area (Fill Remaining Width & Height):** Renders the active tab (`Blank`, `bough://settings` `SettingsTab`, `bough://unclaimed` fallback card, dormant disabled-plugin placeholder card, 3-mode `Container` view, or active `PluginView::view` emitting `ViewEvent<C::Message, V::ViewMessage>` — with `unimplemented_route_placeholder` available for incremental frontend porting).
2. **Dockable Panel Layer (`bough_iced::dockable_panel`, Conditional):**
   - `BrowserShell` hosts reusable floating/detachable companion panels (`PluginCore::is_panel_active` + `PluginView::view_panel`) over the focused window via `FloatingPanelOverlay` (clamping dynamic-height growth above the bottom window edge, supporting `⠿` header drag, `◢` corner resize, `📌` tab pinning across tab switches, `—`/`▢` collapse, `⬆` `AlwaysOnTop`, and `↗`/`↙` Dock ↔ native detached OS window switching, with `DockablePanelPrefs` persisted in `shell.json`).
3. **`PluginView` Presentation Cache Lifecycle & Semantic `ScrollIntent` Execution:**
   - `PluginCore` stores pure toolkit-free `TabState` inside `PluginTabStore` and emits semantic `ScrollIntent`s (`SnapTop`, `SnapBottom`, `ScrollBy`, `ScrollToY`, `AlignItem { item_key, sub_path, slot, mode }`) and `FocusCycleIntent`s (`Tab`/`Shift+Tab`).
   - `PluginView` (e.g. `ChanIcedView`) owns `TabId`-keyed transient widget caches (`ChanViewCaches`: `ChanBodyPool`, `draft_comment_content`, `MeasuredLayoutCache`, `QuickReplyComposerCache`), pre-hydrating comment buffers and translating `ScrollIntent`s into two-phase `scroll_ops` `Task`s (`<= 1` `RedrawRequested` per frame), and evicts caches on `on_tab_closed`, `on_tab_reset`, `on_prune_closed`, and `on_all_private_closed`.

---

## 3. Unified Top Bar & Toolbar Component (`Toolbar`)

Every main view (`BoardView`, `CatalogView`, `ThreadView`, `ContainerMergedView`, `ArchiveView`) uses a standardized full-width top toolbar (`bg_surface`, `1px` `border_color`, `12px` padding, `8px` item spacing):

- **Left Items:** Navigation back buttons, View Title (`18px`, `text_primary`), Pill Badges (`12px`, `text_secondary`, `bg_input`, `1px` `border_color`, `4px` radius, `[4, 8]` padding), and view-switcher buttons.
- **Spacer:** Flexible horizontal fill (`Length::Fill`).
- **Right Items:** View mode / sort toggle buttons, Filter Input (`180px` fixed width, tab-scoped ID `filter_posts_input_id(Some(tab_id))`, focused with all text selected via `f` / `Ctrl+f`), Refresh button, and Auto-Update toggle.

### Standard Toolbar Button Styles
All toolbar buttons use `[4, 8]` padding, `12px` font size, `1px` border width, and `4px` border radius:
1. **Normal Button (`toolbar_button`):**
   - Idle: `bg_card` background, `border_color` border, `text_primary` text.
   - Hovered: `bg_card_hover` background, `accent` border, `text_primary` text.
2. **Toggle Button (`toolbar_toggle_button`):**
   - Active (`is_active == true`): `accent` background & border (`accent_hover` on hover), `text_primary` text.
   - Inactive (`is_active == false`): `bg_card` background, `border_color` border, `text_secondary` text (transitions to `bg_card_hover` background, `accent` border, `text_primary` text on hover).
3. **Disabled Button (`toolbar_disabled_button_style`):**
   - `bg_input` background, `border_subtle` border, `text_muted` text, non-interactive.
4. **Refresh Button (`toolbar_refresh_button`):**
   - Displays `"🔄 Refresh"` using Normal Button style when idle, or `"🔄 Refreshing..."` using Active Toggle style while a network fetch is in flight.

---

## 4. Tree Style Tab Sidebar (`bough_iced::Sidebar`)

### Header Controls
1. **Navigation & URL Bar (`28px` `NAV_BOX_HEIGHT`, window-scoped `sidebar_url_input_id`):** Compact horizontal bar `[◀][▶][URL input…][→]`:
   - `◀` Back (`SidebarMessage::NavigateBack`, `Alt+[`) and `▶` Forward (`SidebarMessage::NavigateForward`, `Alt+]`) buttons step through the active tab's per-tab `RouteHistory` (disabled via `toolbar_disabled_button_style` when `can_go_back` / `can_go_forward` is false).
   - URL / Shorthand input focused with all text selected via `Ctrl+l` or Blank-tab `"Open URL Bar"` (or focused empty via `Ctrl+t` / `Ctrl+Alt+t` / `Ctrl+n` / `Ctrl+Alt+n`), paired with a `"→"` submit button (`accent` background). Submitting a URL routes through `ViewRouter` in `ShellSettings::plugin_priority` order (`bough://settings[/<section>]` opens/focuses the Settings tab) and pushes the prior route onto that tab's `RouteHistory`.
2. **Quick Action Row:** Equal-width (`FillPortion(1)`) buttons directly below the URL input configured via plugin `header_buttons()` plus built-in `🕓 History` and `⚙ Settings` controls:
   - Plugin quick actions (e.g. `💾 Archive` from `ChanPlugin` opening the Local Archive Explorer tab)
   - `🕓 History` (`SidebarMessage::ToggleHistory` — toggles the inline `"RECENTLY CLOSED"` or `"🕶️ RECENTLY CLOSED PRIVATE"` panel listing up to 100 closed windows and 100 closed tabs with one-click reopen, per-entry `✕` delete, and `Clear` / `Clear All` buttons)
   - `⚙ Settings` — opens or focuses the standalone singleton `SettingsWindow` (`"{AppName} — Settings"`, highlighted whenever `SettingsWindow` is open or the window's active tab is a `bough://settings` `SettingsTab`)

### Hierarchical Tab Rows
Rendered from `tab_tree.flatten_visible()` inside a vertical scrollable (headed by `"TABS"` in regular windows or `"🕶️ TABS [PRIVATE]"` in Private Windows):
- **Indentation:** `depth * 12px` left spacer.
- **Row Structure:**
  - Collapse/Expand indicator (`▶` if collapsed, `▼` if expanded; shown if `has_children || is_container`), plus `🕶️ ` prefix when `tab.is_private` is true.
  - Title text (`12pt` default, configurable via `ShellSettings::tab_font_size` in `9pt–22pt`, single-line with truncation).
  - Unread badge (`+N` or `+N (M You)`) or red `404` pill if `is_dead`.
- **Interactions:**
  - **Left-click:** Selects tab (without resetting scroll position or triggering an automatic network refresh). Dragging `>= 5px` while holding the left mouse button initiates tab drag-and-drop.
  - **Middle-click:** Closes tab immediately (selecting next sibling, or parent if no siblings remain).
  - **Right-click:** Opens inline context menu (`Rename Tab (F2)`, `Move Up`/`Move Down`, `Indent`/`Outdent`, `🕶️ New Private Tab`, `🕶️ New Private Window`, `↗ Move to New Window`, `Close Tab`).
  - **Inline Rename (`F2`):** Replaces title with a focused, fully selected text input (window-scoped `tab_rename_input_id`); commits on `Enter`, cancels on `Escape`.
  - **Intra-Window & Cross-Window Drag-and-Drop / Tear-Off:** Shows visual drop indicators (`▲ Insert before`, `▼ Insert after`, `■ Move into folder`), a top drag banner with `"↗ New Win"` and `"Cancel ✕"`, and a root drop zone at the bottom of the list. Dropping onto another open window's sidebar merges the dragged tab subtree into that window's `TabTree`; releasing a dragged tab outside the sidebar tears the subtree off into a newly spawned application window.
  - **Hover Tooltip:** Only displayed when the tab title exceeds available character capacity (calculated from sidebar width minus depth indent and badges).
  - **Duplicate Tab Blink:** Attempting to open an already-open thread in the background triggers a 700ms (3-cycle) visual blink on that tab row (`accent` / `match_highlight`).

---

## 5. Content Views

All content view scrollables enable **native middle-click autoscrolling** (`.auto_scroll(true)`).

### 5.1 Board Index View (`BoardView`, ID `"board_scrollable"`)
- **Toolbar:** Title `"/{board}/ - Board Index"`, `"Page {N}"` pill, `📋 Catalog` button, `💾 Archive` button, Filter input, `◀ Prev` button (disabled on Page 1), `Next ▶` button, Refresh button.
- **Body:** Vertical stream of thread containers (`8px` spacing, `12px` padding). Each thread container shows:
  - **OP PostCard:** Full-width header, stats pill (`💬 {replies}  🖼 {images}`), `Open Thread →` button (left-click opens in current/child tab; middle-click opens in background), file metadata line directly under header (`1px` gap), thumbnail on left, subject and comment on right.
  - **Collapsible OP Comment (`CollapsibleComment`):** OP post comments are measured against the exact available card width at layout time and capped by default at `op_comment_max_height * effective_post_font_scale()` (default `180px`, configurable in Settings → General) with overflow clipped (`renderer.with_layer` + cursor hit-test masking). Only when an OP comment's laid-out height exceeds the cap, a `▼ Show Full Post` / `▲ Collapse Post` toggle button is rendered beneath the comment (also toggleable via `c` for the focused OP card or `C` for all OP cards in the view). Collapsing an expanded OP comment schedules a post-layout bounds check (`StreamPostLayoutCheck::CollapsedCard` -> `CollapseBoundsResolved`) that scrolls the card back into view (`+12px` top inset) if the card's top edge had scrolled above the viewport, while leaving scroll position unchanged if the collapsed card is already visible.
  - **Preview Replies:** Indented (`24px` left) compact `PostCard`s for the thread's recent replies (untruncated).
  - **Inline Media Expansion:** Clicking any OP or preview reply thumbnail expands/collapses the full media inline within the Board View.

### 5.2 Catalog Grid View (`CatalogView`, ID `"catalog_scrollable"`)
- **Toolbar:** Title `"/{board}/ - Catalog"`, `"{N} threads"` pill, `📌 Index` button, 4 Sort Toggle Buttons (`Bump Order`, `Creation Date`, `Reply Count`, `Image Count`), Filter input, Refresh button.
- **Body:** Responsive wrapping grid (`row.wrap()`, `12px` spacing, `16px` padding) of fixed `180x260px` teaser cards:
  - Centered proportional thumbnail (fitted within `150x150px`), sticky `📌` / closed `🔒` badges, stats bar (`R: {replies} / I: {images}`), bold subject line, and multi-line wrapped comment preview with end ellipsis.
  - Left-click opens thread; middle-click opens thread in background tab.

### 5.3 Thread View (`ThreadView`, ID `"thread_scrollable"`)
- **Toolbar:**
  - Left: `← /{board}/` back button, `"Thread #{no}"` title, `"{N} posts"` pill, `"{M} images"` pill, red `"404"` badge (if `is_dead`), green `"▼ +{unread} new"` button (if `unread_count > 0`, clicking jumps to first unread post).
  - Right: 3 View Mode Toggle Buttons (`All Posts`, `📷 Images`, `🖼 Gallery`), Filter input, Refresh button, Auto-Update Toggle Button (`⏱ Auto (30s): ON` / `OFF` / disabled `⏱ Auto: OFF (Dead)`).
- **View Modes:**
  1. **All Posts (`ThreadViewMode::All`):** Linear vertical post stream (`12px` spacing).
  2. **Images Only (`ThreadViewMode::ImagesOnly`, key `i`):** Filters stream to posts with attachments (`has_file()`). Toggling ON selects the next visible image post; toggling OFF keeps the currently selected post anchored in view.
  3. **Gallery Grid (`ThreadViewMode::Gallery`, key `v`):** Wrapping grid of `GalleryCard`s (`220px` wide) displaying thumbnail, media type badge (`▶ WEBM`, `▶ MP4`, `▶ GIF`), dimensions & formatted filesize, post number, cache badge (`💾 Local` vs `🖼 Thumb`), `↗ Open` external viewer button, and `💬 Post` jump button.
- **Post Card Layout (`PostCard` delegating to `bough_iced::UniversalCard` & `bough_core::UniversalCardSpec`):**
  - Alternating background (`bg_card` for even index, `bg_card_alt` for odd index; `accent` `2.0px` border when focused; `match_highlight` `2.0px` border when matched by search/filter).
  - **Configurable Horizontal Width Mode (`CardWidthMode` / `PostCardWidthMode` & `post_card_max_width`):** Post cards across Thread, Merged Container, Board Index (OP + preview replies), Archive, and Inline Nested Replies size horizontally via `bough_core::CardWidthMode` (`settings.post_card_width_mode`) and `bough_core::compute_universal_card_geometry` (parameterized over `Option<&dyn TextMeasurer>`, using `IcedTextMeasurer` for exact `cosmic_text` shaping in `bough-iced` or deterministic character-width fallback when `None`):
    - `Tight` (default): Each card shrinks horizontally (`Length::Fixed(tight_w)`) to hug its exact measured content width (`compute_universal_card_width` via `bough_iced::measure_exact_text_size`, header width, file info bar, media box, and widest inline nested reply + indent), capped at `post_card_max_width` (`0px` default = hug content up to the available stream width with no artificial cap; or `>= 240px` with no upper limit).
    - `Fixed`: Each card renders at the exact pixel width `post_card_max_width` (clamped to the available viewport stream width; when `post_card_max_width == 0`, behaves like `Expand`).
    - `Expand`: Each card stretches across `100%` of the available stream width (`Length::Fill`).
  - **Header Row:** Post number `#123456` (`accent` if focused), `OP` badge, `DELETED` badge (if `deleted == Some(1)`), Author Name, Tripcode (`accent_green`), Poster ID badge, Country Flag (`16x11` local GIF with regional indicator emoji fallback and country name tooltip), Formatted UTC timestamp.
  - **File Info Bar:** `📁 filename.ext (1920x1080, 1.42 MB)` with clickable filename.
  - **Media & Comment Layout (`ImageScalingMode` & `MediaExpansionMode`):**
    - Unexpanded thumbnail sits on the left (`max 125x125` for replies, `250x250` for OP) with subject & comment text on the right.
    - **Crisp Image Scaling (`ImageScalingMode` in `ShellSettings`):** `TiledCpu` (default) resamples expanded images via `CatmullRom` to physical device pixels (`logical * scale_factor`) and splits large images into horizontal strips under Iced's `512k`-pixel synchronous wgpu upload budget so high-DPI screenshots and wide images render crisp with zero blur; `DirectGpu` passes uncapped handles directly to wgpu. In interactive GUI sessions (`BrowserShell::boot_daemon` / `progressive_async = true`), `MediaCache` probes image dimensions from headers without decoding full RGBA buffers on the UI thread, renders an immediate preview handle on Frame 1 with zero layout jump, decodes/resamples on a coalescing background worker (`0ms` initial expand, `35ms` resize settle debounce, strict `PrivateTab` epoch safety), and pre-allocates `DirectGpu` textures via `iced::widget::image::allocate` before swapping; headless single-frame renders (`BrowserShell::new` / `PostScreenshot`) stay synchronous.
    - **`Fit ↔ 1:1` Media Expansion (`MediaExpansionMode`):** Expanding an image defaults to `Fit` (fitting natural dimensions into `(max_card_inner_w, max_expanded_height)` without upscaling or vertical letterboxing). Whenever intrinsic dimensions exceed the `Fit` box (and `!for_screenshot`), a `[1:1]` / `[Fit]` badge appears (also toggleable via `Shift+Click` on the image or the configurable zoom shortcut `z` across `Thread`, `Container`, Inline Nested Replies, and `Archive` views; `ToggleMediaZoom` is a no-op on `BoardView`), switching to `FullResolution` (`1:1` native logical size). If intrinsic width exceeds `max_card_inner_w`, `1:1` wraps only the media widget inside a media-scoped horizontal `Scrollable` (`Direction::Horizontal`) so card text wrapping and vertical virtualization height estimates stay exact.
    - **Minimum Text Width Pushdown (`MIN_SIDE_BY_SIDE_TEXT_WIDTH`):** Across Thread, Merged Container, Inline Nested Replies, Board Index (OP + preview replies), Local Archive, and offscreen `PostScreenshot`s, an inline-expanded non-video image pushes the right-column text (subject, reply backlinks, comment, and Archive metadata footer) **underneath** the image **if and only if** `max_card_inner_w - expanded_media_w - col_gap < min_text_width`, where `min_text_width = 300px * effective_post_font_scale().max(1.0)` (raised to at least the Archive metadata row's natural width on Archive cards). Otherwise, text stays **side-by-side** to the right of the expanded image (and in `Tight` mode, the card shrinks horizontally around `expanded_media_w + col_gap + right_col_w`). While an expanded image's full-resolution texture is still downloading or decoding, `bough-egui` keeps the already-resident thumbnail texture painted inside the expanded box with a compact `"⏳ Loading..."` indicator so expanding never flashes blank or re-flashes the thumbnail after swap.
    - **Media Right-Click:** Right-clicking any thumbnail or expanded image opens the media in the system's default external viewer.
  - **Rich Comment, Selectable Text & Quote Backlinks (`rich_comment.rs` over `bough_iced::selectable_text`):**
    - **Window-Hydrated Selectable Comment Text:** Post comments across Thread, Merged Container, Board Index, Catalog, Archive, and Inline Nested Replies are rendered via Bough's `build_selectable_body` (`ReadOnlyEditorGuard` wrapping `text_editor::Content` + `ContentGeneration` managed in `ChanBodyPool(HydratedBodyPool<NestedReplyPath>)`, strictly synchronized to `VirtualStreamPlan::hydration_indices()`).
      - Supports click-drag character selection, double-click word selection, triple-click line selection, and `Ctrl+C` / `Cmd+C` copy while rejecting all mutating `Action::Edit` operations.
      - Plugs `ChanLineHighlighter` (`impl BodyLineHighlighter<QuoteTarget>`) into Bough's `BodyTextParser` to color greentext lines (`accent_green`), quote links `>>123456` / `>>>/board/123456` (`accent`), and HTTP/HTTPS URLs (`accent`) with typed `BodyClickedToken<QuoteTarget>` hit-testing.
      - **Vim Keybinding & Scroll Pass-Through:** Does not register as a `Focusable`/`TextInput` target or capture unmodified keyboard events or mouse wheel scroll events, ensuring single-key Vim navigation (`j`, `k`, `y`, `p`, `c`, `o`, `z`, etc.) and smooth scrolling work uninterrupted even after selecting text.
      - **Hit-Tested Quote & URL Clicks:** Single left-click or right-click on a `>>123456` quote token or URL resolves the exact `(line, column)` cursor coordinates via `ChanLineHighlighter::token_at_column`:
        - **Left-clicking** any `>>123456` quote (in comment text or Replies bar) toggles **inline recursive post nesting** directly beneath the post (`nested_replies.rs`, rendered via `PostCard` / `UniversalCard` with alternating `bg_input` and `bg_input_alt`), and left-clicking a URL opens it in the browser. Collapsing inline nested replies (via left-click, the `✕` unnest button, `c`, or `C`) checks the parent post or nested reply card bounds after layout (`StreamPostLayoutCheck::CollapsedCard` -> `CollapseBoundsResolved`) and realigns the viewport if the parent card ended up above the visible area.
        - **Right-clicking** any `>>123456` quote or nested post number records the current post in the Jump List and scrolls directly to the target post.
    - **Replies Bar & Stream Index Cache (`StreamIndexData`):** `TabSession::stream_index()` precomputes and caches `replies_map: HashMap<u64, Vec<u64>>`, `clean_comments: HashMap<u64, String>`, `local_quotes_by_post: HashMap<u64, Vec<u64>>`, and `post_index_by_no: HashMap<u64, usize>` keyed by `(total_posts, first_no, last_no)` so `view()` never parses HTML or scans for quote links on every frame.
    - **2-Slice Viewport Virtualization (`bough_core::VirtualStream`, `bough_iced::mount_virtual_stream_slice` & `bough_iced::KeyedVirtualColumn`):** For large streams (`> 80` visible posts and `!for_screenshot`), `PostStreamView` and `ArchiveView` mount `UniversalCard` subtrees inside `KeyedVirtualColumn` (backed by `MeasuredLayoutCache` via `mount_virtual_stream_slice`) only for the 16-item quantized union of the scrolled viewport slice and the focused card slice (`scroll_range ∪ focus_range`, typically 32–96 cards), substituting top, middle, and bottom `Space` heights (`compute_universal_card_geometry`) for offscreen ranges while culling offscreen `CursorMoved` and `RedrawRequested` events. Offscreen PNG screenshots (`for_screenshot == true`) bypass virtualization and suppress interactive chrome (`[1:1]`/`[Fit]` zoom overlays on root and nested cards and `🗑` delete buttons on `(You)` posts) for 100% pixel fidelity.

### 5.4 Container Folder Views (`ContainerViewMode`: `PluginMerged`, `UnifiedFeed`, `FolderOverview`)
- **3-Mode Container Switcher (`bough-iced` `ViewRouter`):** Every `ShellTabKind::Container` tab includes a mode switcher (`Auto`, `PluginMerged` when all descendant tabs belong to a single plugin supporting custom container merging, cross-plugin chronological `UnifiedFeed`, and `FolderOverview` child-tab list):
  - **Virtualized Cross-Plugin `UnifiedFeed`:** Backed by per-container `VirtualStreamController<()>` + `UniversalCard` state in `BrowserShell::unified_feeds` (`PluginTabStore<VirtualStreamController<()>>`, with automatic `PrivateTab`/`PrivateWindow` purge on close). Supports customizable Built-in Stream keyboard navigation (`j`/`ArrowDown` `stream_next`, `k`/`ArrowUp` `stream_prev`, `g g`/`Home` `stream_top`, `G`/`End` `stream_bottom`, `Enter`/`o` `stream_activate`, `z` `stream_zoom_media`) via `default_stream_keybind_specs()` and `ShellSettings::stream_keybinds` (scoped strictly to active `UnifiedFeed` containers so plugin tabs are unaffected), click-to-focus cards, `"Open →"` button / `Enter` / `o` child-tab open, middle-click background child-tab open (`CrossUrlMode::OpenChildBackground`), clickable source badge pills (`universal_card_clickable_pill` focusing `source_tab_id`), window-hydrated `VirtualStreamController::selectable_body` for `body_summary`, inline thumbnail expand & `1:1` zoom (`CardMedia::for_stream_item`), and full bottom `SearchBar` (`/` / `Ctrl+Shift+f` governed by `ShellSettings::shell_keybinds`, `n` / `N`, `Highlight`, case-insensitive regex matching with graceful literal-substring fallback on malformed regex) match counting and offscreen jump-to-match.
- **`ChanPlugin` Merged Container View (`ContainerMergedView`, ID `"container_scrollable"`):**
  - **Toolbar:** Title `"📁 {container_title}"`, `"{T} threads"`, `"{P} posts"`, `"{I} images"` pills, View Mode toggles (`All Posts`, `📷 Images`, `🖼 Gallery`), Filter input, Refresh button.
  - **Behavior:**
    - Collects all posts from all descendant `ChanRoute::Thread` tabs of the container and sorts them chronologically by `(post.time, post.no)` (and also projects `FeedItem`s when mixed with other plugins such as `NotesPlugin` in `UnifiedFeed` mode).
    - Switching to a Container tab immediately projects any child `thread_data` already loaded in `tab_states` (or cached on disk in `ArchiveStore`), and fetches any remaining child threads concurrently (`join_all` + `spawn_blocking`).
    - Each post card displays a clickable source thread badge (`/{board}/{thread_no} — {title}`) in the header that switches focus to that specific child thread tab when clicked.
    - Supports full `Fit ↔ 1:1` media expansion, Gallery mode, O(1) reply backlink maps, and infinite recursive reply nesting across merged posts.
    - Automatically invalidates and rebuilds when child threads are added, removed, or reordered (`merged_container_thread_ids`).
    - Scrolling updates read state for each originating child thread and decrements unread badges on both the child tabs and the container folder.

### 5.5 Local Archive Explorer (`ArchiveView`, ID `"archive_scrollable"`)
- **Toolbar:** Title `"💾 Local Archive"` (or `"/{board}/ - Local Archive"`), `"{N} Threads"` pill, Board Picker Dropdown (`All Boards` or specific board), `💾 Full Media` filter toggle (`is_fully_archived`), Filter input, `🔄 Rescan Archive` button, `↺ Rebuild DB` button.
- **Body:** Virtualized stream (`VirtualStream` + `KeyedVirtualColumn` + `MeasuredLayoutCache`) of archived thread `UniversalCard`s loaded from `archive.db` showing OP metadata, `✓ FULL MEDIA` badge (if all thread media is saved locally), collapsible OP comment (`bough_iced::CollapsibleContainer` capped at `op_comment_max_height * effective_post_font_scale()` with overflow hidden and `▼ Show Full Post` / `▲ Collapse Post` toggle button or `c`/`C` keyboard shortcuts), inline `Fit ↔ 1:1` media preview expansion, `Open Cached Thread →` button, and `🗑 Delete` button (removes thread folder from disk and record from SQLite).

---

## 6. Overlays & Modals

### 6.1 Bottom In-Page Search Bar (`SearchBar`, keys `/` & `Ctrl+Shift+f`)
- Floating bottom bar with regex query input (window-scoped `bottom_search_input_id`, focused with all current query text selected via `/` or `Ctrl+Shift+f`), match counter (`"{current}/{total}"` or `"No matches"` in `danger`), `▲` Prev (`N`), `▼` Next (`n`), `Highlight` toggle, and `✕` Close (`Escape`).

### 6.2 Standalone `SettingsWindow` & Deep-Linkable `bough://settings` `SettingsTab` (`bough_iced::view_settings_tab`, key `Ctrl+,`)
Settings supports both a dedicated standalone OS window (`SettingsWindow`) and an inline browser tab (`SettingsTab`):
- **Standalone Singleton `SettingsWindow`:** Triggered by `Ctrl+,` (`ShellCommand::OpenSettings`), the sidebar `⚙ Settings` button, or any in-app `"Open Settings"` link (`PluginOutcome::open_settings_section` / `DefaultViewMessage::OpenSettingsSection`) without creating or replacing any tab in any browser window. Re-triggering while already open calls `gain_focus(existing_id)`. Renders with **no** `TabTree` sidebar (persistent top `Toolbar` with `"Reset <Plugin>…"` when a plugin section is active, `"Reset All…"`, and `"✕ Close"` + responsive navigation + vertically scrollable right detail pane), always uses the **Global Shell Theme** (`global_palette()`), defaults to `880×640` (`min_size: 560×420`, persisted in `ShellSettings`), never enters `tab_tree_session.json` or `closed_windows`, remembers its selected section (`settings_window_section`, initialized to `"appearance"`) across closes within the session, and closes automatically when the last main browser window closes.
- **Inline `SettingsTab` (`bough://settings[/<section>]` / `about:preferences`):** Opened when navigating explicitly via the URL bar or CLI/IPC URL arguments; maintains its own independent active section (`PluginRoute::settings(Some(sec))`) while sharing live-synced settings values and top-toolbar reset actions with `SettingsWindow`.
- **Responsive Navigation & Scrollable Panes (`SETTINGS_TOP_NAV_BREAKPOINT = 680.0`):** When the Settings surface width is `>= 680px`, categories render in a `210px` vertical left rail; when `< 680px`, the left rail collapses into a compact wrapping horizontal section bar at the top, and `settings_detail_pane_size(surface_size)` is passed into `ViewPlugin::view_settings_section` so narrow-window single-column breakpoints (`< 520px` / `< 480px`) trigger accurately. Every shell and plugin detail pane is wrapped in `scrollable(...).auto_scroll(true)` so overflow is never clipped.
- **Persistent Top-Toolbar Reset Actions, Inline Confirmation Banner (`PendingSettingsReset`) & Fixed-Height Bottom Status Footer (`SettingsStatus`):** Clicking `"Reset All…"` (always visible) or `"Reset <Plugin>…"` (shown whenever an enabled plugin section is active, e.g. `"Reset 4chan & Archives…"`) opens a compact two-step confirmation banner directly beneath the top toolbar without changing the active section (`Escape` cancels any active confirmation first). Confirming `"Reset <Plugin>"` resets only `plugins/<id>.json` (`ViewRouter::reset_plugin_settings`), `shell_settings.plugin_keybinds[id]`, and `shell_settings.plugin_themes[id]` while preserving auth cookies (`cookies.json`), open tabs, and local archives (`archive.db`). At the bottom of `view_settings_tab`, a persistent fixed-height (`SETTINGS_STATUS_FOOTER_HEIGHT = 28.0`) status bar renders both Browser Shell notifications and plugin settings notifications emitted via `PluginOutcome::settings_status` (`SettingsStatus::Success` in `accent_green`, `SettingsStatus::Error` in `danger`, with a `"✕"` dismiss button) so saving paths or settings never shifts content vertically.

Section navigation lists **Browser Shell** categories followed by **Plugin** sections contributed declaratively via `PluginCore::settings_sections()` and `PluginCore::settings_section_spec(section_id)` (`SettingsSectionSpec<M>` in `bough-runtime`, rendered automatically across `SettingsWindow` and `SettingsTab` by `bough_iced::settings_form::render_settings_section_spec` with zero per-toolkit plugin settings view code):
1. **Browser Shell — `Appearance` (`appearance`):** Wrapping (`.wrap()`) Global `ThemePreset` selector (`Dark`, `Light`, `CatppuccinMocha`, `LightsOut`, `YotsubaB`, `Yotsuba`, `Tomorrow`, `Photon`, `Custom`), `"Display & Typography"` card (`ui_scale` application-wide DPI zoom in `0.5x–2.5x`, `ui_font_size` integer base point size `9pt–24pt` default `13pt` for UI chrome, and `tab_font_size` integer base point size `9pt–22pt` default `12pt` for sidebar tabs), `"Keep sidebar on global theme when viewing plugin tabs"` toggle (`keep_sidebar_global_theme`), `"Expanded Image Scaling"` segmented selector (`ImageScalingMode`: `TiledCpu` `"Tiled CPU (Catmull-Rom)"` vs `DirectGpu` `"Direct GPU (Uncapped)"`), `"Smooth Scrolling"` card (`smooth_wheel_scrolling` for mouse-wheel & scrollbar track interpolation and `smooth_keyboard_scrolling` for keyboard/navigation scroll animations, both disabled/`false` by default across `bough-iced` and `bough-egui` with a conditional `"Reset"` chip), and per-plugin `PluginThemeOverride` cards (supporting `Inherit Global`, all 8 built-in presets, and per-plugin `Custom`). On both Global and Per-Plugin `Custom`, first switching to `Custom` seeds all 19 `CustomColors` tokens from the previously active palette in that scope, exposes a wrapping `"Load Preset into Custom:"` row for all 8 presets, and renders the 19 tokens across 4 grouped cards (`CustomColors::GROUPS`: `Backgrounds`, `Borders`, `Text`, `Accents & Status`) with live `16×16` color swatches, responsive 1/2-column layout, raw draft text buffers, and `validated_text_input_style` (`p.danger` border on malformed `#rrggbb`/`#rrggbbaa` drafts while keeping the last valid color active).
2. **Browser Shell — `Keybindings` (`keybindings`):** Top wrapping title + `"Reset All Keybindings"` row separated above a full-width live search bar (so `"Reset All Keybindings"` never overflows or clips at narrow widths), matching action names, descriptions, categories, and bound chords; per-card `"Reset Section"` buttons on `"Browser Shell"` (`ResetAllShellKeybinds`), `"Unified Feed"` (`ShellSettings::stream_keybinds` / `ResetAllStreamKeybinds`), and each plugin card (`ResetAllPluginKeybinds`, displaying `plug.plugin_name` cleanly, e.g. `"4chan & Archives"`, `"Workspace Notes"`); plugin and Built-in Stream shortcuts grouped under `PluginKeybindSpec::category` subheaders; modified rows highlighted in `p.accent` with conditional per-row `"Reset"` buttons against true factory defaults (`0` shell/stream/plugin collisions out-of-the-box and after `"Reset All Keybindings"`); warning badges on global-chord collisions (`find_shell_keybind_collisions`); and live raw draft buffers (`parse_shell_chord_csv` / `parse_plugin_sequence_csv`) preserving commas, spaces, and partial modifiers (`"Ctrl+"`, `"g "`) while highlighting malformed drafts in `p.danger` and unbinding cleanly on empty `""`.
3. **Browser Shell — `Session & Privacy` (`privacy`):** Space-preserving fallback external browser command input (`fallback_browser_draft` -> `fallback_browser_command`) and session/closed-history controls.
4. **Browser Shell — `Plugins` (`plugins`, shown in multi-plugin profiles):** Ordered URL-routing priority list (`↑`/`↓` reorder) and runtime `Enable`/`Disable` toggles (disabling a plugin preserves its open tabs non-destructively as dormant placeholder cards with a one-click `Enable` button).
5. **Browser Shell — `Backup & Reset` (`backup`):**
   - **Active Profile Paths:** Editable path editors for `Config Directory`, `Data Directory`, and `Session File` (`ShellSettings::{custom_config_dir, custom_data_dir, custom_session_file}`) with live draft inputs, `"Save"`, `"Browse…"` (`rfd::AsyncFileDialog` via `pick_directory` / `pick_save_file`, isolated when `is_sandboxed`), `"Open Folder"` (`open_local_folder`), and conditional `"Reset"` buttons when customized. Saving or resetting rebinds live `ShellProfile` + `PluginContext`s (`ViewRouter::rebind_profile` -> `ViewPlugin::on_profile_paths_changed`) and dual-writes a bootstrap `shell.json` in `default_config_dir` so cold restarts discover relocated profile paths automatically.
   - **Export & Import All Settings (`SettingsBundle` JSON, `version: 1`):** Editable backup file path input (defaulting to `<config_dir>/<app_id>-settings-backup.json`), `Export All Settings` / `Export to File…` (`rfd::AsyncFileDialog` Save picker via `pick_save_settings_file`), `Import All Settings` / `Import from File…` (`rfd::AsyncFileDialog` Open picker via `pick_open_settings_file`, validating atomically and ignoring unknown/uncompiled plugins across `bough` and standalone `rschan`, stripping machine-local `custom_*` path overrides via `ShellSettings::for_portable_export`), with feedback routed to the fixed-height bottom `SettingsStatus` footer. Excludes auth cookies (`cookies.json`), open session tabs (`tab_tree_session.json`), and archive databases (`archive.db`).
   - **Reset All Settings to Default:** Two-step inline confirmation (`Reset All Settings to Default` -> `Confirm Reset All` / `Cancel`) resetting `ShellSettings` and all registered plugin `Settings` in memory and on disk immediately while leaving cookies, open tabs, and archives untouched.
6. **`ChanPlugin` 5 Sections (`chan:general`, `chan:auth`, `chan:storage`, `chan:screenshots`, `chan:filters`):** Status notifications (e.g. `Save Path`, cookie updates, filter validation) emit `PluginOutcome::settings_status` into the fixed-height bottom status footer so panes never jump vertically:
   - **`General & Reading` (`chan:general`):** Browsing & Appearance (`Post Font Size` in `pt` [`post_font_size`, `9pt–28pt`, default `13pt`], `Post Card Width Mode`, `Post Card Max / Fixed Width`, `OP Post Max Height`), Live Thread Updates (`Auto-Update Open Threads`, `Auto-Update Interval`), and Imageboard Endpoints (`ChanSite`: `Site Name`, `JSON API Base URL`, `Media / Thumbnail Base URL`, `Static Assets Base URL` with `Save` and `Reset`).
   - **`Auth & Posting` (`chan:auth`):** Posting Defaults & User-Agent, Email Verification & Cookie Jar (`cookies.json` import/clear), and 4chan Pass Login.
   - **`Archives & Storage` (`chan:storage`):** `Auto-Archive Viewed Threads` toggle and Local Archives & Database (`archive.db`) directory editor via `settings_path_row` (editable `text_input`, `Browse…` `rfd` directory picker, `Save`, `Open Folder`, and conditional `Reset`).
   - **`Screenshots` (`chan:screenshots`):** Capture Outputs (`Save PNG to Disk`, `Copy to Clipboard`), Storage Location Mode, Screenshots Directory Path via `settings_path_row` (editable `text_input`, `Browse…` `rfd` directory picker, `Save`, `Open Folder`, and conditional `Reset`), and Screenshot Filename Templates.
   - **`4chan X Filters` (`chan:filters`):** 14-category 4chan X post filter rule editor with active rule counts and per-category clear.
7. **`NotesPlugin` Section (`notes:general`):** Declared via `NotesCore::settings_section_spec("general")` (`SettingsSectionSpec<NotesMessage>`), configuring default author name, timestamp toggle, and default note slug persisted to `plugins/notes.json`.
8. **Declarative `SettingsSectionSpec<M>` & Shared Settings Form Builders (`bough_runtime::settings_spec` & `bough_iced::settings_form`):** Plugin settings sections are 100% toolkit-free data schemas (`SettingsCardSpec<M>`, `SettingsControlSpec<M>`: `Toggle`, `TextInput`, `InputRow`, `Stepper`, `SegmentedChoices`, `PathRow` with `FileDialogRequest`, `TextArea` with `ViewRouter`-synchronized `text_editor::Content`, `StatusBadges`, `InfoCallout`, `ButtonRow`), rendered in `bough-iced` via `render_settings_section_spec` alongside shell form helpers (`settings_card`, `settings_row` stacking below `SETTINGS_ROW_STACK_BREAKPOINT = 500.0`, `settings_path_row` enforcing universal editable `text_input` + `Browse…` `rfd` picker + optional `Save` + `Open Folder` + conditional `Reset`, `settings_toggle_row`, `settings_stepper`, `settings_segmented_buttons`, `settings_danger_button`, `settings_reset_chip`).

### 6.3 Shell-Hosted `DockablePanel` & Plugin Composers (`bough_iced::dockable_panel`, `"quick_reply"`, `"quick_note"`)
- **Workspace-Scoped vs. Tab-Scoped Panels (`DockablePanelId`):**
  - **Workspace-Scoped (`tab_id: None`, e.g. `NotesPlugin`'s `"quick_note"`):** Singleton per `(plugin_id, panel_key)` with a header `📌` Pin button (`pinned_tab_id`) that keeps the panel visible across tab switches inside its window and auto-clears on tab close or private teardown.
  - **Tab-Scoped (`tab_id: Some(TabId)`, e.g. `ChanPlugin`'s `"quick_reply"`):** Up to 1 independent panel per tab (`DockablePanelId::for_tab`). When **docked**, renders only when its owning `TabId` is the window's active tab (hiding cleanly on tab switch and reappearing intact when returning). When **detached** (`AuxiliaryWindow`), stays open and bound to its owning `TabId` across tab switches (cascading initial position by `+28, +28` when overlapping another detached window, routing keyboard shortcuts and file drops directly to its `TabId`), and closes automatically on tab close (preserving draft fields in stashed `TabSession` with `is_open = false`), non-matching route replacement, or `AllPrivateClosed`. Omits cross-tab `📌` Pin in favor of a per-draft `📌 Keep Open` header badge controlling whether the composer stays open after post submission.
- **In-Window Floating Mode (`FloatingPanelOverlay`) & Detached OS Window Mode (`view_detached_panel`):** Anchored at bottom-right when docked (draggable via `⠿`, resizable via `◢`, dynamically clamped inside the viewport, collapsible via `—` / `▢`); clicking `↗` or dragging past `DOCKABLE_AUTO_DETACH_MARGIN` detaches into a native OS window (`detached_window_id`) with `⬆` `AlwaysOnTop` and `↙` Dock, sharing default `DockablePanelPrefs` (`width`, `height`, `detached`, `always_on_top`) per `"<plugin_id>:<panel_key>"` in `shell.json`.
- **Unified `PostDestination` Selector & Per-Tab `QuickReplyPanel`:**
  - Every open `QuickReplyPanel` renders a `pick_list` destination selector (`PostDestination::Reply { board_code, thread_no }` | `PostDestination::NewThread { board_code }`):
    - **`Thread` (`/{board}/ #{no}`):** `Reply — /{board}/ #{no} — {title}` (default when live; omitted if 404/archived/closed) + `New Thread — /{board}/`.
    - **`Container`:** Live descendant `Thread` `Reply` targets in sidebar order + one `New Thread — /{board}/` per distinct descendant board (defaulting on open to the focused post's live thread, never mutating child `Thread` tabs' drafts or shifting destination on scroll).
    - **`Board` Index / `Catalog` (`/{board}/`):** `New Thread — /{board}/` (default on open) + `Reply` targets for visible live threads on the active page / catalog sort order (`Archive` remains read-only).
  - Switching destinations across `(board_code, is_new_thread)` clears loaded CAPTCHA state; switching between `Reply` targets on the same board preserves CAPTCHA state. If an open non-empty draft's `Reply` target dies or closes mid-draft, `view_panel` prepends `⚠ [Dead / Closed] /{board}/ #{no}` and blocks CAPTCHA load / submit until a live destination is chosen.
  - **Context-Aware Click-Quoting (`#post_no` & quote keybind):** Clicking `#post_no` (including `BoardView` preview replies) or invoking quote on a closed or content-empty composer auto-selects `Reply { board_code, thread_no }` and inserts `>>{post_no}`; if the composer already has comment text or an attachment, `PostDestination` stays locked and inserts `>>{post_no}` (same board) or `>>>/{board}/{post_no}` (cross-board).
  - **Form Controls & Submission:** `Name`, `Options` + `[Sage]`, `Subject` (always shown on `New Thread`, toggleable `[Subj]` on `Reply`), multiline `Comment` with Edit/Preview toggle, file attachment (`📁` browse, drag-and-drop `FileDropped`, `📋 Img` clipboard paste, `[Spoiler]`, `[Randomize Filename]`), CAPTCHA loader/solver, and `📌 Keep Open`. Submitting a `Reply` keeps focus on the submitting tab and refreshes both that tab and any open live `Thread` tabs matching `(board, thread_no)`; submitting a `New Thread` opens and focuses a child `Thread` tab.
- **`NotesPlugin` Quick Note Scratchpad (`"quick_note"`):** Header action (`📝 Quick Note`) opening a dockable/detachable scratchpad composer that appends timestamped notes to the target/pinned note tab.
- **`(You)` Tracking & Inline Post Deletion (`mode=usrdel`):**
  - Submitted posts are automatically recorded in `archive.db` (`user_posts` table) and can be toggled manually on any post via `Y` or clicking the `(You)` header badge.
  - `(You)` posts display a green `(You)` pill and `accent_green` border; replies quoting a `(You)` post display an orange `↩ (You)` badge, `accent_orange` border, `>>123456 (You)` inline quote labels, and highlighted `(You)` unread counters in the Thread Toolbar and Sidebar Tab Tree.
  - Pressing `D` / `Delete` or clicking `🗑` in a post header (`!for_screenshot`) opens an inline deletion confirmation bar (`Delete #post_no?`, focused deletion password input, `🗑 Delete Post` (`Enter`), `🖼 File Only` (`Alt+Enter`), and `Cancel` (`Escape`)). Remotely deleted posts are preserved locally with `deleted = Some(1)` (or `filedeleted = Some(1)`). In `ArchiveView`, pressing `D` / `Delete` deletes the focused archived thread.

---

## 7. `iced` (`0.15-dev` `master`) Widget, Layout & Offscreen Rendering Conventions

When building or modifying GUI views (`crates/bough-iced/`, `crates/bough-plugin-*/src/`) or headless offscreen rendering (`crates/bough-plugin-chan/src/gui/screenshot.rs`, `tests/common/mod.rs`) against the pinned `iced` `0.15-dev` revision:

- **Type-Erased `Element` Conversion (`.boxed()`, NOT `.into()`):** Widgets in `iced 0.15-dev` do **not** implement `Into<Element>`. Import `use iced::Widget;` and call `.boxed()` to convert any widget (`Container`, `Column`, `Row`, `Button`, `Text`, `Space`) into `Element<'a, Message>`. Likewise, `Column::new()` and `Row::new()` are generic over their child widget type `W` by default; when pushing heterogeneous widgets in a loop or conditional, call `.push(child.boxed())`.
- **`text_input` Value Ownership:** `text_input(placeholder, value)` takes `value` via `IntoFragment<'a>` rather than `&str`. When constructing `text_input` inside a loop over borrowed locals, pass an owned `String` (`val.clone()`) so the returned `Element<'a, _>` does not borrow a stack-local variable.
- **Palette Resolution:** Access the active `AppPalette` via `SettingsController::{global_palette, content_palette, sidebar_palette}` in `BrowserShell` and `PluginSnapshot::palette` / `ViewContext::palette` inside plugin views (`bg_base`, `bg_surface`, `bg_card`, etc.).
- **Widget Trait & Layout Pass:** `Element` implements `iced::advanced::Widget` directly (`use iced::advanced::{Layout, Widget};`):
  ```rust
  let mut tree = iced::advanced::widget::Tree::empty();
  tree.diff(&mut root);
  root.layout(&mut tree, &renderer, &limits);
  let layout_size = tree.size;
  root.draw(
      &tree,
      &mut renderer,
      &iced::Theme::Dark,
      &iced::advanced::renderer::Style { text_color: palette.text_primary },
      Layout::new(layout_size),
      iced::mouse::Cursor::Unavailable,
      &viewport,
  );
  ```
- **Headless CPU (`tiny-skia`) Screenshot Renderer:** Construct the offscreen renderer via `<iced::Renderer as iced::advanced::renderer::Headless>::new(settings, Some("tiny-skia"))`, pre-decode referenced `image::Handle::Path` assets into `Handle::Rgba` (`hydrate_media_cache_for_posts`) so `tiny-skia` draws them synchronously in a single frame, and capture RGBA bytes with `renderer.screenshot(size, scale_factor, background_color)`.

---

## 8. `eframe` / `egui` (`0.37`) Widget, Virtualization & Offscreen `wgpu` Conventions

When building or modifying `egui` views (`crates/bough-egui/`, `crates/bough-plugin-notes/src/egui_view.rs`, `crates/bough-plugin-chan/src/egui_view/`) or headless `wgpu` offscreen screenshots (`crates/bough-egui/src/screenshot.rs`, `crates/bough-plugin-chan/src/egui_view/screenshot.rs`):

- **`eframe::App::ui` & Unified `egui::Panel` (`0.37`):** `eframe::App` implements `fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame)`. Use unified `egui::Panel::left` / `Panel::top` / `Panel::bottom` (`.show(ui, ...)`) before `egui::CentralPanel::default().show(ui, ...)`, and render secondary windows, `PrivateWindow`s, `SettingsWindow`, and detached `DockablePanel`s via `ctx.show_viewport_immediate` (which automatically embeds viewports during headless `ctx.run_ui` tests). Always call `full_output.textures_delta.clear()` in headless `ctx.run_ui` tests when not feeding a GPU renderer.
- **Immediate-Mode Stream Virtualization & Middle-Click Auto-Scroll:** Wrap `egui_virtual_list::VirtualList` (configured with `.hide_on_resize(None)`) inside `egui::ScrollArea::vertical()` via `EguiVirtualStreamState` + `MiddleClickAutoScroll`, resetting cached heights when stream geometry, filter, view mode, or expansion state changes.
- **Hardware Trilinear Mipmaps & Zero-HTTP `PrivateMediaBytesLoader`:** Never enable `http` or `all_loaders` on `egui_extras`. Map `MediaKey::Disk` to `file://` and `MediaKey::Ephemeral` to `private://` (served from `SharedPrivateBytes` via `PrivateMediaBytesLoader`), render images with `trilinear_mipmap_texture_options()` (`TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear))`), and purge `private://` URIs via `ctx.forget_image` on `PrivateTab` close and `AllPrivateClosed`.
- **Selectable `LayoutJob` Comments, Post Header Selection & Galley Hit-Testing:** Render post comments via `egui::Label::new(galley).selectable(true)` (without `.sense(Sense::click())`, preserving wheel scroll and drag-selection, keyed on both `font_size_tenths` and `pixels_per_point_milli`), render `#post_no` links via `egui::Label::new(...).selectable(true).sense(Sense::click())` so drag-selection includes post numbers while marking non-content labels such as `"Replies:"` `.selectable(false)`, and resolve `>>quote` / URL clicks via `galley.cursor_from_pos(local_pos).index.0` (`CharIndex` scalar offset).
- **Headless `wgpu` Offscreen `PostScreenshot` (`render_egui_offscreen_with_options`):** Under `bough-egui`'s `wgpu` feature, acquire a headless `wgpu::Instance::new(InstanceDescriptor::new_without_display_handle())` adapter (hardware first, falling back to `force_fallback_adapter: true`), warm an isolated `egui::Context` across convergence passes (`!ctx.has_pending_images()`) while uploading `textures_delta.set` into `egui_wgpu::Renderer` (`Rgba8Unorm`, `RendererOptions::PREDICTABLE`), render unvirtualized `for_screenshot = true` cards across vertically tiled passes when total height exceeds `max_texture_dimension_2d` (padding `bytes_per_row` to `wgpu::COPY_BYTES_PER_ROW_ALIGNMENT = 256`), and return a clear capability diagnostic without panicking on `glow`-only builds or when no `wgpu` adapter is available.
