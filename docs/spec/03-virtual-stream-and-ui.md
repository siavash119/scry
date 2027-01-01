# 03 — Virtual Stream, Cards, Reply Nesting, Refresh Waves & UI Contracts

## 1. Layout Shell & Fixed-Width Toolbar Invariants

Every browser window consists of:
1. **Collapsible Left Sidebar** (`sidebar_visible`, resizable width `140..=700 px`, default `250 px`):
   - Top action bar: New Tab, New Private Tab, New Container, plugin quick-actions (e.g., Notes `"📝 Quick Note"`), Settings (`Ctrl+,`), Archive Explorer (`Ctrl+Shift+a`).
   - Scrollable `TabTree` list with indentation proportional to node depth, collapse chevrons, plugin icon, title, private indicator, and right-aligned `TabBadge` pills (`primary_count`, `highlight_count`, `alert_label`). Elided tab titles show a hover tooltip capped at `320 px` max width with word/glyph wrapping, anchored to the right of the tab row with viewport fallback on narrow windows.
   - Sidebar tab style: `"filled"` (highlighted active pill) or `"minimal"` (subtle left accent bar).
2. **Top Navigation / Stream Toolbar:**
   - Back (`Alt+[`), Forward (`Alt+]`), URL / ShortProtocol input (`Ctrl+l`), Bookmark star (`Ctrl+Shift+d`), Refresh button, Auto-Refresh toggle (`u`), Filter input (`Ctrl+f`), View-specific controls, and Archive/Media toolbar controls.
   - **Fixed-Width Refresh Button Invariant (Zero Layout Shift & Left-Group Proximity):**
     - The primary Refresh button **MUST** reserve a minimum width of **`104 px`** (`TOOLBAR_REFRESH_BUTTON_MIN_WIDTH = 104.0`) with centered content so toggling between `"Refresh"`, `"Refreshing..."`, and `"Refreshing (k/n)"` **NEVER** shifts adjacent toolbar buttons horizontally.
     - Across stream and archive toolbars, the Refresh button sits in the **left toolbar group** directly after the `"Refreshed …"` status pill (or after the count pill when no refreshed pill is shown), keeping the freshness readout and manual refresh action paired near the left tab sidebar.
   - **Declarative `ToolbarSpec` Contract:** Top-level shell and plugin toolbars project into a toolkit-independent `ToolbarSpec` (optional icon+title, left-aligned pills/badges/refresh, right-aligned buttons/toggles/archive-controls/filter-input) rendered with automatic responsive wrapping and zero-shift fixed-width toggles.
   - **Typed Per-Tab `TabToast` Contract:** Transient per-tab notifications (screenshots, `SavedMedia` exports, `HintMode` / clipboard copy confirmations, sync notices, and errors) emit a typed `TabToast` carrying an explicit semantic tone (`Progress`, `Info`, `Success`, `Warning`, `Error`), an explicit `IconId`, and a message string. Frontends render `TabToast` exclusively as a **bottom-center floating overlay pill** above the content viewport with a dismiss `×` button and **zero layout shift** (never pushing/shrinking the active content pane, and never mirrored into top toolbars).
   - **CountPrefix HUD Pill:**
     - Whenever a Vim-style numeric prefix is active (see `04-keybindings-count-prefix-and-filters.md`), render a compact non-interactive overlay pill in the bottom-right corner displaying the accumulated digits (e.g., `12`).
3. **Main Content Area:** Hosts the active tab's view (a virtualized stream, container view, article/note reader, `scry://settings`, `scry://archive`, or `scry://unclaimed`).
4. **Optional `DockablePanel`:** Floating or detached auxiliary panel (e.g., Chan `QuickReply`, X `XComposer`, Notes `"quick_note"` scratchpad).

---

## 2. Virtualized Stream Engine (`VirtualStream`)

Streams (imageboard threads/catalogs, X timelines/conversations, Reddit listings/comments, RSS feeds, Unified Feeds) can contain thousands of items and hundreds of images. The UI **MUST** render only the visible viewport window plus a small overscan buffer.

### Core State (`VirtualStream<ItemKey>`)
- `ordered_keys`: `ItemKey[]` (filtered, sorted visible item IDs).
- `focused_key`: `ItemKey | null` (the keyboard-focused card).
- `selected_keys`: `set<ItemKey>` (marked cards for multi-card screenshots or batch operations via `Alt+s`).
- `selected_only`: `boolean` (`Alt+Shift+v` filters the visible list to `selected_keys`).
- `scroll_offset_px`: Logical pixel offset from top of stream.
- `measured_heights`: Cache of `ItemKey → height_px` (invalidated when card width, font size, inline media expansion, or inline reply nesting changes).

### Performance & Scroll Invariants
1. **Viewport-proportional work:** Scrolling a 1,200-item stream with 400 images **MUST** perform O(visible_items) layout/draw work per frame, never O(total_items).
2. **Focus alignment:**
   - `stream_next` (`j`) / `stream_prev` (`k`) move `focused_key` by `count` (default `1`) and scroll minimally so the focused card is visible.
   - `stream_align_top` (`t`) / `stream_align_bottom` (`b`) align the focused card's top or bottom edge with the viewport edge.
   - `stream_top` (`g`) / `stream_bottom` (`G`) jump to the first/last item (or 1-based item index `count` when a `CountPrefix` is present).
3. **Middle-Click Auto-Scroll:** Pressing middle mouse button in a stream anchors an origin indicator; moving the pointer vertically scrolls proportionally to distance from origin; clicking any button or pressing `Escape` exits auto-scroll.
4. **Smooth Scrolling & Focus Scroll Alignment:** Smooth scrolling is controlled independently by `smooth_wheel_scrolling` and `smooth_keyboard_scrolling` (both default `false` for instant zero-latency response). Keyboard `FocusStep` navigation (`j`/`k`, `h`/`l`, `[`/`]`, post-collapse advance) obeys global `focus_scroll_alignment` (`FocusScrollAlignment`, bundled in `ScrollPrefs`, configured in **Settings → Appearance → Scrolling**):
   - **`NearestEdge`** *(default)*: No scroll if a short card is already fully visible; minimal scroll to the entering edge when off-screen; tall cards (`height > viewport - 2*inset`) align their top edge on downward steps and bottom edge on upward steps.
   - **`TopWhenScrolling`**: No scroll if a short card is already fully visible; aligns the card's top edge to the viewport top (`inset`) whenever scrolling is needed (off-screen in either direction or taller than the viewport).
   - **`AlwaysTop`**: Unconditionally aligns the focused card's top edge to the viewport top (`inset`) on every `FocusStep`.
   - Explicit edge/jump commands (`t`/`b`, `g`/`G`, `Ctrl+O`/`Ctrl+I`) are unaffected.
5. **Per-Tab Scroll Persistence & Instant Restoration:** Switching tabs or restoring a closed tab **MUST** restore that tab's saved `scroll_offset_px` (including `0.0` at top-of-stream) instantaneously without smooth animation, so a previously active tab's scroll offset never bleeds into another tab and switching away from an active middle-click auto-scroll cancels auto-scroll cleanly.

---

## 3. `StreamJumpList` (`Ctrl+o` / `Ctrl+i`)

Each stream tab maintains an intra-stream jump history (separate from tab `RouteHistory`):
- Records `(focused_key, scroll_offset_px)` before non-linear jumps (`g`, `G`, quote-link jump, `T` jump to nested post, search match jump).
- `stream_jump_back` (`Ctrl+o`) steps backward; `stream_jump_forward` (`Ctrl+i`) steps forward.
- Capped at 64 entries; duplicate consecutive keys are coalesced.

---

## 4. `UniversalCard` & `CardMediaGrid`

All stream plugins project their items into a unified declarative `UniversalCardSpec` so keyboard focus, selection, media expansion, copy, and offscreen screenshots behave identically across plugins.

### `UniversalCardSpec` Anatomy
1. **Header Row:** Author name / handle / tripcode / badges (OP, Mod, Verified, `(You)`), timestamp (formatted according to `timestamp_display_mode`: `"SystemTime"`, `"RelativeRecent"`, or `"Relative"`), item ID / permalink, and action badges (reply count, quote backlinks, bookmark/archive indicator, selection checkbox).
2. **Optional Subject / Title Line:** Bold heading (thread subject, Reddit title, RSS headline, Note title).
3. **Media Region (`CardMediaGrid`):**
   - Zero, one, or multiple attachments (`Image`, `AnimatedGif`, `Video`, `Audio`, `ExternalLinkPreview`).
   - Supports per-attachment focus cycling (`}` / `{` → `navigate_next_attachment` / `navigate_prev_attachment`), single-attachment inline expand (`e`), all-card attachments expand (`Alt+e`), all-stream attachments expand (`E`), 1:1 native pixel zoom toggle (`z`), full-screen `MediaLightbox` (`Z`), and external player launch (`O`). Multi-image grid cards with more than 4 attachments page in 4-tile windows (`(active_idx / 4) * 4`) so `{`/`}` browses every attachment inline without overflowing the 4-tile grid.
   - **Image Scaling Modes (`image_scaling_mode`):**
     - `"tiled_cpu"` (default): High-quality off-thread CPU `Lanczos3` downscaling to exact physical viewport pixels, sliced into seamless GPU tiles (`MAX_ATLAS_TILE_WIDTH = 2048 px`) and composited with linear filtering to eliminate aliasing, stair-stepping, and texture-size overflow across expanded `Fit` images, `MediaLightbox`, and oversized (>2×) static thumbnails on all frontends.
     - `"direct_gpu"`: Direct uncapped GPU texture sampling (using hardware trilinear mipmaps where supported by the graphics backend, otherwise single-level bilinear filtering).
4. **Body Region (`RichTextSpan<Link>`):**
   - Structured inline spans: `Plain`, `Bold`, `Italic`, `Code`, `MathInline` (inline TeX formatted to Unicode at normal body font size with italic emphasis), `MathBlock` (display-mode TeX equation block with tinted surface and optional border when `\boxed{...}`), `Spoiler` (revealed on hover/click), `QuoteText` (greentext `>foo`), `QuoteLink` (`>>12345`, `>>>/board/12345`), `Hyperlink`, `Hashtag`, `Mention`, `SearchMatch` (highlighted with `match_highlight`), and `LineBreak`.
   - **Clickable Link & Quote Visual Parity:** All frontends and body renderers (selectable read-only bodies and rich-text spans alike) **MUST** render clickable inline links (`Hyperlink`, `Mention`, `Hashtag`, `QuoteLink`, and `(You)` quote references) with a 1px underline by default to visually differentiate clickable tokens from static text: `QuoteLink` (`>>12345`, `>>>/board/12345`) uses the palette-derived `QuoteLink` color (`blend(blend(accent, danger, 65%), text_primary, 88%)`), `(You)` quote references use `accent_orange`, and `Hyperlink` / `Mention` / `Hashtag` links use `accent`, keeping quote links visually distinct from URLs across dark, light, and custom themes.
   - Supports selectable text copy and clickable link/quote hit-testing.
   - **Interleaved `BodyBlock` & Inline `LinkEmbed` Cards:** Post, comment, and article bodies across `ChanPlugin` and standard stream plugins (`Forum`, `Reddit`, `HN`, `RSS`) containing supported YouTube or X status URLs split on line boundaries into interleaved `BodyBlock::Text` and `BodyBlock::LinkEmbed` segments directly beneath each URL's line (with no per-post embed cap; posts without embeddable links take a zero-overhead single-buffer fast path, while `UnifiedFeed` stays compact without inline `LinkEmbed` cards and `XPlugin` retains native quoted-post cards). Behavior is governed by global `ShellSettings.link_embed_mode` (`"off"`, `"click_to_load"` default, or `"auto_load"`), with `PrivateTab`s **ALWAYS** downgrading `"auto_load"` to `"click_to_load"` and enforcing memory-only caching (zero disk reads or writes). Each `LinkEmbed` card renders across four deterministic-height states (`Unloaded` ~32 px bar with provider icon and `"Load preview"`, `Loading` ~32 px spinner bar, `Loaded` with fixed `120×68` 16:9 YouTube thumbnail + title + channel or 2–4 line X quote with author + `@handle` + timestamp, and `Failed` ~32 px retry/open bar), evicts only the affected item's cached height on state transition so `VirtualStream` relayouts cleanly without scroll jump, registers **1 primary `HintMode` target per embed card** (`<prefix>:link_embed:<item_key>:<embed_idx>` in standard stream views), maps primary click on YouTube to `ExternalMediaPlayer` (preserving start timestamps) and primary click on X to `CrossUrlRequest` into `XPlugin` (each with a secondary `"Open in Browser"` action), and renders **only already-cached `Loaded` cards** during offscreen `StreamScreenshot` / `PostScreenshot` capture (suppressing `Unloaded`/`Loading`/`Failed` stubs and interactive hover chrome, with zero network fetches).
5. **Optional Quote / Crosspost / Repost Embedded Sub-Card:** Renders quoted posts (X quote-tweets, Reddit crossposts) inside a bordered nested box.
6. **Footer Row & Declarative Badges (`CardBadgeSpec` / `CardActionSpec`):** Backlinks (`>>reply_id`), inline-reply expansion toggle (`c`), declarative tone-aware metadata badges (`CardBadgeSpec`), and declarative icon+label action buttons (`CardActionSpec` with active/tooltip state) for plugin-specific metrics (likes/reposts/replies/score).

### Card Width Modes (`CardWidthMode`)
- `"tight"`: Shrink-wraps content up to `max_card_width`.
- `"fixed"`: Fixed column width (`min(viewport_width, max_card_width)`), centered.
- `"expand"`: Fills available viewport width up to `max_card_width`.
- Default `unified_feed_max_card_width = 860 px` (`320..=2400 px`).
- **Expanded Media Viewport Fit:** In interactive `"tight"` mode, when a card (or any nested child card inside its inline reply tree) has inline media expanded beyond thumbnail mode (`Fit` or `FullResolution`), its `max_card_width` cap relaxes to the available viewport width so expanded media stretches cleanly to fit the viewport (while `"fixed"` mode and offscreen screenshots continue to honor explicit column caps). Interactive expanded media scales its maximum fitted height to `max(viewport_height - 140 px, baseline)`, while offscreen screenshots preserve deterministic per-plugin height bounds.

---

## 5. `InlineReplyTree`

Allows expanding replies/quotes directly underneath any card without losing scroll position:
- `toggle_post_nesting` (`c`): Expand or collapse direct replies under the currently focused card (nested reply if focused, otherwise root card).
- `toggle_root_nesting` (`C` / `Shift+c`): Always expand or collapse replies under the root card/comment.
- `navigate_next_nested` (`J` / `Shift+ArrowDown`) & `navigate_prev_nested` (`K` / `Shift+ArrowUp`): Move nested focus among expanded inline replies.
- `stream_nest_child` (`l`) & `stream_nest_parent` (`h`): Step one level deeper into child replies or one level back up to the parent comment/post.
- `stream_nest_root` (`H`): Jump directly back to the top-level root comment/post from any nested reply depth.
- `stream_nest_expand_subtree` (`L`): Expand the full nested reply subtree locally (zero network fetches, breadth-first with per-pass post-ID deduplication, capped at `150` newly added nodes per invocation).
- `close_focused_nested_post` (`d`): Collapse the currently focused nested branch.
- `jump_to_focused_nested_post` (`T`): Record current position in `StreamJumpList` and jump main stream focus to the canonical top-level card of the focused nested post.
- Cycle guard: An inline branch **MUST** track its ancestor path and refuse to expand an already-present ancestor ID (preventing infinite quote loops).

### `QuoteHoverPreview`
Hovering an outgoing quote/parent link (`>>12345`, `>>>/board/12345`, `> author (#pid)`, `↳ >>u/author`, `^ author`) or an incoming reply backlink pill (`Replies: >>67890`, `Replies: @handle`) — including inside already-expanded `InlineReplyTree` nodes — displays a transient, read-only floating card overlay when `ShellSettings.quote_hover_preview` is `true`:
- **Content & Bounds:** Renders header metadata (author, `OP` / `(You)` badges, post ID, timestamp), locally cached thumbnail if already available (strictly non-blocking, no synchronous decode), and styled rich body text, clamped to `560 px × 420 px`.
- **Positioning:** Anchored near the pointer with `(+14 px, +12 px)` offset and `8 px` viewport edge margin, automatically flipping left/above and clamping within viewport bounds without overlapping the hovered trigger.
- **Timing & Resolution:** Shows immediately (`0 ms`) for targets already in memory. For unloaded cross-thread targets on `chan`, shows a compact loading stub and debounces off-thread resolution (checking local archive before network, respecting `EndpointRateLimiter` and `PrivateTab` isolation, with zero synchronous disk/SQLite I/O on the GUI thread) by `150 ms`, or shows a compact unavailable/404 status line. For unloaded targets in `forum`, `reddit`, `hn`, or `x`, shows a compact not-loaded status line.
- **Interaction, Target Highlighting & Dismissal:** Strictly non-interactive (pointer pass-through; clicking the hovered trigger performs its normal expand/jump action and dismisses the preview). Always shown on valid quote/backlink hover even if the target post is visible in the viewport; whenever the hovered target post card is also visible in the viewport, frontends draw a zero-layout-shift 2 px rounded highlight border (`QuoteLink` color) around that target card for the duration of the hover. Dismissed immediately on pointer leave, wheel/scroll, click, tab switch, modal/`HintMode` activation, or window unfocus, and **MUST NEVER** render during offscreen `StreamScreenshot` capture.
- **`ParentQuoteReference` Visual Distinction:** Inside both `QuoteHoverPreview` (inline body quotes) and `InlineReplyTree` (inline body quotes and `Replies:` backlink pills), any reference pointing back to the **immediate** originating/parent card (not higher ancestors in multi-level nesting) **MUST** render with **bold** emphasis (without an extra background highlight) while preserving its semantic foreground color (`QuoteLink`, `(You)` `accent_orange`, or active search `match_highlight`), keeping all click, cycle-guard, and hover behaviors unchanged. Inside expanded `InlineReplyTree` cards, `ParentQuoteReference` styling is preserved during offscreen `StreamScreenshot` captures.

---

## 6. Per-Tab `RefreshWave` Coordination

Containers with many child tabs (e.g., 10+ boards, timelines, or feeds) previously suffered from toolbar flicker as children finished or auto-refreshed asynchronously. Every tab (and container) tracks refresh progress via a deterministic `RefreshWave` state machine:

### State Fields
- `active_wave_id`: `uint64` (0 when idle; monotonically incremented on each manual wave).
- `manual_pending`: `set<TargetId>` (targets explicitly triggered by a manual Refresh click or `r` keybind).
- `manual_total`: `uint32` (total targets started in the current manual wave).
- `background_pending`: `set<TargetId>` (targets currently refreshing due to auto-refresh timers).

### Behavioral Rules
1. **Starting a manual wave:** Increment `active_wave_id`, set `manual_total = targets.len()`, populate `manual_pending`, and dispatch fetches tagged with `wave_id = active_wave_id`.
2. **Completing a fetch:**
   - If the response's `wave_id == active_wave_id`, remove `target_id` from `manual_pending`. When `manual_pending` becomes empty, reset `manual_total = 0`.
   - Always remove `target_id` from `background_pending` if present.
   - Stale responses with `wave_id != active_wave_id` (and `wave_id != 0`) **MUST NOT** prematurely clear a newer manual wave.
3. **Toolbar Button Display:**
   - If `manual_pending` is non-empty and `manual_total > 1`: Display `"Refreshing (completed/total)"` where `completed = manual_total - manual_pending.len()`, with button disabled/busy.
   - If `manual_pending` is non-empty and `manual_total <= 1`: Display `"Refreshing..."`.
   - If `manual_pending` is empty (even if `background_pending` is non-empty): Display `"Refresh"` (clickable). Auto-refreshing child tabs **MUST NOT** cause the parent container's Refresh button to flip to `"Refreshing..."` or flicker; optional subtle background activity may be shown only on individual child badges.

---

## 7. `ContainerViewMode`

A `"Container"` tab (or parent tab with children) supports four view modes (persisted per tab in `container_view_mode`):
- `"Auto"`: Selects `"PluginMerged"` if all direct children belong to the same plugin and that plugin supports merged container views (e.g., Chan multi-board catalog, X multi-timeline); otherwise selects `"UnifiedFeed"`.
- `"PluginMerged"`: Delegates rendering to the shared plugin's native multi-tab view.
- `"UnifiedFeed"`: Projects `FeedItem`s from all descendant tabs across *all* plugins into a single chronological stream (`unified_feed_newest_first`, `unified_feed_media_only`, `unified_feed_filter_rules`). Clicking an item focuses or opens its source tab/URL.
- `"FolderOverview"`: Displays a summary grid/list of direct child tabs with titles, icons, badges, and quick-open buttons.

---

## 8. `MediaLightbox` & `DockablePanel`

### `MediaLightbox` (`Z`)
- Full-window modal overlay for inspecting images/GIFs/videos at high zoom.
- Supports pan (drag), zoom (scroll wheel / `+` / `-` / `0` reset / `z` 1:1), prev/next attachment (`}` / `{`, `j`/`l` / `k`/`h`, or `ArrowLeft` / `ArrowRight`), copy media (`Y`), save media (`S` / `Alt+Shift+s`), open external (`O` / `Enter` on videos), collapsible right-edge thumbnail filmstrip (`f` or top-bar toggle, automatically hidden when only one slide is present, with independent wheel scrolling and persisted `lightbox_filmstrip_open` preference), and dismiss (`Escape` or `Z`).
- Navigating slides (`Next`, `Prev`, `JumpTo`) synchronizes the originating tab's focused post/card and scroll position via `source_item_key` so dismissing the lightbox lands directly on the post owning the last viewed media item.

### `DockablePanel`
- Reusable floating or OS-detached auxiliary window (`QuickReply`, `XComposer`, `"quick_note"`).
- Persists `DockablePanelPrefs` per panel key in `shell.json`: `width` (default `420`), `height` (default `380`), `detached` (default `false`), `always_on_top` (default `false`), docked `x`/`y`, and detached `detached_x`/`detached_y`.

### `ContextSidebar` (`Ctrl+Shift+b`) & `ThreadMinimap` (`Alt+Shift+b`)

- **Docked Right-Edge Panes (`ContextSidebar` & `ThreadMinimap`):** Distinct from the left `TabTree` sidebar and floating `DockablePanel`s, and toggled **independently** (`context_sidebar_open` / `Ctrl+Shift+b` for the Info / Content pane; `context_sidebar_slim_rail_open` / `Alt+Shift+b` for the Minimap slim rail). Owned per window by `ShellCore` (`ContextSidebarWindowState`), pushing the main viewport horizontally (`compute_content_pane_size` subtracts their visible width) and auto-hiding when the active tab offers no matching panel. Never included in `StreamScreenshot` captures.
- **Two Independent Slots:**
  - **Resizable Info / Content Pane (`220..=520px`, default `280px`):** Supports a top panel switcher bar across all `ContextSidebarSlot::Content` panels offered by the active tab, an optional top/bottom vertical split (`0.2..=0.8`, default `0.5`) with a vertical drag handle, and double-click width reset on the left-edge horizontal resizer.
  - **Fixed-Width Minimap Slim Rail (`52px`):** Hosts narrow companion visualizations (`ContextSidebarSlot::SlimRail`, e.g. `ThreadMinimap`) either side-by-side alongside the Info pane or standalone when the Info pane is closed or absent.
- **Cross-Plugin `ThreadMinimap`:** Projected declaratively (`MinimapSpec`) by `Chan` (threads and plugin-merged containers), `Reddit` (omitted on `RedditRoute::Subreddit`), `X` (omitted on `XRoute::Search`), `HN`, `Forum`, `RSS`, and `UnifiedFeed` stream tabs. All 6 track elements (viewport band, item ticks, focused-item bar, unread boundary divider, hover tooltip/crosshair, and click/drag scrub target) share a single unified `[i / N, (i + 1) / N]` bin-space coordinate system (`MinimapSpec::item_slot_px`, `item_center_y`, `index_for_ratio`). Variable-height streams map `[scroll_y, scroll_y + viewport_height]` through per-card bounds into a self-validating `ViewportIndexBand` (automatically invalidated whenever `scroll_y`, `viewport_height`, or `content_height` diverges, and omitted in multi-column `Gallery` mode so uniform pixel-space ratios apply). Supports non-focus-stealing left-click jump, continuous drag scrubbing (via instant absolute `ScrollOp::ScrollToY`, using per-card height estimation on variable-height Chan streams), and hover item preview.
- **Declarative `ContextInfoPanelSpec`:** Renders title, optional subtitle, semantic badge (`Accent`, `Success`, `Danger`, `Muted`), key/value stat pills, rich-text sections with clickable links, collapsible accordions, loading/error states, and manual refresh triggers identically across all native frontends.

---

## 9. Theming & Typography

- **Built-in Theme Presets (`ThemePreset`):** 10 built-in presets (`"dark"` default, `"light"`, `"catppuccin_mocha"`, `"tokyo_night"`, `"arc_dark"`, `"lights_out"`, `"yotsuba_b"`, `"yotsuba"`, `"tomorrow"`, `"photon"`), plus `"custom"` (resolved from `custom_colors`). No view may hardcode colors.
- **19 Color Tokens (`AppPalette` / `CustomColors`):**

| Token Name | Dark (`"dark"`) | Light (`"light"`) | Semantic Usage |
|---|---|---|---|
| `bg_base` | `#101216` | `#f5f6fa` | Root window & main content canvas background |
| `bg_surface` | `#171922` | `#ffffff` | Sidebar, top toolbars, modal surfaces, sensitive-media blur tint |
| `bg_card` | `#1f222e` | `#eef0f6` | Even-indexed post cards, catalog cards, standard toolbar buttons |
| `bg_card_alt` | `#1a1c27` | `#e4e7f0` | Odd-indexed post cards |
| `bg_card_hover` | `#272a39` | `#dce0eb` | Hovered buttons, cards, interactive rows, and hovered (revealed) spoiler spans |
| `bg_input` | `#13141c` | `#e6e9f2` | Text inputs, neutral pill badges (including unread `+N` tab badges with `border_subtle` border and `text_secondary` text), disabled buttons, inline/block code |
| `bg_input_alt` | `#171923` | `#dce0eb` | Secondary input surfaces |
| `border_color` | `#2b2f40` | `#c8cede` | Standard card, button, and toolbar dividers (`1px`), unhovered redacted spoiler bars (revealed on pointer hover with `text_primary` on `bg_card_hover`) |
| `border_subtle` | `#212534` | `#d8ddeb` | Unfocused text inputs, disabled borders, nested reply borders |
| `accent` | `#4c72d6` | `#2f56b8` | Active tab indicator, focused card border, active toggles, URL/entity links |
| `accent_hover` | `#5d83e7` | `#244496` | Hovered active toggle buttons and primary actions |
| `accent_green` | `#5ea832` | `#388218` | Greentext (`>quote`), author tripcodes, archived badges, success indicators |
| `accent_orange` | `#df7b28` | `#c96618` | Warning badges, sticky indicators, `↩ (You)` highlights |
| `danger` | `#cf4343` | `#c23232` | 404/deleted badges, delete actions, regex/draft error indicators |
| `danger_hover` | `#e05353` | `#a82525` | Hovered destructive buttons |
| `text_primary` | `#f0f2f5` | `#1a1c24` | Body text, titles, active button labels |
| `text_secondary` | `#9aa1b5` | `#555b6e` | Subtitles, pill labels, inactive toggle button text, metadata |
| `text_muted` | `#676d82` | `#80879c` | Timestamps, placeholders, disabled text, unfocused post numbers |
| `match_highlight` | `#eaa526` | `#f0b030` | Search match borders, `MATCH` badges, duplicate tab blink border |

- **Nested Reply, Quoted Sub-Card, & Composer Sub-Box Surfaces:** Inline nested replies, embedded quote sub-cards, and non-input composer sub-boxes (CAPTCHA/auth frames, banners, attachment chips, delete confirmation bars) **MUST** derive their recessed backgrounds from card/surface tokens rather than `bg_input` (which is pure white on light presets such as Yotsuba, Yotsuba B, and Photon): dark palettes (BT.601 sRGB luminance of `bg_card` `< 0.5`) blend `bg_card_alt` toward `bg_base` (`55%` `bg_card_alt` for primary, `80%` for alternate), and light palettes (BT.601 sRGB luminance of `bg_card` `>= 0.5`) blend `bg_card_hover` toward `bg_card` (`75%` `bg_card_hover` for primary, `25%` for alternate).

- **Per-Plugin Theme Overrides (`plugin_themes`):** Any plugin may override the global theme preset and/or `CustomColors`. When `keep_sidebar_global_theme == true`, the sidebar retains the global theme while the content pane uses the active plugin's override.
- **Typography & Scaling:**
  - `ui_scale`: `0.5–2.5` (default `1.0`, adjusted by `Ctrl+=` / `Ctrl+-` / `Ctrl+0`).
  - `ui_font_size`: `9–24` (default `13`).
  - `tab_font_size`: `9–22` (default `12`).
  - `post_font_size`: `9–28` (default `13`).
- **Zero-Shift Control Sizing:** Interactive stateful controls reserve fixed/minimum widths across state transitions (scaled upward by `ui_font_scale(ui_font_size).max(1.0)` for toolbar controls so larger UI chrome font sizes never truncate labels) so clicking or toggling never shifts sibling controls: Refresh button, Archive (`92px`) and Archive Full (`112px`) toolbar controls, icon-only DockablePanel Pin and X footer Archive ghost buttons (constant square icon footprint), Find-in-Page match counter (`82px`) and Highlight toggle (`98px`), UnifiedFeed Sort (`92px`), Reddit thread mode (`92px`), and RSS Read/Unread badge (`58px * font_scale`).
- **Card Border Precedence:** Across all stream and grid cards (including catalog cards), border precedence is strictly: `focused` (`accent`, `2px`) > `search_match` (`match_highlight`, `2px`) > semantic borders (`is_you`, `quotes_you`, filter/poster-ID highlight) > `selected` (`accent`, `1.5px`) > default (`border_color`, `1px`). When a card is simultaneously focused and search-matched, the `accent` focus border wins while the `MATCH` badge and inline `match_highlight` spans remain visible.

---

## 10. `IconId` Vector Iconography & Icon-Only Controls

- **Single SVG Registry (`IconId`):** UI chrome, toolbar, settings, auth recovery, toast, sidebar, search bar, dockable panel, lightbox, and card action icons **MUST** resolve from the canonical `IconId` registry (Font Awesome Free 6 Classic Solid SVGs embedded at compile time with `fill="#ffffff"` for palette tinting) rather than raw Unicode emoji glyphs. All native frontends render from the same embedded SVG source assets.
- **Two-Tier Icon-Only vs. Icon+Label Rule:**
  - Repeated / self-explanatory inline actions on cards, file-info rows, and `DockablePanel` headers (`Save Media`, `Soundpost`, `Play External`, `Archive/Pin`, `Open External`, `Delete`, `Pin`, `Collapse`, `Detach`, `Dock`, `Close`) **SHOULD** render as **frameless ghost icon-only buttons** (`text_muted` idle, `text_primary` or semantic accent on hover/active, `bg_card_hover` hover fill) with a concise hover tooltip (omitting keybind hints because keybindings are user-configurable).
  - Top toolbar and `MediaLightbox` controls **SHOULD** use **bordered button chrome** (`bg_input` / `bg_card` + `1px` border), keeping concise text alongside icons only where state, counts, or disambiguation matter (`Archive` / `Archived`, `Archive Full` / `Archiving…` / `Full Media`, engagement counts, compose triggers, view-mode switchers, and Settings section labels).
- **Inline Prose Exemption:** Typographic arrows in prose (`→`, `↳`), dice rolls (`🎲`), and user-authored post text remain plain text.

---

## 9. Shared `CatalogGrid` & `CatalogTileSpec`

- **Toolkit-Agnostic Model:**
  - `ListingViewMode` (`Stream` default | `Catalog`), `GalleryLayoutMode` (`Tight` default | `Fixed`), `CatalogNavigationMode` (`Linear` default | `VimGrid`), `CatalogTileSpec`, `CatalogCardMetrics` (`CATALOG_CARD_OUTER_WIDTH = 186.0`, `CATALOG_CARD_INNER_WIDTH = 170.0`, `CATALOG_CARD_THUMB_BOX = 150.0`, `GRID_CARD_GAP = 12.0`, `GRID_VIEWPORT_PADDING = 16.0`), `compute_catalog_card_metrics(font_scale)`, `compute_catalog_tile_height(spec, metrics, layout_mode)`, and `step_catalog_grid(current, total, cols, dir, grid_nav_2d, count)` for linear (`j`/`k`) or 2D (`h`/`j`/`k`/`l`) keyboard navigation.
  - Text-only tiles (`thumbnail: None`) cleanly omit the thumbnail slot so title and teaser fill the card; in `GalleryLayoutMode::Tight` each tile hugs its content height cleanly, while `GalleryLayoutMode::Fixed` enforces uniform card height across all tiles.
  - `CatalogTileSpec::title_normal_weight` (`false` default) allows a plugin (such as Reddit) to render catalog tile titles in normal font weight instead of bold, `CatalogTileSpec::teaser_is_link` (`false` default) renders a domain/URL teaser in the theme's link accent color (`palette.accent`) instead of `text_secondary`, and `CatalogTileSpec::teaser_spans` (optional list of `RichTextSpan` items, empty by default) carries pre-tokenized rich-text teaser spans (such as Chan inline `>>quote` links, `>greentext`, `<pinktext`, `[code]`, `[spoiler]`, and board-gated `[math]`/`[eqn]`) truncated to the tile's teaser character limit and rendered with rich-text styling in both frontends (falling back to plain `teaser` when empty).
- **Global Default & Per-Plugin Override (`CardLayoutSettings` / `PluginCardLayoutOverride`):**
  - Main **Appearance** settings own the global default `CardLayoutSettings` (`card_width_mode`, `max_card_width`, `gallery_layout_mode`, `catalog_navigation_mode`).
  - Plugins (`Chan`, `X`, `Reddit`, `RSS`) inherit the global defaults via `PluginCardLayoutOverride` (`inherit_global: true` by default) unless overridden per-plugin.
- **Shared Frontend Renderers:**
  - All native frontends render `CatalogGrid` flush-left (left-aligned rows so ragged final rows align cleanly with upper columns for intuitive 2D navigation) via their virtualized uniform-grid layout primitive (`UniformGridLayout`) with optional header, optional inline clickable & keyboard-focusable `Load More` final tile (`CatalogLoadMoreTile` keyed by `CATALOG_LOAD_MORE_ITEM_KEY`, activatable via click or `Enter`), full parity for sensitive-media blur, media-type badges (`GIF`, `Video`, `1/N`), sticky indicators, and click / middle-click / Ctrl-click opening.
- **Shared Keybinds:**
  - `SharedStreamAction::ToggleCatalog` (`toggle_catalog`, default `V` / `Shift+v`) toggles `Stream` ↔ `Catalog` across `Chan`, `X`, and `Reddit` listing routes.
  - `SharedStreamAction::ToggleCatalogNavigationMode` (`toggle_catalog_navigation_mode`, default `Alt+Shift+g`) toggles per-tab grid keyboard navigation between `Linear` and `VimGrid` (2D `h`/`j`/`k`/`l`) across `Chan` (`Catalog` and `ThreadViewMode::Gallery` Thread/Container views), `X`, and `Reddit`.

---

## 10. `HintMode` Visual Overlay Contract

- When `HintMode` (`enter_hint_mode`, `Ctrl+Shift+u` / `;`) is active in a window:
  - **Rich-text links & quotes:** High-contrast inline `[label]` badge spans are prepended before each tagged link/quote span (deduplicating contiguous spans sharing the same link target so search highlighting never desynchronizes badge IDs), with non-matching labels dimmed as the user types a prefix.
  - **Catalog tiles & `Load More`:** Top-left corner `HintLabel` badge pills overlay each visible catalog tile and inline `Load More` tile.
  - **Backlink pills, quoted posts, `UnifiedFeed`, RSS & Notes action links:** Inline `HintLabel` badge pills render beside each visible actionable target.
  - **Status pill:** A compact floating bottom-left `HINT` / `HINT: <prefix>` pill displays the typed prefix and remaining target count (omitted in offscreen screenshots).
